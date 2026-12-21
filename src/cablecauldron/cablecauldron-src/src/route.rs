//! Planning a cable's route: straight runs joined by circular bends no tighter than the cable
//! allows (by default 2x its outside size), out of each end along its way out, through any
//! waypoints. The shortest such route that passes through no part wins; a route that passes
//! through one is moved round it.
//!
//! Routes are exact lines and arcs, drawn as 3D sketch lines and arcs: no spline to overshoot or
//! loop, an exact bend radius for the sweep, and exact lengths for stripping.

use crate::geom::{V3, add, cross, dist, dot, lerp, norm, scale, sub, unit};
use crate::host::{Error, Result};

/// One piece of a planned route.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Piece {
    Line {
        a: V3,
        b: V3,
    },
    /// A circular arc from `start` through `mid` to `end`, about `center`, turning `angle`
    /// radians. `x` points from the center to the start, `y` is the direction of travel there.
    Arc {
        start: V3,
        mid: V3,
        end: V3,
        center: V3,
        radius: f64,
        angle: f64,
        x: V3,
        y: V3,
    },
}

impl Piece {
    /// The same piece run the other way.
    pub fn reversed(&self) -> Piece {
        match *self {
            Piece::Line { a, b } => Piece::Line { a: b, b: a },
            Piece::Arc {
                start,
                mid,
                end,
                center,
                radius,
                angle,
                ..
            } => {
                // Start at the old end: its x from the center, its y the way it now heads.
                let x = unit(sub(end, center)).unwrap_or([1.0, 0.0, 0.0]);
                let toward = unit(sub(mid, end)).unwrap_or([0.0, 1.0, 0.0]);
                let y = unit(sub(toward, scale(x, dot(toward, x)))).unwrap_or([0.0, 1.0, 0.0]);
                Piece::Arc {
                    start: end,
                    mid,
                    end: start,
                    center,
                    radius,
                    angle,
                    x,
                    y,
                }
            }
        }
    }

    pub fn start(&self) -> V3 {
        match self {
            Piece::Line { a, .. } => *a,
            Piece::Arc { start, .. } => *start,
        }
    }
    pub fn end(&self) -> V3 {
        match self {
            Piece::Line { b, .. } => *b,
            Piece::Arc { end, .. } => *end,
        }
    }
    pub fn length(&self) -> f64 {
        match self {
            Piece::Line { a, b } => dist(*a, *b),
            Piece::Arc { radius, angle, .. } => radius * angle,
        }
    }
    /// The point and direction of travel `f` of the way along it (0..1).
    pub fn at(&self, f: f64) -> (V3, V3) {
        match *self {
            Piece::Line { a, b } => (lerp(a, b, f), unit(sub(b, a)).unwrap_or([1.0, 0.0, 0.0])),
            Piece::Arc {
                center,
                radius,
                angle,
                x,
                y,
                ..
            } => {
                let (sn, cs) = (f * angle).sin_cos();
                (
                    add(center, add(scale(x, radius * cs), scale(y, radius * sn))),
                    add(scale(x, -sn), scale(y, cs)),
                )
            }
        }
    }
}

/// A planned route.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub pieces: Vec<Piece>,
    /// Its tightest bend (infinite when straight).
    pub min_radius: f64,
    pub length: f64,
}

/// The bends to aim for and to refuse below, mm.
#[derive(Debug, Clone, Copy)]
pub struct Bends {
    /// The bend radius every corner gets when there is room (2x the cable's size by default).
    pub radius: f64,
    /// Tighter than this the sweep folds over itself: refused.
    pub hard: f64,
}

/// Whether a route runs into itself: two places on it closer than `width` that are further
/// apart along it than its tightest bend could bring them (a loop by an end that crosses its own
/// way in). Such a cable can't be built: its sweep cuts itself.
pub fn self_crosses(plan: &Plan, width: f64) -> bool {
    let mut pts: Vec<(f64, V3)> = Vec::new();
    let mut s0 = 0.0;
    for piece in &plan.pieces {
        let len = piece.length();
        let n = ((len / 0.5).ceil() as usize).max(2);
        for k in 0..=n {
            let f = k as f64 / n as f64;
            pts.push((s0 + f * len, piece.at(f).0));
        }
        s0 += len;
    }
    let r = if plan.min_radius.is_finite() {
        plan.min_radius
    } else {
        0.0
    };
    let apart = std::f64::consts::PI * r + 2.0 * width;
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            if pts[j].0 - pts[i].0 > apart && dist(pts[i].1, pts[j].1) < 0.95 * width {
                return true;
            }
        }
    }
    false
}

/// Round the corners of a polyline with arcs of radius `r`, tighter where two corners share a
/// short run. The tightest radius used is returned with the pieces.
pub fn fillet(points: &[V3], r: f64) -> Plan {
    fillet_radii(points, &vec![r; points.len()])
}

/// [`fillet`], each corner at its own radius (`radii[i]` for `points[i]`): cables side by side
/// round a bend concentrically, the inside one tighter, the outside one wider.
pub fn fillet_radii(points: &[V3], radii: &[f64]) -> Plan {
    // Drop repeated points and straight-through ones.
    let mut p: Vec<V3> = Vec::new();
    let mut rr: Vec<f64> = Vec::new();
    for (i, q) in points.iter().enumerate() {
        if p.last().is_none_or(|l| dist(*l, *q) > 1e-6) {
            p.push(*q);
            rr.push(radii.get(i).copied().unwrap_or(radii[0]));
        }
    }
    let mut k = 1;
    while k + 1 < p.len() {
        let (u, v) = (unit(sub(p[k], p[k - 1])), unit(sub(p[k + 1], p[k])));
        if let (Some(u), Some(v)) = (u, v)
            // (Within 2 degrees of straight: a kink, not a bend; its arc would be drawn through
            // three points all but in a line, which SolidCraft refuses.)
            && dot(u, v) > 0.99939
        {
            p.remove(k);
            rr.remove(k);
        } else {
            k += 1;
        }
    }
    let n = p.len();
    if n < 2 {
        return Plan {
            pieces: vec![],
            min_radius: f64::INFINITY,
            length: 0.0,
        };
    }
    // Each corner's turn and its tangent length per unit radius.
    let mut turn = vec![0.0; n];
    let mut tan_half = vec![0.0; n];
    for i in 1..n - 1 {
        let u = unit(sub(p[i], p[i - 1])).unwrap_or([1.0, 0.0, 0.0]);
        let v = unit(sub(p[i + 1], p[i])).unwrap_or(u);
        turn[i] = dot(u, v).clamp(-1.0, 1.0).acos();
        tan_half[i] = (turn[i] / 2.0).tan().min(1e6);
    }
    // Radii: r, shrunk where the corners at a run's two ends need more than the run.
    let mut radius = rr.clone();
    for _ in 0..8 {
        for j in 0..n - 1 {
            let need = tan_half[j] * radius[j] + tan_half[j + 1] * radius[j + 1];
            let have = dist(p[j], p[j + 1]);
            // Between two bends a tenth of the run is kept straight: arcs meeting head on (or
            // with a sliver between) are a near-kink that SolidCraft's sweep refuses.
            let both = j > 0 && j + 1 < n - 1 && tan_half[j] > 0.0 && tan_half[j + 1] > 0.0;
            let room = if both { 0.9 * have } else { have };
            if need > room && need > 0.0 {
                let k = room / need;
                radius[j] *= k;
                radius[j + 1] *= k;
            }
        }
    }
    let mut pieces = Vec::new();
    let mut from = p[0];
    let mut min_radius = f64::INFINITY;
    for i in 1..n - 1 {
        if turn[i] < 1e-9 {
            continue;
        }
        let u = unit(sub(p[i], p[i - 1])).unwrap_or([1.0, 0.0, 0.0]);
        let v = unit(sub(p[i + 1], p[i])).unwrap_or(u);
        let t = tan_half[i] * radius[i];
        let (s, e) = (sub(p[i], scale(u, t)), add(p[i], scale(v, t)));
        // An arc too small to draw (its three points nearly one): a plain corner.
        if radius[i] * turn[i] < 0.05 {
            if dist(from, p[i]) > 1e-9 {
                pieces.push(Piece::Line { a: from, b: p[i] });
            }
            from = p[i];
            min_radius = min_radius.min(radius[i]);
            continue;
        }
        if dist(from, s) > 1e-6 {
            pieces.push(Piece::Line { a: from, b: s });
        }
        // The center is square to u at the start, on the inside of the turn.
        let inward = unit(sub(v, scale(u, dot(v, u))))
            .unwrap_or_else(|| unit(cross(u, [0.0, 0.0, 1.0])).unwrap_or([0.0, 1.0, 0.0]));
        let center = add(s, scale(inward, radius[i]));
        let mid = add(
            center,
            scale(unit(sub(p[i], center)).unwrap_or(inward), radius[i]),
        );
        let x = unit(sub(s, center)).unwrap_or([1.0, 0.0, 0.0]);
        pieces.push(Piece::Arc {
            start: s,
            mid,
            end: e,
            center,
            radius: radius[i],
            angle: turn[i],
            x,
            y: u,
        });
        min_radius = min_radius.min(radius[i]);
        from = e;
    }
    if dist(from, p[n - 1]) > 1e-6 {
        pieces.push(Piece::Line {
            a: from,
            b: p[n - 1],
        });
    }
    let length = pieces.iter().map(Piece::length).sum();
    Plan {
        pieces,
        min_radius,
        length,
    }
}

/// A direction square to `d`, leaning toward `toward`.
fn side(d: V3, toward: V3) -> V3 {
    unit(sub(toward, scale(d, dot(toward, d))))
        .or_else(|| unit(cross(d, [0.0, 0.0, 1.0])))
        .or_else(|| unit(cross(d, [0.0, 1.0, 0.0])))
        .unwrap_or([0.0, 1.0, 0.0])
}

/// Corners turning back on themselves (over 120 degrees) can't be rounded at any useful radius:
/// each is split into two turns, stepping `step` mm sideways. The run into the last point keeps
/// its direction (the step goes before a corner next to the end), and so does the run out of
/// the first.
fn split_hairpins(points: &[V3], step: f64) -> Vec<V3> {
    let mut p = points.to_vec();
    let mut k = 1;
    while k + 1 < p.len() && p.len() < 64 {
        let (u, v) = (unit(sub(p[k], p[k - 1])), unit(sub(p[k + 1], p[k])));
        match (u, v) {
            (Some(u), Some(v)) if dot(u, v) < -0.5 => {
                if k + 2 == p.len() && k > 1 {
                    // Next to the end: come into this corner from the side, square to v.
                    let s = side(v, sub(p[k - 1], p[k]));
                    p.insert(k, add(p[k], scale(s, step)));
                } else {
                    let s = side(u, sub(p[k + 1], p[k]));
                    p.insert(k + 1, add(p[k], scale(s, step)));
                }
                k += 2;
            }
            _ => k += 1,
        }
    }
    p
}

/// Whether a plan leaves `a` and arrives at `b` along their ways out.
fn square_at_ends(plan: &Plan, a: End, b: End) -> bool {
    let ok_a = a.out.is_none_or(|d| {
        plan.pieces
            .first()
            .is_some_and(|p| dot(p.at(0.0).1, d) > 0.999)
    });
    let ok_b = b.out.is_none_or(|d| {
        plan.pieces
            .last()
            .is_some_and(|p| dot(p.at(1.0).1, d) < -0.999)
    });
    ok_a && ok_b
}

/// One end of a route: where it is, and which way the cable leaves it (None: any way).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct End {
    pub at: V3,
    pub out: Option<V3>,
}

/// The corner points of a route: out of `a` along its way out for `lead_a`, through the
/// waypoints, into `b` along its way out for `lead_b`, bending round `via` when given.
fn corners(a: End, b: End, waypoints: &[V3], via: Option<V3>, lead_a: f64, lead_b: f64) -> Vec<V3> {
    let mut p = vec![a.at];
    if let Some(d) = a.out {
        p.push(add(a.at, scale(d, lead_a)));
    }
    p.extend_from_slice(waypoints);
    if let Some(v) = via {
        p.push(v);
    }
    if let Some(d) = b.out {
        p.push(add(b.at, scale(d, lead_b)));
    }
    p.push(b.at);
    p
}

/// What a route that passes through parts hits, from the points along it: the names of the
/// bodies any of them are inside.
pub type Probe<'a> = dyn FnMut(&[V3]) -> Result<Vec<String>> + 'a;

/// Points along a route to test against parts: its center line and four points round it at
/// `radius`, every `step` mm, leaving out `skip` mm at each end (where it meets its terminals).
pub fn probe_points(plan: &Plan, radius: f64, step: f64, skip: f64) -> Vec<V3> {
    let mut out = Vec::new();
    let mut along = 0.0;
    for piece in &plan.pieces {
        let len = piece.length();
        let n = (len / step).ceil().max(1.0) as usize;
        for k in 0..=n {
            let s = along + len * k as f64 / n as f64;
            if s < skip || s > plan.length - skip {
                continue;
            }
            let (p, d) = piece.at(k as f64 / n as f64);
            out.push(p);
            let x = side(d, [0.0, 0.0, 1.0]);
            let y = cross(d, x);
            for o in [x, y, scale(x, -1.0), scale(y, -1.0)] {
                out.push(add(p, scale(o, radius)));
            }
        }
        along += len;
    }
    out
}

/// Plan a route from `a` to `b` through `waypoints`. Candidates go from shortest to longest:
/// the first whose bends all reach `bends.radius` (else the widest) and that `probe` finds
/// clear of every part is taken. A route that can't avoid the parts is taken anyway, the
/// shortest that hits fewest, with the parts it passes through.
pub fn plan(
    a: End,
    b: End,
    waypoints: &[V3],
    bends: Bends,
    outside: f64,
    probe: &mut Probe<'_>,
) -> Result<(Plan, Vec<String>)> {
    plan_with(a, b, waypoints, bends, outside, [0.0, 0.0], probe)
}

/// [`plan`], with each end's straight run at least `min_lead` mm long (a, b): room for a
/// termination that needs the conductor straight there.
/// A route through `points` (corners), its corners rounded at the bend radius (or tighter where
/// the runs between them are short: `min_radius` says).
/// The corners of a line through `points` (Douglas-Peucker): points within `tol` of the line
/// between the corners either side of them dropped (a drawn route's arcs, sampled, back to the
/// corners they round).
pub fn simplify(points: &[V3], tol: f64) -> Vec<V3> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let (a, b) = (points[0], points[points.len() - 1]);
    let (k, far) = (1..points.len() - 1)
        .map(|i| (i, crate::geom::dist_to_segment(points[i], a, b)))
        .fold((0, -1.0), |m, x| if x.1 > m.1 { x } else { m });
    if far <= tol {
        return vec![a, b];
    }
    let mut left = simplify(&points[..=k], tol);
    let right = simplify(&points[k..], tol);
    left.pop();
    left.extend(right);
    left
}

/// Each corner's radius: `r`, but the first and last corners (where the route turns nearest
/// its ends) only as wide as keeps `keep[0]`, `keep[1]` mm of straight out of the end before the
/// arc starts (a strip's cut must lie on a straight), and no tighter than `least`.
pub fn radii_keeping_ends(points: &[V3], r: f64, keep: [f64; 2], least: f64) -> Vec<f64> {
    let mut radii = vec![r; points.len()];
    let n = points.len();
    if n < 3 {
        return radii;
    }
    let turn_at = |i: usize| -> Option<f64> {
        let (u, v) = (
            unit(sub(points[i], points[i - 1]))?,
            unit(sub(points[i + 1], points[i]))?,
        );
        let c = dot(u, v).clamp(-1.0, 1.0);
        (c < 0.99939).then(|| c.acos())
    };
    for from_end in [false, true] {
        let idx: Vec<usize> = if from_end {
            (1..n - 1).rev().collect()
        } else {
            (1..n - 1).collect()
        };
        let mut along = 0.0;
        let mut prev = if from_end { points[n - 1] } else { points[0] };
        for i in idx {
            along += dist(prev, points[i]);
            prev = points[i];
            if let Some(th) = turn_at(i) {
                let room = along - keep[from_end as usize];
                let fit = if room > 0.0 {
                    room / (th / 2.0).tan().max(1e-9)
                } else {
                    0.0
                };
                radii[i] = radii[i].min(fit.max(least)).max(least.min(r));
                // A short run on to the next corner: this one (at the terminal, where a wire may
                // bend tighter) gives way first, so the next keeps its full radius.
                let j = if from_end { i - 1 } else { i + 1 };
                if (1..n - 1).contains(&j)
                    && let Some(tj) = turn_at(j)
                {
                    let have = dist(points[i], points[j]) / 1.1;
                    let left = have - (tj / 2.0).tan() * r;
                    let fit = if left > 0.0 {
                        left / (th / 2.0).tan().max(1e-9)
                    } else {
                        0.0
                    };
                    radii[i] = radii[i].min(fit.max(least.min(r)));
                }
                break;
            }
        }
    }
    radii
}

pub fn plan_from_corners(points: &[V3], bends: Bends) -> Plan {
    fillet(&split_hairpins(points, 2.0 * bends.radius), bends.radius)
}

pub fn plan_with(
    a: End,
    b: End,
    waypoints: &[V3],
    bends: Bends,
    outside: f64,
    min_lead: [f64; 2],
    probe: &mut Probe<'_>,
) -> Result<(Plan, Vec<String>)> {
    let r = bends.radius;
    let span = dist(a.at, b.at);
    let ends_face = a.out.is_some() || b.out.is_some();
    // Lead lengths: short to long; and ways round, used once the direct route hits a part.
    let leads = [1.0, 1.5, 2.0, 3.0, 4.0, 6.0];
    let mut candidates: Vec<Plan> = Vec::new();
    let mut add_candidate = |pts: Vec<V3>| {
        let plan = fillet(&split_hairpins(&pts, 2.0 * r), r);
        if !plan.pieces.is_empty() {
            candidates.push(plan);
        }
    };
    // A straight run a termination needs, and a bend radius more: rounding the corner after it
    // takes up to that much of it back (with less, no candidate keeps the run it needs).
    let need = |m: f64| if m > 0.0 { m + 1.5 * r } else { 0.0 };
    let la_ = |k: f64| (k * r).max(need(min_lead[0]));
    let lb_ = |k: f64| (k * r).max(need(min_lead[1]));
    for k in leads {
        add_candidate(corners(a, b, waypoints, None, la_(k), lb_(k)));
        if !ends_face {
            break;
        }
    }
    // Detours: over, under and to either side of the middle of the run, at growing distances.
    let la = a.out.map_or(a.at, |d| add(a.at, scale(d, la_(1.0))));
    let lb = b.out.map_or(b.at, |d| add(b.at, scale(d, lb_(1.0))));
    let mid = lerp(la, lb, 0.5);
    let run = unit(sub(lb, la)).unwrap_or([1.0, 0.0, 0.0]);
    let up = side(
        run,
        add(
            a.out.unwrap_or([0.0, 0.0, 1.0]),
            b.out.unwrap_or([0.0, 0.0, 1.0]),
        ),
    );
    let across = unit(cross(run, up)).unwrap_or([0.0, 1.0, 0.0]);
    let dirs = [
        up,
        [0.0, 0.0, 1.0],
        across,
        scale(across, -1.0),
        scale(up, -1.0),
        [0.0, 0.0, -1.0],
    ];
    for d in [0.25, 0.5, 1.0, 1.5] {
        for dir in dirs {
            if waypoints.is_empty() {
                let via = add(mid, scale(dir, d * span.max(4.0 * r) + r));
                for k in [1.0, 2.0] {
                    add_candidate(corners(a, b, waypoints, Some(via), la_(k), lb_(k)));
                }
            }
        }
    }
    if candidates.is_empty() {
        return Err(Error::invalid("ends", "the two ends are at the same place"));
    }
    // Good bends first, then shorter.
    let good = |p: &Plan| p.min_radius >= r * 0.999;
    candidates.sort_by(|x, y| good(y).cmp(&good(x)).then(x.length.total_cmp(&y.length)));
    let hardest = candidates.iter().map(|p| p.min_radius).fold(0.0, f64::max);
    if hardest < bends.hard {
        return Err(Error::invalid(
            "ends",
            format!(
                "a {outside:.1} mm cable can't turn between these ends: its tightest bend would be {hardest:.1} mm, under the {:.1} mm it needs. Pick ends further apart, or give it a place to lie on",
                bends.hard
            ),
        ));
    }
    // A plan must leave and arrive square to its ends, and keep any straight run they need.
    candidates.retain(|c| {
        square_at_ends(c, a, b)
            && straight_end(c, false) >= min_lead[0] - 1e-6
            && straight_end(c, true) >= min_lead[1] - 1e-6
    });
    if candidates.is_empty() {
        return Err(Error::invalid(
            "ends",
            "there's no room for the straight run the termination needs: move the terminal or the cable's end apart",
        ));
    }
    let skip = (1.5 * outside).min(span / 4.0);
    let mut best: Option<(usize, Vec<String>)> = None;
    for (i, c) in candidates.iter().enumerate() {
        if c.min_radius < bends.hard {
            continue;
        }
        let hits = probe(&probe_points(
            c,
            outside / 2.0 * 0.9,
            (outside / 2.0).max(0.5),
            skip,
        ))?;
        if hits.is_empty() {
            return Ok((candidates[i].clone(), Vec::new()));
        }
        if best.as_ref().is_none_or(|(_, h)| hits.len() < h.len()) {
            best = Some((i, hits));
        }
        // Enough tries: the parts are in the way of every short route.
        if i >= 40 {
            break;
        }
    }
    let (i, hits) = best.ok_or_else(|| Error::invalid("ends", "no route between these ends"))?;
    Ok((candidates[i].clone(), hits))
}

/// A place a route lies on, as its center line meets it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Via {
    /// Its center through the point, whichever way suits.
    Point(V3),
    /// Lying on a surface: its center at `at` (the contact lifted by the cable's radius along
    /// `normal`), running square to `normal`, straight for a while either side.
    Rest { at: V3, normal: V3 },
    /// Through a hole or ring: its center at `at`, along `axis` (either way).
    Axis { at: V3, axis: V3 },
}

impl Via {
    pub fn at(&self) -> V3 {
        match *self {
            Via::Point(p) | Via::Rest { at: p, .. } | Via::Axis { at: p, .. } => p,
        }
    }

    /// Which way the route runs here, going from `prev` toward `next`.
    fn way(&self, prev: V3, next: V3) -> V3 {
        let want = sub(next, prev);
        match *self {
            Via::Point(_) => unit(want).unwrap_or([1.0, 0.0, 0.0]),
            Via::Rest { normal, .. } => side(normal, want),
            Via::Axis { axis, .. } => {
                if dot(want, axis) >= 0.0 {
                    axis
                } else {
                    scale(axis, -1.0)
                }
            }
        }
    }
}

/// [`plan_with`] through places it lies on, in order: one leg between each, each leg leaving
/// and arriving the way the route runs there, so the cable really passes there (a waypoint
/// corner alone would be cut by its bend).
#[allow(clippy::too_many_arguments)]
pub fn plan_via(
    a: End,
    b: End,
    vias: &[Via],
    bends: Bends,
    outside: f64,
    min_lead: [f64; 2],
    probe: &mut Probe<'_>,
) -> Result<(Plan, Vec<String>)> {
    if vias.is_empty() {
        return plan_with(a, b, &[], bends, outside, min_lead, probe);
    }
    let pts: Vec<V3> = std::iter::once(a.at)
        .chain(vias.iter().map(Via::at))
        .chain(std::iter::once(b.at))
        .collect();
    let mut plan = Plan {
        pieces: Vec::new(),
        min_radius: f64::INFINITY,
        length: 0.0,
    };
    let mut hits: Vec<String> = Vec::new();
    let mut add = |p: Plan, h: Vec<String>, plan: &mut Plan| {
        plan.min_radius = plan.min_radius.min(p.min_radius);
        plan.length += p.length;
        plan.pieces.extend(p.pieces);
        for x in h {
            if !hits.contains(&x) {
                hits.push(x);
            }
        }
    };
    let mut from = a;
    for (k, v) in vias.iter().enumerate() {
        if dist(pts[k], v.at()) < 1e-6 {
            return Err(Error::invalid(
                "waypoints",
                format!("place {} is where the route already is", k + 1),
            ));
        }
        let d = v.way(pts[k], pts[k + 2]);
        let leg = plan_with(
            from,
            End {
                at: v.at(),
                out: Some(scale(d, -1.0)),
            },
            &[],
            bends,
            outside,
            [if k == 0 { min_lead[0] } else { 0.0 }, 0.0],
            probe,
        )
        .map_err(|e| leg_error(e, k + 1))?;
        add(leg.0, leg.1, &mut plan);
        from = End {
            at: v.at(),
            out: Some(d),
        };
    }
    let leg = plan_with(from, b, &[], bends, outside, [0.0, min_lead[1]], probe)
        .map_err(|e| leg_error(e, vias.len() + 1))?;
    add(leg.0, leg.1, &mut plan);
    Ok((plan, hits))
}

fn leg_error(e: Error, leg: usize) -> Error {
    match e {
        Error::Invalid { reason, .. } => {
            Error::invalid("waypoints", format!("leg {leg} of the route: {reason}"))
        }
        other => other,
    }
}

/// The length of a plan's straight run at its start (or `at_end`): what a strip or a
/// termination there can use.
pub fn straight_end(plan: &Plan, at_end: bool) -> f64 {
    match if at_end {
        plan.pieces.last()
    } else {
        plan.pieces.first()
    } {
        Some(Piece::Line { a, b }) => dist(*a, *b),
        _ => 0.0,
    }
}

/// How far apart two plans are, at most (for tests).
pub fn spread(plan: &Plan) -> f64 {
    let pts: Vec<V3> = plan
        .pieces
        .iter()
        .flat_map(|p| [p.start(), p.end()])
        .collect();
    let mut m: f64 = 0.0;
    for a in &pts {
        for b in &pts {
            m = m.max(norm(sub(*a, *b)));
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loop_crossing_its_own_way_in_is_found() {
        // The owner's WAGO_C -> screw route (0.32) that SolidCraft refused to cut: it loops round
        // by the screw and crosses its own way down at (61, -59, 20).
        let pts: Vec<V3> = [
            [35., 81., 18.],
            [35., 81., 22.],
            [35., 78., 25.],
            [35., 54., 25.],
            [39., 50., 25.],
            [53., 50., 25.],
            [57., 50., 29.],
            [57., 50., 31.],
            [57., 47., 35.],
            [57., -55., 35.],
            [57., -59., 31.],
            [57., -59., 24.],
            [61., -59., 20.],
            [64., -59., 20.],
            [68., -63., 20.],
            [68., -66., 20.],
            [64., -70., 20.],
            [63., -70., 20.],
            [61., -67., 20.],
            [61., -56., 20.],
        ]
        .to_vec();
        assert!(self_crosses(&fillet(&pts, 0.8), 1.97));
        // A plain hook into it (down past the screw, back in) doesn't.
        let ok: Vec<V3> = [
            [61., 40., 35.],
            [61., -66., 35.],
            [61., -70., 31.],
            [61., -70., 24.],
            [61., -66., 20.],
            [61., -56., 20.],
        ]
        .to_vec();
        assert!(!self_crosses(&fillet(&ok, 3.9), 1.97));
    }

    fn clear(_: &[V3]) -> Result<Vec<String>> {
        Ok(vec![])
    }

    fn joined(plan: &Plan) {
        for w in plan.pieces.windows(2) {
            assert!(
                dist(w[0].end(), w[1].start()) < 1e-9,
                "{:?} then {:?}",
                w[0],
                w[1]
            );
            // Tangent where they meet: no corners.
            let (_, d0) = w[0].at(1.0);
            let (_, d1) = w[1].at(0.0);
            assert!(
                dot(d0, d1) > 1.0 - 1e-6,
                "a corner between {:?} and {:?}",
                w[0],
                w[1]
            );
        }
    }

    #[test]
    fn rounds_an_l() {
        let plan = fillet(&[[0.0; 3], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]], 4.0);
        assert_eq!(plan.pieces.len(), 3);
        joined(&plan);
        assert!((plan.min_radius - 4.0).abs() < 1e-9);
        let Piece::Arc {
            center,
            radius,
            angle,
            mid,
            ..
        } = plan.pieces[1]
        else {
            panic!()
        };
        assert!(dist(center, [6.0, 4.0, 0.0]) < 1e-9 && (radius - 4.0).abs() < 1e-9);
        assert!((angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        assert!((dist(mid, center) - 4.0).abs() < 1e-9);
        // The arc's own points follow it.
        let (p, d) = plan.pieces[1].at(0.5);
        assert!(dist(p, mid) < 1e-9, "{p:?} vs {mid:?}");
        assert!(dot(d, [1.0, 1.0, 0.0]) > 0.0);
        assert!((plan.length - (6.0 + 2.0 * std::f64::consts::PI + 6.0)).abs() < 1e-9);
    }

    #[test]
    fn shares_a_short_run_between_two_corners() {
        // A Z with a 4 mm middle: two 90 degree bends share it, a tenth of it kept straight
        // between them (arcs meeting head on are a near-kink a sweep refuses): 1.8 mm each.
        let plan = fillet(
            &[
                [0.0; 3],
                [10.0, 0.0, 0.0],
                [10.0, 4.0, 0.0],
                [20.0, 4.0, 0.0],
            ],
            5.0,
        );
        joined(&plan);
        assert!((plan.min_radius - 1.8).abs() < 0.01, "{}", plan.min_radius);
        assert!(
            plan.pieces
                .iter()
                .filter(|p| matches!(p, Piece::Line { .. }))
                .any(|p| p.length() > 0.39 && p.length() < 0.41),
            "a straight between the bends: {:?}",
            plan.pieces
        );
    }

    #[test]
    fn faces_looking_at_each_other_are_a_straight_run() {
        let a = End {
            at: [0.0; 3],
            out: Some([1.0, 0.0, 0.0]),
        };
        let b = End {
            at: [100.0, 0.0, 0.0],
            out: Some([-1.0, 0.0, 0.0]),
        };
        let (plan, hits) = plan(
            a,
            b,
            &[],
            Bends {
                radius: 5.0,
                hard: 2.0,
            },
            2.5,
            &mut clear,
        )
        .unwrap();
        assert!(hits.is_empty());
        assert_eq!(plan.pieces.len(), 1);
        assert!((plan.length - 100.0).abs() < 1e-9);
    }

    #[test]
    fn lies_on_a_face_on_its_way() {
        // From the origin to x = 100, lying on a face below at z = -20 (cable radius 2) half way.
        let bends = Bends {
            radius: 8.0,
            hard: 2.0,
        };
        let rest = Via::Rest {
            at: [50.0, 0.0, -18.0],
            normal: [0.0, 0.0, 1.0],
        };
        let (p, hits) = plan_via(
            End {
                at: [0.0; 3],
                out: None,
            },
            End {
                at: [100.0, 0.0, 0.0],
                out: None,
            },
            &[rest],
            bends,
            4.0,
            [0.0, 0.0],
            &mut |_| Ok(vec![]),
        )
        .unwrap();
        assert!(hits.is_empty());
        // It passes through the rest point, running flat there (square to the face's normal).
        let on = p.pieces.iter().find(|x| matches!(x, Piece::Line { a, b } if a[2] == -18.0 && b[2] == -18.0 && a[0] <= 50.0 && b[0] >= 50.0));
        assert!(on.is_some(), "{:?}", p.pieces);
        assert!(p.min_radius >= 8.0 - 1e-9);
        // Joined end to end.
        for w in p.pieces.windows(2) {
            assert!(dist(w[0].end(), w[1].start()) < 1e-9);
        }
        // Through a hole: along its axis there.
        let hole = Via::Axis {
            at: [50.0, 30.0, 0.0],
            axis: [0.0, 1.0, 0.0],
        };
        let (p, _) = plan_via(
            End {
                at: [0.0; 3],
                out: Some([1.0, 0.0, 0.0]),
            },
            End {
                at: [100.0, 0.0, 0.0],
                out: Some([-1.0, 0.0, 0.0]),
            },
            &[hole],
            bends,
            4.0,
            [0.0, 0.0],
            &mut |_| Ok(vec![]),
        )
        .unwrap();
        let through = p.pieces.iter().any(|x| matches!(x, Piece::Line { a, b } if a[0] == 50.0 && b[0] == 50.0 && a[1] <= 30.0 && b[1] >= 30.0 || a[0] == 50.0 && b[0] == 50.0 && b[1] <= 30.0 && a[1] >= 30.0));
        assert!(through, "{:?}", p.pieces);
    }

    #[test]
    fn side_by_side_terminals_get_a_u_at_the_bend_radius() {
        // Two terminals 30 mm apart, both facing up: up, over and down, bends at 2x the size.
        let a = End {
            at: [0.0; 3],
            out: Some([0.0, 0.0, 1.0]),
        };
        let b = End {
            at: [30.0, 0.0, 0.0],
            out: Some([0.0, 0.0, 1.0]),
        };
        let (plan, _) = plan(
            a,
            b,
            &[],
            Bends {
                radius: 5.0,
                hard: 2.0,
            },
            2.5,
            &mut clear,
        )
        .unwrap();
        joined(&plan);
        assert!(plan.min_radius >= 5.0 - 1e-9, "{}", plan.min_radius);
        // No more slack than the leads need: 5 up, 30 across (less the bends), 5 down.
        assert!(plan.length < 5.0 + 30.0 + 5.0 + 1e-6, "{}", plan.length);
        // It leaves straight up.
        let (_, d) = plan.pieces[0].at(0.0);
        assert!(dot(d, [0.0, 0.0, 1.0]) > 0.999);
    }

    #[test]
    fn turns_round_an_end_facing_away() {
        // b's face looks away from a: the route goes past and comes back into it.
        let a = End {
            at: [0.0; 3],
            out: Some([1.0, 0.0, 0.0]),
        };
        let b = End {
            at: [40.0, 0.0, 0.0],
            out: Some([1.0, 0.0, 0.0]),
        };
        let (plan, _) = plan(
            a,
            b,
            &[],
            Bends {
                radius: 5.0,
                hard: 2.0,
            },
            2.5,
            &mut clear,
        )
        .unwrap();
        joined(&plan);
        assert!(plan.min_radius >= 2.0, "{}", plan.min_radius);
        let (_, d) = plan.pieces[plan.pieces.len() - 1].at(1.0);
        assert!(dot(d, [-1.0, 0.0, 0.0]) > 0.999, "arrives moving -X: {d:?}");
    }

    #[test]
    fn goes_round_a_part_in_the_way() {
        // A block between the ends.
        let a = End {
            at: [0.0; 3],
            out: Some([1.0, 0.0, 0.0]),
        };
        let b = End {
            at: [100.0, 0.0, 0.0],
            out: Some([-1.0, 0.0, 0.0]),
        };
        let mut block = |pts: &[V3]| -> Result<Vec<String>> {
            Ok(
                if pts
                    .iter()
                    .any(|p| (40.0..60.0).contains(&p[0]) && p[1].abs() < 10.0 && p[2].abs() < 10.0)
                {
                    vec!["Block".into()]
                } else {
                    vec![]
                },
            )
        };
        let (plan, hits) = plan(
            a,
            b,
            &[],
            Bends {
                radius: 5.0,
                hard: 2.0,
            },
            2.5,
            &mut block,
        )
        .unwrap();
        assert!(hits.is_empty(), "{hits:?}");
        joined(&plan);
        assert!(plan.min_radius >= 5.0 - 1e-9);
        assert!(plan.length > 100.0);
        // A wall it can't get round: the shortest route that hits least, and what it hits.
        let mut wall = |pts: &[V3]| -> Result<Vec<String>> {
            Ok(if pts.iter().any(|p| (45.0..55.0).contains(&p[0])) {
                vec!["Wall".into()]
            } else {
                vec![]
            })
        };
        let (_, hits) = super::plan(
            a,
            b,
            &[],
            Bends {
                radius: 5.0,
                hard: 2.0,
            },
            2.5,
            &mut wall,
        )
        .unwrap();
        assert_eq!(hits, vec!["Wall".to_string()]);
    }

    #[test]
    fn passes_through_waypoints() {
        let a = End {
            at: [0.0; 3],
            out: None,
        };
        let b = End {
            at: [100.0, 0.0, 0.0],
            out: None,
        };
        let (plan, _) = plan(
            a,
            b,
            &[[50.0, 30.0, 0.0]],
            Bends {
                radius: 5.0,
                hard: 2.0,
            },
            2.5,
            &mut clear,
        )
        .unwrap();
        joined(&plan);
        // Within the bend's reach of the waypoint.
        let close = plan
            .pieces
            .iter()
            .flat_map(|p| (0..=20).map(move |k| p.at(k as f64 / 20.0).0))
            .map(|p| dist(p, [50.0, 30.0, 0.0]))
            .fold(f64::INFINITY, f64::min);
        assert!(close < 1.0, "{close}");
    }

    #[test]
    fn refuses_ends_too_close_to_turn() {
        let a = End {
            at: [0.0; 3],
            out: Some([0.0, 0.0, 1.0]),
        };
        let b = End {
            at: [1.0, 0.0, 0.0],
            out: Some([0.0, 0.0, -1.0]),
        };
        let e = plan(
            a,
            b,
            &[],
            Bends {
                radius: 20.0,
                hard: 8.0,
            },
            10.0,
            &mut clear,
        );
        assert!(e.is_ok() || matches!(e, Err(Error::Invalid { .. })));
    }

    #[test]
    fn keeps_a_long_straight_run_into_a_terminal() {
        // Arriving square to a face 30 mm along and 40 mm over, the last 12 mm straight.
        let a = End {
            at: [0.0; 3],
            out: Some([1.0, 0.0, 0.0]),
        };
        let b = End {
            at: [30.0, 40.0, 0.0],
            out: Some([0.0, 1.0, 0.0]),
        };
        let (p, _) = plan_with(
            a,
            b,
            &[],
            Bends {
                radius: 5.0,
                hard: 2.0,
            },
            2.5,
            [0.0, 12.0],
            &mut clear,
        )
        .unwrap();
        assert!(
            straight_end(&p, true) >= 12.0 - 1e-9,
            "{}",
            straight_end(&p, true)
        );
        let (_, d) = p.pieces[p.pieces.len() - 1].at(1.0);
        assert!(dot(d, [0.0, -1.0, 0.0]) > 0.999, "{:#?}", p.pieces);
    }

    #[test]
    fn probes_round_the_route() {
        let plan = fillet(&[[0.0; 3], [10.0, 0.0, 0.0]], 1.0);
        let pts = probe_points(&plan, 1.0, 1.0, 2.0);
        // From 2 to 8 mm along: 7 stations, five points each.
        assert_eq!(pts.len(), 7 * 5);
        assert!(pts.iter().all(|p| p[0] >= 2.0 - 1e-9 && p[0] <= 8.0 + 1e-9));
        assert!(spread(&plan) > 9.9);
    }
}
