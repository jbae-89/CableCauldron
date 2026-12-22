//! Routing out in the open: along the floor of the chassis (or a panel's backplate), as a tidy
//! project is wired. Out of the terminal and straight down to the floor, along it on square
//! tracks round the parts (never under one: not under a board on its standoffs either), beside
//! the wires already there where they go the same way, and up to the other terminal. Where it
//! has to cross another wire it goes straight over in one low hump.
//!
//! The tracks are the lines that matter: from the terminals, along the parts' sides, and beside
//! the wires already laid. The cheapest way along them is found, turns and crossings costing
//! most. Where the terminals don't share a floor, or there's no such way, the grid
//! ([`crate::grid`]) looks for one.

use crate::geom::{V3, add, dist, scale, sub, unit};
use crate::grid::{Space, Tip};
use crate::host::Result;
use crate::pathways::{Others, State, Wire, clear_of_parts, tidy};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

type V2 = [f64; 2];

// What a route costs, in millimeters of wire.
const TURN: f64 = 14.0;
const CROSS: f64 = 20.0;
/// Beside another wire going the same way, each millimeter costs this much of one.
const ALONG: f64 = 0.7;
/// Touching one it's bunched with.
const WITH: f64 = 0.15;
/// How high above the floor a part still counts as in the way (nothing runs under it).
const UNDER: f64 = 25.0;

/// An area on the floor.
#[derive(Debug, Clone, Copy)]
struct Rect {
    lo: V2,
    hi: V2,
}

impl Rect {
    fn has(&self, p: V2) -> bool {
        (0..2).all(|k| p[k] > self.lo[k] + 1e-6 && p[k] < self.hi[k] - 1e-6)
    }
    fn meets(&self, a: V2, b: V2) -> bool {
        (0..2).all(|k| a[k].max(b[k]) > self.lo[k] + 1e-6 && a[k].min(b[k]) < self.hi[k] - 1e-6)
    }
}

/// A way from a terminal down to the floor: its corners, the last on the floor, and which way
/// it goes on along the floor for nothing (another way is a turn).
#[derive(Debug, Clone)]
struct Down {
    pts: Vec<V3>,
    dir: usize,
}

const DIRS: [V2; 4] = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]];

fn xy(p: V3) -> V2 {
    [p[0], p[1]]
}

/// The parts as they truly are (an imported one is a box to the grid, away from the ends).
struct Exact<'a>(&'a mut dyn Space);

impl Space for Exact<'_> {
    fn inside(&mut self, points: &[V3]) -> Result<Vec<bool>> {
        self.0.inside_exact(points)
    }
    fn lanes(&self) -> Vec<(Vec<V3>, f64)> {
        self.0.lanes()
    }
    fn boxes(&self) -> Vec<(V3, V3)> {
        self.0.boxes()
    }
    fn known(&self) -> Option<(V3, V3)> {
        self.0.known()
    }
}

thread_local! {
    /// Each part's footprint found already this run, by its box and the floor.
    static FOOTPRINTS: std::cell::RefCell<HashMap<[i64; 7], Vec<Rect>>> = std::cell::RefCell::new(HashMap::new());
}

fn footprint(space: &mut dyn Space, b: &(V3, V3), floor: f64) -> Result<Vec<Rect>> {
    let key = [b.0[0], b.0[1], b.0[2], b.1[0], b.1[1], b.1[2], floor].map(|x| (x * 100.0).round() as i64);
    if let Some(f) = FOOTPRINTS.with(|f| f.borrow().get(&key).cloned()) {
        return Ok(f);
    }
    let f = stands(space, b, floor)?;
    FOOTPRINTS.with(|m| m.borrow_mut().insert(key, f.clone()));
    Ok(f)
}

/// Where the part in box `b` stands on the floor or over it (up to [`UNDER`]), as areas: its box
/// when it fills it, else what it takes of it, every few millimeters.
fn stands(space: &mut dyn Space, b: &(V3, V3), floor: f64) -> Result<Vec<Rect>> {
    let whole = Rect { lo: xy(b.0), hi: xy(b.1) };
    let size = [b.1[0] - b.0[0], b.1[1] - b.0[1]];
    let (z0, z1) = (b.0[2].max(floor) + 0.3, b.1[2].min(floor + UNDER) - 0.3);
    if size[0].min(size[1]) < 6.0 && size[0].max(size[1]) < 40.0 || z1 <= z0 {
        return Ok(vec![whole]);
    }
    let zs: Vec<f64> = {
        let n = ((z1 - z0) / 2.5).ceil().max(1.0) as usize;
        (0..=n).map(|i| z0 + (z1 - z0) * i as f64 / n as f64).collect()
    };
    let cells = |step: f64| [0, 1].map(|k| (size[k] / step).ceil().clamp(1.0, 60.0) as usize);
    let mut taken = |n: [usize; 2]| -> Result<Vec<bool>> {
        let mut ask = Vec::with_capacity(n[0] * n[1] * zs.len());
        for i in 0..n[0] {
            for j in 0..n[1] {
                let p = [b.0[0] + size[0] * (i as f64 + 0.5) / n[0] as f64, b.0[1] + size[1] * (j as f64 + 0.5) / n[1] as f64];
                ask.extend(zs.iter().map(|z| [p[0], p[1], *z]));
            }
        }
        Ok(space.inside(&ask)?.chunks(zs.len()).map(|c| c.iter().any(|x| *x)).collect())
    };
    // (A look over it first: a plain block is its box.)
    let look = cells((size[0].max(size[1]) / 7.0).max(2.0));
    if taken(look)?.iter().all(|x| *x) {
        return Ok(vec![whole]);
    }
    let n = cells(2.5);
    let t = taken(n)?;
    // (One that takes up most of its box: the box. What's left is a groove or a notch of it, not
    // a way for a wire.)
    if t.iter().filter(|x| **x).count() as f64 > 0.6 * t.len() as f64 {
        return Ok(vec![whole]);
    }
    let mut out: Vec<(usize, usize, usize, usize)> = Vec::new();
    for i in 0..n[0] {
        let mut j = 0;
        while j < n[1] {
            if !t[i * n[1] + j] {
                j += 1;
                continue;
            }
            let from = j;
            while j < n[1] && t[i * n[1] + j] {
                j += 1;
            }
            // (Joined to the same stretch of the row before.)
            match out.iter_mut().find(|r| r.1 == i && r.2 == from && r.3 == j) {
                Some(r) => r.1 = i + 1,
                None => out.push((i, i + 1, from, j)),
            }
        }
    }
    let at = |k: usize, i: usize| b.0[k] + size[k] * i as f64 / n[k] as f64;
    Ok(out.into_iter().map(|(i0, i1, j0, j1)| Rect { lo: [at(0, i0), at(1, j0)], hi: [at(0, i1), at(1, j1)] }).collect())
}

/// The top of what's straight below `p`, within `deep`.
fn below(space: &mut dyn Space, p: V3, deep: f64) -> Result<Option<f64>> {
    let n = (deep / 0.25) as usize;
    let pts: Vec<V3> = (1..=n).map(|i| [p[0], p[1], p[2] - 0.25 * i as f64]).collect();
    let ins = space.inside(&pts)?;
    Ok(ins.iter().position(|x| *x).map(|i| p[2] - 0.25 * (i as f64 + 0.5)))
}

/// The ways down from terminal `t` onto the floor at `z0` (its wire's height lying on it).
fn downs(t: Tip, z0: f64, wire: Wire, blocks: &[Rect], others: &Others, space: &mut dyn Space) -> Result<Vec<Down>> {
    let mut out = Vec::new();
    let mut failed: Option<crate::Error> = None;
    let lead = t.lead;
    let mut from = |lead_in: Vec<V3>, d: usize, least: f64| {
        let q = *lead_in.last().expect("first");
        // Straight on till it's clear of the parts below (the block it's in, its board's edge).
        let step = [DIRS[d][0], DIRS[d][1], 0.0];
        let mut l = least;
        // (Clear of the blocks but not of what's between it and the floor, standing on neither (a
        // board below its own, up on posts): on past that too, where there is a way past it.)
        let mut first: Option<f64> = None;
        while l < least + 30.0 {
            let p = add(q, scale(step, l));
            if !blocks.iter().any(|b| b.has(xy(p))) {
                if p[2] - z0 < 2.0 * wire.bend {
                    break;
                }
                match clear_of_parts(space, &[p, [p[0], p[1], z0]], wire.r + 0.5, 0.0) {
                    Ok(true) => break,
                    Ok(false) => first = first.or(Some(l)),
                    Err(e) => {
                        failed = Some(e);
                        return;
                    }
                }
            }
            l += 0.5;
        }
        if l >= least + 30.0 {
            match first {
                Some(f) => l = f,
                None => return,
            }
        }
        // (There, or a little further on, past the wires that already come down there.)
        for j in 0..6 {
            let p = add(q, scale(step, l + j as f64 * (2.0 * wire.r + 0.7)));
            if blocks.iter().any(|b| b.has(xy(p))) {
                break;
            }
            let drop = p[2] - z0;
            let mut pts = lead_in.clone();
            if drop < 0.05 {
                pts.push([p[0], p[1], z0]);
            } else if drop < 2.0 * wire.bend {
                // (Too little to turn down and out again: sloping down to it.)
                let e = add(p, scale(step, (2.5 * drop).max(2.0 * wire.bend)));
                pts.push(p);
                pts.push([e[0], e[1], z0]);
            } else {
                pts.push(p);
                pts.push([p[0], p[1], z0]);
            }
            // (Past its lead, where it's beside its neighbors.)
            let ok = pts.windows(2).enumerate().all(|(n, w)| {
                let len = dist(w[0], w[1]).max(1e-9);
                let from = if n == 0 { crate::geom::lerp(w[0], w[1], (lead.min(3.0 * wire.r) / len).min(1.0)) } else { w[0] };
                others.clear(from, w[1], wire.r, wire.gap)
            });
            if ok {
                out.push(Down { pts, dir: d });
            }
        }
    };
    match t.out {
        Some(o) if o[2].abs() < 0.1 => {
            if let Some(d) = (0..4).find(|d| o[0] * DIRS[*d][0] + o[1] * DIRS[*d][1] > 0.99) {
                from(vec![t.at], d, (t.lead + 0.6 * wire.bend).max(wire.bend));
            }
        }
        Some(o) if o[2] > 0.99 => {
            let up = add(t.at, scale(o, t.lead + wire.bend));
            for d in 0..4 {
                from(vec![t.at, up], d, wire.bend);
            }
        }
        _ => {}
    }
    match failed {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

/// One place on the tracks and the way it was come to by.
#[derive(PartialEq)]
struct Go {
    cost: f64,
    at: (usize, usize, usize),
}
impl Eq for Go {}
impl Ord for Go {
    fn cmp(&self, o: &Go) -> Ordering {
        o.cost.total_cmp(&self.cost)
    }
}
impl PartialOrd for Go {
    fn partial_cmp(&self, o: &Go) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// Another cable's run near the floor, seen from above.
#[derive(Debug, Clone, Copy)]
struct Run {
    a: V2,
    b: V2,
    z: [f64; 2],
    r: f64,
    of: usize,
    /// One it's bunched with: touching it is best of all.
    with: bool,
}

struct Floor<'a> {
    xs: Vec<f64>,
    ys: Vec<f64>,
    blocks: &'a [Rect],
    runs: &'a [Run],
    z0: f64,
    wire: Wire,
    /// Room kept either side of it, away from its ends (the first of a bunch: for the rest).
    room: f64,
    ends: [V2; 2],
    /// For each track (along x: by its y; along y: by its x), the runs and the parts by it.
    by: [Vec<(Vec<usize>, Vec<usize>)>; 2],
}

impl Floor<'_> {
    fn index(mut self) -> Self {
        for m in 0..2 {
            let tracks = if m == 0 { &self.xs } else { &self.ys };
            self.by[m] = tracks
                .iter()
                .map(|v| {
                    let runs = (0..self.runs.len()).filter(|i| {
                        let r = &self.runs[*i];
                        let near = self.wire.r + r.r + self.wire.gap + 1.6 + self.room;
                        r.a[m].min(r.b[m]) - near < *v && r.a[m].max(r.b[m]) + near > *v
                    });
                    let blocks = (0..self.blocks.len()).filter(|i| self.blocks[*i].lo[m] - self.room < *v && self.blocks[*i].hi[m] + self.room > *v);
                    (runs.collect(), blocks.collect())
                })
                .collect();
        }
        self
    }

    fn p(&self, i: usize, j: usize) -> V2 {
        [self.xs[i], self.ys[j]]
    }

    /// What the step from `a` to `b` costs; None when it can't be taken.
    fn step(&self, a: V2, b: V2, track: usize) -> Option<f64> {
        let len = (a[0] - b[0]).abs() + (a[1] - b[1]).abs();
        let k = if (a[0] - b[0]).abs() > (a[1] - b[1]).abs() { 0 } else { 1 };
        let m = 1 - k;
        let (runs, blocks) = &self.by[m][track];
        let c = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
        let by_end = self.ends.iter().any(|e| (e[0] - c[0]).hypot(e[1] - c[1]) < 25.0 + self.room);
        let room = if by_end { 0.0 } else { self.room };
        let wide = |r: &Rect| Rect { lo: r.lo.map(|x| x - room), hi: r.hi.map(|x| x + room) };
        if blocks.iter().any(|i| wide(&self.blocks[*i]).meets(a, b)) {
            return None;
        }
        let (lo, hi) = (a[k].min(b[k]), a[k].max(b[k]));
        let mut crossed: Vec<usize> = Vec::new();
        let mut beside: f64 = 1.0;
        for r in runs.iter().map(|i| &self.runs[*i]) {
            let tight = self.wire.r + r.r + self.wire.gap;
            let need = tight + room;
            let (rl, rh) = (r.a[k].min(r.b[k]), r.a[k].max(r.b[k]));
            if rl > hi + need || rh < lo - need {
                continue;
            }
            let (ml, mh) = (r.a[m].min(r.b[m]), r.a[m].max(r.b[m]));
            let level = r.z[0].min(r.z[1]) - self.z0 < tight && self.z0 - r.z[0].max(r.z[1]) < tight;
            let along = (r.a[m] - r.b[m]).abs() < 0.5 * (r.a[k] - r.b[k]).abs() || rh - rl < 1e-3 && mh - ml < 1e-3;
            let off = if a[m] < ml { ml - a[m] } else if a[m] > mh { a[m] - mh } else { 0.0 };
            if along {
                // One going the same way (or straight up): not on it; beside it is good.
                if level && off < need - 0.05 {
                    return None;
                }
                let near = if r.with { 0.3 } else { 1.5 };
                if off < need + near && rh.min(hi) - rl.max(lo) > 0.5 * (hi - lo) {
                    beside = beside.min(if r.with { WITH } else { ALONG });
                }
            } else if off <= 1e-9 && rl <= hi && rh >= lo && a[m] >= ml && a[m] <= mh && !crossed.contains(&r.of) {
                // (Its crossing lies in this step, not at its start, counted by the one before.)
                let t = if (r.b[m] - r.a[m]).abs() < 1e-9 { 0.0 } else { (a[m] - r.a[m]) / (r.b[m] - r.a[m]) };
                let x = r.a[k] + t * (r.b[k] - r.a[k]);
                if x > lo && x <= hi {
                    crossed.push(r.of);
                }
            }
        }
        Some(len * beside + CROSS * crossed.len() as f64)
    }

    /// The cheapest way from one of `from` to one of `to`: its corners.
    fn way(&self, from: &[(usize, usize, usize, f64)], to: &[(usize, usize, usize, f64)]) -> Option<(f64, usize, usize, Vec<V2>)> {
        let (nx, ny) = (self.xs.len(), self.ys.len());
        let id = |s: (usize, usize, usize)| (s.0 * ny + s.1) * 4 + s.2;
        let mut best = vec![f64::INFINITY; nx * ny * 4];
        let mut back = vec![usize::MAX; nx * ny * 4];
        let mut heap = BinaryHeap::new();
        let mut memo: HashMap<(usize, usize, bool), Option<f64>> = HashMap::new();
        for (i, j, d, c) in from {
            let s = (*i, *j, *d);
            // (Not on the tracks: there may be none at all.)
            if c.is_finite() && *c < best[id(s)] {
                best[id(s)] = *c;
                heap.push(Go { cost: *c, at: s });
            }
        }
        let mut end: Option<(f64, usize, (usize, usize, usize))> = None;
        while let Some(Go { cost, at }) = heap.pop() {
            if cost > best[id(at)] {
                continue;
            }
            if end.as_ref().is_some_and(|e| e.0 <= cost) {
                break;
            }
            for (n, (i, j, d, c)) in to.iter().enumerate() {
                if c.is_finite() && (at.0, at.1) == (*i, *j) {
                    // (It comes up into its terminal against the way that one goes out.)
                    let turn = match (at.2, *d) {
                        (x, y) if x ^ 1 == y => 0.0,
                        (x, y) if x == y => 4.0 * TURN,
                        _ => TURN,
                    };
                    let total = cost + turn + c;
                    if end.as_ref().is_none_or(|e| total < e.0) {
                        end = Some((total, n, at));
                    }
                }
            }
            for d in 0..4 {
                if d == at.2 ^ 1 {
                    continue;
                }
                let (i, j) = (at.0, at.1);
                let next = match d {
                    0 if i + 1 < nx => (i + 1, j),
                    1 if i > 0 => (i - 1, j),
                    2 if j + 1 < ny => (i, j + 1),
                    3 if j > 0 => (i, j - 1),
                    _ => continue,
                };
                let edge = (i.min(next.0), j.min(next.1), d < 2);
                let c = *memo.entry(edge).or_insert_with(|| {
                    let a = self.p(edge.0, edge.1);
                    let b = if edge.2 { self.p(edge.0 + 1, edge.1) } else { self.p(edge.0, edge.1 + 1) };
                    self.step(a, b, if edge.2 { edge.1 } else { edge.0 })
                });
                let Some(c) = c else { continue };
                let total = cost + c + if d == at.2 { 0.0 } else { TURN };
                let s = (next.0, next.1, d);
                if total < best[id(s)] {
                    best[id(s)] = total;
                    back[id(s)] = id(at);
                    heap.push(Go { cost: total, at: s });
                }
            }
        }
        let (cost, n, at) = end?;
        let mut pts = vec![self.p(at.0, at.1)];
        let mut x = id(at);
        while back[x] != usize::MAX {
            x = back[x];
            let q = self.p(x / 4 / ny, x / 4 % ny);
            if q != *pts.last().expect("pts") {
                pts.push(q);
            }
        }
        pts.reverse();
        // (Its corners only: it was put together a track at a time.)
        let mut i = 1;
        while i + 1 < pts.len() {
            let straight = (0..2).any(|k| (pts[i - 1][k] - pts[i][k]).abs() < 1e-9 && (pts[i][k] - pts[i + 1][k]).abs() < 1e-9);
            if straight {
                pts.remove(i);
            } else {
                i += 1;
            }
        }
        let first = pts[0];
        let f = from.iter().position(|(i, j, _, _)| self.p(*i, *j) == first)?;
        Some((cost, f, n, pts))
    }
}

/// The way along the floor with its humps: over each wire it crosses that lies in its way. Close
/// to a corner it stays up round it, rather than dip between the two.
fn humps(pts: &[V2], runs: &[Run], z0: f64, wire: Wire) -> Vec<V3> {
    let n = pts.len();
    let slope = |z: f64| 2.2 * (z - z0);
    let legs: Vec<(V2, f64)> = pts
        .windows(2)
        .map(|w| {
            let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]).max(1e-9);
            ([(w[1][0] - w[0][0]) / len, (w[1][1] - w[0][1]) / len], len)
        })
        .collect();
    // On each leg: from where to where it's up, and how high.
    let mut ups: Vec<Vec<(f64, f64, f64)>> = legs
        .iter()
        .zip(pts)
        .map(|((d, len), a)| {
            let mut over = Vec::new();
            for r in runs {
                let e = [r.b[0] - r.a[0], r.b[1] - r.a[1]];
                let den = d[0] * e[1] - d[1] * e[0];
                if den.abs() < 1e-9 {
                    continue;
                }
                let q = [r.a[0] - a[0], r.a[1] - a[1]];
                let (s, t) = ((q[0] * e[1] - q[1] * e[0]) / den, (q[0] * d[1] - q[1] * d[0]) / den);
                if !(-1e-9..=1.0 + 1e-9).contains(&t) || s < 0.0 || s > *len {
                    continue;
                }
                let z = r.z[0] + t * (r.z[1] - r.z[0]);
                let need = wire.r + r.r + wire.gap;
                if (z - z0).abs() < need {
                    over.push((s - r.r - 0.5, s + r.r + 0.5, z + need));
                }
            }
            over
        })
        .collect();
    let mut corner = vec![z0; n];
    for _ in 0..n.max(3) {
        for (k, (_, len)) in legs.iter().enumerate() {
            // (Its corners' heights, as humps at its ends.)
            let mut over = std::mem::take(&mut ups[k]);
            for (s, z) in [(0.0, corner[k]), (*len, corner[k + 1])] {
                if z > z0 + 0.05 {
                    over.push((s, s, z));
                }
            }
            over.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut joined: Vec<(f64, f64, f64)> = Vec::new();
            for o in over {
                match joined.last_mut() {
                    // (Close ones in one.)
                    Some(l) if o.0 - l.1 < slope(o.2) + slope(l.2) + 2.0 * wire.bend => {
                        l.1 = l.1.max(o.1);
                        l.2 = l.2.max(o.2);
                    }
                    _ => joined.push(o),
                }
            }
            for l in &mut joined {
                if l.0 < slope(l.2) + 2.2 * wire.bend {
                    l.0 = 0.0;
                    corner[k] = corner[k].max(l.2);
                }
                if *len - l.1 < slope(l.2) + 2.2 * wire.bend {
                    l.1 = *len;
                    corner[k + 1] = corner[k + 1].max(l.2);
                }
            }
            ups[k] = joined;
        }
    }
    let mut out: Vec<V3> = vec![[pts[0][0], pts[0][1], corner[0]]];
    for (k, (d, len)) in legs.iter().enumerate() {
        let a = pts[k];
        for (s0, s1, z) in &ups[k] {
            let mut at = |s: f64, z: f64| {
                let s = s.clamp(0.0, *len);
                out.push([a[0] + d[0] * s, a[1] + d[1] * s, z]);
            };
            if *s0 > 0.0 {
                at(s0 - slope(*z), z0);
                at(*s0, *z);
            }
            if s1 < len {
                at(*s1, *z);
                at(s1 + slope(*z), z0);
            }
        }
        out.push([pts[k + 1][0], pts[k + 1][1], corner[k + 1]]);
    }
    out
}

thread_local! {
    /// Room to keep either side of the next route (the first of a bunch: for the others).
    pub static ROOM: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
    /// How far off the floor to lie (a bunch: room under it for a cable tie's strap).
    pub static LIFT: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
    /// Looks along the floor left for this wire.
    pub static TRIES: std::cell::Cell<usize> = const { std::cell::Cell::new(60) };
}

/// The routes along the floor from `a` to `b`, best first.
pub(crate) fn plan(a: Tip, b: Tip, wire: Wire, others: &Others, space: &mut dyn Space, why: &mut String) -> Result<Vec<State>> {
    let space: &mut dyn Space = &mut Exact(space);
    // (Where the floor's full, on top of what lies there.)
    for level in 0..3 {
        let mut quiet = String::new();
        let lift = LIFT.with(|l| l.get()) + level as f64 * (2.0 * wire.r + 0.5);
        let found = plan_at(a, b, wire, lift, others, space, &mut quiet)?;
        if level == 0 || !found.is_empty() {
            why.push_str(&quiet);
        }
        if !found.is_empty() || others.segs.is_empty() {
            return Ok(found);
        }
    }
    Ok(Vec::new())
}

/// [`plan`], lying `lift` above the floor.
fn plan_at(a: Tip, b: Tip, wire: Wire, lift: f64, others: &Others, space: &mut dyn Space, why: &mut String) -> Result<Vec<State>> {
    let tip = |t: &Tip| t.out.map_or(t.at, |o| add(t.at, scale(o, t.lead)));
    let (ta, tb) = (tip(&a), tip(&b));
    let boxes = space.boxes();
    // The parts that stand round both ends (the chassis itself) aren't in the way as a box.
    let holds = |b: &(V3, V3), p: V3| (0..2).all(|k| p[k] > b.0[k] && p[k] < b.1[k]);
    let around = |b: &(V3, V3)| holds(b, ta) && holds(b, tb) && b.0[2] < ta[2].min(tb[2]);
    let Some(base) = boxes.iter().copied().filter(around).max_by(|x, y| {
        let area = |b: &(V3, V3)| (b.1[0] - b.0[0]) * (b.1[1] - b.0[1]);
        area(x).total_cmp(&area(y))
    }) else {
        why.push_str("no floor under both ends");
        return Ok(Vec::new());
    };
    // The floor: the lowest top there is under a way out of both ends (not one's own board, nor
    // what's beyond the edge of the plate they're on).
    let mut floors: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    for (i, (t, p)) in [(&a, ta), (&b, tb)].into_iter().enumerate() {
        let out = t.out.unwrap_or([0.0; 3]);
        for l in [0.5, 4.0, 10.0, 20.0, 30.0] {
            let dirs: Vec<V3> = if out[2].abs() < 0.1 { vec![out] } else { DIRS.iter().map(|d| [d[0], d[1], 0.0]).collect() };
            for d in dirs {
                if let Some(z) = below(space, add(p, scale(d, l)), 120.0)? {
                    floors[i].push(z);
                }
            }
        }
    }
    let Some(floor) = floors[0].iter().copied().filter(|z| floors[1].iter().any(|y| (z - y).abs() < 0.6)).reduce(f64::min) else {
        why.push_str("no floor that both its ends stand on");
        return Ok(Vec::new());
    };
    // (As far as the plate goes whose top it is: past its edge there's nothing to lie on.)
    let area = |b: &(V3, V3)| (b.1[0] - b.0[0]) * (b.1[1] - b.0[1]);
    let base = boxes
        .iter()
        .copied()
        .filter(|b| around(b) && (b.1[2] - floor).abs() < 0.6)
        .max_by(|x, y| area(x).total_cmp(&area(y)))
        .unwrap_or(base);
    let z0 = floor + wire.r + 0.3 + lift;
    let off = wire.r + 1.0;
    // (Where each part really stands, as far up as counts: many are nothing like their box.)
    let mut blocks: Vec<Rect> = Vec::new();
    for b in boxes.iter().filter(|b| !around(b) && b.1[2] > floor + 0.6 && b.0[2] < floor + UNDER) {
        for r in footprint(space, b, floor)? {
            blocks.push(Rect { lo: r.lo.map(|x| x - off), hi: r.hi.map(|x| x + off) });
        }
    }
    let (da, db) = (downs(a, z0, wire, &blocks, others, space)?, downs(b, z0, wire, &blocks, others, space)?);
    if da.is_empty() || db.is_empty() {
        why.push_str(&format!("no way down to the floor from {}", if da.is_empty() { "A" } else { "B" }));
        return Ok(Vec::new());
    }
    let runs: Vec<Run> = others
        .segs
        .iter()
        .filter(|s| s.a[2].min(s.b[2]) < floor + UNDER)
        .map(|s| Run { a: xy(s.a), b: xy(s.b), z: [s.a[2], s.b[2]], r: s.r, of: s.of, with: wire.with && others.with.contains(&s.of) })
        .collect();
    // The tracks.
    let mut lines: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    for d in da.iter().chain(&db) {
        let p = *d.pts.last().expect("down");
        let on = DIRS[d.dir];
        for k in 0..2 {
            lines[k].push(p[k]);
            // (And a little further out: past the wires coming down beside it.)
            for j in 1..=4 {
                lines[k].push(p[k] + on[k] * j as f64 * (2.0 * wire.r + 0.6));
            }
        }
    }
    let room = ROOM.with(|r| r.get());
    // (And never past where the parts are known: what looks empty there needn't be.)
    let known = space.known();
    let reach = |k: usize| {
        let (lo, hi) = (ta[k].min(tb[k]) - 120.0, ta[k].max(tb[k]) + 120.0);
        known.map_or((lo, hi), |(l, h)| (lo.max(l[k] + off), hi.min(h[k] - off)))
    };
    for b in &blocks {
        for k in 0..2 {
            lines[k].extend([b.lo[k] - 0.01, b.hi[k] + 0.01, b.lo[k] - 3.0 - room, b.hi[k] + 3.0 + room]);
        }
    }
    // (Those right beside a wire it's bunched with: kept however many there are.)
    let mut beside: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    for r in &runs {
        for k in 0..2 {
            let m = 1 - k;
            // (One it's bunched with: straight near enough, its corners are off by a few
            // hundredths, see `Others`.)
            if (r.a[k] - r.b[k]).abs() < if r.with { 0.15 } else { 1e-3 } && (r.a[m] - r.b[m]).abs() > 4.0 {
                let need = wire.r + r.r + wire.gap + if r.with { 0.02 } else { 0.15 };
                let by = [r.a[k].min(r.b[k]) - need, r.a[k].max(r.b[k]) + need];
                lines[k].extend(by);
                if r.with {
                    beside[k].extend(by);
                }
                if room > 0.0 {
                    lines[k].extend([by[0] - room, by[1] + room]);
                }
            }
        }
    }
    for k in 0..2 {
        let (lo, hi) = reach(k);
        lines[k].retain(|v| *v > lo && *v < hi && *v > base.0[k] + 1.0 + wire.r && *v < base.1[k] - 1.0 - wire.r);
        lines[k].sort_by(f64::total_cmp);
        lines[k].dedup_by(|x, y| (*x - *y).abs() < 0.02);
        // (Too many, by a part of many corners: those too near the last to matter, but for the
        // ones its ends and the other wires need.)
        if lines[k].len() > 300 {
            let need: Vec<f64> = da.iter().chain(&db).map(|d| d.pts[d.pts.len() - 1][k]).chain(beside[k].iter().copied()).collect();
            let mut last = f64::NEG_INFINITY;
            lines[k].retain(|v| {
                let keep = *v - last > 1.2 || need.iter().any(|n| (n - v).abs() < 0.03);
                if keep {
                    last = *v;
                }
                keep
            });
        }
    }
    let [mut xs, mut ys] = lines;
    let index = |v: &[f64], x: f64| (0..v.len()).min_by(|i, j| (v[*i] - x).abs().total_cmp(&(v[*j] - x).abs())).filter(|i| (v[*i] - x).abs() < 0.03);
    let mut blocks = blocks;
    let mut misses = 0;
    let mut found: Vec<State> = Vec::new();
    for _ in 0..40 {
        // (So many looks in all for one wire: then it's the grid's.)
        if TRIES.with(|t| t.replace(t.get().saturating_sub(1))) == 0 {
            why.push_str("looked long enough; ");
            break;
        }
        let f = Floor { xs: xs.clone(), ys: ys.clone(), blocks: &blocks, runs: &runs, z0, wire, room, ends: [xy(ta), xy(tb)], by: Default::default() }.index();
        let ends = |ds: &[Down]| -> Vec<(usize, usize, usize, f64)> {
            ds.iter()
                .map(|d| {
                    let p = d.pts.last().expect("down");
                    let mut len: f64 = d.pts.windows(2).map(|w| dist(w[0], w[1])).sum();
                    // (Hung out over the floor further than it need be; and what it passes over.)
                    len += dist(d.pts[0], d.pts[d.pts.len() - 2]);
                    let mut over = Vec::new();
                    d.pts.windows(2).for_each(|w| others.crossed(w[0], w[1], &mut over));
                    len += CROSS * over.len() as f64;
                    // (An end not on the tracks can't be started from.)
                    match (index(&f.xs, p[0]), index(&f.ys, p[1])) {
                        (Some(i), Some(j)) => (i, j, d.dir, len),
                        _ => (0, 0, 0, f64::INFINITY),
                    }
                })
                .collect()
        };
        let Some((cost, ia, ib, pts)) = f.way(&ends(&da), &ends(&db)) else { break };
        // A jog too short to bend round, between two tracks all but the same: one of the two
        // dropped (not one an end comes down on), and looked for again.
        let short = pts.windows(2).find_map(|w| {
            let k = if (w[0][0] - w[1][0]).abs() > (w[0][1] - w[1][1]).abs() { 0 } else { 1 };
            if (w[0][k] - w[1][k]).abs() >= 1.6 * wire.bend {
                return None;
            }
            let used = |v: f64| [&da[ia], &db[ib]].iter().any(|d| (d.pts[d.pts.len() - 1][k] - v).abs() < 0.03);
            [w[0][k], w[1][k]].into_iter().find(|v| !used(*v)).map(|v| (k, v))
        });
        if let Some((k, v)) = short {
            let l = if k == 0 { &mut xs } else { &mut ys };
            l.retain(|x| (x - v).abs() > 1e-9);
            continue;
        }
        let mut route = da[ia].pts.clone();
        route.pop();
        route.extend(humps(&pts, &runs, z0, wire));
        route.extend(db[ib].pts.iter().rev().skip(1));
        let route = tidy(route);
        // Checked as it will lie: clear of the parts and the other wires; where it isn't, kept
        // off that place and looked for again.
        let mut bad: Option<V3> = None;
        let mut what = "a part";
        let n = route.len();
        for (i, w) in route.windows(2).enumerate() {
            let near_end = i == 0 || i + 2 == n;
            if !near_end && !others.clear(w[0], w[1], wire.r, 0.5 * wire.gap) {
                what = "a wire";
                bad = Some(crate::geom::lerp(w[0], w[1], 0.5));
                // (Where along it.)
                let m = dist(w[0], w[1]).ceil().max(1.0) as usize;
                for j in 0..m {
                    let (p, q) = (crate::geom::lerp(w[0], w[1], j as f64 / m as f64), crate::geom::lerp(w[0], w[1], (j + 1) as f64 / m as f64));
                    if !others.clear(p, q, wire.r, 0.5 * wire.gap) {
                        bad = Some(p);
                        break;
                    }
                }
                break;
            }
            let skip = if i == 0 { a.lead + wire.r } else { 0.0 };
            let seg = if i + 2 == n { [w[1], w[0]] } else { [w[0], w[1]] };
            let skip = if i + 2 == n { b.lead + wire.r } else { skip };
            if !clear_of_parts(space, &seg, wire.r, skip)? {
                let m = dist(w[0], w[1]).ceil().max(1.0) as usize;
                let u = unit(sub(seg[1], seg[0])).unwrap_or([0.0; 3]);
                bad = Some(seg[0]);
                for j in 0..m {
                    if j as f64 >= skip && !clear_of_parts(space, &[add(seg[0], scale(u, j as f64)), add(seg[0], scale(u, j as f64 + 1.0))], wire.r, 0.0)? {
                        bad = Some(add(seg[0], scale(u, j as f64)));
                        break;
                    }
                }
                break;
            }
        }
        match bad {
            None => {
                let mut s = State::new(route.clone(), cost);
                for w in route.windows(2) {
                    others.crossed(w[0], w[1], &mut s.crossed);
                }
                found.push(s);
                break;
            }
            Some(p) => {
                misses += 1;
                if misses > 10 {
                    break;
                }
                why.push_str(&format!("meets {what} at {:?}; ", p.map(|x| x.round())));
                let d = wire.r + 1.5;
                blocks.push(Rect { lo: [p[0] - d, p[1] - d], hi: [p[0] + d, p[1] + d] });
            }
        }
    }
    if found.is_empty() && misses == 0 {
        why.push_str(&format!("no way from {:?} to {:?}, {} parts by; ", da.iter().map(|d| d.pts[d.pts.len() - 1].map(|x| x.round())).take(2).collect::<Vec<_>>(), db.iter().map(|d| d.pts[d.pts.len() - 1].map(|x| x.round())).take(2).collect::<Vec<_>>(), blocks.len()));
    }
    why.push_str(&format!("{} route(s) along the floor", found.len()));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tray {
        parts: Vec<(V3, V3)>,
        known: Option<(V3, V3)>,
    }
    impl Space for Tray {
        fn known(&self) -> Option<(V3, V3)> {
            self.known
        }
        fn inside(&mut self, points: &[V3]) -> Result<Vec<bool>> {
            Ok(points
                .iter()
                .map(|p| {
                    // A tray 300 x 200, its floor 3 mm, open above; and the parts.
                    (p[2] < 3.0 && p[2] > 0.0 && p[0] > 0.0 && p[0] < 300.0 && p[1] > 0.0 && p[1] < 200.0)
                        || self.parts.iter().any(|b| (0..3).all(|k| p[k] > b.0[k] && p[k] < b.1[k]))
                })
                .collect())
        }
        fn lanes(&self) -> Vec<(Vec<V3>, f64)> {
            vec![]
        }
        fn boxes(&self) -> Vec<(V3, V3)> {
            let mut b = vec![([0.0, 0.0, 0.0], [300.0, 200.0, 60.0])];
            b.extend(self.parts.iter().copied());
            b
        }
    }

    const WIRE: Wire = Wire { r: 0.8, bend: 2.5, gap: 0.2, with: false };

    fn go(t: &mut Tray, a: V3, da: V3, b: V3, db: V3, laid: &[(String, Vec<V3>, f64)]) -> State {
        let mut why = String::new();
        let tip = |at, out| Tip { at, out: Some(out), lead: 5.0 };
        let r = plan(tip(a, da), tip(b, db), WIRE, &Others::new(laid, &[]), t, &mut why).unwrap();
        r.first().cloned().unwrap_or_else(|| panic!("{why}"))
    }

    #[test]
    fn not_under_a_board_and_never_through_a_part() {
        // A board on standoffs right between the two.
        let board = ([100.0, 20.0, 12.0], [200.0, 180.0, 14.0]);
        let mut t = Tray { parts: vec![board], known: None };
        let s = go(&mut t, [20.0, 100.0, 20.0], [1.0, 0.0, 0.0], [280.0, 100.0, 20.0], [-1.0, 0.0, 0.0], &[]);
        assert!(s.pts.iter().all(|p| !(p[0] > 99.0 && p[0] < 201.0 && p[1] > 19.0 && p[1] < 181.0)), "{:?}", s.pts);
    }

    #[test]
    fn two_rows_wired_across_nest_without_crossing() {
        let mut t = Tray { parts: vec![], known: None };
        let mut laid: Vec<(String, Vec<V3>, f64)> = Vec::new();
        for i in 0..6 {
            let y = i as f64 * 5.0;
            let s = go(&mut t, [20.0, 40.0 + y, 20.0], [1.0, 0.0, 0.0], [200.0 - y, 180.0, 16.0], [0.0, -1.0, 0.0], &laid);
            assert!(s.crossed.is_empty(), "wire {i}: {:?} over {laid:?}", s.pts);
            laid.push((format!("N{i}"), s.pts, 0.8));
        }
    }

    #[test]
    fn a_crossing_is_one_low_hump() {
        let mut t = Tray { parts: vec![], known: None };
        let laid = vec![("N0".to_string(), vec![[150.0, 1.5, 4.1], [150.0, 198.0, 4.1]], 0.8)];
        let s = go(&mut t, [20.0, 100.0, 20.0], [1.0, 0.0, 0.0], [280.0, 100.0, 20.0], [-1.0, 0.0, 0.0], &laid);
        assert_eq!(s.crossed.len(), 1);
        // Straight across, seen from above, and up no more than it needs.
        assert!(s.pts.iter().all(|p| (p[1] - 100.0).abs() < 1e-6), "{:?}", s.pts);
        let top = s.pts.iter().filter(|p| p[0] > 40.0 && p[0] < 260.0).map(|p| p[2]).fold(0.0, f64::max);
        assert!(top < 6.5, "{top}");
    }

    #[test]
    fn a_bunched_wire_lies_beside_a_run_whose_ends_are_a_little_off() {
        // (As `Others` has a route: a run's corner may lie a few hundredths into its bend.)
        let mut t = Tray { parts: vec![], known: None };
        let laid = vec![("N0".to_string(), vec![[40.0, 100.0, 4.1], [260.0, 100.05, 4.1]], 0.8)];
        let mut others = Others::new(&laid, &[]);
        others.with = vec![0];
        let tip = |at, out| Tip { at, out: Some(out), lead: 5.0 };
        let (a, b) = (tip([20.0, 60.0, 20.0], [1.0, 0.0, 0.0]), tip([280.0, 60.0, 20.0], [-1.0, 0.0, 0.0]));
        let mut why = String::new();
        let r = plan(a, b, Wire { with: true, ..WIRE }, &others, &mut t, &mut why).unwrap();
        let beside = r[0].pts.windows(2).any(|w| (w[0][0] - w[1][0]).abs() > 100.0 && (w[0][1] - 100.0).abs() < 2.0);
        assert!(beside, "{:?}", r[0].pts);
    }

    #[test]
    fn it_never_goes_where_the_parts_arent_known() {
        // A wall between the two, the way round one end of it past what was looked at.
        let wall = ([145.0, 40.0, 3.0], [155.0, 150.0, 40.0]);
        let mut t = Tray { parts: vec![wall], known: None };
        let (a, b) = ([20.0, 70.0, 20.0], [280.0, 70.0, 20.0]);
        let (e, w) = ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]);
        let s = go(&mut t, a, e, b, w, &[]);
        assert!(s.pts.iter().any(|p| p[1] < 40.0), "{:?}", s.pts);
        t.known = Some(([-50.0, 50.0, -10.0], [350.0, 250.0, 60.0]));
        let s = go(&mut t, a, e, b, w, &[]);
        assert!(s.pts.iter().all(|p| p[1] > 50.0), "{:?}", s.pts);
    }

    #[test]
    fn an_end_past_where_the_parts_are_known_has_no_way() {
        let mut t = Tray { parts: vec![], known: Some(([-50.0, -50.0, -10.0], [100.0, 250.0, 60.0])) };
        let tip = |at, out| Tip { at, out: Some(out), lead: 5.0 };
        let mut why = String::new();
        // (One end past it; and both, no tracks left at all.)
        for a in [[20.0, 70.0, 20.0], [240.0, 70.0, 20.0]] {
            let b = tip([280.0, 70.0, 20.0], [-1.0, 0.0, 0.0]);
            let r = plan(tip(a, [1.0, 0.0, 0.0]), b, WIRE, &Others::new(&[], &[]), &mut t, &mut why).unwrap();
            assert!(r.is_empty(), "{:?}", r[0].pts);
        }
    }
}
