//! The cable's path: sketch curves (2D or 3D) or the edges of one body, picked in any order and
//! joined end to end the way SolidCraft's sweep joins them. Geometry comes from `sketch.inspect`
//! and `model.edges`; lengths are exact for lines and arcs and estimated for splines (Route Cable
//! corrects them from the swept copper's volume, see `calibrate`).

use crate::geom::{Frame, V2, V3, circumcenter, cross, dist, dot, lerp, scale, sub, unit};
use crate::host::{Error, Host, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Where two 2D sketch curves have to meet for SolidCraft's sweep to join them (mm).
pub const JOINT_PLANAR: f64 = 1e-5;
/// Where curves meet once a 3D sketch curve or an edge is in the path (mm).
pub const JOINT_3D: f64 = 1e-3;
/// A turn sharper than this between path pieces is a corner the sweep mitres (radians), as
/// SolidCraft's kernel counts it.
pub const CORNER: f64 = 0.35;

/// One picked sketch curve: its sketch and id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CurveRef {
    pub sketch: u64,
    pub curve: String,
}

impl CurveRef {
    /// The reference as `solid.sweep`'s `path` and `construct.plane.along_path`'s `path` take it.
    pub fn to_json(&self) -> Value {
        json!({"sketch": self.sketch, "curve": self.curve})
    }

    /// The reference as a selection field holds it, so a form can be filled with it.
    pub fn to_pick(&self) -> Value {
        json!({"type": "external_sketch_curve", "sketch": self.sketch, "id": self.curve})
    }

    /// A selection field's item: `{"type": "external_sketch_curve", "sketch": 2, "id": "c1"}`
    /// (also `sketch_curve`, and `curve` for `id`).
    pub fn from_pick(v: &Value, field: &str) -> Result<CurveRef> {
        let kind = v
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("external_sketch_curve");
        if !matches!(kind, "external_sketch_curve" | "sketch_curve") {
            return Err(Error::invalid(
                field,
                format!("pick sketch curves for the path, not a {kind}"),
            ));
        }
        let sketch = v
            .get("sketch")
            .and_then(Value::as_u64)
            .ok_or_else(|| Error::invalid(field, "a path curve needs its sketch"))?;
        let curve = v
            .get("id")
            .or_else(|| v.get("curve"))
            .and_then(Value::as_str)
            .ok_or_else(|| Error::invalid(field, "a path curve needs its id"))?;
        Ok(CurveRef {
            sketch,
            curve: curve.to_string(),
        })
    }
}

/// One model edge picked for the path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgeRef {
    pub body: String,
    pub index: u64,
    /// A point on the edge: its middle once resolved (what `path_edges` and `{"edge": …}` take).
    pub point: V3,
}

/// What the path is made of, as stored with a cable. A record from before edges were taken
/// holds bare curve references, which read as `Curve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PathPick {
    Curve(CurveRef),
    Edge(EdgeRef),
}

impl PathPick {
    pub fn from_pick(v: &Value, field: &str) -> Result<PathPick> {
        match v.get("type").and_then(Value::as_str) {
            Some("edge") => {
                let body = v
                    .get("body")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Error::invalid(field, "an edge pick needs its body"))?;
                let index = v
                    .get("index")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Error::invalid(field, "an edge pick needs its index"))?;
                let point = v3(v.get("point")).unwrap_or([f64::NAN; 3]);
                Ok(PathPick::Edge(EdgeRef {
                    body: body.to_string(),
                    index,
                    point,
                }))
            }
            _ => CurveRef::from_pick(v, field).map(PathPick::Curve),
        }
    }

    /// The pick as a selection field holds it.
    pub fn to_pick(&self) -> Value {
        match self {
            PathPick::Curve(c) => c.to_pick(),
            PathPick::Edge(e) => {
                json!({"type": "edge", "body": e.body, "index": e.index, "point": e.point})
            }
        }
    }

    /// The reference `construct.plane.along_path` takes.
    pub fn along(&self) -> Value {
        match self {
            PathPick::Curve(c) => c.to_json(),
            PathPick::Edge(e) => json!({"edge": e.point}),
        }
    }

    pub fn name(&self) -> String {
        match self {
            PathPick::Curve(c) => format!("curve {} of sketch {}", c.curve, c.sketch),
            PathPick::Edge(e) => format!("edge {} of {}", e.index, e.body),
        }
    }
}

/// One piece of the path with its ends in world coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub pick: PathPick,
    /// The piece's own start and end (t = 0 and t = 1).
    pub start: V3,
    pub end: V3,
    pub length: f64,
    /// The length is an estimate (a spline).
    pub approximate: bool,
    /// Closed (a circle): start and end are one point.
    pub closed: bool,
    /// Its bend radius, for an arc or circle.
    pub radius: Option<f64>,
    /// Its direction of travel at its own start and end (for lines and arcs).
    pub dir_start: Option<V3>,
    pub dir_end: Option<V3>,
    /// The path runs through it from `end` to `start`.
    pub reversed: bool,
}

impl Segment {
    fn new(pick: PathPick, start: V3, end: V3, length: f64) -> Segment {
        Segment {
            pick,
            start,
            end,
            length,
            approximate: false,
            closed: false,
            radius: None,
            dir_start: None,
            dir_end: None,
            reversed: false,
        }
    }
    fn line(pick: PathPick, a: V3, b: V3) -> Segment {
        let d = unit(sub(b, a));
        Segment {
            dir_start: d,
            dir_end: d,
            ..Segment::new(pick, a, b, dist(a, b))
        }
    }
    /// The point and direction (along the piece's own way) at its own parameter `t`, for a line
    /// or an arc: as `construct.plane.along_path` places a plane there. None for a spline.
    pub fn at(&self, t: f64) -> Option<(V3, V3)> {
        let x = self.dir_start?;
        match self.radius {
            None => Some((lerp(self.start, self.end, t), x)),
            Some(r) => {
                let chord = sub(self.end, self.start);
                let y = unit(sub(chord, crate::geom::scale(x, dot(chord, x))))?;
                let phi = t * self.length / r;
                let (sn, cs) = phi.sin_cos();
                let c = crate::geom::add(self.start, crate::geom::scale(y, r));
                let p = crate::geom::add(
                    c,
                    crate::geom::add(
                        crate::geom::scale(y, -r * cs),
                        crate::geom::scale(x, r * sn),
                    ),
                );
                Some((
                    p,
                    crate::geom::add(crate::geom::scale(x, cs), crate::geom::scale(y, sn)),
                ))
            }
        }
    }

    /// Where the path enters it and leaves it.
    pub fn entry(&self) -> V3 {
        if self.reversed { self.end } else { self.start }
    }
    pub fn exit(&self) -> V3 {
        if self.reversed { self.start } else { self.end }
    }
    /// Its direction along the path where the path enters and leaves it.
    pub fn entry_dir(&self) -> Option<V3> {
        if self.reversed {
            self.dir_end.map(|d| scale(d, -1.0))
        } else {
            self.dir_start
        }
    }
    pub fn exit_dir(&self) -> Option<V3> {
        if self.reversed {
            self.dir_start.map(|d| scale(d, -1.0))
        } else {
            self.dir_end
        }
    }
    /// The piece's own parameter `t` at `u` mm into it along the path. Lines, arcs and edges on
    /// them are parametrised by length; for a spline this is an estimate.
    pub fn t_at(&self, u: f64) -> f64 {
        let f = if self.length > 0.0 {
            (u / self.length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if self.reversed { 1.0 - f } else { f }
    }
    fn flip(&mut self) {
        self.reversed = !self.reversed;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    pub segments: Vec<Segment>,
    /// Curves added by following the picked ones on to where they branch or end.
    pub followed: usize,
    /// Joint tolerance used.
    pub tol: f64,
}

/// Which end of the cable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    A,
    B,
}

/// What `sketch.inspect` says about the sketches the path uses, by sketch id.
pub type Sketches = BTreeMap<u64, Value>;

/// Sketches that are gone (a cable deleted by hand, its record left behind) are left out: asking
/// SolidCraft about one fails the whole run, so the caller says what's missing instead.
pub fn inspect_sketches(h: &mut dyn Host, ids: impl IntoIterator<Item = u64>) -> Result<Sketches> {
    let ids: std::collections::BTreeSet<u64> = ids.into_iter().collect();
    let mut out = Sketches::new();
    if ids.is_empty() {
        return Ok(out);
    }
    // (Each once a run while a route is planned: every wire's route is read again and again.)
    let known: Sketches = KEPT.with(|k| k.borrow().iter().filter(|(id, _)| ids.contains(id)).map(|(id, s)| (*id, s.clone())).collect());
    let ask: Vec<u64> = ids.into_iter().filter(|id| !known.contains_key(id)).collect();
    out.extend(known);
    if ask.is_empty() {
        return Ok(out);
    }
    let there = feature_ids(h)?;
    for id in ask.into_iter().filter(|id| there.contains(id)) {
        let s = h.run("sketch.inspect", &json!({"sketch": id}))?;
        if KEEPING.with(|k| k.get()) {
            KEPT.with(|k| k.borrow_mut().insert(id, s.clone()));
        }
        out.insert(id, s);
    }
    Ok(out)
}

thread_local! {
    /// Sketches read while routes are planned, kept for the next to read them.
    static KEPT: std::cell::RefCell<Sketches> = std::cell::RefCell::new(Default::default());
    static KEEPING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Keep the sketches read from here on, or (false) forget them all (something is about to be
/// drawn or changed).
pub fn keep_sketches(on: bool) {
    KEEPING.with(|k| k.set(on));
    if !on {
        KEPT.with(|k| k.borrow_mut().clear());
    }
}

/// Every feature in the design now, by id.
pub fn feature_ids(h: &mut dyn Host) -> Result<std::collections::BTreeSet<u64>> {
    let r = h.run("document.inspect", &json!({"timeline": "summary", "bodies": false, "sketches": false, "measure": false, "joints": false}))?;
    let mut out = std::collections::BTreeSet::new();
    fn walk(v: &Value, out: &mut std::collections::BTreeSet<u64>) {
        match v {
            Value::Object(m) => {
                if let Some(id) = m.get("id").and_then(Value::as_u64) {
                    out.insert(id);
                }
                m.values().for_each(|x| walk(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    walk(r.get("timeline").unwrap_or(&Value::Null), &mut out);
    Ok(out)
}

pub fn frame_of(v: &Value) -> Option<Frame> {
    let a = |k: &str| -> Option<V3> { v3(v.get(k)) };
    Some(Frame {
        origin: a("origin")?,
        x: a("x_dir")?,
        y: a("y_dir")?,
    })
}

fn v2(v: Option<&Value>) -> Option<V2> {
    let a = v?.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
}

/// Points along the clamped uniform B-spline of `degree` over `ctrl` (SolidCraft's control point
/// spline), `per` per span.
pub fn bspline_points(ctrl: &[V3], degree: usize, per: usize) -> Vec<V3> {
    let n = ctrl.len();
    let k = degree.min(n.saturating_sub(1)).max(1);
    let spans = n.saturating_sub(k).max(1);
    let mut knots = vec![0.0; k + 1];
    knots.extend((1..spans).map(|i| i as f64 / spans as f64));
    knots.extend(std::iter::repeat_n(1.0, k + 1));
    let at = |t: f64| -> V3 {
        // de Boor: the span holding t, then k rounds of blending.
        let mut span = k;
        while span < n - 1 && knots[span + 1] <= t {
            span += 1;
        }
        let mut d: Vec<V3> = (0..=k).map(|j| ctrl[span - k + j]).collect();
        for r in 1..=k {
            for j in (r..=k).rev() {
                let i = span - k + j;
                let den = knots[i + k + 1 - r] - knots[i];
                let a = if den > 0.0 { (t - knots[i]) / den } else { 0.0 };
                d[j] = lerp(d[j - 1], d[j], a);
            }
        }
        d[k]
    };
    let total = per * spans;
    (0..=total)
        .map(|i| at((i as f64 / total as f64).min(1.0 - 1e-12)))
        .chain(std::iter::once(ctrl[n - 1]))
        .collect()
}

pub(crate) fn v3(v: Option<&Value>) -> Option<V3> {
    let a = v?.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

fn polyline(points: &[V3]) -> f64 {
    points.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// Whether a sketch's curve or 3D curve `id` exists.
pub(crate) fn find<'a>(sketch: &'a Value, key: &str, id: &str) -> Option<&'a Value> {
    sketch
        .get(key)?
        .as_array()?
        .iter()
        .find(|c| c.get("id").and_then(Value::as_str) == Some(id))
}

/// Points along a sketch curve as drawn (from its sketch's `sketch.inspect` reply): a line's
/// ends, an arc every few degrees, a control point spline evaluated. For telling how near
/// another route runs.
pub fn curve_points(sketch: &Value, r: &CurveRef) -> Vec<V3> {
    if let Some(w) = find(sketch, "wires", &r.curve)
        && let Some(ctrl) = w.get("control").filter(|x| !x.is_null())
    {
        let pts: Vec<V3> = ctrl
            .get("points")
            .and_then(Value::as_array)
            .map(|p| p.iter().filter_map(|x| v3(Some(x))).collect())
            .unwrap_or_default();
        if pts.len() >= 2 {
            let degree = ctrl.get("degree").and_then(Value::as_u64).unwrap_or(3) as usize;
            return bspline_points(&pts, degree, 8);
        }
    }
    let Ok(Some(s)) = curve_segment(sketch, r) else {
        return Vec::new();
    };
    match s.radius {
        Some(_) if s.dir_start.is_some() => {
            let n = (s.length / 1.0).ceil().clamp(2.0, 64.0) as usize;
            (0..=n)
                .filter_map(|k| s.at(k as f64 / n as f64).map(|x| x.0))
                .collect()
        }
        _ => vec![s.start, s.end],
    }
}

/// A sketch curve's ends and length, from its sketch's `sketch.inspect` reply. `Ok(None)` for a
/// curve that can't be a path (an ellipse, a point-less link).
pub fn segment(sketch: &Value, r: &CurveRef) -> Result<Segment> {
    curve_segment(sketch, r)?.ok_or_else(|| {
        Error::invalid(
            "path",
            format!("sketch {} has no curve {}", r.sketch, r.curve),
        )
    })
}

fn curve_segment(sketch: &Value, r: &CurveRef) -> Result<Option<Segment>> {
    let field = "path";
    let plane = sketch
        .get("world_plane")
        .and_then(frame_of)
        .ok_or_else(|| Error::reply("sketch.inspect", "no world_plane in the reply"))?;
    let w2 = |p: V2| plane.world(p);
    let pick = PathPick::Curve(r.clone());
    // A 3D curve first: its ends are world points (a 3D sketch may list it among its curves
    // too, without positions in a plane).
    if let Some(w) = find(sketch, "wires", &r.curve) {
        let missing = || {
            Error::invalid(
                field,
                format!("3D curve {} of sketch {} has no ends", r.curve, r.sketch),
            )
        };
        let a = v3(w.get("start")).ok_or_else(missing)?;
        let b = v3(w.get("end")).ok_or_else(missing)?;
        if let Some(arc) = w.get("arc").filter(|x| !x.is_null()) {
            let radius = arc.get("radius").and_then(Value::as_f64).unwrap_or(0.0);
            let sweep = arc
                .get("sweep_deg")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                .abs()
                .to_radians();
            let mut s = Segment::new(pick, a, b, radius * sweep);
            s.radius = Some(radius);
            s.closed = dist(a, b) < 1e-9;
            // Tangents: square to the radius, in the arc's plane, turning from start to end.
            if let Some(c) = v3(arc.get("center")) {
                let n = unit(cross(sub(a, c), sub(lerp(a, b, 0.5), c)));
                let n = if sweep > std::f64::consts::PI {
                    n.map(|v| scale(v, -1.0))
                } else {
                    n
                };
                if let Some(n) = n {
                    s.dir_start = unit(cross(n, sub(a, c)));
                    s.dir_end = unit(cross(n, sub(b, c)));
                }
            }
            return Ok(Some(s));
        }
        if let Some(ctrl) = w.get("control").filter(|x| !x.is_null()) {
            // A control point spline: the clamped uniform B-spline over its points (cubic, as
            // SolidCraft draws it), so its length is known without measuring the swept bodies.
            let pts: Vec<V3> = ctrl
                .get("points")
                .and_then(Value::as_array)
                .map(|p| p.iter().filter_map(|x| v3(Some(x))).collect())
                .unwrap_or_default();
            if pts.len() >= 2 {
                let degree = ctrl.get("degree").and_then(Value::as_u64).unwrap_or(3) as usize;
                let len = polyline(&bspline_points(&pts, degree, 48));
                return Ok(Some(Segment::new(pick, a, b, len.max(dist(a, b)))));
            }
            return Ok(Some(Segment {
                approximate: true,
                ..Segment::new(pick, a, b, dist(a, b))
            }));
        }
        let points = w.get("points").and_then(Value::as_u64).unwrap_or(2);
        if points <= 2 {
            return Ok(Some(Segment::line(pick, a, b)));
        }
        // A fit spline, or a curve known as points: its chord, for now.
        return Ok(Some(Segment {
            approximate: true,
            ..Segment::new(pick, a, b, dist(a, b))
        }));
    }
    let Some(c) = find(sketch, "curves", &r.curve) else {
        return Ok(None);
    };
    let kind = c.get("type").and_then(Value::as_str).unwrap_or("");
    let missing = || {
        Error::invalid(
            field,
            format!("curve {} of sketch {} is not solved yet", r.curve, r.sketch),
        )
    };
    Ok(Some(match kind {
        "line" => Segment::line(
            pick,
            w2(v2(c.get("start_at")).ok_or_else(missing)?),
            w2(v2(c.get("end_at")).ok_or_else(missing)?),
        ),
        "arc" | "circle" => {
            let cc = v2(c.get("center_at")).ok_or_else(missing)?;
            let r_ = c.get("radius").and_then(Value::as_f64);
            let (s, e, sweep, r_) = if kind == "circle" {
                let r_ = r_.ok_or_else(missing)?;
                let p = [cc[0] + r_, cc[1]];
                (p, p, std::f64::consts::TAU, r_)
            } else {
                let s = v2(c.get("start_at")).ok_or_else(missing)?;
                let e = v2(c.get("end_at")).ok_or_else(missing)?;
                let r_ = r_.unwrap_or_else(|| (s[0] - cc[0]).hypot(s[1] - cc[1]));
                // Sketch arcs run counter-clockwise from start to end.
                let a0 = (s[1] - cc[1]).atan2(s[0] - cc[0]);
                let a1 = (e[1] - cc[1]).atan2(e[0] - cc[0]);
                let mut sweep = (a1 - a0).rem_euclid(std::f64::consts::TAU);
                if sweep < 1e-9 {
                    sweep = std::f64::consts::TAU;
                }
                (s, e, sweep, r_)
            };
            // Counter-clockwise tangent at a point: the radius turned a quarter.
            let tangent = |p: V2| {
                unit(sub(
                    w2([cc[0] - (p[1] - cc[1]), cc[1] + (p[0] - cc[0])]),
                    w2(cc),
                ))
            };
            let mut seg = Segment::new(pick, w2(s), w2(e), r_ * sweep);
            seg.radius = Some(r_);
            seg.closed = kind == "circle";
            seg.dir_start = tangent(s);
            seg.dir_end = tangent(e);
            seg
        }
        "spline" => {
            let pts: Vec<V3> = c
                .get("points_at")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|p| v2(Some(p))).map(w2).collect())
                .unwrap_or_default();
            if pts.len() < 2 {
                return Err(missing());
            }
            let periodic = c.get("periodic").and_then(Value::as_bool) == Some(true);
            let control = c.get("control").and_then(Value::as_bool) == Some(true);
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            let mut len = polyline(&pts);
            if periodic {
                len += dist(b, a);
            }
            if control {
                // Between the chord and the control polygon.
                len = 0.5 * (len + dist(a, b));
            }
            Segment {
                approximate: true,
                closed: periodic,
                ..Segment::new(pick, a, if periodic { a } else { b }, len)
            }
        }
        "conic" => {
            let s = v2(c.get("start_at")).ok_or_else(missing)?;
            let e = v2(c.get("end_at")).ok_or_else(missing)?;
            let apex = v2(c.get("apex_at")).ok_or_else(missing)?;
            let pts = [w2(s), w2(apex), w2(e)];
            Segment {
                approximate: true,
                ..Segment::new(
                    pick,
                    pts[0],
                    pts[2],
                    0.5 * (dist(pts[0], pts[2]) + polyline(&pts)),
                )
            }
        }
        other => {
            return Err(Error::unsupported(format!(
                "a path through a sketch {other} is not supported: use lines, arcs and splines"
            )));
        }
    }))
}

/// A model edge as a path piece, from its `model.edges` entry.
fn edge_segment(body: &str, e: &Value) -> Result<Segment> {
    let index = e.get("index").and_then(Value::as_u64).unwrap_or(0);
    let mid = v3(e.get("mid"))
        .ok_or_else(|| Error::reply("model.edges", "an edge without its middle"))?;
    let (Some(a), Some(b)) = (v3(e.get("start")), v3(e.get("end"))) else {
        return Err(Error::invalid(
            "path",
            format!("edge {index} of {body} has no ends to follow"),
        ));
    };
    let len = e
        .get("length")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| dist(a, mid) + dist(mid, b));
    let pick = PathPick::Edge(EdgeRef {
        body: body.to_string(),
        index,
        point: mid,
    });
    let closed = dist(a, b) < 1e-6 * len.max(1.0);
    if closed {
        let mut s = Segment::new(pick, a, b, len);
        s.closed = true;
        s.radius = Some(dist(a, mid) / 2.0);
        return Ok(s);
    }
    // An arc if its chord fits its length on the circle through its ends and middle.
    if let Some(c) = circumcenter(a, mid, b) {
        let r = dist(a, c);
        let chord = 2.0 * r * (len / (2.0 * r)).sin();
        if (chord - dist(a, b)).abs() < 0.01 * dist(a, b) {
            let n = unit(cross(sub(a, c), sub(mid, c)));
            let mut s = Segment::new(pick, a, b, len);
            s.radius = Some(r);
            if let Some(n) = n {
                s.dir_start = unit(cross(n, sub(a, c)));
                s.dir_end = unit(cross(n, sub(b, c)));
            }
            return Ok(s);
        }
    }
    if (len - dist(a, b)).abs() < 1e-6 * len.max(1.0) {
        return Ok(Segment {
            length: len,
            ..Segment::line(pick, a, b)
        });
    }
    Ok(Segment {
        approximate: true,
        ..Segment::new(pick, a, b, len)
    })
}

impl Path {
    /// The picked pieces as one path. `follow`: carry on along connected curves of the same
    /// sketches past the picked ones, to where the run branches or ends.
    pub fn resolve(h: &mut dyn Host, picks: &[PathPick], follow: bool) -> Result<Path> {
        if picks.is_empty() {
            return Err(Error::invalid(
                "path",
                "pick the curves or edges the cable follows",
            ));
        }
        if picks.len() > 1000 {
            return Err(Error::invalid("path", "a path has at most 1000 pieces"));
        }
        let curves: Vec<&CurveRef> = picks
            .iter()
            .filter_map(|p| {
                if let PathPick::Curve(c) = p {
                    Some(c)
                } else {
                    None
                }
            })
            .collect();
        let edges: Vec<&EdgeRef> = picks
            .iter()
            .filter_map(|p| {
                if let PathPick::Edge(e) = p {
                    Some(e)
                } else {
                    None
                }
            })
            .collect();
        let mut seen = BTreeSet::new();
        for p in picks {
            if !seen.insert(serde_json::to_string(&p.along()).unwrap_or_default()) {
                return Err(Error::invalid(
                    "path",
                    format!("{} is picked twice", p.name()),
                ));
            }
        }
        if !curves.is_empty() && !edges.is_empty() {
            return Err(Error::invalid(
                "path",
                "pick sketch curves or model edges for the path, not both: SolidCraft sweeps along one or the other",
            ));
        }
        if !edges.is_empty() {
            let body = &edges[0].body;
            if let Some(o) = edges.iter().find(|e| &e.body != body) {
                return Err(Error::invalid(
                    "path",
                    format!("a path of edges stays on one body: {} and {}", body, o.body),
                ));
            }
            let list = h.run("model.edges", &json!({"body": body}))?;
            let all = list
                .get("edges")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let segments = edges
                .iter()
                .map(|e| {
                    let v = all
                        .iter()
                        .find(|x| x.get("index").and_then(Value::as_u64) == Some(e.index))
                        .ok_or_else(|| {
                            Error::invalid("path", format!("{} has no edge {}", e.body, e.index))
                        })?;
                    edge_segment(body, v)
                })
                .collect::<Result<Vec<_>>>()?;
            return Path::chain(segments, JOINT_3D);
        }
        let sketches = inspect_sketches(h, curves.iter().map(|p| p.sketch))?;
        let segments = curves
            .iter()
            .map(|p| segment(&sketches[&p.sketch], p))
            .collect::<Result<Vec<_>>>()?;
        let tol = if segments.iter().any(|s| is_wire(&sketches, &s.pick)) {
            JOINT_3D
        } else {
            JOINT_PLANAR
        };
        let mut path = Path::chain(segments, tol)?;
        if follow && !path.is_closed() {
            path.follow(&sketches)?;
        }
        Ok(path)
    }

    /// Put the pieces end to end, whatever order they were picked in. End A is a free end of the
    /// first-picked piece when it has one (pick the end piece first to choose it), otherwise
    /// the free end of whichever end piece was picked first.
    pub fn chain(segments: Vec<Segment>, tol: f64) -> Result<Path> {
        let n = segments.len();
        if let Some(s) = segments.iter().find(|s| s.length <= 1e-9) {
            return Err(Error::invalid(
                "path",
                format!("{} has no length", s.pick.name()),
            ));
        }
        if n > 1
            && let Some(s) = segments.iter().find(|s| s.closed)
        {
            return Err(Error::invalid(
                "path",
                format!(
                    "{} is closed (a circle): it can only be a path on its own",
                    s.pick.name()
                ),
            ));
        }
        // Each end's neighbors: (piece, its end 0 = start / 1 = end).
        let ends = |i: usize, k: usize| {
            if k == 0 {
                segments[i].start
            } else {
                segments[i].end
            }
        };
        let mut touch: Vec<[Vec<(usize, usize)>; 2]> = vec![[Vec::new(), Vec::new()]; n];
        #[allow(clippy::needless_range_loop)]
        for i in 0..n {
            for k in 0..2 {
                for j in 0..n {
                    for l in 0..2 {
                        if i != j && dist(ends(i, k), ends(j, l)) <= tol {
                            touch[i][k].push((j, l));
                        }
                    }
                }
                if touch[i][k].len() > 1 {
                    let p = ends(i, k);
                    return Err(Error::invalid(
                        "path",
                        format!(
                            "the path branches at ({:.2}, {:.2}, {:.2}): pick one run of curves, without side branches",
                            p[0], p[1], p[2]
                        ),
                    ));
                }
            }
        }
        // Where to start: a free end, preferring the earliest-picked piece that has one.
        let free = |i: usize| (0..2).find(|&k| touch[i][k].is_empty());
        // A ring has none: it starts where the first piece starts.
        let (first, k0) = (0..n)
            .find_map(|i| free(i).map(|k| (i, k)))
            .unwrap_or_default();
        let mut order: Vec<Segment> = Vec::with_capacity(n);
        let mut used = vec![false; n];
        let (mut i, mut entry_end) = (first, k0);
        loop {
            used[i] = true;
            let mut s = segments[i].clone();
            s.reversed = entry_end == 1;
            order.push(s);
            let exit_end = 1 - entry_end;
            match touch[i][exit_end].first() {
                Some(&(j, l)) if !used[j] => {
                    i = j;
                    entry_end = l;
                }
                _ => break,
            }
        }
        if order.len() < n {
            // Not one run: say how far the nearest stray piece is from it.
            let stray = (0..n).find(|&j| !used[j]).unwrap_or(0);
            let gap = order
                .iter()
                .flat_map(|s| [s.start, s.end])
                .flat_map(|p| [dist(p, segments[stray].start), dist(p, segments[stray].end)])
                .fold(f64::INFINITY, f64::min);
            return Err(Error::invalid(
                "path",
                format!(
                    "{} doesn't join the rest end to end: it is {gap:.4} mm from the nearest end (SolidCraft joins ends within {tol} mm: constrain them coincident)",
                    segments[stray].pick.name()
                ),
            ));
        }
        Ok(Path {
            segments: order,
            followed: 0,
            tol,
        })
    }

    /// Carry the path on from each free end along the curves of the picked sketches, as long as
    /// exactly one curve continues it (no branch), and that curve is not construction geometry.
    fn follow(&mut self, sketches: &Sketches) -> Result<()> {
        let mut candidates: Vec<Segment> = Vec::new();
        for (id, sk) in sketches {
            let ids = ["curves", "wires"]
                .iter()
                .flat_map(|k| {
                    sk.get(*k)
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                })
                .filter(|c| c.get("construction").and_then(Value::as_bool) != Some(true))
                .filter_map(|c| c.get("id").and_then(Value::as_str).map(String::from));
            for cid in ids {
                let r = CurveRef {
                    sketch: *id,
                    curve: cid,
                };
                if self
                    .segments
                    .iter()
                    .any(|s| s.pick == PathPick::Curve(r.clone()))
                    || candidates
                        .iter()
                        .any(|c| c.pick == PathPick::Curve(r.clone()))
                {
                    continue;
                }
                if let Ok(Some(seg)) = curve_segment(sk, &r)
                    && !seg.closed
                    && seg.length > 1e-9
                {
                    candidates.push(seg);
                }
            }
        }
        let tol = self.tol;
        let mut added = 0;
        for at_end in [true, false] {
            loop {
                let tip = if at_end { self.end() } else { self.start() };
                // Every curve (picked or not) with an end here other than the path's own piece.
                let here: Vec<usize> = (0..candidates.len())
                    .filter(|&j| {
                        dist(candidates[j].start, tip) <= tol || dist(candidates[j].end, tip) <= tol
                    })
                    .collect();
                if here.len() != 1 || self.segments.len() + added >= 1000 {
                    break;
                }
                let mut s = candidates.remove(here[0]);
                if at_end {
                    s.reversed = dist(s.end, tip) <= tol;
                    self.segments.push(s);
                } else {
                    // Prepended: it runs into the old start.
                    s.reversed = dist(s.start, tip) <= tol;
                    self.segments.insert(0, s);
                }
                added += 1;
                if self.is_closed() {
                    break;
                }
            }
        }
        self.followed = added;
        Ok(())
    }

    /// Run the path the other way: end A becomes end B.
    pub fn reverse(&mut self) {
        self.segments.reverse();
        self.segments.iter_mut().for_each(Segment::flip);
    }

    pub fn length(&self) -> f64 {
        self.segments.iter().map(|s| s.length).sum()
    }

    pub fn is_closed(&self) -> bool {
        (self.segments.len() == 1 && self.segments[0].closed)
            || (self.segments.len() > 1 && dist(self.start(), self.end()) <= self.tol)
    }

    pub fn has_estimates(&self) -> bool {
        self.segments.iter().any(|s| s.approximate)
    }

    pub fn is_edges(&self) -> bool {
        matches!(self.segments[0].pick, PathPick::Edge(_))
    }

    /// End A: where the path starts.
    pub fn start(&self) -> V3 {
        self.segments[0].entry()
    }
    /// End B: where it ends.
    pub fn end(&self) -> V3 {
        self.segments[self.segments.len() - 1].exit()
    }
    pub fn endpoint(&self, end: End) -> V3 {
        match end {
            End::A => self.start(),
            End::B => self.end(),
        }
    }

    /// The first piece and its `t` at end A: where the profile sketch goes.
    pub fn start_ref(&self) -> (PathPick, f64) {
        let s = &self.segments[0];
        (s.pick.clone(), if s.reversed { 1.0 } else { 0.0 })
    }

    /// The pieces in path order, end A first, as a cable record keeps them: resolving them
    /// again gives the same path.
    pub fn picks(&self) -> Vec<PathPick> {
        self.segments.iter().map(|s| s.pick.clone()).collect()
    }

    /// The path arguments of `solid.sweep`: curves in order, or a body's edges.
    pub fn sweep_args(&self) -> Value {
        match &self.segments[0].pick {
            PathPick::Edge(e) => json!({
                "path_body": e.body,
                "path_edges": self.segments.iter().filter_map(|s| if let PathPick::Edge(e) = &s.pick { Some(e.point) } else { None }).collect::<Vec<_>>(),
            }),
            PathPick::Curve(c) => json!({
                "path_sketch": c.sketch,
                "path": self.segments.iter().filter_map(|s| if let PathPick::Curve(c) = &s.pick { Some(c.to_json()) } else { None }).collect::<Vec<_>>(),
            }),
        }
    }

    /// Bends too tight for a cable `outside` mm across: its walls would cross themselves.
    pub fn check_bends(&self, outside: f64) -> Result<()> {
        let need = outside / 2.0;
        for s in &self.segments {
            if let Some(r) = s.radius
                && r <= need * 1.02
            {
                return Err(Error::invalid(
                    "path",
                    format!(
                        "{} bends at a {r:.2} mm radius, too tight for this {outside:.2} mm cable: give it a radius over {:.2} mm (cables like 4-6x their size, {:.0} mm or more)",
                        s.pick.name(),
                        need * 1.02,
                        4.0 * outside
                    ),
                ));
            }
        }
        Ok(())
    }

    /// The sharp corners where pieces meet, which the sweep mitres: where they are and how far
    /// they turn (degrees).
    pub fn corners(&self) -> Vec<(V3, f64)> {
        let mut out = Vec::new();
        let n = self.segments.len();
        let joints = if self.is_closed() && n > 1 {
            n
        } else {
            n.saturating_sub(1)
        };
        for i in 0..joints {
            let (a, b) = (&self.segments[i], &self.segments[(i + 1) % n]);
            if let (Some(u), Some(v)) = (a.exit_dir(), b.entry_dir()) {
                let turn = dot(u, v).clamp(-1.0, 1.0).acos();
                if turn > CORNER {
                    out.push((a.exit(), turn.to_degrees()));
                }
            }
        }
        out
    }

    /// With the real total length known, scale the estimated (spline) lengths to match.
    /// Returns the correction factor applied to them (1 when nothing changed).
    pub fn calibrate(&mut self, exact_total: f64) -> f64 {
        let exact: f64 = self
            .segments
            .iter()
            .filter(|s| !s.approximate)
            .map(|s| s.length)
            .sum();
        let approx: f64 = self
            .segments
            .iter()
            .filter(|s| s.approximate)
            .map(|s| s.length)
            .sum();
        if approx <= 0.0 || exact_total <= exact {
            return 1.0;
        }
        let k = (exact_total - exact) / approx;
        if !(0.2..=5.0).contains(&k) {
            return 1.0;
        }
        for s in self.segments.iter_mut().filter(|s| s.approximate) {
            s.length *= k;
            s.approximate = false;
        }
        k
    }

    /// The piece and its `t` `d` mm along the path from `end`.
    pub fn locate(&self, end: End, d: f64) -> (PathPick, f64) {
        let total = self.length();
        let mut along = match end {
            End::A => d,
            End::B => total - d,
        }
        .clamp(0.0, total);
        for (i, s) in self.segments.iter().enumerate() {
            if along <= s.length || i == self.segments.len() - 1 {
                return (s.pick.clone(), s.t_at(along));
            }
            along -= s.length;
        }
        unreachable!("a path has a piece")
    }

    /// An estimate of the point `d` mm from `end`, for checks: exact on lines.
    pub fn point_near(&self, end: End, d: f64) -> V3 {
        let total = self.length();
        let mut along = match end {
            End::A => d,
            End::B => total - d,
        }
        .clamp(0.0, total);
        for s in &self.segments {
            if along <= s.length {
                return lerp(s.entry(), s.exit(), along / s.length);
            }
            along -= s.length;
        }
        self.end()
    }
}

fn is_wire(sketches: &Sketches, p: &PathPick) -> bool {
    match p {
        PathPick::Curve(c) => sketches
            .get(&c.sketch)
            .is_some_and(|sk| find(sk, "wires", &c.curve).is_some()),
        PathPick::Edge(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cref(sketch: u64, id: &str) -> PathPick {
        PathPick::Curve(CurveRef {
            sketch,
            curve: id.into(),
        })
    }

    fn line(sketch: u64, id: &str, a: V3, b: V3) -> Segment {
        Segment::line(cref(sketch, id), a, b)
    }

    fn ids(p: &Path) -> Vec<String> {
        p.segments
            .iter()
            .map(|s| {
                if let PathPick::Curve(c) = &s.pick {
                    c.curve.clone()
                } else {
                    "edge".into()
                }
            })
            .collect()
    }

    #[test]
    fn chains_curves_drawn_either_way() {
        // An L: the first line drawn toward the corner, the second drawn back to it.
        let p = Path::chain(
            vec![
                line(1, "a", [0.0, 0.0, 0.0], [10.0, 0.0, 0.0]),
                line(1, "b", [10.0, 5.0, 0.0], [10.0, 0.0, 0.0]),
            ],
            1e-5,
        )
        .unwrap();
        assert!(!p.segments[0].reversed && p.segments[1].reversed);
        assert_eq!(p.start(), [0.0, 0.0, 0.0]);
        assert_eq!(p.end(), [10.0, 5.0, 0.0]);
        // The first line drawn away from the corner.
        let p = Path::chain(
            vec![
                line(1, "a", [10.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
                line(1, "b", [10.0, 0.0, 0.0], [10.0, 5.0, 0.0]),
            ],
            1e-5,
        )
        .unwrap();
        assert!(p.segments[0].reversed && !p.segments[1].reversed);
        assert_eq!(p.start(), [0.0, 0.0, 0.0]);
        assert_eq!(p.start_ref().1, 1.0);
        assert!((p.length() - 15.0).abs() < 1e-12);
        // A right angle is a corner the sweep mitres.
        let c = p.corners();
        assert_eq!(c.len(), 1);
        assert!((c[0].1 - 90.0).abs() < 1e-9 && c[0].0 == [10.0, 0.0, 0.0]);
    }

    #[test]
    fn chains_picks_in_any_order() {
        // A run of four lines along X, picked out of order.
        let run = |id: &str, x0: f64, x1: f64| line(1, id, [x0, 0.0, 0.0], [x1, 0.0, 0.0]);
        // The second piece picked first: end A is the free end of the first end piece picked.
        let p = Path::chain(
            vec![
                run("b", 10.0, 20.0),
                run("d", 40.0, 30.0),
                run("a", 0.0, 10.0),
                run("c", 20.0, 30.0),
            ],
            1e-5,
        )
        .unwrap();
        assert_eq!(
            ids(&p),
            ["d", "c", "b", "a"],
            "starts from d, the first end piece picked"
        );
        assert_eq!(p.start(), [40.0, 0.0, 0.0]);
        assert_eq!(p.end(), [0.0, 0.0, 0.0]);
        // The end piece picked first: its free end is A.
        let p = Path::chain(
            vec![
                run("a", 0.0, 10.0),
                run("c", 20.0, 30.0),
                run("b", 10.0, 20.0),
            ],
            1e-5,
        )
        .unwrap();
        assert_eq!(ids(&p), ["a", "b", "c"]);
        let mut q = p.clone();
        q.reverse();
        assert_eq!(ids(&q), ["c", "b", "a"]);
        assert_eq!(q.start(), [30.0, 0.0, 0.0]);
        assert!(q.corners().is_empty());
    }

    #[test]
    fn refuses_gaps_branches_and_repeats() {
        let r = Path::chain(
            vec![
                line(1, "a", [0.0; 3], [10.0, 0.0, 0.0]),
                line(1, "b", [10.001, 0.0, 0.0], [20.0, 0.0, 0.0]),
            ],
            1e-5,
        );
        match r {
            Err(Error::Invalid { reason, .. }) => assert!(reason.contains("0.0010 mm"), "{reason}"),
            other => panic!("{other:?}"),
        }
        // The same gap is fine with a 3D curve's tolerance.
        assert!(
            Path::chain(
                vec![
                    line(1, "a", [0.0; 3], [10.0, 0.0, 0.0]),
                    line(1, "b", [10.0005, 0.0, 0.0], [20.0, 0.0, 0.0])
                ],
                1e-3
            )
            .is_ok()
        );
        let t = Path::chain(
            vec![
                line(1, "a", [0.0; 3], [10.0, 0.0, 0.0]),
                line(1, "b", [10.0, 0.0, 0.0], [20.0, 0.0, 0.0]),
                line(1, "c", [10.0, 0.0, 0.0], [10.0, 9.0, 0.0]),
            ],
            1e-5,
        );
        assert!(
            matches!(t, Err(Error::Invalid { ref reason, .. }) if reason.contains("branches")),
            "{t:?}"
        );
    }

    #[test]
    fn a_ring_is_closed() {
        let sq = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
        ];
        let segs = (0..4)
            .map(|i| line(1, &format!("s{i}"), sq[i], sq[(i + 1) % 4]))
            .collect();
        let p = Path::chain(segs, 1e-5).unwrap();
        assert!(p.is_closed());
        assert_eq!(p.corners().len(), 4);
    }

    #[test]
    fn locates_along_the_path() {
        let p = Path::chain(
            vec![
                line(1, "a", [10.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
                line(2, "b", [10.0, 0.0, 0.0], [10.0, 30.0, 0.0]),
            ],
            1e-5,
        )
        .unwrap();
        // End A is the free end of the first pick, x = 0: 4 mm from it is on "a", which runs
        // backwards: t = 1 - 0.4.
        let (c, t) = p.locate(End::A, 4.0);
        assert_eq!(c, cref(1, "a"));
        assert!((t - 0.6).abs() < 1e-12);
        // 6 mm from B: on the second line, 24 of its 30 mm in.
        let (c, t) = p.locate(End::B, 6.0);
        assert_eq!(c, cref(2, "b"));
        assert!((t - 0.8).abs() < 1e-12);
        assert!(dist(p.point_near(End::B, 6.0), [10.0, 24.0, 0.0]) < 1e-9);
    }

    #[test]
    fn calibrates_only_estimates() {
        let mut s = line(1, "s", [0.0; 3], [10.0, 0.0, 0.0]);
        s.approximate = true;
        let mut p = Path::chain(vec![line(1, "a", [-5.0, 0.0, 0.0], [0.0; 3]), s], 1e-5).unwrap();
        let k = p.calibrate(16.0);
        assert!((k - 1.1).abs() < 1e-12);
        assert!((p.length() - 16.0).abs() < 1e-12);
        assert!((p.segments[0].length - 5.0).abs() < 1e-12);
    }

    #[test]
    fn reads_inspect_replies() {
        let sketch = json!({
            "world_plane": {"origin": [0, 0, 5], "x_dir": [1, 0, 0], "y_dir": [0, 1, 0]},
            "curves": [
                {"id": "c1", "type": "line", "start": "p1", "end": "p2", "start_at": [0, 0], "end_at": [30, 40], "construction": false},
                {"id": "c2", "type": "arc", "center": "p3", "start": "p2", "end": "p4", "center_at": [30, 30], "start_at": [30, 40], "end_at": [20, 30], "radius": 10, "construction": false},
                {"id": "c3", "type": "line", "start_at": [0, 0], "end_at": [1, 0], "construction": true}
            ],
            "wires": [
                {"id": "w1", "points": 2, "start": [0, 0, 0], "end": [0, 0, 12], "arc": null}
            ]
        });
        let l = segment(
            &sketch,
            &CurveRef {
                sketch: 1,
                curve: "c1".into(),
            },
        )
        .unwrap();
        assert_eq!(l.end, [30.0, 40.0, 5.0]);
        assert!((l.length - 50.0).abs() < 1e-12);
        let a = segment(
            &sketch,
            &CurveRef {
                sketch: 1,
                curve: "c2".into(),
            },
        )
        .unwrap();
        assert!(
            (a.length - 10.0 * std::f64::consts::FRAC_PI_2).abs() < 1e-9,
            "{}",
            a.length
        );
        assert_eq!(a.radius, Some(10.0));
        // Counter-clockwise from the top of the circle: heading -X, ending heading -Y.
        assert!(
            dist(a.dir_start.unwrap(), [-1.0, 0.0, 0.0]) < 1e-9
                && dist(a.dir_end.unwrap(), [0.0, -1.0, 0.0]) < 1e-9
        );
        // The line ends where the arc starts, heading up and right; the arc leaves heading -X:
        // a corner.
        let p = Path::chain(vec![l.clone(), a], 1e-5).unwrap();
        assert_eq!(p.corners().len(), 1);
        // Construction curves can be a path.
        assert!(
            segment(
                &sketch,
                &CurveRef {
                    sketch: 1,
                    curve: "c3".into()
                }
            )
            .is_ok()
        );
        let w = segment(
            &sketch,
            &CurveRef {
                sketch: 1,
                curve: "w1".into(),
            },
        )
        .unwrap();
        assert!((w.length - 12.0).abs() < 1e-12 && !w.approximate);
        assert!(
            segment(
                &sketch,
                &CurveRef {
                    sketch: 1,
                    curve: "nope".into()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn reads_edges() {
        // A quarter arc edge of radius 5.
        let r = 5.0_f64;
        let e = json!({"index": 2, "mid": [r / 2f64.sqrt(), r / 2f64.sqrt(), 0], "length": r * std::f64::consts::FRAC_PI_2, "start": [r, 0, 0], "end": [0, r, 0]});
        let s = edge_segment("Tube", &e).unwrap();
        assert!((s.radius.unwrap() - r).abs() < 1e-9);
        assert!(
            dist(s.dir_start.unwrap(), [0.0, 1.0, 0.0]) < 1e-9,
            "{:?}",
            s.dir_start
        );
        let e = json!({"index": 3, "mid": [5, 0, 0], "length": 10, "start": [0, 0, 0], "end": [10, 0, 0]});
        let s = edge_segment("Tube", &e).unwrap();
        assert!(s.radius.is_none() && !s.approximate);
        assert_eq!(s.pick.along(), json!({"edge": [5.0, 0.0, 0.0]}));
    }

    #[test]
    fn bends_too_tight() {
        let mut a = line(1, "a", [0.0; 3], [1.0, 0.0, 0.0]);
        a.radius = Some(2.0);
        let p = Path::chain(vec![a], 1e-5).unwrap();
        assert!(p.check_bends(3.9).is_ok());
        assert!(matches!(p.check_bends(4.0), Err(Error::Invalid { .. })));
    }

    #[test]
    fn reads_picks() {
        let r = PathPick::from_pick(
            &json!({"type": "external_sketch_curve", "sketch": 4, "id": "c7"}),
            "path",
        )
        .unwrap();
        assert_eq!(r, cref(4, "c7"));
        assert_eq!(PathPick::from_pick(&r.to_pick(), "path").unwrap(), r);
        let e = PathPick::from_pick(
            &json!({"type": "edge", "body": "B", "index": 1, "point": [1, 2, 3]}),
            "path",
        )
        .unwrap();
        assert!(matches!(e, PathPick::Edge(ref x) if x.body == "B" && x.index == 1));
        assert!(
            PathPick::from_pick(&json!({"type": "face", "body": "B", "index": 1}), "path").is_err()
        );
        // A record from before edges reads as curves.
        let old: Vec<PathPick> =
            serde_json::from_value(json!([{"sketch": 2, "curve": "w1"}])).unwrap();
        assert_eq!(old, vec![cref(2, "w1")]);
    }
}
