//! Routing on a grid, the way cables are run by hand in panels, racks and plant rooms: straight
//! runs along the main axes with square turns (rounded to the bend radius afterwards), few
//! turns, keeping a little off the parts, and into the lanes other cables already use, so they
//! run together and branch out near their ends.
//!
//! The space round the two ends is cut into cubes about a cable and a bit across; each cube
//! the parts fill (and those too close to them for the cable) is out. An A* search over
//! (cube, heading) finds the cheapest run: length, plus a price per turn (so no loops or
//! zig-zags), dearer beside parts, cheaper beside other cables. Each end leaves straight out of
//! its face for its lead; where that is blocked the first turn goes the way that is clear,
//! toward the origin when there's a choice.

use crate::geom::{V3, add, dist, dot, scale, sub, unit};
use crate::host::Result;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// What the router needs to know about the space.
pub trait Space {
    /// Which of `points` are inside a part (one answer per point).
    fn inside(&mut self, points: &[V3]) -> Result<Vec<bool>>;
    /// [`Space::inside`], every part by its true shape (not a detailed one by its box).
    fn inside_exact(&mut self, points: &[V3]) -> Result<Vec<bool>> {
        self.inside(points)
    }
    /// Other cables: points along each one's route, and its radius.
    fn lanes(&self) -> Vec<(Vec<V3>, f64)>;
    /// The parts' boxes (to look closely where a part is thin).
    fn boxes(&self) -> Vec<(V3, V3)> {
        Vec::new()
    }
    /// Bunch: the cables this one is laid with (of `lanes`): beside them is cheapest of all.
    fn attract(&self) -> Vec<(Vec<V3>, f64)> {
        Vec::new()
    }
    /// Wire ducts and cable trays (their boxes): wires are laid in them where they can be.
    fn channels(&self) -> Vec<(V3, V3)> {
        Vec::new()
    }
    /// Where the parts were looked for: no route is to go past it (none: they were everywhere).
    fn known(&self) -> Option<(V3, V3)> {
        None
    }
    /// [`Space::lanes`], each with its cable's tag.
    fn named_lanes(&self) -> Vec<(String, Vec<V3>, f64)> {
        self.lanes()
            .into_iter()
            .enumerate()
            .map(|(i, (p, r))| (format!("#{i}"), p, r))
            .collect()
    }
    /// Cables that stay where they are (harnesses: their dress would be left behind).
    fn fixed(&self) -> Vec<String> {
        Vec::new()
    }
}

/// One end: where it is, and the way the cable leaves it (None: any way).
#[derive(Debug, Clone, Copy)]
pub struct Tip {
    pub at: V3,
    pub out: Option<V3>,
    /// How far it runs straight out first.
    pub lead: f64,
}

thread_local! {
    static ATTRACT_SEEN: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}
thread_local! {
    /// How many more search steps the route being planned may take, over all its tries.
    pub static SEARCH_LEFT: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) };
}

/// What one route may take in all its tries, in search steps (about a minute's work).
pub const SEARCH_BUDGET: usize = 12_000_000;

thread_local! {
    /// Tests (the `plan` entry's `map_at`): a map of the grid round this point, in the log.
    pub static MAP_AT: std::cell::Cell<Option<V3>> = const { std::cell::Cell::new(None) };
    /// Its rows, the first grid's only.
    pub static MAP_LOG: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The six headings, as axis index and sign.
const DIRS: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

/// Which cubes the parts fill, asked of the parts as few times as will do: first at cubes twice
/// the size, then each small cube only where its big one or a neighbor of it differs (by a
/// surface) and near the tips. (A sheet thinner than the big cubes that falls between them is
/// found when the route is checked: see [`crossings`].)
fn occupancy(g: &Grid, space: &mut dyn Space, ta: V3, tb: V3) -> Result<Vec<bool>> {
    let nb: [i64; 3] = std::array::from_fn(|k| (g.n[k] as i64 + 1) / 2);
    let bidx = |b: [i64; 3]| -> Option<usize> {
        ((0..3).all(|k| b[k] >= 0 && b[k] < nb[k]))
            .then(|| ((b[2] * nb[1] + b[1]) * nb[0] + b[0]) as usize)
    };
    let mut big_centers = Vec::new();
    for z in 0..nb[2] {
        for y in 0..nb[1] {
            for x in 0..nb[0] {
                big_centers.push(std::array::from_fn(|k| {
                    g.origin[k] + ([x, y, z][k] as f64 * 2.0 + 0.5) * g.cell
                }));
            }
        }
    }
    let big = space.inside(&big_centers)?;
    let near_tip = 4.0 * g.cell;
    // A part thinner than two small cubes across can lie between the big cubes' centers.
    let thin: Vec<(V3, V3)> = space
        .boxes()
        .into_iter()
        .filter(|(lo, hi)| (0..3).any(|k| hi[k] - lo[k] < 2.0 * g.cell))
        .collect();
    let in_thin = |p: V3| {
        thin.iter()
            .any(|(lo, hi)| (0..3).all(|k| p[k] >= lo[k] - g.cell && p[k] <= hi[k] + g.cell))
    };
    let mut out = vec![false; g.len()];
    let mut ask = Vec::new();
    for i in 0..g.len() {
        let c = g.cell_of(i);
        let b = [c[0] / 2, c[1] / 2, c[2] / 2];
        let own = big[bidx(b).expect("in the grid")];
        let mut mixed = false;
        'n: for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(j) = bidx([b[0] + dx, b[1] + dy, b[2] + dz])
                        && big[j] != own
                    {
                        mixed = true;
                        break 'n;
                    }
                }
            }
        }
        let p = g.pos(c);
        if mixed || dist(p, ta) < near_tip || dist(p, tb) < near_tip || in_thin(p) {
            ask.push(i);
        } else {
            out[i] = own;
        }
    }
    let pts: Vec<V3> = ask.iter().map(|i| g.pos(g.cell_of(*i))).collect();
    for (i, x) in ask.iter().zip(space.inside(&pts)?) {
        out[*i] = x;
    }
    Ok(out)
}

/// The cubes along a route (`cells`, in order) where the cable would pass through a part: its
/// middle, and its sides at its own radius (a single conductor's near a stripped-back end; only
/// its middle right by a tip, where it leaves its terminal), every fraction of a millimeter.
fn crossings(
    g: &Grid,
    cells: &[usize],
    at: &[V3],
    ta: V3,
    tb: V3,
    r_self: f64,
    costs: &Costs,
    space: &mut dyn Space,
) -> Result<Vec<usize>> {
    let step = (g.cell / 5.0).clamp(0.4, 0.8);
    // Right by a tip only its middle (it leaves its terminal there, among its neighbors).
    let by_tip = 0.5 * g.cell;
    let mut pts: Vec<V3> = Vec::new();
    let mut owner: Vec<usize> = Vec::new();
    for (i, w) in cells.windows(2).enumerate() {
        let (p, q) = (at[i], at[i + 1]);
        let along = sub(q, p);
        let axis = (0..3)
            .max_by(|a, b| along[*a].abs().total_cmp(&along[*b].abs()))
            .unwrap_or(0);
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let n = (dist(p, q) / step).ceil().max(1.0) as usize;
        for s in 0..n {
            let t = s as f64 / n as f64;
            let c = crate::geom::lerp(p, q, t);
            let cube = if t < 0.5 { w[0] } else { w[1] };
            pts.push(c);
            owner.push(cube);
            if dist(c, ta) < by_tip || dist(c, tb) < by_tip {
                continue;
            }
            let thin = dist(c, ta) < costs.thin_reach[0] || dist(c, tb) < costs.thin_reach[1];
            let r = 0.9 * if thin { costs.thin / 2.0 } else { r_self };
            for (k, sign) in [(u, 1.0), (u, -1.0), (v, 1.0), (v, -1.0)] {
                let mut o = c;
                o[k] += sign * r;
                pts.push(o);
                owner.push(cube);
            }
        }
    }
    let inside = space.inside(&pts)?;
    let mut out: Vec<usize> = owner
        .iter()
        .zip(inside)
        .filter(|(_, x)| *x)
        .map(|(o, _)| *o)
        .collect();
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// A route found on the grid as its corners (indices into `cells`: the first, each turn, the
/// last) and where each is, with each crossing of a duct wall moved along the wall onto its slot
/// (`shift`, by the cube it crosses at): the corners at both ends of the run through the wall
/// move with it, and so does each next corner until a run along the shift's own axis takes it
/// up (the route stays square). A crossing that can't move so (its run is a tip's own lead) is
/// left where it is. Then every cube's place along the route (between its corners).
fn shifted(
    g: &Grid,
    cells: &[usize],
    dirs: &[usize],
    shift: &std::collections::HashMap<usize, V3>,
) -> (Vec<usize>, Vec<V3>, Vec<V3>) {
    if cells.len() < 2 {
        let p: Vec<V3> = cells.iter().map(|c| g.pos(g.cell_of(*c))).collect();
        return ((0..cells.len()).collect(), p.clone(), p);
    }
    let mut ci = vec![0usize];
    for k in 1..cells.len() {
        if dirs[k] != dirs[k - 1] {
            ci.push(k - 1);
        }
    }
    if *ci.last().expect("ci") != cells.len() - 1 {
        ci.push(cells.len() - 1);
    }
    let mut cp: Vec<V3> = ci.iter().map(|i| g.pos(g.cell_of(cells[*i]))).collect();
    let mut done = std::collections::HashSet::new();
    for (k, c) in cells.iter().enumerate() {
        let Some(s) = shift.get(c) else { continue };
        // (One shift for each run through a wall.)
        let leg = ci
            .iter()
            .rposition(|x| *x <= k)
            .unwrap_or(0)
            .min(ci.len() - 2);
        if !done.insert(leg) {
            continue;
        }
        let ax = (0..3)
            .max_by(|a, b| s[*a].abs().total_cmp(&s[*b].abs()))
            .unwrap_or(0);
        if s[ax].abs() < 1e-9 {
            continue;
        }
        let mut moved = cp.clone();
        let along = |p: V3, q: V3| (0..3).all(|j| j == ax || (q[j] - p[j]).abs() < 1e-6);
        let mut ok = true;
        // Back from the run's start, then on from its end, until a run along `ax` takes it up.
        let mut a = leg;
        loop {
            if a == 0 {
                ok = false;
                break;
            }
            moved[a][ax] += s[ax];
            if along(cp[a - 1], cp[a]) {
                break;
            }
            a -= 1;
        }
        let mut b = leg + 1;
        while ok {
            if b == ci.len() - 1 {
                ok = false;
                break;
            }
            moved[b][ax] += s[ax];
            if along(cp[b], cp[b + 1]) {
                break;
            }
            b += 1;
        }
        if ok {
            cp = moved;
        }
    }
    // Each cube's place: on its run, between the run's corners.
    let mut at = Vec::with_capacity(cells.len());
    for k in 0..cells.len() {
        let leg = ci
            .iter()
            .rposition(|x| *x <= k)
            .unwrap_or(0)
            .min(ci.len() - 2);
        let (i0, i1) = (ci[leg], ci[leg + 1]);
        let t = if i1 > i0 {
            (k - i0) as f64 / (i1 - i0) as f64
        } else {
            0.0
        };
        at.push(crate::geom::lerp(cp[leg], cp[leg + 1], t));
    }
    (ci, cp, at)
}

fn dir_vec(d: usize) -> V3 {
    let v = DIRS[d];
    [v[0] as f64, v[1] as f64, v[2] as f64]
}

/// The heading nearest `v`.
fn nearest_dir(v: V3) -> usize {
    (0..6)
        .max_by(|a, b| dot(dir_vec(*a), v).total_cmp(&dot(dir_vec(*b), v)))
        .unwrap_or(0)
}

struct Grid {
    origin: V3,
    cell: f64,
    n: [usize; 3],
}

impl Grid {
    fn len(&self) -> usize {
        self.n[0] * self.n[1] * self.n[2]
    }
    fn idx(&self, c: [i64; 3]) -> Option<usize> {
        if (0..3).any(|k| c[k] < 0 || c[k] >= self.n[k] as i64) {
            return None;
        }
        Some((c[2] as usize * self.n[1] + c[1] as usize) * self.n[0] + c[0] as usize)
    }
    fn cell_of(&self, i: usize) -> [i64; 3] {
        let x = i % self.n[0];
        let y = (i / self.n[0]) % self.n[1];
        let z = i / (self.n[0] * self.n[1]);
        [x as i64, y as i64, z as i64]
    }
    fn pos(&self, c: [i64; 3]) -> V3 {
        std::array::from_fn(|k| self.origin[k] + c[k] as f64 * self.cell)
    }
    fn nearest(&self, p: V3) -> [i64; 3] {
        std::array::from_fn(|k| ((p[k] - self.origin[k]) / self.cell).round() as i64)
    }
}

#[derive(PartialEq)]
struct Node {
    f: f64,
    state: usize,
}
impl Eq for Node {}
impl Ord for Node {
    fn cmp(&self, o: &Self) -> Ordering {
        o.f.total_cmp(&self.f)
    }
}
impl PartialOrd for Node {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// What a step costs a cube's length, by where it is (see `step_cost` in [`route_why`]).
#[derive(Debug, Clone, Copy)]
pub struct Weights {
    pub floor: f64,
    pub wall_low: f64,
    pub wall_up: f64,
    pub top: f64,
    pub near: f64,
    pub air: f64,
    /// More a millimeter up off the ground.
    pub height: f64,
    /// Over the part an end is on.
    pub own: f64,
    /// Through a short gap between two parts (between two terminal blocks in a row).
    pub slot: f64,
    /// In a wire duct or cable tray.
    pub duct: f64,
    /// Off the ducts, away from its ends, where there are ducts to run in: times this.
    pub off_duct: f64,
    /// Over or under another cable (crossing it): this many cubes' length more a cube, so a
    /// route goes round other cables on the panel where it can, not across them.
    pub cross: f64,
    /// By where another cable goes into its terminal (over it, or beside it on the way in):
    /// this many more a cube, so a route doesn't run across other wires' terminations.
    pub stub: f64,
}

impl Default for Weights {
    fn default() -> Self {
        Weights {
            floor: 0.5,
            wall_low: 0.6,
            wall_up: 1.6,
            top: 1.0,
            near: 2.2,
            air: 2.0,
            height: 0.02,
            own: 3.0,
            slot: 6.0,
            duct: 0.25,
            off_duct: 2.5,
            cross: 1.5,
            stub: 4.0,
        }
    }
}

thread_local! {
    static WEIGHTS: std::cell::Cell<Weights> = std::cell::Cell::new(Weights::default());
}

/// (Tests) Set cost weights from `name=value,...`.
pub fn tune(t: &str) {
    let mut w = Weights::default();
    for kv in t.split(',') {
        let mut it = kv.splitn(2, '=');
        let (Some(k), Some(v)) = (
            it.next(),
            it.next().and_then(|v| v.trim().parse::<f64>().ok()),
        ) else {
            continue;
        };
        match k.trim() {
            "floor" => w.floor = v,
            "wall_low" => w.wall_low = v,
            "wall_up" => w.wall_up = v,
            "top" => w.top = v,
            "near" => w.near = v,
            "air" => w.air = v,
            "height" => w.height = v,
            "own" => w.own = v,
            "slot" => w.slot = v,
            "duct" => w.duct = v,
            "off_duct" => w.off_duct = v,
            "cross" => w.cross = v,
            "stub" => w.stub = v,
            _ => {}
        }
    }
    WEIGHTS.with(|x| x.set(w));
}

/// How the route is priced.
#[derive(Debug, Clone)]
pub struct Costs {
    /// The bend radius: a turn costs a few of these, so runs stay long and straight.
    pub bend: f64,
    /// The cable's outside size.
    pub outside: f64,
    /// Room kept round other cables, mm.
    pub gap: f64,
    /// Near each end (within `thin_reach` of its tip, A then B), only a single insulated
    /// conductor this thick needs the room (the jacket is stripped back there), and it may bend
    /// at `thin_bend`: so it can turn out of a crowded terminal before the jacket starts.
    pub thin: f64,
    pub thin_reach: [f64; 2],
    pub thin_bend: f64,
    /// Faces to run along (picked by the user): (a point on it, its normal, its body's box).
    pub planes: Vec<(V3, V3, V3, V3)>,
    /// Running beside another cable costs this much a step (0.3 as usual; lower to bunch).
    pub lane: f64,
    /// Places a route found before met a part once rounded (a wide bend cuts its corner):
    /// kept clear by this much, mm.
    pub avoid: Vec<(V3, f64)>,
    /// Pulled tight afterwards ([`route_tight`]); a bunch's trunk is left square.
    pub tight: bool,
    /// The cable's own size (a bunch's trunk is routed `outside` wide, for the whole bunch side
    /// by side; it lies on what it runs along at its own).
    pub own: f64,
    /// The boxes of the parts its ends are on: it leaves them by their nearest edge (on its own
    /// side), not across the top of them, over their other terminals.
    pub end_parts: Vec<(V3, V3)>,
    /// How many cubes the search box may be cut into (finer is truer, but a fine route can
    /// thread between a part's small features that its checks then keep finding).
    pub cubes: usize,
    /// Every corner at the tighter bend a terminal allows (tried when no route keeps the full
    /// radius: a crowded corner of a panel).
    pub relaxed: bool,
    /// Whether a route that keeps meeting parts on the fine grid is looked for again on a coarse
    /// one (not for a bunch's trunk: it's tried at its own width instead).
    pub coarse_ok: bool,
}

/// What the user asked of the next route(s), besides its ends: the extra room near each end
/// (`Costs::thin_reach`), faces to run along, and how strongly to keep to other cables (Bunch).
#[derive(Debug, Clone, Default)]
pub struct Prefs {
    pub thin_reach: [f64; 2],
    pub planes: Vec<(V3, V3, V3, V3)>,
    /// Multiplies the cost of running beside another cable (1: as usual; less: bunch tighter).
    pub lane: Option<f64>,
    /// Cables to take no notice of (Bunch: those still to be laid again, about to move).
    pub ignore: Vec<String>,
    /// Bunch: the trunk to lie along (its corners), how far to its side (mm) and the radius it
    /// rounds its corners at.
    pub trunk: Option<(Vec<V3>, f64, f64)>,
    /// Bunch: the trunk bends this much wider (mm), so the cables beside it, round the inside
    /// of its turns, still bend no tighter than they may.
    pub bend_extra: f64,
    /// Bunch: the cables laid already, this one to lie beside (touching, side by side) wherever
    /// it can go their way, and how cheap that is (a step's usual price times this).
    pub attract: Vec<String>,
    pub attract_cost: f64,
    /// A cable about to be laid (its route sampled, its radius): kept clear of like the others.
    pub extra_lanes: Vec<(Vec<V3>, f64)>,
    /// Bunch: this route is the trunk, laid for the whole bunch (mm across): room for all of
    /// them along it, square (not pulled tight, nor straight across), the others beside it.
    pub bundle: Option<f64>,
    /// How far each end (A, B) goes on into its terminal past the face picked, mm: a crimped
    /// end's ferrule tube is pushed in, only its collar showing. The route is planned from the
    /// face and its straight ends carried on in by this much.
    pub insert: [f64; 2],
    /// Bunch: the trunk wire's way out of each of its terminals (from the terminal, carried on
    /// into it by its `depth`, to where its trunk run starts and ends), for the others to copy.
    pub dress: Option<Dress>,
    /// Bunch: lay it along exactly these corners, each rounded at its radius (the trunk wire
    /// moved over to make room for the others beside it).
    pub exact: Option<(Vec<V3>, Vec<f64>)>,
}

/// The trunk wire's ways out of its terminals: [A, B], each from its end point (inside its
/// terminal by `depth`) out to its trunk run.
#[derive(Debug, Clone, Default)]
pub struct Dress {
    pub approach: [Vec<V3>; 2],
    /// The radius the trunk wire bends at each of those corners (its end point's: none), so
    /// every wire into a row of terminals has the same bends.
    pub approach_r: [Vec<f64>; 2],
    pub depth: [f64; 2],
}

thread_local! {
    static PREFS: std::cell::RefCell<Prefs> = std::cell::RefCell::new(Prefs::default());
}

/// Set the preferences the next routes use (until set again).
pub fn set_prefs(p: Prefs) {
    PREFS.with(|x| *x.borrow_mut() = p);
}

pub fn prefs() -> Prefs {
    PREFS.with(|x| x.borrow().clone())
}

impl Costs {
    pub fn new(bend: f64, outside: f64) -> Costs {
        Costs {
            bend,
            outside,
            gap: 0.2,
            thin: outside,
            thin_reach: [0.0, 0.0],
            thin_bend: bend,
            planes: Vec::new(),
            lane: 0.3,
            tight: true,
            avoid: Vec::new(),
            own: outside,
            end_parts: Vec::new(),
            cubes: 150_000,
            relaxed: false,
            coarse_ok: true,
        }
    }
}

/// The corner points of a route from `a` to `b` (each end, its lead's tip, the turns), or None
/// when the grid finds no way (the caller falls back to its own planning).
pub fn route(a: Tip, b: Tip, costs: Costs, space: &mut dyn Space) -> Result<Option<Vec<V3>>> {
    route_why(a, b, costs, space, &mut String::new())
}

/// [`route`], saying in `why` what it found (for the log).
pub fn route_why(
    a: Tip,
    b: Tip,
    costs: Costs,
    space: &mut dyn Space,
    why: &mut String,
) -> Result<Option<Vec<V3>>> {
    let r_self = costs.outside / 2.0;
    let tip = |t: &Tip| t.out.map_or(t.at, |o| add(t.at, scale(o, t.lead)));
    let (ta, tb) = (tip(&a), tip(&b));
    let span = dist(ta, tb);
    if span < 1e-6 {
        return Ok(None);
    }
    // The box searched: round both tips, room to go round what's between.
    let margin = (0.25 * span).max(15.0) + 2.0 * costs.bend;
    let mut lo: V3 = std::array::from_fn(|k| ta[k].min(tb[k]) - margin);
    // Down to the ground (the bottom of a base under both ends: a chassis, a mounting plate), so
    // a run can drop to it and keep to it; never below it (under the chassis, through its floor
    // plate). A part on its own, whatever is lowest, is no ground: below it is just more room.
    let boxes = space.boxes();
    let base = boxes
        .iter()
        .filter(|(l, h)| {
            [ta, tb]
                .iter()
                .all(|t| (0..2).all(|k| t[k] >= l[k] - 1.0 && t[k] <= h[k] + 1.0))
        })
        .min_by(|x, y| x.0[2].total_cmp(&y.0[2]))
        .copied();
    let lowest = boxes
        .iter()
        .map(|(l, _)| l[2])
        .fold(f64::INFINITY, f64::min);
    let base = base.filter(|(l, _)| (l[2] - lowest).abs() < 1.0);
    let floor = base.map_or(f64::INFINITY, |(l, _)| l[2]);
    // (Over the base only: off its edge, below its top is just air.)
    let over_base = |p: V3| base.is_some_and(|(l, h)| (0..2).all(|k| p[k] >= l[k] && p[k] <= h[k]));
    if floor.is_finite() && floor < ta[2].min(tb[2]) {
        lo[2] = if lo[2] < floor {
            floor
        } else {
            floor.max(lo[2] - 60.0)
        };
    }
    let mut hi: V3 = std::array::from_fn(|k| ta[k].max(tb[k]) + margin);
    // A wire duct near both ends (not far out of the way between them): the search takes it in,
    // across its whole width and up its walls, so the route can be laid in it.
    let channels = space.channels();
    let xy_to = |p: V3, l: V3, h: V3| {
        let d: Vec<f64> = (0..2)
            .map(|k| (l[k] - p[k]).max(p[k] - h[k]).max(0.0))
            .collect();
        d[0].hypot(d[1])
    };
    for (cl, ch) in &channels {
        let (da, db) = (xy_to(ta, *cl, *ch), xy_to(tb, *cl, *ch));
        let k = if ch[0] - cl[0] >= ch[1] - cl[1] { 0 } else { 1 };
        // (Out of the way, or not alongside the stretch between the ends.)
        if da + db > 0.8 * span + 80.0 || ch[k] < lo[k] || cl[k] > hi[k] {
            continue;
        }
        let along_x = ch[0] - cl[0] >= ch[1] - cl[1];
        let across = if along_x { 1 } else { 0 };
        lo[across] = lo[across].min(cl[across] - 2.0);
        hi[across] = hi[across].max(ch[across] + 2.0);
        hi[2] = hi[2].max(ch[2] + 2.0);
    }
    // Inside the base's footprint (a chassis, an enclosure): a wall thinner than a cube can fall
    // between cube centers, and a route round the outside of the box is no route.
    if let Some((bl, bh)) = base
        && floor < ta[2].min(tb[2])
    {
        for k in 0..2 {
            lo[k] = lo[k].max(bl[k]);
            hi[k] = hi[k].min(bh[k]);
        }
    }
    // Fine enough to turn in the gap between neighboring pins.
    // (Near a stripped-back end only a conductor needs the room: cubes its size.)
    let mut cell = if costs.thin_reach.iter().any(|r| *r > 0.0) {
        costs.thin
    } else {
        costs.outside
    }
    .max(1.8);
    let count = |c: f64| {
        (0..3)
            .map(|k| ((hi[k] - lo[k]) / c).ceil() as usize + 1)
            .product::<usize>()
    };
    // (Fewer cubes when a face to run along doubles the search's states: its memory stays the same.)
    let budget = if costs.planes.is_empty() {
        costs.cubes
    } else {
        costs.cubes / 2
    };
    while count(cell) > budget {
        cell *= 1.15;
    }
    // Aligned so end A's tip is a node.
    let origin: V3 = std::array::from_fn(|k| ta[k] - ((ta[k] - lo[k]) / cell).ceil() * cell);
    let n: [usize; 3] = std::array::from_fn(|k| ((hi[k] - origin[k]) / cell).ceil() as usize + 1);
    let g = Grid { origin, cell, n };

    // What the parts fill.
    let mut filled = occupancy(&g, space, ta, tb)?;
    // A part thinner than a cube (a circuit board, a barrier plate) can fall between cube centers:
    // its box taken as solid, a cube's half either side of it across its thickness. (Not the
    // base the ends stand on: that's the ground.)
    for (l, h) in &boxes {
        let size: V3 = std::array::from_fn(|k| h[k] - l[k]);
        let thin = (0..3)
            .min_by(|a, b| size[*a].total_cmp(&size[*b]))
            .unwrap_or(2);
        if size[thin] >= cell || base.is_some_and(|(bl, bh)| bl == *l && bh == *h) {
            continue;
        }
        let pad: V3 = std::array::from_fn(|k| if k == thin { 0.5 * cell } else { 0.0 });
        let lo_c = g.nearest(sub(*l, pad));
        let hi_c = g.nearest(add(*h, pad));
        for z in lo_c[2].max(0)..=hi_c[2].min(g.n[2] as i64 - 1) {
            for y in lo_c[1].max(0)..=hi_c[1].min(g.n[1] as i64 - 1) {
                for x in lo_c[0].max(0)..=hi_c[0].min(g.n[0] as i64 - 1) {
                    let p = g.pos([x, y, z]);
                    if (0..3).all(|k| p[k] >= l[k] - pad[k] && p[k] <= h[k] + pad[k])
                        && let Some(j) = g.idx([x, y, z])
                    {
                        filled[j] = true;
                    }
                }
            }
        }
    }
    // The base's top (where its floor plate ends, going up from its bottom: the lowest of a few
    // places across the search, so a part standing on it isn't taken for it), and all below it
    // solid ground: a plate thinner than a cube can fall between cube centers, and the cubes over
    // it must still know it's there (it's what they rest on).
    let floor_top = if floor.is_finite() && floor < ta[2].min(tb[2]) {
        let mut cols = Vec::new();
        for fx in [0.15, 0.5, 0.85] {
            for fy in [0.15, 0.5, 0.85] {
                let c = [lo[0] + fx * (hi[0] - lo[0]), lo[1] + fy * (hi[1] - lo[1])];
                if over_base([c[0], c[1], floor]) {
                    cols.push(c);
                }
            }
        }
        let steps = 120;
        let pts: Vec<V3> = cols
            .iter()
            .flat_map(|c| (0..steps).map(move |k| [c[0], c[1], floor + 0.3 + 0.25 * k as f64]))
            .collect();
        let inside = space.inside(&pts)?;
        let mut top = f64::INFINITY;
        for (ci, _) in cols.iter().enumerate() {
            let col = &inside[ci * steps..(ci + 1) * steps];
            // Solid from (just over) the bottom up, then not: the plate's top there.
            if let Some(k0) = col.iter().take(12).position(|x| *x)
                && let Some(k) = col[k0..].iter().position(|x| !*x)
            {
                top = top.min(floor + 0.3 + 0.25 * (k0 + k) as f64);
            }
        }
        if top.is_finite() { top } else { floor }
    } else {
        f64::NEG_INFINITY
    };
    if floor_top.is_finite() {
        for (i, f) in filled.iter_mut().enumerate() {
            let p = g.pos(g.cell_of(i));
            if p[2] < floor_top && over_base(p) {
                *f = true;
            }
        }
    }
    // Too close for the cable: cubes beside a filled one are looked at again, at the cable's
    // own clearance (its radius and a little) along each axis, not a whole cube's width (which
    // shut the narrow gaps by pins and walls). Those that pass are dearer to run through.
    let clear = r_self + 0.3;
    let mut blocked = filled.clone();
    let mut near = vec![false; g.len()];
    let beside = |i: usize, reach: i64, filled: &[bool]| {
        let c = g.cell_of(i);
        for dz in -reach..=reach {
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    if let Some(j) = g.idx([c[0] + dx, c[1] + dy, c[2] + dz])
                        && filled[j]
                    {
                        return true;
                    }
                }
            }
        }
        false
    };
    let edge: Vec<usize> = (0..g.len())
        .filter(|i| !filled[*i] && beside(*i, 1, &filled))
        .collect();
    // Only toward a filled cube beside it, face to face (one beside it across an edge or a
    // corner is further than the clearance at these sizes): a point or two per cube, not six.
    let mut probes: Vec<V3> = Vec::new();
    let mut owner: Vec<usize> = Vec::new();
    for (k, i) in edge.iter().enumerate() {
        let c = g.cell_of(*i);
        let p = g.pos(c);
        for d in 0..6 {
            let v = DIRS[d];
            if g.idx([c[0] + v[0] as i64, c[1] + v[1] as i64, c[2] + v[2] as i64])
                .is_some_and(|j| filled[j])
            {
                probes.push(add(p, scale(dir_vec(d), clear)));
                owner.push(k);
            }
        }
    }
    // The same again at a single conductor's clearance, near the ends.
    let clear_thin = costs.thin / 2.0 + 0.3;
    let near_tip = |p: V3| dist(p, ta) < costs.thin_reach[0] || dist(p, tb) < costs.thin_reach[1];
    let thin_probes: Vec<(usize, V3)> = if costs.thin < costs.outside - 1e-6 {
        owner
            .iter()
            .zip(&probes)
            .filter(|(k, _)| near_tip(g.pos(g.cell_of(edge[**k]))))
            .map(|(k, q)| {
                let p = g.pos(g.cell_of(edge[*k]));
                (*k, add(p, scale(sub(*q, p), clear_thin / clear)))
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut all_probes = probes.clone();
    all_probes.extend(thin_probes.iter().map(|x| x.1));
    let hit_all = space.inside(&all_probes)?;
    let (hit, hit_thin) = hit_all.split_at(probes.len());
    let mut too_close = vec![false; edge.len()];
    for (q, k) in owner.iter().enumerate() {
        too_close[*k] |= hit[q];
    }
    let mut too_close_thin = vec![false; edge.len()];
    for ((k, _), h) in thin_probes.iter().zip(hit_thin) {
        too_close_thin[*k] |= *h;
    }
    // Near the ends, the cubes a single conductor clears.
    let mut thin_ok = vec![false; g.len()];
    for (k, i) in edge.iter().enumerate() {
        if too_close[k]
            && !too_close_thin[k]
            && near_tip(g.pos(g.cell_of(*i)))
            && !thin_probes.is_empty()
        {
            thin_ok[*i] = true;
        }
    }
    for (k, i) in edge.iter().enumerate() {
        if too_close[k] {
            blocked[*i] = true;
        } else {
            near[*i] = true;
        }
    }
    // Other cables: their own cubes are out; those just beside them are their lane. Over or
    // under one is crossing it; by where one goes into its terminal is its way in.
    let mut lane = vec![false; g.len()];
    let mut over = vec![false; g.len()];
    let mut stub = vec![false; g.len()];
    // (A corner rounded at the bend radius cuts in a little: that much more room from them,
    // except by the tips, where wires into one block run side by side.)
    let cut_in = 0.3 * costs.bend;
    let free = 2.0 * costs.bend + 2.0 * cell + costs.thin_reach[0].max(costs.thin_reach[1]);
    // (Those of its bunch: right up to them, it's laid touching them.)
    let bunch_of = space.attract();
    for (route, r) in space.lanes() {
        let cut_in = if bunch_of.iter().any(|(b, _)| *b == route) {
            0.0
        } else {
            cut_in
        };
        let touch = r + r_self + costs.gap;
        let beside = touch + cell * 1.5;
        // One on the same terminal as this one's end (wires sharing a screw): by that end it
        // isn't in the way, only beside it (they come in side by side).
        let near_end = |t: V3| {
            route
                .first()
                .is_some_and(|e| dist(*e, t) < 3.0 * touch + 6.0)
                || route
                    .last()
                    .is_some_and(|e| dist(*e, t) < 3.0 * touch + 6.0)
        };
        // (Only its stub right at that terminal: past it, it's a cable like any other, and a
        // route through its loop up out of the block is a route through it.)
        let shared: Vec<V3> = [ta, tb]
            .into_iter()
            .filter(|t| near_end(*t))
            .filter_map(|t| {
                [route.first(), route.last()]
                    .into_iter()
                    .flatten()
                    .copied()
                    .min_by(|x, y| dist(*x, t).total_cmp(&dist(*y, t)))
            })
            .collect();
        // Its ends' way in (the last few millimeters to each terminal): kept clear of, unless
        // this one's end is right there too.
        let stub_len = 12.0f64.max(3.0 * touch);
        // (Not an end in a duct: no terminal there, it's where a cable's cores leave its jacket.)
        let ends: Vec<V3> = [route.first(), route.last()]
            .into_iter()
            .flatten()
            .copied()
            .filter(|e| {
                !channels
                    .iter()
                    .any(|(l, h)| (0..3).all(|k| e[k] > l[k] && e[k] < h[k]))
            })
            .collect();
        let mut along = 0.0;
        let total: f64 = route.windows(2).map(|w| dist(w[0], w[1])).sum();
        for w in route.windows(2) {
            let seg = dist(w[0], w[1]);
            let steps = (seg / (cell / 2.0)).ceil().max(1.0) as usize;
            for s in 0..=steps {
                let p = crate::geom::lerp(w[0], w[1], s as f64 / steps as f64);
                let at = along + seg * s as f64 / steps as f64;
                let by_end = ends.iter().any(|e| dist(*e, p) < stub_len + 0.01)
                    && (at < stub_len || total - at < stub_len);
                let mine = [ta, tb]
                    .iter()
                    .any(|t| ends.iter().any(|e| dist(*e, *t) < touch + cell));
                if by_end && !mine {
                    let c = g.nearest(p);
                    let reach = touch + 1.5 * cell;
                    let k = (reach / cell).ceil() as i64;
                    for dz in -k..(g.n[2] as i64 - c[2]) {
                        for dy in -k..=k {
                            for dx in -k..=k {
                                let Some(j) = g.idx([c[0] + dx, c[1] + dy, c[2] + dz]) else {
                                    continue;
                                };
                                let q = g.pos(g.cell_of(j));
                                if (q[0] - p[0]).hypot(q[1] - p[1]) < reach && q[2] > p[2] - reach {
                                    stub[j] = true;
                                }
                            }
                        }
                    }
                }
                // (Its whole way in to that terminal: up off the floor and in.)
                if shared.iter().any(|e| dist(p, *e) < 2.0 * touch + cell) {
                    continue;
                }
                let c = g.nearest(p);
                // Over or under it, out of its lane: crossing it.
                {
                    let k = (touch / cell).ceil() as i64;
                    // (All the way up and down: no cheaper for climbing higher over it.)
                    for dz in -c[2]..(g.n[2] as i64 - c[2]) {
                        for dy in -k..=k {
                            for dx in -k..=k {
                                let Some(j) = g.idx([c[0] + dx, c[1] + dy, c[2] + dz]) else {
                                    continue;
                                };
                                let q = g.pos(g.cell_of(j));
                                if (q[0] - p[0]).hypot(q[1] - p[1]) < touch
                                    && (q[2] - p[2]).abs() >= touch
                                {
                                    over[j] = true;
                                }
                            }
                        }
                    }
                }
                let k = (beside / cell).ceil() as i64;
                for dz in -k..=k {
                    for dy in -k..=k {
                        for dx in -k..=k {
                            let Some(j) = g.idx([c[0] + dx, c[1] + dy, c[2] + dz]) else {
                                continue;
                            };
                            let q = g.pos(g.cell_of(j));
                            let d = dist(q, p);
                            let by_tip = dist(q, ta) < free || dist(q, tb) < free;
                            // (In a duct no room for a corner's cut: wires lie loose there.)
                            let in_duct = channels
                                .iter()
                                .any(|(l, h)| (0..3).all(|k| q[k] > l[k] && q[k] < h[k]));
                            if d < touch + if by_tip || in_duct { 0.0 } else { cut_in } {
                                blocked[j] = true;
                            } else if d < beside && (q[2] - p[2]).abs() < 0.6 * cell {
                                // Beside it at its own height: cables lie side by side on a
                                // surface, not stacked on one another.
                                lane[j] = true;
                            }
                        }
                    }
                }
            }
            along += seg;
        }
    }

    // Bunch: beside the cables it's laid with, at their height (side by side, not on top).
    let mut attract = vec![false; g.len()];
    let attract_lanes = space.attract();
    for (route, r) in &attract_lanes {
        let touch = r + r_self + costs.gap;
        let beside = touch + cell * 1.5;
        // (Not by its terminals: there each goes its own way in.)
        let own_way = 3.0 * costs.bend + 2.0 * cell;
        let (first, last) = (route.first().copied(), route.last().copied());
        for w in route.windows(2) {
            let steps = (dist(w[0], w[1]) / (cell / 2.0)).ceil().max(1.0) as usize;
            for s in 0..=steps {
                let p = crate::geom::lerp(w[0], w[1], s as f64 / steps as f64);
                if [first, last]
                    .iter()
                    .flatten()
                    .any(|e| dist(*e, p) < own_way)
                {
                    continue;
                }
                let c = g.nearest(p);
                let k = (beside / cell).ceil() as i64;
                for dz in -k..=k {
                    for dy in -k..=k {
                        for dx in -k..=k {
                            let Some(j) = g.idx([c[0] + dx, c[1] + dy, c[2] + dz]) else {
                                continue;
                            };
                            let q = g.pos(g.cell_of(j));
                            let d = dist(q, p);
                            // (Not in a wire duct: there each wire goes by its own slot and lies
                            // loose, the duct holding them; a harness is side by side out of it.)
                            let in_duct = channels.iter().any(|(l, h)| {
                                (0..3).all(|k| q[k] > l[k] - 1.0 && q[k] < h[k] + 1.0)
                            });
                            if d >= touch - 0.25 * cell
                                && d < beside
                                && (q[2] - p[2]).abs() < 0.6 * cell
                                && !in_duct
                            {
                                attract[j] = true;
                            }
                        }
                    }
                }
            }
        }
    }
    // (Bunch sets how cheap its own wires are; a harness already laid draws a new wire a little
    // more than a duct does.)
    let attract_cost = match prefs().attract_cost {
        c if c > 0.0 => c,
        _ => 0.15,
    };

    // Nothing below the ground (the lowest part's bottom): never under a chassis.
    if floor.is_finite() && floor < ta[2].min(tb[2]) {
        for (i, b) in blocked.iter_mut().enumerate() {
            let p = g.pos(g.cell_of(i));
            if p[2] < floor && over_base(p) {
                *b = true;
            }
        }
    }
    for (p, r) in &costs.avoid {
        for i in 0..g.len() {
            if !blocked[i] && dist(g.pos(g.cell_of(i)), *p) < *r {
                blocked[i] = true;
            }
        }
    }
    // Under a part, in a gap only a few millimeters high (a DIN rail's channel under the devices
    // clipped onto it, under a device standing off the plate): no way for a cable; it's laid on
    // surfaces in the open, not threaded under things. (Not by its own ends.)
    let mut tunnels = 0usize;
    for i in 0..g.len() {
        if blocked[i] {
            continue;
        }
        let c = g.cell_of(i);
        let p = g.pos(c);
        if dist(p, ta) < free || dist(p, tb) < free {
            continue;
        }
        let shut_at = |dz: i64| g.idx([c[0], c[1], c[2] + dz]).is_some_and(|j| filled[j]);
        if (1..=2).any(|k| shut_at(k)) && (1..=2).any(|k| shut_at(-k)) {
            blocked[i] = true;
            tunnels += 1;
        }
    }
    // Wire ducts: their walls are fingers with slots between, and wires go in and out through
    // the slots. Each wall is probed along its length at each height of the grid; where a slot
    // the cable fits through lines up with a cube (within half a cube), the cubes straight
    // through the wall there are opened, to be crossed square to the wall only, and the crossing
    // is moved onto the slot after (see [`shifted`]).
    let mut port_axis = vec![u8::MAX; g.len()];
    // (And for a bend's length either side of the wall, straight on: a bend rounded right by the
    // wall would cut through a finger.)
    let mut no_turn = vec![false; g.len()];
    let mut port_shift: std::collections::HashMap<usize, V3> = std::collections::HashMap::new();
    let clearance = r_self + 0.3;
    let mut duct_log = String::new();
    let near_tip_p = |p: V3| dist(p, ta) < costs.thin_reach[0] || dist(p, tb) < costs.thin_reach[1];
    for (cl, ch) in &channels {
        let k = if ch[0] - cl[0] >= ch[1] - cl[1] { 0 } else { 1 };
        let m = 1 - k;
        let (span_lo, span_hi) = (
            cl[k].max(g.origin[k]),
            ch[k].min(g.pos([g.n[0] as i64 - 1, g.n[1] as i64 - 1, 0])[k]),
        );
        if span_hi - span_lo < 2.0 * cell {
            continue;
        }
        // Its floor (thin too): how high, up the middle of it; the cubes in it shut.
        let mut pts = Vec::new();
        for q in 0..5 {
            for st in 0..60 {
                let mut p = [0.0; 3];
                p[k] = span_lo + (q as f64 + 0.5) / 5.0 * (span_hi - span_lo);
                p[m] = 0.5 * (cl[m] + ch[m]);
                p[2] = cl[2] + 0.2 * st as f64;
                pts.push(p);
            }
        }
        let ins = space.inside(&pts)?;
        let mut ftop = cl[2];
        for q in 0..5 {
            let col = &ins[q * 60..(q + 1) * 60];
            if let Some(first) = col.iter().position(|x| *x) {
                let run = col[first..].iter().position(|x| !*x).unwrap_or(60 - first);
                ftop = ftop.max(cl[2] + 0.2 * (first + run) as f64);
            }
        }
        for i in 0..g.len() {
            let p = g.pos(g.cell_of(i));
            if (0..2).all(|a| p[a] > cl[a] && p[a] < ch[a])
                && p[2] < ftop + clearance
                && p[2] > cl[2] - cell
            {
                blocked[i] = true;
            }
        }
        for side in [0usize, 1] {
            let face = if side == 0 { cl[m] } else { ch[m] };
            let inward = if side == 0 { 1.0 } else { -1.0 };
            // The wall: how thick (its thickest, at a finger).
            const STEPS: usize = 50;
            // (Many places, unevenly apart, at three heights: samples a slot pitch apart could
            // all fall in slots.)
            let along: Vec<(f64, f64)> = (0..37)
                .flat_map(|q| {
                    let l = span_lo + (q as f64 + 0.37) / 37.0 * (span_hi - span_lo);
                    [0.25, 0.5, 0.75].map(|f| (l, cl[2] + f * (ch[2] - cl[2])))
                })
                .collect();
            let mut pts = Vec::new();
            for (l, z) in &along {
                for st in 0..STEPS {
                    let mut p = [0.0; 3];
                    p[k] = *l;
                    p[m] = face + inward * (0.1 + 0.2 * st as f64);
                    p[2] = *z;
                    pts.push(p);
                }
            }
            let ins = space.inside(&pts)?;
            let (mut w0, mut w1) = (f64::INFINITY, f64::NEG_INFINITY);
            for q in 0..along.len() {
                let col = &ins[q * STEPS..(q + 1) * STEPS];
                if let Some(first) = col.iter().position(|x| *x) {
                    let run = col[first..]
                        .iter()
                        .position(|x| !*x)
                        .unwrap_or(STEPS - first);
                    w0 = w0.min(0.1 + 0.2 * first as f64);
                    w1 = w1.max(0.1 + 0.2 * (first + run) as f64);
                }
            }
            if !w0.is_finite() || w1 - w0 > 8.0 {
                duct_log.push_str(&format!(
                    " [duct at {:?}: no wall found on side {side}]",
                    cl.map(|x| x.round())
                ));
                continue;
            }
            let mid = face + inward * 0.5 * (w0 + w1);
            // The cubes straight through the wall, each side out to the cable's clearance.
            let (a_lo, a_hi) = {
                let (x0, x1) = (face + inward * w0, face + inward * w1);
                (
                    x0.min(x1) - clearance - 0.5 * cell,
                    x0.max(x1) + clearance + 0.5 * cell,
                )
            };
            // The wall itself, all of it, shut (thinner than a cube, it falls between cube
            // centers): only its slots, below, are opened.
            for i in 0..g.len() {
                let p = g.pos(g.cell_of(i));
                if p[m] >= a_lo
                    && p[m] <= a_hi
                    && p[k] >= cl[k] - 0.5 * cell
                    && p[k] <= ch[k] + 0.5 * cell
                    && p[2] <= ch[2] + clearance
                {
                    blocked[i] = true;
                }
            }
            // Its slots, for the cable; and near a stripped end, for a single conductor (a
            // multi-core's jacket is off there: its cores go through a slot it doesn't fit).
            let mut sizes = vec![(clearance, false)];
            if costs.thin < costs.outside - 1e-6 && costs.thin_reach.iter().any(|r| *r > 0.0) {
                sizes.push((costs.thin / 2.0 + 0.3, true));
            }
            for (cr, thin_only) in sizes {
                // Its slots, at each height of the grid: where the cable's middle may cross.
                let step = 0.5;
                let nl = ((span_hi - span_lo) / step).ceil() as usize + 1;
                let zs: Vec<i64> = (0..g.n[2] as i64)
                    .filter(|zc| {
                        let z = g.pos([0, 0, *zc])[2];
                        z > cl[2] + cr && z < ch[2] - cr
                    })
                    .collect();
                let mut pts = Vec::new();
                for zc in &zs {
                    let z = g.pos([0, 0, *zc])[2];
                    for dz in [-cr, 0.0, cr] {
                        for q in 0..nl {
                            let mut p = [0.0; 3];
                            p[k] = span_lo + q as f64 * step;
                            p[m] = mid;
                            p[2] = z + dz;
                            pts.push(p);
                        }
                    }
                }
                let ins = space.inside(&pts)?;
                let mut cand: Vec<(usize, f64)> = Vec::new();
                for (zi, zc) in zs.iter().enumerate() {
                    let free_at = |q: usize| (0..3).all(|hh| !ins[(zi * 3 + hh) * nl + q]);
                    let mut q = 0;
                    while q < nl {
                        if !free_at(q) {
                            q += 1;
                            continue;
                        }
                        let s0 = q;
                        while q < nl && free_at(q) {
                            q += 1;
                        }
                        // (Free to the end of what was probed: the duct's end, or past the search.)
                        if s0 == 0 || q == nl {
                            continue;
                        }
                        let (c0, c1) = (
                            span_lo + s0 as f64 * step + cr,
                            span_lo + (q - 1) as f64 * step - cr,
                        );
                        if c1 < c0 {
                            continue;
                        }
                        for ck in 0..g.n[k] as i64 {
                            let mut cc = [0i64; 3];
                            cc[k] = ck;
                            let l = g.pos(cc)[k];
                            if l < c0 - 0.5 * cell || l > c1 + 0.5 * cell {
                                continue;
                            }
                            let sh = l.clamp(c0, c1) - l;
                            for cm in 0..g.n[m] as i64 {
                                let mut cc = [0i64; 3];
                                cc[k] = ck;
                                cc[m] = cm;
                                cc[2] = *zc;
                                let p = g.pos(cc);
                                if p[m] < a_lo - costs.bend || p[m] > a_hi + costs.bend {
                                    continue;
                                }
                                if thin_only && !near_tip_p(p) {
                                    continue;
                                }
                                if let Some(j) = g.idx(cc) {
                                    if p[m] < a_lo || p[m] > a_hi {
                                        no_turn[j] = true;
                                    } else {
                                        cand.push((j, sh));
                                    }
                                }
                            }
                        }
                    }
                }
                // Opened where only the duct was in the way (another part beside it stays).
                let mut pts = Vec::new();
                for (j, sh) in &cand {
                    let mut p = g.pos(g.cell_of(*j));
                    p[k] += sh;
                    pts.push(p);
                    for (ax, sg) in [(k, 1.0), (k, -1.0), (2, 1.0), (2, -1.0)] {
                        let mut q = p;
                        q[ax] += sg * cr;
                        pts.push(q);
                    }
                }
                let ins = space.inside(&pts)?;
                for (n_, (j, sh)) in cand.iter().enumerate() {
                    if ins[n_ * 5..n_ * 5 + 5].iter().any(|x| *x) {
                        continue;
                    }
                    blocked[*j] = false;
                    port_axis[*j] = m as u8;
                    let mut v = [0.0; 3];
                    v[k] = *sh;
                    port_shift.insert(*j, v);
                }
            }
        }
    }
    let start = g.idx(g.nearest(ta));
    let goal = g.idx(g.nearest(tb));
    let (Some(start), Some(goal)) = (start, goal) else {
        return Ok(None);
    };
    // The tips sit by their parts: never out themselves.
    blocked[start] = false;
    blocked[goal] = false;

    // Headings: leaving A along its way out; arriving at B along the way into it.
    let start_dir = a.out.map(nearest_dir);
    let goal_dir = b.out.map(|o| nearest_dir(scale(o, -1.0)));
    // Straight out of each tip, as far as a bend takes, the cable leaves its face: open unless
    // a part is there (a terminal among others is close to its neighbors and their cables;
    // the route found is probed against them all afterwards).
    let reach = ((costs.bend / cell).ceil() as i64 + 1).max(2);
    // (Kept open by the checks after, too: a terminal is close to its neighbors, and a check
    // that shut its way out shut the route in.)
    let mut opening = vec![(0i64, start), (0, goal)];
    for (at, d) in [(start, start_dir), (goal, b.out.map(nearest_dir))] {
        let Some(d) = d else { continue };
        let (c, v) = (g.cell_of(at), DIRS[d]);
        for k in 1..=reach {
            let Some(j) = g.idx([
                c[0] + v[0] as i64 * k,
                c[1] + v[1] as i64 * k,
                c[2] + v[2] as i64 * k,
            ]) else {
                break;
            };
            if filled[j] {
                break;
            }
            blocked[j] = false;
            opening.push((k, j));
        }
    }
    let to_origin = |p: V3| unit(scale(p, -1.0));

    // Resting on a working surface: a broad flat part just below, or just beside (a floor, a
    // mounting plate, a wall, a shelf: filled across its neighbors too, not a pin or a corner).
    // Runs there are cheapest: cables keep to the surfaces, as they're run in panels and plant,
    // and leave them to rise into the devices they go to.
    // 2: on a floor (a surface below), 1: beside a wall, 0: neither.
    let mut rest = vec![0u8; g.len()];
    for i in 0..g.len() {
        if blocked[i] {
            continue;
        }
        let c = g.cell_of(i);
        'dirs: for d in [5usize, 0, 1, 2, 3] {
            let v = DIRS[d];
            // The two axes across this direction.
            let across: Vec<usize> = (0..3).filter(|k| v[*k] == 0).collect();
            for dist_ in 1..=2i64 {
                let base = [
                    c[0] + v[0] as i64 * dist_,
                    c[1] + v[1] as i64 * dist_,
                    c[2] + v[2] as i64 * dist_,
                ];
                let broad = (-1..=1).all(|p| {
                    (-1..=1).all(|q| {
                        let mut at = base;
                        at[across[0]] += p;
                        at[across[1]] += q;
                        g.idx(at).is_some_and(|j| filled[j])
                    })
                });
                if broad {
                    rest[i] = if d == 5 { 2 } else { 1 };
                    break 'dirs;
                }
                if g.idx(base).is_some_and(|j| !blocked[j]) {
                    break;
                }
            }
        }
    }
    // On a routing plane the user picked: just off it, on its open side, over its part.
    let mut plane = vec![false; g.len()];
    for (pt, n, lo, hi) in &costs.planes {
        for i in 0..g.len() {
            if blocked[i] {
                continue;
            }
            let p = g.pos(g.cell_of(i));
            let off = dot(sub(p, *pt), *n);
            let over = (0..3).all(|k| p[k] >= lo[k] - cell && p[k] <= hi[k] + cell);
            if over && off > 0.0 && off < r_self + 1.5 * cell {
                plane[i] = true;
            }
        }
    }
    // The ground: the lowest broad surface in reach (a chassis floor, a mounting plate). Cables
    // keep to it and go over the parts on it only where they must: a run on the ground costs
    // least, on top of a part more, and every millimeter up off the ground a little more.
    let ground_z = (0..g.len())
        .filter(|i| rest[*i] == 2)
        .map(|i| g.pos(g.cell_of(i))[2])
        .fold(f64::INFINITY, f64::min);
    let ground_z = if ground_z.is_finite() {
        ground_z
    } else {
        ta[2].min(tb[2])
    };
    let up = |j: usize| (g.pos(g.cell_of(j))[2] - ground_z).max(0.0);
    let on_ground = |j: usize| up(j) < 0.6 * cell;
    let turn = 1.5 * costs.bend + cell;
    // Between two parts through a short gap (the space between two terminal blocks in a row, a
    // slot between a device and the next): parts close on both sides, the gap no longer than
    // it's wide. Cables run along a row of parts (an aisle, a wall), not through it.
    // (Not by its own ends: a terminal may be in such a gap.)
    // In a duct: over its floor, between its walls, below their tops.
    let in_channel = |p: V3, pad: f64| {
        channels
            .iter()
            .any(|(l, h)| (0..3).all(|k| p[k] > l[k] - pad && p[k] < h[k] + pad))
    };
    let duct: Vec<bool> = (0..g.len())
        .map(|i| !blocked[i] && in_channel(g.pos(g.cell_of(i)), 0.0))
        .collect();
    let mut slot = vec![false; g.len()];
    {
        let reach = (14.0 / cell).ceil() as i64;
        let side_dist = |c: [i64; 3], k: usize, sgn: i64| -> Option<i64> {
            (1..=reach).find(|n| {
                let mut q = c;
                q[k] += sgn * n;
                g.idx(q).is_some_and(|j| filled[j])
            })
        };
        let walled = |c: [i64; 3], k: usize| -> Option<i64> {
            Some(side_dist(c, k, 1)? + side_dist(c, k, -1)?)
        };
        let keep_clear = r_self + 2.0 * cell;
        for i in 0..g.len() {
            // (A duct's fingers make gaps that are its way in: no gap to keep out of.)
            if blocked[i] || filled[i] || in_channel(g.pos(g.cell_of(i)), 2.0 * cell) {
                continue;
            }
            let c = g.cell_of(i);
            for k in 0..2 {
                let Some(w) = walled(c, k) else { continue };
                let width = w as f64 * cell;
                if width < r_self * 2.0 {
                    continue;
                }
                // How far the gap runs on, square to its sides.
                let m = 1 - k;
                let limit = ((1.2 * width) / cell).ceil() as i64 + 1;
                let mut run = 1;
                for sgn in [1i64, -1] {
                    for n in 1..=limit {
                        let mut q = c;
                        q[m] += sgn * n;
                        if g.idx(q).is_some_and(|j| !filled[j]) && walled(q, k).is_some() {
                            run += 1;
                        } else {
                            break;
                        }
                    }
                }
                if (run as f64) * cell < 1.2 * width {
                    let p = g.pos(c);
                    // (Nor over or in the parts its ends are on: into a screw between the
                    // barriers of its own terminal strip.)
                    let on_end_part = costs.end_parts.iter().any(|(lo, hi)| {
                        (0..3).all(|k| p[k] > lo[k] - r_self - cell && p[k] < hi[k] + r_self + cell)
                    });
                    if dist(p, ta) > keep_clear && dist(p, tb) > keep_clear && !on_end_part {
                        slot[i] = true;
                    }
                }
            }
        }
    }
    ATTRACT_SEEN.with(|x| {
        x.set((
            attract.iter().filter(|a| **a).count(),
            attract
                .iter()
                .zip(&blocked)
                .filter(|(a, b)| **a && !**b)
                .count(),
        ))
    });
    // By a terminal well up off the ground (on top of a part): no cheaper on the ground there;
    // a cable comes to it across at its height, not down to the floor beside it and back up.
    let high_tips: Vec<V3> = [ta, tb]
        .into_iter()
        .filter(|t| t[2] - ground_z > costs.bend)
        .collect();
    let dip_reach = 4.0 * costs.bend;
    let dip = |j: usize| {
        let p = g.pos(g.cell_of(j));
        high_tips
            .iter()
            .any(|t| (p[0] - t[0]).hypot(p[1] - t[1]) < dip_reach)
    };
    let wt = WEIGHTS.with(|x| x.get());
    // Where there are ducts, a wire runs in them for all but its way to and from its terminals
    // (as a panel is wired: out of the device into the duct beside it, along the duct, out by its
    // other terminal). Near each end (as far as the nearest duct, and room for two bends) it
    // goes as it must; further off, out of the ducts costs more. A short jumper between two
    // terminals near each other is near its ends all the way.
    let has_duct = duct.iter().any(|x| *x);
    let local = |t: V3| {
        let to_duct = channels
            .iter()
            .map(|(l, h)| {
                let d: Vec<f64> = (0..2)
                    .map(|k| (l[k] - t[k]).max(t[k] - h[k]).max(0.0))
                    .collect();
                d[0].hypot(d[1])
            })
            .fold(f64::INFINITY, f64::min);
        (to_duct + 2.0 * costs.bend + 2.0 * cell).max(25.0)
    };
    let (local_a, local_b) = (local(ta), local(tb));
    let far_off = |j: usize| {
        let p = g.pos(g.cell_of(j));
        dist(p, ta) > local_a && dist(p, tb) > local_b
    };
    let step_cost = |j: usize| {
        // Low and together first: beside another cable (a bunch), then on the floor, then along
        // a wall; open air costs full, right beside a part more.
        // Length first (the route is pulled tight after: the grid only chooses which way round
        // things it goes): surfaces a little cheaper, so a run that can lie on one does.
        let m = if attract[j] && !blocked[j] {
            attract_cost
        } else if lane[j] && (rest[j] == 2 || plane[j]) {
            // Side by side on the floor (or a routing plane): best of all.
            0.7 * costs.lane.min(0.6)
        } else if plane[j] {
            0.5
        } else if lane[j] && rest[j] == 1 {
            // Beside another along a wall. (Not in the air: two cables hanging together off a
            // part isn't a run laid together.)
            costs.lane.min(0.6) * 1.2
        } else if rest[j] == 2 && on_ground(j) && !dip(j) {
            wt.floor
        } else if rest[j] == 1 && up(j) < 2.0 * cell {
            wt.wall_low
        } else if rest[j] == 1 {
            // Up a wall (tied to it), climbing to where it must go over.
            wt.wall_up
        } else if rest[j] == 2 {
            // On top of a part: the way across it when that's the short way.
            wt.top
        } else if near[j] {
            wt.near
        } else {
            // In the air: a cable is laid on surfaces and tied down, not strung across; only its
            // way out of a terminal (down to a surface) and over a part it must cross are in air.
            wt.air
        };
        // Over the part an end is on (beyond its way straight out): dearer, so it gets off the
        // part by its nearest edge.
        let over_own = {
            let p = g.pos(g.cell_of(j));
            // (Not on the wire's own way back over its terminal: a screw on a strip under a
            // cover is come to over the strip, square to it, from where the wire runs on.)
            let own_lane = [(ta, a.out), (tb, b.out)].iter().any(|(t, o)| {
                let Some(o) = o else { return false };
                let hz = [o[0], o[1], 0.0];
                if hz[0].hypot(hz[1]) < 0.5 {
                    return false;
                }
                let across = [-hz[1], hz[0], 0.0];
                let across = scale(across, 1.0 / hz[0].hypot(hz[1]));
                dot(sub(p, *t), across).abs() < r_self + cell
            });
            !own_lane
                && costs.end_parts.iter().any(|(lo, hi)| {
                    (0..2).all(|k| p[k] > lo[k] - r_self && p[k] < hi[k] + r_self)
                        && p[2] > hi[2] - 1.0
                        && p[2] < hi[2] + 40.0
                })
        };
        let m = if slot[j] && !attract[j] {
            m.max(wt.slot)
        } else {
            m
        };
        // In a duct: where wires are meant to run.
        let m = if duct[j] && !attract[j] {
            m.min(wt.duct)
        } else {
            m
        };
        let m = if has_duct && !duct[j] && !attract[j] && far_off(j) {
            m * wt.off_duct
        } else {
            m
        };
        let extra = if stub[j] && !attract[j] {
            wt.stub
        } else if over[j] && !lane[j] && !attract[j] && !duct[j] {
            // (Not in a duct: wires lie loose over one another there.)
            wt.cross
        } else {
            0.0
        };
        (m * (1.0 + wt.height * up(j)) * if over_own { wt.own } else { 1.0 } + extra) * cell
    };
    // (Each cube's price once: the search asks it millions of times.)
    let step_of: Vec<f64> = (0..g.len()).map(step_cost).collect();
    let map_log = String::new();
    if let Some(at) = MAP_AT
        .with(|m| m.get())
        .filter(|at| g.idx(g.nearest(*at)).is_some())
    {
        // x down the rows, y across; each cube: F part, b too close, else its price per cube
        // (0-9, tenths of a cube's length... capped).
        let c = g.nearest(at);
        let mut m = format!(
            "map at {at:?} cell {cell:.2} center {:?}:",
            g.pos(c).map(|x| (x * 10.0).round() / 10.0)
        );
        for dz in -2..=6i64 {
            m.push_str(&format!(" z{:.1}:", g.pos([c[0], c[1], c[2] + dz])[2]));
            for dx in -6..=6i64 {
                m.push('|');
                for dy in -10..=10i64 {
                    let cc = [c[0] + dx, c[1] + dy, c[2] + dz];
                    m.push(match g.idx(cc) {
                        None => 'x',
                        Some(j) if filled[j] => 'F',
                        Some(j) if blocked[j] => 'b',
                        Some(j) => {
                            char::from_digit(((step_of[j] / cell * 2.0).round() as u32).min(9), 10)
                                .unwrap_or('?')
                        }
                    });
                }
            }
        }
        if MAP_LOG.with(|l| l.borrow().is_empty()) {
            MAP_LOG.with(|l| *l.borrow_mut() = m.split('|').map(String::from).collect());
        }
    }
    let step_cost = |j: usize| step_of[j];
    let cheapest = if attract.iter().any(|x| *x) {
        attract_cost.min(0.7 * costs.lane.min(0.6))
    } else if lane.iter().any(|x| *x) {
        0.7 * costs.lane.min(0.6)
    } else if costs.planes.is_empty() {
        wt.floor.min(wt.wall_low).min(wt.top)
    } else {
        0.5f64.min(wt.floor).min(wt.wall_low)
    };
    let cheapest = if duct.iter().any(|x| *x) {
        cheapest.min(wt.duct)
    } else {
        cheapest
    };
    let h = |j: usize| {
        let c = g.cell_of(j);
        let e = g.cell_of(goal);
        // (The cheapest a step can be: on the ground, or beside another cable there when any
        // are about; weighted a fifth up, so the search heads for the goal sooner, at the cost
        // of routes at most that much dearer than the cheapest.)
        1.2 * cheapest
            * cell
            * ((c[0] - e[0]).abs() + (c[1] - e[1]).abs() + (c[2] - e[2]).abs()) as f64
            * 0.999
    };

    // Room to round each corner at the bend radius: two radii between turns, one from a tip.
    // (And a tenth more: a little straight between two bends, see `route::fillet_radii`.)
    let between = ((2.2 * costs.bend) / cell).ceil().max(1.0) as usize;
    let between = if costs.relaxed {
        let tight = if costs.thin_reach.iter().any(|r| *r > 0.0) {
            0.5 * costs.thin_bend
        } else {
            0.5 * costs.bend
        }
        .max(costs.own.min(costs.outside));
        ((2.2 * tight) / cell).ceil().max(1.0) as usize
    } else {
        between
    };
    // At a terminal a wire may bend tighter than in a run (half its bend radius), as it's
    // dressed by hand into a crowded block.
    // (No tighter, though, than the cable's own width: it's swept whole round that bend.)
    let tip_bend = if costs.thin_reach.iter().any(|r| *r > 0.0) {
        0.5 * costs.thin_bend
    } else {
        0.5 * costs.bend
    }
    .max(costs.own.min(costs.outside));
    let off_tip = (tip_bend / cell).ceil().max(1.0) as usize;
    // Into a tip that isn't square to the grid (a lug on a slant), the last run before it has two
    // bends to round: its own and the slant's.
    let square = |o: Option<V3>| o.is_none_or(|o| o.iter().filter(|x| x.abs() > 1e-3).count() <= 1);
    let off_tip_b = if square(b.out) {
        off_tip
    } else {
        (1.6 * tip_bend / cell).ceil().max(1.0) as usize
    };
    // (Only as far as it must go straight before it may turn: past that a check may shut the
    // way straight on, into a neighboring terminal, and it turns sooner.)
    let opening: Vec<usize> = opening
        .into_iter()
        .filter(|(k, _)| *k <= off_tip as i64)
        .map(|x| x.1)
        .collect();
    let runs = between + 1;
    // Between a tip's own bend (tighter) and the next: room for the two, less than two full ones.
    let between_tip = ((1.1 * (tip_bend + costs.bend)) / cell).ceil().max(1.0) as usize;
    // States: cube x heading x (turned yet: the first turn has its own preference) x how far
    // it has run since its last turn (up to `between`).
    // A face picked to run along is a place it must go: with one, each state also says whether
    // the route has been on it yet, and only a route that has reaches the end.
    let must_visit = plane.iter().any(|x| *x);
    let tw = if must_visit { 4 } else { 2 };
    let states = g.len() * 6 * tw * runs;
    // The route found is checked against the parts themselves, a fraction of a cube at a time
    // and at the cable's own size round it: a sheet thinner than a cube (a cover, a board) can
    // lie between cube centers. Where it passes through one, those cubes are shut and it's
    // looked for again on the same grid.
    // (How far it looks before giving up: more on a finer grid.)
    let cap = (40 * g.len()).clamp(1_500_000, 8_000_000);
    // (And no more than is left of what one route may take in all its tries: past that it's
    // given up, rather than a command running on for minutes.)
    let left = SEARCH_LEFT.with(|l| l.get());
    if left == 0 {
        *why = "no search left for this route".into();
        return Ok(None);
    }
    let cap = cap.min(left);
    let mut passes = 0;
    let mut shut_log = String::new();
    let mut repaired = 0usize;
    // (The last route found: when shutting where it touched leaves none, it's the best there is,
    // and the route's own checks after judge it.)
    let mut last: Option<(Vec<usize>, Vec<usize>)> = None;
    let (cells, dirs, expanded) = loop {
        let mut best = vec![f32::INFINITY; states];
        let mut from = vec![u32::MAX; states];
        let mut heap = BinaryHeap::new();
        // (t: bit 0 turned yet, bit 1 been on the face to run along.)
        let state = |i: usize, d: usize, t: usize, run: usize| {
            ((i * 6 + d) * tw + t) * runs + run.min(between)
        };
        let parts = |s: usize| {
            let run = s % runs;
            let rest = s / runs;
            (rest / (6 * tw), (rest / tw) % 6, rest % tw, run)
        };
        let firsts: Vec<usize> = match start_dir {
            Some(d) => vec![d],
            None => (0..6).collect(),
        };
        // Leaving a tip, it has a radius' room less to go before it may turn.
        let start_run = between.saturating_sub(off_tip);
        // Straight on out of a tip blocked (a housing's wall, a neighbor): it may turn at once
        // (the lead out of its face is straight already).
        let ahead_blocked = |at: usize, d: usize| {
            let (c, v) = (g.cell_of(at), DIRS[d]);
            g.idx([c[0] + v[0] as i64, c[1] + v[1] as i64, c[2] + v[2] as i64])
                .is_none_or(|j| blocked[j] && !thin_ok[j])
        };
        // (Shut in further on, before it may turn: it turns where the way on is shut, at the
        // tighter bend a terminal allows.)
        let start_run = match start_dir {
            Some(d) if ahead_blocked(start, d) => between,
            Some(d) => {
                let (c, v) = (g.cell_of(start), DIRS[d]);
                // (Shut just past where it may first turn, too: there it may have no way off to
                // the side either, so it may turn sooner.)
                let open = (1..=off_tip as i64 + 1)
                    .take_while(|k| {
                        g.idx([
                            c[0] + v[0] as i64 * k,
                            c[1] + v[1] as i64 * k,
                            c[2] + v[2] as i64 * k,
                        ])
                        .is_some_and(|j| !blocked[j] || thin_ok[j])
                    })
                    .count();
                if open <= off_tip {
                    between.saturating_sub(1)
                } else {
                    start_run
                }
            }
            None => start_run,
        };
        let firsts: Vec<usize> = match start_dir {
            Some(d) if ahead_blocked(start, d) => (0..6)
                .filter(|x| dir_vec(*x) != scale(dir_vec(d), -1.0))
                .collect(),
            _ => firsts,
        };
        let goal_dir = match b.out.map(nearest_dir) {
            Some(d) if ahead_blocked(goal, d) => None,
            _ => goal_dir,
        };
        for d in firsts {
            let s = state(
                start,
                d,
                if must_visit && plane[start] { 2 } else { 0 },
                start_run,
            );
            best[s] = 0.0;
            heap.push(Node {
                f: h(start),
                state: s,
            });
        }
        let mut found = None;
        let mut expanded = 0usize;
        while let Some(Node { state: s, .. }) = heap.pop() {
            let (i, d, t, run) = parts(s);
            if i == goal
                && goal_dir.is_none_or(|gd| gd == d)
                && run >= off_tip_b.min(between)
                && (!must_visit || t & 2 != 0)
            {
                found = Some(s);
                break;
            }
            expanded += 1;
            SEARCH_LEFT.with(|l| l.set(l.get().saturating_sub(1)));
            if expanded > cap {
                break;
            }
            let c = g.cell_of(i);
            for nd in 0..6 {
                // No going back on itself, and no turn until there's room to round it.
                if dir_vec(nd) == scale(dir_vec(d), -1.0) {
                    continue;
                }
                let v = DIRS[nd];
                // (Turning onto the straight into B's tip: that run ends at its tip's bend.)
                let into_goal = goal_dir == Some(nd) && {
                    let e = g.cell_of(goal);
                    (0..3).all(|k| v[k] != 0 || c[k] == e[k])
                        && (0..3).all(|k| v[k] == 0 || (e[k] - c[k]) * v[k] as i64 > 0)
                };
                if nd != d && run < between && !(into_goal && run >= between_tip) {
                    continue;
                }
                let Some(j) = g.idx([c[0] + v[0] as i64, c[1] + v[1] as i64, c[2] + v[2] as i64])
                else {
                    continue;
                };
                if blocked[j] && !thin_ok[j] {
                    continue;
                }
                // Through a duct's wall: straight across it, by a slot.
                if (port_axis[j] != u8::MAX && v[port_axis[j] as usize] == 0)
                    || ((port_axis[i] != u8::MAX || no_turn[i]) && nd != d)
                {
                    continue;
                }
                let mut cost = best[s] as f64 + step_cost(j);
                let mut nt = t | if must_visit && plane[j] { 2 } else { 0 };
                let mut nrun = run + 1;
                if nd != d {
                    cost += turn;
                    nrun = 1;
                    if t & 1 == 0 {
                        // (Its first turn, off the tip: the next may come sooner.)
                        nrun += between.saturating_sub(between_tip);
                        // The first turn off the face: toward the origin when there's a choice
                        // (parts right beside it are already dearer to pass).
                        // Down first (toward the lowest working surface), then toward the origin.
                        cost += 3.0 * cell * (1.0 + dir_vec(nd)[2]);
                        if let Some(o) = to_origin(g.pos(c)) {
                            cost += 0.5 * cell * (1.0 - dot(dir_vec(nd), o));
                        }
                        nt |= 1;
                    }
                }
                let ns = state(j, nd, nt, nrun);
                if (cost as f32) < best[ns] {
                    best[ns] = cost as f32;
                    from[ns] = s as u32;
                    heap.push(Node {
                        f: cost + h(j),
                        state: ns,
                    });
                }
            }
        }
        *why = format!(
            "{:?}x{cell:.1}mm, ground {ground_z:.1} (floor {floor:.1}..{floor_top:.1}), {expanded} expanded, start free {:?}",
            g.n,
            (0..6)
                .filter(|d| {
                    let v = DIRS[*d];
                    let c = g.cell_of(start);
                    g.idx([c[0] + v[0] as i64, c[1] + v[1] as i64, c[2] + v[2] as i64])
                        .is_some_and(|j| !blocked[j])
                })
                .collect::<Vec<_>>()
        );
        if found.is_none() && expanded < 200 && crate::entries::REPORT.with(|r| r.get()) {
            // (A map round A's tip: each height, x across, y down; F part, b too close, L by a
            // cable, A the tip.)
            let c = g.cell_of(start);
            for dz in -2..=3i64 {
                why.push_str(&format!("; z{dz}:"));
                for dy in (-6..=6i64).rev() {
                    why.push('|');
                    for dx in -3..=10i64 {
                        let cc = [c[0] + dx, c[1] + dy, c[2] + dz];
                        why.push(match g.idx(cc) {
                            None => 'x',
                            Some(j) if j == start => 'A',
                            Some(j) if filled[j] => 'F',
                            Some(j) if blocked[j] => 'b',
                            Some(j) if lane[j] => 'L',
                            Some(_) => '.',
                        });
                    }
                }
            }
        }
        if found.is_none() && expanded < 200 {
            // (Shut in at a tip: what's round the way straight out of each.)
            for (nm, at, d) in [("a", start, start_dir), ("b", goal, b.out.map(nearest_dir))] {
                let Some(d) = d else { continue };
                let (c, v) = (g.cell_of(at), DIRS[d]);
                why.push_str(&format!("; {nm} out {d}:"));
                for k in 0..=reach + 1 {
                    let cc = [
                        c[0] + v[0] as i64 * k,
                        c[1] + v[1] as i64 * k,
                        c[2] + v[2] as i64 * k,
                    ];
                    let Some(j) = g.idx(cc) else {
                        why.push_str(" edge");
                        break;
                    };
                    let mark = |j: usize| {
                        if filled[j] {
                            'F'
                        } else if blocked[j] {
                            'b'
                        } else {
                            '.'
                        }
                    };
                    let side: String = (0..6)
                        .map(|e| {
                            let w = DIRS[e];
                            g.idx([
                                cc[0] + w[0] as i64,
                                cc[1] + w[1] as i64,
                                cc[2] + w[2] as i64,
                            ])
                            .map_or('x', mark)
                        })
                        .collect();
                    why.push_str(&format!(" {}[{side}]", mark(j)));
                }
            }
        }
        let Some(mut s) = found else {
            if last.is_some() && costs.cubes > 40_000 && costs.coarse_ok {
                let mut coarse = costs.clone();
                coarse.cubes = 40_000;
                let mut w = String::new();
                if let Some(r) = route_why(a, b, coarse, space, &mut w)? {
                    *why = format!("{why}, none once shut: coarser: {w}");
                    return Ok(Some(r));
                }
            }
            match last.take() {
                Some((cells, dirs)) => {
                    why.push_str(" (none once shut: the last kept)");
                    break (cells, dirs, expanded);
                }
                None if !costs.relaxed => {
                    // No room anywhere for full bends: again with the terminal's tighter ones.
                    let mut tight = costs.clone();
                    tight.relaxed = true;
                    let mut w = String::new();
                    let r = route_why(a, b, tight, space, &mut w)?;
                    *why = format!("{why}; at tighter bends: {w}");
                    return Ok(r);
                }
                None => {
                    why.push_str(&map_log);
                    return Ok(None);
                }
            }
        };
        // Back to the start: the cubes, then only the turns kept.
        let (i0, d0, _, _) = parts(s);
        let mut cells = vec![i0];
        let mut dirs = vec![d0];
        while from[s] != u32::MAX {
            s = from[s] as usize;
            let (i, d, _, _) = parts(s);
            cells.push(i);
            dirs.push(d);
        }
        cells.reverse();
        dirs.reverse();
        passes += 1;
        let (_, _, at) = shifted(&g, &cells, &dirs, &port_shift);
        let shut = crossings(&g, &cells, &at, ta, tb, r_self, &costs, space)?;
        let shut: Vec<usize> = shut
            .into_iter()
            .filter(|j| !opening.contains(j) && !blocked[*j])
            .collect();
        // (A bunch's trunk at the bunch's width: three checks, not ten, before it goes at its
        // own width instead: where it doesn't fit it keeps finding more to shut.)
        if passes > 3 && !shut.is_empty() && !costs.coarse_ok {
            *why = format!("{why}, {repaired} shut{shut_log}, still meeting parts");
            return Ok(None);
        }
        if passes > 10 && !shut.is_empty() && costs.cubes > 40_000 {
            // Still meeting parts after all its checks: again on coarser cubes.
            let mut coarse = costs.clone();
            coarse.cubes = 40_000;
            let mut w = String::new();
            let r = route_why(a, b, coarse, space, &mut w)?;
            *why = format!("{why}, {repaired} shut{shut_log}, still meeting parts: coarser: {w}");
            return Ok(r);
        }
        if passes > 10 {
            break (cells, dirs, expanded);
        }
        if shut.is_empty() {
            break (cells, dirs, expanded);
        }
        last = Some((cells, dirs));
        if passes <= 3 && crate::entries::REPORT.with(|r| r.get()) {
            shut_log.push_str(&format!(
                " [shut {:?}]",
                shut.iter()
                    .take(6)
                    .map(|j| g.pos(g.cell_of(*j)).map(|x| x.round()))
                    .collect::<Vec<_>>()
            ));
        }
        repaired += shut.len();
        for j in shut {
            blocked[j] = true;
            thin_ok[j] = false;
        }
    };
    let _ = expanded;
    why.push_str(&format!(", {} checks, {repaired} shut", passes.min(10)));
    why.push_str(&map_log);
    // The turns, from A's tip (a node) to the node nearest B's tip (each crossing of a duct's
    // wall moved onto its slot).
    let (_, cp, _) = shifted(&g, &cells, &dirs, &port_shift);
    let mut corners = vec![ta];
    if cp.len() > 1 {
        corners.extend(cp[1..cp.len() - 1].iter().copied());
    }
    corners.push(g.pos(g.cell_of(goal)));
    if tunnels > 0 || !port_shift.is_empty() || !channels.is_empty() {
        why.push_str(&format!(
            ", {tunnels} under parts shut, {} duct slot cubes{duct_log}",
            port_shift.len()
        ));
    }
    // B's tip is within half a cube of its node: move the last corners onto it, each axis
    // taken up by the nearest run along that axis, so every run stays square.
    let delta = sub(tb, *corners.last().expect("corners"));
    let last = corners.len() - 1;
    for (k, dk) in delta.iter().enumerate() {
        if dk.abs() < 1e-9 {
            continue;
        }
        let mut m = last;
        while m > 0 {
            corners[m][k] += dk;
            let run = sub(corners[m], corners[m - 1]);
            // This run is along axis k: it took the shift up.
            if (0..3).all(|q| q == k || run[q].abs() < 1e-6) {
                break;
            }
            m -= 1;
        }
    }
    let mut pts = vec![a.at];
    pts.extend(corners);
    if dist(tb, b.at) > 1e-6 {
        pts.push(b.at);
    }
    pts.dedup_by(|x, y| dist(*x, *y) < 1e-6);
    let settled = settle(
        &mut pts,
        r_self,
        costs.own.min(costs.outside) / 2.0,
        cell,
        costs.bend,
        space,
    )?;
    why.push_str(&format!("; settled {settled}"));
    Ok(Some(pts))
}

/// Lay each run of a route found on the grid down on what's under or beside it: a run between
/// two legs that both go off the same way (a stretch along the floor between a drop and a climb,
/// or up a wall between two that lead away from it) is moved the other way, toward whatever it
/// rests on, by up to a cube, as far as it stays clear. (On the grid it keeps to cube centers, up
/// to a cube off the surface: a cable lies on it, tied down.)
/// The furthest a stretch can move (up to `limit`) and stay clear all the way there (not just
/// where it ends: through a thin floor plate it would be clear again beyond): half millimeters
/// out until it isn't, then halved down between the last clear one and that.
fn furthest(
    limit: f64,
    clear_at: &mut dyn FnMut(f64, &mut dyn Space) -> Result<bool>,
    space: &mut dyn Space,
) -> Result<f64> {
    let step = 0.5;
    let mut lo = 0.0;
    let mut hi = None;
    let mut d = step;
    while d <= limit + 1e-9 {
        if clear_at(d, space)? {
            lo = d;
            d += step;
        } else {
            hi = Some(d);
            break;
        }
    }
    let Some(mut hi) = hi else { return Ok(lo) };
    for _ in 0..4 {
        let mid = (lo + hi) / 2.0;
        if clear_at(mid, space)? {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(lo)
}

fn settle(
    pts: &mut [V3],
    r: f64,
    r_own: f64,
    cell: f64,
    bend: f64,
    space: &mut dyn Space,
) -> Result<String> {
    let mut said = String::new();
    let n = pts.len();
    if n < 6 {
        return Ok(said);
    }
    let clear = r + 0.2;
    // Under it, its own size (a bunch lies side by side on what it runs along); beside it, all of it.
    let below = r_own + 0.2;
    // A run through a duct's wall (by a slot) stays where the grid put it: moved down it would sit
    // on the slot's bottom, and a climb slid up to the wall would bend into the slot too late.
    let channels = space.channels();
    // (Nor onto another cable: the grid kept it off them, and so does this.)
    let lanes = space.lanes();
    let on_cable = |c: V3| {
        lanes.iter().any(|(route, rr)| {
            route
                .windows(2)
                .any(|w| crate::geom::dist_to_segment(c, w[0], w[1]) < rr + r - 0.05)
        })
    };
    let in_ch = |p: V3| {
        channels
            .iter()
            .any(|(l, h)| (0..2).all(|k| p[k] > l[k] - 0.5 && p[k] < h[k] + 0.5) && p[2] < h[2])
    };
    let crosses = |a: V3, b: V3| {
        let n = (dist(a, b) / 0.5).ceil().max(1.0) as usize;
        let ins: Vec<bool> = (0..=n)
            .map(|i| in_ch(crate::geom::lerp(a, b, i as f64 / n as f64)))
            .collect();
        ins.iter().any(|x| *x) && ins.iter().any(|x| !*x)
    };
    // A level stretch (along the floor, round what's on it; over the top of a part it must cross):
    // lowered whole onto what's under it.
    let mut k = 2;
    while k + 3 < n {
        let z = pts[k][2];
        let mut m = k;
        while m + 3 < n && (pts[m + 1][2] - z).abs() < 1e-6 {
            m += 1;
        }
        // (Its legs: those that come down to it get longer; one that goes on down from it gets
        // shorter, and keeps room for its bends.)
        let room = |_at: V3, b: V3| {
            if b[2] < z - 1e-6 {
                (z - b[2] - 2.0 * bend - 0.5 * cell).max(0.0)
            } else {
                f64::INFINITY
            }
        };
        let limit = room(pts[k], pts[k - 1])
            .min(room(pts[m], pts[m + 1]))
            .min(2.0 * cell + (r - r_own).max(0.0));
        let through_wall = (k..m).any(|i| crosses(pts[i], pts[i + 1]))
            || crosses(pts[k - 1], pts[k])
            || crosses(pts[m], pts[m + 1]);
        if m > k && limit > 0.05 && !through_wall {
            // The furthest it can come down and stay clear (halving), then only if it rests there.
            let fits = |d: f64, space: &mut dyn Space| -> Result<(bool, bool)> {
                let low: Vec<V3> = pts[k..=m].iter().map(|p| [p[0], p[1], p[2] - d]).collect();
                let mut probes = Vec::new();
                let mut touch = Vec::new();
                for w in low.windows(2) {
                    let Some(u) = unit(sub(w[1], w[0])) else {
                        continue;
                    };
                    let across = crate::geom::cross(u, [0.0, 0.0, 1.0]);
                    let steps = dist(w[0], w[1]).ceil().max(1.0) as usize;
                    for i in 0..=steps {
                        let c = crate::geom::lerp(w[0], w[1], i as f64 / steps as f64);
                        probes.push(add(c, [0.0, 0.0, -below]));
                        for o in [across, scale(across, -1.0)] {
                            probes.push(add(c, scale(o, clear)));
                        }
                        probes.push(c);
                        touch.push(add(c, [0.0, 0.0, -(below + 0.8)]));
                    }
                }
                let nt = touch.len();
                let mut all = probes.clone();
                all.extend(touch);
                let hit = space.inside(&all)?;
                let (free, on) = hit.split_at(probes.len());
                let cable_free = !low.iter().any(|p| on_cable(*p))
                    && !low
                        .windows(2)
                        .any(|w| on_cable(crate::geom::lerp(w[0], w[1], 0.5)));
                Ok((
                    !free.iter().any(|x| *x) && cable_free,
                    on.iter().filter(|x| **x).count() * 2 >= nt,
                ))
            };
            let lo = furthest(limit, &mut |d, sp| fits(d, sp).map(|f| f.0), space)?;
            let rests = lo > 0.05 && fits(lo, space)?.1;
            said.push_str(&format!(
                "[z{:.1} {} pts: down {lo:.1} of {limit:.1}{}]",
                z,
                m - k + 1,
                if rests { "" } else { " no rest" }
            ));
            if rests {
                for p in &mut pts[k..=m] {
                    p[2] -= lo;
                }
            }
        }
        k = m + 1;
    }
    // A climb (or drop) between two legs that carry on the same way (along the floor to a wall,
    // up it, on over the top): slid on along them against the wall it climbs, as far as it
    // stays clear, if there's one to rest against within a cube or two.
    for k in 2..n - 3 {
        let seg = sub(pts[k + 1], pts[k]);
        if seg[0].abs() > 1e-6 || seg[1].abs() > 1e-6 || seg[2].abs() < 1e-6 {
            continue;
        }
        let (Some(u1), Some(u2)) = (
            unit(sub(pts[k], pts[k - 1])),
            unit(sub(pts[k + 2], pts[k + 1])),
        ) else {
            continue;
        };
        if dot(u1, u2) < 0.99 || u1[2].abs() > 1e-6 {
            continue;
        }
        // (The leg after it gets shorter: room kept for its bends.)
        let limit = (dist(pts[k + 1], pts[k + 2]) - 2.0 * bend - 0.5 * cell).min(2.0 * cell);
        if limit <= 0.05 || crosses(pts[k + 1], pts[k + 2]) || crosses(pts[k - 1], pts[k]) {
            continue;
        }
        let up = unit(seg).unwrap_or([0.0, 0.0, 1.0]);
        let across = crate::geom::cross(up, u1);
        let fits = |d: f64, space: &mut dyn Space| -> Result<(bool, bool)> {
            let (p0, p1) = (add(pts[k], scale(u1, d)), add(pts[k + 1], scale(u1, d)));
            let steps = dist(p0, p1).ceil().max(1.0) as usize;
            let mut probes = Vec::new();
            let mut touch = Vec::new();
            for i in 0..=steps {
                let c = crate::geom::lerp(p0, p1, i as f64 / steps as f64);
                for o in [u1, across, scale(across, -1.0)] {
                    probes.push(add(c, scale(o, clear)));
                }
                touch.push(add(c, scale(u1, clear + 0.8)));
            }
            let nt = touch.len();
            let mut all = probes.clone();
            all.extend(touch);
            let hit = space.inside(&all)?;
            let (free, on) = hit.split_at(probes.len());
            let cable_free =
                (0..=steps).all(|i| !on_cable(crate::geom::lerp(p0, p1, i as f64 / steps as f64)));
            Ok((
                !free.iter().any(|x| *x) && cable_free,
                on.iter().filter(|x| **x).count() * 2 >= nt,
            ))
        };
        let lo = furthest(limit, &mut |d, sp| fits(d, sp).map(|f| f.0), space)?;
        if lo > 0.05 && fits(lo, space)?.1 {
            pts[k] = add(pts[k], scale(u1, lo));
            pts[k + 1] = add(pts[k + 1], scale(u1, lo));
        }
    }
    // Ends and their straight leads stay where they are.
    for k in 2..n - 3 {
        let (Some(w1), Some(w2)) = (
            unit(sub(pts[k - 1], pts[k])),
            unit(sub(pts[k + 2], pts[k + 1])),
        ) else {
            continue;
        };
        if dot(w1, w2) < 0.99 {
            continue;
        }
        let s = scale(w1, -1.0);
        let run = sub(pts[k + 1], pts[k]);
        let Some(u) = unit(run) else { continue };
        // Square to the run: the way it moves and the way across.
        let across = crate::geom::cross(u, s);
        let fits = |d: f64, space: &mut dyn Space| -> Result<(bool, bool)> {
            let (p0, p1) = (add(pts[k], scale(s, d)), add(pts[k + 1], scale(s, d)));
            let len = dist(p0, p1);
            let steps = (len / 1.0).ceil().max(1.0) as usize;
            let mut probes = Vec::new();
            for i in 0..=steps {
                let c = crate::geom::lerp(p0, p1, i as f64 / steps as f64);
                for o in [s, across, scale(across, -1.0)] {
                    probes.push(add(c, scale(o, clear)));
                }
                probes.push(c);
            }
            // (And the legs carried on to it: clear along the run's ends.)
            for c in [p0, p1] {
                for o in [u, scale(u, -1.0)] {
                    probes.push(add(c, scale(o, clear)));
                }
            }
            // Only onto something: there, a part lies just beyond it along most of the run.
            let touch: Vec<V3> = (0..=steps)
                .map(|i| {
                    add(
                        crate::geom::lerp(p0, p1, i as f64 / steps as f64),
                        scale(s, clear + 0.8),
                    )
                })
                .collect();
            let nt = touch.len();
            let mut all = probes.clone();
            all.extend(touch);
            let hit = space.inside(&all)?;
            let (free, on) = hit.split_at(probes.len());
            Ok((
                !free.iter().any(|x| *x),
                on.iter().filter(|x| **x).count() * 2 >= nt,
            ))
        };
        let d = furthest(cell, &mut |d, sp| fits(d, sp).map(|f| f.0), space)?;
        if d > 0.05 && fits(d, space)?.1 {
            pts[k] = add(pts[k], scale(s, d));
            pts[k + 1] = add(pts[k + 1], scale(s, d));
        }
    }
    Ok(said)
}

/// [`route_why`], then pulled tight: from each corner straight on to the furthest later corner
/// the cable clears (at its size, with room for its bends to round the corners), the ones between
/// dropped; its straight leads out of its ends kept. A route found on the grid goes the way round
/// things; pulled tight it's no longer than it needs to be (no steps down to a surface and back,
/// no wandering). Returns the tight route first, then the grid's own (should the tight one not
/// round its corners or meet something).
pub fn route_tight(
    a: Tip,
    b: Tip,
    costs: Costs,
    space: &mut dyn Space,
    why: &mut String,
) -> Result<Option<Vec<Vec<V3>>>> {
    // Along the pathways first (the ducts: the way a panel is wired), on their own; the grid's
    // ways when asked again (none of those passed its checks), or when there are none. (Not for
    // Bunch, which lays its wires along a trunk of its own.)
    let p = prefs();
    if NET_TRY.with(|n| n.replace(false))
        && p.trunk.is_none()
        && p.bundle.is_none()
        && p.exact.is_none()
        && p.dress.is_none()
    {
        let mut pw = String::new();
        let net = crate::pathways::routes(a, b, &costs, space, &mut pw)?;
        NET_WHY.with(|w| *w.borrow_mut() = format!("{} route(s): {pw}", net.len()));
        if !net.is_empty() {
            NET_ROUTE.with(|r| r.set(true));
            return Ok(Some(net));
        }
    }
    NET_ROUTE.with(|r| r.set(false));
    if ONLY_NET.with(|n| n.get()) {
        return Ok(None);
    }
    route_tight_grid(a, b, costs, space, why)
}

thread_local! {
    /// What the pathways said about the last route (for the log).
    pub static NET_WHY: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// Whether the next route is to try the pathways (once for each cable planned).
    pub static NET_TRY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Only the pathways' routes, not the grid's (Bunch, before its older way).
    pub static ONLY_NET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the routes offered last are the pathways'.
    pub static NET_ROUTE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn route_tight_grid(
    a: Tip,
    b: Tip,
    costs: Costs,
    space: &mut dyn Space,
    why: &mut String,
) -> Result<Option<Vec<Vec<V3>>>> {
    let Some(pts) = route_why(a, b, costs.clone(), space, why)? else {
        return Ok(None);
    };
    // Bunch: each stretch it runs beside one of its bunch moved in to touch it (the grid lays it
    // within a cube of it).
    let attract = space.attract();
    let pts = if attract.is_empty() {
        pts
    } else {
        let snapped = snap_beside(&pts, &attract, costs.outside / 2.0, costs.gap, costs.bend);
        let moved = pts
            .iter()
            .zip(&snapped)
            .filter(|(p, q)| dist(**p, **q) > 1e-6)
            .count();
        let (seen, free) = ATTRACT_SEEN.with(|x| x.get());
        why.push_str(&format!("; beside {} of its bunch ({free} of {seen} lane cells free), {moved} corners moved in; raw {:?}", attract.len(), pts.iter().map(|p| p.map(|x| x.round() as i64)).collect::<Vec<_>>()));
        snapped
    };
    if crate::entries::REPORT.with(|r| r.get()) {
        why.push_str(&format!(
            "; raw {:?}",
            pts.iter()
                .map(|p| p.map(|x| x.round() as i64))
                .collect::<Vec<_>>()
        ));
    }
    // Bunching keeps to the others' lanes: not pulled away from them.
    if !costs.tight || costs.lane < 0.3 - 1e-9 || pts.len() < 5 {
        return Ok(Some(vec![pts]));
    }
    let r_self = costs.outside / 2.0;
    let margin = r_self + 0.45 * costs.bend + 0.3;
    let thin_margin = costs.thin / 2.0 + 0.45 * costs.thin_bend + 0.3;
    let (ta, tb) = (pts[1], pts[pts.len() - 2]);
    let lanes = space.lanes();
    let free_near = 2.0 * costs.bend + costs.thin_reach[0].max(costs.thin_reach[1]);
    // (A cut across by an end: checked at the cable's own size, not with room for its bends;
    // the rounded route is checked again after.)
    let own_size = std::cell::Cell::new(false);
    let clear = |p: V3, q: V3, space: &mut dyn Space| -> Result<bool> {
        let len = dist(p, q);
        let u = match unit(sub(q, p)) {
            Some(u) => u,
            None => return Ok(true),
        };
        let x = unit(crate::geom::cross(u, [0.0, 0.0, 1.0]))
            .or_else(|| unit(crate::geom::cross(u, [0.0, 1.0, 0.0])))
            .unwrap_or([1.0, 0.0, 0.0]);
        let y = crate::geom::cross(u, x);
        // Its middle first, every 4 mm (cheap), then at its size every millimeter.
        for step in [4.0, 1.0] {
            let n = (len / step).ceil().max(1.0) as usize;
            let mut q_pts = Vec::new();
            for i in 0..=n {
                let c = add(p, scale(u, len * i as f64 / n as f64));
                q_pts.push(c);
                if step < 2.0 {
                    let thin =
                        dist(c, a.at) < costs.thin_reach[0] || dist(c, b.at) < costs.thin_reach[1];
                    let m = if own_size.get() {
                        if thin {
                            costs.thin / 2.0 + 0.3
                        } else {
                            r_self + 0.3
                        }
                    } else if thin {
                        thin_margin
                    } else {
                        margin
                    };
                    for o in [x, y, scale(x, -1.0), scale(y, -1.0)] {
                        q_pts.push(add(c, scale(o, m)));
                    }
                }
                // Other cables: kept off as on the grid, except by the shared terminals.
                if step < 2.0 && dist(c, a.at) > free_near && dist(c, b.at) > free_near {
                    for (route, r) in &lanes {
                        let touch = r + r_self + costs.gap + 0.1 * costs.bend;
                        if route.iter().any(|w| dist(*w, c) < touch) {
                            return Ok(false);
                        }
                    }
                }
            }
            if space.inside(&q_pts)?.into_iter().any(|x| x) {
                return Ok(false);
            }
        }
        Ok(true)
    };
    // Beside another cable (where it runs with it, as cables are dressed together): a stretch
    // of the route that runs beside one is pulled tight only along it, not away from it.
    let beside_reach = |r: f64| r + r_self + costs.gap + 0.5 * costs.outside + 1.0;
    let beside = |p: V3| {
        lanes
            .iter()
            .any(|(route, r)| route.iter().any(|w| dist(*w, p) < beside_reach(*r)))
    };
    let share = |from: &[V3]| {
        let mut pts_n = 0usize;
        let mut near = 0usize;
        for w in from.windows(2) {
            let n = (dist(w[0], w[1]) / 2.0).ceil().max(1.0) as usize;
            for k in 0..n {
                let q = add(w[0], scale(sub(w[1], w[0]), k as f64 / n as f64));
                pts_n += 1;
                if beside(q) {
                    near += 1;
                }
            }
        }
        if pts_n == 0 {
            0.0
        } else {
            near as f64 / pts_n as f64
        }
    };
    let (lo, hi) = (1, pts.len() - 2);
    let mut tight = pts[..=lo].to_vec();
    let mut i = lo;
    while i < hi {
        let mut j = hi;
        // Only along one height: a shortcut that climbs (over a part, off the ground and back)
        // is the way round undone.
        // And square: along one axis (runs go straight across a panel, never diagonally), so
        // it only undoes a detour out and back.
        let level = |from: usize, to: usize| {
            pts[from..=to]
                .iter()
                .all(|q| (q[2] - pts[from][2]).abs() < 0.5)
                && (0..3)
                    .filter(|k| (pts[to][*k] - pts[from][*k]).abs() > 0.5)
                    .count()
                    <= 1
        };
        while j > i + 1
            && (!level(i, j)
                || !clear(pts[i], pts[j], space)?
                || (!lanes.is_empty()
                    && share(&pts[i..=j]) > 0.4
                    && share(&[pts[i], pts[j]]) < 0.6 * share(&pts[i..=j])))
        {
            j -= 1;
        }
        tight.push(pts[j]);
        i = j;
    }
    tight.extend_from_slice(&pts[hi + 1..]);
    let _ = (ta, tb);
    let mut out = if tight.len() < pts.len() {
        why.push_str(&format!(
            "; pulled tight: {} corners to {}",
            pts.len(),
            tight.len()
        ));
        vec![tight, pts]
    } else {
        vec![pts]
    };
    // A loop by an end (out of a socket's tab boxed in by its neighbour, round and back to
    // come down into a block close by): cut straight across from its tip to where it goes on,
    // as a wire is dressed off a tab, when that's clear and saves going round.
    own_size.set(true);
    let cut = end_shortcut(
        &out[0],
        12.0 * costs.bend,
        &mut |p, q, sp| clear(p, q, sp),
        space,
    )?;
    own_size.set(false);
    if let Some(cut) = cut {
        why.push_str("; a loop by an end cut across");
        out.insert(0, cut);
    }
    Ok(Some(out))
}

/// A route (end, tip, corners..., tip, end) with a loop near either end cut short: from the tip
/// straight to the furthest corner within `reach` along it that the straight saves going a long
/// way round to (the way round more than 1.6 times the straight) and that `clear` allows.
/// A route's stretches that run beside another cable's (parallel, alongside it for most of
/// their length, a little apart) moved square to it until they touch it (`r_self` + its radius +
/// `gap` between centers), where the stretches either side take the move along themselves (so
/// the route stays square). Not the first and last stretches (its ends' own).
fn lo_ok_for_jog(lo: usize, i: usize) -> bool {
    lo >= 2 || i >= 2
}

pub fn snap_beside(
    pts: &[V3],
    with: &[(Vec<V3>, f64)],
    r_self: f64,
    gap: f64,
    bend: f64,
) -> Vec<V3> {
    let mut out = pts.to_vec();
    if out.len() < 4 {
        return out;
    }
    let mut i = 0;
    while i + 3 < out.len() {
        i += 1;
        let n = out.len();
        let (a, b) = (out[i], out[i + 1]);
        let Some(d) = unit(sub(b, a)) else { continue };
        let len = dist(a, b);
        let mid = scale(add(a, b), 0.5);
        // The nearest stretch of theirs alongside this one.
        let mut best: Option<(f64, V3, f64)> = None;
        for (route, r) in with {
            let touch = r + r_self + gap;
            for w in route.windows(2) {
                let Some(e) = unit(sub(w[1], w[0])) else {
                    continue;
                };
                if dot(d, e).abs() < 0.999 {
                    continue;
                }
                // How much of this stretch lies alongside theirs.
                let (s0, s1) = (dot(sub(a, w[0]), e), dot(sub(b, w[0]), e));
                let wl = dist(w[0], w[1]);
                let overlap = (s0.max(s1).min(wl) - s0.min(s1).max(0.0)).max(0.0);
                if overlap < 0.5 * len.min(wl) {
                    continue;
                }
                let foot = add(w[0], scale(e, dot(sub(mid, w[0]), e)));
                let v = sub(mid, foot);
                // (Square: across along the one axis it's mostly off by; a fraction of a
                // millimeter the other way is the grid's rounding.)
                let Some(ax) = (0..3).max_by(|x, y| v[*x].abs().total_cmp(&v[*y].abs())) else {
                    continue;
                };
                let v: V3 = std::array::from_fn(|k| if k == ax { v[k] } else { 0.0 });
                let off = crate::geom::norm(v);
                if off < 1e-6 || off > touch + (2.0 * bend).max(6.0) || off < 0.5 * touch {
                    continue;
                }
                if best.is_none_or(|x| off < x.0) {
                    best = Some((off, v, touch));
                }
            }
        }
        let Some((off, v, touch)) = best else {
            continue;
        };
        let delta = scale(v, (touch - off) / off);
        if crate::geom::norm(delta) < 0.05 {
            continue;
        }
        // Moved with the stretches either side of it as far as one that runs the way it moves
        // (that one takes up the move, a little longer or shorter); never the ends' own.
        let along = |k: usize| -> bool {
            unit(sub(out[k + 1], out[k])).is_some_and(|f| {
                crate::geom::norm(crate::geom::cross(f, delta))
                    < 1e-6 * crate::geom::norm(delta) + 1e-9
            })
        };
        let mut lo = i;
        while lo >= 1 && !along(lo - 1) {
            lo -= 1;
        }
        let mut hi = i + 1;
        while hi + 1 < n && !along(hi) {
            hi += 1;
        }
        // (lo - 1 and hi are the stretches that take it up: both inside the route, not its ends'.
        // Where there's none before its end's own, it eases across on a slant a little before its
        // corner: it leaves the bunch there, for its terminal.)
        let jog = (3.0 * crate::geom::norm(delta)).max(2.0 * bend);
        let left_ok = lo >= 2;
        let right_ok = hi + 3 <= n;
        // (A slant off the bunch only with a whole stretch after it before its end's own: never
        // into the straight that holds its strip.)
        if (!right_ok && i + 5 > n) || (!lo_ok_for_jog(lo, i)) {
            continue;
        }
        let room = len > jog * (u8::from(!left_ok) + u8::from(!right_ok)) as f64 + 2.0 * bend;
        if (!left_ok || !right_ok) && !room {
            continue;
        }
        // (Nor so far that a stretch taking it up turns back on itself.)
        let keeps = |p: V3, q: V3, was: V3| dot(sub(q, p), was) > 1e-6;
        if left_ok && !keeps(out[lo - 1], add(out[lo], delta), sub(out[lo], out[lo - 1])) {
            continue;
        }
        if right_ok && !keeps(add(out[hi], delta), out[hi + 1], sub(out[hi + 1], out[hi])) {
            continue;
        }
        let (from, to) = (
            if left_ok { lo } else { i + 1 },
            if right_ok { hi } else { i },
        );
        let (a0, b0) = (out[i], out[i + 1]);
        for q in &mut out[from..=to] {
            *q = add(*q, delta);
        }
        if !right_ok {
            // Off the bunch a jog before its corner, on a slant to it.
            out.insert(i + 1, add(sub(b0, scale(d, jog)), delta));
        }
        if !left_ok {
            out.insert(i + 1, add(add(a0, scale(d, jog)), delta));
            i += 1;
        }
    }
    out
}

fn end_shortcut(
    pts: &[V3],
    reach: f64,
    clear: &mut dyn FnMut(V3, V3, &mut dyn Space) -> Result<bool>,
    space: &mut dyn Space,
) -> Result<Option<Vec<V3>>> {
    let n = pts.len();
    if n < 6 {
        return Ok(None);
    }
    let along = |from: usize, to: usize| {
        pts[from..=to]
            .windows(2)
            .map(|w| dist(w[0], w[1]))
            .sum::<f64>()
    };
    let square_len = |p: V3, q: V3| (0..3).map(|k| (q[k] - p[k]).abs()).sum::<f64>();
    let saves = |from: usize, to: usize| {
        along(from, to) <= reach && along(from, to) > 1.6 * square_len(pts[from], pts[to])
    };
    // A square way from `p` to `q` (one leg per axis, in some order, runs square to the panel
    // as every route is: never a slant): coming in along `d_in`, going on along `d_out`; none
    // that doubles back on either. The fewest legs first.
    let ways = |p: V3, q: V3, d_in: Option<V3>, d_out: Option<V3>| -> Vec<Vec<V3>> {
        let mut out: Vec<Vec<V3>> = Vec::new();
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let mut way = vec![p];
            let mut at = p;
            for k in order {
                if (q[k] - at[k]).abs() > 1e-6 {
                    at[k] = q[k];
                    way.push(at);
                }
            }
            let legs: Vec<V3> = way
                .windows(2)
                .filter_map(|w| unit(sub(w[1], w[0])))
                .collect();
            let back_in = d_in
                .zip(legs.first())
                .is_some_and(|(d, l)| dot(d, *l) < -0.5);
            let back_out = d_out
                .zip(legs.last())
                .is_some_and(|(d, l)| dot(d, *l) < -0.5);
            if !back_in && !back_out && !out.contains(&way) {
                out.push(way);
            }
        }
        out.sort_by_key(|w| w.len());
        out
    };
    let way_clear = |w: &[V3],
                     clear: &mut dyn FnMut(V3, V3, &mut dyn Space) -> Result<bool>,
                     space: &mut dyn Space|
     -> Result<bool> {
        for leg in w.windows(2) {
            if !clear(leg[0], leg[1], space)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    // From A's tip (pts[1]) on to pts[a]: the furthest that saves a way round.
    let mut a = 2;
    let mut a_way: Vec<V3> = Vec::new();
    'a: for j in (3..n - 2).rev() {
        if !saves(1, j) {
            continue;
        }
        for w in ways(
            pts[1],
            pts[j],
            unit(sub(pts[1], pts[0])),
            unit(sub(pts[j + 1], pts[j])),
        ) {
            if way_clear(&w, clear, space)? {
                a = j;
                a_way = w;
                break 'a;
            }
        }
    }
    // To B's tip (pts[n - 2]) from pts[b]: the earliest after `a` that does.
    let mut b = n - 3;
    let mut b_way: Vec<V3> = Vec::new();
    'b: for j in (a + 1)..(n - 3) {
        if !saves(j, n - 2) {
            continue;
        }
        for w in ways(
            pts[j],
            pts[n - 2],
            unit(sub(pts[j], pts[j - 1])),
            unit(sub(pts[n - 1], pts[n - 2])),
        ) {
            if way_clear(&w, clear, space)? {
                b = j;
                b_way = w;
                break 'b;
            }
        }
    }
    if a_way.is_empty() && b_way.is_empty() {
        return Ok(None);
    }
    let mut cut = vec![pts[0]];
    if a_way.is_empty() {
        cut.push(pts[1]);
    } else {
        cut.extend_from_slice(&a_way);
    }
    cut.extend_from_slice(&pts[a..=b.max(a)]);
    if b_way.is_empty() {
        cut.push(pts[n - 2]);
    } else {
        cut.extend_from_slice(&b_way);
    }
    cut.push(pts[n - 1]);
    cut.dedup_by(|x, y| dist(*x, *y) < 1e-6);
    // (Points on a straight line between their neighbors: not corners.)
    let mut k = 1;
    while k + 1 < cut.len() {
        let (u, v) = (unit(sub(cut[k], cut[k - 1])), unit(sub(cut[k + 1], cut[k])));
        if u.zip(v).is_some_and(|(u, v)| dot(u, v) > 0.9999) {
            cut.remove(k);
        } else {
            k += 1;
        }
    }
    Ok(Some(cut))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Boxes(Vec<(V3, V3)>, Vec<(Vec<V3>, f64)>);
    impl Space for Boxes {
        fn inside(&mut self, points: &[V3]) -> Result<Vec<bool>> {
            Ok(points
                .iter()
                .map(|p| {
                    self.0
                        .iter()
                        .any(|(lo, hi)| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]))
                })
                .collect())
        }
        fn lanes(&self) -> Vec<(Vec<V3>, f64)> {
            self.1.clone()
        }
        fn boxes(&self) -> Vec<(V3, V3)> {
            self.0.clone()
        }
    }

    fn turns(pts: &[V3]) -> usize {
        pts.len().saturating_sub(2)
    }

    #[test]
    fn straight_out_of_a_face_when_nothing_is_in_the_way() {
        let mut s = Boxes(vec![], vec![]);
        let a = Tip {
            at: [0.0, 0.0, 0.0],
            out: Some([1.0, 0.0, 0.0]),
            lead: 5.0,
        };
        let b = Tip {
            at: [100.0, 0.0, 0.0],
            out: Some([-1.0, 0.0, 0.0]),
            lead: 5.0,
        };
        let p = route(a, b, Costs::new(4.0, 2.0), &mut s).unwrap().unwrap();
        assert!(
            p.iter().all(|q| q[1].abs() < 1e-6 && q[2].abs() < 1e-6),
            "one straight run: {p:?}"
        );
    }

    #[test]
    fn goes_round_a_part_squarely_and_never_back_on_itself() {
        // A wall between the ends.
        let mut s = Boxes(vec![([40.0, -20.0, -20.0], [60.0, 20.0, 20.0])], vec![]);
        let a = Tip {
            at: [0.0, 0.0, 0.0],
            out: Some([1.0, 0.0, 0.0]),
            lead: 5.0,
        };
        let b = Tip {
            at: [100.0, 0.0, 0.0],
            out: Some([-1.0, 0.0, 0.0]),
            lead: 5.0,
        };
        let p = route(a, b, Costs::new(4.0, 2.0), &mut s).unwrap().unwrap();
        // Every run is along an axis.
        for w in p.windows(2) {
            let d = sub(w[1], w[0]);
            assert_eq!(
                d.iter().filter(|x| x.abs() > 1e-6).count(),
                1,
                "square runs only: {p:?}"
            );
        }
        // Round the wall: 4 turns, and the route only ever moves forward along x.
        assert_eq!(turns(&p), 6, "{p:?}");
        assert!(
            p.windows(2).all(|w| w[1][0] >= w[0][0] - 1e-6),
            "no doubling back: {p:?}"
        );
    }

    #[test]
    fn a_blocked_face_turns_first_toward_the_origin() {
        // End A faces +z straight into a small plate just above it (as far round either way);
        // the origin is toward -x.
        let mut s = Boxes(vec![([10.0, -10.0, 10.0], [30.0, 10.0, 12.0])], vec![]);
        let a = Tip {
            at: [20.0, 0.0, 0.0],
            out: Some([0.0, 0.0, 1.0]),
            lead: 2.0,
        };
        let b = Tip {
            at: [20.0, 0.0, 30.0],
            out: None,
            lead: 0.0,
        };
        let p = route(a, b, Costs::new(3.0, 2.0), &mut s).unwrap().unwrap();
        // Up off the face as far as it can still bend, then the first turn toward -x (the
        // origin), not +x.
        let turned = p
            .windows(2)
            .map(|w| sub(w[1], w[0]))
            .find(|d| d[2].abs() < 1e-6)
            .expect("a turn");
        assert!(turned[0] < 0.0, "{p:?}");
        // Every run square, the last one onto B's tip.
        for w in p.windows(2) {
            let d = sub(w[1], w[0]);
            assert!(
                d.iter().filter(|x| x.abs() > 1e-6).count() <= 1,
                "square runs only: {p:?}"
            );
        }
    }

    #[test]
    fn drops_to_the_floor_between_two_raised_ends() {
        // Two ends 20 mm up, 120 mm apart, over a floor: the run goes down to the floor, along
        // it, and back up, not straight across in the air.
        let mut s = Boxes(vec![([-60.0, -60.0, -4.0], [180.0, 60.0, 0.0])], vec![]);
        let a = Tip {
            at: [0.0, 0.0, 20.0],
            out: Some([0.0, 0.0, -1.0]),
            lead: 2.0,
        };
        let b = Tip {
            at: [120.0, 0.0, 20.0],
            out: Some([0.0, 0.0, -1.0]),
            lead: 2.0,
        };
        let p = route(a, b, Costs::new(3.0, 2.0), &mut s).unwrap().unwrap();
        let low: f64 = p
            .windows(2)
            .filter(|w| w[0][2] < 6.0 && w[1][2] < 6.0)
            .map(|w| dist(w[0], w[1]))
            .sum();
        assert!(low > 80.0, "most of the run on the floor: {p:?}");
    }

    #[test]
    fn up_out_of_terminals_down_to_the_floor_and_round_a_part_not_over_it() {
        // Two terminals facing up, 20 mm off a floor, a part 12 mm tall between them (30 mm
        // wide, 40 deep): the cable rises out of each, drops to the floor and goes round the
        // part on it, never over the part's top, nor higher than it left its terminals.
        let mut s = Boxes(
            vec![
                ([-60.0, -80.0, -4.0], [180.0, 80.0, 0.0]),
                ([-8.0, -8.0, 0.0], [8.0, 8.0, 20.0]),
                ([112.0, -8.0, 0.0], [128.0, 8.0, 20.0]),
                ([45.0, -20.0, 0.0], [75.0, 20.0, 12.0]),
            ],
            vec![],
        );
        let a = Tip {
            at: [0.0, 0.0, 20.0],
            out: Some([0.0, 0.0, 1.0]),
            lead: 4.0,
        };
        let b = Tip {
            at: [120.0, 0.0, 20.0],
            out: Some([0.0, 0.0, 1.0]),
            lead: 4.0,
        };
        let p = route(a, b, Costs::new(3.0, 2.0), &mut s).unwrap().unwrap();
        let top = p.iter().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max);
        assert!(
            top <= 24.0 + 4.0,
            "no higher than out of its terminals and round its first bend: {p:?}"
        );
        let over = p.windows(2).any(|w| {
            (0..=10).any(|k| {
                let q = crate::geom::lerp(w[0], w[1], k as f64 / 10.0);
                q[0] > 45.0 && q[0] < 75.0 && q[1].abs() < 20.0
            })
        });
        assert!(!over, "round the part, not over it: {p:?}");
        let low: f64 = p
            .windows(2)
            .filter(|w| w[0][2] < 6.0 && w[1][2] < 6.0)
            .map(|w| dist(w[0], w[1]))
            .sum();
        assert!(low > 60.0, "on the floor: {p:?}");
        // Lying on it (its radius and a little up), not a cube's height above it.
        let floor_run = p.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min);
        assert!(floor_run < 1.0 + 0.5, "resting on the floor: {p:?}");
    }

    #[test]
    fn joins_another_cables_lane() {
        // Another cable runs along y = 12 from x = 0 to 100: a new one with the same ends a
        // little apart runs beside it rather than straight on its own.
        let other = (vec![[0.0, 12.0, 0.0], [100.0, 12.0, 0.0]], 1.0);
        let mut s = Boxes(vec![], vec![other]);
        let a = Tip {
            at: [0.0, 0.0, 0.0],
            out: Some([0.0, 1.0, 0.0]),
            lead: 3.0,
        };
        let b = Tip {
            at: [100.0, 0.0, 0.0],
            out: Some([0.0, 1.0, 0.0]),
            lead: 3.0,
        };
        let p = route(a, b, Costs::new(2.0, 2.0), &mut s).unwrap().unwrap();
        let along: f64 = p
            .windows(2)
            .filter(|w| (w[0][1] - 8.0).abs() < 4.0 && (w[1][1] - 8.0).abs() < 4.0)
            .map(|w| dist(w[0], w[1]))
            .sum();
        assert!(
            along > 60.0,
            "most of the run beside the other cable: {p:?}"
        );
    }
}

#[cfg(test)]
mod snap_tests {
    use super::*;

    /// A run laid a cube off its neighbor's is moved in to touch it, the climbs either side
    /// with it, the stretches beyond taking up the move.
    #[test]
    fn a_run_beside_another_is_moved_in_to_touch_it() {
        let other = vec![[0.0, 49.0, 5.0], [100.0, 49.0, 5.0]];
        let pts = vec![
            [0.0, 80.0, 30.0],
            [0.0, 80.0, 25.0],
            [0.0, 56.0, 25.0],
            [0.0, 56.0, 5.0],
            [60.0, 56.0, 5.0],
            [60.0, 56.0, 40.0],
            [60.0, -50.0, 40.0],
            [60.0, -60.0, 40.0],
        ];
        let out = snap_beside(&pts, &[(other, 2.0)], 2.0, 0.4, 4.0);
        assert!(
            (out[3][1] - 53.4).abs() < 1e-9 && (out[4][1] - 53.4).abs() < 1e-9,
            "{out:?}"
        );
        assert!(
            (out[2][1] - 53.4).abs() < 1e-9 && (out[5][1] - 53.4).abs() < 1e-9,
            "{out:?}"
        );
        assert_eq!(out[1], pts[1]);
        assert_eq!(out[6], pts[6]);
    }
}

#[cfg(test)]
mod snap_tests2 {
    use super::*;
    #[test]
    fn snaps_the_bunch_case() {
        let mut other = Vec::new();
        for k in 0..=53 {
            other.push([-36.0 + k as f64, 48.8, 5.3]);
        }
        let pts: Vec<V3> = vec![
            [-20., 81., 19.],
            [-20., 81., 22.],
            [-21., 81., 28.],
            [-21., 56., 28.],
            [-21., 56., 5.],
            [19., 56., 5.],
            [19., 56., 40.],
            [51., 56., 40.],
            [51., -67., 40.],
            [51., -67., 21.],
            [51., -62., 21.],
            [51., -57., 21.],
        ];
        let out = snap_beside(&pts, &[(other, 2.06)], 2.06, 0.2, 8.0);
        assert!((out[4][1] - 53.12).abs() < 0.05, "{out:?}");
    }
}
