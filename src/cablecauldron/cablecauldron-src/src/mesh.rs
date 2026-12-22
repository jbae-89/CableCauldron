//! Whether points are inside a part, answered here from the part's triangles instead of asking
//! SolidCraft point by point.
//!
//! `inspect.classify_points` is exact but takes from half a second to over a second a call on a
//! detailed imported part, and routing asks thousands of points: that was most of the time an
//! insert or a Bunch took. `model.mesh` gives a part's triangles in milliseconds, once a run; a
//! point is inside when a ray from it crosses the surface an odd number of times. The ray is cast
//! both up and down: on a closed surface the two agree, and where they don't (a gap in the mesh)
//! the point is asked of SolidCraft after all. A part whose mesh can't be had, or can't be placed
//! in the world (its component turned some way other than a quarter turn), is asked as before.

use crate::geom::{V3, add, sub};
use crate::host::{Host, Result};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A part's surface, in world space, with its triangles sorted into columns (by x and y) so a
/// vertical ray only meets those of its own column.
pub struct Mesh {
    tris: Vec<[V3; 3]>,
    lo: [f64; 2],
    cell: f64,
    n: [usize; 2],
    columns: Vec<Vec<u32>>,
}

impl Mesh {
    pub fn new(tris: Vec<[V3; 3]>) -> Mesh {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for t in &tris {
            for p in t {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        if tris.is_empty() {
            lo = [0.0; 2];
            hi = [1.0; 2];
        }
        // About as many columns as triangles, at most 96 a side.
        let span = [(hi[0] - lo[0]).max(1e-3), (hi[1] - lo[1]).max(1e-3)];
        let side = ((tris.len() as f64).sqrt().ceil() as usize).clamp(1, 96);
        let cell = span[0].max(span[1]) / side as f64;
        let n = [
            ((span[0] / cell).ceil() as usize).max(1),
            ((span[1] / cell).ceil() as usize).max(1),
        ];
        let mut columns = vec![Vec::new(); n[0] * n[1]];
        for (i, t) in tris.iter().enumerate() {
            let (mut a, mut b) = ([usize::MAX; 2], [0usize; 2]);
            for p in t {
                for k in 0..2 {
                    let c = (((p[k] - lo[k]) / cell).floor().max(0.0) as usize).min(n[k] - 1);
                    a[k] = a[k].min(c);
                    b[k] = b[k].max(c);
                }
            }
            for y in a[1]..=b[1] {
                for x in a[0]..=b[0] {
                    columns[y * n[0] + x].push(i as u32);
                }
            }
        }
        Mesh {
            tris,
            lo,
            cell,
            n,
            columns,
        }
    }

    /// Inside (Some(true)), outside (Some(false)), or can't tell (a gap in the surface).
    pub fn inside(&self, p: V3) -> Option<bool> {
        // A little off the exact point, so the ray never runs down an edge between two triangles.
        let (x, y) = (p[0] + 1.37e-6, p[1] + 2.71e-6);
        let (cx, cy) = ((x - self.lo[0]) / self.cell, (y - self.lo[1]) / self.cell);
        if cx < 0.0 || cy < 0.0 || cx >= self.n[0] as f64 || cy >= self.n[1] as f64 {
            return Some(false);
        }
        let col = &self.columns[cy as usize * self.n[0] + cx as usize];
        let (mut up, mut down) = (0u32, 0u32);
        for &i in col {
            let [a, b, c] = self.tris[i as usize];
            // Where the vertical line through (x, y) meets the triangle, if it does.
            let d = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
            if d.abs() < 1e-14 {
                continue;
            }
            let l1 = ((b[1] - c[1]) * (x - c[0]) + (c[0] - b[0]) * (y - c[1])) / d;
            let l2 = ((c[1] - a[1]) * (x - c[0]) + (a[0] - c[0]) * (y - c[1])) / d;
            let l3 = 1.0 - l1 - l2;
            if l1 < 0.0 || l2 < 0.0 || l3 < 0.0 {
                continue;
            }
            let z = l1 * a[2] + l2 * b[2] + l3 * c[2];
            if z > p[2] {
                up += 1;
            } else {
                down += 1;
            }
        }
        (up % 2 == down % 2).then_some(up % 2 == 1)
    }
}

thread_local! {
    /// Each part's mesh this run (None: it couldn't be had or placed: ask SolidCraft).
    pub static MESHES: std::cell::RefCell<HashMap<String, Option<Rc<Mesh>>>> = std::cell::RefCell::new(HashMap::new());
}

fn v3(v: &Value) -> Option<V3> {
    let a = v.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

/// The quarter turns (and none): each a signed permutation of the axes, turning, not mirroring.
fn quarter_turns() -> Vec<[[f64; 3]; 3]> {
    let perms = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let mut out = Vec::new();
    for p in perms {
        for s in 0..8 {
            let sign = |k: usize| if s >> k & 1 == 1 { -1.0 } else { 1.0 };
            let mut m = [[0.0; 3]; 3];
            for (r, &c) in p.iter().enumerate() {
                m[r][c] = sign(r);
            }
            let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
                - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
            if det > 0.0 {
                out.push(m);
            }
        }
    }
    // No turn first.
    out.sort_by_key(|m| if (0..3).all(|k| m[k][k] == 1.0) { 0 } else { 1 });
    out
}

fn turn(m: &[[f64; 3]; 3], p: V3) -> V3 {
    std::array::from_fn(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2])
}

fn key(p: V3) -> [i64; 3] {
    p.map(|x| (x * 200.0).round() as i64)
}

/// The part's mesh in the world: its corners (where its edges meet, as `model.edges` gives them in
/// the world) found among its mesh's corners (given in its component's own space), unturned or
/// turned a quarter turn or two, and shifted.
fn placed(positions: &[V3], world_corners: &[V3]) -> Option<([[f64; 3]; 3], V3)> {
    if positions.is_empty() || world_corners.is_empty() {
        return None;
    }
    let local: HashSet<[i64; 3]> = positions.iter().map(|p| key(*p)).collect();
    let bbox = |pts: &mut dyn Iterator<Item = V3>| {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in pts {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    };
    let (wlo, whi) = bbox(&mut world_corners.iter().copied());
    let wc: V3 = std::array::from_fn(|k| (wlo[k] + whi[k]) / 2.0);
    let sample: Vec<V3> = world_corners
        .iter()
        .step_by((world_corners.len() / 24).max(1))
        .copied()
        .collect();
    for m in quarter_turns() {
        // The mesh's middle, turned, put where the world's corners' middle is.
        let tc = {
            // (From the mesh's corners that are edge corners: unknown before the turn is; the
            // whole mesh's middle is near enough to try, then checked corner by corner.)
            let (lo, hi) = bbox(&mut positions.iter().map(|p| turn(&m, *p)));
            std::array::from_fn::<f64, 3, _>(|k| (lo[k] + hi[k]) / 2.0)
        };
        let t = sub(wc, tc);
        // Back: world = m p + t, so p = mᵀ (world - t).
        let back = |w: V3| -> V3 {
            let d = sub(w, t);
            std::array::from_fn(|r| m[0][r] * d[0] + m[1][r] * d[1] + m[2][r] * d[2])
        };
        let found = sample
            .iter()
            .filter(|w| local.contains(&key(back(**w))))
            .count();
        if found * 10 >= sample.len() * 9 {
            return Some((m, t));
        }
        // Edge corners and mesh corners may not share a middle (a round part's edges stop short
        // of its sides): shift by one corner's own match instead.
        if let Some(w0) = sample.first() {
            let mut best = None;
            for p in positions {
                let t2 = sub(*w0, turn(&m, *p));
                let back2 = |w: V3| -> V3 {
                    let d = sub(w, t2);
                    std::array::from_fn(|r| m[0][r] * d[0] + m[1][r] * d[1] + m[2][r] * d[2])
                };
                if sample
                    .iter()
                    .filter(|w| local.contains(&key(back2(**w))))
                    .count()
                    * 10
                    >= sample.len() * 9
                {
                    best = Some(t2);
                    break;
                }
            }
            if let Some(t2) = best {
                return Some((m, t2));
            }
        }
    }
    None
}

/// A body's mesh corners in the world, fetched now (not kept: a body cut in two keeps its name
/// for one piece, its shape changed).
pub fn fresh_corners(h: &mut dyn Host, body: &str) -> Option<Vec<V3>> {
    // (Coarse: only its corners are used, and they lie on its surface however coarse the mesh;
    // a fine mesh of a long cable is more triangles than SolidCraft sends a plugin.)
    // (A refused command ends the run, so no finer try first: a long cable at 1 mm was over
    // what SolidCraft sends a plugin.)
    let m = load_at(h, body, &[3.0])?;
    Some(m.tris.iter().flatten().copied().collect())
}

/// The part's mesh, placed in the world (fetched once a run), or None.
pub fn mesh(h: &mut dyn Host, body: &str) -> Option<Rc<Mesh>> {
    if let Some(m) = MESHES.with(|c| c.borrow().get(body).cloned()) {
        return m;
    }
    let m = load(h, body).map(Rc::new);
    MESHES.with(|c| c.borrow_mut().insert(body.to_string(), m.clone()));
    m
}

fn load(h: &mut dyn Host, body: &str) -> Option<Mesh> {
    // (Fine enough for a route's clearance, coarse enough to stay within what SolidCraft sends a
    // plugin; coarser again for a big detailed part.)
    load_at(h, body, &[0.2, 1.0, 3.0])
}

fn load_at(h: &mut dyn Host, body: &str, tolerances: &[f64]) -> Option<Mesh> {
    let mut r = None;
    for &tol in tolerances {
        match h.run("model.mesh", &json!({"body": body, "tolerance": tol})) {
            Ok(x) => {
                r = Some(x);
                break;
            }
            Err(e) => {
                h.log(&format!("mesh: {body} at {tol} mm: {e}"));
                crate::forget_host_error()
            }
        }
    }
    let r = r?;
    let positions: Vec<V3> = r
        .get("positions")?
        .as_array()?
        .iter()
        .filter_map(v3)
        .collect();
    let tri_ix: Vec<[usize; 3]> = r
        .get("triangles")?
        .as_array()?
        .iter()
        .filter_map(|t| {
            let a = t.as_array()?;
            Some([
                a.first()?.as_u64()? as usize,
                a.get(1)?.as_u64()? as usize,
                a.get(2)?.as_u64()? as usize,
            ])
        })
        .collect();
    if tri_ix.is_empty()
        || tri_ix
            .iter()
            .any(|t| t.iter().any(|i| *i >= positions.len()))
    {
        return None;
    }
    let edges = h.run("model.edges", &json!({"body": body})).ok()?;
    let corners: Vec<V3> = edges
        .get("edges")?
        .as_array()?
        .iter()
        .flat_map(|e| {
            ["start", "end"]
                .into_iter()
                .filter_map(|k| e.get(k).and_then(v3))
                .collect::<Vec<_>>()
        })
        .collect();
    let (m, t) = placed(&positions, &corners)?;
    let world: Vec<V3> = positions.iter().map(|p| add(turn(&m, *p), t)).collect();
    Some(Mesh::new(
        tri_ix
            .iter()
            .map(|t| [world[t[0]], world[t[1]], world[t[2]]])
            .collect(),
    ))
}

/// Whether each of `points` is inside the part `body`: from its mesh where that can tell, else
/// asked of SolidCraft (256 a call).
pub fn classify(h: &mut dyn Host, body: &str, points: &[V3]) -> Result<Vec<bool>> {
    let mut out = vec![false; points.len()];
    let mut ask: Vec<usize> = Vec::new();
    match mesh(h, body) {
        Some(m) => {
            for (i, p) in points.iter().enumerate() {
                match m.inside(*p) {
                    Some(x) => out[i] = x,
                    None => ask.push(i),
                }
            }
        }
        None => ask = (0..points.len()).collect(),
    }
    crate::cable::CLASSIFIED
        .with(|c| *c.borrow_mut().entry(body.to_string()).or_insert(0) += ask.len());
    for chunk in ask.chunks(256) {
        let pts: Vec<V3> = chunk.iter().map(|i| points[*i]).collect();
        let r = h.run(
            "inspect.classify_points",
            &json!({"body": body, "points": pts}),
        )?;
        if let Some(res) = r.get("results").and_then(Value::as_array) {
            for (i, x) in chunk.iter().zip(res) {
                out[*i] = x.get("class").and_then(Value::as_str) == Some("inside");
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(lo: V3, hi: V3) -> Vec<[V3; 3]> {
        let c = |i: usize| -> V3 {
            [
                if i & 1 == 1 { hi[0] } else { lo[0] },
                if i & 2 == 2 { hi[1] } else { lo[1] },
                if i & 4 == 4 { hi[2] } else { lo[2] },
            ]
        };
        let faces = [
            [0, 1, 3, 2],
            [4, 6, 7, 5],
            [0, 4, 5, 1],
            [2, 3, 7, 6],
            [0, 2, 6, 4],
            [1, 5, 7, 3],
        ];
        faces
            .iter()
            .flat_map(|f| [[c(f[0]), c(f[1]), c(f[2])], [c(f[0]), c(f[2]), c(f[3])]])
            .collect()
    }

    #[test]
    fn inside_a_box_and_not_beside_it() {
        let m = Mesh::new(cube([0.0, 0.0, 0.0], [10.0, 20.0, 5.0]));
        assert_eq!(m.inside([5.0, 5.0, 2.0]), Some(true));
        assert_eq!(m.inside([0.5, 19.5, 4.5]), Some(true));
        assert_eq!(m.inside([5.0, 5.0, 6.0]), Some(false));
        assert_eq!(m.inside([11.0, 5.0, 2.0]), Some(false));
        assert_eq!(m.inside([-1.0, -1.0, 2.0]), Some(false));
    }

    #[test]
    fn a_gap_in_the_surface_is_not_guessed() {
        let mut t = cube([0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
        // No top.
        t.retain(|tri| !tri.iter().all(|p| p[2] == 10.0));
        let m = Mesh::new(t);
        assert_eq!(m.inside([5.0, 5.0, 5.0]), None);
    }

    #[test]
    fn a_turned_and_moved_part_is_placed() {
        let local: Vec<V3> = cube([0.0, 0.0, 0.0], [10.0, 20.0, 5.0])
            .iter()
            .flatten()
            .copied()
            .collect();
        // Turned a quarter about z and moved to x 100: (x, y) -> (100 - y, x).
        let world: Vec<V3> = local.iter().map(|p| [100.0 - p[1], p[0], p[2]]).collect();
        let (m, t) = placed(&local, &world).expect("placed");
        for (l, w) in local.iter().zip(&world) {
            let got = add(turn(&m, *l), t);
            assert!(
                (0..3).all(|k| (got[k] - w[k]).abs() < 1e-9),
                "{got:?} {w:?}"
            );
        }
    }
}
