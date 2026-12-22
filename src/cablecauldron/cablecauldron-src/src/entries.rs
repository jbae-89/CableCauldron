//! Insert Wire and Sample Cables.

use crate::cable::{self, shapes_for};
use crate::catalog::{CableSpec, CableType, Shape, Strip};
use crate::geom::{V3, add, circumcenter, cross, dist, dot, lerp, scale, sub, unit};
use crate::host::{Error, Host, Result};
use crate::layout::Section;
use crate::path::{CurveRef, PathPick, inspect_sketches};
use crate::route;
use crate::store::Document;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn v3(v: Option<&Value>) -> Option<V3> {
    let a = v?.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

/// Where a wire ends for one pick, and which way it leaves there, when the pick says: a planar
/// face's outward normal; a hole's or pin's axis (a circular edge, a cylinder, a sketch circle),
/// either way along it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WireEnd {
    pub at: V3,
    /// Leaves this way.
    pub out: Option<V3>,
    /// `out` is an axis: either way along it does.
    pub either_way: bool,
}

impl WireEnd {
    fn point(at: V3) -> WireEnd {
        WireEnd {
            at,
            out: None,
            either_way: false,
        }
    }
    fn axis(at: V3, axis: Option<V3>) -> WireEnd {
        WireEnd {
            at,
            out: axis,
            either_way: true,
        }
    }
    /// The way out, an axis turned toward `toward`.
    pub fn way(&self, toward: V3) -> Option<V3> {
        let d = self.out?;
        Some(if self.either_way && dot(d, sub(toward, self.at)) < 0.0 {
            scale(d, -1.0)
        } else {
            d
        })
    }
}

/// The end a wire makes at one pick: a sketch point; a circle's or arc's center (sketch or
/// model edge); a straight edge's nearer end, or its middle when picked near it; a face's
/// center (on the axis, for a cylinder).
pub fn pick_end(h: &mut dyn Host, pick: &Value) -> Result<WireEnd> {
    let field = "ends";
    let kind = pick.get("type").and_then(Value::as_str).unwrap_or("");
    let at = v3(pick.get("point"));
    match kind {
        // An end placed back from its contacts (Insert Wire): there, leaving that way.
        "placed" => {
            let at = at.ok_or_else(|| Error::invalid(field, "a placed end needs its point"))?;
            Ok(WireEnd {
                at,
                out: v3(pick.get("out")),
                either_way: false,
            })
        }
        "external_sketch_point" | "sketch_point" | "external_sketch_curve" | "sketch_curve" => {
            let sketch = pick
                .get("sketch")
                .and_then(Value::as_u64)
                .ok_or_else(|| Error::invalid(field, "a sketch pick needs its sketch"))?;
            let id = pick
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::invalid(field, "a sketch pick needs its id"))?;
            let sk = inspect_sketches(h, [sketch])?
                .remove(&sketch)
                .unwrap_or(Value::Null);
            let point_world = |pid: &str| -> Option<V3> {
                sk.get("points")?
                    .as_array()?
                    .iter()
                    .find(|p| p.get("id").and_then(Value::as_str) == Some(pid))
                    .and_then(|p| v3(p.get("world")))
            };
            if kind.ends_with("point") {
                return point_world(id).map(WireEnd::point).ok_or_else(|| {
                    Error::invalid(field, format!("sketch {sketch} has no point {id}"))
                });
            }
            // A 3D curve: its middle, or an arc's center.
            if let Some(w) = sk.get("wires").and_then(Value::as_array).and_then(|a| {
                a.iter()
                    .find(|c| c.get("id").and_then(Value::as_str) == Some(id))
            }) {
                if let Some(c) = w.get("arc").and_then(|a| v3(a.get("center"))) {
                    return Ok(WireEnd::point(c));
                }
                return match (v3(w.get("start")), v3(w.get("end"))) {
                    (Some(a), Some(b)) => Ok(WireEnd::point(lerp(a, b, 0.5))),
                    _ => Err(Error::invalid(field, "that 3D curve has no ends")),
                };
            }
            let curve = sk
                .get("curves")
                .and_then(Value::as_array)
                .and_then(|a| {
                    a.iter()
                        .find(|c| c.get("id").and_then(Value::as_str) == Some(id))
                })
                .ok_or_else(|| {
                    Error::invalid(field, format!("sketch {sketch} has no curve {id}"))
                })?;
            let ty = curve.get("type").and_then(Value::as_str).unwrap_or("");
            let p = |k: &str| curve.get(k).and_then(Value::as_str).and_then(point_world);
            let normal = sk
                .get("world_plane")
                .and_then(crate::path::frame_of)
                .map(|f| f.normal());
            match ty {
                "circle" | "arc" => p("center")
                    .map(|c| WireEnd::axis(c, normal))
                    .ok_or_else(|| Error::invalid(field, "that circle's center is not solved")),
                "line" => match (p("start"), p("end")) {
                    (Some(a), Some(b)) => Ok(WireEnd::point(lerp(a, b, 0.5))),
                    _ => Err(Error::invalid(field, "that line's ends are not solved")),
                },
                other => Err(Error::invalid(
                    field,
                    format!("pick a point, circle, arc or line, not a {other}"),
                )),
            }
        }
        "edge" => {
            let (_, edge) = find_edge(h, pick)?;
            edge_end(&edge, at).ok_or_else(|| {
                Error::invalid(field, "that edge has no points to place a wire end on")
            })
        }
        "face" => {
            let (_, face) = find_face(h, pick)?;
            let mut end =
                face_end(&face).ok_or_else(|| Error::invalid(field, "that face has no center"))?;
            // On a broad flat face (a board, a plate: not a terminal's entry), where it was
            // picked: a pad on a circuit board is not at the board's middle.
            if let (Some(p), Some(n)) = (at, end.out)
                && face.get("cylinder").is_none_or(Value::is_null)
                && face
                    .get("area")
                    .and_then(Value::as_f64)
                    .is_some_and(|a| a > BROAD_FACE)
            {
                end.at = sub(p, scale(n, dot(sub(p, end.at), n)));
            }
            // The bottom of a hole (a clamp's entry, picked inside it): the wire comes to it from
            // the hole's mouth, so its end is there; a ferrule then goes on in (see
            // `cable::insert_depth_at`).
            if let (Some(n), Some(body)) = (end.out, pick.get("body").and_then(Value::as_str)) {
                let d = hole_mouth(h, body, end.at, n)?;
                if d > 0.5 {
                    end.at = add(end.at, scale(n, d));
                }
            }
            Ok(end)
        }
        "" => Err(Error::invalid(field, "a pick without a type")),
        other => Err(Error::invalid(
            field,
            format!("pick sketch points, edges or faces, not a {other}"),
        )),
    }
}

/// A face picked on a thin blade (a solder tab, a spade terminal): the wire is laid along the
/// blade and leaves past its free end, as it's soldered there, not square off its flat side
/// (which runs it straight into the next tab). Any other pick: as it is.
pub fn tab_exit(h: &mut dyn Host, pick: &Value, end: WireEnd, r: f64) -> Result<WireEnd> {
    let (Some(n), Some("face"), Some(body)) = (
        end.out,
        pick.get("type").and_then(Value::as_str),
        pick.get("body").and_then(Value::as_str),
    ) else {
        return Ok(end);
    };
    // A body that's there (and solid where picked): else as it is.
    let here = h.run("inspect.measure", &json!({"names_only": true, "within": {"min": end.at.map(|x| x - 0.5), "max": end.at.map(|x| x + 0.5)}}))?;
    if !here
        .get("bodies")
        .and_then(Value::as_array)
        .is_some_and(|a| {
            a.iter()
                .any(|b| b.get("name").and_then(Value::as_str) == Some(body))
        })
    {
        return Ok(end);
    }
    let Some((_, lo, hi)) = cable::body_boxes(h, &[body.to_string()])?.remove(body) else {
        return Ok(end);
    };
    let dims = sub(hi, lo);
    let along = |a: V3| (0..3).map(|k| a[k].abs() * dims[k]).sum::<f64>();
    let thick = along(n);
    // The long way across the face.
    let axes: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let Some(long) = axes
        .iter()
        .copied()
        .filter(|a| dot(*a, n).abs() < 0.1)
        .max_by(|a, b| along(*a).total_cmp(&along(*b)))
    else {
        return Ok(end);
    };
    // A tab: thin, longer than it's thick, and small (a panel or a sheet is thin too, but a wire
    // goes square into that).
    if thick > 2.5 || along(long) < 2.5 * thick.max(0.5) || along(long) > 15.0 {
        return Ok(end);
    }
    // Its free end: the end with nothing beyond it.
    let center: V3 = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
    let beside = add(end.at, scale(n, r + 0.2));
    let mut free = Vec::new();
    for s in [1.0, -1.0] {
        let dir = scale(long, s);
        let past = dot(sub(center, beside), dir) + along(long) / 2.0 + r + 1.0;
        let q = add(beside, scale(dir, past));
        let box_ = json!({"min": q.map(|x| x - r), "max": q.map(|x| x + r)});
        let near = h.run(
            "inspect.measure",
            &json!({"names_only": true, "within": box_}),
        )?;
        if near
            .get("bodies")
            .and_then(Value::as_array)
            .is_none_or(|a| a.is_empty())
        {
            free.push(dir);
        }
    }
    // Both free: toward the origin; neither: as picked.
    let Some(dir) = (match free.as_slice() {
        [one] => Some(*one),
        [a, b] => Some(
            if dot(*a, scale(beside, -1.0)) >= dot(*b, scale(beside, -1.0)) {
                *a
            } else {
                *b
            },
        ),
        _ => None,
    }) else {
        return Ok(end);
    };
    Ok(WireEnd {
        at: beside,
        out: Some(dir),
        either_way: false,
    })
}

/// The faces picked under "Route along": each as a point on it, its normal (out of its part)
/// and its part's box, for the grid to run along.
pub fn route_planes(h: &mut dyn Host, p: &Value) -> Result<Vec<(V3, V3, V3, V3)>> {
    let mut out = Vec::new();
    for pick in p
        .get("route_along")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(body) = pick.get("body").and_then(Value::as_str) else {
            continue;
        };
        let (_, face) = find_face(h, pick)?;
        let (Some(c), Some(n)) = (v3(face.get("centroid")), v3(face.get("plane_normal"))) else {
            return Err(Error::invalid(
                "route_along",
                "pick flat faces to run along",
            ));
        };
        let Some((_, lo, hi)) = cable::body_boxes(h, &[body.to_string()])?.remove(body) else {
            continue;
        };
        out.push((c, n, lo, hi));
    }
    Ok(out)
}

/// A picked flat face, as the grid runs along one: a point on it, its normal, its part's box.
fn flat_face(h: &mut dyn Host, pick: &Value) -> Result<Option<(V3, V3, V3, V3)>> {
    if pick.get("type").and_then(Value::as_str) != Some("face") {
        return Ok(None);
    }
    let Some(body) = pick.get("body").and_then(Value::as_str) else {
        return Ok(None);
    };
    let (_, face) = find_face(h, pick)?;
    if face.get("cylinder").is_some_and(|c| !c.is_null()) {
        return Ok(None);
    }
    let (Some(c), Some(n)) = (
        v3(face.get("centroid")),
        v3(face.get("plane_normal")).and_then(unit),
    ) else {
        return Ok(None);
    };
    let Some((_, lo, hi)) = cable::body_boxes(h, &[body.to_string()])?.remove(body) else {
        return Ok(None);
    };
    Ok(Some((c, n, lo, hi)))
}

/// A conductor's contact: as [`pick_end`], but a face that more than one of `all` picked is
/// taken where each was picked (several contacts on one face), not at its center for each.
pub fn pick_contact(h: &mut dyn Host, pick: &Value, all: &[Option<Value>]) -> Result<WireEnd> {
    let key = |v: &Value| {
        (
            v.get("type").cloned(),
            v.get("body").cloned(),
            v.get("index").cloned(),
        )
    };
    let shared = pick.get("type").and_then(Value::as_str) == Some("face")
        && all.iter().flatten().filter(|t| key(t) == key(pick)).count() > 1;
    let mut end = pick_end(h, pick)?;
    if shared && let (Some(at), Some(n)) = (v3(pick.get("point")), end.out) {
        // On the face's plane, under the point picked.
        end.at = crate::geom::sub(
            at,
            crate::geom::scale(n, crate::geom::dot(crate::geom::sub(at, end.at), n)),
        );
    }
    Ok(end)
}

/// The model edge picked, with its body: by index, else the one whose middle is nearest the
/// point picked.
fn find_edge(h: &mut dyn Host, pick: &Value) -> Result<(String, Value)> {
    let field = "ends";
    let at = v3(pick.get("point"));
    let body = pick
        .get("body")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::invalid(field, "an edge pick needs its body"))?;
    let r = h.run("model.edges", &json!({"body": body}))?;
    let edges = r
        .get("edges")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let edge = match pick.get("index").and_then(Value::as_u64) {
        Some(i) => edges
            .iter()
            .find(|e| e.get("index").and_then(Value::as_u64) == Some(i)),
        None => at.and_then(|q| {
            edges.iter().min_by(|a, b| {
                let d = |e: &Value| v3(e.get("mid")).map_or(f64::INFINITY, |m| dist(m, q));
                d(a).total_cmp(&d(b))
            })
        }),
    }
    .ok_or_else(|| Error::invalid(field, format!("{body} has no such edge")))?;
    Ok((body.to_string(), edge.clone()))
}

/// The model face picked, with its body: by index, else the one nearest the point picked.
fn find_face(h: &mut dyn Host, pick: &Value) -> Result<(String, Value)> {
    let field = "ends";
    let at = v3(pick.get("point"));
    let body = pick
        .get("body")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::invalid(field, "a face pick needs its body"))?;
    let r = h.run("model.faces", &json!({"body": body}))?;
    let faces = r
        .get("faces")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let face = match pick.get("index").and_then(Value::as_u64) {
        Some(i) => faces
            .iter()
            .find(|f| f.get("index").and_then(Value::as_u64) == Some(i)),
        None => at.and_then(|q| {
            faces.iter().min_by(|a, b| {
                let d = |f: &Value| {
                    v3(f.get("point"))
                        .or_else(|| v3(f.get("centroid")))
                        .map_or(f64::INFINITY, |m| dist(m, q))
                };
                d(a).total_cmp(&d(b))
            })
        }),
    }
    .ok_or_else(|| Error::invalid(field, format!("{body} has no such face")))?;
    Ok((body.to_string(), face.clone()))
}

/// The wire end at a model edge. `model.edges` gives an edge's start, end, middle and length.
pub fn edge_end(e: &Value, picked: Option<V3>) -> Option<WireEnd> {
    let mid = v3(e.get("mid"))?;
    let (Some(a), Some(b)) = (v3(e.get("start")), v3(e.get("end"))) else {
        return Some(WireEnd::point(mid));
    };
    let len = e
        .get("length")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| dist(a, mid) + dist(mid, b));
    if dist(a, b) < 1e-6 * len.max(1.0) {
        // Closed: a full circle has its middle opposite its start. Its axis is square to the
        // circle; the start and middle alone don't give the circle's plane, so it is left out.
        return Some(WireEnd::point(lerp(a, mid, 0.5)));
    }
    if let Some(c) = circumcenter(a, mid, b) {
        // An arc if its chord fits its length on that circle.
        let r = dist(a, c);
        let chord = 2.0 * r * (len / (2.0 * r)).sin();
        if (chord - dist(a, b)).abs() < 0.01 * dist(a, b).max(1e-9) {
            return Some(WireEnd::axis(c, unit(cross(sub(a, c), sub(mid, c)))));
        }
    }
    // Straight, or a free-form curve: the end near where it was picked, else its middle.
    if let Some(q) = picked {
        let (da, db) = (dist(q, a), dist(q, b));
        if da.min(db) < 0.25 * len {
            return Some(WireEnd::point(if da <= db { a } else { b }));
        }
    }
    Some(WireEnd::point(mid))
}

/// The wire end at a model face: its centroid leaving along its outward normal; for a cylinder,
/// on its axis and along it.
/// How deep the hole is whose bottom is at `at` (facing `n`), mm: as far out along `n` as the
/// part walls it in on all four sides (each side: the part within 1 to 6 mm of the middle), up to
/// 30 mm; 0 for a face out in the open, or one walled on two sides only (between the barriers of
/// a terminal strip: open in front and behind).
fn hole_mouth(h: &mut dyn Host, body: &str, at: V3, n: V3) -> Result<f64> {
    let f = cable::square_frame(at, n);
    const STEPS: usize = 60;
    const RADII: [f64; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let sides = [f.x, scale(f.x, -1.0), f.y, scale(f.y, -1.0)];
    let mut pts = Vec::new();
    for i in 1..=STEPS {
        let c = add(at, scale(n, 0.5 * i as f64));
        for w in sides {
            for r in RADII {
                pts.push(add(c, scale(w, r)));
            }
        }
    }
    // (A part that can't be asked: no hole to go by.)
    let Ok(inside) = crate::mesh::classify(h, body, &pts) else {
        return Ok(0.0);
    };
    let per = sides.len() * RADII.len();
    let walled = |i: usize| {
        (0..sides.len()).all(|s| {
            inside[i * per + s * RADII.len()..i * per + (s + 1) * RADII.len()]
                .iter()
                .any(|x| *x)
        })
    };
    let depth = (0..STEPS).take_while(|i| walled(*i)).count();
    Ok(if depth == STEPS {
        0.0
    } else {
        0.5 * depth as f64
    })
}

/// A flat face bigger than this (mm²) is a surface a wire is placed on where it's picked, not a
/// terminal's entry (whose middle is where the wire goes in).
const BROAD_FACE: f64 = 60.0;

pub fn face_end(f: &Value) -> Option<WireEnd> {
    let c = v3(f.get("centroid")).or_else(|| v3(f.get("point")))?;
    if let Some(cyl) = f.get("cylinder").filter(|x| !x.is_null())
        && let (Some(o), Some(ax)) = (v3(cyl.get("origin")), v3(cyl.get("axis")))
    {
        return Some(WireEnd::axis(
            add(o, scale(ax, dot(sub(c, o), ax))),
            unit(ax),
        ));
    }
    Some(WireEnd {
        at: c,
        out: v3(f.get("plane_normal")).and_then(unit),
        either_way: false,
    })
}

/// Ends picked one per conductor (a multi-core cable broken out to its terminals, each core to
/// its own): two picks are its two ends; one and then one per conductor, end A and each
/// conductor's terminal at end B; one per conductor at each end (A's, then B's), both broken out.
/// The picks per conductor become that end's contacts (`b_conductor_1` ...), finished as the
/// end's termination says (bare copper if not terminated).
fn conductor_picks(p: &Value, n: usize) -> Result<Value> {
    let picks = p
        .get("ends")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if picks.len() <= 2 {
        return Ok(p.clone());
    }
    let mut q = p.clone();
    let (a, b): (Vec<Value>, Vec<Value>) = if picks.len() == n + 1 {
        (vec![picks[0].clone()], picks[1..].to_vec())
    } else if picks.len() == 2 * n {
        (picks[..n].to_vec(), picks[n..].to_vec())
    } else {
        return Err(Error::invalid(
            "ends",
            format!(
                "pick its two ends, or one end and then a terminal for each of its {n} conductors (or one for each at both ends)"
            ),
        ));
    };
    let mut ends = Vec::new();
    for (e, list) in [("a", &a), ("b", &b)] {
        if list.len() == 1 {
            ends.push(list[0].clone());
            continue;
        }
        for (k, pick) in list.iter().enumerate() {
            q[format!("{e}_conductor_{}", k + 1)] = json!([pick]);
        }
    }
    q["ends"] = json!(ends);
    Ok(q)
}

/// The `insert` entry: a cable between up to two picked ends (none: 50 mm from the origin along
/// X), on a 3D spline route the person then shapes by dragging its points.
pub fn insert(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let mut spec = CableSpec::from_params(p)?;
    let n = spec.cable_type.count() as usize;
    let fanned = conductor_picks(p, n)?;
    let p = &fanned;
    // How each end ends: read (and its contacts checked) before anything is made.
    // "Terminate end A/B" with no contacts of its own: the end is finished where it's picked
    // (the Ends are where the cable starts and stops, terminated or not). Contacts (scripts)
    // still break the conductors out to them.
    let has_contacts = |e: &str| {
        p.get(format!("{e}_contacts"))
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
            || (1..=8).any(|k| {
                p.get(format!("{e}_conductor_{k}"))
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty())
            })
    };
    let picked_count = p.get("ends").and_then(Value::as_array).map_or(0, Vec::len);
    let mut in_place: BTreeMap<String, String> = BTreeMap::new();
    let mut setup_params = p.clone();
    for (e, need) in [("a", 1), ("b", 2)] {
        if p.get(format!("{e}_terminate")).and_then(Value::as_bool) == Some(true)
            && !has_contacts(e)
        {
            let style = p
                .get(format!("{e}_style"))
                .and_then(Value::as_str)
                .unwrap_or("solder")
                .to_string();
            if picked_count < need {
                return Err(Error::invalid(
                    "ends",
                    format!(
                        "pick end {} under Ends to terminate it there",
                        e.to_uppercase()
                    ),
                ));
            }
            if style == "spade" {
                // A spade lug lies on the face picked, its fork round the screw there: the cable
                // itself ends in its barrel (the wire comes in from the side with most room), its
                // insulation into the lug's boot.
                let picks = setup_params
                    .get("ends")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let i = if e == "a" { 0 } else { picks.len() - 1 };
                setup_params["ends"][i] = spade_end(h, &spec, &picks[i])?;
                in_place.insert(e.to_string(), style);
                setup_params[format!("{e}_terminate")] = json!(false);
                continue;
            }
            if !["solder", "crimp"].contains(&style.as_str()) {
                return Err(Error::invalid(
                    &format!("{e}_style"),
                    "finished where it's picked: solder, crimp ferrule or spade lug",
                ));
            }
            in_place.insert(e.to_string(), style);
            setup_params[format!("{e}_terminate")] = json!(false);
        }
    }
    let p = &setup_params;
    let end_a = cable::EndSetup::from_params(h, p, "a_", n, None)?;
    let end_b = cable::EndSetup::from_params(h, p, "b_", n, None)?;
    let solder = p.get("solder").and_then(Value::as_bool).unwrap_or(true);
    let mut doc = Document::load(h)?;
    let tag = cable::unique_tag(h, &spec.name, &doc)?;
    let options = cable::PathOptions::from_params(p)?;
    let path = p
        .get("path")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .is_some();
    let picked = p
        .get("ends")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    // An end terminated here whose place isn't picked: placed back from its contacts, so the
    // route is planned to arrive at them. (One picked end and the other placed: the picked one
    // is A unless A is the one terminated.)
    let (ends, swapped) = if path {
        (picked.clone(), false)
    } else {
        route_ends_with_contacts(h, &spec, &picked, &end_a, &end_b)?
    };
    let (mut end_a, mut end_b) = if swapped {
        (end_b, end_a)
    } else {
        (end_a, end_b)
    };
    // A cable split in a duct: its jacket runs right in to the split, stripped there (inside the
    // duct, not before it), unless a jacket strip was asked for.
    for (k, e) in [&mut end_a, &mut end_b].into_iter().enumerate() {
        let split = ends
            .get(k)
            .and_then(|v| v.get("split"))
            .and_then(Value::as_bool)
            == Some(true);
        if split && e.jacket <= 0.0 {
            e.jacket = 2.0;
        }
    }
    let lay_on = lay_on_picks(p);
    let length = p.get("length").and_then(Value::as_f64).unwrap_or(50.0);
    // The route: existing curves or edges (as picked), or planned between the ends.
    let mut reroute: Vec<String> = Vec::new();
    // (Laid as if the others weren't there: its leads, to plan it again with them if one of them
    // can't be laid round it.)
    let mut boxed_leads: Option<[f64; 2]> = None;
    let mut planned = if path {
        if !ends.is_empty() || !lay_on.is_empty() {
            return Err(Error::invalid(
                "path",
                "follow a path, or plan one between ends: not both (clear Ends and Run along)",
            ));
        }
        let picks = cable::path_picks(p, "path")?;
        cable::refuse_own_route(&doc, &picks)?;
        cable::check_route(h, &spec, &picks, options)?;
        Err(picks)
    } else {
        // Its ends' straight leads long enough to hold the strips, so the cuts sit on them (and
        // a terminated end's breakout: where the jacket ends, else 20 mm in).
        let reach = |x: [f64; 5]| x.iter().copied().fold(0.0, f64::max);
        let fan = |e: &cable::EndSetup, own: f64| {
            if e.style == "none" {
                0.0
            } else if e.jacket.max(own) > 0.0 {
                e.jacket.max(own)
            } else {
                20.0
            }
        };
        // An end finished in place on a jacketed cable: its jacket comes back far enough for the
        // conductors to bend out of a crowded terminal on their own (the fan-out), and only the
        // bare copper and its insulation run straight out of the face.
        let sec = Section::new(&spec);
        let mut thin_reach = [0.0, 0.0];
        for (k, e) in ["a", "b"].into_iter().enumerate() {
            if let Some(st) = in_place.get(e) {
                // Its set strips (not the user's, for now); several conductors also need the
                // jacket far enough back to fan out to their terminals.
                let (jac, ins) = cable::in_place_strips(st, &sec);
                let fan_out = if spec.cable_type.count() > 1 {
                    2.5 * spec.min_bend * 2.0 * sec.r_insulation
                } else {
                    0.0
                };
                if k == 0 {
                    spec.strip.a_jacket = if spec.jacket { jac.max(fan_out) } else { 0.0 };
                    spec.strip.a_insulation = ins;
                } else {
                    spec.strip.b_jacket = if spec.jacket { jac.max(fan_out) } else { 0.0 };
                    spec.strip.b_insulation = ins;
                }
                if spec.jacket {
                    thin_reach[k] = if k == 0 {
                        spec.strip.a_jacket
                    } else {
                        spec.strip.b_jacket
                    };
                }
            }
        }
        let s = &spec.strip;
        // A single wire's jacket cut sits on the straight lead too (several conductors fan out
        // from theirs).
        let single = spec.cable_type.count() == 1 && spec.jacket;
        let own = |e: &str| {
            in_place.get(e).map_or(0.0, |st| {
                let (j, i) = cable::in_place_strips(st, &sec);
                if single { j.max(i) } else { i }
            })
        };
        let jacket_lead = |e: &str, j: f64| if in_place.contains_key(e) { 0.0 } else { j };
        let leads = [
            reach([
                jacket_lead("a", s.a_jacket).max(own("a")),
                s.a_insulation,
                end_a.jacket,
                end_a.insulation,
                fan(&end_a, s.a_jacket),
            ]),
            reach([
                jacket_lead("b", s.b_jacket).max(own("b")),
                s.b_insulation,
                end_b.jacket,
                end_b.insulation,
                fan(&end_b, s.b_jacket),
            ]),
        ];
        // A lug's boot: straight out of it for a diameter before the cable bends
        // (IPC/WHMA-A-620), its jacket's end on that straight, not in the bend. (Not a solder
        // tab: its neighbours on a socket are too close for the extra.)
        let leads = [0, 1].map(|k| match in_place.get(["a", "b"][k]).map(String::as_str) {
            Some("spade") => leads[k] + sec.outside(),
            _ => leads[k],
        });
        // Split in a duct: straight out through the duct's wall first.
        let leads = [0, 1].map(|k| {
            let wall = ends.get(k).and_then(|v| v.get("wall")).and_then(Value::as_f64);
            leads[k].max(wall.unwrap_or(0.0))
        });
        let mut prefs = crate::grid::prefs();
        prefs.thin_reach = thin_reach;
        let picks = p
            .get("ends")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut insert = [0.0; 2];
        for k in 0..2 {
            if let Some(st) = in_place.get(["a", "b"][k]) {
                insert[k] = cable::insert_depth_at(h, st, &sec, picks.get(k))?;
            }
        }
        prefs.insert = insert;
        prefs.planes = route_planes(h, p)?;
        crate::grid::set_prefs(prefs.clone());
        // (It may have wires in its duct moved over, where that saves crossings: laid again
        // round it, as those in its way are.)
        crate::pathways::NO_MOVES.with(|n| n.set(false));
        let first = plan_insert(h, &spec, &ends, &lay_on, length, &tag, leads);
        crate::pathways::NO_MOVES.with(|n| n.set(true));
        let first = first?;
        let moves = if ON_PATHWAYS.with(|g| g.get()) {
            crate::pathways::MOVES.with(|m| std::mem::take(&mut *m.borrow_mut()))
        } else {
            Vec::new()
        };
        if !moves.is_empty() {
            h.log(&format!("insert: {} moved over in its duct", moves.join(", ")));
            boxed_leads = Some(leads);
        }
        reroute = moves;
        // Boxed in by the cables already there (one laid right across its way out of its
        // terminal): planned again as if they weren't; if that finds it a proper route, it's
        // laid there and the ones in its way are laid again after, round it.
        // (Only those that can be: not a harness, nor a cable broken out, its cores where they are.)
        let others: Vec<String> = doc
            .cables
            .iter()
            .filter(|c| !c.bunched && c.strip.extra.iter().all(|x| x.run.is_empty()))
            .map(|c| c.tag.clone())
            .collect();
        if GRID_FELL_BACK.with(|f| f.get()) && !others.is_empty() && prefs.trunk.is_none() {
            let mut alone = prefs.clone();
            alone.ignore = others;
            crate::grid::set_prefs(alone);
            let free = plan_insert(h, &spec, &ends, &lay_on, length, &tag, leads)?;
            let fell = GRID_FELL_BACK.with(|f| f.get());
            crate::grid::set_prefs(prefs);
            // The ones its route then runs into; none of them on one of its own terminals (that
            // one can't go round it: both want the same place).
            let mine: Vec<V3> = free
                .0
                .pieces
                .iter()
                .flat_map(|p| (0..=8).map(move |k| p.at(k as f64 / 8.0).0))
                .collect();
            let mine = crate::dress::resample(&mine, 1.0);
            let r_new = Section::new(&spec).outside() / 2.0;
            let mut in_way = Vec::new();
            let mut shared: Vec<String> = Vec::new();
            for rec in &doc.cables {
                let Ok(theirs) = crate::dress::route_points(h, rec) else {
                    continue;
                };
                let touch = r_new + rec.outside / 2.0 + 0.5;
                if !theirs.iter().any(|q| {
                    mine.windows(2)
                        .any(|w| crate::geom::dist_to_segment(*q, w[0], w[1]) < touch)
                }) {
                    continue;
                }
                let ends_of = |v: &[V3]| [v.first().copied(), v.last().copied()];
                // (One on the same terminal stays: they come in to it together. Its route then
                // isn't laid again round this one, so this one can't be laid through it.)
                if ends_of(&theirs).iter().flatten().any(|e| {
                    ends_of(&mine)
                        .iter()
                        .flatten()
                        .any(|m| dist(*e, *m) < 2.0 * touch)
                }) {
                    shared.push(rec.tag.clone());
                    continue;
                }
                in_way.push(rec.tag.clone());
            }
            // (A harness, bunched and dressed, isn't moved out of the way: its ties would be left
            // round nothing.)
            let harness: Vec<&String> = in_way
                .iter()
                .filter(|t| doc.cables.iter().any(|c| &c.tag == *t && c.bunched))
                .collect();
            if !harness.is_empty() {
                h.log(&format!(
                    "insert: boxed in, by a harness too ({}): not laid across it",
                    harness
                        .iter()
                        .map(|t| t.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if !shared.is_empty() {
                h.log(&format!(
                    "insert: boxed in, by {} on its own terminal too: not laid through it",
                    shared.join(", ")
                ));
            }
            if fell || !harness.is_empty() || !shared.is_empty() {
                Ok(first)
            } else {
                h.log(&format!(
                    "insert: boxed in by {}: laid as if they weren't, they go round it after",
                    in_way.join(", ")
                ));
                reroute = in_way;
                boxed_leads = Some(leads);
                Ok(free)
            }
        } else {
            Ok(first)
        }
    };
    // (Tests: the route as planned, nothing built.)
    if p.get("plan_only").and_then(Value::as_bool) == Some(true)
        && let Ok((plan, hits, _)) = &planned
    {
        let pieces: Vec<Value> = plan
            .pieces
            .iter()
            .map(|p| match p {
                route::Piece::Line { a, b } => json!({"line": [a, b]}),
                route::Piece::Arc {
                    start,
                    mid,
                    end,
                    radius,
                    ..
                } => json!({"arc": [start, mid, end], "radius": radius}),
            })
            .collect();
        return Ok(
            json!({"length_mm": plan.length, "min_bend_mm": plan.min_radius, "pieces": pieces, "passes_through": hits, "plan_only": true, "routing": route_stats(plan)}),
        );
    }
    // Laid as if the others weren't there: each one its route runs into is laid again first,
    // round where it will go (so nothing is built after it that its rebuild would disturb).
    let mut relaid_notes: Vec<String> = Vec::new();
    if !reroute.is_empty()
        && let Ok((plan, _, _)) = &planned
    {
        let mine: Vec<V3> = plan
            .pieces
            .iter()
            .flat_map(|p| (0..=8).map(move |k| p.at(k as f64 / 8.0).0))
            .collect();
        let mine = crate::dress::resample(&mine, 1.0);
        let r_new = Section::new(&spec).outside() / 2.0;
        let saved = crate::grid::prefs();
        let others: Vec<crate::store::CableRecord> = doc
            .cables
            .iter()
            .filter(|c| reroute.contains(&c.tag))
            .cloned()
            .collect();
        for rec in others {
            let Some(body) = crate::object::any_live_body(h, &rec)? else {
                continue;
            };
            h.log(&format!("insert: {} laid again, round {tag}", rec.tag));
            crate::grid::set_prefs(crate::grid::Prefs {
                extra_lanes: vec![(mine.clone(), r_new)],
                ..saved.clone()
            });
            // (Not if it would then take the old planner's way: it stays as it was.)
            KEEP_IF_FALLBACK.with(|f| f.set(true));
            let r = edit(
                h,
                &json!({"cable": [{"type": "body", "name": body}], "replan": true}),
            );
            KEEP_IF_FALLBACK.with(|f| f.set(false));
            crate::grid::set_prefs(saved.clone());
            match r {
                Err(Error::Unsupported(why)) if why.contains(KEPT) => {
                    relaid_notes.push(format!(
                        "{} is in its way and couldn't be laid round it: left as it was",
                        rec.tag
                    ));
                }
                other => {
                    other?;
                    relaid_notes.push(format!("{} moved over: laid again round it", rec.tag));
                }
            }
        }
        doc = Document::load(h)?;
        // One of them couldn't be laid round it: laid across it, the two would run through each
        // other. Planned again round all of them as they are now (the others have moved).
        if let Some(leads) = boxed_leads
            && relaid_notes.iter().any(|n| n.contains("left as it was"))
        {
            h.log("insert: one in its way stayed: planned again round them all");
            planned = Ok(plan_insert(h, &spec, &ends, &lay_on, length, &tag, leads)?);
            relaid_notes.push("planned again round the ones that stayed".into());
        }
    }
    let place = if options.component {
        Some(cable::Place::enter_new(h, &tag)?)
    } else {
        None
    };
    // Ends terminated here are stripped once, with the cable's own strips, after it's built:
    // build it unstripped (stripping it twice cut bodies the first strip had renamed).
    let terminating = !in_place.is_empty()
        || end_a.style != "none"
        || end_b.style != "none"
        || end_a.jacket + end_a.insulation + end_b.jacket + end_b.insulation > 0.0;
    let build_spec = if terminating {
        CableSpec {
            strip: Default::default(),
            ..spec.clone()
        }
    } else {
        spec.clone()
    };
    let (mut built, drawn) = match &planned {
        Ok((plan, hits, fix)) => {
            let (b, sketch, name) = lay(
                h,
                &build_spec,
                plan,
                *fix,
                &ends,
                &lay_on,
                length,
                &mut doc,
                tag,
            )?;
            (b, Some((sketch, name, plan, hits)))
        }
        Err(picks) => (
            cable::build(
                h,
                &build_spec,
                picks,
                options,
                &mut doc,
                Some(tag),
                &[],
                &[],
            )?,
            None,
        ),
    };
    built.record.spec.strip = spec.strip;
    if let Some(place) = &place {
        built.record.component = Some(place.component);
    }
    // Strip and terminate its ends.
    let mut notes: Vec<String> = Vec::new();
    let mut ends_result = Value::Null;
    if terminating {
        let rec = &mut built.record;
        // The cable's own strips, with each terminated end's over them.
        let mut state = crate::store::StripState {
            solder,
            lengths: spec.strip,
            in_place: in_place.clone(),
            ..Default::default()
        };
        let size = Section::new(&spec).outside();
        for (setup, end) in [(&end_a, "a"), (&end_b, "b")] {
            if setup.style != "none" || setup.jacket + setup.insulation > 0.0 {
                // The jacket strip set for the cable is where its conductors fan out from.
                let mut setup = setup.clone();
                let own = if end == "a" {
                    spec.strip.a_jacket
                } else {
                    spec.strip.b_jacket
                };
                if setup.jacket <= 0.0 && own > 0.0 {
                    setup.jacket = own;
                }
                setup
                    .apply(&mut state, end, rec.length, size, spec.jacket)
                    .map_err(|e| prefixed(e, &format!("{end}_")))?;
            }
        }
        let mut check = state.lengths;
        for e in state.breakouts.keys() {
            if e == "a" {
                check.a_insulation = 0.0;
            } else {
                check.b_insulation = 0.0;
            }
        }
        check
            .check(rec.length, spec.jacket, "")
            .map_err(|e| prefixed(e, ""))?;
        let mut route = cable::current_path(h, rec)?;
        ends_result = cable::terminate(h, rec, &mut route, state, &mut notes)?;
    }
    if let Some(place) = place {
        place.leave(h)?;
    }
    let new_tag = built.record.tag.clone();
    let new_r = built.record.outside / 2.0;
    doc.upsert(built.record);
    doc.save(h)?;
    let _ = (new_tag, new_r);
    notes.extend(relaid_notes);
    let mut summary = built.summary;
    summary["ends"] = ends_result;
    if let Some(a) = summary["notes"].as_array_mut() {
        a.extend(notes.into_iter().map(Value::from));
    }
    Ok(match drawn {
        Some((sketch, name, plan, hits)) => summarise(summary, sketch, &name, plan, hits),
        None => summary,
    })
}

/// The route's ends for Insert Wire: the ends picked, with each end that is terminated here and
/// not picked placed back from its contacts (square out of them, far enough for the
/// conductors to fan out and bend to each). Whether the ends had to be swapped: one end placed
/// and nothing picked for the other makes the placed one end A.
fn route_ends_with_contacts(
    h: &mut dyn Host,
    spec: &CableSpec,
    picked: &[Value],
    a: &cable::EndSetup,
    b: &cable::EndSetup,
) -> Result<(Vec<Value>, bool)> {
    let has = |e: &cable::EndSetup| e.style != "none" && e.targets.iter().any(Option::is_some);
    if picked.len() >= 2 || (!has(a) && !has(b)) {
        return Ok((picked.to_vec(), false));
    }
    let place = |h: &mut dyn Host, e: &cable::EndSetup, prefix: &str, other: Option<&Value>| {
        let other = match other {
            Some(p) => Some(pick_end(h, p)?.at),
            None => None,
        };
        placed_end(h, spec, e, prefix, other)
    };
    Ok(match (has(a), has(b), picked.first()) {
        (true, true, _) => (
            vec![place(h, a, "a_", None)?, place(h, b, "b_", None)?],
            false,
        ),
        (true, false, Some(p)) => (vec![place(h, a, "a_", Some(p))?, p.clone()], false),
        (false, true, Some(p)) => (vec![p.clone(), place(h, b, "b_", Some(p))?], false),
        (true, false, None) => (vec![place(h, a, "a_", None)?], false),
        // Only end B placed, nothing for A: the route has one end, which is its end A.
        (false, true, None) => (vec![place(h, b, "b_", None)?], true),
        (false, false, _) => (picked.to_vec(), false),
    })
}

/// Where a terminated end goes, from its contacts: back from their middle along the way their
/// faces look, by how far they spread and a couple of conductor bends.
fn placed_end(
    h: &mut dyn Host,
    spec: &CableSpec,
    e: &cable::EndSetup,
    prefix: &str,
    other: Option<V3>,
) -> Result<Value> {
    let contacts: Vec<WireEnd> = e
        .targets
        .iter()
        .flatten()
        .map(|t| pick_contact(h, t, &e.targets))
        .collect::<Result<_>>()?;
    let n = contacts.len() as f64;
    let c: V3 = std::array::from_fn(|k| contacts.iter().map(|w| w.at[k]).sum::<f64>() / n);
    // The way out of the contacts: their faces' normals together (a hole's axis turned to agree).
    let first = contacts
        .iter()
        .find_map(|w| if w.either_way { None } else { w.out })
        .or_else(|| contacts.iter().find_map(|w| w.out));
    let mut sum = [0.0; 3];
    for w in &contacts {
        if let Some(o) = w.out {
            let o = match first {
                Some(f) if w.either_way && dot(o, f) < 0.0 => crate::geom::scale(o, -1.0),
                _ => o,
            };
            sum = crate::geom::add(sum, o);
        }
    }
    let out = crate::geom::unit(sum).ok_or_else(|| {
        Error::invalid(
            &format!("{prefix}conductor_1"),
            "its contacts face opposite ways: pick this end under Ends",
        )
    })?;
    let section = Section::new(spec);
    let spread = contacts.iter().map(|w| dist(w.at, c)).fold(0.0, f64::max);
    let bend = spec.min_bend * section.r_insulation * 2.0;
    // Room for each conductor to fan out (two bends), run straight into its termination, and
    // a little more; the conductors leave the jacket further back still (its breakout).
    // One spade lug: it lies on its face, so the cable comes in along the face, from the side
    // with the most room (away from the terminal's neighbors and walls).
    if e.style == "spade" && contacts.len() == 1 {
        // The fork round the point picked, on the face's plane.
        let c = match e
            .targets
            .iter()
            .flatten()
            .next()
            .and_then(|t| v3(t.get("point")))
        {
            Some(q) => sub(q, scale(out, dot(sub(q, contacts[0].at), out))),
            None => c,
        };
        let size0 = cable::SpadeSize::for_copper(2.0 * section.r_conductor);
        let lift = size0.boot_out.max(section.r_insulation);
        // A screw (or stud) on the face near the point picked: the fork goes round it, under its
        // head, as on a barrier strip.
        let body = e
            .targets
            .iter()
            .flatten()
            .next()
            .and_then(|t| t.get("body"))
            .and_then(Value::as_str)
            .map(String::from);
        let (c, head) = match body
            .as_deref()
            .map(|b| screw_near(h, b, c, out))
            .transpose()?
            .flatten()
        {
            Some((stud, r)) => (stud, r),
            None => (c, 0.0),
        };
        let size =
            cable::SpadeSize::fitted(2.0 * section.r_conductor, (head > 0.0).then_some(head));
        let others = match body.as_deref() {
            Some(b) => screws_on(h, b, c, out, 30.0)?,
            None => Vec::new(),
        };
        let way = most_open_way(
            h,
            c,
            out,
            lift + section.r_insulation,
            size.behind + size.barrel_length,
            head + 0.5,
            &others,
            size.tongue_width / 2.0,
        )?;
        let reach =
            size.behind + size.barrel_length + 2.0 * bend + section.r_insulation * 2.0 + 4.0;
        let at = crate::geom::add(
            crate::geom::add(c, crate::geom::scale(way, reach)),
            crate::geom::scale(out, lift),
        );
        h.log(&format!(
            "spade: stud {:?} face out {:?} cable from {:?}, end at {:?}",
            c.map(|x| (x * 10.0).round() / 10.0),
            out.map(|x| (x * 100.0).round() / 100.0),
            way.map(|x| (x * 100.0).round() / 100.0),
            at.map(|x| (x * 10.0).round() / 10.0)
        ));
        return Ok(json!({"type": "placed", "point": at, "out": way}));
    }
    let rise = cable::termination_rise(
        &e.style,
        2.0 * section.r_conductor,
        2.0 * section.r_insulation,
    );
    let back = spread + 2.0 * bend + rise + 10.0;
    // A multi-core cable broken out with a duct on the way to its other end: its cores part in
    // the duct, the jacket pulled back to there, coming in through the duct's wall on that side
    // (through a slot it fits, else where the teeth are broken off for it).
    if contacts.len() > 1
        && let Some(other) = other
        && let Some((s, way, wall)) = duct_split(h, c, other, section.outside() / 2.0, &spec.name)?
    {
        return Ok(json!({"type": "placed", "point": s, "out": way, "split": true, "wall": wall}));
    }
    let at = crate::geom::add(c, crate::geom::scale(out, back));
    // Its straight lead (the jacket's strip sits on it) runs back from there: straight back from
    // the terminals if that's clear, else up off the panel (a field cable broken out in the gap
    // between a duct and a terminal strip comes down into the gap, not through the duct's walls).
    let mut way = out;
    if contacts.len() > 1 {
        let probe = cable::part_probe(h, "", &[at])?;
        let reach = back.max(20.0);
        for cand in [out, [0.0, 0.0, 1.0]] {
            let pts: Vec<V3> = (1..=((reach / 1.0) as usize))
                .map(|i| crate::geom::add(at, crate::geom::scale(cand, i as f64)))
                .collect();
            let hit = cable::ProbeSpace {
                probe: &probe,
                h: &mut *h,
                exact_near: vec![at],
                exact_within: 60.0,
            }
            .inside_points(&pts)?
            .iter()
            .any(|x| *x);
            if !hit {
                way = cand;
                break;
            }
        }
    }
    Ok(json!({"type": "placed", "point": at, "out": way}))
}

/// Where a multi-core cable from `other` to contacts round `c` parts into its cores: in the
/// duct on its way, opposite `other` (it comes straight in through the wall on that side), its
/// jacket stripped at the duct's middle, at the height
/// of the bottom of the wall's slots; and the way its jacket leaves there (out through the wall).
/// The jacket goes through a slot when one is wide enough (the point moved along to it), else
/// the teeth there are broken off for it (cut from the duct, the jacket's width, down to the
/// slots' bottom), as a panel builder does. Third: how far that is from there to just outside the
/// wall (0: no room to run straight that far). None: no duct on its way.
fn duct_split(h: &mut dyn Host, c: V3, other: V3, r: f64, name: &str) -> Result<Option<(V3, V3, f64)>> {
    let probe = cable::part_probe(h, "", &[c, other])?;
    let chs = crate::pathways::channels(&mut cable::ProbeSpace {
        probe: &probe,
        h: &mut *h,
        exact_near: vec![c, other],
        exact_within: 60.0,
    })?;
    let xy = |p: V3, q: V3| (p[0] - q[0]).hypot(p[1] - q[1]);
    let Some(ch) = chs
        .iter()
        .filter(|ch| {
            ch.xy_dist(c) < 80.0 && ch.xy_dist(other) + ch.xy_dist(c) < xy(other, c) + 40.0
        })
        .min_by(|a, b| {
            (a.xy_dist(other) + a.xy_dist(c)).total_cmp(&(b.xy_dist(other) + b.xy_dist(c)))
        })
        .copied()
    else {
        return Ok(None);
    };
    let Some(duct) = probe.body_with_box(ch.lo, ch.hi) else {
        return Ok(None);
    };
    let sign = if other[ch.m] < ch.mid { -1.0 } else { 1.0 };
    let wall = if sign < 0.0 {
        ch.lo[ch.m] + 1.5
    } else {
        ch.hi[ch.m] - 1.5
    };
    // (Straight in from the other end, as a field cable comes up from its gland; its cores run
    // on along the duct to their terminals.)
    let along0 = other[ch.k].clamp(ch.lo[ch.k] + 12.0, ch.hi[ch.k] - 12.0);
    // The wall there, every half millimeter along (12 mm either way) and up: its slots.
    const N: usize = 49;
    let nz = (((ch.hi[2] - ch.floor) / 0.5).floor() as usize).max(1);
    let mut pts = Vec::new();
    for i in 0..N {
        for zi in 0..nz {
            let mut p = [0.0; 3];
            p[ch.k] = along0 - 12.0 + 0.5 * i as f64;
            p[ch.m] = wall;
            p[2] = ch.floor + 0.5 + 0.5 * zi as f64;
            pts.push(p);
        }
    }
    let ins = cable::ProbeSpace {
        probe: &probe,
        h: &mut *h,
        exact_near: vec![c],
        exact_within: 60.0,
    }
    .inside_points(&pts)?;
    let open = |i: usize, zi: usize| !ins[i * nz + zi];
    // The slots' bottom: the lowest the wall is open, up from there to its top.
    let bottom = (0..N)
        .filter_map(|i| (0..nz).find(|zi| (*zi..nz).all(|z| open(i, z))))
        .min()
        .map_or(ch.hi[2], |zi| ch.floor + 0.5 + 0.5 * zi as f64);
    // (Level with where it comes from, when the slots are open that high: straight in, not
    // sloping down to the slots' bottom.)
    let z = (bottom + r + 0.6).max(other[2].min(ch.hi[2] - r - 0.5));
    // A slot the jacket fits through (open across its height, its width): the nearest.
    let zi_of = |zz: f64| (((zz - ch.floor - 0.5) / 0.5).round().max(0.0) as usize).min(nz - 1);
    let (z0, z1) = (zi_of(z - r), zi_of(z + r));
    let free_at = |i: usize| (z0..=z1).all(|zz| open(i, zz));
    let need = ((2.0 * r + 0.6) / 0.5).ceil() as usize;
    let mut fit: Option<f64> = None;
    let mut i = 0;
    while i < N {
        if !free_at(i) {
            i += 1;
            continue;
        }
        let s0 = i;
        while i < N && free_at(i) {
            i += 1;
        }
        if i - s0 >= need {
            let centre = along0 - 12.0 + 0.25 * (s0 + i - 1) as f64;
            if fit.is_none_or(|f| (centre - along0).abs() < (f - along0).abs()) {
                fit = Some(centre);
            }
        }
    }
    let along = match fit {
        Some(a) => a,
        None => {
            // Teeth broken off: the jacket's width and a millimeter each side, from the slots'
            // bottom up, through the wall.
            let w = 2.0 * r + 2.0;
            let mut corner = [0.0; 3];
            corner[ch.k] = along0 - w / 2.0;
            corner[ch.m] = wall - 2.5;
            corner[2] = bottom;
            let mut size = [0.0; 3];
            size[ch.k] = w;
            size[ch.m] = 5.0;
            size[2] = ch.hi[2] - bottom + 1.0;
            h.run(
                "solid.box",
                &json!({"corner": corner, "length": size[0], "width": size[1], "height": size[2],
                        "operation": "cut", "targets": [duct], "name": format!("{duct} teeth broken for {name}")}),
            )?;
            h.log(&format!(
                "breakout: {duct}'s teeth broken off for {name}'s jacket at {along0:.1}"
            ));
            // (What was known of the duct's shape this run is out of date now.)
            crate::mesh::MESHES.with(|m| {
                m.borrow_mut().remove(&duct);
            });
            cable::INSIDE.with(|m| m.borrow_mut().clear());
            along0
        }
    };
    // Its jacket stripped inside the duct, once it's all the way in: at the middle, as it's
    // usually done (not at the wall it came in by).
    let s = ch.at(along, 0.0, z);
    let mut way = [0.0; 3];
    way[ch.m] = sign;
    h.log(&format!(
        "breakout: its cores part in {duct} at {:?}",
        s.map(|x| (x * 10.0).round() / 10.0)
    ));
    // (Straight through the wall, square, before it turns off to the other end: slanted, it would
    // graze the slot's edge. Not when the other end is too near the duct for that.)
    let out = dist(s, ch.at(along, sign * (ch.hi[ch.m] - ch.lo[ch.m]) / 2.0, z)) + r;
    let room = (other[ch.m] - s[ch.m]).abs() - 6.0 * r;
    Ok(Some((s, way, if out <= room { out } else { 0.0 })))
}

/// Where a cable ending in a spade lug on the face `pick` ends: the front of the lug's barrel,
/// the lug's fork round the screw nearest the point picked and the cable coming in from the side
/// with most room; with the face's normal and the screw's size, to build the lug from.
fn spade_end(h: &mut dyn Host, spec: &CableSpec, pick: &Value) -> Result<Value> {
    // (One placed already, as a cable keeps its ends: as it was. Its `out` is the way the cable
    // comes in along the face, not the face's normal.)
    if pick.get("type").and_then(Value::as_str) == Some("placed") && pick.get("face_out").is_some()
    {
        return Ok(pick.clone());
    }
    let section = Section::new(spec);
    let face = pick_end(h, pick)?;
    let n = face.out.ok_or_else(|| {
        Error::invalid(
            "ends",
            "a spade lug lies on a face: pick the terminal's face",
        )
    })?;
    let picked = v3(pick.get("point")).unwrap_or(face.at);
    let at = sub(picked, scale(n, dot(sub(picked, face.at), n)));
    let body = pick.get("body").and_then(Value::as_str).map(String::from);
    let (stud, head) = match body
        .as_deref()
        .map(|b| screw_near(h, b, at, n))
        .transpose()?
        .flatten()
    {
        Some((stud, r)) => (stud, r),
        None => (at, 0.0),
    };
    let size = cable::SpadeSize::fitted(2.0 * section.r_conductor, (head > 0.0).then_some(head));
    let lift = size.boot_out.max(section.r_insulation);
    let others = match body.as_deref() {
        Some(b) => screws_on(h, b, stud, n, 30.0)?,
        None => Vec::new(),
    };
    let way = most_open_way(
        h,
        stud,
        n,
        lift + section.r_insulation,
        size.behind + size.barrel_length,
        head + 0.5,
        &others,
        size.tongue_width / 2.0,
    )?;
    let front = add(add(stud, scale(way, size.behind)), scale(n, lift));
    h.log(&format!(
        "spade: screw {:?} r {head:.1}, cable from {:?}",
        stud.map(|x| (x * 10.0).round() / 10.0),
        way.map(|x| (x * 100.0).round() / 100.0)
    ));
    Ok(
        json!({"type": "placed", "point": front, "out": way, "face_out": n, "screw": head, "body": body}),
    )
}

/// A screw or stud standing on a face of `body` (normal `n`) within 8 mm of `near`: where its
/// axis meets the face, and its radius.
pub fn screw_near(h: &mut dyn Host, body: &str, near: V3, n: V3) -> Result<Option<(V3, f64)>> {
    let r = h.run("model.faces", &json!({"body": body}))?;
    let mut best: Option<(f64, V3, f64)> = None;
    for f in r
        .get("faces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(cyl) = f.get("cylinder").filter(|c| !c.is_null()) else {
            continue;
        };
        let (Some(o), Some(ax), Some(rad)) = (
            v3(cyl.get("origin")),
            v3(cyl.get("axis")).and_then(unit),
            cyl.get("radius").and_then(Value::as_f64),
        ) else {
            continue;
        };
        if dot(ax, n).abs() < 0.95 || !(0.8..=6.0).contains(&rad) {
            continue;
        }
        // Where its axis meets the face's plane.
        let foot = add(o, scale(ax, dot(sub(near, o), n) / dot(ax, n)));
        let d = dist(foot, near);
        if d < 8.0 && best.is_none_or(|b| d < b.0) {
            best = Some((d, foot, rad));
        }
    }
    Ok(best.map(|(_, foot, rad)| (foot, rad)))
}

/// Along a face (normal `n`) from `at`, `lift` above it: of eight ways round, the one with the
/// most room: open space beside it and rising away from the face (not under a cover or into a
/// housing). A spade lug's cable comes in from there.
/// The other screws or studs on a face of `body` (normal `n`) within `within` of `at`, not the one
/// at `at`: where each meets the face, and its radius.
fn screws_on(h: &mut dyn Host, body: &str, at: V3, n: V3, within: f64) -> Result<Vec<(V3, f64)>> {
    let r = h.run("model.faces", &json!({"body": body}))?;
    let mut out: Vec<(V3, f64)> = Vec::new();
    for f in r
        .get("faces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(cyl) = f.get("cylinder").filter(|c| !c.is_null()) else {
            continue;
        };
        let (Some(o), Some(ax), Some(rad)) = (
            v3(cyl.get("origin")),
            v3(cyl.get("axis")).and_then(unit),
            cyl.get("radius").and_then(Value::as_f64),
        ) else {
            continue;
        };
        if dot(ax, n).abs() < 0.95 || !(0.8..=6.0).contains(&rad) {
            continue;
        }
        let foot = add(o, scale(ax, dot(sub(at, o), n) / dot(ax, n)));
        let d = dist(foot, at);
        if d > 1.0 && d < within && !out.iter().any(|(q, _)| dist(*q, foot) < 0.5) {
            out.push((foot, rad));
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn most_open_way(
    h: &mut dyn Host,
    at: V3,
    n: V3,
    lift: f64,
    own: f64,
    skip: f64,
    others: &[(V3, f64)],
    half: f64,
) -> Result<V3> {
    let f = cable::square_frame(at, n);
    let ways: Vec<V3> = (0..8)
        .map(|k| {
            let t = k as f64 * std::f64::consts::FRAC_PI_4;
            add(scale(f.x, t.cos()), scale(f.y, t.sin()))
        })
        .collect();
    // Each way, straight out at the lug's height every half millimeter (a cover's sheet is
    // thin), as far as 40 mm: how far it runs clear. A barrier terminal is open at its front,
    // walled between its screws; under a cover or into a housing soon meets a wall.
    // Past the lug's own length it mustn't run over a part's top either (the neighboring
    // terminals of a row): a point a millimeter under it is free too.
    const STEPS: usize = 80;
    let mut pts = Vec::new();
    for w in &ways {
        for i in 1..=STEPS {
            let p = add(add(at, scale(*w, 0.5 * i as f64)), scale(n, lift));
            pts.push(p);
            pts.push(add(p, scale(n, -(lift + 1.0))));
            // Just under the face's own surface: where its own face (the one the lug lies on) ends.
            pts.push(add(p, scale(n, -(lift + 0.3))));
            // At the top of its boot: a neighboring screw's head, raised off the face (a lug
            // slides under it), is in the way there.
            pts.push(add(p, scale(n, lift.max(2.5))));
        }
    }
    let probe = cable::part_probe(h, "", &[at])?;
    let inside = cable::ProbeSpace {
        probe: &probe,
        h: &mut *h,
        exact_near: vec![at],
        exact_within: 60.0,
    }
    .inside_points(&pts)?;
    let at0 = at;
    let room = |k: usize| {
        let at = |i: usize| 4 * (k * STEPS + i);
        // Its own face runs this far this way (then a gap, or its edge).
        let face = (0..STEPS).take_while(|i| inside[at(*i) + 2]).count() as f64 * 0.5;
        // (Up to the next screw that way: a lug laid over a neighbor's screw is no lug.)
        let way = ways[k];
        let next = others
            .iter()
            .filter_map(|(q, r)| {
                let v = sub(*q, at0);
                let along = dot(v, way);
                let side = dist(v, scale(way, along));
                (along > 0.0 && side < r + half).then_some(along - r - half)
            })
            .fold(f64::INFINITY, f64::min);
        (0..STEPS)
            .take_while(|i| {
                let j = at(*i);
                let d = 0.5 * (*i + 1) as f64;
                if d > next {
                    return false;
                }
                // (Under the screw's head the lug goes beneath it.)
                d <= skip
                    || (!inside[j] && !inside[j + 3] && (d <= own.max(face) || !inside[j + 1]))
            })
            .count() as f64
    };
    // Square to the terminal (its rows run square) unless a slant has much more room: a lead
    // in on the slant needs two bends close together to join the square run beyond it.
    let score = |k: usize| room(k) * if k % 2 == 0 { 1.0 } else { 0.7 };
    h.log(&format!(
        "spade ways: room {:?}",
        (0..8).map(room).collect::<Vec<_>>()
    ));
    let best = (0..8)
        .max_by(|a, b| score(*a).total_cmp(&score(*b)).then(b.cmp(a)))
        .unwrap_or(0);
    Ok(ways[best])
}

/// An end's field error under its end's own field names (`a_jacket`, not `jacket`).
fn prefixed(e: Error, prefix: &str) -> Error {
    match e {
        Error::Invalid { field, reason } if !field.starts_with(prefix) => {
            let f = match field.as_str() {
                "a_jacket" | "a_insulation" | "b_jacket" | "b_insulation" => field,
                f => format!("{prefix}{f}"),
            };
            Error::invalid(&f, reason)
        }
        other => other,
    }
}

/// The places picked for a route to lie on, in pick order.
fn lay_on_picks(p: &Value) -> Vec<Value> {
    p.get("waypoints")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Where a cable of radius `r` lies for one pick: on a face, its side on the face (at the
/// point picked, else the face's center); over an edge, its side on the edge; a point, its
/// center through it; a hole (a circular edge, a hole's wall, a sketch circle), through it
/// along its axis.
pub fn lay_on(h: &mut dyn Host, pick: &Value, r: f64) -> Result<route::Via> {
    let field = "waypoints";
    let fail = |e: Error| match e {
        Error::Invalid { reason, .. } => Error::invalid(field, reason),
        other => other,
    };
    let picked = v3(pick.get("point"));
    match pick.get("type").and_then(Value::as_str).unwrap_or("") {
        "edge" => {
            let (body, e) = find_edge(h, pick).map_err(fail)?;
            let end = edge_end(&e, None)
                .ok_or_else(|| Error::invalid(field, "that edge has no points"))?;
            if let (Some(axis), true) = (end.out, end.either_way) {
                return Ok(route::Via::Axis { at: end.at, axis });
            }
            // A straight (or free-form) edge: the cable goes over it, its side on the edge at the
            // point picked (else its middle), lifted away from the part's middle.
            let mid = v3(e.get("mid")).unwrap_or(end.at);
            let (a, b) = (
                v3(e.get("start")).unwrap_or(mid),
                v3(e.get("end")).unwrap_or(mid),
            );
            let t = unit(sub(b, a));
            let c = match (picked, t) {
                (Some(q), Some(t)) => add(a, scale(t, dot(sub(q, a), t).clamp(0.0, dist(a, b)))),
                _ => mid,
            };
            let com = body_center(h, &body)?;
            let away = sub(c, com);
            let away = t.map_or(away, |t| sub(away, scale(t, dot(away, t))));
            match unit(away) {
                Some(n) => Ok(route::Via::Rest {
                    at: add(c, scale(n, r)),
                    normal: n,
                }),
                None => Ok(route::Via::Point(c)),
            }
        }
        "face" => {
            let (body, f) = find_face(h, pick).map_err(fail)?;
            if let Some(cyl) = f.get("cylinder").filter(|x| !x.is_null())
                && let (Some(o), Some(ax), Some(rad)) = (
                    v3(cyl.get("origin")),
                    v3(cyl.get("axis")).and_then(unit),
                    cyl.get("radius").and_then(Value::as_f64),
                )
            {
                let q = picked
                    .or_else(|| v3(f.get("point")))
                    .or_else(|| v3(f.get("centroid")))
                    .unwrap_or(o);
                let foot = add(o, scale(ax, dot(sub(q, o), ax)));
                let radial = unit(sub(q, foot)).unwrap_or_else(|| route_side(ax));
                let on = add(foot, scale(radial, rad));
                // A hole's wall (material outside it): through the hole. A pin or tube: on it.
                if solid_at(h, &body, add(on, scale(radial, 0.05 * rad.max(0.2))))? {
                    return Ok(route::Via::Axis { at: foot, axis: ax });
                }
                return Ok(route::Via::Rest {
                    at: add(on, scale(radial, r)),
                    normal: radial,
                });
            }
            let n = v3(f.get("plane_normal")).and_then(unit).ok_or_else(|| {
                Error::invalid(field, "lay on a flat face, a cylinder, an edge or a point")
            })?;
            let c = v3(f.get("centroid"))
                .or_else(|| v3(f.get("point")))
                .ok_or_else(|| Error::invalid(field, "that face has no center"))?;
            let q = picked.map_or(c, |q| sub(q, scale(n, dot(sub(q, c), n))));
            Ok(route::Via::Rest {
                at: add(q, scale(n, r)),
                normal: n,
            })
        }
        _ => {
            let end = pick_end(h, pick).map_err(fail)?;
            Ok(match (end.out, end.either_way) {
                (Some(axis), true) => route::Via::Axis { at: end.at, axis },
                _ => route::Via::Point(end.at),
            })
        }
    }
}

fn route_side(d: V3) -> V3 {
    unit(cross(d, [0.0, 0.0, 1.0]))
        .or_else(|| unit(cross(d, [0.0, 1.0, 0.0])))
        .unwrap_or([1.0, 0.0, 0.0])
}

/// A body's middle (its center of mass).
fn body_center(h: &mut dyn Host, body: &str) -> Result<V3> {
    let r = h.run("inspect.measure", &json!({"bodies": [body]}))?;
    r.get("bodies")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|b| v3(b.get("center_of_mass")))
        .ok_or_else(|| Error::reply("inspect.measure", format!("no center for {body}")))
}

/// Whether a point is inside a body (false when the body can't say: a mesh).
fn solid_at(h: &mut dyn Host, body: &str, p: V3) -> Result<bool> {
    let r = match h.run(
        "inspect.classify_points",
        &json!({"body": body, "points": [p]}),
    ) {
        Ok(r) => r,
        Err(Error::Command { .. }) => return Ok(false),
        Err(e) => return Err(e),
    };
    Ok(r.pointer("/results/0/class").and_then(Value::as_str) == Some("inside"))
}

/// Plan a new route between picked ends, lying on the picked places: reads only.
/// Its ends are held fixed when drawn (`Fix`): a lead out of a face or hole keeps at least
/// `leads` mm straight (its strips sit on it).
fn plan_insert(
    h: &mut dyn Host,
    spec: &CableSpec,
    ends: &[Value],
    lay_on_picks: &[Value],
    length: f64,
    tag: &str,
    leads: [f64; 2],
) -> Result<(route::Plan, Vec<String>, [f64; 2])> {
    // An end that goes on into its terminal (a ferrule pushed in): planned from the face, with
    // only what must stay straight above the face (the collar, the strip cuts) as its lead; then
    // its straight carried on into the terminal.
    GRID_FELL_BACK.with(|f| f.set(false));
    crate::grid::SEARCH_LEFT.with(|l| l.set(crate::grid::SEARCH_BUDGET));
    ON_GRID.with(|g| g.set(false));
    ON_PATHWAYS.with(|g| g.set(false));
    PLACEHOLDER.with(|p| p.set(false));
    crate::grid::NET_TRY.with(|n| n.set(true));
    crate::pathways::MOVES.with(|m| m.borrow_mut().clear());
    let depth = crate::grid::prefs().insert;
    let sec = Section::new(spec);
    let above = cable::insert_min_lead("crimp", &sec);
    let plan_leads = [0, 1].map(|k| {
        if depth[k] > 0.0 {
            (leads[k] - depth[k]).max(above)
        } else {
            leads[k]
        }
    });
    let mut out = plan_insert_inner(h, spec, ends, lay_on_picks, length, tag, plan_leads)?;
    for (k, d) in depth.into_iter().enumerate() {
        if d > 0.0 {
            carry_into_terminal(&mut out.0, k == 1, d);
            out.2[k] += d;
        }
    }
    // Its corners (where each bend's straight runs meet), whichever way it was planned: Bunch
    // lays the others along these.
    let mut corners: Vec<V3> = out
        .0
        .pieces
        .first()
        .map(|p| vec![p.at(0.0).0])
        .unwrap_or_default();
    let mut corner_r: Vec<f64> = vec![0.0; corners.len()];
    for p in &out.0.pieces {
        if let route::Piece::Arc {
            start,
            radius,
            angle,
            y,
            ..
        } = p
        {
            corners.push(add(*start, scale(*y, radius * (angle / 2.0).tan())));
            corner_r.push(*radius);
        }
    }
    if let Some(p) = out.0.pieces.last() {
        corners.push(p.at(1.0).0);
        corner_r.push(0.0);
    }
    LAST_CORNERS.with(|c| *c.borrow_mut() = corners);
    LAST_CORNER_R.with(|c| *c.borrow_mut() = corner_r);
    if REPORT.with(|r| r.get()) {
        report_dress(h, &out.0, tag, depth, sec.outside() / 2.0)?;
    }
    // The route's middle every few millimeters, for tools/route_matrix.py's checks of how it's
    // laid (low, no loops, square out of its ends, beside the others it's bunched with).
    let mut pts: Vec<[f64; 3]> = out.0.pieces.iter().map(|p| p.at(0.0).0).collect();
    if let Some(last) = out.0.pieces.last() {
        pts.push(last.at(1.0).0);
    }
    // (SolidCraft refuses a log line over 1 KiB: whole millimeters, every other point if long.)
    let mut pts: Vec<[i64; 3]> = pts
        .into_iter()
        .map(|q| q.map(|x| x.round() as i64))
        .collect();
    pts.dedup();
    while pts.len() > 60 {
        let last = *pts.last().expect("points");
        pts = pts.into_iter().step_by(2).collect();
        if pts.last() != Some(&last) {
            pts.push(last);
        }
    }
    let line = format!(
        "route: {tag} {}",
        serde_json::to_string(&pts).unwrap_or_default()
    );
    h.log(&line[..line.floor_char_boundary(1000)]);
    h.log(&format!(
        "bend: {tag} {:.2}",
        spec.bends(&Section::new(spec)).radius
    ));
    Ok(out)
}

/// What a re-laid route refused by Bunch (`KEEP_IF_FALLBACK`) says.
const KEPT: &str = "kept as it was:";

thread_local! {
    /// Bunch: a wire whose route would be the old planner's is not laid again (rebuild says so
    /// with `KEPT` before taking anything down).
    pub static KEEP_IF_FALLBACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// Insert: the route planned last was the old planner's (the grid found nothing it could use).
    pub static GRID_FELL_BACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    pub static DRESS_DEBUG: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

thread_local! {
    /// Tests (the `plan` entry): say how each route is dressed (see `report_dress`).
    pub static REPORT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// For the tests: how a planned route is dressed. Each end: the straight out of its face, the
/// radius of its first bend, and how far it goes on out past the face before coming back (a
/// route that turns round over a terminal); and how much of it lies on or against a part (tied
/// down) and its longest stretch in the air.
fn report_dress(
    h: &mut dyn Host,
    plan: &route::Plan,
    tag: &str,
    depth: [f64; 2],
    radius: f64,
) -> Result<()> {
    let n = plan.pieces.len();
    if n == 0 {
        return Ok(());
    }
    for (k, name) in [(0usize, "a"), (1, "b")] {
        let pieces: Vec<route::Piece> = if k == 0 {
            plan.pieces.clone()
        } else {
            plan.pieces.iter().rev().map(|p| p.reversed()).collect()
        };
        let (tip, out) = pieces[0].at(0.0);
        let face = add(tip, scale(out, depth[k]));
        let straight = match pieces[0] {
            route::Piece::Line { a, b } => dist(a, b) - depth[k],
            _ => 0.0,
        };
        let bend = pieces
            .iter()
            .find_map(|p| {
                if let route::Piece::Arc { radius, .. } = p {
                    Some(*radius)
                } else {
                    None
                }
            })
            .unwrap_or(0.0);
        // How far out past the face it goes, along the first 80 mm of it.
        let mut over: f64 = 0.0;
        let mut along = 0.0;
        for p in &pieces {
            for i in 0..=8 {
                let q = p.at(i as f64 / 8.0).0;
                over = over.max(dot(sub(q, face), out));
            }
            along += p.length();
            if along > 80.0 {
                break;
            }
        }
        h.log(&format!(
            "approach: {tag} {name} straight {straight:.1} bend {bend:.2} over {over:.1}"
        ));
    }
    // Tied down: every 2 mm, a part just under it or beside it (its radius and 1.5 mm off).
    let r = route::probe_points(plan, 0.0, 2.0, 0.0);
    let centers: Vec<V3> = r.chunks(5).map(|c| c[0]).collect();
    let ends = [plan.pieces[0].at(0.0).0, plan.pieces[n - 1].at(1.0).0];
    let probe = cable::part_probe(h, tag, &ends)?;
    let reach = radius + 1.0;
    let mut pts = Vec::new();
    for c in &centers {
        for d in [
            [0.0, 0.0, -1.0],
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
        ] {
            pts.push(add(*c, scale(d, reach)));
        }
    }
    let inside = cable::ProbeSpace {
        probe: &probe,
        h: &mut *h,
        exact_near: Vec::new(),
        exact_within: 0.0,
    }
    .inside_points(&pts)?;
    let held: Vec<bool> = inside.chunks(5).map(|c| c.iter().any(|x| *x)).collect();
    let share = held.iter().filter(|x| **x).count() as f64 / held.len().max(1) as f64;
    let mut run = 0.0f64;
    let mut longest = 0.0f64;
    for (i, x) in held.iter().enumerate() {
        // (Inside its terminal it's held too.)
        let in_terminal = (i as f64) * 2.0 < depth[0] + 1.0
            || ((held.len() - 1 - i) as f64) * 2.0 < depth[1] + 1.0;
        if *x || in_terminal {
            run = 0.0;
        } else {
            run += 2.0;
            longest = longest.max(run);
        }
    }
    h.log(&format!("support: {tag} share {share:.2} air {longest:.0}"));
    Ok(())
}

/// A polyline's length.
fn poly_len(p: &[V3]) -> f64 {
    p.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// The point `s` mm along a polyline, and the index of the corner before it.
fn poly_at(p: &[V3], s: f64) -> (V3, usize) {
    let mut acc = 0.0;
    for (i, w) in p.windows(2).enumerate() {
        let l = dist(w[0], w[1]);
        if acc + l >= s {
            let t = if l < 1e-12 {
                0.0
            } else {
                ((s - acc) / l).clamp(0.0, 1.0)
            };
            return (lerp(w[0], w[1], t), i);
        }
        acc += l;
    }
    (p[p.len() - 1], p.len().saturating_sub(2))
}

/// A lane beside a run: the run's corners moved `offset` to its right-hand side (horizontal,
/// square to it; a vertical stretch keeps the side of the one before it), mitred; each inner
/// corner rounded concentrically with the run's (`run_r`), wider on the outside of the turn.
/// A lane `offset` from a run: beside it (level, square to it), or `on_top`: on top of it where
/// it runs level (as a wire coming down from a row of terminals lands on a run), beside it where
/// it climbs.
fn lane_along(
    run: &[V3],
    offset: f64,
    run_r: f64,
    bends: route::Bends,
    on_top: bool,
) -> (Vec<V3>, Vec<f64>) {
    let level_side = |w: &[V3]| unit(sub(w[1], w[0])).and_then(|d| unit(cross(d, [0.0, 0.0, 1.0])));
    let horizontal_side = |w: &[V3]| -> Option<V3> {
        let d = unit(sub(w[1], w[0]))?;
        if on_top && d[2].abs() < 0.7 {
            Some([0.0, 0.0, 1.0])
        } else {
            level_side(w)
        }
    };
    let mut side = run
        .windows(2)
        .find_map(horizontal_side)
        .unwrap_or([0.0, 1.0, 0.0]);
    let mut seg_sides: Vec<V3> = Vec::new();
    let segs: Vec<&[V3]> = run.windows(2).collect();
    for (k, w) in segs.iter().enumerate() {
        let d = unit(sub(w[1], w[0]));
        if on_top && d.is_some_and(|d| d[2].abs() >= 0.7) {
            // Climbing (a wall, a part's side): out from it, on the outside of the bends at
            // its foot and top: away from where the run before it was going (or toward where
            // the run after it goes, at the start).
            let flat = |v: V3| unit([v[0], v[1], 0.0]);
            let before = (k > 0)
                .then(|| unit(sub(segs[k - 1][1], segs[k - 1][0])))
                .flatten()
                .and_then(flat);
            let after = segs
                .get(k + 1)
                .and_then(|n| unit(sub(n[1], n[0])))
                .and_then(flat);
            if let Some(o) = before
                .map(|v| scale(v, -1.0))
                .or(after.map(|v| scale(v, -1.0)))
            {
                side = o;
            }
        } else if let Some(sd) = horizontal_side(w) {
            side = sd;
        }
        seg_sides.push(side);
    }
    let last = run.len() - 1;
    let mut lane = Vec::new();
    let mut radii = Vec::new();
    for i in 0..run.len() {
        let s1 = seg_sides[i.saturating_sub(1).min(seg_sides.len() - 1)];
        let s2 = seg_sides[i.min(seg_sides.len() - 1)];
        let m = add(s1, s2);
        let m2 = dot(m, m);
        lane.push(if m2 < 1e-6 {
            add(run[i], scale(s2, offset))
        } else {
            add(run[i], scale(m, 2.0 * offset / m2))
        });
        radii.push(if i == 0 || i == last {
            bends.radius
        } else {
            let inward = sub(
                unit(sub(run[i + 1], run[i])).unwrap_or(s2),
                unit(sub(run[i], run[i - 1])).unwrap_or(s2),
            );
            let inside = dot(scale(m, offset), inward) > 0.0;
            (run_r + if inside { -offset.abs() } else { offset.abs() })
                .max(0.5 * bends.radius)
                .max(bends.hard)
        });
    }
    (lane, radii)
}

/// Bunch: a wire dressed with the others. Each of its ends takes the trunk wire's way out of its
/// own terminal (`ways`: [A side, B side], each from the trunk wire's end point, `depths` inside
/// its terminal, out to the trunk run), moved onto this wire's end (the same straight, the same
/// bends, the same drop). The straight in it that runs square to the trunk is made longer or
/// shorter to bring it into this wire's lane, `offset` beside the trunk run `mid`; where there's
/// none, it merges into its lane over a few bends' length. Between, its lane. The corners and
/// each corner's radius; None when an end doesn't face the way the trunk wire's does.
#[allow(clippy::too_many_arguments)]
fn dressed_route(
    a: &route::End,
    b: &route::End,
    mid: &[V3],
    offset: f64,
    run_r: f64,
    ways: &[Vec<V3>; 2],
    ways_r: &[Vec<f64>; 2],
    depths: [f64; 2],
    bends: route::Bends,
    on_top: bool,
) -> std::result::Result<(Vec<V3>, Vec<f64>), String> {
    if mid.len() < 2 {
        return Err("no trunk run".into());
    }
    let (mut lane, lane_r) = lane_along(mid, offset, run_r, bends, on_top);
    // (A square run: its climbs offset toward both runs they join, as the plain lanes are, so
    // a wire joining just before a climb has room for its bends.)
    if !on_top
        && let Some(sq) = square_lane(mid, offset)
        && sq.len() == lane.len()
    {
        lane = sq;
    }
    // One end's way into its lane: its corners from its end point to where it meets the lane, and
    // how far along the lane (from that end of it) it meets it.
    let into = |e: &route::End,
                way: &[V3],
                depth: f64,
                lane: &[V3]|
     -> std::result::Result<(Vec<V3>, f64), String> {
        if way.len() < 2 || lane.len() < 2 {
            return Err("no way out to copy".into());
        }
        let out_t = unit(sub(way[1], way[0])).ok_or("its way out has no length")?;
        // (An end with no way of its own out: the trunk wire's.)
        let out_e = e.out.unwrap_or(out_t);
        if dot(out_t, out_e) < 0.98 {
            return Err(format!(
                "an end faces {out_e:?}, the trunk wire's {out_t:?}"
            ));
        }
        let face = add(way[0], scale(out_t, depth));
        let shift = sub(e.at, face);
        DRESS_DEBUG.with(|d| {
            d.borrow_mut().push(format!(
                "way0 {:?} out {:?} depth {depth:.2} at {:?} shift {:?}",
                way[0].map(|x| (x * 10.0).round() / 10.0),
                out_t.map(|x| (x * 100.0).round() / 100.0),
                e.at.map(|x| (x * 10.0).round() / 10.0),
                shift.map(|x| (x * 10.0).round() / 10.0)
            ))
        });
        let mut pts: Vec<V3> = std::iter::once(e.at)
            .chain(way[1..].iter().map(|p| add(*p, shift)))
            .collect();
        let end = *pts.last().ok_or("empty")?;
        // Where along its lane it comes in: the lane's nearest point (its start, for one whose
        // terminal is behind the trunk wire's; part way along for one it passes).
        let (s_at, _) = poly_project(lane, end);
        let (q, seg) = poly_at(lane, s_at);
        let d0 = unit(sub(lane[(seg + 1).min(lane.len() - 1)], lane[seg]))
            .ok_or("lane has no length")?;
        let gap = sub(q, end);
        let along = dot(gap, d0);
        let perp = sub(gap, scale(d0, along));
        let off = crate::geom::norm(perp);
        if off > 0.1 {
            let u = scale(perp, 1.0 / off);
            // The last straight in its way that runs square to the trunk, past its lead.
            let leg = (1..pts.len() - 1)
                .rev()
                .find(|&j| unit(sub(pts[j + 1], pts[j])).is_some_and(|v| dot(v, u).abs() > 0.98));
            match leg {
                Some(j) if dist(pts[j], add(pts[j + 1], perp)) >= bends.radius => {
                    for p in &mut pts[j + 1..] {
                        *p = add(*p, perp);
                    }
                }
                // No such straight, its way out straight up off its terminal: that straight
                // lengthened or shortened to the lane's height, then a straight across to it.
                _ if pts.len() == 2
                    && unit(sub(pts[1], pts[0])).is_some_and(|v| v[2].abs() > 0.98)
                    && crate::geom::norm([perp[0], perp[1], 0.0]) >= 0.5 * bends.radius =>
                {
                    let up = [0.0, 0.0, perp[2]];
                    pts[1] = add(pts[1], up);
                    let across = add(pts[1], [perp[0], perp[1], 0.0]);
                    pts.push(across);
                    let (s_in, _) = poly_project(lane, across);
                    return Ok((pts, s_in));
                }
                // No such straight, but room across for two bends: square into it (straight
                // across to its lane, then along it), as a wire branches off a run.
                _ if off >= 2.2 * bends.radius => {
                    let q2 = add(end, perp);
                    pts.push(q2);
                    let (s_in, _) = poly_project(lane, q2);
                    return Ok((pts, s_in));
                }
                _ => {
                    // No such straight: into the lane a few bends' length on, at a slant.
                    let s = s_at + (3.0 * bends.radius).max(3.0 * off);
                    return if s < poly_len(lane) * 0.9 {
                        Ok((pts, s))
                    } else {
                        Err(format!("no room to merge {off:.1} mm into its lane"))
                    };
                }
            }
        }
        // Where it meets the lane (a straight along it to there from behind its start).
        Ok((pts, s_at))
    };
    let (way_a, s_a) = into(a, &ways[0], depths[0], &lane)?;
    let lane_rev: Vec<V3> = lane.iter().rev().copied().collect();
    let (way_b, s_b) = into(b, &ways[1], depths[1], &lane_rev)?;
    let total = poly_len(&lane);
    if s_a + s_b > total - 1.0 {
        return Err(format!(
            "its ends meet the lane {s_a:.0} and {s_b:.0} mm in, of {total:.0}"
        ));
    }
    // The lane from s_a in from A's end to s_b in from B's.
    let (pa, ia) = poly_at(&lane, s_a);
    let (pb, ib) = poly_at(&lane, total - s_b);
    let mut pts = way_a.clone();
    // The trunk wire's own bends at its way out's corners (copied with them); else the usual.
    let way_radii = |n: usize, r: &[f64]| -> Vec<f64> {
        (0..n)
            .map(|k| {
                r.get(k)
                    .copied()
                    .filter(|x| *x > 0.0)
                    .unwrap_or(bends.radius)
            })
            .collect()
    };
    let mut rs = way_radii(way_a.len(), &ways_r[0]);
    pts.push(pa);
    rs.push(bends.radius);
    for i in ia + 1..=ib {
        pts.push(lane[i]);
        rs.push(lane_r[i]);
    }
    pts.push(pb);
    rs.push(bends.radius);
    let rb = way_radii(way_b.len(), &ways_r[1]);
    for (k, p) in way_b.iter().enumerate().rev() {
        pts.push(*p);
        rs.push(rb[k]);
    }
    // (Points that fall together: one.)
    let mut out_p: Vec<V3> = Vec::new();
    let mut out_r: Vec<f64> = Vec::new();
    for (p, r) in pts.into_iter().zip(rs) {
        if out_p.last().is_none_or(|q| dist(*q, p) > 1e-6) {
            out_p.push(p);
            out_r.push(r);
        }
    }
    Ok((out_p, out_r))
}

/// Carry a route's straight end on `d` mm past where it ends (into the terminal its end is in):
/// its first piece (or last, `at_end`) lengthened if straight, else a straight put before it.
fn carry_into_terminal(plan: &mut route::Plan, at_end: bool, d: f64) {
    let n = plan.pieces.len();
    if n == 0 {
        return;
    }
    if at_end {
        let (end, dir) = plan.pieces[n - 1].at(1.0);
        let tip = add(end, scale(dir, d));
        match &mut plan.pieces[n - 1] {
            route::Piece::Line { b, .. } => *b = tip,
            _ => plan.pieces.push(route::Piece::Line { a: end, b: tip }),
        }
    } else {
        let (start, dir) = plan.pieces[0].at(0.0);
        let tip = sub(start, scale(dir, d));
        match &mut plan.pieces[0] {
            route::Piece::Line { a, .. } => *a = tip,
            _ => plan
                .pieces
                .insert(0, route::Piece::Line { a: tip, b: start }),
        }
    }
    plan.length += d;
}

thread_local! {
    /// The corners of the route planned last (Bunch lays the others along its trunk's).
    pub static LAST_CORNERS: std::cell::RefCell<Vec<V3>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The radius at each of those corners (0 at the ends).
    pub static LAST_CORNER_R: std::cell::RefCell<Vec<f64>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Points as [`route::plan_from_corners`] takes them (a hairpin split so it can be rounded).
fn split_hairpins_like(pts: &[V3]) -> Vec<V3> {
    pts.to_vec()
}

/// Where a run from `a` to `b` can hop over the wires that cross it: one point off the straight
/// between them, the lowest first; up, then (nothing clear that way) to either side.
fn hops_over(a: V3, b: V3, outside: f64) -> Vec<V3> {
    let Some(along) = unit(sub(b, a)) else {
        return Vec::new();
    };
    let level = if along[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let Some(up) = unit(sub(level, scale(along, crate::geom::dot(level, along)))) else {
        return Vec::new();
    };
    let side = crate::geom::cross(along, up);
    let mut out = Vec::new();
    for way in [up, side, scale(side, -1.0)] {
        for high in [1.2, 1.8, 2.5, 3.5] {
            for t in [0.5, 0.35, 0.65] {
                out.push(add(add(a, scale(sub(b, a), t)), scale(way, high * outside)));
            }
        }
    }
    out
}

fn plan_insert_inner(
    h: &mut dyn Host,
    spec: &CableSpec,
    ends: &[Value],
    lay_on_picks: &[Value],
    length: f64,
    tag: &str,
    leads: [f64; 2],
) -> Result<(route::Plan, Vec<String>, [f64; 2])> {
    if ends.len() > 2 {
        return Err(Error::invalid(
            "ends",
            format!("pick at most two ends, not {}", ends.len()),
        ));
    }
    if !(1.0..=100_000.0).contains(&length) {
        return Err(Error::invalid("length", "between 1 and 100000 mm"));
    }
    let section0 = Section::new(spec);
    // Each end leaves square to its face (tab_exit is kept for a later option).
    let _ = (
        &section0,
        tab_exit as fn(&mut dyn Host, &Value, WireEnd, f64) -> Result<WireEnd>,
    );
    // The parts its ends are picked on.
    let end_bodies: Vec<String> = ends
        .iter()
        .filter_map(|x| x.get("body").and_then(Value::as_str).map(String::from))
        .collect();
    let ends = ends
        .iter()
        .map(|x| pick_end(h, x))
        .collect::<Result<Vec<_>>>()?;
    let (a, b) = route_ends(&ends, length)?;
    let section = Section::new(spec);
    // (Bunch: the trunk wire laid again along corners worked out for it.)
    if let Some((pts, rs)) = crate::grid::prefs().exact
        && pts.len() >= 2
    {
        let bends = spec.bends(&section);
        let rs: Vec<f64> = if rs.len() == pts.len() {
            rs.iter()
                .map(|r| if *r > 0.0 { *r } else { bends.radius })
                .collect()
        } else {
            vec![bends.radius; pts.len()]
        };
        let plan = route::fillet_radii(&pts, &rs);
        if !plan.pieces.is_empty() {
            LAST_CORNERS.with(|c| *c.borrow_mut() = pts.clone());
            LAST_CORNER_R.with(|c| *c.borrow_mut() = rs.clone());
            return Ok((plan, Vec::new(), leads));
        }
    }
    let r = section.bend_size() / 2.0;
    // Flat faces picked to run along: surfaces the grid keeps to (a floor, a wall, a plate);
    // anything else picked (an edge, a hole, a point, a pin): a place the route goes through.
    let mut run_on = crate::grid::prefs().planes;
    let mut through = Vec::new();
    for pick in lay_on_picks {
        match flat_face(h, pick)? {
            Some(plane) => run_on.push(plane),
            None => through.push(pick.clone()),
        }
    }
    let vias = through
        .iter()
        .map(|x| lay_on(h, x, r))
        .collect::<Result<Vec<_>>>()?;
    let near: Vec<V3> = [a.at, b.at]
        .into_iter()
        .chain(vias.iter().map(|v| v.at()))
        .collect();
    let mut probe = cable::part_probe(h, tag, &near)?.without_cables(&crate::grid::prefs().ignore);
    // Each end's straight run: its lead (set by hand, or the strip + 1 mm) and a little for the
    // curve to start, so the whole lead fits on the straight and the strip cuts sit on it.
    let (set, explicit) = lead_lengths(spec, leads)?;
    let lead = |e: &route::End, i: usize| match (e.out.is_some(), explicit[i]) {
        (false, _) => 0.0,
        (true, true) => set[i] + 0.25 * spec.bends(&section).radius,
        (true, false) if leads[i] > 0.0 => set[i] + 0.25 * spec.bends(&section).radius,
        _ => 0.0,
    };
    let bends = {
        let mut b = spec.bends(&section);
        b.radius += crate::grid::prefs().bend_extra;
        b
    };
    // Laid as cables are by hand: square runs, few turns, in other cables' lanes (the grid),
    // when it finds a way whose bends the cable can take and that clears every part; else the
    // planner's own candidates.
    // Direct first: out of each end and straight across, or (ends close and facing the same
    // way: a jumper between neighboring terminals) out a little further and round in a small
    // loop: the shortest of these that clears everything and bends no tighter than it may.
    let mut direct: Option<route::Plan> = None;
    let bundle = crate::grid::prefs().bundle;
    // (Only between ends close together, a jumper: further, a straight run is through the air,
    // over whatever is between; the grid keeps to the ground and goes over parts only where it
    // must. Never with faces picked to run along.)
    let close_ends = dist(a.at, b.at) < (8.0 * bends.radius).max(40.0);
    if vias.is_empty()
        && run_on.is_empty()
        && close_ends
        && crate::grid::prefs().trunk.is_none()
        && bundle.is_none()
    {
        let base = |e: &route::End, i: usize| lead(e, i).max(section.outside());
        let mut best: Option<route::Plan> = None;
        let tip = |e: &route::End, i: usize, k: f64| {
            e.out
                .map_or(e.at, |o| add(e.at, scale(o, base(e, i) + k * bends.radius)))
        };
        // Straight across first; then, where only other wires are in its way (two that must
        // cross between ends a few wires apart), over them in one low hop, the lowest that clears.
        let mut tried: Vec<(bool, Vec<V3>)> = [0.0, 1.0, 2.0, 3.0, 4.5, 6.0]
            .iter()
            .map(|k| (false, vec![a.at, tip(&a, 0, *k), tip(&b, 1, *k), b.at]))
            .collect();
        tried.extend(
            hops_over(tip(&a, 0, 0.0), tip(&b, 1, 0.0), section.outside())
                .into_iter()
                .map(|m| (true, vec![a.at, tip(&a, 0, 0.0), m, tip(&b, 1, 0.0), b.at])),
        );
        let mut only_wires = false;
        let mut why: Vec<String> = Vec::new();
        for (hop, pts) in tried {
            if hop && (best.is_some() || !only_wires) {
                break;
            }
            let plan = route::plan_from_corners(&pts, bends);
            if plan.pieces.is_empty()
                || plan.min_radius < (0.45 * bends.radius).max(bends.hard)
                || best.as_ref().is_some_and(|b| b.length <= plan.length)
            {
                if best.is_none() {
                    why.push(format!("bend {:.1}", plan.min_radius));
                }
                continue;
            }
            // Each end's strip on its straight (a cut in a bend, or past the wire, can't be made).
            let straight = |p: Option<&route::Piece>| match p {
                Some(route::Piece::Line { a, b }) => dist(*a, *b),
                _ => 0.0,
            };
            if straight(plan.pieces.first()) < leads[0] + 0.5
                || straight(plan.pieces.last()) < leads[1] + 0.5
            {
                why.push("lead".to_string());
                continue;
            }
            let skip = (1.5 * section.outside()).min(plan.length / 4.0);
            let probe_pts = route::probe_points(
                &plan,
                section.outside() / 2.0 * 0.9,
                (section.outside() / 2.0).max(0.5),
                skip,
            );
            let hits = cable::ProbeSpace {
                probe: &probe,
                h: &mut *h,
                exact_near: vec![a.at, b.at],
                exact_within: 15.0,
            }
            .hits(&probe_pts, 0.5 * section.outside() + 1.0)?;
            if hits.is_empty() {
                LAST_CORNERS.with(|c| *c.borrow_mut() = pts.clone());
                best = Some(plan);
            } else {
                why.push(hits.join("+"));
                only_wires |= hits.iter().all(|x| probe.is_cable(x));
            }
        }
        if best.is_none() {
            why.dedup();
            h.log(&format!("no direct way: {}", why.join(", ")));
        }
        if let Some(plan) = best {
            // Other cables near: the grid may find a way that runs with them (dressed together),
            // which can be better though longer: weighed below.
            let on: Vec<V3> = plan.pieces.iter().flat_map(|p| (0..=8).map(move |k| p.at(k as f64 / 8.0).0)).collect();
            if !probe.cable_routes().iter().any(|(route, _)| {
                route.windows(2).any(|w| on.iter().any(|p| crate::geom::dist_to_segment(*p, w[0], w[1]) < 15.0))
            }) {
                h.log(&format!("direct: {:.0} mm", plan.length));
                return Ok((plan, Vec::new(), leads));
            }
            direct = Some(plan);
        }
    }
    // A route's worth: its length, less half of what runs beside other cables.
    let routes = probe.cable_routes();
    let worth = |plan: &route::Plan| {
        let pts = route::probe_points(plan, 0.0, 2.0, 0.0);
        let centers: Vec<V3> = pts.chunks(5).map(|c| c[0]).collect();
        let near = centers
            .iter()
            .filter(|c| {
                routes.iter().any(|(r, rr)| {
                    r.iter().any(|w| {
                        dist(*w, **c) < rr + 0.5 * section.outside() + 0.5 * section.outside() + 1.5
                    })
                })
            })
            .count();
        plan.length * (1.0 - 0.5 * near as f64 / centers.len().max(1) as f64)
    };
    // Bunched: along the trunk, beside it, joining it nearest this cable's ends; round its
    // bends concentrically with it. Not bunched: beside another cable that passes near both its
    // ends (dressed with it), weighed against the other ways below.
    let bunching = crate::grid::prefs().trunk.is_some();
    let along: Vec<(Vec<V3>, f64, f64)> = match crate::grid::prefs().trunk {
        Some(t) => vec![t],
        None if bundle.is_some() => Vec::new(),
        None => probe
            .cable_routes()
            .into_iter()
            .filter(|(r, _)| {
                r.len() >= 2
                    && [a.at, b.at]
                        .iter()
                        .all(|e| r.iter().any(|q| dist(*q, *e) < 40.0))
            })
            .map(|(r, rr)| {
                (
                    route::simplify(&r, 0.5),
                    rr + 0.5 * section.outside() + 0.4,
                    bends.radius,
                )
            })
            .collect(),
    };
    let mut follow: Option<(route::Plan, Vec<V3>)> = None;
    for (trunk, offset, trunk_r) in along {
        if !vias.is_empty() || trunk.len() < 2 {
            continue;
        }
        let lead_tip = |e: &route::End, i: usize| match e.out {
            Some(o) => add(
                e.at,
                scale(o, lead(e, i).max(2.0 * section.outside() + bends.radius)),
            ),
            None => e.at,
        };
        let (ta, tb) = (lead_tip(&a, 0), lead_tip(&b, 1));
        // Where on the trunk (segment, point) each end is nearest.
        let onto = |p: V3| {
            (0..trunk.len() - 1)
                .map(|i| {
                    let (u, w) = (trunk[i], trunk[i + 1]);
                    let d = sub(w, u);
                    let t = if dot(d, d) < 1e-12 {
                        0.0
                    } else {
                        (dot(sub(p, u), d) / dot(d, d)).clamp(0.0, 1.0)
                    };
                    (i, add(u, scale(d, t)))
                })
                .min_by(|x, y| dist(x.1, p).total_cmp(&dist(y.1, p)))
                .unwrap_or((0, trunk[0]))
        };
        let ((sa, mut pa), (sb, mut pb)) = (onto(ta), onto(tb));
        // An end whose terminal faces along the trunk's first or last run (a row of sockets on
        // a wall, the trunk wire coming straight out of the one beside it): its lane begins
        // where it comes out, the trunk's run carried on back to it, so it drops into the lane
        // straight after its lead and lies with the others from there.
        if bunching {
            let n = trunk.len();
            let carry = |tip: V3, out: Option<V3>, seg: usize, p: V3| -> V3 {
                let (u, w) = (trunk[seg], trunk[seg + 1]);
                let (Some(o), Some(d)) = (out, unit(sub(w, u))) else {
                    return p;
                };
                if dot(o, d).abs() < 0.98 {
                    return p;
                }
                let t = dot(sub(tip, u), d);
                let len = dist(u, w);
                if seg == 0 && t < 0.0 {
                    add(u, scale(d, t))
                } else if seg + 2 == n && t > len {
                    add(u, scale(d, t))
                } else {
                    p
                }
            };
            pa = carry(ta, a.out, sa, pa);
            pb = carry(tb, b.out, sb, pb);
        }
        if dist(pa, pb) > 2.0 * bends.radius {
            // The trunk from A's join to B's: its corners between.
            let mut run = vec![pa];
            let mut corners_r = vec![f64::NAN];
            if sa <= sb {
                for c in &trunk[sa + 1..=sb] {
                    run.push(*c);
                    corners_r.push(trunk_r);
                }
            } else {
                for c in trunk[sb + 1..=sa].iter().rev() {
                    run.push(*c);
                    corners_r.push(trunk_r);
                }
            }
            run.push(pb);
            corners_r.push(f64::NAN);
            run.dedup_by(|x, y| dist(*x, *y) < 1e-6);
            if run.len() >= 2 {
                // Each run's side (square to it and to up; a vertical run keeps the last one's).
                // (Always its right-hand side, so a lane keeps to one side of it round its turns;
                // a vertical run keeps the side of the run before it, or the first after it.)
                let horizontal_side =
                    |w: &[V3]| unit(sub(w[1], w[0])).and_then(|d| unit(cross(d, [0.0, 0.0, 1.0])));
                let mut side = run
                    .windows(2)
                    .find_map(horizontal_side)
                    .unwrap_or([0.0, 1.0, 0.0]);
                let mut seg_sides: Vec<V3> = Vec::new();
                for w in run.windows(2) {
                    if let Some(sd) = horizontal_side(w) {
                        side = sd;
                    }
                    seg_sides.push(side);
                }
                // On the side its own ends are (so it never crosses the trunk to its place).
                let last = run.len() - 1;
                let lean = dot(sub(ta, run[0]), seg_sides[0])
                    + dot(sub(tb, run[last]), seg_sides[seg_sides.len() - 1]);
                let offset = if lean < 0.0 {
                    -offset.abs()
                } else {
                    offset.abs()
                };
                // Parallel to it, mitred at its corners; each corner rounded concentrically: the
                // trunk's radius less the offset on the inside of the turn, more on the outside.
                // (A square run: side by side wherever it lies level, on the same side all
                // along, its climbs offset to match both runs they join.)
                let square = if bunching {
                    square_lane(&run, offset)
                } else {
                    None
                };
                let mut beside = Vec::new();
                let mut radii = Vec::new();
                for i in 0..run.len() {
                    let s1 = seg_sides[i.saturating_sub(1).min(seg_sides.len() - 1)];
                    let s2 = seg_sides[i.min(seg_sides.len() - 1)];
                    let m = add(s1, s2);
                    let m2 = dot(m, m);
                    let q = if let Some(sq) = &square {
                        sq[i]
                    } else if m2 < 1e-6 {
                        add(run[i], scale(s2, offset))
                    } else {
                        add(run[i], scale(m, 2.0 * offset / m2))
                    };
                    let m = sub(q, run[i]);
                    let off_abs = offset.abs();
                    let offset = 1.0;
                    beside.push(q);
                    let r = if i == 0 || i == last || corners_r.get(i).is_none_or(|x| x.is_nan()) {
                        bends.radius
                    } else {
                        let inward = sub(
                            unit(sub(run[i + 1], run[i])).unwrap_or(s2),
                            unit(sub(run[i], run[i - 1])).unwrap_or(s2),
                        );
                        let inside = dot(scale(m, offset), inward) > 0.0;
                        // (How far out it is in the plane of the turn.)
                        let d_in = unit(sub(run[i], run[i - 1])).unwrap_or(s2);
                        let d_out = unit(sub(run[i + 1], run[i])).unwrap_or(s2);
                        let off_turn = if square.is_some() {
                            dot(m, d_in).abs().max(dot(m, d_out).abs())
                        } else {
                            off_abs
                        };
                        (trunk_r + if inside { -off_turn } else { off_turn })
                            .max(0.5 * bends.radius)
                            .max(bends.hard)
                    };
                    radii.push(r);
                }
                // Into its lane square: straight on out of its end as far as the lane, then
                // across to it (a diagonal jump from the end to the trunk is how wires cross).
                // (A lane behind its end, the end facing away from it: a terminal on top of a
                // block the lane runs past below: up out of the lane to the end's height, then
                // across to it.)
                let square_in = |tip: V3, out: Option<V3>, lane: V3| -> Option<V3> {
                    let o = out?;
                    let along = dot(sub(lane, tip), o);
                    if bunching && along < -bends.radius {
                        let c = add(lane, scale(o, -along));
                        return (dist(c, tip) > 0.5 * bends.radius).then_some(c);
                    }
                    let c = add(tip, scale(o, along));
                    (along > bends.radius && dist(c, lane) > 0.5 * bends.radius).then_some(c)
                };
                let (ca, cb) = (
                    square_in(ta, a.out, beside[0]),
                    square_in(tb, b.out, beside[beside.len() - 1]),
                );
                // Up out of the lane, across, down into a terminal on top of a block: only as
                // high as its strip and one bend need (the two bends share the way across), not
                // a whole lead's height over the block.
                let lower = |e: &route::End,
                             i: usize,
                             tip: V3,
                             lane: V3,
                             c: Option<V3>|
                 -> (V3, Option<V3>) {
                    let (Some(o), Some(c0)) = (e.out, c) else {
                        return (tip, c);
                    };
                    if !bunching || dot(sub(lane, tip), o) >= -bends.radius {
                        return (tip, c);
                    }
                    let across = dist(c0, tip);
                    let r_use = bends.radius.min(0.45 * across);
                    let height = (lead(e, i) + r_use + 1.0).min(dot(sub(tip, e.at), o));
                    let tip2 = add(e.at, scale(o, height));
                    let c2 = add(lane, scale(o, dot(sub(tip2, lane), o)));
                    (tip2, Some(c2))
                };
                let (ta, ca) = lower(&a, 0, ta, beside[0], ca);
                let (tb, cb) = lower(&b, 1, tb, beside[beside.len() - 1], cb);
                let mut tries = Vec::new();
                for squared in [true, false] {
                    let mut pts = vec![a.at, ta];
                    let mut rs = vec![bends.radius, bends.radius];
                    if let (true, Some(c)) = (squared, ca) {
                        pts.push(c);
                        rs.push(bends.radius);
                    }
                    pts.extend(beside.iter().copied());
                    rs.extend(radii.iter().copied());
                    if let (true, Some(c)) = (squared, cb) {
                        pts.push(c);
                        rs.push(bends.radius);
                    }
                    pts.extend([tb, b.at]);
                    rs.extend([bends.radius, bends.radius]);
                    if squared && ca.is_none() && cb.is_none() {
                        continue;
                    }
                    // (Bunched: no slant across to its lane; the grid takes it there square.)
                    if bunching && !squared {
                        continue;
                    }
                    tries.insert(0, (pts, rs));
                }
                // First (Bunch): dressed. Each end takes the trunk wire's way out of its own
                // terminal, copied onto this one's (the same straight, the same bends, the same drop
                // to the surface), only the straight that takes it sideways to its lane longer or
                // shorter; then its lane along the trunk's whole run, from where it comes into it to
                // where it leaves.
                if let (Some(dress), true) = (crate::grid::prefs().dress.clone(), bunching) {
                    let mid: Vec<V3> = if sa <= sb {
                        trunk.clone()
                    } else {
                        trunk.iter().rev().copied().collect()
                    };
                    let (ways, ways_r, depths) = if sa <= sb {
                        (
                            [dress.approach[0].clone(), dress.approach[1].clone()],
                            [dress.approach_r[0].clone(), dress.approach_r[1].clone()],
                            dress.depth,
                        )
                    } else {
                        (
                            [dress.approach[1].clone(), dress.approach[0].clone()],
                            [dress.approach_r[1].clone(), dress.approach_r[0].clone()],
                            [dress.depth[1], dress.depth[0]],
                        )
                    };
                    // Its lane on the trunk's far side too, tried after: its way out then carries
                    // on over the trunk and drops into its lane beyond (a longer straight across,
                    // where the near side leaves too short a one to bend in).
                    // (Tried last first: beside it, beyond it.)
                    // (Never on top of it: wires in a run lie side by side, not stacked.)
                    for (side, off, on_top) in [("far", -offset, false), ("near", offset, false)] {
                        match dressed_route(
                            &a, &b, &mid, off, trunk_r, &ways, &ways_r, depths, bends, on_top,
                        ) {
                            Ok(d) => {
                                h.log(&format!(
                                    "trunk: dressed ({side} side), {} corners",
                                    d.0.len()
                                ));
                                tries.push(d);
                            }
                            Err(why) => h.log(&format!("trunk: not dressed ({side} side): {why}")),
                        }
                    }
                    DRESS_DEBUG.with(|x| x.borrow_mut().clear());
                }
                // Last: each end to its lane on the grid (round what's in the way: a socket's pins
                // that point away from the run, a housing between).
                // (Bunch lays one that can't be dressed with the others on the grid after, kept
                // to their side the whole way it can: not two short legs on to a lane.)
                let mut routed = bunching;
                loop {
                    let Some((pts, rs)) = tries.pop() else {
                        if routed || !bunching {
                            break;
                        }
                        routed = true;
                        let last = beside.len() - 1;
                        let (Some(d0), Some(d1)) = (
                            unit(sub(beside[1], beside[0])),
                            unit(sub(beside[last], beside[last - 1])),
                        ) else {
                            break;
                        };
                        let costs = crate::grid::Costs::new(bends.radius, section.outside());
                        let mut space = cable::ProbeSpace {
                            probe: &probe,
                            h: &mut *h,
                            exact_near: vec![a.at, b.at],
                            exact_within: 15.0,
                        };
                        let mut why = String::new();
                        let leg_a = crate::grid::route_why(
                            crate::grid::Tip {
                                at: a.at,
                                out: a.out,
                                lead: dist(a.at, ta),
                            },
                            crate::grid::Tip {
                                at: beside[0],
                                out: Some(scale(d0, -1.0)),
                                lead: 0.0,
                            },
                            costs.clone(),
                            &mut space,
                            &mut why,
                        )?;
                        let leg_b = crate::grid::route_why(
                            crate::grid::Tip {
                                at: beside[last],
                                out: Some(d1),
                                lead: 0.0,
                            },
                            crate::grid::Tip {
                                at: b.at,
                                out: b.out,
                                lead: dist(b.at, tb),
                            },
                            costs,
                            &mut space,
                            &mut why,
                        )?;
                        h.log(&format!(
                            "trunk: to its lane on the grid: {} / {}",
                            leg_a.is_some(),
                            leg_b.is_some()
                        ));
                        let (Some(la), Some(lb)) = (leg_a, leg_b) else {
                            break;
                        };
                        let mut pts = la.clone();
                        let mut rs = vec![bends.radius; la.len()];
                        pts.extend(beside[1..last].iter().copied());
                        rs.extend(radii[1..last].iter().copied());
                        pts.extend(lb.iter().copied());
                        rs.extend(vec![bends.radius; lb.len()]);
                        tries.push((pts, rs));
                        continue;
                    };
                    // The corners by the ends only as wide as keeps each end's strip on its
                    // straight, as on the grid.
                    let split = split_hairpins_like(&pts);
                    let rs_full = rs.clone();
                    let rs = if split.len() == rs.len() {
                        let least = (0.6 * section.outside()).max(bends.hard);
                        let keep = route::radii_keeping_ends(
                            &split,
                            bends.radius,
                            [leads[0] + 0.5, leads[1] + 0.5],
                            least,
                        );
                        rs.iter()
                            .zip(&keep)
                            .map(|(r, k)| r.min(*k))
                            .collect::<Vec<_>>()
                    } else {
                        rs
                    };
                    let mut plan = route::fillet_radii(&split, &rs);
                    // Each end's strip on its straight (a cut in a bend can't be made).
                    let straight = |p: Option<&route::Piece>| match p {
                        Some(route::Piece::Line { a, b }) => dist(*a, *b),
                        _ => 0.0,
                    };
                    // (Bunch: a short run between the corner by a terminal and the next (up out
                    // of the lane, across, down into a terminal on top of a block): the two share
                    // it evenly when the terminal's giving way first leaves it too tight.)
                    if bunching && split.len() == rs_full.len() {
                        let even = route::fillet_radii(&split, &rs_full);
                        let ok = |p: &route::Plan| {
                            straight(p.pieces.first()) >= leads[0] - 0.25
                                && straight(p.pieces.last()) >= leads[1] - 0.25
                        };
                        if even.min_radius > plan.min_radius + 0.1 && ok(&even) {
                            plan = even;
                        }
                    }
                    let (s0, s1) = (straight(plan.pieces.first()), straight(plan.pieces.last()));
                    if plan.pieces.len() > 1 && (s0 < leads[0] - 0.25 || s1 < leads[1] - 0.25) {
                        h.log(&format!(
                            "trunk: its strips would be in a bend: straights {s0:.1}/{s1:.1} of {:.1}/{:.1} mm; from {:?}",
                            leads[0], leads[1],
                            split.iter().take(4).map(|p| p.map(|x| (x * 10.0).round() / 10.0)).collect::<Vec<_>>()
                        ));
                        continue;
                    }
                    // No tighter than it may bend in a run, or than the trunk wire itself
                    // bends at the corners copied from its way out.
                    let floor = {
                        let usual = (0.45 * spec.bends(&section).radius).max(bends.hard);
                        let copied = rs
                            .iter()
                            .copied()
                            .filter(|r| *r > 0.0)
                            .fold(f64::INFINITY, f64::min);
                        // (A wire laid on another, on the inside of its bend: down to three
                        // quarters of its width, still well round enough to sweep.)
                        usual.min(0.98 * copied).max(0.75 * bends.hard)
                    };
                    if plan.pieces.is_empty() || plan.min_radius < floor {
                        h.log(&format!(
                            "trunk: can't round it: {:.2} under {floor:.2}; from {:?}",
                            plan.min_radius,
                            split
                                .iter()
                                .take(5)
                                .map(|p| p.map(|x| (x * 10.0).round() / 10.0))
                                .collect::<Vec<_>>()
                        ));
                    }
                    let crosses =
                        !plan.pieces.is_empty() && route::self_crosses(&plan, section.outside());
                    if crosses {
                        h.log("trunk: it runs into itself");
                    }
                    if !plan.pieces.is_empty() && plan.min_radius >= floor && !crosses {
                        let skip = (1.5 * section.outside()).min(plan.length / 4.0);
                        let probe_pts = route::probe_points(
                            &plan,
                            section.outside() / 2.0 * 0.9,
                            (section.outside() / 2.0).max(0.5),
                            skip,
                        );
                        // Bunched cables lie touching: only another cable it really runs into
                        // (centers nearer than three quarters of the two radii) counts.
                        let mut hits = cable::ProbeSpace {
                            probe: &probe,
                            h: &mut *h,
                            exact_near: vec![a.at, b.at],
                            exact_within: 15.0,
                        }
                        .hits(&probe_pts, 0.5 * section.outside() + 1.0)?;
                        let centers: Vec<V3> = probe_pts.chunks(5).map(|c| c[0]).collect();
                        hits.retain(|name| match probe.cable_route(name) {
                            Some((route, r)) => centers.iter().any(|c| {
                                route.windows(2).any(|w| {
                                    crate::geom::dist_to_segment(*c, w[0], w[1])
                                        < 0.75 * (r + 0.5 * section.outside())
                                })
                            }),
                            None => true,
                        });
                        if !hits.is_empty() {
                            let close: Vec<[i64; 3]> = centers
                                .iter()
                                .filter(|c| {
                                    hits.iter().filter_map(|n| probe.cable_route(n)).any(
                                        |(route, r)| {
                                            route.windows(2).any(|w| {
                                                crate::geom::dist_to_segment(**c, w[0], w[1])
                                                    < 0.75 * (r + 0.5 * section.outside())
                                            })
                                        },
                                    )
                                })
                                .map(|c| c.map(|x| x.round() as i64))
                                .take(6)
                                .collect();
                            h.log(&format!(
                                "trunk: lane {:?}; meets at {close:?}",
                                pts.iter()
                                    .map(|p| p.map(|x| x.round() as i64))
                                    .collect::<Vec<_>>()
                            ));
                        }
                        h.log(&format!(
                            "{}: {:.1} mm off, passes through {hits:?}",
                            if bunching { "trunk" } else { "beside" },
                            offset
                        ));
                        if hits.is_empty() {
                            if bunching {
                                LAST_CORNERS.with(|c| *c.borrow_mut() = pts.clone());
                                // Where along the trunk it joins and leaves it: its corners in
                                // its lane, the first and last.
                                let reach = offset.abs() + 0.5 * section.outside() + 1.0;
                                let along: Vec<f64> = pts
                                    .iter()
                                    .map(|p| poly_project(&trunk, *p))
                                    .filter(|(_, d)| *d < reach)
                                    .map(|(s, _)| s)
                                    .collect();
                                if let (Some(lo), Some(hi)) = (
                                    along.iter().copied().reduce(f64::min),
                                    along.iter().copied().reduce(f64::max),
                                ) {
                                    LAST_SPAN.with(|s| s.set(Some((lo, poly_len(&trunk) - hi))));
                                }
                                return Ok((plan, Vec::new(), leads));
                            }
                            if follow.as_ref().is_none_or(|f| worth(&plan) < worth(&f.0)) {
                                follow = Some((plan, pts.clone()));
                            }
                        }
                    }
                }
            }
        }
    }
    // (Bunch: not dressed beside the trunk; Bunch lays it on the grid by the others instead.)
    if bunching && KEEP_IF_FALLBACK.with(|f| f.get()) {
        return Err(Error::unsupported(format!(
            "{KEPT}: not dressed beside the trunk"
        )));
    }
    // (The best route found that only touches other cables: taken rather than none.)
    let mut best_effort: Option<(route::Plan, Vec<String>)> = None;
    // (A pathway route through other wires is the last resort: the grid's least bad first, which
    // keeps off them where it can.)
    let mut best_net: Option<(route::Plan, Vec<String>)> = None;
    if vias.is_empty() {
        // Straight out of each end only as far as its strips need (the planner's own margin for
        // rounding isn't needed on the grid).
        // (A conductor alone near a stripped-back end: its own bend sets the margin.)
        let thin_end = |i: usize| crate::grid::prefs().thin_reach[i] > 0.0;
        // A finished end leaves its face dead straight: past its strip, a conductor's width and a
        // half more before it may bend (the bend never starts at the face).
        // The first bend's arc starts a radius before the turn: the straight past the strip's
        // cut is the lead less that (a cut right by where the arc starts can't be split).
        // Where that straight runs into a part (a neighboring pin), as long as the strip needs.
        let mut long = [false; 2];
        for (i, e) in [&a, &b].into_iter().enumerate() {
            if let Some(o) = e.out
                && !explicit[i]
                && leads[i] > 0.0
            {
                let len = leads[i] + 0.5 + bends.radius;
                let r = 0.9
                    * if thin_end(i) {
                        section.r_insulation
                    } else {
                        section.outside() / 2.0
                    };
                // (and on as far again as it takes to turn)
                let pts = route::probe_points(
                    &route::plan_from_corners(
                        &[
                            e.at,
                            add(e.at, scale(o, len + bends.radius + section.outside())),
                        ],
                        bends,
                    ),
                    r,
                    r.max(0.5),
                    leads[i],
                );
                long[i] = probe.hits(h, &pts)?.is_empty();
            }
        }
        // Straight out as far as its strips (the cuts sit on the straight), half a millimeter,
        // and the first bend's start (where that's clear): no further.
        // (The first bend's corner a cube or more on from there, and that corner only as wide as
        // keeps the strip on the straight: see `route::radii_keeping_ends`. So a wire turns as
        // soon as it's out of its terminal, not a whole bend further on.)
        let _ = long;
        let tip = |e: &route::End, i: usize| crate::grid::Tip {
            at: e.at,
            out: e.out,
            lead: if explicit[i] {
                set[i]
            } else if leads[i] > 0.0 {
                leads[i] + 0.5
            } else {
                section.outside()
            },
        };
        // A route that only grazes another cable (crossing it between the cubes) is tried again
        // keeping further off the cables.
        // Where a rounded route met a part (a wide bend cutting a corner), kept clear the next time.
        let mut avoid: Vec<(V3, f64)> = Vec::new();
        let gaps = [
            0.2,
            0.2 + 0.75 * section.outside(),
            0.2 + 1.5 * section.outside() + 0.5 * bends.radius,
        ];
        let mut tries = 0;
        let mut g_i = 0;
        // (A bunch's trunk the grid can't fit through at the whole bunch's width: tried again at
        // its own, the others then lie beside it as they can.)
        let mut bundle = bundle;
        // (A route whose corners can't be rounded: the grid again on other cube sizes, which put
        // its corners elsewhere, before the old planner's way.)
        let cube_sizes = [1.0, 0.6, 1.6];
        let mut size_i = 0usize;
        loop {
            while g_i < gaps.len() {
                tries += 1;
                if tries > 3 {
                    // Every try met parts (or couldn't be rounded): again on other cube sizes,
                    // which put its corners elsewhere, before the old planner's way.
                    if size_i + 1 < cube_sizes.len() {
                        size_i += 1;
                        tries = 1;
                        g_i = 0;
                        avoid.clear();
                        h.log(&format!("grid: again on cubes x{}", cube_sizes[size_i]));
                    } else {
                        break;
                    }
                }
                let gap = gaps[g_i];
                h.log(&format!(
                    "grid: try {tries}, {:.1} mm off other cables, {} places kept clear",
                    gap,
                    avoid.len()
                ));
                let mut costs = crate::grid::Costs::new(bends.radius, section.outside());
                costs.cubes = (costs.cubes as f64 * cube_sizes[size_i]) as usize;
                costs.gap = gap;
                costs.avoid = avoid.clone();
                costs.end_parts = end_bodies.iter().filter_map(|b| probe.box_of(b)).collect();
                let prefs = crate::grid::prefs();
                costs.planes = run_on.clone();
                if let Some(l) = prefs.lane {
                    costs.lane = l;
                }
                if prefs.thin_reach.iter().any(|r| *r > 0.0) {
                    // Where the jacket is stripped back: the conductors alone, bending as they may.
                    costs.thin = if spec.jacket {
                        (section.outside() - 2.0 * spec.jacket_wall).max(2.0 * section.r_insulation)
                    } else {
                        section.outside()
                    };
                    costs.thin_reach = prefs.thin_reach;
                    costs.thin_bend = spec.min_bend * 2.0 * section.r_insulation;
                }
                if let Some(w) = bundle {
                    // The trunk: room for the whole bunch along it, a single wire's by the ends
                    // (where they branch out to their own terminals); square, as laid. (It lies on
                    // what it runs along at its own size: the bunch is side by side, not stacked.)
                    costs.own = section.outside();
                    if w > costs.outside {
                        let reach = 2.0 * bends.radius + w + section.outside();
                        if costs.thin_reach.iter().all(|r| *r <= 0.0) {
                            costs.thin = costs.outside;
                            costs.thin_bend = bends.radius;
                        }
                        costs.thin_reach = costs.thin_reach.map(|r| r.max(reach));
                        costs.outside = w;
                        costs.coarse_ok = false;
                    }
                    costs.tight = false;
                }
                let mut retry_same_gap = false;
                let mut why = String::new();
                let found = crate::grid::route_tight(
                    tip(&a, 0),
                    tip(&b, 1),
                    costs.clone(),
                    &mut cable::ProbeSpace {
                        probe: &probe,
                        h: &mut *h,
                        exact_near: vec![a.at, b.at],
                        exact_within: 15.0,
                    },
                    &mut why,
                )?;
                h.log(&format!(
                    "grid: {} ({why})",
                    if found.is_some() {
                        "found a route"
                    } else {
                        "no route"
                    }
                ));
                let net_why = crate::grid::NET_WHY.with(|w| std::mem::take(&mut *w.borrow_mut()));
                if !net_why.is_empty() {
                    h.log(&format!("pathways: {net_why}"));
                }
                for row in crate::grid::MAP_LOG.with(|l| std::mem::take(&mut *l.borrow_mut())) {
                    h.log(&format!("map {row}"));
                }
                let Some(candidates) = found else {
                    if bundle.is_some() {
                        h.log("grid: no room for the bunch's width: the trunk at its own");
                        bundle = None;
                        tries -= 1;
                        continue;
                    }
                    // (Found nothing on another cube size, after one that couldn't be rounded:
                    // the next size.)
                    if size_i > 0 && size_i + 1 < cube_sizes.len() {
                        size_i += 1;
                        h.log(&format!("grid: again on cubes x{}", cube_sizes[size_i]));
                        continue;
                    }
                    // (Nothing on the first: on the finest, whose smaller cubes see the way out
                    // of a terminal in a close row, before the old planner's way.)
                    if size_i == 0 {
                        size_i = cube_sizes.len() - 1;
                        tries = 1;
                        h.log(&format!("grid: again on cubes x{}", cube_sizes[size_i]));
                        continue;
                    }
                    break;
                };
                // The tight route first, then the grid's own: the first that rounds its corners and
                // meets nothing. Only other cables met: tried again keeping further off them.
                let on_net = crate::grid::NET_ROUTE.with(|r| r.get());
                let moving = crate::pathways::MOVES.with(|m| m.borrow().clone());
                let mut cables_only = false;
                let n_candidates = candidates.len();
                let mut unroundable = 0usize;
                for points in candidates {
                    // The corners by the ends only as wide as keeps each end's strip on its straight
                    // (a cut in a bend can't be made): no tighter than the cable's own width allows
                    // (it's swept whole, then cut back), nor than its conductors may bend.
                    let least = (1.2 * section.outside() / 2.0)
                        .max(bends.hard)
                        .max(costs.thin_bend.min(bends.radius) * 0.5);
                    let keep = [leads[0] + 0.5, leads[1] + 0.5];
                    let radii = route::radii_keeping_ends(&points, bends.radius, keep, least);
                    let plan = route::fillet_radii(&points, &radii);
                    h.log(&format!(
                        "grid: {} corners, tightest bend {:.2} of {:.2} mm",
                        points.len(),
                        plan.min_radius,
                        bends.radius
                    ));
                    let floor = (0.45 * bends.radius)
                        .max(bends.hard)
                        .min(least.max(bends.hard));
                    if plan.pieces.is_empty() || plan.min_radius < floor - 1e-9 {
                        h.log(&format!(
                            "grid: can't round it: tightest {:.2} under {:.2}; corners {:?}",
                            plan.min_radius,
                            floor,
                            points
                                .iter()
                                .map(|p| p.map(|x| (x * 10.0).round() / 10.0))
                                .collect::<Vec<_>>()
                        ));
                        unroundable += 1;
                        continue;
                    }
                    // Each end's strips on its straight: a cut in a bend is one SolidCraft
                    // refuses (and a refused command ends the run).
                    let straight = |p: Option<&route::Piece>| match p {
                        Some(route::Piece::Line { a, b }) => dist(*a, *b),
                        _ => 0.0,
                    };
                    // (Checked where a ferrule is crimped on: that's where it was refused; a
                    // soldered tab's short strip has always been cut.)
                    let (s0, s1) = (straight(plan.pieces.first()), straight(plan.pieces.last()));
                    let ferrule = crate::grid::prefs().insert.map(|d| d > 0.0);
                    if plan.pieces.len() > 1
                        && ((ferrule[0] && s0 < keep[0] - 0.25)
                            || (ferrule[1] && s1 < keep[1] - 0.25))
                    {
                        h.log(&format!(
                            "grid: its strips would be in a bend: straights {s0:.1}/{s1:.1} of {:.1}/{:.1} mm",
                            keep[0], keep[1]
                        ));
                        unroundable += 1;
                        continue;
                    }
                    if route::self_crosses(&plan, section.outside()) {
                        h.log("grid: it runs into itself (a loop by an end)");
                        unroundable += 1;
                        continue;
                    }
                    let skip = (1.5 * section.outside()).min(plan.length / 4.0);
                    let mut pts = route::probe_points(
                        &plan,
                        section.outside() / 2.0 * 0.9,
                        (section.outside() / 2.0).max(0.5),
                        skip,
                    );
                    // Near an end whose jacket is stripped back, only the conductors are there.
                    let tips = [tip(&a, 0), tip(&b, 1)].map(|t| t.at);
                    for st in pts.chunks_mut(5) {
                        let c = st[0];
                        if (0..2).any(|k| {
                            costs.thin_reach[k] > 0.0 && dist(c, tips[k]) < costs.thin_reach[k]
                        }) {
                            let f = costs.thin / section.outside();
                            for q in st.iter_mut().skip(1) {
                                *q = add(c, scale(sub(*q, c), f));
                            }
                        }
                    }
                    let mut hits = cable::ProbeSpace {
                        probe: &probe,
                        h: &mut *h,
                        exact_near: vec![a.at, b.at],
                        // (One laid along the floor went by the parts' true shapes.)
                        exact_within: if on_net { f64::INFINITY } else { 15.0 },
                    }
                    .hits(&pts, 0.5 * section.outside() + 1.0)?;
                    // (Those that will move over for it aren't in its way.)
                    if on_net {
                        hits.retain(|x| !moving.contains(x));
                    }
                    h.log(&format!(
                        "{}: passes through {hits:?}",
                        if on_net { "pathways" } else { "grid" }
                    ));
                    if hits.is_empty() {
                        ON_GRID.with(|g| g.set(true));
                        ON_PATHWAYS.with(|g| g.set(on_net));
                    }
                    if !hits.is_empty() {
                        let at = cable::ProbeSpace {
                            probe: &probe,
                            h: &mut *h,
                            exact_near: vec![a.at, b.at],
                            exact_within: 15.0,
                        }
                        .first_hit(&pts)?;
                        h.log(&format!(
                            "grid: corners {:?}; meets it at {:?}",
                            points
                                .iter()
                                .map(|p| p.map(|x| (x * 10.0).round() / 10.0))
                                .collect::<Vec<_>>(),
                            at.map(|p| p.map(|x| (x * 10.0).round() / 10.0))
                        ));
                        if let Some(p) = at
                            && !on_net
                            && hits.iter().any(|x| !probe.is_cable(x))
                            && avoid.len() < 4
                            && dist(p, a.at) > 2.0 * section.outside()
                            && dist(p, b.at) > 2.0 * section.outside()
                        {
                            avoid.push((p, 0.5 * section.outside() + 0.5 * bends.radius + 1.0));
                            retry_same_gap = true;
                        }
                    }
                    // A direct route (or one beside a harness) only when it's square: shorter
                    // alone is no reason to take one slanting over the parts (and a slanted
                    // kink is more than SolidCraft's split can cut). Between terminals that are
                    // turned themselves, the slanted one is the tidy one.
                    let turned = [&a, &b].iter().any(|e| {
                        e.out.is_some_and(|d| d.iter().all(|x| x.abs() < 0.999))
                    });
                    // (Likewise a lead between two boards' tops, where the way round is a quarter
                    // as long again: down between them and back up is no neater.)
                    let tops = [&a, &b]
                        .iter()
                        .all(|e| e.out.is_some_and(|d| d[2] > 0.9));
                    // (And a short one from a board's top to a terminal close by, over a wire
                    // between them if it must: no need to go down to the floor for that.)
                    let short = dist(a.at, b.at) < 24.0 * section.outside()
                        && [&a, &b].iter().any(|e| e.out.is_some_and(|d| d[2] > 0.9));
                    let square = |pl: &route::Plan| {
                        pl.pieces.iter().all(|p| match p {
                            route::Piece::Line { a, b } => {
                                unit(sub(*b, *a)).is_none_or(|d| d.iter().any(|x| x.abs() > 0.999))
                            }
                            _ => true,
                        })
                    };
                    if hits.is_empty() {
                        if let Some((f, _)) = follow.take()
                            && square(&f)
                            && worth(&f) <= worth(&plan)
                            && direct.as_ref().is_none_or(|d| worth(&f) <= worth(d))
                        {
                            h.log(&format!(
                                "beside: {:.0} mm (worth {:.0}; the grid's {:.0})",
                                f.length,
                                worth(&f),
                                worth(&plan)
                            ));
                            return Ok((f, Vec::new(), leads));
                        }
                        let top = |pl: &route::Plan| {
                            pl.pieces
                                .iter()
                                .map(|p| p.at(0.5).0[2].max(p.at(0.0).0[2]))
                                .fold(f64::MIN, f64::max)
                        };
                        if let Some(d) = direct.take() {
                            if worth(&d) <= worth(&plan)
                                && (turned
                                    || square(&d)
                                    || ((tops || short) && 1.25 * d.length < plan.length))
                                && top(&d)
                                    <= top(&plan)
                                        + 1.0
                                        + if tops || short { 3.5 * section.outside() } else { 0.0 }
                            {
                                h.log(&format!(
                                    "direct: {:.0} mm (worth {:.0}; the grid's {:.0})",
                                    d.length,
                                    worth(&d),
                                    worth(&plan)
                                ));
                                return Ok((d, Vec::new(), leads));
                            }
                        }
                        LAST_CORNERS.with(|c| *c.borrow_mut() = points.clone());
                        return Ok((plan, Vec::new(), leads));
                    }
                    cables_only = hits.iter().all(|x| probe.is_cable(x));
                    let slot = if on_net { &mut best_net } else { &mut best_effort };
                    if cables_only && slot.as_ref().is_none_or(|(_, hs)| hits.len() < hs.len()) {
                        *slot = Some((plan.clone(), hits.clone()));
                    }
                }
                if on_net {
                    // (None of the pathways' passed: the grid now, from the start.)
                    tries -= 1;
                    continue;
                }
                if retry_same_gap {
                    continue;
                }
                if unroundable == n_candidates && size_i + 1 < cube_sizes.len() {
                    size_i += 1;
                    h.log(&format!(
                        "grid: none could be rounded: again on cubes x{}",
                        cube_sizes[size_i]
                    ));
                    continue;
                }
                if !cables_only {
                    // (Met parts every way it tried here: the next cube size, if any left.)
                    if size_i + 1 < cube_sizes.len() {
                        tries = 3;
                        continue;
                    }
                    break;
                }
                g_i += 1;
            }
            // (A bunch's trunk that met parts every time at the whole bunch's width: at its own.)
            if bundle.is_some() {
                h.log("grid: the bunch's width met parts every time: the trunk at its own");
                bundle = None;
                tries = 0;
                g_i = 0;
                avoid.clear();
                continue;
            }
            break;
        }
    }
    match (direct, follow) {
        (Some(d), Some((f, _))) if worth(&f) < worth(&d) => return Ok((f, Vec::new(), leads)),
        (Some(d), _) => {
            h.log(&format!("direct: {:.0} mm", d.length));
            return Ok((d, Vec::new(), leads));
        }
        (None, Some((f, _))) => return Ok((f, Vec::new(), leads)),
        _ => {}
    }
    // Nothing found that meets nothing: the best grid route that only touches other cables
    // (they share a lane for a stretch), rather than a way through the air over everything.
    GRID_FELL_BACK.with(|f| f.set(true));
    if let Some((plan, hits)) = best_effort.or(best_net) {
        h.log(&format!("grid: kept its best route, touching {hits:?}"));
        ON_GRID.with(|g| g.set(true));
        return Ok((plan, hits, leads));
    }
    // None at all: a short placeholder straight between its ends, for the person to route (drag
    // its route, or pick faces to Run along), not a guess through the air.
    let _ = (&vias, &lead);
    let out_tip = |e: &route::End, i: usize| e.out.map_or(e.at, |o| add(e.at, scale(o, leads[i])));
    let corners = vec![a.at, out_tip(&a, 0), out_tip(&b, 1), b.at];
    let radii = route::radii_keeping_ends(
        &corners,
        bends.radius,
        [leads[0] + 0.5, leads[1] + 0.5],
        bends.hard,
    );
    let plan = route::fillet_radii(&corners, &radii);
    h.log("grid: no route found: a straight placeholder between its ends, to route by hand");
    PLACEHOLDER.with(|p| p.set(true));
    Ok((plan, Vec::new(), leads))
}

thread_local! {
    /// The route just planned follows the pathways (the ducts).
    pub static ON_PATHWAYS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The route just planned is a placeholder (no way found): the reply says so.
    pub static PLACEHOLDER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Each end's straight lead as drawn, mm, and whether it was set by hand: set (at least the
/// end's stripped length `strips`), or automatic: the strip + 1 mm, at least 2x the cable's size.
pub fn lead_lengths(spec: &CableSpec, strips: [f64; 2]) -> Result<([f64; 2], [bool; 2])> {
    let outside = Section::new(spec).outside();
    let mut out = [0.0; 2];
    let mut explicit = [false; 2];
    for i in 0..2 {
        let s = strips[i];
        if spec.leads[i] > 0.0 {
            if spec.leads[i] + 1e-9 < s {
                let field = if i == 0 { "lead_a" } else { "lead_b" };
                return Err(Error::invalid(
                    field,
                    format!(
                        "at least the end's stripped length, {s:.1} mm (the strip cuts sit on the lead)"
                    ),
                ));
            }
            out[i] = spec.leads[i];
            explicit[i] = true;
        } else {
            out[i] = if s > 0.0 { s + 1.0 } else { 0.0 }.max(2.0 * outside);
        }
    }
    Ok((out, explicit))
}

/// Draw a planned route and build the cable on it, in the active component.
#[allow(clippy::too_many_arguments)]
fn lay(
    h: &mut dyn Host,
    spec: &CableSpec,
    plan: &route::Plan,
    leads: [f64; 2],
    ends: &[Value],
    lay_on: &[Value],
    length: f64,
    doc: &mut Document,
    tag: String,
) -> Result<(cable::Built, u64, String)> {
    let name = cable::free_sketch_name(h, &format!("{tag} route"))?;
    // The leads hold the strips (at least twice the cable's size); the points to drag are at
    // most a few cable bends apart.
    let section = Section::new(spec);
    let bend = spec.bends(&section).radius;
    let (leads, explicit) = lead_lengths(spec, leads)?;
    let spacing = (3.0 * bend).max(plan.length / 8.0);
    let (sketch, picks, fixed) = cable::draw_route(
        h,
        &name,
        plan,
        leads,
        explicit,
        spacing,
        bend,
        section.outside() / 2.0,
    )?;
    let mut built = cable::build(
        h,
        spec,
        &picks,
        cable::PathOptions::default(),
        doc,
        Some(tag),
        &[sketch],
        &fixed,
    )?;
    built.record.kind = "insert".into();
    built.record.ends = ends.to_vec();
    built.record.waypoints = lay_on.to_vec();
    built.record.insert_length = Some(length);
    built.record.corners = LAST_CORNERS.with(|c| c.borrow().clone());
    built.record.corner_r = LAST_CORNER_R.with(|c| c.borrow().clone());
    if built.record.corner_r.len() != built.record.corners.len() {
        built.record.corner_r.clear();
    }
    Ok((built, sketch, name))
}

thread_local! {
    /// The route just planned was found on the grid (not by the fallback planner).
    pub static ON_GRID: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How a planned route is laid, for the reply (and tests): which planner found it, its length,
/// how high it climbs over its higher end, and how much of it runs in wire ducts.
fn route_stats(plan: &route::Plan) -> Value {
    let mut pts: Vec<V3> = Vec::new();
    for p in &plan.pieces {
        for k in 0..20 {
            pts.push(p.at(k as f64 / 20.0).0);
        }
    }
    if let Some(p) = plan.pieces.last() {
        pts.push(p.at(1.0).0);
    }
    if pts.len() < 2 {
        return Value::Null;
    }
    let ducts = cable::CHANNELS_SEEN.with(|c| c.borrow().clone());
    let in_duct = |p: V3| {
        ducts
            .iter()
            .any(|(l, h)| (0..3).all(|k| p[k] > l[k] && p[k] < h[k]))
    };
    let (mut length, mut ducted) = (0.0, 0.0);
    for w in pts.windows(2) {
        let d = dist(w[0], w[1]);
        length += d;
        if in_duct(w[0]) && in_duct(w[1]) {
            ducted += d;
        }
    }
    let top = pts.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    let ends = pts[0][2].max(pts[pts.len() - 1][2]);
    let r1 = |x: f64| (x * 10.0).round() / 10.0;
    // (For grading a wired panel: the route as a polyline, lines by their ends and arcs by a few
    // points, and the ducts it was planned among.)
    let mut line: Vec<V3> = Vec::new();
    for p in &plan.pieces {
        let n = match p {
            route::Piece::Line { .. } => 1,
            route::Piece::Arc { .. } => 6,
        };
        for k in 0..=n {
            let q = p.at(k as f64 / n as f64).0;
            if line.last().is_none_or(|l| dist(*l, q) > 0.05) {
                line.push(q);
            }
        }
    }
    let r1v = |p: &V3| [r1(p[0]), r1(p[1]), r1(p[2])];
    json!({
        "pts": line.iter().map(r1v).collect::<Vec<_>>(),
        "ducts": ducts.iter().map(|(l, h)| [r1v(l), r1v(h)]).collect::<Vec<_>>(),
        "planner": if PLACEHOLDER.with(|p| p.get()) { "placeholder" } else if ON_PATHWAYS.with(|g| g.get()) { "pathways" } else if ON_GRID.with(|g| g.get()) { "grid" } else { "direct" },
        "length_mm": r1(length),
        "rise_mm": r1((top - ends).max(0.0)),
        "in_ducts_mm": r1(ducted),
        "in_ducts": ducted > 0.0,
    })
}

fn summarise(
    mut summary: Value,
    sketch: u64,
    name: &str,
    plan: &route::Plan,
    hits: &[String],
) -> Value {
    summary["route_sketch"] = json!({"id": sketch, "name": name, "pieces": plan.pieces.len()});
    summary["routing"] = route_stats(plan);
    if PLACEHOLDER.with(|p| p.get())
        && let Some(n) = summary["notes"].as_array_mut()
    {
        n.push(json!("no route found: it's a straight placeholder between its ends. Show its route sketch and drag it, or pick faces to Run along and apply it again"));
    }
    summary["min_bend_mm"] = json!((plan.min_radius.min(1e9) * 1000.0).round() / 1000.0);
    if !hits.is_empty() {
        if let Some(n) = summary["notes"].as_array_mut() {
            n.push(json!(format!("no route this short gets round {}: it passes through them (pick a face or edge for it to Run along)", hits.join(", "))));
        }
        summary["passes_through"] = json!(hits);
    }
    summary
}

/// What a rebuild does with a cable's route: new ends, new places to lie on, none at all
/// (cleared), or planned again as it is; else rebuilt along its route sketch as drawn.
#[derive(Debug, Clone, Default)]
pub struct RouteChange {
    pub ends: Option<Vec<Value>>,
    pub lay_on: Vec<Value>,
    pub clear: bool,
    pub replan: bool,
}

impl RouteChange {
    pub fn from_params(p: &Value) -> RouteChange {
        RouteChange {
            ends: p
                .get("ends")
                .and_then(Value::as_array)
                .filter(|a| !a.is_empty())
                .cloned(),
            lay_on: lay_on_picks(p),
            clear: p
                .get("clear_waypoints")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            replan: p.get("replan").and_then(Value::as_bool).unwrap_or(false),
        }
    }
    pub fn plans(&self) -> bool {
        self.ends.is_some() || !self.lay_on.is_empty() || self.clear || self.replan
    }
}

/// The `edit` entry (kept for scripts; the Cable dialog does the same).
pub fn edit(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let mut doc = Document::load(h)?;
    let rec = cable::picked_cable(p, "cable", &doc)?;
    let mut params = rec.spec.to_params();
    let change = p
        .get("change_cable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let (true, Some(base), Some(given)) = (change, params.as_object_mut(), p.as_object()) {
        for (k, v) in given {
            if base.contains_key(k) && k != "name" && !v.is_null() {
                base.insert(k.clone(), v.clone());
            }
        }
    }
    let mut spec = CableSpec::from_params(&params)?;
    spec.name = rec.spec.name.clone();
    let saved = crate::store::StripState {
        lengths: rec.strip.lengths,
        breakouts: rec.strip.breakouts.clone(),
        styles: rec.strip.styles.clone(),
        solder: rec.strip.solder,
        in_place: rec.strip.in_place.clone(),
        ..Default::default()
    };
    rebuild(h, &mut doc, rec, &spec, &RouteChange::from_params(p), saved)
}

/// Build a cable again in place: same tag, names and component, its ends (`saved`: strips,
/// breakouts, terminations) done again. Its route is planned again when `route` says so, else
/// it follows its route sketch as it is now (dragged by hand or not). Nothing is taken down
/// until the new route checks out.
pub fn rebuild(
    h: &mut dyn Host,
    doc: &mut Document,
    mut rec: crate::store::CableRecord,
    spec: &CableSpec,
    route: &RouteChange,
    saved: crate::store::StripState,
) -> Result<Value> {
    let mut notes: Vec<String> = Vec::new();
    let insert_kind = rec.kind == "insert";
    let replan = route.plans();
    if replan && !insert_kind {
        return Err(Error::invalid(
            "ends",
            "this cable follows a path of its own (Route Cable): edit that path's sketch, then open the cable's dialog and apply",
        ));
    }
    // Plan, or read the route as drawn (reads only), before anything is taken down.
    let l = &saved.lengths;
    let mut strip_leads = [
        l.a_jacket.max(l.a_insulation),
        l.b_jacket.max(l.b_insulation),
    ];
    {
        // A crimped end's ferrule goes on into its terminal (see `cable::insert_depth`).
        let sec = Section::new(spec);
        let mut prefs = crate::grid::prefs();
        let ends = route.ends.clone().unwrap_or_else(|| rec.ends.clone());
        for k in 0..2 {
            prefs.insert[k] = match saved.in_place.get(["a", "b"][k]) {
                Some(st) => cable::insert_depth_at(h, st, &sec, ends.get(k))?,
                None => 0.0,
            };
        }
        crate::grid::set_prefs(prefs);
    }
    // Ends finished in place on a jacketed cable: only the insulation's strip runs straight out
    // of the face; the conductors have the jacket's strip to bend out on their own.
    if spec.jacket && !saved.in_place.is_empty() {
        let sec = Section::new(spec);
        let mut prefs = crate::grid::prefs();
        for (k, e) in ["a", "b"].into_iter().enumerate() {
            if let Some(st) = saved.in_place.get(e) {
                let (jac, ins) = cable::in_place_strips(st, &sec);
                strip_leads[k] = ins;
                prefs.thin_reach[k] = jac;
            }
        }
        crate::grid::set_prefs(prefs);
    }
    let mut planned = if replan {
        let ends = route.ends.clone().unwrap_or_else(|| rec.ends.clone());
        let lay_picks = if !route.lay_on.is_empty() {
            route.lay_on.clone()
        } else if route.clear || crate::grid::prefs().trunk.is_some() {
            // (Laid beside a bunch's trunk: the bunch's way, not its own faces to run along.)
            Vec::new()
        } else {
            rec.waypoints.clone()
        };
        let length = rec.insert_length.unwrap_or(50.0);
        let (plan, hits, fix) = plan_insert(
            h,
            spec,
            &ends,
            &lay_picks,
            length,
            &rec.tag,
            strip_leads,
        )
        .map_err(|e| match e {
            Error::Invalid { field, reason } if field == "ends" && route.ends.is_none() => {
                Error::invalid(
                    "ends",
                    format!(
                        "{reason} (the cable's own ends: pick new ones if they have moved or gone)"
                    ),
                )
            }
            other => other,
        })?;
        if KEEP_IF_FALLBACK.with(|f| f.get())
            && (GRID_FELL_BACK.with(|f| f.get())
                || crate::grid::ONLY_NET.with(|n| n.get()) && !ON_PATHWAYS.with(|g| g.get()))
        {
            return Err(Error::unsupported(format!(
                "{KEPT} {} couldn't be laid on the grid",
                rec.tag
            )));
        }
        Some((plan, hits, fix, ends, lay_picks, length))
    } else {
        None
    };
    // As drawn: every curve of its route sketch (ids can change when it is edited by hand).
    let path_now = if planned.is_none() && insert_kind {
        cable::route_as_drawn(h, &rec.path)?
    } else {
        rec.path.clone()
    };
    // Lines drawn in place of part of it meet at sharp corners: rounded at the bend radius, and
    // the route drawn again (its ends where they were).
    let mut rounded = 0;
    let new_leads = spec.leads != rec.spec.leads;
    if planned.is_none()
        && insert_kind
        && let Some((plan, corners)) = cable::drawn_plan(h, &path_now, spec, new_leads)?
    {
        rounded = corners;
        planned = Some((
            plan,
            Vec::new(),
            strip_leads,
            rec.ends.clone(),
            rec.waypoints.clone(),
            rec.insert_length.unwrap_or(50.0),
        ));
    }
    if planned.is_none() {
        cable::check_route(h, spec, &path_now, cable::PathOptions::default())?;
    }
    // Regenerated, not patched: its route as drawn now is read, every feature of the old cable
    // goes, and it's drawn and built again at the end of the timeline (same name, component,
    // ends and terminations), so its features stay together in its folder.
    let drawn_now = if planned.is_none() && insert_kind {
        Some(cable::read_route(h, &path_now)?)
    } else {
        None
    };
    cable::remove_cable(h, &mut rec, &[])?;
    let place = cable::Place::enter(h, rec.component)?;
    let (mut built, extra) = match &planned {
        Some((plan, hits, fix, ends, lay_picks, length)) => {
            let (b, sketch, name) = lay(
                h,
                spec,
                plan,
                *fix,
                ends,
                lay_picks,
                *length,
                doc,
                rec.tag.clone(),
            )?;
            (b, Some((sketch, name, plan.clone(), hits.clone())))
        }
        None => {
            let (route, picks) = match &drawn_now {
                Some(curves) => {
                    let name = cable::free_sketch_name(h, &format!("{} route", rec.tag))?;
                    let (sk, picks) = cable::redraw_route(h, &name, curves, &rec.fixed)?;
                    (vec![sk], picks)
                }
                None => (Vec::new(), path_now.clone()),
            };
            let mut b = cable::build(
                h,
                spec,
                &picks,
                cable::PathOptions::default(),
                doc,
                Some(rec.tag.clone()),
                &route,
                &rec.fixed,
            )?;
            if !route.is_empty() {
                b.record.path = picks;
            }
            (b, None)
        }
    };
    built.record.component = rec.component;
    built.record.bunched = rec.bunched;
    if planned.is_none() {
        built.record.kind = rec.kind.clone();
        built.record.ends = rec.ends.clone();
        built.record.waypoints = rec.waypoints.clone();
        built.record.insert_length = rec.insert_length;
        built.record.corners = rec.corners.clone();
        built.record.corner_r = rec.corner_r.clone();
    }
    let mut new = built.record;
    let mut path = cable::current_path(h, &mut new)?;
    if !saved.lengths.is_none() {
        saved.lengths.check(new.length, new.spec.jacket, "strip_")?;
    }
    let ends_result =
        if saved.lengths.is_none() && saved.breakouts.is_empty() && saved.in_place.is_empty() {
            Value::Null
        } else {
            cable::terminate(h, &mut new, &mut path, saved, &mut notes)?
        };
    if let Some(place) = place {
        place.leave(h)?;
    }
    let tag = new.tag.clone();
    doc.upsert(new);
    doc.save(h)?;
    let mut summary = built.summary;
    summary["ends"] = ends_result;
    summary["route"] = json!(if rounded > 0 {
        "as drawn, corners rounded"
    } else if new_leads && insert_kind && !replan {
        "as drawn, new leads"
    } else if planned.is_some() {
        "planned again"
    } else {
        "as drawn"
    });
    if rounded > 0 {
        notes.push(format!("{rounded} sharp corner(s) where the route's pieces meet are rounded at the cable's bend radius; its route sketch is drawn again (ends where they were) so you can keep dragging it"));
    }
    if let Some(n) = summary["notes"].as_array_mut() {
        n.extend(notes.into_iter().map(Value::from));
    }
    if let Some((sketch, name, plan, hits)) = extra {
        summary = summarise(summary, sketch, &name, &plan, &hits);
    }
    summary["cable"] = json!(tag);
    Ok(summary)
}

/// A route's two ends from up to two picked ends: two picks as they are; one, `length` mm
/// straight out of it; none, `length` mm along X from the origin.
pub fn route_ends(ends: &[WireEnd], length: f64) -> Result<(route::End, route::End)> {
    match ends {
        [a, b] => {
            if dist(a.at, b.at) < 0.01 {
                return Err(Error::invalid("ends", "the two ends are at the same place"));
            }
            Ok((
                route::End {
                    at: a.at,
                    out: a.way(b.at),
                },
                route::End {
                    at: b.at,
                    out: b.way(a.at),
                },
            ))
        }
        [a] => {
            let d = a.out.unwrap_or([1.0, 0.0, 0.0]);
            Ok((
                route::End {
                    at: a.at,
                    out: None,
                },
                route::End {
                    at: add(a.at, scale(d, length)),
                    out: None,
                },
            ))
        }
        _ => Ok((
            route::End {
                at: [0.0; 3],
                out: None,
            },
            route::End {
                at: [length, 0.0, 0.0],
                out: None,
            },
        )),
    }
}

/// One 3D sketch with a straight line per pair of points: (sketch, curve id) for each.
fn line3d(h: &mut dyn Host, lines: &[(V3, V3)]) -> Result<Vec<(u64, String)>> {
    // A sketch with 3D Sketch on: its lines may leave its plane (SolidCraft 0.49 has no
    // `sketch.create3d` yet; this is what that command does).
    let made = h.run(
        "sketch.create",
        &json!({"plane": "XY", "name": "Sample cables paths"}),
    )?;
    let sketch = made
        .get("sketch")
        .and_then(Value::as_u64)
        .ok_or_else(|| Error::reply("sketch.create", "no sketch id"))?;
    h.run(
        "sketch.options",
        &json!({"sketch": sketch, "sketch_3d": true}),
    )?;
    let mut out = Vec::new();
    for (a, b) in lines {
        let r = h.run("sketch.line3d", &json!({"points": [a, b]}))?;
        let curve = r
            .get("curves")
            .and_then(Value::as_array)
            .and_then(|c| c.first())
            .and_then(Value::as_str)
            .ok_or_else(|| Error::reply("sketch.line3d", "no curve id"))?;
        out.push((sketch, curve.to_string()));
    }
    // Held where they are: a sample's strips then need no planes.
    let ends: Vec<String> = out
        .iter()
        .flat_map(|(_, c)| [format!("{c}.start"), format!("{c}.end")])
        .collect();
    if !ends.is_empty() {
        h.run(
            "sketch.constraint.fix",
            &json!({"sketch": sketch, "entities": ends, "fixed": true}),
        )?;
    }
    h.run("sketch.finish", &json!({}))?;
    Ok(out)
}

/// The `samples` entry: every cable type, round and flat, side by side on straight paths, end A
/// stripped to show the layers.
pub fn samples(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let length = p.get("length").and_then(Value::as_f64).unwrap_or(80.0);
    if !(20.0..=2000.0).contains(&length) {
        return Err(Error::invalid("length", "between 20 and 2000 mm"));
    }
    let strip = p.get("strip").and_then(Value::as_bool).unwrap_or(true);
    let awg = p.get("awg").and_then(Value::as_str).unwrap_or("20");
    let colors = p
        .get("colors")
        .and_then(Value::as_str)
        .filter(|c| *c != "auto");
    let mut specs = Vec::new();
    for t in CableType::all() {
        for shape in shapes_for(t) {
            let mut params = json!({
                "cable_type": t.id(),
                "layout": if shape == Shape::Flat { "flat" } else { "round" },
                "awg": awg,
                "name": format!("Sample {}{}", t.title(), if shape == Shape::Flat { " flat" } else { "" }),
                "conductor": "solid",
            });
            if let Some(c) = colors {
                params["colors"] = json!(c);
            }
            let mut spec = CableSpec::from_params(&params)?;
            if strip {
                let j = (0.2 * length).round();
                let i = (0.08 * length).round();
                spec.strip = Strip {
                    a_jacket: if spec.jacket { j } else { 0.0 },
                    a_insulation: i,
                    ..Default::default()
                };
            }
            specs.push(spec);
        }
    }
    // Rows far enough apart for the widest cable.
    let pitch = specs
        .iter()
        .map(|s| Section::new(s).outside())
        .fold(0.0, f64::max)
        + 4.0;
    let lines: Vec<(V3, V3)> = (0..specs.len())
        .map(|i| {
            (
                [0.0, -(i as f64) * pitch, 0.0],
                [length, -(i as f64) * pitch, 0.0],
            )
        })
        .collect();
    let paths = line3d(h, &lines)?;
    let mut doc = Document::load(h)?;
    let mut made = Vec::new();
    let count = specs.len();
    for (i, (spec, (sketch, curve))) in specs.iter().zip(paths).enumerate() {
        h.progress(i as f32 / count as f32, &spec.name);
        let picks = [PathPick::Curve(CurveRef { sketch, curve })];
        let tag = cable::unique_tag(h, &spec.name, &doc)?;
        let place = cable::Place::enter_new(h, &tag)?;
        let mut built = cable::build(
            h,
            spec,
            &picks,
            cable::PathOptions::default(),
            &mut doc,
            Some(tag),
            &[],
            &[lines[i]],
        )?;
        built.record.component = Some(place.component);
        place.leave(h)?;
        doc.upsert(built.record);
        made.push(built.summary);
    }
    doc.save(h)?;
    Ok(json!({"cables": made.len(), "made": made}))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_dressed_wire_copies_the_trunk_wires_way_out_of_its_terminal() {
        // The trunk wire: up out of its terminal 4 mm, 8 mm toward -y, down to the floor, along
        // it in +x, and the same at its other end. Another wire, its terminals 10 mm behind the
        // trunk wire's (A) and 10 mm past them (B), in the lane 2 mm to the trunk's right (-y).
        let up = Some([0.0, 0.0, 1.0]);
        let ways = [
            vec![
                [0.0, 0.0, 10.0],
                [0.0, 0.0, 14.0],
                [0.0, -8.0, 14.0],
                [0.0, -8.0, 1.0],
            ],
            vec![
                [100.0, 0.0, 10.0],
                [100.0, 0.0, 14.0],
                [100.0, -8.0, 14.0],
                [100.0, -8.0, 1.0],
            ],
        ];
        let mid = vec![[0.0, -8.0, 1.0], [100.0, -8.0, 1.0]];
        let bends = route::Bends {
            radius: 2.0,
            hard: 1.0,
        };
        let a = route::End {
            at: [-10.0, 0.0, 10.0],
            out: up,
        };
        let b = route::End {
            at: [110.0, 0.0, 10.0],
            out: up,
        };
        let (pts, _) = dressed_route(
            &a,
            &b,
            &mid,
            2.0,
            2.0,
            &ways,
            &[Vec::new(), Vec::new()],
            [0.0, 0.0],
            bends,
            false,
        )
        .expect("dressed");
        assert!(
            dressed_route(
                &route::End {
                    at: a.at,
                    out: Some([1.0, 0.0, 0.0])
                },
                &b,
                &mid,
                2.0,
                2.0,
                &ways,
                &[Vec::new(), Vec::new()],
                [0.0, 0.0],
                bends,
                false
            )
            .is_err(),
            "an end facing another way isn't dressed"
        );
        // The same way out (up 4, across, down to the floor), 2 mm further across: into its lane.
        let want = [
            [-10.0, 0.0, 10.0],
            [-10.0, 0.0, 14.0],
            [-10.0, -10.0, 14.0],
            [-10.0, -10.0, 1.0],
        ];
        for (p, w) in pts.iter().zip(want) {
            assert!(dist(*p, w) < 1e-9, "{pts:?}");
        }
        let back = [
            [110.0, 0.0, 10.0],
            [110.0, 0.0, 14.0],
            [110.0, -10.0, 14.0],
            [110.0, -10.0, 1.0],
        ];
        for (p, w) in pts.iter().rev().zip(back) {
            assert!(dist(*p, w) < 1e-9, "{pts:?}");
        }
        // Along its lane between.
        assert!(pts.iter().all(|p| p[2] > 0.99), "{pts:?}");
        // One whose terminal the trunk's run passes, 50 mm along (combed in): the same way out of
        // it, down into its lane beside the run there, and on along it.
        let c = route::End {
            at: [50.0, 0.0, 10.0],
            out: up,
        };
        let (pts, _) = dressed_route(
            &c,
            &b,
            &mid,
            2.0,
            2.0,
            &ways,
            &[Vec::new(), Vec::new()],
            [0.0, 0.0],
            bends,
            false,
        )
        .expect("combed");
        let want = [
            [50.0, 0.0, 10.0],
            [50.0, 0.0, 14.0],
            [50.0, -10.0, 14.0],
            [50.0, -10.0, 1.0],
        ];
        for (p, w) in pts.iter().zip(want) {
            assert!(dist(*p, w) < 1e-9, "{pts:?}");
        }
        assert!(
            pts.iter().all(|p| p[0] > 49.99),
            "never back toward the trunk wire's terminal: {pts:?}"
        );
    }

    use super::*;

    #[test]
    fn edge_ends() {
        // A full circle of radius 5 round (0, 0, 2): start (5,0,2), middle (-5,0,2).
        let e =
            json!({"start": [5, 0, 2], "end": [5, 0, 2], "mid": [-5, 0, 2], "length": 31.4159265});
        assert!(dist(edge_end(&e, None).unwrap().at, [0.0, 0.0, 2.0]) < 1e-9);
        // A quarter arc: its center, leaving along its axis (Z).
        let r = 4.0_f64;
        let e = json!({"start": [r, 0, 0], "end": [0, r, 0], "mid": [r / 2f64.sqrt(), r / 2f64.sqrt(), 0], "length": r * std::f64::consts::FRAC_PI_2});
        let end = edge_end(&e, None).unwrap();
        assert!(dist(end.at, [0.0, 0.0, 0.0]) < 1e-9);
        assert!(end.either_way && dot(end.out.unwrap(), [0.0, 0.0, 1.0]).abs() > 0.999);
        // A straight edge picked near its end, and in its middle.
        let e = json!({"start": [0, 0, 0], "end": [10, 0, 0], "mid": [5, 0, 0], "length": 10});
        assert_eq!(
            edge_end(&e, Some([9.0, 0.1, 0.0])).unwrap().at,
            [10.0, 0.0, 0.0]
        );
        assert_eq!(
            edge_end(&e, Some([5.5, 0.0, 0.0])).unwrap().at,
            [5.0, 0.0, 0.0]
        );
    }

    #[test]
    fn face_ends() {
        let f = json!({"centroid": [1, 2, 3], "plane_normal": [0, 0, 1]});
        let e = face_end(&f).unwrap();
        assert_eq!(e.at, [1.0, 2.0, 3.0]);
        assert_eq!(e.out, Some([0.0, 0.0, 1.0]));
        assert!(!e.either_way);
        // A half cylinder's centroid is off its axis: it is put back on it.
        let f = json!({"centroid": [3, 0, 7], "cylinder": {"origin": [0, 0, 0], "axis": [0, 0, 1], "radius": 5}});
        assert_eq!(face_end(&f).unwrap().at, [0.0, 0.0, 7.0]);
    }

    #[test]
    fn ends_of_a_route() {
        let face = |at: V3, out: V3| WireEnd {
            at,
            out: Some(out),
            either_way: false,
        };
        // One end: `length` straight out of it.
        let (a, b) = route_ends(&[face([0.0; 3], [0.0, 0.0, -1.0])], 30.0).unwrap();
        assert_eq!((a.at, b.at), ([0.0; 3], [0.0, 0.0, -30.0]));
        // None: along X from the origin.
        let (_, b) = route_ends(&[], 50.0).unwrap();
        assert_eq!(b.at, [50.0, 0.0, 0.0]);
        // An axis leaves toward the other end.
        let hole = WireEnd {
            at: [0.0; 3],
            out: Some([0.0, 0.0, -1.0]),
            either_way: true,
        };
        let (a, _) = route_ends(&[hole, face([0.0, 0.0, 40.0], [0.0, 0.0, -1.0])], 0.0).unwrap();
        assert_eq!(a.out, Some([0.0, 0.0, 1.0]));
        assert!(route_ends(&[hole, hole], 0.0).is_err());
    }
}

/// The `bunch` entry: the cables picked laid again along one shared path, the longest first and
/// each of the rest keeping to the ones before (as a harness is dressed), branching off near
/// its own ends. Their ends, terminations and settings stay as they are.
pub fn bunch(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let tags = picked_tags(h, p, "bunch")?;
    // A dress made round them as they were won't fit them laid again: taken down first (Dress
    // them again after).
    let undressed = crate::dress::remove_dress_over(h, &tags, false)?;
    let out = bunch_tags(h, tags.clone(), 0.4, 0.0)?;
    // (They're a harness now: later wires going their way join them.)
    let mut doc = Document::load(h)?;
    for c in doc.cables.iter_mut().filter(|c| tags.contains(&c.tag)) {
        c.bunched = true;
    }
    doc.save(h)?;
    let mut reply = json!({"bunched": out.done});
    let left: Vec<&str> = out
        .done
        .iter()
        .filter(|d| d.get("kept").is_some())
        .filter_map(|d| d["cable"].as_str())
        .collect();
    let mut notes: Vec<String> = Vec::new();
    if !left.is_empty() {
        notes.push(format!(
            "{} left as laid: no clear way beside the others",
            left.join(", ")
        ));
    }
    // (Laid side by side but nowhere touching: said so, since Dress has nothing to go round.)
    let mut polys = Vec::new();
    let mut radii = Vec::new();
    let mut laid = Vec::new();
    for c in doc.cables.iter().filter(|c| tags.contains(&c.tag)) {
        polys.push(crate::dress::route_points(h, c)?);
        radii.push(c.outside / 2.0);
        laid.push(c.tag.clone());
    }
    let runs = crate::dress::shared_runs(&polys, &radii, false);
    let apart: Vec<&str> = (0..laid.len())
        .filter(|i| !runs.iter().any(|r| r.members.contains(i)))
        .map(|i| laid[i].as_str())
        .filter(|t| !left.contains(t))
        .collect();
    if !apart.is_empty() {
        notes.push(format!(
            "{} nowhere touching the others: short leads lie side by side as far apart as their terminals, and wires in a duct lie loose (nothing there to dress)",
            apart.join(", ")
        ));
    }
    if !notes.is_empty() {
        reply["notes"] = json!(notes);
    }
    if !undressed.is_empty() {
        reply["undressed"] = json!(undressed);
    }
    Ok(reply)
}

/// The cables picked (a body of each), by tag; at least two.
pub(crate) fn picked_tags(h: &mut dyn Host, p: &Value, what: &str) -> Result<Vec<String>> {
    let doc = Document::load(h)?;
    let mut tags: Vec<String> = Vec::new();
    for pick in p
        .get("cables")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(body) = pick.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(rec) = doc.cables.iter().find(|c| c.owns(body)) else {
            return Err(Error::invalid(
                "cables",
                format!("`{body}` is not part of a cable made by CableCauldron"),
            ));
        };
        if !tags.contains(&rec.tag) {
            tags.push(rec.tag.clone());
        }
    }
    if tags.len() < 2 {
        return Err(Error::invalid(
            "cables",
            format!("pick a body of each of two or more cables to {what}"),
        ));
    }
    Ok(tags)
}

/// What a bunch was laid as: each cable done, the trunk's run (the trunk wire's route between
/// its ways out of its terminals), how far along it from its start and from its end each cable
/// joins and leaves it, how far out the furthest lane is, the widest cable's radius and the
/// trunk's bend radius.
#[allow(dead_code)] // (Dress reads the routes as drawn now; these say how Bunch laid them.)
struct Bunched {
    done: Vec<Value>,
    trunk: Vec<V3>,
    spans: Vec<(f64, f64)>,
    widest_lane: f64,
    widest_r: f64,
    trunk_bend: f64,
}

thread_local! {
    /// Bunch: how far along the trunk (from its start, from its end) the cable laid last joins
    /// and leaves it.
    pub static LAST_SPAN: std::cell::Cell<Option<(f64, f64)>> = const { std::cell::Cell::new(None) };
}

/// How far along a polyline the point on it nearest `p` is, and how far `p` is from it.
fn poly_project(poly: &[V3], p: V3) -> (f64, f64) {
    let mut best = (0.0, f64::INFINITY);
    let mut acc = 0.0;
    for w in poly.windows(2) {
        let d = sub(w[1], w[0]);
        let l2 = dot(d, d);
        let t = if l2 < 1e-12 {
            0.0
        } else {
            (dot(sub(p, w[0]), d) / l2).clamp(0.0, 1.0)
        };
        let q = add(w[0], scale(d, t));
        let dd = dist(p, q);
        if dd < best.1 {
            best = (acc + t * l2.sqrt(), dd);
        }
        acc += l2.sqrt();
    }
    best
}

/// Lay `tags` together: the one in the middle of them first, as the trunk (room for the whole
/// bunch along it, square, its bends `bend_extra` wider), then each of the others beside it,
/// `gap` mm from the next (0: touching), dressed (see `dressed_route`).
fn bunch_tags(
    h: &mut dyn Host,
    mut tags: Vec<String>,
    gap: f64,
    bend_extra: f64,
) -> Result<Bunched> {
    let doc = Document::load(h)?;
    // The trunk is the wire that comes furthest: its end the furthest from where the bunch goes
    // (and then its other end the furthest from where it comes from). Its route passes the
    // others' terminals on its way, and they come down into lanes beside it there, as wires are
    // combed into a run from a row of terminals.
    let ends_of = |t: &String| -> Vec<V3> {
        doc.cables
            .iter()
            .find(|c| &c.tag == t)
            .map(|c| c.ends.iter().filter_map(|e| v3(e.get("point"))).collect())
            .unwrap_or_default()
    };
    let first = ends_of(&tags[0]);
    let (mut ga, mut gb) = (Vec::new(), Vec::new());
    for t in &tags {
        let e = ends_of(t);
        if e.len() == 2 && first.len() == 2 {
            let swap = dist(e[0], first[0]) + dist(e[1], first[1])
                > dist(e[0], first[1]) + dist(e[1], first[0]);
            ga.push(if swap { e[1] } else { e[0] });
            gb.push(if swap { e[0] } else { e[1] });
        }
    }
    if ga.len() == tags.len() {
        let mean = |v: &[V3]| {
            scale(
                v.iter().fold([0.0; 3], |s, p| add(s, *p)),
                1.0 / v.len() as f64,
            )
        };
        let (ca, cb) = (mean(&ga), mean(&gb));
        let reach = |i: usize| (dist(ga[i], cb), dist(gb[i], ca));
        // (Both ends: from a row of terminals all as far, the one whose other end is furthest.)
        let far = (0..tags.len()).max_by(|i, j| {
            let (x, y) = (reach(*i), reach(*j));
            (x.0 + x.1)
                .total_cmp(&(y.0 + y.1))
                .then(x.0.total_cmp(&y.0))
        });
        if let Some(far) = far {
            let t = tags.remove(far);
            tags.insert(0, t);
        }
    }
    // The rest in order from it: the one whose ends are nearest its first, so each lies beside
    // the one before it.
    let from = ends_of(&tags[0]);
    if from.len() == 2 {
        let far = |t: &String| {
            let e = ends_of(t);
            if e.len() < 2 {
                return f64::INFINITY;
            }
            (dist(e[0], from[0]) + dist(e[1], from[1])).min(dist(e[0], from[1]) + dist(e[1], from[0]))
        };
        tags[1..].sort_by(|a, b| far(a).total_cmp(&far(b)));
    }
    // The bunch's width: each wire's size and the gap between; the trunk routed with that much
    // room either side of it (the others may all lie on one side).
    let sizes: Vec<f64> = tags
        .iter()
        .filter_map(|t| doc.cables.iter().find(|c| &c.tag == t))
        .map(|c| c.outside)
        .collect();
    let width: f64 = sizes.iter().map(|d| d + gap).sum();
    let width = 2.0 * (width - 0.5 * sizes.first().copied().unwrap_or(0.0));
    let mut done = Vec::new();
    let mut trunk: Vec<V3> = Vec::new();
    let mut trunk_r = 0.0;
    let mut trunk_bend = 0.0;
    let mut slots: std::collections::BTreeMap<String, f64> = Default::default();
    let mut dress: Option<crate::grid::Dress> = None;
    let mut spans = Vec::new();
    let mut widest_lane: f64 = 0.0;
    let mut widest_r: f64 = 0.0;
    let mut k = 0;
    while k < tags.len() {
        let tag = &tags[k].clone();
        k += 1;
        let k = k - 1;
        let doc = Document::load(h)?;
        let Some(rec) = doc.cables.iter().find(|c| &c.tag == tag).cloned() else {
            continue;
        };
        let Some(body) = crate::object::any_live_body(h, &rec)? else {
            continue;
        };
        // The first lays the trunk; the rest lie beside it, side by side, dressed.
        let r = rec.outside / 2.0;
        widest_r = widest_r.max(r);
        // Its place across the bunch: the order its ends lie in beside the trunk (red, blue,
        // gray as their terminals are), so none crosses another; each its own distance out.
        let place = slots.get(tag).copied().unwrap_or(k as f64);
        let offset = if k == 0 {
            0.0
        } else {
            (trunk_r + r + gap) * place.abs().max(1.0)
        };
        widest_lane = widest_lane.max(offset);
        crate::grid::set_prefs(crate::grid::Prefs {
            lane: None,
            ignore: tags[k + 1..].to_vec(),
            trunk: (k > 0 && trunk.len() >= 2).then(|| (trunk.clone(), offset, trunk_bend)),
            bend_extra: if k == 0 { bend_extra } else { 0.0 },
            bundle: (k == 0).then_some(width),
            dress: if k > 0 { dress.clone() } else { None },
            ..Default::default()
        });
        h.progress(k as f32 / tags.len() as f32, tag);
        LAST_SPAN.with(|s| s.set(None));
        // Never worse than it was: a wire the grid can't lay with the others (it would take the
        // old planner's way, high and slanting) is left as it is.
        // The trunk wire stays as Insert (or the user) laid it: its route is the run the others
        // come to lie beside (laid again for the whole bunch's width it went the long way round,
        // by the walls).
        // Beside those of it laid already, touching, along the floor or in the ducts.
        // (The first afresh, the way for all of them: laid among the others it may have been moved
        // about. Not one routed by hand: that's the way that was wanted.)
        let by_hand = k == 0 && {
            let pts = crate::dress::route_points(h, &rec)?;
            let near = rec.corner_r.iter().copied().fold(trunk_bend_of(&rec), f64::max);
            rec.corners.len() < 2
                || !pts.iter().all(|p| {
                    rec.corners.windows(2).any(|w| {
                        crate::geom::dist_to_segment(*p, w[0], w[1]) < 0.45 * near + 1.0
                    })
                })
        };
        let beside = if by_hand {
            Err(Error::unsupported(KEPT.to_string()))
        } else {
            let along = crate::grid::prefs();
            crate::grid::set_prefs(crate::grid::Prefs {
                ignore: tags[k + 1..].to_vec(),
                attract: tags[..k].to_vec(),
                attract_cost: 0.02,
                ..Default::default()
            });
            KEEP_IF_FALLBACK.with(|f| f.set(true));
            crate::grid::ONLY_NET.with(|n| n.set(true));
            // (The first with room beside it for the rest.)
            let others: f64 = sizes.iter().skip(1).map(|d| d + 0.1).sum();
            crate::floor::ROOM.with(|r| r.set(if k == 0 { others } else { 0.0 }));
            // (A tie round all of them side by side goes under them.)
            let across: f64 = sizes.iter().sum();
            crate::floor::LIFT.with(|l| l.set(crate::dress::TIE_THICK * crate::dress::tie_scale(across)));
            let out = edit(
                h,
                &json!({"cable": [{"type": "body", "name": body}], "replan": true}),
            );
            crate::grid::ONLY_NET.with(|n| n.set(false));
            crate::floor::ROOM.with(|r| r.set(0.0));
            crate::floor::LIFT.with(|l| l.set(0.0));
            KEEP_IF_FALLBACK.with(|f| f.set(false));
            crate::grid::set_prefs(along);
            out
        };
        let old_way = matches!(&beside, Err(Error::Unsupported(r)) if r.contains(KEPT));
        let out = if k == 0 || !old_way {
            beside
        } else {
            KEEP_IF_FALLBACK.with(|f| f.set(true));
            let out = edit(
                h,
                &json!({"cable": [{"type": "body", "name": body}], "replan": true}),
            );
            KEEP_IF_FALLBACK.with(|f| f.set(false));
            out
        };
        let mut kept = matches!(&out, Err(Error::Unsupported(r)) if r.contains(KEPT));
        // Not dressed beside the trunk (its terminal not in a row with the trunk wire's): laid on
        // the grid again, kept beside those laid already wherever it can go their way.
        let out = if kept && k > 0 {
            // Beside the one laid last on its side (the trunk, for the first there).
            let side = slots.get(tag).copied().unwrap_or(0.0).signum();
            let next_to = tags[1..k]
                .iter()
                .rev()
                .find(|t| {
                    slots.get(*t).copied().unwrap_or(0.0).signum() == side
                        && done
                            .iter()
                            .any(|d: &Value| d["cable"] == json!(t) && d.get("kept").is_none())
                })
                .cloned()
                .unwrap_or_else(|| tags[0].clone());
            h.log(&format!(
                "bunch: {tag} (place {:+}) beside {next_to}",
                slots.get(tag).copied().unwrap_or(0.0)
            ));
            let laid: Vec<String> = vec![next_to];
            crate::grid::set_prefs(crate::grid::Prefs {
                ignore: tags[k + 1..].to_vec(),
                attract: laid,
                attract_cost: 0.02,
                ..Default::default()
            });
            KEEP_IF_FALLBACK.with(|f| f.set(true));
            let again = edit(
                h,
                &json!({"cable": [{"type": "body", "name": body}], "replan": true}),
            );
            KEEP_IF_FALLBACK.with(|f| f.set(false));
            kept = matches!(&again, Err(Error::Unsupported(r)) if r.contains(KEPT));
            if !kept {
                h.log(&format!("bunch: {tag} laid beside the others on the grid"));
            }
            again
        } else {
            out
        };
        let out = match out {
            Err(_) if kept && k == 0 => {
                done.push(json!({"cable": tag, "trunk": true}));
                json!({})
            }
            Err(_) if kept => {
                h.log(&format!(
                    "bunch: {tag} left as it was (no way to lay it with the others)"
                ));
                done.push(json!({"cable": tag, "kept": true}));
                json!({})
            }
            other => other?,
        };
        if !kept {
            done.push(json!({"cable": tag, "length_mm": out.get("length_mm")}));
        }
        if kept && k > 0 {
            continue;
        }
        if k == 0 {
            // (The trunk wire kept as it was: its run as drawn now, its corners found again.)
            let (full, full_r) = if kept {
                // (Its corners found again from its lines and arcs as drawn, each with its radius.)
                let pts = crate::dress::route_points(h, &rec)?;
                // (As planned, when the drawing still follows it: every point of it near the
                // corners' polyline, within the widest bend's cut.)
                let widest = rec
                    .corner_r
                    .iter()
                    .copied()
                    .fold(0.0, f64::max)
                    .max(trunk_bend_of(&rec));
                let follows = rec.corners.len() >= 2
                    && pts.iter().step_by(2).all(|p| {
                        rec.corners.windows(2).any(|w| {
                            crate::geom::dist_to_segment(*p, w[0], w[1]) < 0.45 * widest + 1.0
                        })
                    })
                    && rec
                        .corners
                        .first()
                        .zip(pts.first())
                        .is_some_and(|(a, b)| dist(*a, *b) < 1.0)
                    && rec
                        .corners
                        .last()
                        .zip(pts.last())
                        .is_some_and(|(a, b)| dist(*a, *b) < 1.0);
                if follows {
                    (rec.corners.clone(), rec.corner_r.clone())
                } else {
                    match crate::dress::run_corners(&pts, 0.0) {
                        Some((c, r))
                            if c.len() >= 2
                                && c.iter()
                                    .all(|q| pts.iter().any(|p| dist(*p, *q) < 3.0 * widest)) =>
                        {
                            (square_up(&c), r)
                        }
                        _ => (route::simplify(&pts, 0.4), Vec::new()),
                    }
                }
            } else {
                (
                    LAST_CORNERS.with(|c| c.borrow().clone()),
                    LAST_CORNER_R.with(|c| c.borrow().clone()),
                )
            };
            // Its run, which the others lie beside, and its ways out of its terminals to it (for
            // the others to copy: every wire into a row of terminals with the same bends). Where it
            // comes off its terminal down to a lower surface (up, over, down to the floor), its run
            // starts where it lands there; else not down its own end into its terminal, nor its
            // short legs by it (round a spade's screw): back to its long runs, a long lead out of
            // its terminal shared to a little short of it.
            let short = (4.0 * trunk_bend_of(&rec)).max(20.0);
            let end_way = |pts: &[V3]| -> (Vec<V3>, usize, V3) {
                if pts.len() >= 4 {
                    let top = pts[1][2];
                    let total = poly_len(pts);
                    let mut acc = dist(pts[0], pts[1]);
                    for j in 2..pts.len() - 1 {
                        acc += dist(pts[j - 1], pts[j]);
                        if acc > 0.4 * total {
                            break;
                        }
                        let next = sub(pts[j + 1], pts[j]);
                        if pts[j][2] < top - 3.0
                            && next[2].abs() < 1e-6
                            && next[0].abs() + next[1].abs() > 1e-6
                        {
                            return (pts[..=j].to_vec(), j, pts[j]);
                        }
                    }
                }
                if pts.len() >= 2 && dist(pts[0], pts[1]) >= 2.0 * short {
                    let moved = add(
                        pts[0],
                        scale(unit(sub(pts[1], pts[0])).unwrap_or([0.0; 3]), short),
                    );
                    return (vec![pts[0], moved], 0, moved);
                }
                let mut i = 1.min(pts.len().saturating_sub(2));
                while i + 2 < pts.len() && dist(pts[i], pts[i + 1]) < short {
                    i += 1;
                }
                (pts[..=i].to_vec(), i, pts[i])
            };
            trunk = Vec::new();
            if full.len() >= 2 {
                let (a_way, ai, ap) = end_way(&full);
                let rev: Vec<V3> = full.iter().rev().copied().collect();
                let (b_way, bi, bp) = end_way(&rev);
                let last = full.len() - 1 - bi;
                if ai < last {
                    trunk.push(ap);
                    trunk.extend(full[ai + 1..last].iter().copied());
                    trunk.push(bp);
                    trunk.dedup_by(|x, y| dist(*x, *y) < 1e-6);
                    let sec = Section::new(&rec.spec);
                    let mut depth = [0.0; 2];
                    for k in 0..2 {
                        if let Some(st) = rec.strip.in_place.get(["a", "b"][k]) {
                            depth[k] = cable::insert_depth_at(h, st, &sec, rec.ends.get(k))?;
                        }
                    }
                    let r1 = |v: &[V3]| {
                        v.iter()
                            .map(|p| p.map(|x| (x * 10.0).round() / 10.0))
                            .collect::<Vec<_>>()
                    };
                    h.log(&format!(
                        "bunch: corners {:?}; ways out {:?} / {:?}",
                        r1(&full),
                        r1(&a_way),
                        r1(&b_way)
                    ));
                    // (The corners' radii, where the corners are the trunk's own; else the
                    // wire's usual bends.)
                    let radii_of = |way: &[V3], from_end: bool| -> Vec<f64> {
                        if full_r.len() != full.len() {
                            return Vec::new();
                        }
                        let src: Vec<(V3, f64)> = if from_end {
                            full.iter()
                                .rev()
                                .copied()
                                .zip(full_r.iter().rev().copied())
                                .collect()
                        } else {
                            full.iter().copied().zip(full_r.iter().copied()).collect()
                        };
                        way.iter()
                            .enumerate()
                            .map(|(k, p)| {
                                src.get(k)
                                    .filter(|(q, _)| dist(*q, *p) < 1e-6)
                                    .map_or(0.0, |x| x.1)
                            })
                            .collect()
                    };
                    let a_r = radii_of(&a_way, false);
                    let b_r = radii_of(&b_way, true);
                    dress = Some(crate::grid::Dress {
                        approach: [a_way, b_way],
                        approach_r: [a_r, b_r],
                        depth,
                    });
                }
            }
            h.log(&format!(
                "bunch: trunk {} along {:?}",
                tag,
                trunk
                    .iter()
                    .map(|p| p.map(|x| x.round() as i64))
                    .collect::<Vec<_>>()
            ));
            slots = bunch_slots(&doc, &tags, &trunk);
            // Room beside the trunk for the wires on each side of it: where the outermost lane
            // on a side would run into a part (the trunk laid close along a row of blocks), the
            // trunk's run is moved over, away from that side, as far as they need (whole lanes),
            // its ways out of its terminals carried over with it, and the trunk wire laid again
            // along it.
            if trunk.len() >= 2
                && let Some(d) = dress.clone()
            {
                let r_f = sizes.iter().skip(1).copied().fold(0.0, f64::max) / 2.0;
                let pitch = r + r_f + gap;
                let bend = rec.spec.bends(&Section::new(&rec.spec)).radius;
                // Which side of the trunk each of the others' ends lie (square_lane's sign).
                let side_of = |p: V3| -> f64 {
                    let (s_at, _) = poly_project(&trunk, p);
                    let (q, seg) = poly_at(&trunk, s_at);
                    let dir = unit(sub(trunk[(seg + 1).min(trunk.len() - 1)], trunk[seg]))
                        .unwrap_or([1.0, 0.0, 0.0]);
                    let left = cross(dir, [0.0, 0.0, 1.0]);
                    dot(sub(p, q), left)
                };
                let mut n = [0.0f64; 2];
                for t in &tags[1..] {
                    let pts: Vec<V3> = doc
                        .cables
                        .iter()
                        .find(|c| &c.tag == t)
                        .map(|c| c.ends.iter().filter_map(|e| v3(e.get("point"))).collect())
                        .unwrap_or_default();
                    let lean: f64 = pts.iter().map(|p| side_of(*p)).sum();
                    n[(lean < 0.0) as usize] += 1.0;
                }
                let mut probe = cable::part_probe(h, "", &trunk)?.without_cables(&tags);
                let near: Vec<V3> = d.approach.iter().flatten().copied().collect();
                let whole = cable::part_probe(h, "", &near)?;
                let mut clear = |h: &mut dyn Host, off: f64, rad: f64| -> Result<bool> {
                    let Some(lane) = square_lane(&trunk, off) else {
                        return Ok(true);
                    };
                    let plan = route::fillet_radii(&lane, &vec![bend; lane.len()]);
                    if plan.pieces.is_empty() {
                        return Ok(true);
                    }
                    let pts = route::probe_points(&plan, 0.9 * rad, rad.max(0.5), 0.0);
                    Ok(probe.hits(h, &pts)?.is_empty())
                };
                // The whole of the trunk wire moved over by `off`: its new lane, its ways out and
                // its corners. Its ways out go with it, or, where one would then run into a part
                // (the edge of the board it comes down by), that one stays where it was.
                let over = |h: &mut dyn Host, off: f64| -> Result<Option<(Vec<V3>, [Vec<V3>; 2], Vec<V3>)>> {
                    let Some(all) = square_lane(&trunk, off) else {
                        return Ok(None);
                    };
                    let m = trunk.len() - 1;
                    for [stay_a, stay_b] in [[false, false], [false, true], [true, false], [true, true]] {
                        let mut lane = all.clone();
                        if (stay_a || stay_b) && m < 2 || (stay_a && stay_b && m < 3) {
                            continue;
                        }
                        // (Its last stretch as it was, met by the one before it moved over.)
                        let mut stay = |end: usize, next: usize| {
                            if let Some(d) = unit(sub(trunk[next], trunk[end])) {
                                lane[next] = add(trunk[end], scale(d, dot(sub(lane[next], trunk[end]), d)));
                            }
                            lane[end] = trunk[end];
                        };
                        if stay_a {
                            stay(0, 1);
                        }
                        if stay_b {
                            stay(m, m - 1);
                        }
                        let (Some(a_way), Some(b_way)) = (
                            carry(&d.approach[0], sub(lane[0], trunk[0])),
                            carry(&d.approach[1], sub(lane[m], trunk[m])),
                        ) else {
                            continue;
                        };
                        let mut corners: Vec<V3> = a_way.clone();
                        corners.extend(lane[1..m].iter().copied());
                        corners.extend(b_way.iter().rev().copied());
                        corners.dedup_by(|x, y| dist(*x, *y) < 1e-6);
                        let plan = route::fillet_radii(&corners, &vec![bend; corners.len()]);
                        if plan.pieces.is_empty() {
                            continue;
                        }
                        let pts = route::probe_points(&plan, r, r.max(0.5), 3.0 * r + 1.0);
                        if whole.part_hits(h, &pts)?.is_empty() {
                            return Ok(Some((lane, [a_way, b_way], corners)));
                        }
                    }
                    Ok(None)
                };
                let mut shift = None;
                for (i, sgn) in [(0usize, 1.0f64), (1, -1.0)] {
                    // (The outermost with room for a bend beside it too: it comes down off its
                    // own block into that lane.)
                    let outer = r_f + 0.6 * bend;
                    if n[i] == 0.0 || clear(h, sgn * pitch * n[i], outer)? {
                        continue;
                    }
                    let other = n[1 - i];
                    for j in 1..=(n[i] as usize + 3) {
                        let d = -sgn * pitch * j as f64;
                        if clear(h, d, r)?
                            && clear(h, d + sgn * pitch * n[i], outer)?
                            && (other == 0.0 || clear(h, d - sgn * pitch * other, r_f)?)
                            && let Some(m) = over(h, d)?
                        {
                            shift = Some((d, m));
                            break;
                        }
                    }
                    break;
                }
                if let Some((shift, (moved, [a_way, b_way], corners))) = shift {
                    let radii = if full_r.len() == corners.len() {
                        full_r.clone()
                    } else {
                        Vec::new()
                    };
                    h.log(&format!(
                        "bunch: trunk {tag} moved {shift:+.1} mm over to make room beside it"
                    ));
                    crate::grid::set_prefs(crate::grid::Prefs {
                        exact: Some((corners.clone(), radii)),
                        ..Default::default()
                    });
                    let relaid = edit(
                        h,
                        &json!({"cable": [{"type": "body", "name": body}], "replan": true}),
                    );
                    crate::grid::set_prefs(Default::default());
                    match relaid {
                        Ok(_) => {
                            trunk = moved;
                            dress = Some(crate::grid::Dress {
                                approach: [a_way, b_way],
                                approach_r: d.approach_r.clone(),
                                depth: d.depth,
                            });
                            if let Some(last) = done.last_mut() {
                                last["moved_mm"] = json!((shift * 10.0).round() / 10.0);
                            }
                        }
                        Err(e) => h.log(&format!("bunch: trunk {tag} couldn't be moved over: {e}")),
                    }
                }
            }
            // The others from the trunk out, each side in turn: each lies beside the one before it
            // on its side (so none crosses another to its place).
            let mut rest: Vec<String> = tags[1..].to_vec();
            rest.sort_by(|x, y| {
                let (sx, sy) = (
                    slots.get(x).copied().unwrap_or(0.0),
                    slots.get(y).copied().unwrap_or(0.0),
                );
                sx.abs().total_cmp(&sy.abs())
            });
            tags.truncate(1);
            tags.extend(rest);
            trunk_r = r;
            trunk_bend = rec.spec.bends(&Section::new(&rec.spec)).radius + bend_extra;
            spans.push((0.0, 0.0));
        } else {
            // Where it joined the trunk and left it (none: along its whole run, as the trunk).
            spans.push(LAST_SPAN.with(|s| s.get()).unwrap_or((0.0, 0.0)));
        }
    }
    crate::grid::set_prefs(Default::default());
    put_back(h, &doc, &mut done)?;
    Ok(Bunched {
        done,
        trunk,
        spans,
        widest_lane,
        widest_r,
        trunk_bend,
    })
}

/// Corners found again from a drawn route, nudged square: a stretch within a degree or so of an
/// axis put on it (its next corner moved), so a lane beside it can be laid square too.
fn square_up(pts: &[V3]) -> Vec<V3> {
    let mut out = pts.to_vec();
    for i in 1..out.len() {
        let d = sub(out[i], out[i - 1]);
        let len = crate::geom::norm(d);
        if len < 1e-9 {
            continue;
        }
        let Some(k) = (0..3).max_by(|a, b| d[*a].abs().total_cmp(&d[*b].abs())) else {
            continue;
        };
        if d[k].abs() / len > 0.995 {
            let at = out[i];
            for j in 0..3 {
                if j != k {
                    let shift = out[i - 1][j] - at[j];
                    // (The last corner stays: it's the wire's own end.)
                    if i + 1 < out.len() {
                        out[i][j] += shift;
                    }
                }
            }
        }
    }
    out
}

/// A lane `offset` beside a square run (its runs along the axes, its corners square): level
/// stretches offset level, square to them, to the same side all along (right, looking along the
/// run, for a positive offset, kept on that side over a part and back); a climb offset to meet
/// both stretches it joins. Its corners, one per the run's. None when the run isn't square.
fn square_lane(run: &[V3], offset: f64) -> Option<Vec<V3>> {
    let n = run.len();
    if n < 2 {
        return None;
    }
    let dirs: Vec<V3> = run
        .windows(2)
        .map(|w| unit(sub(w[1], w[0])))
        .collect::<Option<Vec<_>>>()?;
    let axis = |d: V3| (0..3).find(|k| d[*k].abs() > 0.999);
    if dirs.iter().any(|d| axis(*d).is_none()) {
        return None;
    }
    let up = [0.0, 0.0, 1.0];
    // (Its right-hand side, as the other lanes count it.)
    let left = |d: V3| cross(d, up);
    let level = |d: V3| d[2].abs() < 0.5;
    // Each stretch's offset: level ones to their left (the side kept across a climb between
    // two that turn back on each other).
    let mut offs: Vec<Option<V3>> = vec![None; dirs.len()];
    let mut sign = 1.0;
    let mut last_level: Option<(usize, V3)> = None;
    for (k, d) in dirs.iter().enumerate() {
        if !level(*d) {
            continue;
        }
        let mut o = scale(left(*d), sign * offset);
        if let Some((j, prev)) = last_level
            && j + 1 < k
        {
            // Across a climb: the same side as before where the two lie the same way or back.
            let pl = left(dirs[j]);
            if dot(pl, left(*d)).abs() > 0.5 && dot(prev, o) < 0.0 {
                sign = -sign;
                o = scale(o, -1.0);
            }
        }
        offs[k] = Some(o);
        last_level = Some((k, o));
    }
    // Climbs: matching the stretch before (its offset square to it) and after.
    for k in 0..dirs.len() {
        if offs[k].is_some() {
            continue;
        }
        let before = (0..k).rev().find_map(|j| offs[j].map(|o| (dirs[j], o)));
        let after = (k + 1..dirs.len()).find_map(|j| offs[j].map(|o| (dirs[j], o)));
        let o = match (before, after) {
            (Some((db, ob)), Some((da, oa))) => {
                // Its part square to each neighbor's way, from that neighbor.
                let eb = left(db);
                let ea = left(da);
                if dot(eb, ea).abs() > 0.5 {
                    ob
                } else {
                    add(scale(eb, dot(ob, eb)), scale(ea, dot(oa, ea)))
                }
            }
            (Some((_, o)), None) | (None, Some((_, o))) => o,
            (None, None) => scale([1.0, 0.0, 0.0], offset),
        };
        offs[k] = Some(o);
    }
    let offs: Vec<V3> = offs.into_iter().collect::<Option<Vec<_>>>()?;
    let mut out = Vec::with_capacity(n);
    out.push(add(run[0], offs[0]));
    for i in 1..n - 1 {
        let (d0, o0, o1) = (dirs[i - 1], offs[i - 1], offs[i]);
        if dot(d0, dirs[i]).abs() > 0.5 {
            // (Straight on or back: no corner to meet at.)
            out.push(add(run[i], o0));
            continue;
        }
        out.push(add(add(run[i], o0), scale(d0, dot(o1, d0))));
    }
    out.push(add(run[n - 1], offs[n - 2]));
    Some(out)
}

/// A way out of a terminal (from the terminal to the run) for a run moved over by `v`: its last
/// corners moved with it, back to the first straight that lies the way it moved (which takes up
/// the move), else to the top of its lead, the stretch after it slanting over. Its end stays in
/// its terminal and its lead straight out of it. None: too short to take the move up.
fn carry(way: &[V3], v: V3) -> Option<Vec<V3>> {
    let mut w = way.to_vec();
    let Some(vu) = unit(v) else { return Some(w) };
    for j in (1..w.len()).rev() {
        let along = unit(sub(way[j], way[j - 1])).is_some_and(|e| dot(e, vu).abs() > 0.999);
        if j == 1 && !along {
            return (w.len() > 2).then_some(w);
        }
        w[j] = add(w[j], v);
        if along {
            return Some(w);
        }
    }
    None
}

/// No wire of a bunch ends up through another of it: one Bunch laid that runs into one it left
/// where it was, or into one laid before it, is put back as it was (`before`: the design as it
/// was when nothing ran into anything), until none does.
fn put_back(h: &mut dyn Host, before: &Document, done: &mut [Value]) -> Result<()> {
    let tag_of = |d: &Value| d["cable"].as_str().unwrap_or_default().to_string();
    let run_of = |h: &mut dyn Host, doc: &Document, tag: &str| -> Result<Option<(Vec<V3>, f64)>> {
        let Some(rec) = doc.cables.iter().find(|c| c.tag == tag) else {
            return Ok(None);
        };
        let pts = crate::dress::route_points(h, rec)?;
        Ok(Some((crate::dress::resample(&pts, 0.5), rec.outside / 2.0)))
    };
    // (Those left where they were looked at first, then the rest in the order they were laid.)
    let mut check: Vec<String> = done
        .iter()
        .rev()
        .filter(|d| d.get("kept").is_none())
        .chain(done.iter().filter(|d| d.get("kept").is_some()))
        .map(tag_of)
        .collect();
    while let Some(still) = check.pop() {
        let doc = Document::load(h)?;
        let Some((mine, r)) = run_of(h, &doc, &still)? else {
            continue;
        };
        for d in done.iter_mut() {
            let tag = tag_of(d);
            if tag == still || d.get("kept").is_some() || d.get("trunk").is_some() {
                continue;
            }
            let Some((theirs, r2)) = run_of(h, &doc, &tag)? else {
                continue;
            };
            let meets = theirs.iter().any(|p| {
                mine.windows(2)
                    .any(|w| crate::geom::dist_to_segment(*p, w[0], w[1]) < r + r2 + 0.02)
            });
            let was = before.cables.iter().find(|c| c.tag == tag);
            let (true, Some(was)) = (meets, was) else {
                continue;
            };
            let Some(body) = crate::object::any_live_body(h, was)? else {
                continue;
            };
            if was.corners.len() < 2 {
                continue;
            }
            h.log(&format!("bunch: {tag} runs into {still}: put back as it was"));
            crate::grid::set_prefs(crate::grid::Prefs {
                exact: Some((was.corners.clone(), was.corner_r.clone())),
                ..Default::default()
            });
            let back = edit(
                h,
                &json!({"cable": [{"type": "body", "name": body}], "replan": true}),
            );
            crate::grid::set_prefs(Default::default());
            back?;
            *d = json!({"cable": tag, "kept": true});
            check.push(tag);
        }
    }
    Ok(())
}

fn trunk_bend_of(rec: &crate::store::CableRecord) -> f64 {
    rec.spec.bends(&Section::new(&rec.spec)).radius
}

/// Each bunched cable's place across the bunch, counted out from the trunk (0) either way: by
/// how far to the trunk's side its two ends lie.
fn bunch_slots(
    doc: &Document,
    tags: &[String],
    trunk: &[V3],
) -> std::collections::BTreeMap<String, f64> {
    let side_of = |p: V3| -> f64 {
        let mut best = (f64::INFINITY, 0.0);
        for w in trunk.windows(2) {
            let d = sub(w[1], w[0]);
            let l2 = dot(d, d);
            if l2 < 1e-9 {
                continue;
            }
            let t = (dot(sub(p, w[0]), d) / l2).clamp(0.0, 1.0);
            let q = add(w[0], scale(d, t));
            let Some(sd) = unit(cross(d, [0.0, 0.0, 1.0])) else {
                continue;
            };
            // (One orientation for the whole trunk: square to it, to its left looking along it.)
            let dd = dist(p, q);
            if dd < best.0 {
                best = (dd, dot(sub(p, q), sd));
            }
        }
        best.1
    };
    let mut lean: Vec<(String, f64)> = tags
        .iter()
        .map(|t| {
            let s = doc.cables.iter().find(|c| &c.tag == t).map_or(0.0, |c| {
                c.ends
                    .iter()
                    .filter_map(|e| v3(e.get("point")))
                    .map(side_of)
                    .sum::<f64>()
            });
            (t.clone(), s)
        })
        .collect();
    let trunk_lean = lean.first().map_or(0.0, |x| x.1);
    lean.sort_by(|a, b| a.1.total_cmp(&b.1));
    let at = lean.iter().position(|x| x.1 == trunk_lean).unwrap_or(0) as f64;
    lean.iter()
        .enumerate()
        .map(|(i, (t, _))| (t.clone(), i as f64 - at))
        .collect()
}

#[cfg(test)]
mod bunch_lane_tests {
    use super::*;
    use crate::geom::norm;

    /// Along the floor, up a part's side and across its top: beside the run all the way, level
    /// where it lies level (never stacked on it), each stretch parallel to the run's.
    #[test]
    fn a_square_lane_keeps_beside_the_run_over_a_climb() {
        let run = vec![
            [-36.0, 81.0, 5.0],
            [-36.0, 49.0, 5.0],
            [42.0, 49.0, 5.0],
            [42.0, 49.0, 39.0],
            [42.0, -68.0, 39.0],
        ];
        let lane = square_lane(&run, 4.0).unwrap();
        assert_eq!(lane.len(), run.len());
        for (k, w) in lane.windows(2).enumerate() {
            let d = sub(w[1], w[0]);
            let r = sub(run[k + 1], run[k]);
            // Parallel to the run's stretch.
            assert!(
                norm(cross(d, r)) < 1e-6 * norm(r) * norm(d) + 1e-9,
                "{k}: {w:?} vs {:?}",
                &run[k..k + 2]
            );
            // At the run's height where it's level.
            if r[2].abs() < 1e-9 {
                assert!(
                    (w[0][2] - run[k][2]).abs() < 1e-9 && (w[1][2] - run[k + 1][2]).abs() < 1e-9,
                    "{k}"
                );
            }
        }
        // Along the floor on the right (-Y, going +X); across the top on the right (-X, going -Y).
        assert!(
            (lane[1][1] - 45.0).abs() < 1e-9 && (lane[2][1] - 45.0).abs() < 1e-9,
            "{lane:?}"
        );
        assert!((lane[4][0] - 38.0).abs() < 1e-9, "{lane:?}");
    }
}

#[cfg(test)]
mod conductor_pick_tests {
    use super::conductor_picks;
    use serde_json::json;

    #[test]
    fn one_end_then_a_terminal_per_conductor() {
        let p = json!({"ends": ["A", "t1", "t2", "t3"]});
        let q = conductor_picks(&p, 3).unwrap();
        assert_eq!(q["ends"], json!(["A"]));
        assert_eq!(q["b_conductor_1"], json!(["t1"]));
        assert_eq!(q["b_conductor_3"], json!(["t3"]));
        assert!(q.get("a_conductor_1").is_none());
    }

    #[test]
    fn a_terminal_per_conductor_at_both_ends() {
        let q = conductor_picks(&json!({"ends": ["a1", "a2", "b1", "b2"]}), 2).unwrap();
        assert_eq!(q["ends"], json!([]));
        assert_eq!(q["a_conductor_2"], json!(["a2"]));
        assert_eq!(q["b_conductor_1"], json!(["b1"]));
    }

    #[test]
    fn two_ends_as_before_and_other_counts_refused() {
        let p = json!({"ends": ["a", "b"]});
        assert_eq!(conductor_picks(&p, 3).unwrap(), p);
        assert!(conductor_picks(&json!({"ends": ["a", "b", "c"]}), 3).is_err());
    }
}

#[cfg(test)]
mod carry_tests {
    use super::carry;

    #[test]
    fn a_run_moved_over_leaves_its_ends_in_their_terminals() {
        // Up out of its terminal, across and down: nothing in it lies the way the run moved.
        let way = [[61.5, 38.0, 18.3], [61.5, 38.0, 21.3], [58.5, 38.0, 21.3], [58.5, 38.0, 4.2]];
        let w = carry(&way, [0.0, -1.2, 0.0]).unwrap();
        assert_eq!(w[..2], way[..2]);
        assert_eq!(w[2..], [[58.5, 36.8, 21.3], [58.5, 36.8, 4.2]]);
        // Across the way it moved: that stretch takes it up.
        let w = carry(&way, [-1.2, 0.0, 0.0]).unwrap();
        assert_eq!(w[..2], way[..2]);
        assert_eq!(w[2], [57.3, 38.0, 21.3]);
        // Only a lead: no room to.
        assert!(carry(&way[..2], [0.0, -1.2, 0.0]).is_none());
    }
}
