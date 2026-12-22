//! Dress: the last step after Insert and Bunch. What holds wires together where two or more run
//! side by side: an outer jacket over the run they all share, twine wound round, bands of tape,
//! cable ties, or a spiral wrap. Each is laid only where the wires really run together (their
//! routes as drawn, touching), so it stops where a wire leaves and starts again where wires meet.

use crate::cable::{Fix, Place, assign_looks, get_u64, hide_sketches, plastic_look, strings};
use crate::geom::{V3, add, cross, dist, dot, lerp, scale, sub, unit};
use crate::host::{Error, Host, Result};
use crate::path::{CurveRef, Path, PathPick};
use crate::route::{Plan, fillet_radii};
use crate::store::{CableRecord, Document};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// What a dressing is, as picked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Style {
    Jacket,
    Thread,
    Tape,
    Ties,
    Sleeve,
}

impl Style {
    pub fn parse(s: &str) -> Option<Style> {
        Some(match s {
            "jacket" => Style::Jacket,
            "thread" | "threading" | "twine" => Style::Thread,
            "tape" => Style::Tape,
            "ties" | "tie" | "zip_ties" => Style::Ties,
            "sleeve" | "spiral" | "wrap" => Style::Sleeve,
            _ => return None,
        })
    }
    fn id(self) -> &'static str {
        match self {
            Style::Jacket => "jacket",
            Style::Thread => "thread",
            Style::Tape => "tape",
            Style::Ties => "ties",
            Style::Sleeve => "sleeve",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Style::Jacket => "Jacket",
            Style::Thread => "Threading",
            Style::Tape => "Tape",
            Style::Ties => "Ties",
            Style::Sleeve => "Spiral wrap",
        }
    }
    /// Its usual color.
    fn color(self) -> &'static str {
        match self {
            Style::Jacket => "#1c1c1c",
            Style::Thread => "#c9a86b",
            Style::Tape => "#1c1c1c",
            Style::Ties => "#e8e2cf",
            Style::Sleeve => "#2b2b2b",
        }
    }
}

/// How finely a route is walked to tell where wires run together (mm).
const STEP: f64 = 1.0;

/// How thick a cable tie's strap is (mm).
pub const TIE_THICK: f64 = 1.1;
/// Wires laid touching (Bunch lays them a hair apart, or a few millimetres where it laid one on
/// the grid beside the others): up to this much more than their two radii apart still counts as
/// together, as a tie or tape would pull them in.
fn touch(ri: f64, rj: f64) -> f64 {
    (ri + rj).clamp(1.5, 4.0)
}
/// A stretch together shorter than this is a crossing or a brush, not a run.
const MIN_RUN: f64 = 12.0;

/// A stretch where some of the wires run together: its middle line (the middle of the wires
/// there, every `STEP`), how far out its outermost wire reaches from that line, and which wires.
#[derive(Debug, Clone)]
pub struct Run {
    pub center: Vec<V3>,
    pub radius: f64,
    pub members: Vec<usize>,
}

/// Points every `step` along a polyline (its ends kept).
pub fn resample(poly: &[V3], step: f64) -> Vec<V3> {
    if poly.len() < 2 {
        return poly.to_vec();
    }
    let mut out = vec![poly[0]];
    let mut carry = 0.0;
    for w in poly.windows(2) {
        let len = dist(w[0], w[1]);
        if len < 1e-9 {
            continue;
        }
        let mut s = step - carry;
        while s <= len + 1e-9 {
            out.push(lerp(w[0], w[1], (s / len).min(1.0)));
            s += step;
        }
        carry = len - (s - step);
    }
    if out
        .last()
        .is_none_or(|l| dist(*l, poly[poly.len() - 1]) > 1e-6)
    {
        out.push(poly[poly.len() - 1]);
    }
    out
}

/// The nearest point on a polyline to `p`, and how far it is.
fn nearest_on(poly: &[V3], p: V3) -> (V3, f64) {
    let mut best = (poly.first().copied().unwrap_or(p), f64::INFINITY);
    for w in poly.windows(2) {
        let d = sub(w[1], w[0]);
        let l2 = dot(d, d);
        let t = if l2 < 1e-12 {
            0.0
        } else {
            (dot(sub(p, w[0]), d) / l2).clamp(0.0, 1.0)
        };
        let q = add(w[0], scale(d, t));
        let e = dist(p, q);
        if e < best.1 {
            best = (q, e);
        }
    }
    best
}

fn poly_len(poly: &[V3]) -> f64 {
    poly.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// Where the wires (each a route sampled every `STEP`, of radius `radii`) run together: each
/// stretch where the same two or more lie touching (`all`: only where every one of them does).
/// A wire joining or leaving starts a new stretch.
pub fn shared_runs(polys: &[Vec<V3>], radii: &[f64], all: bool) -> Vec<Run> {
    let n = polys.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| poly_len(&polys[*b]).total_cmp(&poly_len(&polys[*a])));
    let mut runs: Vec<Run> = Vec::new();
    for &i in &order {
        // (Already in a run laid along another wire: not again.)
        let covered = |runs: &[Run], p: V3| {
            runs.iter()
                .any(|r| r.members.contains(&i) && nearest_on(&r.center, p).1 < r.radius)
        };
        let mut cur: Option<(Vec<usize>, Vec<V3>, f64)> = None;
        let mut done: Vec<(Vec<usize>, Vec<V3>, f64)> = Vec::new();
        for &p in &polys[i] {
            // Those touching it, and those touching them (side by side, the far one of three
            // doesn't touch the first).
            let mut near = vec![(i, p)];
            let mut grew = true;
            while grew {
                grew = false;
                for j in 0..n {
                    if near.iter().any(|(m, _)| *m == j) {
                        continue;
                    }
                    let found = near.iter().find_map(|&(m, q)| {
                        let (qj, d) = nearest_on(&polys[j], q);
                        (d <= radii[m] + radii[j] + touch(radii[m], radii[j])).then_some(qj)
                    });
                    if let Some(qj) = found {
                        near.push((j, qj));
                        grew = true;
                    }
                }
            }
            let mut members: Vec<usize> = near.iter().map(|x| x.0).collect();
            members.sort();
            let ok = if all {
                members.len() == n
            } else {
                members.len() >= 2
            };
            if !ok || covered(&runs, p) {
                if let Some(c) = cur.take() {
                    done.push(c);
                }
                continue;
            }
            let c = scale(
                near.iter().fold([0.0; 3], |s, (_, q)| add(s, *q)),
                1.0 / near.len() as f64,
            );
            let r = near
                .iter()
                .map(|(j, q)| dist(c, *q) + radii[*j])
                .fold(0.0, f64::max);
            match &mut cur {
                Some((m, pts, rad)) if *m == members => {
                    pts.push(c);
                    *rad = rad.max(r);
                }
                _ => {
                    if let Some(c0) = cur.take() {
                        done.push(c0);
                    }
                    cur = Some((members, vec![c], r));
                }
            }
        }
        if let Some(c) = cur.take() {
            done.push(c);
        }
        for (members, center, radius) in done {
            if poly_len(&center) >= MIN_RUN {
                runs.push(Run {
                    center,
                    radius,
                    members,
                });
            }
        }
    }
    runs
}

/// A run's middle line as a route: its straight stretches found again (points that keep on in a
/// line), their lines met at corners, each corner rounded as the run turns there (its arc's
/// radius from the chord across it). So a run along wires laid as lines and arcs is lines and
/// arcs again, not a polyline of short pieces.
pub fn run_plan(center: &[V3], least: f64) -> Option<Plan> {
    let (pts, radii) = run_corners(center, least)?;
    let plan = fillet_radii(&pts, &radii);
    (!plan.pieces.is_empty()).then_some(plan)
}

/// A route drawn as lines and arcs (sampled), as its corners again: its ends, where its straight
/// stretches' lines meet, and each corner's radius (from the chord across its arc; the ends
/// `least`).
pub fn run_corners(center: &[V3], least: f64) -> Option<(Vec<V3>, Vec<f64>)> {
    if center.len() < 2 {
        return None;
    }
    // Straight stretches: (first point, last point) where each next point keeps within 2
    // degrees of the stretch's way.
    let mut stretches: Vec<(V3, V3)> = Vec::new();
    let mut k = 0;
    while k + 1 < center.len() {
        let a = center[k];
        let mut m = k + 1;
        let Some(d) = unit(sub(center[m], a)) else {
            k += 1;
            continue;
        };
        while m + 1 < center.len() {
            let Some(e) = unit(sub(center[m + 1], a)) else {
                break;
            };
            if dot(d, e) < 0.9994
                || unit(sub(center[m + 1], center[m])).is_none_or(|f| dot(d, f) < 0.9994)
            {
                break;
            }
            m += 1;
        }
        if dist(a, center[m]) >= 1.5 * STEP {
            stretches.push((a, center[m]));
        }
        k = m;
    }
    if stretches.is_empty() {
        return None;
    }
    let mut pts = vec![center[0]];
    let mut radii = vec![least];
    for w in stretches.windows(2) {
        let ((a0, a1), (b0, b1)) = (w[0], w[1]);
        let (Some(u), Some(v)) = (unit(sub(a1, a0)), unit(sub(b1, b0))) else {
            continue;
        };
        let turn = dot(u, v).clamp(-1.0, 1.0).acos();
        if turn < 0.035 {
            continue;
        }
        // Where the two lines come closest: the corner.
        let w0 = sub(a1, b0);
        let (b, d, e) = (dot(u, v), dot(u, w0), dot(v, w0));
        let den = 1.0 - b * b;
        let (s, t) = if den.abs() < 1e-9 {
            (0.0, e)
        } else {
            ((b * e - d) / den, (e - b * d) / den)
        };
        let corner = scale(add(add(a1, scale(u, s)), add(b0, scale(v, t))), 0.5);
        let chord = dist(a1, b0);
        let r = (chord / (2.0 * (turn / 2.0).sin())).max(least);
        pts.push(corner);
        radii.push(r);
    }
    pts.push(center[center.len() - 1]);
    radii.push(least);
    Some((pts, radii))
}

/// A wire's route as drawn now, sampled every `STEP` from end A.
pub(crate) fn route_points(h: &mut dyn Host, rec: &CableRecord) -> Result<Vec<V3>> {
    let picks = crate::cable::route_as_drawn(h, &rec.path)?;
    let ids: std::collections::BTreeSet<u64> = picks
        .iter()
        .filter_map(|p| {
            if let PathPick::Curve(r) = p {
                Some(r.sketch)
            } else {
                None
            }
        })
        .collect();
    let sketches = crate::path::inspect_sketches(h, ids)?;
    let mut poly: Vec<V3> = Vec::new();
    for p in &picks {
        let PathPick::Curve(r) = p else { continue };
        let Some(sk) = sketches.get(&r.sketch) else {
            continue;
        };
        let mut pts = crate::path::curve_points(sk, r);
        if pts.is_empty() {
            continue;
        }
        // Each piece the way the route goes: from where the last one ended.
        if let Some(last) = poly.last().copied() {
            if dist(pts[pts.len() - 1], last) < dist(pts[0], last) {
                pts.reverse();
            }
        }
        poly.extend(pts);
    }
    // The first piece the right way round too (its far end meets the second).
    if poly.len() >= 2 {
        if let Some(a) = rec.end_a {
            if dist(poly[poly.len() - 1], a) < dist(poly[0], a) {
                poly.reverse();
            }
        }
    }
    poly.dedup_by(|x, y| dist(*x, *y) < 1e-6);
    Ok(resample(&poly, STEP))
}

/// A frame carried along a polyline without twisting (double reflection): for each point, two
/// unit vectors square to the way it goes there.
fn frames(pts: &[V3]) -> Vec<(V3, V3)> {
    let n = pts.len();
    let tangent = |k: usize| {
        let (a, b) = if k + 1 < n {
            (pts[k], pts[k + 1])
        } else {
            (pts[k - 1], pts[k])
        };
        unit(sub(b, a)).unwrap_or([1.0, 0.0, 0.0])
    };
    let t0 = tangent(0);
    let up = if t0[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let mut r = unit(cross(t0, up)).unwrap_or([0.0, 1.0, 0.0]);
    let mut out = Vec::with_capacity(n);
    let mut t = t0;
    for k in 0..n {
        let tk = tangent(k);
        if k > 0 {
            // Reflect across the bisector of the old and new way.
            let v1 = sub(pts[k], pts[k - 1]);
            let c1 = dot(v1, v1);
            if c1 > 1e-12 {
                let rl = sub(r, scale(v1, 2.0 / c1 * dot(v1, r)));
                let tl = sub(t, scale(v1, 2.0 / c1 * dot(v1, t)));
                let v2 = sub(tk, tl);
                let c2 = dot(v2, v2);
                r = if c2 > 1e-12 {
                    sub(rl, scale(v2, 2.0 / c2 * dot(v2, rl)))
                } else {
                    rl
                };
            }
            t = tk;
        }
        let r = unit(sub(r, scale(tk, dot(r, tk)))).unwrap_or(r);
        out.push((r, cross(tk, r)));
    }
    out
}

/// Control points for a helix of `radius` round `center` (sampled every `STEP`), `pitch` along
/// per turn, ten a turn; split into splines SolidCraft takes (under 500 points each), each next
/// one starting where the last ends, on the line between their neighboring points, so the
/// curve runs on smoothly.
pub fn helix_controls(center: &[V3], radius: f64, pitch: f64) -> Vec<Vec<V3>> {
    if center.len() < 2 {
        return Vec::new();
    }
    let fr = frames(center);
    let total = poly_len(center);
    let per_turn = 10.0;
    let step = pitch / per_turn;
    let n = (total / step).floor().max(4.0) as usize;
    let mut pts = Vec::with_capacity(n + 1);
    let mut acc = vec![0.0];
    for w in center.windows(2) {
        acc.push(acc[acc.len() - 1] + dist(w[0], w[1]));
    }
    let mut seg = 0;
    for k in 0..=n {
        let s = (k as f64 * total / n as f64).min(total);
        while seg + 2 < acc.len() && acc[seg + 1] < s {
            seg += 1;
        }
        let f = if acc[seg + 1] > acc[seg] {
            (s - acc[seg]) / (acc[seg + 1] - acc[seg])
        } else {
            0.0
        };
        let c = lerp(center[seg], center[seg + 1], f.clamp(0.0, 1.0));
        let (u, v) = fr[seg];
        let th = std::f64::consts::TAU * s / pitch;
        pts.push(add(
            c,
            add(scale(u, radius * th.cos()), scale(v, radius * th.sin())),
        ));
    }
    let max = 400;
    let mut out = Vec::new();
    let mut start = 0;
    let mut first: Option<V3> = None;
    while start < pts.len() - 1 {
        let end = (start + max).min(pts.len() - 1);
        let mut chunk: Vec<V3> = Vec::new();
        if let Some(f) = first {
            chunk.push(f);
        }
        chunk.extend_from_slice(&pts[start..=end]);
        if end < pts.len() - 1 {
            // Ends halfway to the next point; the next spline starts there.
            let mid = lerp(pts[end], pts[end + 1], 0.5);
            chunk.push(mid);
            first = Some(mid);
            start = end + 1;
        } else {
            start = end;
        }
        if chunk.len() >= 3 {
            out.push(chunk);
        }
    }
    out
}

/// Sweep `circles` (radii: one for a solid wire, two for a tube) along `picks` in sketch
/// `route_sketch`: the features made and the bodies.
fn sweep_round(
    h: &mut dyn Host,
    name: &str,
    route_sketch: u64,
    picks: &[PathPick],
    circles: &[f64],
    start_dir: Option<V3>,
) -> Result<(Vec<u64>, Vec<String>)> {
    let path = Path::resolve(h, picks, false)?;
    // (Square to the path where it starts: a profile at a slant to it sweeps a wire whose
    // thickness comes and goes.)
    let dir = start_dir
        .or_else(|| path.segments.first().and_then(|s| s.entry_dir()))
        .unwrap_or_else(|| {
            // A spline: the way from its first point to its second.
            let a = path.start();
            let b = path.segments.first().map(|s| s.exit()).unwrap_or(a);
            unit(sub(b, a)).unwrap_or([1.0, 0.0, 0.0])
        });
    let f = crate::cable::square_frame(path.start(), dir);
    let sk = h.run("sketch.create", &json!({"plane": {"origin": f.origin, "x_dir": f.x, "y_dir": f.y}, "name": format!("{name} profile")}))?;
    let sketch = get_u64(&sk, "sketch", "sketch.create")?;
    for r in circles {
        h.run(
            "sketch.circle.center",
            &json!({"center": [0.0, 0.0], "radius": r}),
        )?;
    }
    h.run("sketch.finish", &json!({}))?;
    hide_sketches(h, &[sketch, route_sketch])?;
    let inside = if circles.len() >= 2 {
        (circles[0] + circles[1]) / 2.0
    } else {
        0.0
    };
    let mut args = json!({"sketch": sketch, "profiles": [{"point": [inside, 0.0]}], "exact_regions": true, "name": name, "body_name": name});
    if let (Some(a), Some(p)) = (args.as_object_mut(), path.sweep_args().as_object()) {
        a.extend(p.clone());
    }
    let r = h.run("solid.sweep", &args)?;
    let made = strings(&r, "created_bodies");
    let feature = get_u64(&r, "feature", "solid.sweep")?;
    Ok((vec![route_sketch, sketch, feature], made))
}

/// A tube from `r_in` to `r_out` along a planned route.
fn tube(
    h: &mut dyn Host,
    name: &str,
    plan: &Plan,
    r_in: f64,
    r_out: f64,
) -> Result<(Vec<u64>, Vec<String>)> {
    let (route_sketch, picks, _) =
        crate::cable::draw_plan(h, &format!("{name} route"), plan, [Fix::Free, Fix::Free])?;
    sweep_round(h, name, route_sketch, &picks, &[r_out, r_in], None)
}

/// A wire `r` round along splines over `controls` (one after another).
fn helix_wire(
    h: &mut dyn Host,
    name: &str,
    controls: &[Vec<V3>],
    r: f64,
) -> Result<(Vec<u64>, Vec<String>)> {
    let made = h.run(
        "sketch.create",
        &json!({"plane": "XY", "name": format!("{name} route")}),
    )?;
    let sketch = get_u64(&made, "sketch", "sketch.create")?;
    h.run(
        "sketch.options",
        &json!({"sketch": sketch, "sketch_3d": true}),
    )?;
    let mut picks = Vec::new();
    for c in controls {
        let made = h.run("sketch.spline3d.control_point", &json!({"points": c}))?;
        let id = made
            .get("curves")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| Error::reply("sketch.spline3d.control_point", "no curve id"))?;
        picks.push(PathPick::Curve(CurveRef { sketch, curve: id }));
    }
    h.run("sketch.finish", &json!({}))?;
    // (A clamped spline leaves its first point toward its second.)
    let start_dir = controls
        .first()
        .filter(|c| c.len() >= 2)
        .and_then(|c| unit(sub(c[1], c[0])));
    sweep_round(h, name, sketch, &picks, &[r], start_dir)
}

/// How big a tie on a bundle `across` millimeters wide is, against the common 2.5 mm one: thin
/// wires get a small tie, a thick bundle a bigger one, as they're sold.
pub fn tie_scale(across: f64) -> f64 {
    (0.5 + 0.125 * across).clamp(0.65, 1.5)
}

/// The same for the wires `near` it goes round (each one's middle and radius).
fn tie_size(near: &[(V3, f64)]) -> f64 {
    let across = near
        .iter()
        .flat_map(|(p, r)| near.iter().map(move |(q, s)| dist(*p, *q) + r + s))
        .fold(0.0, f64::max);
    tie_scale(across)
}

/// The way a tie lies across a run going along `t` at `at`: across it, and up from what the run
/// lies on.
fn tie_frame(at: V3, t: V3) -> (V3, V3) {
    let up = [0.0, 0.0, 1.0];
    match unit(sub(up, scale(t, dot(up, t)))) {
        Some(y) => (cross(y, t), y),
        None => {
            let f = crate::cable::square_frame(at, t);
            (f.x, f.y)
        }
    }
}

/// Points over a tie round the wires `near` (as [`cable_tie`] makes it): the strap's outside, its
/// head and its tail.
fn tie_points(at: V3, t: V3, near: &[(V3, f64)]) -> Vec<V3> {
    let (ex, ey) = tie_frame(at, t);
    let c2: Vec<[f64; 2]> = near.iter().map(|(c, _)| [dot(sub(*c, at), ex), dot(sub(*c, at), ey)]).collect();
    let k = tie_size(near);
    let out = near.iter().map(|n| n.1).fold(0.0, f64::max) + 0.05 + k * TIE_THICK;
    let mut flat: Vec<[f64; 2]> = hull_loop(&c2, out).into_iter().step_by(3).collect();
    let max_y = c2.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
    let tops: Vec<f64> = c2.iter().filter(|q| q[1] > max_y - 0.3).map(|q| q[0]).collect();
    let x = tops.iter().sum::<f64>() / tops.len().max(1) as f64;
    for y in [0.4, 1.0, 1.6] {
        flat.extend([-2.6, -1.3, 0.0, 1.3, 2.6, 3.7, 4.9].map(|dx| [x + k * dx, max_y + out + k * y]));
    }
    flat.iter()
        .flat_map(|q| [-1.25, 0.0, 1.25].map(|l| add(add(at, scale(t, k * l)), add(scale(ex, q[0]), scale(ey, q[1])))))
        .collect()
}

/// Whether a tie round the wires `near` at `at` (they go along `t`) keeps off the other cables:
/// its strap all round them, its head on top.
fn tie_clear(at: V3, t: V3, near: &[(V3, f64)], strangers: &[(Vec<V3>, f64)]) -> bool {
    let k = tie_size(near);
    let thick = k * TIE_THICK;
    let head = [2.1 * k, 2.4 * k, 3.4 * k]; // along it, up from the strap, to the side
    let top = near.iter().map(|(q, r)| q[2] + r).fold(f64::NEG_INFINITY, f64::max);
    strangers.iter().all(|(pts, r)| {
        pts.iter().all(|p| {
            let along = dot(sub(*p, at), t).abs();
            if along > head[0] + r + 0.3 {
                return true;
            }
            let strap = near.iter().all(|(q, rn)| {
                let d = sub(*p, *q);
                let off = sub(d, scale(t, dot(d, t)));
                crate::geom::norm(off) > rn + r + thick + 0.3
            });
            let d = sub(*p, at);
            let flat = sub(d, scale(t, dot(d, t)));
            let over = p[2] + r > top && p[2] - r < top + thick + head[1];
            strap && !(over && flat[0].hypot(flat[1]) < head[2] + r)
        })
    })
}

/// The wires not in a run that lie against it at `at` all the same (on top of it, a little
/// apart), going its way `t`: each one's nearest point and radius.
fn alongside(
    polys: &[Vec<V3>],
    radii: &[f64],
    members: &[usize],
    at: V3,
    t: V3,
) -> Vec<(V3, f64)> {
    (0..polys.len())
        .filter(|j| !members.contains(j))
        .filter_map(|j| {
            let q = nearest_on(&polys[j], at).0;
            let against = members.iter().any(|m| {
                dist(nearest_on(&polys[*m], at).0, q) < radii[*m] + radii[j] + 1.5
            });
            // (Its way there: from its points a little before and after.)
            let by: Vec<V3> = polys[j].iter().copied().filter(|p| dist(*p, q) < 3.0).collect();
            let way = unit(sub(*by.last()?, *by.first()?))?;
            (against && dot(way, t).abs() > 0.98).then_some((q, radii[j]))
        })
        .collect()
}

/// Round the wires at a place along a run: their middle there and how far out the furthest
/// reaches (each wire's nearest point to `p`, and its radius).
fn wrap_at(polys: &[Vec<V3>], radii: &[f64], members: &[usize], p: V3) -> (V3, f64) {
    let near: Vec<(V3, f64)> = members
        .iter()
        .map(|m| (nearest_on(&polys[*m], p).0, radii[*m]))
        .collect();
    if near.is_empty() {
        return (p, 0.0);
    }
    let c = scale(
        near.iter().fold([0.0; 3], |s, (q, _)| add(s, *q)),
        1.0 / near.len() as f64,
    );
    let r = near
        .iter()
        .map(|(q, r)| dist(*q, c) + r)
        .fold(0.0, f64::max);
    (c, r)
}

/// The run's points from `s0` to `s1` along it (mm from its start).
fn run_part(center: &[V3], s0: f64, s1: f64) -> Vec<V3> {
    let mut out = Vec::new();
    let mut acc = 0.0;
    for w in center.windows(2) {
        let l = dist(w[0], w[1]);
        let (a, b) = (acc, acc + l);
        if b >= s0 && a <= s1 && l > 1e-9 {
            if out.is_empty() {
                out.push(lerp(w[0], w[1], ((s0 - a) / l).clamp(0.0, 1.0)));
            }
            if b <= s1 {
                out.push(w[1]);
            } else {
                out.push(lerp(w[0], w[1], ((s1 - a) / l).clamp(0.0, 1.0)));
                break;
            }
        }
        acc = b;
    }
    out.dedup_by(|x, y| dist(*x, *y) < 1e-6);
    out
}

/// Whether a stretch is straight (its points within a hundredth of its length of the line
/// between its ends): bands go on straights.
fn straight(pts: &[V3]) -> Option<(V3, V3)> {
    let (a, b) = (*pts.first()?, *pts.last()?);
    let len = dist(a, b);
    if len < 1e-6 {
        return None;
    }
    pts.iter()
        .all(|p| crate::geom::dist_to_segment(*p, a, b) < 0.02 * len + 0.05)
        .then_some((a, b))
}

/// Where along a run (mm from its start) a band `width` wide goes, by each end and no more than
/// about `spacing` apart: on a straight, a band's width in from each end at least; a band that would sit on a bend moves along to the
/// nearest straight (within half the spacing).
fn band_places(center: &[V3], width: f64, spacing: f64) -> Vec<f64> {
    let total = poly_len(center);
    let first = width;
    let last = total - width;
    if last < first {
        return Vec::new();
    }
    // (One by each end, where the wires come together and where they part, and between those no
    // further apart than `spacing`; on a run too short for two, one in the middle.)
    let lead = 2.5 * width;
    let n = if total >= 10.0 * width {
        ((total - 2.0 * lead) / spacing).ceil().max(1.0) as usize + 1
    } else {
        1
    };
    let gap = if n > 1 {
        (total - 2.0 * lead) / (n - 1) as f64
    } else {
        0.0
    };
    let mut out: Vec<f64> = Vec::new();
    for k in 0..n {
        let want = if n == 1 {
            (first + last) / 2.0
        } else {
            lead + k as f64 * gap
        };
        let mut found = None;
        for d in 0..=((spacing / 2.0) as usize) {
            for s in [want + d as f64, want - d as f64] {
                if s < first || s > last {
                    continue;
                }
                if straight(&run_part(center, s - width / 2.0, s + width / 2.0)).is_some() {
                    found = Some(s);
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        if let Some(s) = found
            && out.last().is_none_or(|l| s - l > 1.5 * width)
        {
            out.push(s);
        }
    }
    out
}

/// A cable tie's head: a small block on the band, on the side away from what the run lies on
/// (up, unless the run goes up; then out sideways). Only on runs square to the axes (as routes
/// are laid); elsewhere the band alone.
fn tie_head(
    h: &mut dyn Host,
    name: &str,
    a: V3,
    b: V3,
    r_out: f64,
) -> Result<Option<(u64, Vec<String>)>> {
    let Some(d) = unit(sub(b, a)) else {
        return Ok(None);
    };
    let axis = (0..3)
        .max_by(|i, j| d[*i].abs().total_cmp(&d[*j].abs()))
        .unwrap_or(0);
    if d[axis].abs() < 0.999 {
        return Ok(None);
    }
    let side = if axis == 2 { 0 } else { 2 };
    let other = 3 - axis - side;
    let mid = lerp(a, b, 0.5);
    // Along the run as wide as the band and a little; out from it its height; across it a bit wider.
    let (along, out, across) = (dist(a, b) + 1.5, 3.5, 5.0);
    let mut size = [0.0; 3];
    size[axis] = along;
    size[side] = out;
    size[other] = across;
    let mut corner = [0.0; 3];
    corner[axis] = mid[axis] - along / 2.0;
    corner[side] = mid[side] + r_out - 0.5;
    corner[other] = mid[other] - across / 2.0;
    let r = h.run(
        "solid.box",
        &json!({"corner": corner, "length": size[0], "width": size[1], "height": size[2], "name": name, "body_name": name}),
    )?;
    let f = get_u64(&r, "feature", "solid.box")?;
    Ok(Some((f, strings(&r, "created_bodies"))))
}

/// The outline round wires at `c2` (2D), `out` from each: round each wire on the convex hull,
/// straight between: a closed loop of points about 0.3 mm apart, counter-clockwise.
pub fn hull_loop(c2: &[[f64; 2]], out: f64) -> Vec<[f64; 2]> {
    let hull = tie_outline(c2, out);
    let n = hull.len();
    let mut loop2: Vec<[f64; 2]> = Vec::new();
    if n == 0 {
        return loop2;
    }
    let normal_of = |a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy).max(1e-9);
        [dy / l, -dx / l]
    };
    if n == 1 {
        let c = hull[0].0;
        let m = ((std::f64::consts::TAU * out / 0.3).ceil() as usize).max(24);
        for k in 0..m {
            let a = std::f64::consts::TAU * k as f64 / m as f64;
            loop2.push([c[0] + out * a.cos(), c[1] + out * a.sin()]);
        }
        return loop2;
    }
    for i in 0..n {
        let c = hull[i].0;
        let next = hull[(i + 1) % n].0;
        let n_in = normal_of(hull[(i + n - 1) % n].0, c);
        let n_out = normal_of(c, next);
        let a_in = n_in[1].atan2(n_in[0]);
        let mut a_out = n_out[1].atan2(n_out[0]);
        while a_out < a_in {
            a_out += std::f64::consts::TAU;
        }
        let m = (((a_out - a_in) * out / 0.3).ceil() as usize).max(1);
        for k in 0..=m {
            let a = a_in + (a_out - a_in) * k as f64 / m as f64;
            loop2.push([c[0] + out * a.cos(), c[1] + out * a.sin()]);
        }
        // Straight on to the next wire.
        let e0 = [c[0] + out * n_out[0], c[1] + out * n_out[1]];
        let e1 = [next[0] + out * n_out[0], next[1] + out * n_out[1]];
        let l = (e1[0] - e0[0]).hypot(e1[1] - e0[1]);
        let m = (l / 0.3).ceil() as usize;
        for k in 1..m {
            let f = k as f64 / m as f64;
            loop2.push([e0[0] + (e1[0] - e0[0]) * f, e0[1] + (e1[1] - e0[1]) * f]);
        }
    }
    loop2
}

/// How far out the wires reach from `c` in each of 72 directions round it (in the plane of `u`,
/// `v`, starting along `u`): the outline a cord pulled tight round them lies on (the convex hull
/// of their circles; `near`: each wire's middle and radius).
pub fn outline_radii(c: V3, u: V3, v: V3, near: &[(V3, f64)]) -> Vec<f64> {
    let r = near.iter().map(|(_, r)| *r).fold(0.0, f64::max);
    let c2: Vec<[f64; 2]> = near
        .iter()
        .map(|(q, _)| {
            let d = sub(*q, c);
            [dot(d, u), dot(d, v)]
        })
        .collect();
    let poly = hull_loop(&c2, r);
    (0..72)
        .map(|j| {
            let a = std::f64::consts::TAU * j as f64 / 72.0;
            let w = [a.cos(), a.sin()];
            // (The furthest of all those points along the ray, near it: the hull's edge there.)
            poly.iter()
                .filter(|p| (p[0] * w[1] - p[1] * w[0]).abs() < 0.25)
                .map(|p| p[0] * w[0] + p[1] * w[1])
                .fold(r, f64::max)
        })
        .collect()
}

/// A planned route sampled every `step` mm (its pieces' own points: lines and arcs).
pub fn plan_points(plan: &Plan, step: f64) -> Vec<V3> {
    let mut out: Vec<V3> = Vec::new();
    for piece in &plan.pieces {
        let n = ((piece.length() / step).ceil() as usize).max(1);
        for k in 0..=n {
            let p = piece.at(k as f64 / n as f64).0;
            if out.last().is_none_or(|q| dist(*q, p) > 1e-6) {
                out.push(p);
            }
        }
    }
    out
}

/// Split a long list of spline control points into splines SolidCraft takes (under 500 points
/// each), each next one starting where the last ends, halfway to its next point, so the curve
/// runs on smoothly.
pub fn chunk_controls(pts: &[V3]) -> Vec<Vec<V3>> {
    let max = 400;
    let mut out = Vec::new();
    if pts.len() < 3 {
        return out;
    }
    let mut start = 0;
    let mut first: Option<V3> = None;
    while start < pts.len() - 1 {
        let end = (start + max).min(pts.len() - 1);
        let mut chunk: Vec<V3> = Vec::new();
        if let Some(f) = first {
            chunk.push(f);
        }
        chunk.extend_from_slice(&pts[start..=end]);
        if end < pts.len() - 1 {
            let mid = lerp(pts[end], pts[end + 1], 0.5);
            chunk.push(mid);
            first = Some(mid);
            start = end + 1;
        } else {
            start = end;
        }
        if chunk.len() >= 3 {
            out.push(chunk);
        }
    }
    out
}

/// Where "on top" is round a run at its start, as an angle in its frame (`frames`): up, away
/// from what it lies on; a run that starts going up: its frame's first way.
fn top_angle(t0: V3, (u, v): (V3, V3)) -> f64 {
    let up = [0.0, 0.0, 1.0];
    let flat = sub(up, scale(t0, dot(up, t0)));
    if crate::geom::norm(flat) < 0.3 {
        return 0.0;
    }
    dot(flat, v).atan2(dot(flat, u))
}

/// A point round a run sampled every `ds` (`pts`, with its `frames`): `s` along it, `phi` round
/// it from its top, `rho` out from its middle.
fn round_run(pts: &[V3], fr: &[(V3, V3)], ds: f64, top: f64, s: f64, phi: f64, rho: f64) -> V3 {
    let k = ((s / ds).floor() as usize).min(pts.len().saturating_sub(2));
    let f = ((s - k as f64 * ds) / ds).clamp(0.0, 1.0);
    let c = lerp(pts[k], pts[k + 1], f);
    let (u, v) = fr[k];
    let th = top + phi;
    add(c, add(scale(u, rho * th.cos()), scale(v, rho * th.sin())))
}

/// Lacing (a laced harness): one cord along the top of the run, and every `stitch` mm a lock
/// stitch: the cord goes once round the bundle (back the way it came) and over itself, then on
/// over its own wrap. `r`: out to the cord's middle where it lies on the wires, `d` the cord's
/// width. Points every `ds` along the run (`pts`, `fr` its frames); the cord's control points.
/// `outline(s, angle)`: how far out the wires reach there (the cord lies on them, pulled tight).
pub fn lacing_points(
    pts: &[V3],
    fr: &[(V3, V3)],
    ds: f64,
    outline: &dyn Fn(f64, f64) -> f64,
    r: f64,
    d: f64,
    stitch: f64,
) -> Vec<V3> {
    use std::f64::consts::TAU;
    let total = ds * (pts.len().saturating_sub(1)) as f64;
    let top = top_angle(unit(sub(pts[1], pts[0])).unwrap_or([1.0, 0.0, 0.0]), fr[0]);
    let wrap_len = 2.5 * d;
    let delta = 1.3 * d / r;
    let lift = d + 0.1;
    let margin = 2.0 * d + 1.0;
    let step = 0.8;
    let sm = |x: f64| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let smm = |x: f64| {
        let x = x.clamp(0.0, 1.0);
        x * x * x * (x * (6.0 * x - 15.0) + 10.0)
    };
    let mut out: Vec<(f64, f64, f64)> = vec![(margin, 0.0, r)];
    let mut cur = (margin, 0.0f64, r);
    // Along the top from where the cord is to `to`, easing round to `phi` and down onto the wires.
    let run_to = |out: &mut Vec<(f64, f64, f64)>, cur: (f64, f64, f64), to: f64, phi: f64| {
        let span = to - cur.0;
        let n = ((span / step).ceil() as usize).max(1);
        for j in 1..=n {
            let s = cur.0 + span * j as f64 / n as f64;
            let e = sm((s - cur.0) / span.min(8.0).max(1e-6));
            let dn = sm((s - cur.0) / 3.0);
            out.push((s, cur.1 + (phi - cur.1) * e, cur.2 + (r - cur.2) * dn));
        }
    };
    let first = margin + stitch / 2.0;
    let mut k = 0;
    loop {
        let sk = first + k as f64 * stitch;
        if sk + wrap_len + 1.5 * d + 6.0 > total - margin {
            break;
        }
        run_to(&mut out, cur, sk + wrap_len, 0.0);
        // Once round the bundle, going back along it (one smooth curve: easing into the turn and
        // out of it, moving on along the run at either end), lifted toward the end to cross
        // over the cord where it came along the top.
        let (s0, s1, v) = (sk + wrap_len, sk, 3.0);
        let nu = 72;
        for j in 1..=nu {
            let u = j as f64 / nu as f64;
            let (h00, h10, h01, h11) = (
                2.0 * u.powi(3) - 3.0 * u * u + 1.0,
                u.powi(3) - 2.0 * u * u + u,
                -2.0 * u.powi(3) + 3.0 * u * u,
                u.powi(3) - u * u,
            );
            let s = h00 * s0 + h10 * v + h01 * s1 + h11 * v;
            out.push((s, -(TAU + delta) * smm(u), r + lift * sm((u - 0.65) / 0.3)));
        }
        // On over its own wrap, beside where it came.
        let over = sk + wrap_len + 1.5 * d;
        let m = (((over - sk) / step).ceil() as usize).max(1);
        for j in 1..=m {
            out.push((
                sk + (over - sk) * j as f64 / m as f64,
                -delta - TAU,
                r + lift,
            ));
        }
        cur = (over, -delta, r + lift);
        k += 1;
    }
    run_to(&mut out, cur, total - margin, cur.1);
    // (Out from the run's middle: on the wires' outline there, the cord's half width more, and
    // whatever it's lifted over itself.)
    let raw: Vec<V3> = out
        .iter()
        .map(|(s, phi, rho)| {
            round_run(
                pts,
                fr,
                ds,
                top,
                *s,
                *phi,
                outline(*s, top + *phi) + d / 2.0 + 0.05 + (*rho - r),
            )
        })
        .collect();
    // (Corners rounded off (cut twice), then evenly spaced: a spline over a sharp corner, or over
    // points bunched where the cord turns slowly, has cusps, and the cord swept along it folds.)
    let mut raw = resample(&raw, step);
    for _ in 0..2 {
        raw = chaikin(&raw);
    }
    let mut even = resample(&raw, step);
    let n = even.len();
    if n > 3 && dist(even[n - 1], even[n - 2]) < 0.3 * step {
        even.remove(n - 2);
    }
    even
}

/// A polyline with each corner cut (Chaikin): its points a quarter and three quarters along
/// each piece, its ends kept.
pub fn chaikin(p: &[V3]) -> Vec<V3> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let mut out = vec![p[0]];
    for w in p.windows(2) {
        out.push(lerp(w[0], w[1], 0.25));
        out.push(lerp(w[0], w[1], 0.75));
    }
    out.push(p[p.len() - 1]);
    out
}

/// Spiral wrap: a flat band `thick` thick and `width` wide wound round the wires at `pitch` a turn,
/// lying on their outline (`outline(s, angle)`; the run `part` drawn as lines and arcs, `pts` it
/// every `ds`, `fr` its frames). Swept along its own middle line (a helix on the outline), its
/// width kept along the run (the sweep's turn fixed by the run's way): one piece along each
/// straight, a bend in parts of 30 degrees or less; the turns run on from piece to piece.
#[allow(clippy::too_many_arguments)]
fn spiral_band_tight(
    h: &mut dyn Host,
    name: &str,
    part: &Plan,
    pts: &[V3],
    fr: &[(V3, V3)],
    ds: f64,
    outline: &dyn Fn(f64, f64) -> f64,
    thick: f64,
    width: f64,
    pitch: f64,
) -> Result<(Vec<u64>, Vec<String>)> {
    let total = ds * (pts.len() - 1) as f64;
    let top = top_angle(unit(sub(pts[1], pts[0])).unwrap_or([1.0, 0.0, 0.0]), fr[0]);
    let at = |s: f64| {
        let phi = std::f64::consts::TAU * s / pitch;
        round_run(
            pts,
            fr,
            ds,
            top,
            s.clamp(0.0, total),
            phi,
            outline(s.clamp(0.0, total), top + phi) + thick / 2.0 + 0.12,
        )
    };
    // The pieces: (from, to along the run, the run's way there).
    let mut spans: Vec<(f64, f64, V3)> = Vec::new();
    let mut s = 0.0;
    for piece in &part.pieces {
        let len = piece.length();
        let parts = match piece {
            crate::route::Piece::Arc { radius, .. } => {
                ((len / radius).to_degrees() / 15.0).ceil().max(1.0) as usize
            }
            _ => (len / (3.0 * pitch)).ceil().max(1.0) as usize,
        };
        for k in 0..parts {
            let (a, b) = (
                s + len * k as f64 / parts as f64,
                s + len * (k + 1) as f64 / parts as f64,
            );
            let way = piece.at((k as f64 + 0.5) / parts as f64).1;
            spans.push((a, b, way));
        }
        s += len;
    }
    // (A band and a half in from each end of the run: past where the wires part.)
    let (lo, hi) = (1.5 * width, total - 1.5 * width);
    let mut features = Vec::new();
    let mut bodies = Vec::new();
    let mut k = 0;
    for (a, b, way) in spans {
        let (a, b) = (a.max(lo), b.min(hi));
        if b - a < 0.5 {
            continue;
        }
        // Its middle line on the outline, its points evenly spaced along it (a spline over
        // points bunched where it turns tightly has cusps).
        let n = (((b - a) / pitch * 240.0).ceil() as usize).max(24);
        let raw: Vec<V3> = (0..=n)
            .map(|j| at(a + (b - a) * j as f64 / n as f64))
            .collect();
        // (Closer round thin wires: as many to a turn.)
        let around: f64 = raw.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>() * pitch / (b - a);
        let step = (around / 18.0).clamp(0.3, 0.8);
        let mut m = resample(&raw, step);
        let nm = m.len();
        if nm > 3 && dist(m[nm - 1], m[nm - 2]) < 0.4 * step {
            m.remove(nm - 2);
        }
        if m.len() < 4 {
            continue;
        }
        if m.len() >= 480 {
            return Err(Error::invalid(
                "cables",
                "a straight too long to wrap in one piece",
            ));
        }
        k += 1;
        let made = h.run(
            "sketch.create",
            &json!({"plane": "XY", "name": format!("{name} {k} route")}),
        )?;
        let sk = get_u64(&made, "sketch", "sketch.create")?;
        h.run("sketch.options", &json!({"sketch": sk, "sketch_3d": true}))?;
        let r = h.run("sketch.spline3d.control_point", &json!({"points": m}))?;
        let id = r
            .get("curves")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| Error::reply("sketch.spline3d.control_point", "no curve id"))?;
        h.run("sketch.finish", &json!({}))?;
        // Its section where it starts: thin outward, wide along the run, square to the helix.
        let t0 = unit(sub(m[1], m[0])).unwrap_or(way);
        let along = unit(sub(way, scale(t0, dot(way, t0)))).unwrap_or(fr[0].0);
        let x = cross(along, t0);
        let pk = h.run("sketch.create", &json!({"plane": {"origin": m[0], "x_dir": x, "y_dir": along}, "name": format!("{name} {k} profile")}))?;
        let profile = get_u64(&pk, "sketch", "sketch.create")?;
        h.run(
            "sketch.rectangle.center",
            &json!({"center": [0.0, 0.0], "corner": [thick / 2.0, width / 2.0]}),
        )?;
        h.run("sketch.finish", &json!({}))?;
        let body = format!("{name} {k}");
        let r = h.run(
            "solid.sweep",
            &json!({"sketch": profile, "profiles": [{"point": [0.0, 0.0]}], "exact_regions": true, "name": body, "body_name": body,
                "path_sketch": sk, "path": [id], "orientation": way}),
        )?;
        features.extend([sk, profile, get_u64(&r, "feature", "solid.sweep")?]);
        bodies.extend(strings(&r, "created_bodies"));
    }
    Ok((features, bodies))
}

/// The outline a tie pulls tight to round wires (`centers` square to the run at a place, in that
/// plane's coordinates, each `r` round): the convex hull of their circles, `out` further out.
/// Its corners (2D) and each corner's radius: lines between, arcs round the wires at the corners.
pub fn tie_outline(centers: &[[f64; 2]], r: f64) -> Vec<([f64; 2], f64)> {
    let mut p: Vec<[f64; 2]> = centers.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.05);
    let crossz = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut hull: Vec<[f64; 2]> = Vec::new();
    for pass in 0..2 {
        let start = hull.len();
        let it: Vec<[f64; 2]> = if pass == 0 {
            p.clone()
        } else {
            p.iter().rev().copied().collect()
        };
        for q in it {
            while hull.len() >= start + 2
                && crossz(hull[hull.len() - 2], hull[hull.len() - 1], q) <= 1e-9
            {
                hull.pop();
            }
            hull.push(q);
        }
        hull.pop();
    }
    if hull.is_empty() {
        hull = p;
    }
    hull.into_iter().map(|c| (c, r)).collect()
}

/// A cable tie at `at` on a run going `t`, round the wires there (`near`: each wire's middle and
/// radius): a flat strap pulled tight round them, a head on top with the strap's cut tail out
/// of it. The features and bodies.
fn cable_tie(
    h: &mut dyn Host,
    name: &str,
    at: V3,
    t: V3,
    near: &[(V3, f64)],
) -> Result<(Vec<u64>, Vec<String>)> {
    let k = tie_size(near);
    let (width, thick) = (2.5 * k, TIE_THICK * k);
    // "Up" in the tie's plane: away from what the run lies on.
    let (ex, ey) = tie_frame(at, t);
    let r_wire = near.iter().map(|(_, r)| *r).fold(0.0, f64::max);
    let c2: Vec<[f64; 2]> = near
        .iter()
        .map(|(c, _)| {
            let d = sub(*c, at);
            [dot(d, ex), dot(d, ey)]
        })
        .collect();
    let out = r_wire + 0.05 + thick / 2.0;
    let to3 = |q: [f64; 2]| add(at, add(scale(ex, q[0]), scale(ey, q[1])));
    // The strap: round the hull (an arc `out` round each wire at its corners, straight between),
    // from under the head round to under it again (its end goes into the head), as one smooth
    // curve.
    let mut loop2 = hull_loop(&c2, out);
    // Start at the top (under the head), going round; stop short of it again by the head's slot.
    let max_y = c2.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
    let tops: Vec<f64> = c2
        .iter()
        .filter(|q| q[1] > max_y - 0.3)
        .map(|q| q[0])
        .collect();
    let head_x = tops.iter().sum::<f64>() / tops.len().max(1) as f64;
    let under_head = [head_x, max_y + out];
    let top_i = (0..loop2.len())
        .min_by(|a, b| {
            let da = (loop2[*a][0] - under_head[0]).hypot(loop2[*a][1] - under_head[1]);
            let db = (loop2[*b][0] - under_head[0]).hypot(loop2[*b][1] - under_head[1]);
            da.total_cmp(&db)
        })
        .unwrap_or(0);
    loop2.rotate_left(top_i);
    let mut strap: Vec<V3> = loop2.iter().map(|q| to3(*q)).collect();
    strap.push(strap[0]);
    let strap = resample(&strap, 0.4);
    let total: f64 = strap.windows(2).map(|w| dist(w[0], w[1])).sum();
    let keep = (total - 1.6 * k).max(total * 0.8);
    let mut acc = 0.0;
    let mut cut: Vec<V3> = vec![strap[0]];
    for w in strap.windows(2) {
        acc += dist(w[0], w[1]);
        if acc > keep {
            break;
        }
        cut.push(w[1]);
    }
    let made = h.run(
        "sketch.create",
        &json!({"plane": "XY", "name": format!("{name} route")}),
    )?;
    let route_sketch = get_u64(&made, "sketch", "sketch.create")?;
    h.run(
        "sketch.options",
        &json!({"sketch": route_sketch, "sketch_3d": true}),
    )?;
    let mut picks = Vec::new();
    for c in chunk_controls(&cut) {
        let made = h.run("sketch.spline3d.control_point", &json!({"points": c}))?;
        let id = made
            .get("curves")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| Error::reply("sketch.spline3d.control_point", "no curve id"))?;
        picks.push(PathPick::Curve(CurveRef {
            sketch: route_sketch,
            curve: id,
        }));
    }
    h.run("sketch.finish", &json!({}))?;
    if picks.is_empty() || cut.len() < 3 {
        return Ok((vec![route_sketch], vec![]));
    }
    let (s0, d0) = (cut[0], unit(sub(cut[1], cut[0])).unwrap_or(ex));
    // The strap's section: flat, across the run, square to the strap where it starts.
    let outward = unit(cross(d0, t)).unwrap_or(ey);
    let sk = h.run("sketch.create", &json!({"plane": {"origin": s0, "x_dir": outward, "y_dir": t}, "name": format!("{name} profile")}))?;
    let profile = get_u64(&sk, "sketch", "sketch.create")?;
    h.run(
        "sketch.rectangle.center",
        &json!({"center": [0.0, 0.0], "corner": [thick / 2.0, width / 2.0]}),
    )?;
    h.run("sketch.finish", &json!({}))?;
    hide_sketches(h, &[route_sketch, profile])?;
    let path = Path::resolve(h, &picks, false)?;
    let mut args = json!({"sketch": profile, "profiles": [{"point": [0.0, 0.0]}], "exact_regions": true, "name": name, "body_name": name});
    if let (Some(a), Some(p)) = (args.as_object_mut(), path.sweep_args().as_object()) {
        a.extend(p.clone());
    }
    let r = h.run("solid.sweep", &args)?;
    let mut features = vec![
        route_sketch,
        profile,
        get_u64(&r, "feature", "solid.sweep")?,
    ];
    let mut bodies = strings(&r, "created_bodies");
    // The head: on top, a block rounded across, the strap's tail out of it to one side.
    let top_y = max_y + out + thick / 2.0;
    let top_x = head_x;
    let (hw, hh, hl) = (2.6 * k, 1.8 * k, 4.2 * k);
    let base = to3([top_x, top_y - 0.2]);
    let hs = h.run("sketch.create", &json!({"plane": {"origin": add(base, scale(t, -hl / 2.0)), "x_dir": ex, "y_dir": ey}, "name": format!("{name} head profile")}))?;
    let head_sketch = get_u64(&hs, "sketch", "sketch.create")?;
    h.run(
        "sketch.slot.center_to_center",
        &json!({"p0": [-(hw - hh / 2.0), hh / 2.0], "p1": [hw - hh / 2.0, hh / 2.0], "width": hh}),
    )?;
    h.run("sketch.finish", &json!({}))?;
    hide_sketches(h, &[head_sketch])?;
    let head_name = format!("{name} head");
    let r = h.run("solid.extrude", &json!({"sketch": head_sketch, "profiles": [{"point": [0.0, hh / 2.0]}], "exact_regions": true, "distance": hl, "operation": "new", "name": head_name, "body_name": head_name}))?;
    features.extend([head_sketch, get_u64(&r, "feature", "solid.extrude")?]);
    bodies.extend(strings(&r, "created_bodies"));
    // Its cut tail: the strap end out of the head's side, a few millimetres.
    let tail_name = format!("{name} tail");
    let ts = h.run("sketch.create", &json!({"plane": {"origin": add(to3([top_x + hw - 0.2, top_y + hh / 2.0]), scale(t, 0.0)), "x_dir": ey, "y_dir": t}, "name": format!("{name} tail profile")}))?;
    let tail_sketch = get_u64(&ts, "sketch", "sketch.create")?;
    h.run(
        "sketch.rectangle.center",
        &json!({"center": [0.0, 0.0], "corner": [thick / 2.0, width / 2.0]}),
    )?;
    h.run("sketch.finish", &json!({}))?;
    hide_sketches(h, &[tail_sketch])?;
    let r = h.run("solid.extrude", &json!({"sketch": tail_sketch, "profiles": [{"point": [0.0, 0.0]}], "exact_regions": true, "distance": 2.5 * k, "operation": "new", "name": tail_name, "body_name": tail_name}))?;
    features.extend([tail_sketch, get_u64(&r, "feature", "solid.extrude")?]);
    bodies.extend(strings(&r, "created_bodies"));
    Ok((features, bodies))
}

/// The dress styles, as a dress's features are named.
const STYLES: [Style; 5] = [
    Style::Jacket,
    Style::Thread,
    Style::Tape,
    Style::Ties,
    Style::Sleeve,
];

/// The dress a feature named `name` is of, "<Style> over <cables>...", and which of the cables
/// `known` it's over.
fn dress_of(name: &str, known: &[String]) -> Option<(Style, Vec<String>)> {
    let (st, list) = STYLES.into_iter().find_map(|st| {
        name.strip_prefix(&format!("{} over ", st.title()))
            .map(|rest| (st, rest))
    })?;
    // (Not "Cable 1" in "Cable 12".)
    let names_tag = |tag: &str| {
        list.match_indices(tag).any(|(i, _)| {
            let after = list[i + tag.len()..].chars().next();
            let before_ok = i == 0 || list[..i].ends_with(", ");
            before_ok && !after.is_some_and(|c| c.is_ascii_digit())
        })
    };
    let mut over: Vec<(usize, String)> = known
        .iter()
        .filter(|t| names_tag(t))
        .map(|t| (list.find(t.as_str()).unwrap_or(0), t.clone()))
        .collect();
    over.sort();
    Some((st, over.into_iter().map(|x| x.1).collect()))
}

/// Take down any dress over any of these cables (Bunch lays them again: a dress made round
/// them as they were no longer fits), or, `within`, only those over none but these (Dress puts
/// another in its place). The dresses taken down, by name.
pub fn remove_dress_over(h: &mut dyn Host, tags: &[String], within: bool) -> Result<Vec<String>> {
    let mut known: Vec<String> = Document::load(h)?.cables.iter().map(|c| c.tag.clone()).collect();
    known.extend(tags.iter().filter(|t| !known.contains(t)).cloned().collect::<Vec<_>>());
    let mut ids = Vec::new();
    let mut dresses: Vec<String> = Vec::new();
    for (id, name) in crate::cable::timeline(h)? {
        let Some((st, over)) = dress_of(&name, &known) else {
            continue;
        };
        let takes = if within {
            !over.is_empty() && over.iter().all(|t| tags.contains(t))
        } else {
            over.iter().any(|t| tags.contains(t))
        };
        if takes {
            ids.push(id);
            let label = format!("{} over {}", st.title(), over.join(", "));
            if !dresses.contains(&label) {
                dresses.push(label);
            }
        }
    }
    if !ids.is_empty() {
        h.run("timeline.delete", &json!({"features": ids}))?;
    }
    Ok(dresses)
}

/// The Dress entry: pick the wires, a style, a color and (tape, ties) a spacing.
/// The runs cut where they go into a wire duct: the pieces out of the ducts (each long enough
/// to dress).
fn outside_ducts(runs: Vec<Run>, ducts: &[(V3, V3)]) -> Vec<Run> {
    if ducts.is_empty() {
        return runs;
    }
    let in_duct = |p: V3| {
        ducts
            .iter()
            .any(|(l, h)| (0..3).all(|k| p[k] > l[k] - 2.0 && p[k] < h[k] + 2.0))
    };
    let mut out = Vec::new();
    for r in runs {
        let mut piece: Vec<V3> = Vec::new();
        for p in r
            .center
            .iter()
            .copied()
            .chain(std::iter::once([f64::NAN; 3]))
        {
            if p[0].is_finite() && !in_duct(p) {
                piece.push(p);
                continue;
            }
            if poly_len(&piece) >= MIN_RUN {
                out.push(Run {
                    center: std::mem::take(&mut piece),
                    radius: r.radius,
                    members: r.members.clone(),
                });
            }
            piece.clear();
        }
    }
    out
}

pub fn dress(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let tags = crate::entries::picked_tags(h, p, "dress")?;
    let style_id = p.get("style").and_then(Value::as_str).unwrap_or("ties");
    let style = Style::parse(style_id)
        .ok_or_else(|| Error::invalid("style", format!("unknown style `{style_id}`")))?;
    let hex = match p
        .get("color")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "default")
    {
        None => style.color().to_string(),
        Some(c) => crate::catalog::parse_color(c)
            .ok_or_else(|| Error::invalid("color", format!("`{c}` is not a color")))?,
    };
    let spacing = p
        .get("spacing")
        .and_then(Value::as_f64)
        .unwrap_or(50.0)
        .max(10.0);
    // (A dress they have already comes off first: this one goes in its place.)
    let replaced = remove_dress_over(h, &tags, true)?;
    let doc = Document::load(h)?;
    let recs: Vec<CableRecord> = tags
        .iter()
        .filter_map(|t| doc.cables.iter().find(|c| &c.tag == t).cloned())
        .collect();
    let mut polys = Vec::new();
    let mut radii = Vec::new();
    for rec in &recs {
        polys.push(route_points(h, rec)?);
        radii.push(rec.outside / 2.0);
    }
    let runs = shared_runs(&polys, &radii, style == Style::Jacket);
    // (The cables that aren't in it: a tie keeps off those.)
    let mut strangers: Vec<(Vec<V3>, f64)> = Vec::new();
    if style == Style::Ties {
        for rec in doc.cables.iter().filter(|c| !tags.contains(&c.tag)) {
            if let Ok(pts) = route_points(h, rec) {
                strangers.push((pts, rec.outside / 2.0));
            }
        }
    }
    // Not in a wire duct: there the wires lie loose, the duct holding them (and a tie or a wrap
    // round them would go through its fingers). Only the stretches out in the open.
    let near: Vec<V3> = polys
        .iter()
        .flat_map(|p| [p.first().copied(), p.last().copied()])
        .flatten()
        .collect();
    let parts = crate::cable::part_probe(h, "", &near)?;
    let ducts: Vec<(V3, V3)> = parts.channels().to_vec();
    let ducted = !runs.is_empty();
    let runs = outside_ducts(runs, &ducts);
    if ducted && runs.is_empty() {
        return Err(Error::invalid(
            "cables",
            "they run together only in wire ducts, where wires lie loose (the duct holds them): nothing out in the open to dress",
        ));
    }
    // (What runs together where, for the reply: the wires and how far.)
    let together = |runs: &[Run]| -> Vec<Value> {
        runs.iter()
            .map(|r| json!({"wires": r.members.iter().map(|m| tags[*m].clone()).collect::<Vec<_>>(), "length_mm": (poly_len(&r.center) * 10.0).round() / 10.0}))
            .collect()
    };
    if runs.is_empty() {
        let some = shared_runs(&polys, &radii, false);
        return Err(Error::invalid(
            "cables",
            if style == Style::Jacket && !some.is_empty() {
                format!(
                    "they don't all run together anywhere (a jacket goes over the run they all share): {}",
                    together(&some)
                        .iter()
                        .map(|r| format!(
                            "{} together for {} mm",
                            r["wires"]
                                .as_array()
                                .map(|a| a
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join(", "))
                                .unwrap_or_default(),
                            r["length_mm"]
                        ))
                        .collect::<Vec<_>>()
                        .join("; ")
                )
            } else {
                // (How near each two come, against how near touching is.)
                let mut near = Vec::new();
                for i in 0..polys.len() {
                    for j in i + 1..polys.len() {
                        let d = polys[i]
                            .iter()
                            .map(|p| nearest_on(&polys[j], *p).1)
                            .fold(f64::INFINITY, f64::min);
                        near.push(format!(
                            "{} and {} come {d:.1} mm apart (touching: {:.1})",
                            tags[i],
                            tags[j],
                            radii[i] + radii[j] + touch(radii[i], radii[j])
                        ));
                    }
                }
                format!(
                    "no two of them run together anywhere (Bunch lays them side by side; where it couldn't, they stay apart): {}",
                    near.join("; ")
                )
            },
        ));
    }
    let name = format!("{} over {}", style.title(), tags.join(", "));
    let place = Place::enter_new(h, &name)?;
    let mut features: Vec<u64> = Vec::new();
    let mut bodies: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut k = 0;
    let mut debug: Vec<Value> = Vec::new();
    for run in &runs {
        let who = run
            .members
            .iter()
            .map(|m| tags[*m].clone())
            .collect::<Vec<_>>()
            .join(", ");
        let len = poly_len(&run.center);
        match style {
            Style::Jacket => {
                const WALL: f64 = 0.5;
                let (r_in, r_out) = (run.radius + 0.1, run.radius + 0.1 + WALL);
                // Its bends no tighter than it can be swept round.
                // (Its corners rounded at least that wide where there's room: a jacket over wires
                // that turn tightly together turns a little wider than they do.)
                // (From just past where the wires come together to just before they part.)
                let run_in = run_part(&run.center, r_out, len - r_out);
                let Some((pts, rs)) = run_corners(&run_in, 1.5 * r_out) else {
                    continue;
                };
                let rs: Vec<f64> = rs.iter().map(|r| r.max(1.3 * r_out)).collect();
                let plan = fillet_radii(&pts, &rs);
                if plan.pieces.is_empty() {
                    continue;
                }
                // (Drawn as lines and arcs: round a bend a little wider than itself is fine. A
                // bend tighter than that is left bare, the jacket in a piece either side of it.)
                let too_tight = |p: &crate::route::Piece| matches!(p, crate::route::Piece::Arc { radius, .. } if *radius < 1.1 * r_out);
                let mut chains: Vec<Vec<crate::route::Piece>> = vec![Vec::new()];
                for piece in &plan.pieces {
                    if too_tight(piece) {
                        chains.push(Vec::new());
                    } else if let Some(c) = chains.last_mut() {
                        c.push(piece.clone());
                    }
                }
                let mut made = 0;
                for chain in chains {
                    let length: f64 = chain.iter().map(|p| p.length()).sum();
                    if length < MIN_RUN {
                        continue;
                    }
                    let min_radius = chain
                        .iter()
                        .filter_map(|p| {
                            if let crate::route::Piece::Arc { radius, .. } = p {
                                Some(*radius)
                            } else {
                                None
                            }
                        })
                        .fold(f64::INFINITY, f64::min);
                    let part = Plan {
                        pieces: chain,
                        min_radius,
                        length,
                    };
                    k += 1;
                    made += 1;
                    let (f, b) = tube(h, &format!("{name} {k}"), &part, r_in, r_out)?;
                    features.extend(f);
                    bodies.extend(b);
                }
                if plan.min_radius < 1.1 * r_out {
                    notes.push(format!(
                        "the jacket over {who} leaves {} bend(s) at {:.1} mm bare: too tight for a {:.1} mm jacket",
                        plan.pieces.iter().filter(|p| too_tight(p)).count(),
                        plan.min_radius,
                        2.0 * r_out
                    ));
                }
                let _ = made;
            }
            Style::Tape | Style::Ties => {
                // Tape: 1/2 in wide, 0.2 mm thick. A tie: 2.5 mm wide, 1.2 mm thick, a head.
                let (width, thick) = if style == Style::Tape {
                    (12.7, 0.2)
                } else {
                    (2.5, 1.2)
                };
                let places = band_places(&run.center, width, spacing);
                if places.is_empty() {
                    notes.push(format!(
                        "no {} on {who}: they run together only {len:.0} mm",
                        style.id()
                    ));
                }
                let total = poly_len(&run.center);
                for s in places {
                    // (A tie moves along, up to half way to the next, off a part or a wire that
                    // isn't in it. Off a part nowhere, lying on the floor: where it was to go.)
                    let mut s = s;
                    if style == Style::Ties {
                        let mut first = None;
                        let mut clear = None;
                        let by = (0..=(spacing / 2.0) as usize).map(|d| d as f64);
                        for x in by.flat_map(|d| [s + d, s - d]) {
                            if x < width || x > total - width {
                                continue;
                            }
                            let ends = straight(&run_part(&run.center, x - width / 2.0, x + width / 2.0));
                            let Some((a, b)) = ends else { continue };
                            let Some(t) = unit(sub(b, a)) else { continue };
                            let at = lerp(a, b, 0.5);
                            let mut near: Vec<(V3, f64)> = run
                                .members
                                .iter()
                                .map(|m| (nearest_on(&polys[*m], at).0, radii[*m]))
                                .collect();
                            near.extend(alongside(&polys, &radii, &run.members, at, t));
                            if !tie_clear(at, t, &near, &strangers) {
                                continue;
                            }
                            first = first.or(Some(x));
                            let mut space = crate::cable::ProbeSpace {
                                probe: &parts,
                                h: &mut *h,
                                exact_near: Vec::new(),
                                exact_within: f64::INFINITY,
                            };
                            let ask = tie_points(at, t, &near);
                            if !crate::grid::Space::inside_exact(&mut space, &ask)?.contains(&true) {
                                clear = Some(x);
                                break;
                            }
                        }
                        match clear.or(first) {
                            Some(x) => s = x,
                            None => continue,
                        }
                    }
                    let Some((a, b)) =
                        straight(&run_part(&run.center, s - width / 2.0, s + width / 2.0))
                    else {
                        continue;
                    };
                    // Round every wire there: their own middle and the furthest out, at each edge
                    // of the band (the wider of the two).
                    let (ca, ra) = wrap_at(&polys, &radii, &run.members, a);
                    let (cb, rb) = wrap_at(&polys, &radii, &run.members, b);
                    let mid = scale(add(sub(ca, a), sub(cb, b)), 0.5);
                    let (a, b) = (add(a, mid), add(b, mid));
                    let around = ra.max(rb).max(run.radius * 0.5);
                    if style == Style::Ties {
                        // A strap pulled tight round the wires where it sits, a head on top.
                        let Some(t) = unit(sub(b, a)) else { continue };
                        let at = lerp(a, b, 0.5);
                        let mut near: Vec<(V3, f64)> = run
                            .members
                            .iter()
                            .map(|m| (nearest_on(&polys[*m], at).0, radii[*m]))
                            .collect();
                        // (And any other of them lying against those there, on top of them.)
                        let on = alongside(&polys, &radii, &run.members, at, t);
                        near.extend(on);
                        // (Only where they lie together: each touching another.)
                        let apart = near.iter().enumerate().any(|(i, (qi, ri))| {
                            !near
                                .iter()
                                .enumerate()
                                .any(|(j, (qj, rj))| j != i && dist(*qi, *qj) < ri + rj + 1.5)
                        });
                        if apart {
                            continue;
                        }
                        k += 1;
                        let (f, bb) = cable_tie(h, &format!("{name} tie {k}"), at, t, &near)?;
                        features.extend(f);
                        bodies.extend(bb);
                        continue;
                    }
                    let plan = fillet_radii(&[a, b], &[1.0, 1.0]);
                    k += 1;
                    let what = if style == Style::Tape { "tape" } else { "tie" };
                    let band = format!("{name} {what} {k}");
                    let (r_in, r_out) = (around + 0.05, around + 0.05 + thick);
                    let (f, bb) = tube(h, &band, &plan, r_in, r_out)?;
                    features.extend(f);
                    bodies.extend(bb);
                    if style == Style::Ties
                        && let Some((f, bb)) = tie_head(h, &format!("{band} head"), a, b, r_out)?
                    {
                        features.push(f);
                        bodies.extend(bb);
                    }
                }
            }
            Style::Thread | Style::Sleeve => {
                // Twine 0.6 mm laced with a lock stitch every so often; spiral wrap a flat band
                // sized to the bundle (the small sizes are narrow and thin), up to 0.5 mm thick,
                // 5 mm wide, 8 mm a turn. Each one piece along the run, broken only
                // at a bend too tight for it to go round (it would fold through itself inside it).
                let band = (1.2 * run.radius).clamp(1.4, 5.0);
                let (d, pitch) = if style == Style::Thread {
                    (0.6, 8.0)
                } else {
                    ((0.1 * band).max(0.25), 1.5 * band)
                };
                if len < 2.0 * pitch {
                    continue;
                }
                // How far out the wires usually reach (not where they fan out at its ends): its
                // corners rounded at least that wide, so it goes round them (a little inside the
                // wires' own bend there, as a wrap pressed round a bend is).
                let mut reaches: Vec<f64> = run
                    .center
                    .iter()
                    .step_by(2)
                    .map(|p| wrap_at(&polys, &radii, &run.members, *p).1)
                    .collect();
                reaches.sort_by(f64::total_cmp);
                let typical = reaches
                    .get(reaches.len() * 85 / 100)
                    .copied()
                    .unwrap_or(run.radius);
                let Some(plan) = run_plan(
                    &run.center,
                    (1.1 * (typical + d + 0.1)).max(2.0 * (run.radius + d) + 1.0),
                ) else {
                    continue;
                };
                let ds = 0.5;
                // How far out the wires reach along each piece.
                let reach = |piece: &crate::route::Piece| -> f64 {
                    (0..=8)
                        .map(|j| {
                            wrap_at(&polys, &radii, &run.members, piece.at(j as f64 / 8.0).0).1
                        })
                        .fold(run.radius * 0.5, f64::max)
                };
                let mut chains: Vec<Vec<crate::route::Piece>> = vec![Vec::new()];
                let mut skipped = 0;
                for piece in &plan.pieces {
                    let tight = matches!(piece, crate::route::Piece::Arc { radius, .. } if *radius < 1.05 * (reach(piece) + d + 0.1));
                    if tight {
                        skipped += 1;
                        chains.push(Vec::new());
                    } else if let Some(c) = chains.last_mut() {
                        c.push(piece.clone());
                    }
                }
                if skipped > 0 {
                    notes.push(format!("the {} over {who} leaves {skipped} bend(s) bare: too tight for it to go round", style.id()));
                }
                for chain in chains {
                    let length: f64 = chain.iter().map(|p| p.length()).sum();
                    if length < 2.0 * pitch {
                        continue;
                    }
                    let min_radius = chain
                        .iter()
                        .filter_map(|p| {
                            if let crate::route::Piece::Arc { radius, .. } = p {
                                Some(*radius)
                            } else {
                                None
                            }
                        })
                        .fold(f64::INFINITY, f64::min);
                    let part = Plan {
                        pieces: chain,
                        min_radius,
                        length,
                    };
                    let pts = resample(&plan_points(&part, ds), ds);
                    if pts.len() < 4 {
                        continue;
                    }
                    let around = part
                        .pieces
                        .iter()
                        .map(reach)
                        .fold(run.radius * 0.5, f64::max);
                    k += 1;
                    let fr = frames(&pts);
                    {
                        // The wires' outline every 2 mm along it, 72 ways round.
                        let every = 4usize;
                        let table: Vec<Vec<f64>> = (0..pts.len())
                            .step_by(every)
                            .map(|k| {
                                let near: Vec<(V3, f64)> = run
                                    .members
                                    .iter()
                                    .map(|m| (nearest_on(&polys[*m], pts[k]).0, radii[*m]))
                                    .collect();
                                outline_radii(pts[k], fr[k].0, fr[k].1, &near)
                            })
                            .collect();
                        let outline = |s: f64, th: f64| -> f64 {
                            let k =
                                ((s / (ds * every as f64)).round() as usize).min(table.len() - 1);
                            let a =
                                th.rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU * 72.0;
                            let (j, f) = (a.floor() as usize % 72, a.fract());
                            table[k][j] * (1.0 - f) + table[k][(j + 1) % 72] * f
                        };
                        // (Blended between its samples along it too: for the band, a step in it is
                        // a kink in the band.)
                        let smooth = |s: f64, th: f64| -> f64 {
                            let x = (s / (ds * every as f64)).max(0.0);
                            let k0 = (x.floor() as usize).min(table.len() - 1);
                            let k1 = (k0 + 1).min(table.len() - 1);
                            let fk = (x - k0 as f64).clamp(0.0, 1.0);
                            let a =
                                th.rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU * 72.0;
                            let (j, f) = (a.floor() as usize % 72, a.fract());
                            let at = |k: usize, j: usize| {
                                table[k][j % 72] * (1.0 - f) + table[k][(j + 1) % 72] * f
                            };
                            let here = |j: usize| at(k0, j) * (1.0 - fk) + at(k1, j) * fk;
                            // (And rounded off a little round it, never inside the wires: a band
                            // turns smoothly at the outer wires instead of sharply.)
                            let avg = (0..7).map(|o| here(j + 72 + o - 3)).sum::<f64>() / 7.0;
                            avg.max(here(j + 72))
                        };
                        if p.get("debug_paths").and_then(Value::as_bool) == Some(true) {
                            let cord = lacing_points(
                                &pts,
                                &fr,
                                ds,
                                &outline,
                                around + d / 2.0 + 0.05,
                                d,
                                (spacing / 2.0).clamp(12.0, 40.0),
                            );
                            debug.push(json!({"run": k, "around": around, "center": pts, "cord": cord, "band": (0..=400).map(|k| { let s = k as f64 * 0.25; let phi = std::f64::consts::TAU * s / pitch; let top = top_angle(unit(sub(pts[1], pts[0])).unwrap_or([1.0, 0.0, 0.0]), fr[0]); round_run(&pts, &fr, ds, top, s, phi, outline(s, top + phi) + d / 2.0 + 0.05) }).collect::<Vec<_>>()}));
                            continue;
                        }
                        if style == Style::Thread {
                            let stitch = (spacing / 2.0).clamp(12.0, 40.0);
                            let cord = lacing_points(
                                &pts,
                                &fr,
                                ds,
                                &outline,
                                around + d / 2.0 + 0.05,
                                d,
                                stitch,
                            );
                            let controls = chunk_controls(&cord);
                            if controls.is_empty() {
                                continue;
                            }
                            let (f, b) = helix_wire(h, &format!("{name} {k}"), &controls, d / 2.0)?;
                            features.extend(f);
                            bodies.extend(b);
                        } else {
                            let (f, b) = spiral_band_tight(
                                h,
                                &format!("{name} {k}"),
                                &part,
                                &pts,
                                &fr,
                                ds,
                                &smooth,
                                d,
                                band,
                                pitch,
                            )?;
                            features.extend(f);
                            bodies.extend(b);
                        }
                    }
                }
            }
        }
    }
    if !debug.is_empty() {
        place.leave(h)?;
        return Ok(json!({"debug": debug}));
    }
    if bodies.is_empty() {
        place.leave(h)?;
        return Err(Error::invalid(
            "cables",
            format!(
                "nothing to dress: {}",
                if notes.is_empty() {
                    "they don't run together far enough".to_string()
                } else {
                    notes.join("; ")
                }
            ),
        ));
    }
    let looks: BTreeMap<String, crate::store::Look> = bodies
        .iter()
        .map(|b| (b.clone(), plastic_look(&hex)))
        .collect();
    assign_looks(h, &looks)?;
    h.run(
        "timeline.group",
        &json!({"name": name, "features": features}),
    )?;
    place.leave(h)?;
    Ok(
        json!({"dressed": tags, "style": style.id(), "runs": together(&runs), "bodies": bodies, "notes": notes, "replaced": replaced}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: V3, b: V3) -> Vec<V3> {
        resample(&[a, b], STEP)
    }

    #[test]
    fn finds_where_wires_run_together_and_where_each_leaves() {
        // Three wires side by side along x from 0 to 100; the third leaves at x = 60 (turns off
        // in y), the first two go on together.
        let r = 1.0;
        let w1 = line([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]);
        let w2 = line([0.0, 2.1, 0.0], [100.0, 2.1, 0.0]);
        let mut w3 = line([0.0, 4.2, 0.0], [60.0, 4.2, 0.0]);
        w3.extend(
            line([60.0, 4.2, 0.0], [60.0, 60.0, 0.0])
                .into_iter()
                .skip(1),
        );
        let runs = shared_runs(&[w1.clone(), w2.clone(), w3.clone()], &[r, r, r], false);
        // Three together to about x 60, then two.
        assert!(
            runs.iter()
                .any(|x| x.members == vec![0, 1, 2] && poly_len(&x.center) > 50.0),
            "{runs:?}"
        );
        assert!(
            runs.iter()
                .any(|x| x.members == vec![0, 1] && poly_len(&x.center) > 30.0),
            "{runs:?}"
        );
        // The three: its middle line on the middle wire, reaching out over the outer ones.
        let three = runs.iter().find(|x| x.members.len() == 3).unwrap();
        // (Out over them at least; a little more where the third turns away at its end.)
        assert!(
            (three.center[10][1] - 2.1).abs() < 0.1 && three.radius > 3.0 && three.radius < 4.0,
            "{three:?}"
        );
        // All of them only: the one run of three.
        let all = shared_runs(&[w1, w2, w3], &[r, r, r], true);
        assert_eq!(all.len(), 1, "{all:?}");
        assert!(all[0].members.len() == 3);
    }

    #[test]
    fn a_run_round_a_corner_comes_back_as_lines_and_an_arc() {
        // Along x, a quarter turn of radius 6, along y: sampled every millimetre.
        let mut pts = line([0.0, 0.0, 0.0], [30.0, 0.0, 0.0]);
        for k in 1..=30 {
            let a = std::f64::consts::FRAC_PI_2 * k as f64 / 30.0;
            pts.push([30.0 + 6.0 * a.sin(), 6.0 - 6.0 * a.cos(), 0.0]);
        }
        pts.extend(
            line([36.0, 6.0, 0.0], [36.0, 40.0, 0.0])
                .into_iter()
                .skip(1),
        );
        let plan = run_plan(&resample(&pts, STEP), 2.0).unwrap();
        let arcs: Vec<f64> = plan
            .pieces
            .iter()
            .filter_map(|p| {
                if let crate::route::Piece::Arc { radius, .. } = p {
                    Some(*radius)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(arcs.len(), 1, "{plan:?}");
        assert!((arcs[0] - 6.0).abs() < 0.5, "{arcs:?}");
    }

    #[test]
    fn a_helix_winds_round_its_line_at_its_radius_and_splits_into_splines() {
        let c = line([0.0, 0.0, 0.0], [400.0, 0.0, 0.0]);
        let ctrl = helix_controls(&c, 3.0, 8.0);
        assert!(ctrl.len() >= 2, "{}", ctrl.len());
        assert!(ctrl.iter().all(|c| c.len() <= 402));
        for c in &ctrl {
            for p in &c[1..c.len() - 1] {
                let r = (p[1] * p[1] + p[2] * p[2]).sqrt();
                assert!(r > 2.0 && r < 3.01, "{p:?}");
            }
        }
        // One spline starts where the last ends.
        assert!(dist(ctrl[0][ctrl[0].len() - 1], ctrl[1][0]) < 1e-9);
    }

    #[test]
    fn a_dress_is_told_by_the_cables_it_is_over() {
        let known: Vec<String> = ["W1 1", "W1 12", "W2 1"].map(String::from).to_vec();
        let of = |st: Style, list: &str| dress_of(&format!("{} over {list}", st.title()), &known);
        let (_, over) = of(Style::Ties, "W2 1, W1 12 tie 3 head").expect("a dress");
        assert_eq!(over, ["W2 1", "W1 12"]);
        assert!(dress_of("W1 1 route", &known).is_none());
    }

    #[test]
    fn a_tie_fits_its_bundle() {
        assert!(tie_scale(1.5) < 0.7 && tie_scale(4.0) == 1.0 && tie_scale(20.0) == 1.5);
    }

    #[test]
    fn a_tie_keeps_off_a_wire_that_isnt_in_it() {
        let near = [([30.0, 0.0, 3.0], 1.0), ([30.0, 2.1, 3.0], 1.0)];
        let (at, t) = ([30.0, 1.0, 3.0], [1.0, 0.0, 0.0]);
        let clear = |pts: Vec<V3>| tie_clear(at, t, &near, &[(pts, 1.0)]);
        // Over it where it goes; the same further along; and beside it, close and not.
        assert!(!clear(line([30.0, -20.0, 5.6], [30.0, 20.0, 5.6])));
        assert!(clear(line([38.0, -20.0, 5.6], [38.0, 20.0, 5.6])));
        assert!(!clear(line([0.0, 4.6, 3.0], [60.0, 4.6, 3.0])));
        assert!(clear(line([0.0, 8.0, 3.0], [60.0, 8.0, 3.0])));
    }

    #[test]
    fn a_wire_on_top_of_a_run_is_tied_with_it() {
        let polys = vec![
            line([0.0, 0.0, 0.0], [60.0, 0.0, 0.0]),
            line([0.0, 2.1, 0.0], [60.0, 2.1, 0.0]),
            line([0.0, 1.0, 2.6], [60.0, 1.0, 2.6]),
            // (Crossing over them, and well away.)
            line([30.0, -20.0, 2.6], [30.0, 20.0, 2.6]),
            line([0.0, 9.0, 0.0], [60.0, 9.0, 0.0]),
        ];
        let on = alongside(&polys, &[1.0; 5], &[0, 1], [30.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
        assert_eq!(on.len(), 1, "{on:?}");
        assert!((on[0].0[2] - 2.6).abs() < 1e-6);
    }

    #[test]
    fn bands_go_on_straights_about_every_spacing() {
        let mut pts = line([0.0, 0.0, 0.0], [120.0, 0.0, 0.0]);
        pts.extend(
            line([120.0, 0.0, 0.0], [120.0, 100.0, 0.0])
                .into_iter()
                .skip(1),
        );
        let s = band_places(&pts, 2.5, 50.0);
        assert!(s.len() >= 4, "{s:?}");
        for w in s.windows(2) {
            assert!(w[1] - w[0] > 20.0 && w[1] - w[0] < 80.0, "{s:?}");
        }
        // None on the corner at 120.
        assert!(s.iter().all(|x| (x - 120.0).abs() > 1.2), "{s:?}");
    }
}
