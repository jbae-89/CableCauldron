//! Routing along the panel's pathways, as panels are wired: out of the terminal into the duct
//! beside it, along the ducts (and the risers that join them) to the duct beside the other
//! terminal, and out to it.
//!
//! The route is built, not searched for on a grid, because it has a known right shape (see
//! docs/ROUTING.md, from photos of good panels):
//!
//! - **The way in.** Straight out of the terminal, one soft S over to the nearest opening in the
//!   duct's wall, and square through it. The openings are measured on the duct itself (a slot,
//!   a gap, or over its top), so nothing is assumed about how its fingers are spaced.
//! - **Lanes.** In a duct a wire takes a lane: how far across, and how high. The ways in and the
//!   lanes are chosen together, against the other wires as they lie: crossing another wire (seen
//!   from above) costs most, then height, then length. A short run keeps by the wall it leaves
//!   by and a long one further in, so wires laid later nest with it.
//! - **Junctions.** From one duct into the next at the lane's height where the walls are open
//!   there, else by the lowest opening above it.
//!
//! Where that finds no way, the grid ([`crate::grid`]) looks for one.

use crate::geom::{V3, add, dist, dot, lerp, norm, scale, sub, unit};
use crate::grid::{Costs, Space, Tip};
use crate::host::Result;

/// One duct (or cable tray): its box, the axis it runs along (`k`, 0 x or 1 y), the one across
/// it (`m`), the top of its floor and how far either side of its middle a wire may lie.
#[derive(Debug, Clone, Copy)]
pub struct Channel {
    pub lo: V3,
    pub hi: V3,
    pub k: usize,
    pub m: usize,
    pub floor: f64,
    pub mid: f64,
    pub half: f64,
}

impl Channel {
    /// The point `along` it, `off` from its middle across it, at height `z`.
    pub fn at(&self, along: f64, off: f64, z: f64) -> V3 {
        let mut p = [0.0; 3];
        p[self.k] = along;
        p[self.m] = self.mid + off;
        p[2] = z;
        p
    }
    fn along_range(&self) -> (f64, f64) {
        (self.lo[self.k] + 6.0, self.hi[self.k] - 6.0)
    }
    /// How far `p` is from it, on the panel (x, y).
    pub fn xy_dist(&self, p: V3) -> f64 {
        let d: Vec<f64> = (0..2)
            .map(|k| (self.lo[k] - p[k]).max(p[k] - self.hi[k]).max(0.0))
            .collect();
        d[0].hypot(d[1])
    }
}

/// The channels of `space`, each measured: its floor's top (probed up its middle) and the room
/// between its walls.
pub fn channels(space: &mut dyn Space) -> Result<Vec<Channel>> {
    let mut out = Vec::new();
    for (lo, hi) in space.channels() {
        let k = if hi[0] - lo[0] >= hi[1] - lo[1] { 0 } else { 1 };
        let m = 1 - k;
        let mid = 0.5 * (lo[m] + hi[m]);
        let mut pts = Vec::new();
        for f in [0.3, 0.5, 0.7] {
            for st in 0..60 {
                let mut p = [0.0; 3];
                p[k] = lo[k] + f * (hi[k] - lo[k]);
                p[m] = mid;
                p[2] = lo[2] + 0.2 * st as f64;
                pts.push(p);
            }
        }
        let ins = space.inside(&pts)?;
        let mut floor = lo[2];
        for q in 0..3 {
            let col = &ins[q * 60..(q + 1) * 60];
            if let Some(first) = col.iter().position(|x| *x) {
                let run = col[first..].iter().position(|x| !*x).unwrap_or(60 - first);
                floor = floor.max(lo[2] + 0.2 * (first + run) as f64);
            }
        }
        // (Its walls: a few millimeters each side.)
        let half = 0.5 * (hi[m] - lo[m]) - 4.0;
        if half > 1.0 {
            out.push(Channel {
                lo,
                hi,
                k,
                m,
                floor,
                mid,
                half,
            });
        }
    }
    Ok(out)
}

/// A place on the network: a channel and how far along it.
#[derive(Debug, Clone, Copy)]
struct Node {
    ch: usize,
    along: f64,
}

/// Where two channels meet (a riser into a duct): on each, the place.
fn junctions(chs: &[Channel]) -> Vec<(Node, Node)> {
    let mut out = Vec::new();
    for (i, a) in chs.iter().enumerate() {
        for (j, b) in chs.iter().enumerate() {
            // (Every ordered pair: a duct's riser may come before or after it among them.)
            if j == i || a.k == b.k {
                continue;
            }
            // b runs square to a; it meets a when one of its ends is at a's side (within a few
            // millimeters) and it's within a's length.
            let across_b = b.mid; // in a's along axis (a.k == b.m)
            let (a0, a1) = (a.lo[a.k], a.hi[a.k]);
            if across_b < a0 || across_b > a1 {
                continue;
            }
            let (b0, b1) = (b.lo[b.k], b.hi[b.k]);
            let near_lo = (b0 - a.hi[a.m]).abs() < 4.0 || (a.lo[a.m] - b1).abs() < 4.0;
            if !near_lo {
                continue;
            }
            let b_end = if (b0 - a.hi[a.m]).abs() < 4.0 {
                b0 + 6.0
            } else {
                b1 - 6.0
            };
            out.push((
                Node {
                    ch: i,
                    along: across_b,
                },
                Node {
                    ch: j,
                    along: b_end,
                },
            ));
        }
    }
    out
}

/// The shortest way along the network from `s` to `t`: the places it passes, in order.
fn shortest(chs: &[Channel], s: Node, t: Node) -> Option<Vec<Node>> {
    // Every place: s, t, and each junction's two; edges along each channel between neighbors,
    // and across each junction (a change of duct: dearer, so as few as can be).
    let js = junctions(chs);
    let mut nodes = vec![s, t];
    for (p, q) in &js {
        nodes.push(*p);
        nodes.push(*q);
    }
    let n = nodes.len();
    let mut adj: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for c in 0..chs.len() {
        let mut on: Vec<usize> = (0..n).filter(|i| nodes[*i].ch == c).collect();
        on.sort_by(|x, y| nodes[*x].along.total_cmp(&nodes[*y].along));
        for w in on.windows(2) {
            let d = (nodes[w[1]].along - nodes[w[0]].along).abs();
            adj[w[0]].push((w[1], d));
            adj[w[1]].push((w[0], d));
        }
    }
    for (k, _) in js.iter().enumerate() {
        let (i, j) = (2 + 2 * k, 3 + 2 * k);
        adj[i].push((j, 40.0));
        adj[j].push((i, 40.0));
    }
    let mut best = vec![f64::INFINITY; n];
    let mut from = vec![usize::MAX; n];
    let mut done = vec![false; n];
    best[0] = 0.0;
    loop {
        let u = (0..n)
            .filter(|i| !done[*i])
            .min_by(|a, b| best[*a].total_cmp(&best[*b]))?;
        if !best[u].is_finite() {
            return None;
        }
        if u == 1 {
            break;
        }
        done[u] = true;
        for &(v, w) in &adj[u] {
            if best[u] + w < best[v] {
                best[v] = best[u] + w;
                from[v] = u;
            }
        }
    }
    let mut path = vec![1usize];
    while *path.last().expect("path") != 0 {
        path.push(from[*path.last().expect("path")]);
    }
    path.reverse();
    Some(path.into_iter().map(|i| nodes[i]).collect())
}

thread_local! {
    /// Wires the last route found was planned without, to lay again round it: each then crosses
    /// fewer wires than if this one had gone round it.
    pub static MOVES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// No wires to be moved for this one (only a wire being inserted has others moved for it).
    pub static NO_MOVES: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// A piece of another cable's route: its ends, its radius, and which cable (its place in the
/// list given).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Seg {
    pub a: V3,
    pub b: V3,
    pub r: f64,
    pub of: usize,
}

/// The other cables, as pieces.
pub(crate) struct Others {
    pub segs: Vec<Seg>,
    /// Those it's bunched with.
    pub with: Vec<usize>,
    ends: Vec<[V3; 2]>,
}

impl Others {
    pub fn new(cables: &[(String, Vec<V3>, f64)], without: &[String]) -> Others {
        let mut segs = Vec::new();
        let mut ends = Vec::new();
        for (tag, route, r) in cables {
            if route.len() < 2 || without.contains(tag) {
                ends.push([[f64::INFINITY; 3]; 2]);
                continue;
            }
            let of = ends.len();
            ends.push([route[0], route[route.len() - 1]]);
            // (Its bends by a few points, near enough: they're drawn every millimeter.)
            let route = crate::route::simplify(route, 0.06);
            segs.extend(route.windows(2).map(|w| Seg { a: w[0], b: w[1], r: *r, of }));
        }
        Others { segs, with: Vec::new(), ends }
    }

    /// The pieces that come within `reach` of the box of `a`-`b`.
    fn near(&self, a: V3, b: V3, reach: f64) -> impl Iterator<Item = &Seg> {
        self.segs.iter().filter(move |s| {
            (0..3).all(|k| {
                let d = reach + s.r;
                s.a[k].min(s.b[k]) < a[k].max(b[k]) + d && s.a[k].max(s.b[k]) > a[k].min(b[k]) - d
            })
        })
    }

    /// Whether a cable of radius `r` along `a`-`b` keeps `gap` off all of them.
    pub fn clear(&self, a: V3, b: V3, r: f64, gap: f64) -> bool {
        self.near(a, b, r + gap).all(|s| crate::geom::segment_dist(a, b, s.a, s.b) >= r + s.r + gap)
    }

    /// The cables `a`-`b` crosses, seen from above (not where either ends: wires into
    /// neighboring terminals).
    pub fn crossed(&self, a: V3, b: V3, out: &mut Vec<usize>) {
        if (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6 {
            return;
        }
        for s in &self.segs {
            let apart = (0..2).any(|k| s.a[k].max(s.b[k]) < a[k].min(b[k]) || s.a[k].min(s.b[k]) > a[k].max(b[k]));
            if apart || out.contains(&s.of) {
                continue;
            }
            if let Some(x) = cross_above(a, b, s.a, s.b)
                && self.ends[s.of].iter().all(|e| (e[0] - x[0]).hypot(e[1] - x[1]) > 4.0 * s.r)
            {
                out.push(s.of);
            }
        }
    }
}

/// Where two pieces cross seen from above.
fn cross_above(a0: V3, a1: V3, b0: V3, b1: V3) -> Option<[f64; 2]> {
    let (dx, dy) = (a1[0] - a0[0], a1[1] - a0[1]);
    let (ex, ey) = (b1[0] - b0[0], b1[1] - b0[1]);
    let den = dx * ey - dy * ex;
    if den.abs() < 1e-9 {
        return None;
    }
    let t = ((b0[0] - a0[0]) * ey - (b0[1] - a0[1]) * ex) / den;
    let u = ((b0[0] - a0[0]) * dy - (b0[1] - a0[1]) * dx) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| [a0[0] + t * dx, a0[1] + t * dy])
}

/// A way from a terminal to its duct: the corners from the terminal to the duct's wall, then how
/// far along the duct and how high it comes through.
#[derive(Debug, Clone)]
struct WayIn {
    pts: Vec<V3>,
    s: f64,
    z: f64,
    /// The side of the duct it comes from (-1 or 1; 0: it starts in it, or comes in by its end).
    e: f64,
    cost: f64,
    /// Reached along the floor (nothing straight across to the duct).
    floor: bool,
}

/// What a wire needs: its radius and its usual bend.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wire {
    pub r: f64,
    pub bend: f64,
    pub gap: f64,
    /// It's laid in a bunch: beside the others of it ([`Others::with`]).
    pub with: bool,
}

/// From `p`, going straight on along `d` (square to the wall) for `l0`, to `w` just outside the
/// wall, which it meets square: straight where it's in line, else one soft S over the room
/// between; where it's too far aside for that, two square bends half way.
fn swing(p: V3, d: V3, l0: f64, w: V3, wire: Wire) -> Vec<Vec<V3>> {
    let run = dot(sub(w, p), d);
    let aside = sub(sub(w, p), scale(d, run));
    let off = norm(aside);
    let room = run - l0;
    if room < 0.0 {
        return if off < 0.05 { vec![vec![w]] } else { Vec::new() };
    }
    if off < 0.05 {
        return vec![vec![w]];
    }
    // (Straight on from its terminal, and the S close by the wall: a long one is a wire leaning
    // across the panel. Up to 45 degrees over its middle.)
    let s_len = room.min((1.6 * off).max(22.0));
    let end = 0.15 * s_len;
    if off <= s_len - 2.0 * end {
        // (Or, second best, by its terminal: past its neighbors'.)
        let at = |from: f64| vec![add(p, scale(d, from + end)), add(add(p, scale(d, from + s_len - end)), aside), w];
        return if room > s_len + 4.0 { vec![at(run - s_len), at(l0)] } else { vec![at(run - s_len)] };
    }
    if room < 2.0 * wire.bend || off < 1.2 * wire.bend {
        return Vec::new();
    }
    let u = add(p, scale(d, l0 + 0.5 * room));
    vec![vec![u, add(u, aside), w]]
}

/// Where a wire of radius `r` fits through the wall of channel `c` on its side `e`, near `tip`:
/// how far along, how high, and how far aside of the terminal that is; nearest first.
fn openings(c: &Channel, e: f64, tip: V3, r: f64, space: &mut dyn Space) -> Result<Vec<(f64, f64, f64)>> {
    // The wall by the terminal, looked at every half millimeter along and every millimeter up:
    // where it's open, and of those places the ones the wire fits.
    const DS: f64 = 0.5;
    const DZ: f64 = 1.0;
    let edge = if e < 0.0 { c.lo[c.m] } else { c.hi[c.m] };
    let ts = tip[c.k].clamp(c.lo[c.k] + r + 1.0, c.hi[c.k] - r - 1.0);
    let side = 26.0 + 2.0 * r;
    let s0 = ((ts - side).max(c.lo[c.k]) / DS).floor() * DS;
    let ns = (((ts + side).min(c.hi[c.k]) - s0) / DS).floor().max(0.0) as usize + 1;
    let z0 = c.floor.floor();
    let nz = ((c.hi[2] + 2.0 * r + 3.0 - z0) / DZ).ceil() as usize + 1;
    let mut pts = Vec::with_capacity(ns * nz * 2);
    for i in 0..ns {
        for j in 0..nz {
            for deep in [1.0, 3.0] {
                let mut p = [0.0; 3];
                p[c.k] = s0 + DS * i as f64;
                p[c.m] = edge - e * deep;
                p[2] = z0 + DZ * j as f64;
                pts.push(p);
            }
        }
    }
    let ins = space.inside(&pts)?;
    let open: Vec<bool> = ins.chunks(2).map(|x| !x[0] && !x[1]).collect();
    // (To the nearest half millimeter: each place taken is tried exactly below.)
    let (ri, rj) = (((r + 0.1) / DS).floor() as usize, ((r + 0.1) / DZ).floor() as usize);
    let mut places: Vec<(f64, f64, f64)> = Vec::new();
    for i in ri..ns.saturating_sub(ri) {
        for j in rj..nz.saturating_sub(rj) {
            if (i - ri..=i + ri).all(|a| (j - rj..=j + rj).all(|b| open[a * nz + b])) {
                let (s, z) = (s0 + DS * i as f64, z0 + DZ * j as f64);
                places.push((s, z, (s - ts).abs() + 1.5 * (z - tip[2]).abs()));
            }
        }
    }
    // (In line with the terminal wherever it fits there: no S for half a millimeter.)
    for p in &mut places {
        if (p.0 - ts).abs() <= DS {
            p.0 = ts;
        }
        if (p.1 - tip[2]).abs() <= DZ {
            p.1 = tip[2];
        }
        p.2 = (p.0 - ts).abs() + 1.5 * (p.1 - tip[2]).abs();
    }
    places.sort_by(|a, b| a.2.total_cmp(&b.2));
    Ok(places)
}

/// The ways from terminal `t` into channel `c`, best first: through the openings of its wall
/// nearest the terminal that the wire fits, clear of the parts and the other cables.
fn ways_in(t: Tip, c: &Channel, wire: Wire, others: &Others, space: &mut dyn Space, why: &mut String) -> Result<Vec<WayIn>> {
    let r = wire.r;
    let tip = t.out.map_or(t.at, |o| add(t.at, scale(o, t.lead)));
    let within = |p: V3| (0..2).all(|k| p[k] > c.lo[k] && p[k] < c.hi[k]) && p[2] < c.hi[2] + 1.0;
    // It starts in the duct (a cable parted there): from there.
    if within(t.at) {
        return Ok(vec![WayIn { pts: vec![t.at, tip], s: tip[c.k], z: tip[2], e: 0.0, cost: 0.0, floor: false }]);
    }
    let e = if tip[c.m] < c.mid { -1.0 } else { 1.0 };
    let edge = if e < 0.0 { c.lo[c.m] } else { c.hi[c.m] };
    let mut toward = [0.0; 3];
    toward[c.m] = -e;
    // Where it sets off toward the wall: at once when it leaves the terminal that way, else
    // from past its lead, turned to face it.
    let facing = t.out.is_some_and(|o| dot(o, toward) > 0.99);
    let starts: Vec<(Vec<V3>, V3, f64)> = match t.out {
        Some(_) if facing => vec![(vec![t.at], t.at, t.lead)],
        Some(o) => [1.0, 2.0, 3.5]
            .iter()
            .map(|k| {
                let q = add(t.at, scale(o, t.lead + k * wire.bend));
                (vec![t.at, q], q, wire.bend)
            })
            .collect(),
        None => vec![(vec![t.at], t.at, 0.0)],
    };
    let mut out: Vec<WayIn> = Vec::new();
    // Beside the duct's end: in by it, along its lane from there.
    if tip[c.k] < c.lo[c.k] || tip[c.k] > c.hi[c.k] {
        for (pts, q, l0) in &starts {
            let q = add(*q, scale(toward, *l0));
            let mut pts = pts.clone();
            pts.push(q);
            // (Where nothing stands between: down to its floor there and in by its end.)
            let inside = if q[c.k] < c.lo[c.k] { c.lo[c.k] + 10.0 } else { c.hi[c.k] - 10.0 };
            let mut open = false;
            for f in [0.0, -0.7, 0.7] {
                let (off, low) = (f * (c.half - r), c.floor + r + 0.3);
                let way = [q, c.at(q[c.k], off, q[2]), c.at(q[c.k], off, low), c.at(inside, off, low)];
                open = open || clear_of_parts(space, &way, r, 0.0)?;
            }
            if open {
                out.push(WayIn { pts, s: q[c.k], z: q[2], e: 0.0, cost: 0.5 * dist(t.at, q), floor: false });
            }
        }
    }
    // (Straight across only when it's near: a long way off that would hang in the air, over or
    // under whatever's between.)
    let places = if c.xy_dist(tip) < 60.0 { openings(c, e, tip, r, space)? } else { Vec::new() };
    let mut taken: Vec<(f64, f64)> = Vec::new();
    let mut not = [places.len(), 0, 0, 0, 0];
    for (s, z, aside) in places {
        if out.len() >= 14 {
            break;
        }
        if taken.iter().any(|t| (t.0 - s).abs() < 1.0 + r && (t.1 - z).abs() < 1.0 + r) {
            continue;
        }
        let mut w = [0.0; 3];
        w[c.k] = s;
        w[c.m] = edge + e * (0.5 + 0.5 * r);
        w[2] = z;
        let mut inner = w;
        inner[c.m] = edge - e * 4.5;
        if !others.clear(w, inner, r, wire.gap) {
            not[1] += 1;
            continue;
        }
        // (One that leaves along the duct: on along it to the opening, to its height on the way
        // where there's the length for that, and in.)
        let mut ways: Vec<Vec<V3>> = Vec::new();
        if let Some(o) = t.out.filter(|o| o[c.k].abs() > 0.99) {
            let run = (s - t.at[c.k]) * o[c.k];
            let from = t.lead + 0.6 * wire.bend;
            let rise = (z - t.at[2]).abs();
            if run >= from {
                let mut turn = t.at;
                turn[c.k] = s;
                let mut up = turn;
                up[2] = z;
                if rise < 0.3 {
                    ways.push(vec![t.at, up, w]);
                } else if run - from > (2.5 * rise).max(2.0 * wire.bend) {
                    ways.push(vec![t.at, add(t.at, scale(o, from)), up, w]);
                } else if rise > 2.0 * wire.bend {
                    ways.push(vec![t.at, turn, up, w]);
                }
            }
        }
        for (first, q, l0) in &starts {
            let found = swing(*q, toward, *l0, w, wire);
            if found.is_empty() {
                not[2] += 1;
            }
            for way in found {
                let mut pts = first.clone();
                pts.extend(way);
                ways.push(pts);
            }
        }
        for pts in ways {
            let ok = pts.windows(2).enumerate().all(|(n, x)| {
                // (Not right at its own terminal, beside its neighbors.)
                let a = if n == 0 { lerp(x[0], x[1], (t.lead.min(3.0 * r) / dist(x[0], x[1]).max(1e-9)).min(1.0)) } else { x[0] };
                others.clear(a, x[1], r, wire.gap)
            });
            // (On through the wall too.)
            let through: Vec<V3> = pts.iter().copied().chain([inner]).collect();
            if ok && clear_of_parts(space, &through, r, t.lead + r)? {
                let len: f64 = pts.windows(2).map(|x| dist(x[0], x[1])).sum();
                out.push(WayIn { pts, s, z, e, cost: 4.0 * aside + len, floor: false });
                taken.push((s, z));
                break;
            }
            not[if ok { 4 } else { 3 }] += 1;
        }
    }
    // None straight across from it (something between, or no room): along the floor to one of the
    // openings nearest, and up into it.
    if out.iter().all(|w| w.e == 0.0) {
        for e in [e, -e] {
            let edge = if e < 0.0 { c.lo[c.m] } else { c.hi[c.m] };
            let mut tried: Vec<f64> = Vec::new();
            for (s, z, aside) in openings(c, e, tip, r, space)? {
                if tried.len() >= 2 {
                    break;
                }
                if tried.iter().any(|x| (x - s).abs() < 8.0) {
                    continue;
                }
                let mut w = [0.0; 3];
                w[c.k] = s;
                w[c.m] = edge + e * (0.5 + 0.5 * r);
                w[2] = z;
                let mut inner = w;
                inner[c.m] = edge - e * 4.5;
                if !others.clear(w, inner, r, wire.gap) || !clear_of_parts(space, &[w, inner], r, 0.0)? {
                    continue;
                }
                tried.push(s);
                let mut away = [0.0; 3];
                away[c.m] = e;
                let up = Tip { at: w, out: Some(away), lead: 1.0 };
                let mut quiet = String::new();
                if let Some(f) = crate::floor::plan(t, up, wire, others, space, &mut quiet)?.into_iter().next() {
                    // (Its crossings are counted again with the rest of the route.)
                    let len: f64 = f.pts.windows(2).map(|x| dist(x[0], x[1])).sum();
                    out.push(WayIn { pts: f.pts, s, z, e, cost: aside.min(20.0) + len, floor: true });
                } else {
                    why.push_str(&format!("(to its opening at {:?}: {quiet}) ", w.map(|x| x.round())));
                }
            }
        }
    }
    if out.is_empty() {
        let [n, taken, far, cables, parts] = not;
        why.push_str(&format!(
            "(at {:?}: {n} openings, {taken} taken, {far} too far aside, {cables} past cables, {parts} past parts) ",
            tip.map(|x| x.round())
        ));
    }
    out.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    Ok(out)
}

/// Whether a cable of radius `r` along `pts` keeps out of the parts, past its first `skip` mm
/// (its middle and eight points round it, every millimeter).
pub(crate) fn clear_of_parts(space: &mut dyn Space, pts: &[V3], r: f64, skip: f64) -> Result<bool> {
    let mut ask = Vec::new();
    let mut along = 0.0;
    for w in pts.windows(2) {
        let len = dist(w[0], w[1]);
        let Some(d) = unit(sub(w[1], w[0])) else { continue };
        let up = if d[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let s1 = unit(crate::geom::cross(d, up)).unwrap_or([0.0, 1.0, 0.0]);
        let s2 = crate::geom::cross(d, s1);
        let n = len.ceil().max(1.0) as usize;
        for k in 0..=n {
            let t = k as f64 / n as f64;
            if along + t * len < skip {
                continue;
            }
            let p = lerp(w[0], w[1], t);
            ask.push(p);
            for (v, f) in [(s1, r), (s1, -r), (s2, r), (s2, -r)] {
                ask.push(add(p, scale(v, 0.95 * f)));
            }
            // (And between those: a corner comes in there.)
            for (f, g) in [(r, r), (r, -r), (-r, r), (-r, -r)] {
                ask.push(add(p, add(scale(s1, 0.69 * f), scale(s2, 0.69 * g))));
            }
        }
        along += len;
    }
    Ok(!space.inside(&ask)?.into_iter().any(|x| x))
}

/// A duct's side wall a wire goes through from one duct into the next: along axis `k` toward
/// `dir`, at `wall`; and for each place across it, the heights a wire can pass at.
struct Gate {
    k: usize,
    dir: f64,
    wall: f64,
    /// Before the corner where the two lanes meet (the duct it comes along ends here), else
    /// after it (the one it goes on along starts here).
    before: bool,
    across: Vec<f64>,
    zs: Vec<f64>,
    open: Vec<bool>,
}

impl Gate {
    /// The lowest open height at `across` from `z` up.
    fn at(&self, across: f64, z: f64) -> Option<f64> {
        let i = (0..self.across.len()).min_by(|a, b| (self.across[*a] - across).abs().total_cmp(&(self.across[*b] - across).abs()))?;
        (0..self.zs.len()).filter(|j| self.zs[*j] >= z - 0.6 && self.open[i * self.zs.len() + j]).map(|j| self.zs[j]).next()
    }
}

/// The walls between `prev` and `next`. `lane`: the one of them that ends there (its lanes go
/// through the wall of the other).
fn gate(lane: &Channel, wall_of: &Channel, before: bool, dir: f64, r: f64, space: &mut dyn Space) -> Result<Gate> {
    let k = lane.k;
    let m = lane.m;
    // (Coming up to it: its near wall; going out from it: its far one.)
    let near = (dir > 0.0) == before;
    let wall = if near { wall_of.lo[k] } else { wall_of.hi[k] };
    let across: Vec<f64> = lane_offsets(lane, r).into_iter().map(|o| lane.mid + o).collect();
    let z0 = lane.floor.max(wall_of.floor) + r + 0.3;
    let nz = (lane.hi[2].max(wall_of.hi[2]) + r + 1.0 - z0).ceil().max(0.0) as usize + 1;
    let zs: Vec<f64> = (0..nz).map(|j| z0 + j as f64).collect();
    let deeps = [-3.0, -1.0, 1.0, 3.0];
    let mut ask = Vec::new();
    for c in &across {
        for z in &zs {
            for d in deeps {
                for (o, v) in [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)] {
                    let mut p = [0.0; 3];
                    p[k] = wall + d;
                    p[m] = c + 0.95 * o;
                    p[2] = z + 0.95 * v;
                    ask.push(p);
                }
            }
        }
    }
    let ins = space.inside(&ask)?;
    let open = ins.chunks(5 * deeps.len()).map(|x| x.iter().all(|i| !*i)).collect();
    Ok(Gate { k, dir, wall, before, across, zs, open })
}

/// The walls to go through from `prev` into `next`, in order; `far`: where along `next` the wire
/// goes on to. Two in line (`between`: the duct they both meet, straight across it): both its walls.
fn gates(prev: &Channel, next: &Channel, between: Option<&Channel>, far: f64, r: f64, space: &mut dyn Space) -> Result<Vec<Gate>> {
    if let Some(b) = between {
        let dir = (next.lo[next.k] + next.hi[next.k] - prev.lo[prev.k] - prev.hi[prev.k]).signum();
        return Ok(vec![gate(prev, b, true, dir, r, space)?, gate(next, b, false, dir, r, space)?]);
    }
    let meets = |end: &Channel, side: &Channel| {
        (end.lo[end.k] - side.hi[side.m]).abs() < 4.0 || (side.lo[side.m] - end.hi[end.k]).abs() < 4.0
    };
    if meets(next, prev) {
        Ok(vec![gate(next, prev, false, (far - prev.mid).signum(), r, space)?])
    } else {
        let dir = (next.mid - 0.5 * (prev.lo[prev.k] + prev.hi[prev.k])).signum();
        Ok(vec![gate(prev, next, true, dir, r, space)?])
    }
}

/// The lanes across a channel for a wire of radius `r`.
fn lane_offsets(c: &Channel, r: f64) -> Vec<f64> {
    let w = (c.half - r).max(0.0);
    let n = ((2.0 * w) / 0.8).ceil().clamp(1.0, 60.0) as usize;
    if w <= 0.0 { vec![0.0] } else { (0..=n).map(|i| -w + 2.0 * w * i as f64 / n as f64).collect() }
}

/// A route part way: its corners so far, the lane it lies in, and what it has cost.
#[derive(Debug, Clone)]
pub(crate) struct State {
    pub pts: Vec<V3>,
    pub cost: f64,
    off: f64,
    z: f64,
    pub crossed: Vec<usize>,
}

// What a route costs, in millimeters of wire.
const CROSS: f64 = 60.0;
const LEVEL: f64 = 1.2;
const ORDER: f64 = 3.0;
const CRAMPED: f64 = 40.0;
const BEAM: usize = 260;

impl State {
    pub fn new(pts: Vec<V3>, cost: f64) -> State {
        State { pts, cost, off: 0.0, z: 0.0, crossed: Vec::new() }
    }

    /// On to `p`, when that's clear of the other cables. Crossing one costs once.
    fn to(&self, p: V3, wire: Wire, others: &Others) -> Option<State> {
        let a = *self.pts.last()?;
        let len = dist(a, p);
        if len < 1e-6 {
            return Some(self.clone());
        }
        let over = if others.clear(a, p, wire.r, wire.gap) { Vec::new() } else { over(a, p, wire, others)? };
        let mut s = self.clone();
        let had = s.crossed.len();
        s.cost += over.iter().map(|q| q[2] - a[2]).fold(0.0, f64::max) * 3.0;
        s.pts.extend(over);
        others.crossed(a, p, &mut s.crossed);
        s.cost += len + CROSS * (s.crossed.len() - had) as f64;
        // (Too short a leg to bend at both its ends at the usual radius.)
        if len < 2.0 * wire.bend {
            s.cost += CRAMPED * (1.0 - len / (2.0 * wire.bend));
        }
        s.pts.push(p);
        Some(s)
    }
}

/// Level from `a` to `p`, over the wires lying across the way: the corners of one low hump
/// over them. None where one lies along it, or there's no room to go up and come down.
fn over(a: V3, p: V3, wire: Wire, others: &Others) -> Option<Vec<V3>> {
    if (a[2] - p[2]).abs() > 1e-6 {
        return None;
    }
    let len = dist(a, p);
    let d = unit(sub(p, a))?;
    let (mut lo, mut hi, mut top) = (f64::INFINITY, 0.0f64, a[2]);
    for s in others.near(a, p, wire.r + wire.gap) {
        let need = wire.r + s.r + wire.gap;
        if crate::geom::segment_dist(a, p, s.a, s.b) >= need {
            continue;
        }
        let x = cross_above(a, p, s.a, s.b)?;
        let at = (x[0] - a[0]) * d[0] + (x[1] - a[1]) * d[1];
        let run = (s.b[0] - s.a[0]).hypot(s.b[1] - s.a[1]);
        let t = (x[0] - s.a[0]).hypot(x[1] - s.a[1]) / run.max(1e-9);
        lo = lo.min(at - s.r - 0.5);
        hi = hi.max(at + s.r + 0.5);
        top = top.max(s.a[2] + t * (s.b[2] - s.a[2]) + need);
    }
    let slope = 2.2 * (top - a[2]);
    if lo - slope < wire.bend || len - hi - slope < wire.bend {
        return None;
    }
    let q = |s: f64, z: f64| [a[0] + d[0] * s, a[1] + d[1] * s, z];
    let way = vec![q(lo - slope, a[2]), q(lo, top), q(hi, top), q(hi + slope, a[2])];
    let mut all = vec![a];
    all.extend(way.iter().copied());
    all.push(p);
    all.windows(2).all(|w| others.clear(w[0], w[1], wire.r, 0.5 * wire.gap)).then_some(way)
}

fn keep_best(mut states: Vec<State>) -> Vec<State> {
    // (The best few in each lane, not the best few of all: those lie side by side, and what's
    // in the way of one further on is in the way of the rest.)
    states.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    let mut had: std::collections::HashMap<(i64, i64), usize> = Default::default();
    states.retain(|s| {
        let n = had.entry(((s.off * 2.5).round() as i64, (s.z * 2.0).round() as i64)).or_default();
        *n += 1;
        *n <= 2
    });
    states.truncate(BEAM);
    states
}

/// One way through the ducts: its stretches (channel, from, to along it).
type Stretch = (usize, f64, f64);

/// The best routes from the ways in at A to those at B along `stretches`, best first.
#[allow(clippy::too_many_arguments)]
fn lay(
    chs: &[Channel],
    stretches: &[Stretch],
    ins: &[WayIn],
    outs: &[WayIn],
    pass: &[Vec<Gate>],
    wire: Wire,
    others: &Others,
) -> Vec<State> {
    let r = wire.r;
    let n = stretches.len();
    // The side each stretch leaves its duct by at either end, and so where in it the wire lies
    // best: a short run by the wall it leaves by, a long one further in.
    let want = |i: usize| -> f64 {
        let (c, s0, s1) = stretches[i];
        let ch = &chs[c];
        let turns = |j: usize| chs[stretches[j].0].k != ch.k;
        let e0 = if i == 0 {
            ins.first().map_or(0.0, |w| w.e)
        } else if turns(i - 1) {
            (stretches[i - 1].1 - ch.mid).signum()
        } else {
            0.0
        };
        let e1 = if i + 1 == n {
            outs.first().map_or(0.0, |w| w.e)
        } else if turns(i + 1) {
            (stretches[i + 1].2 - ch.mid).signum()
        } else {
            0.0
        };
        let part = ((s1 - s0).abs() / (ch.hi[ch.k] - ch.lo[ch.k])).min(1.0);
        0.5 * (e0 + e1) * (ch.half - r) * (1.0 - 1.6 * part)
    };
    let levels = |ch: &Channel| { let floor = ch.floor; (0..5).map(move |j| floor + r + 0.3 + j as f64 * (2.0 * r + 0.5)) };
    let lane_cost = |ch: &Channel, off: f64, z: f64, w: f64| ORDER * (off - w).abs() + LEVEL * (z - ch.floor - r);
    let mut states: Vec<State> = Vec::new();
    // Onto the first lane, from each way in.
    let first = &chs[stretches[0].0];
    let w0 = want(0);
    for w in ins {
        // (Its corners to the wall were found clear of the others; what it crosses counts.)
        let mut start = State { pts: w.pts.clone(), cost: w.cost, off: 0.0, z: 0.0, crossed: Vec::new() };
        for x in w.pts.windows(2) {
            others.crossed(x[0], x[1], &mut start.crossed);
        }
        start.cost += CROSS * start.crossed.len() as f64;
        for off in lane_offsets(first, r) {
            let Some(over) = start.to(first.at(w.s, off, w.z), wire, others) else { continue };
            // (Or at the height it comes in at: straight over, to a terminal across the duct.)
            for z in levels(first).chain([w.z]) {
                if let Some(mut s) = over.to(first.at(w.s, off, z), wire, others) {
                    s.off = off;
                    s.z = z;
                    s.cost += lane_cost(first, off, z, w0);
                    // (Hung at the height it came in at: only straight over to the other side.)
                    if z > first.floor + 6.0 * r {
                        s.cost += (stretches[0].2 - stretches[0].1).abs();
                    }
                    states.push(s);
                }
            }
        }
    }
    states = keep_best(states);
    // On from each duct into the next.
    for i in 1..n {
        let (prev, ch) = (&chs[stretches[i - 1].0], &chs[stretches[i].0]);
        let wi = want(i);
        let through = &pass[i - 1];
        // How far off a wall it goes up to pass it, or comes down after.
        let clear = 2.0 * wire.bend + r;
        let mut next = Vec::new();
        for s in &states {
            // (Straight across a duct into one in line: in its own lane still.)
            let offs = if prev.k == ch.k { vec![prev.mid + s.off - ch.mid] } else { lane_offsets(ch, r) };
            for off in offs {
                if off.abs() > ch.half - r + 0.5 {
                    continue;
                }
                // Where its two lanes meet.
                let mut x = *s.pts.last().expect("route");
                if prev.k != ch.k {
                    x[prev.m] = prev.mid + s.off;
                    x[ch.m] = ch.mid + off;
                }
                x[2] = s.z;
                let mut up = s.z;
                let mut blocked = false;
                for g in through {
                    let across = if g.k == prev.k { prev.mid + s.off } else { ch.mid + off };
                    match g.at(across, up) {
                        Some(z) if z > up + 0.6 => up = z.max(s.z + 2.0 * wire.bend),
                        Some(_) => {}
                        None => blocked = true,
                    }
                }
                if blocked {
                    continue;
                }
                let turn = prev.k != ch.k;
                if up <= s.z + 0.6 {
                    // Straight on at its height.
                    if s.z < ch.floor + r {
                        continue;
                    }
                    let Some(mut t) = (if turn { s.to(x, wire, others) } else { Some(s.clone()) }) else { continue };
                    t.off = off;
                    t.cost += lane_cost(ch, off, t.z, wi);
                    next.push(t);
                    continue;
                }
                // Up before the first wall, over (or through an opening), and down past the last.
                let mut t = Some(s.clone());
                let before = through.iter().find(|g| g.before);
                let after = through.iter().rev().find(|g| !g.before);
                let mut p = x;
                if let Some(g) = before {
                    p = *s.pts.last().expect("route");
                    p[prev.m] = prev.mid + s.off;
                    p[2] = s.z;
                    p[g.k] = g.wall - g.dir * clear;
                }
                t = t.and_then(|t| t.to(p, wire, others));
                p[2] = up;
                t = t.and_then(|t| t.to(p, wire, others));
                if turn && before.is_some() {
                    p = x;
                    p[2] = up;
                    t = t.and_then(|t| t.to(p, wire, others));
                }
                if let Some(g) = after {
                    p[g.k] = g.wall + g.dir * clear;
                    t = t.and_then(|t| t.to(p, wire, others));
                }
                let Some(t) = t else { continue };
                for z in levels(ch) {
                    p[2] = z;
                    if let Some(mut u) = t.to(p, wire, others) {
                        u.off = off;
                        u.z = z;
                        u.cost += lane_cost(ch, off, z, wi);
                        next.push(u);
                    }
                }
            }
        }
        states = keep_best(next);
    }
    // Out of the last to each way out.
    let last = &chs[stretches[n - 1].0];
    let mut done = Vec::new();
    for s in &states {
        for w in outs {
            let Some(t) = s
                .to(last.at(w.s, s.off, s.z), wire, others)
                .and_then(|t| t.to(last.at(w.s, s.off, w.z), wire, others))
            else {
                continue;
            };
            let mut t = t;
            t.cost += w.cost;
            let mut back = w.pts.clone();
            back.reverse();
            // (Across to the wall: clear of the others too. The rest was found clear.)
            let Some(mut t) = t.to(back[0], wire, others) else { continue };
            let had = t.crossed.len();
            for x in back.windows(2) {
                others.crossed(x[0], x[1], &mut t.crossed);
            }
            t.cost += CROSS * (t.crossed.len() - had) as f64;
            t.pts.extend(back.into_iter().skip(1));
            t.pts = tidy(t.pts);
            done.push(t);
        }
    }
    done.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    done
}

/// Points one on another, and those in line between their neighbors (or that it runs past and
/// back to), dropped.
pub(crate) fn tidy(mut pts: Vec<V3>) -> Vec<V3> {
    pts.dedup_by(|x, y| dist(*x, *y) < 1e-6);
    let mut i = 1;
    while i + 1 < pts.len() {
        let (u, v) = (unit(sub(pts[i], pts[i - 1])), unit(sub(pts[i + 1], pts[i])));
        let line = matches!((u, v), (Some(u), Some(v)) if dot(u, v).abs() > 0.99999);
        if line || dist(pts[i], pts[i - 1]) < 1e-6 {
            pts.remove(i);
            i = i.saturating_sub(1).max(1);
        } else {
            i += 1;
        }
    }
    pts
}

/// The routes for one wire along the ducts, best first (each with the cables it crosses).
/// `part`: only along the one duct an end faces, as far as it goes the wire's way, and along the
/// floor from there to the other end (no duct near that one, or only the long way round).
fn plan(chs: &[Channel], a: Tip, b: Tip, part: bool, wire: Wire, others: &Others, space: &mut dyn Space, why: &mut String) -> Result<Vec<State>> {
    let tip = |t: &Tip| t.out.map_or(t.at, |o| add(t.at, scale(o, t.lead)));
    let (ta, tb) = (tip(&a), tip(&b));
    // Each end's duct: of those within reach (a terminal row has a duct above it and one below),
    // the pairs by the way between them, and out to each end (dearer, in the open).
    let reach = |t: V3| -> Vec<usize> {
        let best = chs.iter().map(|c| c.xy_dist(t)).fold(f64::INFINITY, f64::min);
        (0..chs.len()).filter(|c| chs[*c].xy_dist(t) < 150.0 && chs[*c].xy_dist(t) <= best + 60.0).collect()
    };
    let (ra, rb) = (reach(ta), reach(tb));
    if !part && (ra.is_empty() || rb.is_empty()) {
        why.push_str("an end too far from a duct");
        return Ok(Vec::new());
    }
    // (Out into the duct its terminal faces, when there is one: to another it would run across in
    // front of its neighbors, or turn back over the part it's on.)
    let faces = |t: &Tip, c: &Channel| {
        let to = if t.at[c.m] < c.mid { 1.0 } else { -1.0 };
        t.out.is_none_or(|o| o[2].abs() > 0.7 || o[c.m] * to > 0.5)
    };
    let faced = |t: &Tip, x: &Channel| faces(t, x) && x.xy_dist(t.at) < 80.0 && t.at[x.k] > x.lo[x.k] && t.at[x.k] < x.hi[x.k];
    let away = |t: &Tip, c: &Channel| if !faces(t, c) && chs.iter().any(|x| faced(t, x)) { 250.0 } else { 0.0 };
    let clamp = |c: usize, t: V3| {
        let (s0, s1) = chs[c].along_range();
        t[chs[c].k].clamp(s0, s1)
    };
    let mut pairs = Vec::new();
    if part {
        for (c, ch) in chs.iter().enumerate() {
            let (sa, sb) = (clamp(c, ta), clamp(c, tb));
            if (sa - sb).abs() >= 40.0 && (faced(&a, ch) || faced(&b, ch)) {
                let open = ch.xy_dist(ta) + ch.xy_dist(tb);
                let path = vec![Node { ch: c, along: sa }, Node { ch: c, along: sb }];
                pairs.push(((sa - sb).abs() + 2.0 * open, (sa - sb).abs() + open, c, c, path));
            }
        }
    }
    for &ca in ra.iter().filter(|_| !part) {
        for &cb in &rb {
            let (na, nb) = (Node { ch: ca, along: clamp(ca, ta) }, Node { ch: cb, along: clamp(cb, tb) });
            let Some(path) = shortest(chs, na, nb) else { continue };
            let along: f64 = path.windows(2).map(|w| if w[0].ch == w[1].ch { (w[1].along - w[0].along).abs() } else { 40.0 }).sum();
            let open = chs[ca].xy_dist(ta) + chs[cb].xy_dist(tb);
            pairs.push((along + 2.0 * open + away(&a, &chs[ca]) + away(&b, &chs[cb]), along + open, ca, cb, path));
        }
    }
    if pairs.is_empty() {
        why.push_str("no way between its ducts");
        return Ok(Vec::new());
    }
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
    let square: f64 = (0..3).map(|k| (ta[k] - tb[k]).abs()).sum();
    let long = |s: &[State]| s.first().map_or(f64::INFINITY, |s| s.pts.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>());
    // (By a duct one end comes to only along the floor: kept, and the next ducts looked at too;
    // the shorter of them.)
    let mut held: Vec<State> = Vec::new();
    for (_, length, ca, cb, path) in pairs.into_iter().take(4) {
        let mut done: Vec<State> = Vec::new();
        // (Not the long way round: two terminals near each other are wired directly.)
        if length > 2.2 * square + 150.0 {
            why.push_str(&format!("the long way round ({length:.0} mm, {square:.0} mm square between its ends); "));
            continue;
        }
        let mut stretches: Vec<Stretch> = Vec::new();
        for w in path.windows(2) {
            if w[0].ch == w[1].ch {
                match stretches.last_mut() {
                    Some(s) if s.0 == w[0].ch => s.2 = w[1].along,
                    _ => stretches.push((w[0].ch, w[0].along, w[1].along)),
                }
            }
        }
        if stretches.is_empty() {
            stretches.push((ca, path[0].along, path[path.len() - 1].along));
        }
        // (Straight across a duct from one into another in line: no stretch of its own.)
        let mut between: Vec<Option<usize>> = vec![None; stretches.len()];
        let mut i = 1;
        while i + 1 < stretches.len() {
            let (p, m, q) = (stretches[i - 1], stretches[i], stretches[i + 1]);
            if (m.2 - m.1).abs() < 3.0 && chs[p.0].k == chs[q.0].k && (chs[p.0].mid - chs[q.0].mid).abs() < 3.0 {
                stretches.remove(i);
                between[i - 1] = Some(m.0);
            } else {
                i += 1;
            }
        }
        // (Both ends beside the same end of a duct: it wouldn't be in it at all.)
        let in_it = |i: usize, t: V3| {
            let c = &chs[stretches[i].0];
            t[c.k] > c.lo[c.k] && t[c.k] < c.hi[c.k]
        };
        if stretches.len() == 1 && (stretches[0].2 - stretches[0].1).abs() < 20.0 && !(in_it(0, ta) && in_it(0, tb)) {
            why.push_str("hardly in the duct; ");
            continue;
        }
        let ins = ways_in(a, &chs[ca], wire, others, space, why)?;
        let outs = ways_in(b, &chs[cb], wire, others, space, why)?;
        if ins.is_empty() || outs.is_empty() {
            why.push_str(&format!("no opening for it by {}; ", if ins.is_empty() { "A" } else { "B" }));
            continue;
        }
        let mut pass = Vec::new();
        for i in 1..stretches.len() {
            let (p, c) = (&chs[stretches[i - 1].0], &chs[stretches[i].0]);
            pass.push(gates(p, c, between[i - 1].map(|b| &chs[b]), stretches[i].2, wire.r, space)?);
        }
        let found = lay(chs, &stretches, &ins, &outs, &pass, wire, others);
        why.push_str(&format!("{} stretch(es), {}+{} ways in, {} routes; ", stretches.len(), ins.len(), outs.len(), found.len()));
        // (Not one like it again and again: twice at most by the same ways in and out.)
        let mut tried: Vec<([V3; 2], usize)> = Vec::new();
        let mut refused: Option<Vec<V3>> = None;
        for s in found {
            if tried.iter().map(|t| t.1).sum::<usize>() >= 24 {
                break;
            }
            let ways = [s.pts[1], s.pts[s.pts.len() - 2]];
            match tried.iter_mut().find(|t| t.0 == ways) {
                Some(t) if t.1 >= 2 => continue,
                Some(t) => t.1 += 1,
                None => tried.push((ways, 1)),
            }
            // (Its ways in were tried against the parts; the rest is in the ducts.)
            let back: Vec<V3> = s.pts.iter().rev().copied().collect();
            // (Each end's last piece from its own terminal: it touches that.)
            let n = s.pts.len();
            if clear_of_parts(space, &s.pts[..n - 1], wire.r, a.lead + wire.r)? && clear_of_parts(space, &back[..n - 1], wire.r, b.lead + wire.r)? {
                done.push(s);
                if done.len() >= 4 {
                    break;
                }
            } else if refused.is_none() {
                refused = Some(s.pts);
            }
        }
        if let (true, Some(r)) = (done.is_empty(), refused) {
            for w in r.windows(2) {
                if !clear_of_parts(space, w, wire.r, 0.0)? {
                    why.push_str(&format!("(meets a part from {:?} to {:?}) ", w[0].map(|x| x.round()), w[1].map(|x| x.round())));
                }
            }
        }
        if done.is_empty() {
            continue;
        }
        let along_floor = [&ins, &outs].iter().any(|w| w.iter().all(|x| x.floor));
        if long(&done) < long(&held) {
            held = done;
        }
        if !along_floor {
            break;
        }
    }
    Ok(held)
}

/// The routes for one wire, best first: along the ducts where there are any for it, else along
/// the floor.
fn plan_any(chs: &[Channel], a: Tip, b: Tip, wire: Wire, others: &Others, space: &mut dyn Space, why: &mut String) -> Result<Vec<State>> {
    // Two terminals facing each other, near: straight across from one to the other.
    if let (Some(da), Some(db)) = (a.out, b.out)
        && dot(da, db) < -0.99
        && dot(sub(b.at, a.at), da) > 0.0
        && dist(a.at, b.at) < 90.0
    {
        for way in swing(a.at, da, a.lead, add(b.at, scale(db, b.lead)), wire) {
            let mut pts = vec![a.at];
            pts.extend(way);
            pts.push(b.at);
            let pts = tidy(pts);
            let whole = pts.iter().rev().copied().collect::<Vec<_>>();
            if pts.windows(2).all(|w| others.clear(w[0], w[1], wire.r, wire.gap))
                && clear_of_parts(space, &pts[..pts.len() - 1], wire.r, a.lead + wire.r)?
                && clear_of_parts(space, &whole[..whole.len() - 1], wire.r, b.lead + wire.r)?
            {
                let mut s = State::new(pts.clone(), dist(a.at, b.at));
                pts.windows(2).for_each(|w| others.crossed(w[0], w[1], &mut s.crossed));
                why.push_str("straight across");
                return Ok(vec![s]);
            }
        }
    }
    let in_duct = |p: V3| chs.iter().any(|c| c.xy_dist(p) <= 0.0 && p[2] < c.hi[2] + 1.0);
    if !chs.is_empty() && (dist(a.at, b.at) >= 60.0 || in_duct(a.at) || in_duct(b.at)) {
        // (In from its gland to where it's parted in the duct: straight in, not along it.)
        if in_duct(a.at) != in_duct(b.at) {
            let (inn, far) = if in_duct(a.at) { (a, b) } else { (b, a) };
            let c = chs.iter().find(|c| c.xy_dist(inn.at) <= 0.0 && inn.at[2] < c.hi[2] + 1.0);
            if c.is_some_and(|c| (inn.at[c.k] - far.at[c.k]).abs() < 8.0) {
                why.push_str("straight in");
                return Ok(Vec::new());
            }
        }
        let found = plan(chs, a, b, false, wire, others, space, why)?;
        if !found.is_empty() {
            return Ok(found);
        }
        // Part of the way in a duct, when that's shorter than all of it along the floor.
        let floor = crate::floor::plan(a, b, wire, others, space, why)?;
        let mut quiet = String::new();
        let part = plan(chs, a, b, true, wire, others, space, &mut quiet)?;
        let long = |s: &State| s.pts.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>();
        return Ok(match (part.first(), floor.first()) {
            (Some(p), f) if f.is_none_or(|f| long(p) < long(f)) => {
                why.push_str("; part of the way in a duct");
                part
            }
            _ => floor,
        });
    }
    crate::floor::plan(a, b, wire, others, space, why)
}

/// The routes from `a` to `b`, best first, as corners: along the ducts, or along the floor; none
/// when there's neither for it (then the grid).
pub fn routes(a: Tip, b: Tip, costs: &Costs, space: &mut dyn Space, why: &mut String) -> Result<Vec<Vec<V3>>> {
    MOVES.with(|m| m.borrow_mut().clear());
    crate::floor::TRIES.with(|t| t.set(60));
    let chs = channels(space)?;
    let cables = space.named_lanes();
    let mut others = Others::new(&cables, &[]);
    let bunch = crate::grid::prefs().attract;
    others.with = (0..cables.len()).filter(|i| bunch.contains(&cables[*i].0)).collect();
    let with = !others.with.is_empty();
    let wire = Wire { r: costs.outside / 2.0, bend: costs.bend, gap: if with { 0.05 } else { 0.2 }, with };
    let found = plan_any(&chs, a, b, wire, &others, space, why)?;
    let mut pts: Vec<Vec<V3>> = found.iter().map(|s| s.pts.clone()).collect();
    let names = |s: &State| s.crossed.iter().map(|i| cables[*i].0.clone()).collect::<Vec<_>>();
    if let Some(s) = found.first() {
        why.push_str(&format!("; crosses {:?}", names(s)));
    }
    // Crossing wires that needn't be crossed: one of them moved over, laid again round this one,
    // when the two then cross fewer in all.
    let mut crossed = found.first().map(|s| s.crossed.clone()).unwrap_or_default();
    // (No way at all: one of those right by its ends is across its way out.)
    let none = found.is_empty();
    if none {
        let tip = |t: &Tip| t.out.map_or(t.at, |o| add(t.at, scale(o, t.lead + wire.bend)));
        let mut by: Vec<(f64, usize)> = Vec::new();
        for (i, (_, route, _)) in cables.iter().enumerate() {
            let d = route
                .windows(2)
                .flat_map(|w| [tip(&a), tip(&b)].map(|t| crate::geom::dist_to_segment(t, w[0], w[1])))
                .fold(f64::INFINITY, f64::min);
            if d < 12.0 {
                by.push((d, i));
            }
        }
        by.sort_by(|x, y| x.0.total_cmp(&y.0));
        crossed = by.into_iter().map(|x| x.1).collect();
    }
    if crossed.is_empty() || NO_MOVES.with(|n| n.get()) {
        return Ok(pts);
    }
    let fixed = space.fixed();
    // (A crossing saved is worth so much more wire, and no more: not one sent round a duct.)
    const SAVED: f64 = 60.0;
    let long = |p: &[V3]| p.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>();
    let mut best: Option<(f64, usize, Vec<Vec<V3>>, String)> = None;
    for of in crossed.iter().take(3) {
        let (tag, route, r) = &cables[*of];
        if fixed.contains(tag) || cables.iter().filter(|c| &c.0 == tag).count() > 1 {
            continue;
        }
        let without = Others::new(&cables, std::slice::from_ref(tag));
        let mut quiet = String::new();
        let mine = plan_any(&chs, a, b, wire, &without, space, &mut quiet)?;
        let Some(m) = mine.first() else { continue };
        // That one's ends, as it's drawn.
        let end = |p: &[V3]| Tip { at: p[0], out: unit(sub(p[1], p[0])), lead: dist(p[0], p[1]) };
        let rev: Vec<V3> = route.iter().rev().copied().collect();
        let mut with_me: Vec<(String, Vec<V3>, f64)> = cables.iter().filter(|c| &c.0 != tag).cloned().collect();
        with_me.push(("this one".into(), m.pts.clone(), wire.r));
        let its = Wire { r: *r, bend: wire.bend * r / wire.r, gap: wire.gap, with: false };
        let theirs = plan_any(&chs, end(route), end(&rev), its, &Others::new(&with_me, &[]), space, &mut quiet)?;
        let Some(t) = theirs.first() else { continue };
        // (What it crosses now, this one left out.)
        let mut now = Vec::new();
        for w in route.windows(2) {
            without.crossed(w[0], w[1], &mut now);
        }
        let after = m.crossed.len() + t.crossed.len();
        let score = SAVED * after as f64 + long(&m.pts) + long(&t.pts);
        let was = found.first().map_or(f64::INFINITY, |f| SAVED * (crossed.len() + now.len()) as f64 + long(&f.pts) + long(route));
        if (none || after < crossed.len() + now.len()) && score < was && best.as_ref().is_none_or(|b| score < b.0) {
            best = Some((score, after, mine.iter().map(|s| s.pts.clone()).collect(), tag.clone()));
        }
    }
    if let Some((_, after, mine, tag)) = best {
        why.push_str(&format!("; {after} in all with {tag} moved over"));
        MOVES.with(|m| m.borrow_mut().push(tag));
        pts = mine;
    }
    Ok(pts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ducts as solids: two walls (slots `gap` wide every `pitch`, from `sill` up) and a floor.
    struct Ducts {
        boxes: Vec<(V3, V3)>,
        pitch: f64,
        gap: f64,
        sill: f64,
        /// Each duct's walls opened where another meets it.
        cut: bool,
        cables: Vec<(String, Vec<V3>, f64)>,
        /// A plate under them, its top at 0.
        plate: Option<(V3, V3)>,
    }

    impl Space for Ducts {
        fn inside(&mut self, points: &[V3]) -> Result<Vec<bool>> {
            Ok(points
                .iter()
                .map(|p| {
                    let on = |b: &(V3, V3)| (0..3).all(|k| p[k] > b.0[k] && p[k] < b.1[k]);
                    self.plate.iter().any(on) || self.boxes.iter().any(|(lo, hi)| {
                        if !(0..3).all(|k| p[k] > lo[k] && p[k] < hi[k]) {
                            return false;
                        }
                        let k = if hi[0] - lo[0] > hi[1] - lo[1] { 0 } else { 1 };
                        let m = 1 - k;
                        let wall = p[m] < lo[m] + 2.0 || p[m] > hi[m] - 2.0;
                        let slot = p[2] > lo[2] + self.sill && (p[k] - lo[k]).rem_euclid(self.pitch) < self.gap;
                        let met = self.cut
                            && self.boxes.iter().any(|(l, h)| {
                                let k2 = if h[0] - l[0] > h[1] - l[1] { 0 } else { 1 };
                                k2 != k && p[k] > l[k] + 2.0 && p[k] < h[k] - 2.0 && p[m] > l[m] - 3.0 && p[m] < h[m] + 3.0
                            });
                        p[2] < lo[2] + 2.0 || (wall && !slot && !met)
                    })
                })
                .collect())
        }
        fn lanes(&self) -> Vec<(Vec<V3>, f64)> {
            self.cables.iter().map(|c| (c.1.clone(), c.2)).collect()
        }
        fn named_lanes(&self) -> Vec<(String, Vec<V3>, f64)> {
            self.cables.clone()
        }
        fn channels(&self) -> Vec<(V3, V3)> {
            self.boxes.clone()
        }
        fn boxes(&self) -> Vec<(V3, V3)> {
            self.boxes.iter().copied().chain(self.plate).collect()
        }
    }

    fn one(pitch: f64, gap: f64, sill: f64) -> Ducts {
        Ducts { boxes: vec![([0.0, 0.0, 0.0], [300.0, 40.0, 60.0])], pitch, gap, sill, cut: false, cables: vec![], plate: None }
    }

    fn term(x: f64, y: f64, dir: f64) -> Tip {
        Tip { at: [x, y, 30.0], out: Some([0.0, dir, 0.0]), lead: 6.0 }
    }

    fn go(d: &mut Ducts, a: Tip, b: Tip) -> Vec<V3> {
        let mut why = String::new();
        let costs = Costs::new(3.5, 2.2);
        let found = routes(a, b, &costs, d, &mut why).unwrap();
        found.first().cloned().unwrap_or_else(|| panic!("{why}"))
    }

    fn crossings(d: &Ducts, route: &[V3]) -> usize {
        let o = Others::new(&d.cables, &[]);
        let mut x = Vec::new();
        route.windows(2).for_each(|w| o.crossed(w[0], w[1], &mut x));
        x.len()
    }

    #[test]
    fn a_row_of_wires_combs_into_its_duct_and_nests() {
        // Whatever the duct's slots: 12 mm apart, close together, or a plain wall to go over.
        for (pitch, gap, sill) in [(12.0, 6.0, 18.0), (8.0, 5.0, 10.0), (25.0, 8.0, 30.0), (1000.0, 0.0, 60.0)] {
            let mut d = one(pitch, gap, sill);
            for i in 0..5 {
                let a = term(40.0 + 5.2 * i as f64, 85.0, -1.0);
                let b = term(240.0 - 9.0 * i as f64, 90.0, -1.0);
                let r = go(&mut d, a, b);
                assert_eq!(crossings(&d, &r), 0, "wire {i} of pitch {pitch}: {r:?} by {:?}", d.cables);
                assert!(clear_of_parts(&mut d, &r, 1.1, 0.0).unwrap(), "wire {i} of pitch {pitch}: {r:?}");
                d.cables.push((format!("W{i}"), r, 1.1));
            }
        }
    }

    #[test]
    fn in_line_with_a_slot_it_goes_straight_in() {
        let mut d = one(12.0, 6.0, 18.0);
        let r = go(&mut d, term(27.0, 80.0, -1.0), term(243.0, 80.0, -1.0));
        // Terminal, over its lane, down onto it, along, up, terminal.
        assert_eq!(r.len(), 6, "{r:?}");
        assert!(r[1][0] == 27.0 && r[1][2] == 30.0, "{r:?}");
    }

    #[test]
    fn a_wire_moves_over_when_that_saves_a_crossing() {
        // One laid right by the wall another has to leave by.
        let mut d = one(12.0, 6.0, 18.0);
        let far = vec![[15.0, 80.0, 30.0], [15.0, 36.0, 30.0], [15.0, 36.0, 3.4], [280.0, 36.0, 3.4], [280.0, 36.0, 30.0], [280.0, 80.0, 30.0]];
        d.cables.push(("far".into(), far, 1.1));
        NO_MOVES.with(|n| n.set(false));
        go(&mut d, term(63.0, 80.0, -1.0), term(195.0, 80.0, -1.0));
        NO_MOVES.with(|n| n.set(true));
        assert_eq!(MOVES.with(|m| m.borrow().clone()), ["far"]);
    }

    #[test]
    fn a_riser_meets_its_duct_whichever_comes_first() {
        let duct = Channel { lo: [0.0, 0.0, 0.0], hi: [300.0, 30.0, 40.0], k: 0, m: 1, floor: 2.0, mid: 15.0, half: 11.0 };
        // Up from the duct's +m side, along y.
        let riser = Channel { lo: [100.0, 29.0, 0.0], hi: [136.0, 200.0, 40.0], k: 1, m: 0, floor: 2.0, mid: 118.0, half: 14.0 };
        for chs in [vec![duct, riser], vec![riser, duct]] {
            let a = Node { ch: chs.iter().position(|c| c.k == 0).unwrap(), along: 20.0 };
            let b = Node { ch: chs.iter().position(|c| c.k == 1).unwrap(), along: 180.0 };
            assert!(shortest(&chs, a, b).is_some(), "{chs:?}");
        }
    }

    /// A panel: two ducts, a riser between them and another in line beyond, walls as they come.
    #[test]
    fn through_ducts_and_risers_every_way() {
        for cut in [false, true] {
            let mut d = one(12.0, 6.0, 18.0);
            d.boxes = vec![
                ([0.0, 0.0, 0.0], [300.0, 40.0, 60.0]),
                ([0.0, 160.0, 0.0], [300.0, 200.0, 60.0]),
                ([200.0, 40.0, 0.0], [240.0, 160.0, 60.0]),
                ([200.0, 200.0, 0.0], [240.0, 330.0, 60.0]),
            ];
            d.cut = cut;
            d.plate = Some(([-60.0, -60.0, -3.0], [400.0, 400.0, 0.0]));
            let at = |x: f64, y: f64, o: V3| Tip { at: [x, y, 30.0], out: Some(o), lead: 6.0 };
            // Up from the bottom duct into the middle one, both ways about; and straight on
            // across it into the riser in line.
            for (a, b) in [
                (at(40.0, 80.0, [0.0, -1.0, 0.0]), at(60.0, 120.0, [0.0, 1.0, 0.0])),
                (at(60.0, 120.0, [0.0, 1.0, 0.0]), at(40.0, 80.0, [0.0, -1.0, 0.0])),
                (at(40.0, 80.0, [0.0, -1.0, 0.0]), at(285.0, 280.0, [-1.0, 0.0, 0.0])),
                (at(285.0, 280.0, [-1.0, 0.0, 0.0]), at(40.0, 80.0, [0.0, -1.0, 0.0])),
            ] {
                let mut why = String::new();
                let found = plan(&channels(&mut d).unwrap(), a, b, false, Wire { r: 1.1, bend: 3.5, gap: 0.2, with: false }, &Others::new(&[], &[]), &mut d, &mut why).unwrap();
                let r = &found.first().unwrap_or_else(|| panic!("cut {cut}, {a:?} to {b:?}: {why}")).pts;
                assert!(clear_of_parts(&mut d, r, 1.1, 0.0).unwrap(), "{r:?}");
            }
        }
    }

    #[test]
    fn a_full_floor_is_crossed_with_a_hump() {
        // Wires lying the whole length of the duct; one has to go across from wall to wall.
        let mut d = one(12.0, 6.0, 18.0);
        d.boxes.push(([200.0, 40.0, 0.0], [240.0, 300.0, 60.0]));
        d.cut = true;
        for i in 0..4 {
            let y = 24.0 + 3.0 * i as f64;
            d.cables.push((format!("W{i}"), vec![[2.0, y, 3.4], [298.0, y, 3.4]], 1.1));
        }
        let r = go(&mut d, term(27.0, -45.0, 1.0), Tip { at: [290.0, 201.0, 30.0], out: Some([-1.0, 0.0, 0.0]), lead: 6.0 });
        let o = Others::new(&d.cables, &[]);
        assert!(r.windows(2).all(|w| o.clear(w[0], w[1], 1.1, 0.05)), "{r:?}");
    }

    #[test]
    fn two_terminals_facing_each_other_are_joined_straight() {
        let mut d = one(12.0, 6.0, 18.0);
        let at = |x: f64, z: f64, o: f64| Tip { at: [x, 100.0, z], out: Some([o, 0.0, 0.0]), lead: 6.0 };
        let r = go(&mut d, at(10.0, 30.0, 1.0), at(70.0, 30.0, -1.0));
        assert_eq!(r, [[10.0, 100.0, 30.0], [70.0, 100.0, 30.0]]);
        // One a little lower: a soft S between.
        let r = go(&mut d, at(10.0, 30.0, 1.0), at(70.0, 18.0, -1.0));
        assert!(r.len() == 4 && r.iter().all(|p| p[1] == 100.0), "{r:?}");
    }

    #[test]
    fn into_a_riser_whose_walls_arent_cut_away_it_goes_over() {
        let mut d = one(12.0, 6.0, 18.0);
        d.boxes.push(([200.0, 40.0, 0.0], [240.0, 300.0, 60.0]));
        let r = go(&mut d, term(27.0, -45.0, 1.0), Tip { at: [290.0, 201.0, 30.0], out: Some([-1.0, 0.0, 0.0]), lead: 6.0 });
        assert!(clear_of_parts(&mut d, &r, 1.1, 0.0).unwrap(), "{r:?}");
    }

    #[test]
    fn to_a_terminal_far_from_any_duct_it_goes_part_of_the_way_in_one() {
        let mut d = one(12.0, 6.0, 18.0);
        d.plate = Some(([-60.0, -60.0, -3.0], [400.0, 400.0, 0.0]));
        // Its terminal faces the duct; the other end's 200 mm off it, on the other side.
        let b = Tip { at: [240.0, -240.0, 30.0], out: Some([0.0, 1.0, 0.0]), lead: 6.0 };
        d.plate = Some(([-60.0, -300.0, -3.0], [400.0, 400.0, 0.0]));
        let r = go(&mut d, term(40.0, 80.0, -1.0), b);
        let inside: f64 = r
            .windows(2)
            .filter(|w| w.iter().all(|p| p[1] > 0.0 && p[1] < 40.0))
            .map(|w| (w[1][0] - w[0][0]).abs())
            .sum();
        assert!(inside > 150.0, "{r:?}");
        assert!(clear_of_parts(&mut d, &r, 1.1, 0.0).unwrap(), "{r:?}");
    }
}
