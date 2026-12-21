//! Routing along the panel's pathways, as panels are wired: out of the terminal into the duct
//! beside it, along the ducts (and the risers that join them) to the duct beside the other
//! terminal, and out to it. The grid ([`crate::grid`]) finds only the short ways from each
//! terminal into its duct (the "last mile", where it's reliable); between them the route follows
//! the ducts' network, the shortest way with the fewest changes of duct.
//!
//! In a duct wires lie loose, side by side across its floor and on top of one another: each
//! route takes a lane (across the duct, and a level) that's free along its stretch, rather than
//! keep clear of every other wire.

use crate::geom::{V3, dist};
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

/// A wire's lane, assigned: the channel (its box), how far across from its middle and how high.
#[derive(Debug, Clone)]
pub struct LaneAssign {
    pub tag: String,
    pub lo: V3,
    pub hi: V3,
    pub off: f64,
    pub z: f64,
}

thread_local! {
    /// The cable being planned (its tag), so its own lanes are known among the others'.
    pub static PLANNING: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// Lanes given (re-laning a duct): a route takes these where they're given, as they are.
    pub static ASSIGNED: std::cell::RefCell<Vec<LaneAssign>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The last pathway route's duct, packed again: every wire's lane in it (the others to be
    /// laid again where theirs moved). Empty when the new wire found a place among them.
    pub static REPACKED: std::cell::RefCell<Vec<LaneAssign>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn same_box(c: &Channel, lo: V3, hi: V3) -> bool {
    (0..3).all(|k| (c.lo[k] - lo[k]).abs() < 0.5 && (c.hi[k] - hi[k]).abs() < 0.5)
}

/// One wire's stretch along a channel: from `s0` to `s1` (s0 < s1), the side it leaves by at
/// each end (-1 or +1 across the channel, 0 when it doesn't leave across), its radius, and the
/// lane it lies in now.
#[derive(Debug, Clone)]
struct Stretch {
    tag: String,
    s0: f64,
    s1: f64,
    e0: i8,
    e1: i8,
    r: f64,
    off: f64,
    z: f64,
    fixed: bool,
}

/// The stretches of `route` in channel `c`: each run of its points inside, with the side it
/// leaves by at either end (walked on along the route until it's beyond the channel's walls).
fn stretches_in(c: &Channel, tag: &str, route: &[V3], r: f64, fixed: bool) -> Vec<Stretch> {
    let inside = |p: &V3| {
        (0..2).all(|k| p[k] > c.lo[k] - 0.5 && p[k] < c.hi[k] + 0.5) && p[2] < c.hi[2] + 0.5
    };
    let side = |p: &V3| {
        let d = p[c.m] - c.mid;
        if d.abs() > c.half + 1.0 {
            d.signum() as i8
        } else {
            0
        }
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < route.len() {
        if !inside(&route[i]) {
            i += 1;
            continue;
        }
        let i0 = i;
        while i + 1 < route.len() && inside(&route[i + 1]) {
            i += 1;
        }
        let i1 = i;
        i += 1;
        let back = route[..i0]
            .iter()
            .rev()
            .map(side)
            .find(|s| *s != 0)
            .unwrap_or(0);
        let on = route[i1 + 1..]
            .iter()
            .map(side)
            .find(|s| *s != 0)
            .unwrap_or(0);
        let run = &route[i0..=i1];
        let (a, b) = (route[i0][c.k], route[i1][c.k]);
        // (Its lane now: where it lies along most of the run.)
        let mut offs: Vec<f64> = run.iter().map(|p| p[c.m] - c.mid).collect();
        let mut zs: Vec<f64> = run.iter().map(|p| p[2]).collect();
        offs.sort_by(f64::total_cmp);
        zs.sort_by(f64::total_cmp);
        let (s0, s1, e0, e1) = if a <= b {
            (a, b, back, on)
        } else {
            (b, a, on, back)
        };
        if s1 - s0 < 1.0 {
            continue;
        }
        out.push(Stretch {
            tag: tag.to_string(),
            s0,
            s1,
            e0,
            e1,
            r,
            off: offs[offs.len() / 2],
            z: zs[0],
            fixed,
        });
    }
    out
}

/// Which of two stretches should lie nearer the channel's -m wall where they run together, so
/// that neither crosses the other where it leaves: > 0 `u` first, < 0 `v` first, 0 either.
fn before(u: &Stretch, v: &Stretch) -> i32 {
    let (lo, hi) = (u.s0.max(v.s0), u.s1.min(v.s1));
    if hi - lo < 1.0 {
        return 0;
    }
    let tol = 2.0 * (u.r + v.r) + 1.0;
    let mut score = 0;
    // (One that leaves by the -m wall where the other runs on lies on the -m side of it.)
    if (u.s0 - lo).abs() < tol {
        score -= u.e0 as i32;
    }
    if (v.s0 - lo).abs() < tol {
        score += v.e0 as i32;
    }
    if (u.s1 - hi).abs() < tol {
        score -= u.e1 as i32;
    }
    if (v.s1 - hi).abs() < tol {
        score += v.e1 as i32;
    }
    score
}

/// The stretches in order across the channel (-m wall first): each placed by how many of the
/// others it should lie before, ties kept as they lie now.
fn order(all: &[Stretch]) -> Vec<usize> {
    let wins: Vec<i32> = (0..all.len())
        .map(|i| {
            (0..all.len())
                .filter(|j| *j != i)
                .map(|j| before(&all[i], &all[j]).signum())
                .sum()
        })
        .collect();
    let mut idx: Vec<usize> = (0..all.len()).collect();
    idx.sort_by(|a, b| {
        wins[*b]
            .cmp(&wins[*a])
            .then(all[*a].off.total_cmp(&all[*b].off))
            .then(all[*a].tag.cmp(&all[*b].tag))
    });
    idx
}

/// Every stretch's lane, packed in `order` across the floor (spread over its width, the room
/// left shared between them), then a level up for those that don't fit.
fn pack(c: &Channel, all: &[Stretch], ord: &[usize]) -> Vec<(f64, f64)> {
    let gap = 0.4;
    let width = 2.0 * c.half;
    let mut lanes = vec![(0.0, 0.0); all.len()];
    let mut left: Vec<usize> = ord.to_vec();
    let mut level_z = c.floor;
    while !left.is_empty() {
        let mut pos: Vec<(usize, f64)> = Vec::new();
        let mut over = Vec::new();
        for &i in &left {
            let s = &all[i];
            let p = pos
                .iter()
                .filter(|(j, _)| all[*j].s0 < s.s1 - 0.5 && s.s0 < all[*j].s1 - 0.5)
                .map(|(j, pj)| pj + all[*j].r + s.r + gap)
                .fold(s.r, f64::max);
            if p + s.r > width && !pos.is_empty() {
                over.push(i);
            } else {
                pos.push((i, p));
            }
        }
        let top = pos.iter().map(|(i, p)| p + all[*i].r).fold(0.0, f64::max);
        let slack = (width - top).max(0.0);
        let n = pos.len() as f64;
        let tallest = pos.iter().map(|(i, _)| all[*i].r).fold(0.0, f64::max);
        for (rank, (i, p)) in pos.iter().enumerate() {
            let off = -c.half + p + slack * (rank as f64 + 0.5) / n;
            lanes[*i] = (off, level_z + all[*i].r + 0.3);
        }
        level_z += 2.0 * tallest + gap;
        if over.len() == left.len() {
            break;
        }
        left = over;
    }
    lanes
}

/// The new wire's lane in channel `c` between `along0` and `along1` (radius `r`): between the
/// wires it should lie between, so none crosses another where it leaves the duct (`e0`, `e1`: the
/// side it leaves by at each end). Where there's no room in order, the duct is packed again: the
/// lanes of all of them, the others laid again after (see [`REPACKED`]).
#[allow(clippy::too_many_arguments)]
fn ordered_lane(
    c: &Channel,
    along0: f64,
    along1: f64,
    e0: i8,
    e1: i8,
    r: f64,
    others: &[(String, Vec<V3>, f64)],
    fixed: &[String],
) -> Option<(f64, f64, Vec<LaneAssign>)> {
    let me = PLANNING.with(|t| t.borrow().clone());
    // Lanes given: this wire's, as given.
    if let Some(a) = ASSIGNED.with(|a| {
        a.borrow()
            .iter()
            .find(|a| a.tag == me && same_box(c, a.lo, a.hi))
            .cloned()
    }) {
        return Some((a.off, a.z, Vec::new()));
    }
    let (s0, s1, e0, e1) = if along0 <= along1 {
        (along0, along1, e0, e1)
    } else {
        (along1, along0, e1, e0)
    };
    let mut all: Vec<Stretch> = Vec::new();
    for (tag, route, ro) in others {
        if *tag == me {
            continue;
        }
        all.extend(stretches_in(c, tag, route, *ro, fixed.contains(tag)));
    }
    // (A cable in it more than once, a breakout's cores: they stay where they are.)
    let counts = |t: &str| all.iter().filter(|s| s.tag == t).count();
    let many: Vec<String> = all
        .iter()
        .filter(|s| counts(&s.tag) > 1)
        .map(|s| s.tag.clone())
        .collect();
    for s in &mut all {
        if many.contains(&s.tag) {
            s.fixed = true;
        }
    }
    let mine = all.len();
    all.push(Stretch {
        tag: me.clone(),
        s0,
        s1,
        e0,
        e1,
        r,
        off: 0.0,
        z: c.floor + r + 0.3,
        fixed: false,
    });
    let ord = order(&all);
    let at = ord.iter().position(|i| *i == mine)?;
    let runs_with = |j: usize| all[j].s0 < s1 - 0.5 && s0 < all[j].s1 - 0.5;
    // In order between the ones before it and after it (on the floor, then a level up).
    let gap = 0.4;
    for level in 0..3 {
        let z = c.floor + r + 0.3 + level as f64 * (2.0 * r + gap);
        let on_level = |j: usize| (all[j].z - all[j].r - (z - r)).abs() < r.max(all[j].r);
        let lo = ord[..at]
            .iter()
            .filter(|j| runs_with(**j) && on_level(**j))
            .map(|j| all[*j].off + all[*j].r + r + gap)
            .fold(-c.half + r, f64::max);
        let hi = ord[at + 1..]
            .iter()
            .filter(|j| runs_with(**j) && on_level(**j))
            .map(|j| all[*j].off - all[*j].r - r - gap)
            .fold(c.half - r, f64::min);
        // (And clear of any on this level out of order, where it runs.)
        let off = 0.5 * (lo + hi);
        let clear = (0..all.len())
            .filter(|j| *j != mine && runs_with(*j) && on_level(*j))
            .all(|j| (all[j].off - off).abs() >= all[j].r + r + gap);
        if lo <= hi
            && clear
            && free_lane(
                c,
                (s0, s1),
                (e0, e1),
                off,
                z,
                r,
                others.iter().filter(|o| o.0 != me).map(|o| (&o.1, o.2)),
            )
        {
            return Some((off, z, Vec::new()));
        }
    }
    // No room in order: the duct packed again, every wire in it (a harness stays where it is,
    // and so does any duct with one in it).
    if all.iter().any(|s| s.fixed) {
        return None;
    }
    let lanes = pack(c, &all, &ord);
    // (Only those that move: the others stay as they are.)
    let plan: Vec<LaneAssign> = all
        .iter()
        .zip(&lanes)
        .enumerate()
        .filter(|(i, (s, (off, z)))| {
            *i == mine || (s.off - off).abs() > 0.3 || (s.z - z).abs() > 0.3
        })
        .map(|(_, (s, (off, z)))| LaneAssign {
            tag: s.tag.clone(),
            lo: c.lo,
            hi: c.hi,
            off: *off,
            z: *z,
        })
        .collect();
    let (off, z) = lanes[mine];
    Some((off, z, plan))
}

/// Whether a cable of radius `r` along `a`-`c` keeps out of the parts (its middle and four
/// points round it, every millimeter).
fn segment_clear(space: &mut dyn Space, a: V3, c: V3, r: f64) -> Result<bool> {
    let d = crate::geom::sub(c, a);
    let Some(e) = crate::geom::unit(d) else { return Ok(true) };
    // (Two ways square to it.)
    let up = if e[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let s1 = crate::geom::unit(crate::geom::cross(e, up)).unwrap_or([1.0, 0.0, 0.0]);
    let s2 = crate::geom::cross(e, s1);
    let n = (crate::geom::norm(d) / 1.0).ceil().max(1.0) as usize;
    let mut pts = Vec::new();
    for k in 0..=n {
        let p = crate::geom::lerp(a, c, k as f64 / n as f64);
        pts.push(p);
        for (w, f) in [(s1, r), (s1, -r), (s2, r), (s2, -r)] {
            pts.push(crate::geom::add(p, crate::geom::scale(w, f)));
        }
    }
    Ok(!space.inside(&pts)?.into_iter().any(|b| b))
}

/// Of the grid's ways (pulled tight first), the first whose middle line keeps out of the parts
/// (pulled tight, one can cut a duct's wall beside the slot it passes): else the first.
fn clear_of_parts(space: &mut dyn Space, ways: Option<Vec<Vec<V3>>>) -> Result<Option<Vec<V3>>> {
    let Some(ways) = ways else { return Ok(None) };
    for w in &ways {
        let mut samples = Vec::new();
        for s in w.windows(2) {
            let n = (dist(s[0], s[1]) / 1.0).ceil().max(1.0) as usize;
            for k in 0..=n {
                samples.push(crate::geom::lerp(s[0], s[1], k as f64 / n as f64));
            }
        }
        if !space.inside(&samples)?.into_iter().any(|b| b) {
            return Ok(Some(w.clone()));
        }
    }
    Ok(ways.into_iter().next())
}

/// Whether a lane from `s0` to `s1` along channel `c`, `off` across and at height `z`, keeps
/// clear of the other cables there (their segments, not only their points: a long straight of
/// another along the duct has no points near a shorter lane inside it).
fn free_lane<'a>(
    c: &Channel,
    (s0, s1): (f64, f64),
    (e0, e1): (i8, i8),
    off: f64,
    z: f64,
    r: f64,
    others: impl Iterator<Item = (&'a Vec<V3>, f64)>,
) -> bool {
    // Along it, and across to the wall it leaves by at each end (out to its terminal, or into the
    // duct it turns into): that way it doesn't pass through the wires between, it lies on them.
    let mut segs = vec![(c.at(s0, off, z), c.at(s1, off, z))];
    for (s, e) in [(s0, e0), (s1, e1)] {
        if e != 0 {
            segs.push((c.at(s, off, z), c.at(s, e as f64 * c.half, z)));
        }
    }
    let inside = |x: &V3| (0..3).all(|k| x[k] > c.lo[k] - 1.0 && x[k] < c.hi[k] + 1.0);
    let mut others = others;
    others.all(|(route, ro)| {
        route.windows(2).all(|w| {
            !(inside(&w[0]) || inside(&w[1]))
                || segs
                    .iter()
                    .all(|(p, q)| crate::geom::segment_dist(w[0], w[1], *p, *q) >= r + ro + 0.2)
        })
    })
}

/// A lane in channel `c` between `along0` and `along1` for a cable of radius `r`: across its
/// floor first (middle out), then a level up, free of the other cables there.
fn lane(
    c: &Channel,
    along0: f64,
    along1: f64,
    sides: (i8, i8),
    r: f64,
    others: &[(Vec<V3>, f64)],
) -> (f64, f64) {
    let step = 2.0 * r + 0.4;
    let n_across = ((c.half - r) / step).floor().max(0.0) as i64;
    let mut offs = vec![0.0];
    for i in 1..=n_across {
        offs.push(i as f64 * step);
        offs.push(-(i as f64) * step);
    }
    let (s0, s1) = (along0.min(along1), along0.max(along1));
    for level in 0..6 {
        for off in &offs {
            let z = c.floor + r + 0.3 + level as f64 * step;
            let free = free_lane(
                c,
                (s0, s1),
                sides,
                *off,
                z,
                r,
                others.iter().map(|(p, ro)| (p, *ro)),
            );
            if free {
                return (*off, z);
            }
        }
    }
    (0.0, c.floor + r + 0.3)
}

/// The route from `a` to `b` along the pathways, as corners (A's end, ..., B's end), or None
/// when there are no ducts near both, or the ends are near enough each other to wire directly
/// (then the grid alone).
pub fn route(
    a: Tip,
    b: Tip,
    costs: &Costs,
    space: &mut dyn Space,
    why: &mut String,
) -> Result<Option<Vec<V3>>> {
    let tip = |t: &Tip| {
        t.out.map_or(t.at, |o| {
            crate::geom::add(t.at, crate::geom::scale(o, t.lead))
        })
    };
    let (ta, tb) = (tip(&a), tip(&b));
    if dist(ta, tb) < 60.0 {
        why.push_str("ends near each other");
        return Ok(None);
    }
    let chs = channels(space)?;
    if chs.is_empty() {
        why.push_str("no ducts");
        return Ok(None);
    }
    // Each end's duct: of those within reach (a terminal row has a duct above it and one below),
    // the pair with the shortest way: along the ducts between them, and out to each end (dearer,
    // in the open).
    let chs_ref = &chs;
    let reach = |t: V3| {
        let chs = chs_ref;
        let best = chs
            .iter()
            .map(|c| c.xy_dist(t))
            .fold(f64::INFINITY, f64::min);
        (0..chs.len())
            .filter(move |c| chs[*c].xy_dist(t) < 150.0 && chs[*c].xy_dist(t) <= best + 60.0)
            .collect::<Vec<_>>()
    };
    let (ra, rb) = (reach(ta), reach(tb));
    if ra.is_empty() || rb.is_empty() {
        why.push_str("an end too far from a duct");
        return Ok(None);
    }
    let clamp = |c: usize, t: V3| {
        let (s0, s1) = chs[c].along_range();
        t[chs[c].k].clamp(s0, s1)
    };
    let cost = |path: &[Node]| -> f64 {
        path.windows(2)
            .map(|w| {
                if w[0].ch == w[1].ch {
                    (w[1].along - w[0].along).abs()
                } else {
                    40.0
                }
            })
            .sum()
    };
    let mut best: Option<(f64, usize, Node, Node, Vec<Node>)> = None;
    for &ca in &ra {
        for &cb in &rb {
            let (na, nb) = (
                Node {
                    ch: ca,
                    along: clamp(ca, ta),
                },
                Node {
                    ch: cb,
                    along: clamp(cb, tb),
                },
            );
            let Some(path) = shortest(&chs, na, nb) else {
                continue;
            };
            let c = cost(&path) + 1.5 * (chs[ca].xy_dist(ta) + chs[cb].xy_dist(tb));
            if best.as_ref().is_none_or(|b| c < b.0) {
                best = Some((c, ca, na, nb, path));
            }
        }
    }
    let Some((_, ca, na, nb, path)) = best else {
        why.push_str("; pathways: no way between its ducts");
        return Ok(None);
    };
    // Its stretches: each a channel and the stretch along it.
    let mut stretches: Vec<(usize, f64, f64)> = Vec::new();
    for w in path.windows(2) {
        if w[0].ch == w[1].ch {
            match stretches.last_mut() {
                Some(s) if s.0 == w[0].ch => s.2 = w[1].along,
                _ => stretches.push((w[0].ch, w[0].along, w[1].along)),
            }
        }
    }
    if stretches.is_empty() {
        stretches.push((ca, na.along, nb.along));
    }
    let r = costs.outside / 2.0;
    let others = space.lanes();
    let named = space.named_lanes();
    let fixed = space.fixed();
    // The side each stretch leaves its channel by at either end: toward its terminal, or toward
    // the channel it turns into and the way it goes on along that one.
    let sgn = |x: f64, half: f64| if x.abs() > half { x.signum() as i8 } else { 0 };
    let n = stretches.len();
    let mut sides: Vec<(i8, i8)> = Vec::new();
    for (i, (c, s0, s1)) in stretches.iter().enumerate() {
        let ch = &chs[*c];
        let e0 = if i == 0 {
            sgn(ta[ch.m] - ch.mid, ch.half)
        } else {
            // (Back along the one it came from: toward that one's start, across this one.)
            let (p, p0, _) = stretches[i - 1];
            if chs[p].k == ch.m {
                sgn(p0 - ch.mid, ch.half)
            } else {
                0
            }
        };
        let e1 = if i + 1 == n {
            sgn(tb[ch.m] - ch.mid, ch.half)
        } else {
            let (q, _, q1) = stretches[i + 1];
            if chs[q].k == ch.m {
                sgn(q1 - ch.mid, ch.half)
            } else {
                0
            }
        };
        let _ = (s0, s1);
        sides.push((e0, e1));
    }
    let mut repacked: Vec<LaneAssign> = Vec::new();
    let lanes: Vec<(f64, f64)> = stretches
        .iter()
        .enumerate()
        .map(|(i, (c, s0, s1))| {
            match ordered_lane(
                &chs[*c], *s0, *s1, sides[i].0, sides[i].1, r, &named, &fixed,
            ) {
                Some((off, z, plan)) => {
                    repacked.extend(plan);
                    (off, z)
                }
                None => lane(
                    &chs[*c],
                    *s0,
                    *s1,
                    if s0 <= s1 {
                        sides[i]
                    } else {
                        (sides[i].1, sides[i].0)
                    },
                    r,
                    &others,
                ),
            }
        })
        .collect();
    REPACKED.with(|x| *x.borrow_mut() = repacked);
    // The line in the ducts: each stretch on its lane, a corner where one meets the next (or,
    // where that corner would go through the ducts' walls, the grid's way through their slots).
    let mut mid: Vec<V3> = Vec::new();
    for (i, (c, s0, s1)) in stretches.iter().enumerate() {
        let ch = &chs[*c];
        let (off, z) = lanes[i];
        if i == 0 {
            mid.push(ch.at(*s0, off, z));
        } else {
            let (pc, _, _) = stretches[i - 1];
            let prev = &chs[pc];
            let (poff, pz) = lanes[i - 1];
            // Where the two lanes cross (square to each other), at the last one's height, then
            // this one's.
            let mut x = [0.0; 3];
            x[prev.m] = prev.mid + poff;
            x[ch.m] = ch.mid + off;
            x[2] = pz;
            let into = ch.at(*s0, off, z);
            let mut straight = vec![x];
            // (Onto another level: a ramp along this one, not a step too short to bend round.)
            if (pz - z).abs() > 1e-6 {
                let mut y = x;
                let run = *s1 - x[ch.k];
                let l = (4.0 * costs.bend).max(8.0).min(0.5 * run.abs());
                y[ch.k] += l * run.signum();
                y[2] = z;
                straight.push(y);
            }
            let from = *mid.last().expect("mid");
            let mut samples = Vec::new();
            let mut pts = vec![from];
            pts.extend(straight.iter().copied());
            pts.push(into);
            for w in pts.windows(2) {
                let n = (dist(w[0], w[1]) / 1.0).ceil().max(1.0) as usize;
                for k in 0..=n {
                    samples.push(crate::geom::lerp(w[0], w[1], k as f64 / n as f64));
                }
            }
            let blocked = space.inside(&samples)?.into_iter().any(|b| b);
            if blocked {
                let mut wj = String::new();
                let found = crate::grid::route_tight_grid(
                    Tip {
                        at: from,
                        out: None,
                        lead: 0.0,
                    },
                    Tip {
                        at: into,
                        out: None,
                        lead: 0.0,
                    },
                    costs.clone(),
                    space,
                    &mut wj,
                )?;
                let found = clear_of_parts(space, found)?;
                match found {
                    Some(way) => mid.extend(way.into_iter().skip(1)),
                    None => {
                        why.push_str(&format!(
                            "; pathways: no way from one duct into the next ({wj})"
                        ));
                        return Ok(None);
                    }
                }
            } else {
                mid.extend(straight);
            }
        }
        mid.push(ch.at(*s1, off, z));
    }
    let (ea, eb) = (mid[0], *mid.last().expect("mid"));
    // The last miles: from each terminal into its duct, at its lane.
    let mut wa = String::new();
    let ways_a = crate::grid::route_tight_grid(
        a,
        Tip {
            at: ea,
            out: None,
            lead: 0.0,
        },
        costs.clone(),
        space,
        &mut wa,
    )?;
    let Some(last_a) = clear_of_parts(space, ways_a)? else {
        why.push_str(&format!("; pathways: no way into the duct from A ({wa})"));
        return Ok(None);
    };
    let mut wb = String::new();
    let ways_b = crate::grid::route_tight_grid(
        b,
        Tip {
            at: eb,
            out: None,
            lead: 0.0,
        },
        costs.clone(),
        space,
        &mut wb,
    )?;
    let Some(last_b) = clear_of_parts(space, ways_b)? else {
        why.push_str(&format!("; pathways: no way into the duct from B ({wb})"));
        return Ok(None);
    };
    // (A way into the duct that wanders, round the parts between: no better than the grid's.)
    for (name, way) in [("A", &last_a), ("B", &last_b)] {
        let (Some(first), Some(last)) = (way.first(), way.last()) else {
            continue;
        };
        let len: f64 = way.windows(2).map(|w| dist(w[0], w[1])).sum();
        let square: f64 = (0..3).map(|k| (first[k] - last[k]).abs()).sum();
        if len > 3.0 * square + 60.0 {
            why.push_str(&format!("; pathways: the way into the duct from {name} wanders ({len:.0} mm, {square:.0} mm square)"));
            return Ok(None);
        }
    }
    let mut pts: Vec<V3> = last_a;
    pts.extend(mid.into_iter().skip(1));
    pts.extend(last_b.into_iter().rev().skip(1));
    // (Points one on another, and those in line between their neighbors, dropped.)
    pts.dedup_by(|x, y| dist(*x, *y) < 1e-6);
    // (Points in line between their neighbors dropped; and where it runs on past a point and
    // comes back to it along the same line (into the duct by a slot just past where its lane
    // starts, or across a duct between two risers in line), that point too: it runs straight on
    // from where it came in. Again until there are none.)
    let mut keep: Vec<V3> = pts;
    // (The two cleanings in turn until neither changes anything: moving a step can leave a
    // point in line, or a way back along the same line.)
    for _ in 0..6 {
        let before = keep.clone();
        loop {
            let mut out: Vec<V3> = Vec::new();
            let mut dropped = false;
            for i in 0..keep.len() {
                if i > 0 && i + 1 < keep.len() {
                    let prev = *out.last().unwrap_or(&keep[i - 1]);
                    let (u, v) = (
                        crate::geom::sub(keep[i], prev),
                        crate::geom::sub(keep[i + 1], keep[i]),
                    );
                    if let (Some(u), Some(v)) = (crate::geom::unit(u), crate::geom::unit(v))
                        && crate::geom::dot(u, v).abs() > 0.9999
                    {
                        dropped = true;
                        continue;
                    }
                }
                out.push(keep[i]);
            }
            out.dedup_by(|x, y| dist(*x, *y) < 1e-6);
            keep = out;
            if !dropped {
                break;
            }
        }
        // (Steps too short to bend round. Inside a duct, down, across and down again (into the duct
        // by its slot, over to its lane, onto it): down all the way first, then across; the duct is
        // open inside. Along, a little up or down, and on along the same way (onto its lane's
        // height): a slight slope along the first instead.)
        let in_duct = |p: &V3| {
            chs.iter()
                .any(|c| (0..3).all(|k| p[k] > c.lo[k] - 0.5 && p[k] < c.hi[k] + 0.5))
        };
        let vertical = |d: V3| crate::geom::unit(d).is_some_and(|e| e[2].abs() > 0.9999);
        let level = |d: V3| crate::geom::unit(d).is_some_and(|e| e[2].abs() < 1e-4);
        let mut i = 1;
        while i + 2 < keep.len() {
            let (a, b, c, d) = (keep[i - 1], keep[i], keep[i + 1], keep[i + 2]);
            let (u1, v, u2) = (
                crate::geom::sub(b, a),
                crate::geom::sub(c, b),
                crate::geom::sub(d, c),
            );
            let same_way = matches!((crate::geom::unit(u1), crate::geom::unit(u2)), (Some(e1), Some(e2)) if crate::geom::dot(e1, e2) > 0.9999);
            let inside = in_duct(&b) && in_duct(&c) && in_duct(&d);
            if same_way
                && inside
                && vertical(u1)
                && level(v)
                && crate::geom::norm(v) < 4.0 * costs.bend.max(costs.outside)
            {
                keep.splice(i..i + 2, [crate::geom::add(b, u2)]);
                continue;
            }
            // (Same way seen from above: on along, a little up or down too, as over a duct's lip.)
            let flat = |d: V3| crate::geom::unit([d[0], d[1], 0.0]);
            let same_way_flat = matches!((flat(u1), flat(u2)), (Some(e1), Some(e2)) if crate::geom::dot(e1, e2) > 0.9999);
            if same_way_flat
                && level(u1)
                && vertical(v)
                && crate::geom::norm(v) < 2.0 * costs.bend.max(costs.outside)
                && dist(a, b) > 4.0 * crate::geom::norm(v)
                && segment_clear(space, a, c, costs.outside / 2.0)?
            {
                keep.remove(i);
                continue;
            }
            // (In a duct, a little way along, then down (or across) and on along the same way: down
            // first, then along from there: into the duct by a slot just short of where its lane
            // starts.)
            let square_v = matches!((crate::geom::unit(u1), crate::geom::unit(v)), (Some(e1), Some(ev)) if crate::geom::dot(e1, ev).abs() < 1e-4);
            if same_way
                && square_v
                && crate::geom::norm(u1) < 4.0 * costs.bend
                && in_duct(&a)
                && in_duct(&b)
                && in_duct(&c)
            {
                keep[i] = crate::geom::add(a, v);
                keep.remove(i + 1);
                continue;
            }
            // (A jog aside, square, between two straights the same way, too near one end of them to
            // bend round (out of a terminal's short lead and over to the slot beside it): made half
            // way along them instead, where there's room for both bends.)
            let square_to = matches!((crate::geom::unit(u1), crate::geom::unit(v)), (Some(e1), Some(ev)) if crate::geom::dot(e1, ev).abs() < 1e-4);
            let (l1, l2) = (crate::geom::norm(u1), crate::geom::norm(u2));
            let room = 2.0 * costs.bend;
            if same_way
                && square_to
                && crate::geom::norm(v) < 2.0 * room
                && l1.min(l2) < room
                && l1 + l2 > 2.0 * room
            {
                let e1 = crate::geom::unit(u1).expect("way");
                let b2 = crate::geom::add(a, crate::geom::scale(e1, 0.5 * (l1 + l2)));
                let c2 = crate::geom::add(b2, v);
                keep[i] = b2;
                keep[i + 1] = c2;
            }
            i += 1;
        }
        if keep == before {
            break;
        }
    }
    // (Not the long way round: a pair of terminals near each other, each by a different duct,
    // is wired directly, not round the panel through the ducts.)
    let length: f64 = keep.windows(2).map(|w| dist(w[0], w[1])).sum();
    let square: f64 = (0..3).map(|k| (ta[k] - tb[k]).abs()).sum();
    if length > 1.8 * square + 120.0 {
        why.push_str(&format!("; pathways: the long way round ({length:.0} mm, {square:.0} mm square between its ends)"));
        return Ok(None);
    }
    why.push_str(&format!(
        "; pathways: {} duct stretch(es), lanes {:?}",
        stretches.len(),
        lanes
            .iter()
            .map(|(o, z)| ((o * 10.0).round() / 10.0, (z * 10.0).round() / 10.0))
            .collect::<Vec<_>>()
    ));
    Ok(Some(keep))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn duct() -> Channel {
        Channel {
            lo: [0.0, 0.0, 0.0],
            hi: [300.0, 30.0, 40.0],
            k: 0,
            m: 1,
            floor: 2.0,
            mid: 15.0,
            half: 11.0,
        }
    }

    fn st(tag: &str, s0: f64, s1: f64, e0: i8, e1: i8) -> Stretch {
        Stretch {
            tag: tag.into(),
            s0,
            s1,
            e0,
            e1,
            r: 1.1,
            off: 0.0,
            z: 3.4,
            fixed: false,
        }
    }

    #[test]
    fn wires_leaving_by_one_wall_nest_the_first_out_nearest_it() {
        // In together from the -m side at 0, out by the +m wall at 40, 80 and 120: the one out
        // first lies nearest the +m wall, so none crosses another on its way out.
        let all = vec![
            st("far", 0.0, 120.0, -1, 1),
            st("near", 0.0, 40.0, -1, 1),
            st("mid", 0.0, 80.0, -1, 1),
        ];
        let ord = order(&all);
        let names: Vec<&str> = ord.iter().map(|i| all[*i].tag.as_str()).collect();
        assert_eq!(names, ["far", "mid", "near"]);
        let lanes = pack(&duct(), &all, &ord);
        assert!(
            lanes[0].0 < lanes[2].0 && lanes[2].0 < lanes[1].0,
            "{lanes:?}"
        );
    }

    #[test]
    fn wires_leaving_by_opposite_walls_take_their_own_sides() {
        let all = vec![st("up", 0.0, 100.0, 0, 1), st("down", 0.0, 100.0, 0, -1)];
        let ord = order(&all);
        assert_eq!(all[ord[0]].tag, "down");
    }

    #[test]
    fn a_riser_meets_its_duct_whichever_comes_first() {
        let duct = duct();
        // Up from the duct's +m side, along y.
        let riser = Channel {
            lo: [100.0, 29.0, 0.0],
            hi: [136.0, 200.0, 40.0],
            k: 1,
            m: 0,
            floor: 2.0,
            mid: 118.0,
            half: 14.0,
        };
        for chs in [vec![duct, riser], vec![riser, duct]] {
            let a = Node {
                ch: chs.iter().position(|c| c.k == 0).unwrap(),
                along: 20.0,
            };
            let b = Node {
                ch: chs.iter().position(|c| c.k == 1).unwrap(),
                along: 180.0,
            };
            assert!(shortest(&chs, a, b).is_some(), "{chs:?}");
        }
    }

    #[test]
    fn a_stretch_knows_the_wall_it_leaves_by() {
        let c = duct();
        // From a terminal on the -m side, along the duct, out by the +m wall.
        let route = vec![
            [20.0, -20.0, 10.0],
            [20.0, 15.0, 3.0],
            [90.0, 15.0, 3.0],
            [90.0, 50.0, 10.0],
        ];
        let s = stretches_in(&c, "w", &route, 1.0, false);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].e0, s[0].e1), (-1, 1));
        assert!((s[0].s0 - 20.0).abs() < 1e-9 && (s[0].s1 - 90.0).abs() < 1e-9);
    }
}
