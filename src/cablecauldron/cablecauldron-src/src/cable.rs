//! Route Cable and Strip Cable Ends: the SolidCraft commands that build a cable along a path,
//! color it, and cut its layers back at each end.
//!
//! A failed command ends the whole run and SolidCraft undoes everything it did, so everything
//! that can be checked is checked with read-only commands before the first edit.

use crate::catalog::{CableSpec, Shape, Strip};
use crate::colors::COPPER;
use crate::geom::{V3, dist, dot, sub};
use crate::host::{Error, Host, Result};
use crate::layout::{Jacket, Section};
use crate::path::{End, Path, PathPick, frame_of};
use crate::store::{Bodies, CableRecord, Document, Look, StripState};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// SolidCraft's sweep twists at most four turns over the whole path.
pub const MAX_TWIST_TURNS: f64 = 4.0;

const PVC_NAME: &str = "Cable PVC";
const PVC_DENSITY: f64 = 1.38;

// ---- reply helpers -------------------------------------------------------------------------

pub(crate) fn get_u64(v: &Value, key: &str, command: &str) -> Result<u64> {
    v.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| Error::reply(command, format!("no `{key}` in the reply")))
}

pub(crate) fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

fn point(v: Option<&Value>) -> Option<V3> {
    let a = v?.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

/// Every body name in the design.
pub fn body_names(h: &mut dyn Host) -> Result<BTreeSet<String>> {
    let r = h.run("inspect.measure", &json!({"names_only": true}))?;
    Ok(r.get("bodies")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|b| b.get("name").and_then(Value::as_str))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default())
}

/// "Cable 1", "Cable 2"…: the first prefix no body name and no stored cable uses yet.
pub fn unique_tag(h: &mut dyn Host, name: &str, doc: &Document) -> Result<String> {
    let names = body_names(h)?;
    let (_, _, comps) = components(h)?;
    // A cable's record keeps its name only while some of its bodies are there: one deleted (or
    // undone) leaves its record behind until the name is used again, which replaces it.
    let live = |c: &&CableRecord| {
        let mut all = c.bodies.all();
        all.extend(c.strip.renamed.values().cloned());
        all.iter()
            .any(|b| names.contains(b) || names.contains(&c.current(b)))
    };
    for n in 1..10_000 {
        let tag = format!("{name} {n}");
        let prefix = format!("{tag} ");
        if !names.iter().any(|b| b == &tag || b.starts_with(&prefix))
            && !doc.cables.iter().filter(live).any(|c| c.tag == tag)
            && !comps.contains(&tag)
        {
            return Ok(tag);
        }
    }
    Err(Error::invalid(
        "name",
        "no free cable name is left with this prefix",
    ))
}

/// Per-body volume and center (center of mass, or the box center for an open body).
pub(crate) fn measure(
    h: &mut dyn Host,
    bodies: &[String],
) -> Result<BTreeMap<String, (Option<f64>, V3)>> {
    let r = h.run("inspect.measure", &json!({"bodies": bodies}))?;
    let mut out = BTreeMap::new();
    for b in r
        .get("bodies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = b.get("name").and_then(Value::as_str) else {
            continue;
        };
        let vol = b.get("volume_mm3").and_then(Value::as_f64);
        let center = point(b.get("center_of_mass")).or_else(|| {
            let bb = b.get("bbox")?;
            let (lo, hi) = (point(bb.get("min"))?, point(bb.get("max"))?);
            Some([
                (lo[0] + hi[0]) / 2.0,
                (lo[1] + hi[1]) / 2.0,
                (lo[2] + hi[2]) / 2.0,
            ])
        });
        if let Some(c) = center {
            out.insert(name.to_string(), (vol, c));
        }
    }
    Ok(out)
}

/// Each body's box (from measuring it).
pub(crate) fn body_bboxes(
    h: &mut dyn Host,
    bodies: &[String],
) -> Result<BTreeMap<String, (V3, V3)>> {
    let r = h.run("inspect.measure", &json!({"bodies": bodies}))?;
    let mut out = BTreeMap::new();
    for b in r
        .get("bodies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = b.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(bb) = b.get("bbox") else { continue };
        if let (Some(lo), Some(hi)) = (point(bb.get("min")), point(bb.get("max"))) {
            out.insert(name.to_string(), (lo, hi));
        }
    }
    Ok(out)
}

/// Names in a JSON reply's material list, wherever the list sits.
fn material_names(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            if let Some(Value::String(n)) = m.get("name") {
                out.push(n.clone());
            }
            for x in m.values() {
                material_names(x, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| material_names(x, out)),
        _ => {}
    }
}

/// Copper for the conductors and PVC (made once, in the design) for the rest, so mass
/// properties mean something. Skipped quietly where the library has no copper.
fn assign_materials(
    h: &mut dyn Host,
    copper: &[String],
    plastic: &[String],
) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    let list = h.run("material.list", &json!({}))?;
    let mut names = Vec::new();
    material_names(&list, &mut names);
    if !copper.is_empty() {
        match names.iter().find(|n| n.eq_ignore_ascii_case("copper")) {
            Some(cu) => {
                h.run("material.assign", &json!({"bodies": copper, "material": cu}))?;
            }
            None => notes.push("no Copper material in this SolidCraft's library: the conductors keep the default material".to_string()),
        }
    }
    if !plastic.is_empty() {
        let pvc = match names
            .iter()
            .find(|n| n.eq_ignore_ascii_case("pvc") || n.as_str() == PVC_NAME)
        {
            Some(n) => n.clone(),
            None => {
                h.run(
                    "material.create",
                    &json!({"name": PVC_NAME, "density_g_cm3": PVC_DENSITY, "color": "#d8d8d8"}),
                )?;
                PVC_NAME.to_string()
            }
        };
        h.run(
            "material.assign",
            &json!({"bodies": plastic, "material": pvc}),
        )?;
    }
    Ok(notes)
}

/// Color bodies, one call per look.
pub(crate) fn assign_looks(h: &mut dyn Host, looks: &BTreeMap<String, Look>) -> Result<()> {
    let mut by_look: BTreeMap<(String, u64, u64), Vec<String>> = BTreeMap::new();
    for (body, l) in looks {
        let key = (
            l.color.clone(),
            (l.metallic * 1000.0) as u64,
            (l.roughness * 1000.0) as u64,
        );
        by_look.entry(key).or_default().push(body.clone());
    }
    for ((color, _, _), bodies) in by_look {
        let l = &looks[&bodies[0]];
        h.run(
            "appearance.assign",
            &json!({"bodies": bodies, "color": color, "pbr": {"metallic": l.metallic, "roughness": l.roughness, "dielectric_ior": 1.5}}),
        )?;
    }
    Ok(())
}

pub(crate) fn plastic_look(hex: &str) -> Look {
    Look {
        color: hex.to_string(),
        metallic: 0.0,
        roughness: 0.55,
    }
}

fn tin_look() -> Look {
    Look {
        color: "#b9bcc1".to_string(),
        metallic: 0.85,
        roughness: 0.35,
    }
}

fn solder_look() -> Look {
    Look {
        color: "#c9ccd1".to_string(),
        metallic: 0.9,
        roughness: 0.28,
    }
}

/// Solder bodies get a solder material (made once, in the design).
fn assign_solder(h: &mut dyn Host, bodies: &[String]) -> Result<()> {
    if bodies.is_empty() {
        return Ok(());
    }
    let list = h.run("material.list", &json!({}))?;
    let mut names = Vec::new();
    material_names(&list, &mut names);
    if !names.iter().any(|n| n == SOLDER_NAME) {
        h.run(
            "material.create",
            &json!({"name": SOLDER_NAME, "density_g_cm3": 7.4, "color": "#c9ccd1"}),
        )?;
    }
    h.run(
        "material.assign",
        &json!({"bodies": bodies, "material": SOLDER_NAME}),
    )?;
    Ok(())
}

const SOLDER_NAME: &str = "Cable solder";

fn copper_look() -> Look {
    Look {
        color: COPPER.hex.to_string(),
        metallic: 1.0,
        roughness: 0.32,
    }
}

// ---- Planned routes ------------------------------------------------------------------------

/// The parts a new route must not pass through: every closed, exactly modeled body (mesh and
/// open bodies can't say what is inside them) but the cable's own, by name and box.
pub struct PartProbe {
    bodies: Vec<(String, V3, V3)>,
    /// Detailed parts (a terminal block, an imported supply): asking about a point in one is
    /// slow, so the router takes its box as solid away from the cable's own ends.
    detailed: BTreeSet<String>,
    /// The other cables, each as points along its route and its radius: a new route keeps off
    /// them (they're never measured: their routes are known).
    cables: Vec<(String, Vec<V3>, f64)>,
    /// Those of them that are bunched (a harness): a new route joins them where it goes their way.
    bunched: BTreeSet<String>,
    /// Wire ducts and cable trays: long open channels (by their boxes) that wires are laid in.
    /// Never taken as solid, however detailed (a slotted duct has hundreds of edges).
    channels: Vec<(V3, V3)>,
    /// Where the parts were looked for: past this nothing's known (none: everywhere was).
    known: Option<(V3, V3)>,
}

impl PartProbe {
    /// Whether `name` is another cable (as `hits` names them).
    pub fn is_cable(&self, name: &str) -> bool {
        self.cables.iter().any(|c| c.0 == name)
    }

    /// The part whose box is `lo`..`hi` (a channel's body).
    pub fn body_with_box(&self, lo: V3, hi: V3) -> Option<String> {
        self.bodies
            .iter()
            .find(|b| b.1 == lo && b.2 == hi)
            .map(|b| b.0.clone())
    }

    /// The wire ducts and cable trays found (their boxes).
    pub fn channels(&self) -> &[(V3, V3)] {
        &self.channels
    }

    /// A part's box, by name.
    pub fn box_of(&self, name: &str) -> Option<(V3, V3)> {
        self.bodies.iter().find(|b| b.0 == name).map(|b| (b.1, b.2))
    }

    /// Whether `name` is a part this can test (solid, exactly modeled).
    pub fn has(&self, name: &str) -> bool {
        self.bodies.iter().any(|b| b.0 == name)
    }

    /// The same parts without `name` (a terminal the conductor goes into on purpose).
    /// The same, taking no notice of these cables.
    pub fn without_cables(mut self, tags: &[String]) -> PartProbe {
        self.cables.retain(|c| !tags.contains(&c.0));
        self
    }

    /// The parts alone (no other cables).
    pub fn parts_only(&self) -> PartProbe {
        PartProbe {
            bodies: self.bodies.clone(),
            detailed: self.detailed.clone(),
            cables: Vec::new(),
            channels: self.channels.clone(),
            bunched: self.bunched.clone(),
            known: self.known,
        }
    }

    pub fn without(&self, name: Option<&str>) -> PartProbe {
        PartProbe {
            bodies: self
                .bodies
                .iter()
                .filter(|b| Some(b.0.as_str()) != name)
                .cloned()
                .collect(),
            detailed: self.detailed.clone(),
            cables: self.cables.clone(),
            channels: self.channels.clone(),
            bunched: self.bunched.clone(),
            known: self.known,
        }
    }

    /// Which parts (and other cables) the route through `points` passes through. `points` come
    /// as stations of five, the center line and four round it at the cable's radius (see
    /// `route::probe_points`). Points every step can step over a part thinner than the step (a
    /// pin, a sheet): a route clear at that spacing is tried again every 0.4 mm wherever it
    /// passes a part's box.
    pub fn hits(&mut self, h: &mut dyn Host, points: &[V3]) -> Result<Vec<String>> {
        let mut hit = self.cable_hits(points);
        hit.extend(self.part_hits(h, points)?);
        if hit.is_empty() {
            let fine = refine(points, 0.4, &self.bodies);
            hit = self.part_hits(h, &fine)?;
        }
        Ok(hit)
    }

    /// Where the route first meets each part it passes through (for the log).
    pub fn where_hits(&self, h: &mut dyn Host, points: &[V3]) -> Result<Vec<(String, V3)>> {
        let mut out = Vec::new();
        for (name, lo, hi) in &self.bodies {
            let inside: Vec<V3> = points
                .iter()
                .copied()
                .filter(|p| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]))
                .collect();
            if let Some(i) = crate::mesh::classify(h, name, &inside)?
                .iter()
                .position(|x| *x)
            {
                out.push((name.clone(), inside[i]));
            }
        }
        Ok(out)
    }

    pub(crate) fn part_hits(&self, h: &mut dyn Host, points: &[V3]) -> Result<Vec<String>> {
        let mut hit = Vec::new();
        for (name, lo, hi) in &self.bodies {
            let inside: Vec<V3> = points
                .iter()
                .copied()
                .filter(|p| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]))
                .collect();
            if crate::mesh::classify(h, name, &inside)?.iter().any(|x| *x) {
                hit.push(name.clone());
            }
        }
        Ok(hit)
    }

    /// The other cables the route runs into: its center line nearer theirs than the two radii.
    /// The other cables near: points along each one's route, and its radius.
    pub fn cable_routes(&self) -> Vec<(Vec<V3>, f64)> {
        self.cables.iter().map(|c| (c.1.clone(), c.2)).collect()
    }

    /// Another cable's route (as points along it) and radius, by its name.
    pub fn cable_route(&self, tag: &str) -> Option<(Vec<V3>, f64)> {
        self.cables
            .iter()
            .find(|c| c.0 == tag)
            .map(|c| (c.1.clone(), c.2))
    }

    pub fn cable_hits(&self, points: &[V3]) -> Vec<String> {
        const STATION: usize = 5;
        let center: Vec<V3> = points.chunks(STATION).map(|c| c[0]).collect();
        let r_self = points
            .chunks(STATION)
            .find(|c| c.len() == STATION)
            .map_or(0.0, |c| dist(c[0], c[1]) / 0.9);
        let mut hit = Vec::new();
        for (tag, route, r) in &self.cables {
            let reach = r_self + r;
            let close = center.iter().any(|p| {
                route
                    .windows(2)
                    .any(|w| crate::geom::dist_to_segment(*p, w[0], w[1]) < reach)
            });
            if close {
                hit.push(tag.clone());
            }
        }
        hit
    }
}

/// The parts and cables as the grid router sees them.
pub struct ProbeSpace<'a, 'h> {
    pub probe: &'a PartProbe,
    pub h: &'a mut (dyn Host + 'h),
    /// Near these (the cable's own ends) detailed parts are asked exactly; elsewhere their box
    /// is taken as solid.
    pub exact_near: Vec<V3>,
    pub exact_within: f64,
}

thread_local! {
    /// Whether a point is inside a part, for each point asked this run.
    pub static INSIDE: std::cell::RefCell<std::collections::HashMap<[i64; 4], bool>> = std::cell::RefCell::new(Default::default());
    /// Points classified against each part this run (for the log: planning time is mostly this).
    pub static CLASSIFIED: std::cell::RefCell<std::collections::BTreeMap<String, usize>> = std::cell::RefCell::new(Default::default());
}

/// The points classified against each part so far this run, for the log.
pub fn classified_summary() -> String {
    CLASSIFIED.with(|c| {
        let mut v: Vec<(String, usize)> = c.borrow().iter().map(|(k, n)| (k.clone(), *n)).collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        let total: usize = v.iter().map(|x| x.1).sum();
        format!(
            "{total} points classified: {}",
            v.iter()
                .take(8)
                .map(|(k, n)| format!("{k} {n}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    })
}

const NO_MEMO: bool = false;

impl crate::grid::Space for ProbeSpace<'_, '_> {
    fn inside_exact(&mut self, points: &[V3]) -> Result<Vec<bool>> {
        let within = std::mem::replace(&mut self.exact_within, f64::INFINITY);
        let r = self.inside_now(points);
        self.exact_within = within;
        r
    }
    fn inside(&mut self, points: &[V3]) -> Result<Vec<bool>> {
        if NO_MEMO {
            return self.inside_now(points);
        }
        // Each point once a run: a route looked for again (wider of other cables, or round a
        // part it met) asks about the same grid.
        // (Keyed by the parts asked about too: a probe can leave one out.)
        let parts = {
            use std::hash::{Hash, Hasher};
            let mut hs = std::collections::hash_map::DefaultHasher::new();
            for b in &self.probe.bodies {
                b.0.hash(&mut hs);
            }
            for q in &self.exact_near {
                q.map(|x| (x * 1000.0).round() as i64).hash(&mut hs);
            }
            hs.finish() as i64
        };
        let key = |p: &V3| {
            [
                parts,
                (p[0] * 1000.0).round() as i64,
                (p[1] * 1000.0).round() as i64,
                (p[2] * 1000.0).round() as i64,
            ]
        };
        let known: Vec<Option<bool>> = INSIDE.with(|m| {
            let m = m.borrow();
            points.iter().map(|p| m.get(&key(p)).copied()).collect()
        });
        let ask: Vec<V3> = points
            .iter()
            .zip(&known)
            .filter(|(_, k)| k.is_none())
            .map(|(p, _)| *p)
            .collect();
        let answers = self.inside_now(&ask)?;
        INSIDE.with(|m| {
            let mut m = m.borrow_mut();
            for (p, a) in ask.iter().zip(&answers) {
                m.insert(key(p), *a);
            }
        });
        let mut it = answers.into_iter();
        Ok(known
            .into_iter()
            .map(|k| k.unwrap_or_else(|| it.next().unwrap_or(false)))
            .collect())
    }
    fn boxes(&self) -> Vec<(V3, V3)> {
        self.probe
            .bodies
            .iter()
            .map(|(_, lo, hi)| (*lo, *hi))
            .collect()
    }
    fn channels(&self) -> Vec<(V3, V3)> {
        self.probe.channels.clone()
    }
    fn known(&self) -> Option<(V3, V3)> {
        self.probe.known
    }
    fn lanes(&self) -> Vec<(Vec<V3>, f64)> {
        self.probe
            .cables
            .iter()
            .map(|(_, r, rad)| (r.clone(), *rad))
            .collect()
    }
    fn named_lanes(&self) -> Vec<(String, Vec<V3>, f64)> {
        self.probe.cables.clone()
    }
    fn fixed(&self) -> Vec<String> {
        // (Harnesses, and one about to be laid: it isn't built yet.)
        let mut f: Vec<String> = self.probe.bunched.iter().cloned().collect();
        f.extend(
            self.probe
                .cables
                .iter()
                .filter(|c| c.0.starts_with("the new cable"))
                .map(|c| c.0.clone()),
        );
        f
    }
    fn attract(&self) -> Vec<(Vec<V3>, f64)> {
        let prefs = crate::grid::prefs();
        // (A wire laid on its own: the harnesses already there; Bunch: the ones it lays with.)
        let with: Vec<String> =
            if prefs.attract.is_empty() && prefs.trunk.is_none() && prefs.bundle.is_none() {
                self.probe
                    .bunched
                    .iter()
                    .filter(|t| !prefs.ignore.contains(t))
                    .cloned()
                    .collect()
            } else {
                prefs.attract
            };
        self.probe
            .cables
            .iter()
            .filter(|(t, _, _)| with.contains(t))
            .map(|(_, r, rad)| (r.clone(), *rad))
            .collect()
    }
}

impl ProbeSpace<'_, '_> {
    /// [`PartProbe::hits`] for a route the grid found: other cables, and the parts, a detailed
    /// one's box taken as solid well inside it and away from the ends (asking it is slow).
    pub fn hits(&mut self, points: &[V3], margin: f64) -> Result<Vec<String>> {
        let mut hit = self.probe.cable_hits(points);
        hit.extend(self.part_hits(points, margin)?);
        if hit.is_empty() {
            let fine = refine(points, 0.4, &self.probe.bodies);
            hit = self.part_hits(&fine, margin)?;
        }
        Ok(hit)
    }

    fn part_hits(&mut self, points: &[V3], margin: f64) -> Result<Vec<String>> {
        let (near, within) = (self.exact_near.clone(), self.exact_within);
        let mut hit = Vec::new();
        for (name, lo, hi) in self.probe.bodies.clone() {
            let inside: Vec<V3> = points
                .iter()
                .copied()
                .filter(|p| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]))
                .collect();
            if self.probe.detailed.contains(&name) {
                let deep = |p: &V3| {
                    (0..3).all(|k| p[k] >= lo[k] + margin && p[k] <= hi[k] - margin)
                        && !near.iter().any(|q| dist(*q, *p) < within)
                };
                if inside.iter().any(deep) {
                    hit.push(name.clone());
                    continue;
                }
            }
            if crate::mesh::classify(self.h, &name, &inside)?
                .iter()
                .any(|x| *x)
            {
                hit.push(name.clone());
            }
        }
        Ok(hit)
    }

    /// The first of `points` inside a part (for the log).
    pub fn first_hit(&mut self, points: &[V3]) -> Result<Option<V3>> {
        let inside = self.inside_now(points)?;
        Ok(points.iter().zip(inside).find(|(_, x)| *x).map(|(p, _)| *p))
    }

    /// Which of `points` are inside a part.
    pub fn inside_points(&mut self, points: &[V3]) -> Result<Vec<bool>> {
        self.inside_now(points)
    }

    fn inside_now(&mut self, points: &[V3]) -> Result<Vec<bool>> {
        let (probe, h) = (&self.probe, &mut self.h);
        let mut out = vec![false; points.len()];
        let (near, within) = (&self.exact_near, self.exact_within);
        for (name, lo, hi) in &probe.bodies {
            let mut idx: Vec<usize> = (0..points.len())
                .filter(|i| {
                    !out[*i] && (0..3).all(|k| points[*i][k] >= lo[k] && points[*i][k] <= hi[k])
                })
                .collect();
            if probe.detailed.contains(name) {
                // Away from the ends: its box, solid (a route keeps clear of a detailed part's
                // nooks and holes: over a perforated cover, not through it).
                idx.retain(|i| {
                    let close = near.iter().any(|q| dist(*q, points[*i]) < within);
                    if !close {
                        out[*i] = true;
                    }
                    close
                });
            }
            let pts: Vec<V3> = idx.iter().map(|i| points[*i]).collect();
            for (i, x) in idx.iter().zip(crate::mesh::classify(&mut **h, name, &pts)?) {
                if x {
                    out[*i] = true;
                }
            }
        }
        Ok(out)
    }
}

/// `points` (stations of five) with more stations between each two, `step` mm apart, where the
/// stretch between them passes through one of the boxes.
fn refine(points: &[V3], step: f64, boxes: &[(String, V3, V3)]) -> Vec<V3> {
    const STATION: usize = 5;
    let stations: Vec<&[V3]> = points
        .chunks(STATION)
        .filter(|c| c.len() == STATION)
        .collect();
    let mut out = Vec::new();
    for w in stations.windows(2) {
        let (a, b) = (w[0], w[1]);
        let lo: V3 = std::array::from_fn(|k| {
            a.iter()
                .chain(b.iter())
                .map(|p| p[k])
                .fold(f64::INFINITY, f64::min)
        });
        let hi: V3 = std::array::from_fn(|k| {
            a.iter()
                .chain(b.iter())
                .map(|p| p[k])
                .fold(f64::NEG_INFINITY, f64::max)
        });
        if !boxes
            .iter()
            .any(|(_, l, u)| (0..3).all(|k| lo[k] <= u[k] && hi[k] >= l[k]))
        {
            continue;
        }
        let n = (dist(a[0], b[0]) / step).ceil() as usize;
        for i in 1..n {
            let t = i as f64 / n as f64;
            out.extend((0..STATION).map(|k| crate::geom::lerp(a[k], b[k], t)));
        }
    }
    out
}

/// The parts in the design, leaving out the bodies of the cable `tag`.
/// Points along a cable's route as it's drawn now.
pub fn route_points(h: &mut dyn Host, c: &CableRecord) -> Vec<V3> {
    let picks = route_as_drawn(h, &c.path).unwrap_or_else(|_| c.path.clone());
    let ids: BTreeSet<u64> = picks
        .iter()
        .filter_map(|p| {
            if let PathPick::Curve(r) = p {
                Some(r.sketch)
            } else {
                None
            }
        })
        .collect();
    let Ok(sketches) = crate::path::inspect_sketches(h, ids) else {
        return Vec::new();
    };
    let mut route = Vec::new();
    for p in &picks {
        if let PathPick::Curve(r) = p
            && let Some(sk) = sketches.get(&r.sketch)
        {
            route.extend(crate::path::curve_points(sk, r));
        }
    }
    route
}

pub fn part_probe(h: &mut dyn Host, tag: &str, near: &[V3]) -> Result<PartProbe> {
    // (Each route's sketch read once while it's put together.)
    crate::path::keep_sketches(true);
    let r = probe_parts(h, tag, near);
    crate::path::keep_sketches(false);
    r
}

fn probe_parts(h: &mut dyn Host, tag: &str, near: &[V3]) -> Result<PartProbe> {
    // Only bodies near the route (its ends and places, with room for it to go round), and no
    // cable's own bodies: measuring every body of a big design (or of many swept cables) is
    // what made planning slow.
    let doc = Document::load(h)?;
    let own = format!("{tag} ");
    let mut known = None;
    let mut list = json!({"names_only": true});
    if !near.is_empty() {
        let lo: V3 =
            std::array::from_fn(|k| near.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
        let hi: V3 =
            std::array::from_fn(|k| near.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
        let room = (0.5 * dist(lo, hi)).max(50.0);
        list["within"] = json!({"min": lo.map(|x| x - room), "max": hi.map(|x| x + room)});
        known = Some((lo.map(|x| x - room), hi.map(|x| x + room)));
    }
    let r = h.run("inspect.measure", &list)?;
    // The other cables near it, by their routes as drawn now.
    let listed: BTreeSet<String> = r
        .get("bodies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|b| b.get("name").and_then(Value::as_str).map(String::from))
        .collect();
    // (All their routes' sketches at once.)
    if !near.is_empty() {
        let ids: BTreeSet<u64> = doc
            .cables
            .iter()
            .filter(|c| c.tag != tag)
            .flat_map(|c| c.path.iter())
            .filter_map(|p| match p {
                PathPick::Curve(r) => Some(r.sketch),
                _ => None,
            })
            .collect();
        let _ = crate::path::inspect_sketches(h, ids);
    }
    let mut cables = Vec::new();
    let mut bunched = BTreeSet::new();
    for c in doc
        .cables
        .iter()
        .filter(|c| c.tag != tag && listed.iter().any(|n| c.owns(n)))
    {
        let route = route_points(h, c);
        let routed = route.len() >= 2;
        if routed {
            // (Dressed: its ties or wrap stand out round it. A route keeps clear of them, and one
            // joining it lies against them.)
            let dressed = listed.iter().any(|n| dressed_by(n, &c.tag));
            cables.push((
                c.tag.clone(),
                route,
                c.outside / 2.0 + if dressed { DRESS_DEPTH } else { 0.0 },
            ));
        }
        if routed && c.bunched {
            bunched.insert(c.tag.clone());
        }
        // Its broken-out conductors' runs.
        for x in &c.strip.extra {
            if x.run.len() >= 2 {
                cables.push((c.tag.clone(), x.run.clone(), x.run_r));
            }
        }
    }
    // (One about to be laid, that this one must keep clear of too.)
    for (k, (route, r)) in crate::grid::prefs().extra_lanes.into_iter().enumerate() {
        if route.len() >= 2 {
            cables.push((format!("the new cable {}", k + 1), route, r));
        }
    }
    let names: Vec<String> = r
        .get("bodies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|b| b.get("name").and_then(Value::as_str).map(String::from))
        .filter(|n| !n.starts_with(&own) && !doc.cables.iter().any(|c| c.owns(n)))
        .collect();
    if names.is_empty() {
        return Ok(PartProbe {
            bodies: Vec::new(),
            detailed: BTreeSet::new(),
            cables,
            channels: Vec::new(),
            bunched,
            known,
        });
    }
    let boxes = body_boxes(h, &names)?;
    let mut bodies: Vec<(String, V3, V3)> = names
        .iter()
        .filter_map(|n| boxes.get(n).filter(|b| b.0).map(|b| (n.clone(), b.1, b.2)))
        .collect();
    let mut detailed = detailed_parts(h, &names);
    // A DIN rail (long, narrow and low): its box, solid. A route never runs in its channel, and its
    // thin sides and flanges fall between the router's cubes.
    for (name, lo, hi) in &bodies {
        let size: V3 = std::array::from_fn(|k| hi[k] - lo[k]);
        let (long, short) = if size[0] >= size[1] {
            (size[0], size[1])
        } else {
            (size[1], size[0])
        };
        if size[2] <= 12.0 && short <= 60.0 && long >= 4.0 * short {
            detailed.insert(name.clone());
        }
    }
    let mut channels = channels(h, &bodies)?;
    // The ducts further off too (a riser beyond the ends, joining the ducts by each): the way
    // along the ducts can go through them.
    if !near.is_empty() {
        let all = h.run("inspect.measure", &json!({"names_only": true}))?;
        let far: Vec<String> = all
            .get("bodies")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|b| b.get("name").and_then(Value::as_str).map(String::from))
            .filter(|n| {
                !listed.contains(n)
                    && !n.starts_with(&own)
                    && !doc.cables.iter().any(|c| c.owns(n))
                    && !n.contains(" over ")
            })
            .collect();
        if !far.is_empty() {
            let far_boxes = body_boxes(h, &far)?;
            let far_bodies: Vec<(String, V3, V3)> = far
                .iter()
                .filter_map(|n| {
                    far_boxes
                        .get(n)
                        .filter(|b| b.0)
                        .map(|b| (n.clone(), b.1, b.2))
                })
                .collect();
            let far_ducts = crate::cable::channels(h, &far_bodies)?;
            // (As parts too: the way from one into the next is through their walls' slots.)
            bodies.extend(far_ducts.iter().cloned());
            channels.extend(far_ducts);
        }
    }
    // (And the cables in them, however far off: a wire's lane is chosen among all of them.)
    if !near.is_empty() && !channels.is_empty() {
        for c in doc.cables.iter().filter(|c| c.tag != tag && !listed.iter().any(|n| c.owns(n))) {
            let route = route_points(h, c);
            if route.len() >= 2 {
                if c.bunched {
                    bunched.insert(c.tag.clone());
                }
                cables.push((c.tag.clone(), route, c.outside / 2.0));
            }
            for x in c.strip.extra.iter().filter(|x| x.run.len() >= 2) {
                cables.push((c.tag.clone(), x.run.clone(), x.run_r));
            }
        }
    }
    CHANNELS_SEEN.with(|c| {
        let mut c = c.borrow_mut();
        for (_, l, h) in &channels {
            if !c.contains(&(*l, *h)) {
                c.push((*l, *h));
            }
        }
    });
    // (A duct is asked exactly: its box taken as solid would be a wall across the panel.)
    for (name, _, _) in &channels {
        detailed.remove(name);
    }
    Ok(PartProbe {
        bodies,
        detailed,
        cables,
        channels: channels.into_iter().map(|c| (c.1, c.2)).collect(),
        bunched,
        known,
    })
}

thread_local! {
    /// The wire ducts found this run (for the reply's route figures).
    pub static CHANNELS_SEEN: std::cell::RefCell<Vec<(V3, V3)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// How far a dress (ties, tape, lacing, a wrap) stands out round the wires it holds, mm.
const DRESS_DEPTH: f64 = 2.5;

/// Whether the body `name` is part of a dress over the cable `tag` (dress bodies are named
/// "Ties over Cable 1, Cable 2 tie 3 head" and the like).
fn dressed_by(name: &str, tag: &str) -> bool {
    let Some((_, over)) = name.split_once(" over ") else {
        return false;
    };
    over.split(", ")
        .any(|t| t == tag || t.starts_with(&format!("{tag} ")))
}

/// The wire ducts and cable trays among `bodies`: long open channels. By its box, a part much
/// longer than it is wide (along X or Y), deep enough to lay wires in (not a DIN rail), and
/// empty along its middle and open at the top there (a slotted duct with its cover off, a
/// tray), not a cover over something (a heat shield is closed on top).
pub fn channels(h: &mut dyn Host, bodies: &[(String, V3, V3)]) -> Result<Vec<(String, V3, V3)>> {
    let mut out = Vec::new();
    for (name, lo, hi) in bodies {
        let size: V3 = std::array::from_fn(|k| hi[k] - lo[k]);
        let (long, short) = if size[0] >= size[1] { (0, 1) } else { (1, 0) };
        if size[long] < 3.0 * size[short]
            || size[short] < 15.0
            || size[short] > 300.0
            || size[2] < 15.0
        {
            continue;
        }
        let mut pts = Vec::new();
        for f in [0.2, 0.5, 0.8] {
            for z in [lo[2] + 0.5 * size[2], hi[2] - 1.0] {
                let mut p = [0.0; 3];
                p[long] = lo[long] + f * size[long];
                p[short] = lo[short] + 0.5 * size[short];
                p[2] = z;
                pts.push(p);
            }
        }
        if crate::mesh::classify(h, name, &pts)?.iter().all(|x| !*x) {
            out.push((name.clone(), *lo, *hi));
        }
    }
    Ok(out)
}

/// Each named body's box, and whether it is a solid that points can be tested against.
/// Measuring a big imported part takes a second or more and parts rarely change between one
/// cable and the next, so what was measured is kept for this design (outside it, in user
/// storage) and only bodies not seen before are measured.
pub fn body_boxes(h: &mut dyn Host, names: &[String]) -> Result<BTreeMap<String, (bool, V3, V3)>> {
    let design = h.design_id().unwrap_or_default();
    let mut cache: BTreeMap<String, Value> = h
        .user_get(BOX_CACHE)
        .filter(|v| v.get("design").and_then(Value::as_str) == Some(design.as_str()))
        .and_then(|v| {
            v.get("boxes")
                .and_then(Value::as_object)
                .map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        })
        .unwrap_or_default();
    let missing: Vec<String> = names
        .iter()
        .filter(|n| !cache.contains_key(*n))
        .cloned()
        .collect();
    if !missing.is_empty() {
        // A part's box from its edges' ends and middles: as exact as measuring it, and a
        // hundred times quicker on a big imported part (measuring works out its mass too).
        for name in &missing {
            let Ok(r) = h.run("model.edges", &json!({"body": name})) else {
                continue;
            };
            let pts: Vec<V3> = r
                .get("edges")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .flat_map(|e| {
                    ["start", "end", "mid"]
                        .into_iter()
                        .filter_map(|k| point(e.get(k)))
                        .collect::<Vec<_>>()
                })
                .collect();
            if pts.is_empty() {
                continue;
            }
            let pad = 0.5;
            let lo: V3 = std::array::from_fn(|k| {
                pts.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min) - pad
            });
            let hi: V3 = std::array::from_fn(|k| {
                pts.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) + pad
            });
            let edges = r.get("edges").and_then(Value::as_array).map_or(0, Vec::len);
            cache.insert(
                name.to_string(),
                json!({"exact": true, "min": lo, "max": hi, "edges": edges}),
            );
        }
        let _ = h.user_set(BOX_CACHE, &json!({"design": design, "boxes": cache}));
    }
    Ok(names
        .iter()
        .filter_map(|n| {
            let c = cache.get(n)?;
            Some((
                n.clone(),
                (
                    c.get("exact").and_then(Value::as_bool) == Some(true),
                    point(c.get("min"))?,
                    point(c.get("max"))?,
                ),
            ))
        })
        .collect())
}

/// The parts with many edges (from the box cache `body_boxes` just filled).
fn detailed_parts(h: &mut dyn Host, names: &[String]) -> BTreeSet<String> {
    let cache = h
        .user_get(BOX_CACHE)
        .and_then(|v| v.get("boxes").cloned())
        .unwrap_or(Value::Null);
    names
        .iter()
        .filter(|n| {
            cache
                .get(n.as_str())
                .and_then(|c| c.get("edges"))
                .and_then(Value::as_u64)
                .unwrap_or(0)
                > DETAILED_EDGES
        })
        .cloned()
        .collect()
}

/// A part with more edges than this is slow to ask about points (an imported part in detail).
const DETAILED_EDGES: u64 = 300;

/// User storage: the parts' boxes measured for the open design (see `part_probe`).
const BOX_CACHE: &str = "part-boxes";

/// How a drawn route's end is held: free, its end point fixed, or its whole straight lead
/// fixed (so the cable keeps leaving its terminal square).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fix {
    Free,
    Point,
    Lead,
}

impl Fix {
    /// A route end leaving its terminal a set way keeps its lead; else just its point.
    pub fn of(end: &crate::route::End) -> Fix {
        if end.out.is_some() {
            Fix::Lead
        } else {
            Fix::Point
        }
    }
}

/// A drawn route: its sketch, each route's pieces in order, and the straight leads held fixed
/// (start, end), which a profile or a strip cut can sit on without a plane to follow them.
pub type Drawn = (u64, Vec<Vec<PathPick>>, Vec<(V3, V3)>);

/// Draw planned routes as 3D lines and arcs in a new sketch named `name`, each route's ends
/// held as `fix` says.
/// Three points SolidCraft can't put an arc through: two (nearly) the same, or (nearly) in a
/// line. Drawn as a straight line instead.
fn three_in_a_line(a: V3, m: V3, b: V3) -> bool {
    let (ab, am) = (sub(b, a), sub(m, a));
    let span = dist(a, b);
    span < 1e-3
        || dist(a, m) < 1e-3
        || dist(m, b) < 1e-3
        || crate::geom::norm(crate::geom::cross(ab, am)) / span < 2e-3
}

fn arc_too_flat(piece: &crate::route::Piece) -> bool {
    match piece {
        crate::route::Piece::Arc {
            start, mid, end, ..
        } => three_in_a_line(*start, *mid, *end),
        _ => false,
    }
}

pub fn draw_plans(
    h: &mut dyn Host,
    name: &str,
    plans: &[(&crate::route::Plan, [Fix; 2])],
) -> Result<Drawn> {
    use crate::path::CurveRef;
    use crate::route::Piece;
    let made = h.run("sketch.create", &json!({"plane": "XY", "name": name}))?;
    let sketch = get_u64(&made, "sketch", "sketch.create")?;
    NEW_ROUTES.with(|r| r.borrow_mut().push(name.to_string()));
    h.run(
        "sketch.options",
        &json!({"sketch": sketch, "sketch_3d": true}),
    )?;
    let first_curve = |r: &Value, cmd: &str| -> Result<String> {
        r.get("curves")
            .and_then(Value::as_array)
            .and_then(|c| c.first())
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| Error::reply(cmd, "no curve id"))
    };
    let mut out = Vec::new();
    let mut fixed_leads = Vec::new();
    for (plan, fix) in plans {
        let mut picks = Vec::new();
        let mut ids: Vec<(String, bool)> = Vec::new();
        // Each piece is joined to the one before where they meet (SolidCraft joins drawn 3D
        // ends that meet), and nothing more: no tangency to hold, so every point but the fixed
        // ends can always be dragged.
        for piece in &plan.pieces {
            let (curve, is_line) = match piece {
                Piece::Line { a, b } => (
                    first_curve(
                        &h.run("sketch.line3d", &json!({"points": [a, b]}))?,
                        "sketch.line3d",
                    )?,
                    true,
                ),
                Piece::Arc { start, end, .. } if arc_too_flat(piece) => (
                    first_curve(
                        &h.run("sketch.line3d", &json!({"points": [start, end]}))?,
                        "sketch.line3d",
                    )?,
                    true,
                ),
                Piece::Arc {
                    start, mid, end, ..
                } => (
                    first_curve(
                        &h.run(
                            "sketch.arc3d",
                            &json!({"start": start, "through": mid, "end": end}),
                        )?,
                        "sketch.arc3d",
                    )?,
                    false,
                ),
            };
            ids.push((curve.clone(), is_line));
            picks.push(PathPick::Curve(CurveRef { sketch, curve }));
        }
        // The ends stay where they are: a lead whole, else its end point.
        let mut hold: Vec<String> = Vec::new();
        let last = ids.len().saturating_sub(1);
        for (k, (at, f)) in [(0, fix[0]), (last, fix[1])].into_iter().enumerate() {
            let Some((id, is_line)) = ids.get(at) else {
                continue;
            };
            match f {
                Fix::Lead if *is_line => {
                    for e in ["start", "end"] {
                        hold.push(format!("{id}.{e}"));
                    }
                    if let Piece::Line { a, b } = plan.pieces[at] {
                        fixed_leads.push((a, b));
                    }
                }
                Fix::Lead | Fix::Point => {
                    hold.push(format!("{id}.{}", if k == 0 { "start" } else { "end" }))
                }
                Fix::Free => {}
            }
        }
        hold.dedup();
        hold.sort();
        hold.dedup();
        if !hold.is_empty() {
            h.run(
                "sketch.constraint.fix",
                &json!({"sketch": sketch, "entities": hold, "fixed": true}),
            )?;
        }
        out.push(picks);
    }
    h.run("sketch.finish", &json!({}))?;
    Ok((sketch, out, fixed_leads))
}

pub fn draw_plan(
    h: &mut dyn Host,
    name: &str,
    plan: &crate::route::Plan,
    fix: [Fix; 2],
) -> Result<(u64, Vec<PathPick>, Vec<(V3, V3)>)> {
    let (sketch, mut picks, fixed) = draw_plans(h, name, &[(plan, fix)])?;
    Ok((sketch, picks.remove(0), fixed))
}

/// A sleeve (an outer jacket over wires bunched together, as Assemble makes): a tube `r_out`
/// round and `r_in` inside, swept along `plan`, colored `hex`; its features grouped as `name`.
/// Its bodies.
pub fn sweep_sleeve(
    h: &mut dyn Host,
    name: &str,
    plan: &crate::route::Plan,
    r_in: f64,
    r_out: f64,
    hex: &str,
) -> Result<Vec<String>> {
    let (route_sketch, picks, _) =
        draw_plan(h, &format!("{name} route"), plan, [Fix::Free, Fix::Free])?;
    let path = Path::resolve(h, &picks, false)?;
    let dir = path
        .segments
        .first()
        .and_then(|s| s.entry_dir())
        .unwrap_or([1.0, 0.0, 0.0]);
    let f = square_frame(path.start(), dir);
    let sk = h.run("sketch.create", &json!({"plane": {"origin": f.origin, "x_dir": f.x, "y_dir": f.y}, "name": format!("{name} profile")}))?;
    let sketch = get_u64(&sk, "sketch", "sketch.create")?;
    for r in [r_out, r_in] {
        h.run(
            "sketch.circle.center",
            &json!({"center": [0.0, 0.0], "radius": r}),
        )?;
    }
    h.run("sketch.finish", &json!({}))?;
    hide_sketches(h, &[sketch, route_sketch])?;
    let mut args = json!({"sketch": sketch, "profiles": [{"point": [(r_in + r_out) / 2.0, 0.0]}], "exact_regions": true, "name": name, "body_name": name});
    if let (Some(a), Some(p)) = (args.as_object_mut(), path.sweep_args().as_object()) {
        a.extend(p.clone());
    }
    let r = h.run("solid.sweep", &args)?;
    let made = strings(&r, "created_bodies");
    let feature = get_u64(&r, "feature", "solid.sweep")?;
    let looks: BTreeMap<String, Look> = made
        .iter()
        .map(|b| (b.clone(), plastic_look(hex)))
        .collect();
    assign_looks(h, &looks)?;
    h.run(
        "timeline.group",
        &json!({"name": name, "features": [route_sketch, sketch, feature]}),
    )?;
    Ok(made)
}

/// Draw an inserted cable's route to be edited by hand: a fixed straight lead out of each end
/// (holding its strips), and between them one smooth control-point spline whose two points at
/// each end are fixed too (so it leaves the leads in line) and whose other points are free to
/// drag. The spline's control points follow the planned route: its straight runs (with points
/// along them to drag) and each bend (its tangent corners and middle). `leads`: the straight
/// length each end needs at least; `spacing`: the most between two draggable points.
pub fn draw_route(
    h: &mut dyn Host,
    name: &str,
    plan: &crate::route::Plan,
    leads: [f64; 2],
    explicit: [bool; 2],
    spacing: f64,
    bend: f64,
    swept_r: f64,
) -> Result<(u64, Vec<PathPick>, Vec<(V3, V3)>)> {
    use crate::geom::lerp;
    use crate::path::CurveRef;
    use crate::route::Piece;
    let mut pieces = plan.pieces.clone();
    if pieces.is_empty() {
        return Err(Error::invalid("ends", "the route has no length"));
    }
    // The leads: cut from the first and last straight pieces (a straight route: from its ends).
    let mut lead_a = None;
    let mut lead_b = None;
    let single = pieces.len() == 1;
    // (A straight route: each lead at most 30% of it; else 60% of its end piece.)
    let share = if single { 0.3 } else { 0.6 };
    // A lead set by hand: as set, leaving a little of the straight for the curve to start on.
    // An automatic one: its share of the straight, but never shorter than it needs to be to hold
    // the strips (`leads` is the strip + 1 mm), so the strip cuts sit on the straight lead: a cut
    // on the spline is placed only roughly, and costs a temporary plane and measuring the pieces.
    let cap = |len: f64, full: f64, i: usize| {
        let room = (len - (0.2 * bend).min(0.3 * len)).max(0.5);
        if explicit[i] {
            room
        } else {
            (share * full).max(leads[i].min(room))
        }
    };
    if let Some(Piece::Line { a, b }) = pieces.first().copied() {
        let len = dist(a, b);
        // (Never past the piece's own far end: that would fold the route back on itself.)
        let l = leads[0].max(0.5).min(cap(len, len, 0)).min(0.9 * len);
        let m = lerp(a, b, l / len);
        lead_a = Some((a, m));
        pieces[0] = Piece::Line { a: m, b };
    }
    if let Some(Piece::Line { a, b }) = pieces.last().copied() {
        let len = dist(a, b);
        let full = if single { plan.length } else { len };
        let l = leads[1].max(0.5).min(cap(len, full, 1)).min(0.9 * len);
        let m = lerp(b, a, l / len);
        lead_b = Some((m, b));
        let k = pieces.len() - 1;
        pieces[k] = Piece::Line { a, b: m };
    }
    let q = spline_points(&pieces, bend, spacing);
    // The spline cuts each corner with its control points: where straights between bends are
    // short it turns tighter than the planned arcs, and a sweep round a curve not much wider than
    // itself is refused (a 1.17 mm jacket round 1.48 mm was; round 1.98 mm it wasn't). Then the
    // route is drawn as planned: lines and arcs.
    let exact = spline_tightest(&q) < 1.5 * swept_r;
    let made = h.run("sketch.create", &json!({"plane": "XY", "name": name}))?;
    let sketch = get_u64(&made, "sketch", "sketch.create")?;
    NEW_ROUTES.with(|r| r.borrow_mut().push(name.to_string()));
    h.run(
        "sketch.options",
        &json!({"sketch": sketch, "sketch_3d": true}),
    )?;
    let first_curve = |r: &Value, cmd: &str| -> Result<String> {
        r.get("curves")
            .and_then(Value::as_array)
            .and_then(|c| c.first())
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| Error::reply(cmd, "no curve id"))
    };
    let mut picks = Vec::new();
    let mut hold: Vec<String> = Vec::new();
    let mut fixed = Vec::new();
    if let Some((a, b)) = lead_a {
        let id = first_curve(
            &h.run("sketch.line3d", &json!({"points": [a, b]}))?,
            "sketch.line3d",
        )?;
        hold.extend([format!("{id}.start"), format!("{id}.end")]);
        picks.push(PathPick::Curve(CurveRef { sketch, curve: id }));
        fixed.push((a, b));
    }
    if exact {
        for p in &pieces {
            let id = match p {
                Piece::Line { a, b } => first_curve(
                    &h.run("sketch.line3d", &json!({"points": [a, b]}))?,
                    "sketch.line3d",
                )?,
                Piece::Arc { start, end, .. } => first_curve(
                    &h.run(
                        "sketch.arc3d",
                        &json!({"start": start, "through": p.at(0.5).0, "end": end}),
                    )?,
                    "sketch.arc3d",
                )?,
            };
            picks.push(PathPick::Curve(CurveRef { sketch, curve: id }));
        }
    } else {
        let spline = first_curve(
            &h.run("sketch.spline3d.control_point", &json!({"points": q}))?,
            "sketch.spline3d.control_point",
        )?;
        let n = q.len();
        for i in [0, 1, n - 2, n - 1] {
            hold.push(format!("{spline}.{i}"));
        }
        picks.push(PathPick::Curve(CurveRef {
            sketch,
            curve: spline,
        }));
    }
    if let Some((a, b)) = lead_b {
        let id = first_curve(
            &h.run("sketch.line3d", &json!({"points": [a, b]}))?,
            "sketch.line3d",
        )?;
        hold.extend([format!("{id}.start"), format!("{id}.end")]);
        picks.push(PathPick::Curve(CurveRef { sketch, curve: id }));
        fixed.push((a, b));
    }
    hold.dedup();
    h.run(
        "sketch.constraint.fix",
        &json!({"sketch": sketch, "entities": hold, "fixed": true}),
    )?;
    h.run("sketch.finish", &json!({}))?;
    Ok((sketch, picks, fixed))
}

/// A route's curves as drawn now (its route sketch read back), to draw again elsewhere in the
/// timeline: lines, arcs (start, a point on it, end), control point splines.
#[derive(Debug, Clone)]
pub enum DrawnCurve {
    Line(V3, V3),
    Arc(V3, V3, V3),
    Spline(Vec<V3>),
}

pub fn read_route(h: &mut dyn Host, picks: &[PathPick]) -> Result<Vec<DrawnCurve>> {
    let ids: BTreeSet<u64> = picks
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
    let mut out = Vec::new();
    for p in picks {
        let PathPick::Curve(r) = p else {
            return Err(Error::unsupported(
                "a route along model edges can't be drawn again",
            ));
        };
        let Some(w) = sketches
            .get(&r.sketch)
            .and_then(|sk| crate::path::find(sk, "wires", &r.curve))
        else {
            continue;
        };
        let (Some(a), Some(b)) = (
            crate::path::v3(w.get("start")),
            crate::path::v3(w.get("end")),
        ) else {
            continue;
        };
        if let Some(ctrl) = w.get("control").filter(|x| !x.is_null()) {
            let pts: Vec<V3> = ctrl
                .get("points")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|x| crate::path::v3(Some(x)))
                .collect();
            out.push(DrawnCurve::Spline(pts));
        } else if let Some(arc) = w.get("arc").filter(|x| !x.is_null()) {
            let c = crate::path::v3(arc.get("center")).unwrap_or(a);
            let r = arc
                .get("radius")
                .and_then(Value::as_f64)
                .unwrap_or(dist(a, c));
            let sweep = arc
                .get("sweep_deg")
                .and_then(Value::as_f64)
                .unwrap_or(90.0)
                .abs();
            let chord_mid = crate::geom::lerp(a, b, 0.5);
            let dir = crate::geom::unit(sub(chord_mid, c)).unwrap_or([1.0, 0.0, 0.0]);
            let dir = if sweep > 180.0 {
                crate::geom::scale(dir, -1.0)
            } else {
                dir
            };
            out.push(DrawnCurve::Arc(
                a,
                crate::geom::add(c, crate::geom::scale(dir, r)),
                b,
            ));
        } else {
            out.push(DrawnCurve::Line(a, b));
        }
    }
    Ok(out)
}

/// Draw `curves` again in a new 3D sketch named `name`, its straight leads in `fixed` held where
/// they are: (sketch, its curves in order).
pub fn redraw_route(
    h: &mut dyn Host,
    name: &str,
    curves: &[DrawnCurve],
    fixed: &[(V3, V3)],
) -> Result<(u64, Vec<PathPick>)> {
    use crate::path::CurveRef;
    let made = h.run("sketch.create", &json!({"plane": "XY", "name": name}))?;
    let sketch = get_u64(&made, "sketch", "sketch.create")?;
    NEW_ROUTES.with(|r| r.borrow_mut().push(name.to_string()));
    h.run(
        "sketch.options",
        &json!({"sketch": sketch, "sketch_3d": true}),
    )?;
    let first = |r: &Value, cmd: &str| -> Result<String> {
        r.get("curves")
            .and_then(Value::as_array)
            .and_then(|c| c.first())
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| Error::reply(cmd, "no curve id"))
    };
    let mut picks = Vec::new();
    let mut hold = Vec::new();
    for c in curves {
        let id = match c {
            DrawnCurve::Line(a, b) => {
                let id = first(
                    &h.run("sketch.line3d", &json!({"points": [a, b]}))?,
                    "sketch.line3d",
                )?;
                if fixed.iter().any(|(p, q)| {
                    (dist(*p, *a) < 1e-6 && dist(*q, *b) < 1e-6)
                        || (dist(*p, *b) < 1e-6 && dist(*q, *a) < 1e-6)
                }) {
                    hold.extend([format!("{id}.start"), format!("{id}.end")]);
                }
                id
            }
            DrawnCurve::Arc(a, m, b) if three_in_a_line(*a, *m, *b) => first(
                &h.run("sketch.line3d", &json!({"points": [a, b]}))?,
                "sketch.line3d",
            )?,
            DrawnCurve::Arc(a, m, b) => first(
                &h.run("sketch.arc3d", &json!({"start": a, "through": m, "end": b}))?,
                "sketch.arc3d",
            )?,
            DrawnCurve::Spline(pts) => {
                let id = first(
                    &h.run("sketch.spline3d.control_point", &json!({"points": pts}))?,
                    "sketch.spline3d.control_point",
                )?;
                let n = pts.len();
                if n >= 4 {
                    for i in [0, 1, n - 2, n - 1] {
                        hold.push(format!("{id}.{i}"));
                    }
                }
                id
            }
        };
        picks.push(PathPick::Curve(CurveRef { sketch, curve: id }));
    }
    hold.dedup();
    if !hold.is_empty() {
        h.run(
            "sketch.constraint.fix",
            &json!({"sketch": sketch, "entities": hold, "fixed": true}),
        )?;
    }
    h.run("sketch.finish", &json!({}))?;
    Ok((sketch, picks))
}

/// The control points of a route's draggable spline over `pieces` (between its leads): points on
/// the planned route, round each bend at most 0.4 x the bend radius apart, and along each
/// straight run closer together near its ends (where bends are), half as far again each step,
/// up to `spacing` apart. SolidCraft's sweep refuses a path whose control net turns sharply
/// over a short stretch ("control net doubles back on itself"); points like these turn a little
/// at each and the curve keeps the bend's radius within a few percent, and points in line add
/// no bend, so the straight runs need few (a lighter curve sweeps much faster). The second and
/// second-last points sit on the end tangents, so the curve leaves the leads in line.
/// The tightest radius of SolidCraft's control point spline (clamped uniform cubic) over `q`:
/// from the circle through each three points along it, finely sampled.
pub fn spline_tightest(q: &[V3]) -> f64 {
    let pts = crate::path::bspline_points(q, 3, 40);
    let mut best = f64::INFINITY;
    for w in pts.windows(3) {
        let (a, b, c) = (w[0], w[1], w[2]);
        let (ab, bc, ca) = (dist(a, b), dist(b, c), dist(c, a));
        let cross = crate::geom::cross(crate::geom::sub(b, a), crate::geom::sub(c, a));
        let area2 = crate::geom::dot(cross, cross).sqrt();
        if area2 > 1e-9 && ab > 1e-6 && bc > 1e-6 {
            best = best.min(ab * bc * ca / (2.0 * area2));
        }
    }
    best
}

pub fn spline_points(pieces: &[crate::route::Piece], bend: f64, spacing: f64) -> Vec<V3> {
    use crate::geom::{add, scale};
    use crate::route::Piece;
    let _ = spacing;
    // Four control points a bend: two by its corner (where its straights would meet), and one on
    // each straight two bend radii from it (which keeps the curve's tightest radius at about the
    // bend radius), or half the straight where it's shorter. Straights carry no points between:
    // to move a bend, drag the two points by its corner.
    let mut q: Vec<V3> = vec![pieces[0].start()];
    let lens: Vec<f64> = pieces
        .iter()
        .map(|p| {
            if let Piece::Line { a, b } = p {
                dist(*a, *b)
            } else {
                0.0
            }
        })
        .collect();
    for (k, piece) in pieces.iter().enumerate() {
        let Piece::Arc {
            start,
            end,
            radius,
            angle,
            ..
        } = *piece
        else {
            continue;
        };
        let (_, d1) = piece.at(0.0);
        let (_, d2) = piece.at(1.0);
        let t = radius * (angle / 2.0).tan().min(20.0);
        let corner = add(start, scale(d1, t));
        let before = if k > 0 { lens[k - 1] } else { 0.0 };
        let after = lens.get(k + 1).copied().unwrap_or(0.0);
        let want = 2.0 * bend.max(radius) * (angle / std::f64::consts::FRAC_PI_2).min(1.0);
        let leg_in = want.min(t + before / 2.0).max(t);
        let leg_out = want.min(t + after / 2.0).max(t);
        // The corner cut by two points (two half turns, not one square one: an offset of the
        // net by a conductor off the center line would double back at a square corner, which
        // SolidCraft's sweep refuses).
        let k = 0.4 * leg_in.min(leg_out);
        q.push(add(corner, scale(d1, -leg_in)));
        q.push(add(corner, scale(d1, -k)));
        q.push(add(corner, scale(d2, k)));
        q.push(add(corner, scale(d2, leg_out)));
        let _ = end;
    }
    q.push(pieces.last().expect("a piece").end());
    q.dedup_by(|x, y| dist(*x, *y) < 1e-6);
    // At least 5, so the two points by each lead and one between can be told apart.
    while q.len() < 5 {
        let (k, _) = q
            .windows(2)
            .enumerate()
            .map(|(k, w)| (k, dist(w[0], w[1])))
            .fold((0, 0.0), |m, x| if x.1 > m.1 { x } else { m });
        let mid = crate::geom::lerp(q[k], q[k + 1], 0.5);
        q.insert(k + 1, mid);
    }
    // The curve leaves its ends along them.
    let n = q.len() - 1;
    let (p0, t0) = pieces[0].at(0.0);
    let last = pieces.last().expect("a piece");
    let (p1, t1) = last.at(1.0);
    let d0 = dist(q[0], q[1]).min(bend).max(1e-3);
    let d1 = dist(q[n - 1], q[n]).min(bend).max(1e-3);
    q.insert(1, add(p0, scale(t0, d0)));
    let n = q.len() - 1;
    q.insert(n, add(p1, scale(t1, -d1)));
    // No two control points (nearly) on one another: a very short straight at an end (a route
    // arriving right at its face) left a pair a hair apart, and the net doubled back there.
    let tol = (0.05 * bend).max(0.05);
    let last = *q.last().expect("points");
    let mut out: Vec<V3> = Vec::with_capacity(q.len());
    for p in q.into_iter() {
        if out.last().is_none_or(|l| dist(*l, p) >= tol) {
            out.push(p);
        }
    }
    if dist(*out.last().expect("points"), last) > 1e-9 {
        if out.len() > 1 && dist(out[out.len() - 1], last) < tol {
            out.pop();
        }
        out.push(last);
    }
    while out.len() < 4 {
        let k = out.len() - 2;
        let mid = crate::geom::lerp(out[k], out[k + 1], 0.5);
        out.insert(k + 1, mid);
    }
    out
}

/// Whether a path piece is one of the fixed leads (its two ends, either way round).
pub fn on_fixed(seg: &crate::path::Segment, fixed: &[(V3, V3)]) -> bool {
    seg.radius.is_none()
        && seg.dir_start.is_some()
        && fixed.iter().any(|(a, b)| {
            (dist(*a, seg.start) < 1e-6 && dist(*b, seg.end) < 1e-6)
                || (dist(*a, seg.end) < 1e-6 && dist(*b, seg.start) < 1e-6)
        })
}

/// Hide sketches the cable is built from (profiles), so only its route shows.
pub(crate) fn hide_sketches(h: &mut dyn Host, ids: &[u64]) -> Result<()> {
    if !ids.is_empty() {
        h.run(
            "browser.visibility",
            &json!({"visible": false, "items": ids}),
        )?;
    }
    Ok(())
}

thread_local! {
    /// The route sketches drawn this run: hidden after it (see [`hide_generated`]).
    pub static NEW_ROUTES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Hide every sketch and construction plane the plugin made that is showing (a cable's route,
/// profile and cut planes, a dress's rails and profiles): what it builds with, not what it
/// builds. (Hidden as they're made too; this catches any left showing at the end of a run.)
pub(crate) fn hide_generated(h: &mut dyn Host) -> Result<()> {
    // Its routes too: with many wires, routes drawn over every one fill the view when zoomed out.
    // (Show one from the browser to drag it; one shown stays shown, only new ones are hidden.)
    let routes: Vec<String> = NEW_ROUTES.with(|r| std::mem::take(&mut *r.borrow_mut()));
    if !routes.is_empty() {
        // (Only those still there: a route drawn and replaced in the same run is gone.)
        let r = h.run("component.list", &json!({}))?;
        let live: BTreeSet<String> = r
            .get("components")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .flat_map(|c| {
                c.get("sketches")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
            })
            .filter_map(|n| n.as_str().map(String::from))
            .collect();
        let items: BTreeSet<String> = routes.into_iter().filter(|s| live.contains(s)).collect();
        if !items.is_empty() {
            h.run(
                "browser.visibility",
                &json!({"visible": false, "items": items}),
            )?;
        }
    }
    // (By folder: each cable's (and dress's) component's Sketches and Construction folders.
    // SolidCraft keeps a run's hidden folders, but not its hidden sketches and planes, when it
    // takes the run's result: SolidCraft 0.53 `Session::accept_computed`.)
    let r = h.run("component.list", &json!({"compact": true}))?;
    let mut folders: Vec<String> = Vec::new();
    for c in r
        .get("components")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let name = c.get("name").and_then(Value::as_str).unwrap_or("");
        if !(name.starts_with("Cable ") || name.contains(" over Cable ")) {
            continue;
        }
        for o in c
            .get("occurrences")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if o.get("parent").and_then(Value::as_u64) == Some(0)
                && let Some(id) = o.get("id").and_then(Value::as_u64)
            {
                folders.push(format!("o:{id}/sketches"));
                folders.push(format!("o:{id}/construction"));
            }
        }
    }
    if !folders.is_empty() {
        h.run(
            "browser.visibility",
            &json!({"visible": false, "tree_folders": folders}),
        )?;
    }
    Ok(())
}

// ---- Components ----------------------------------------------------------------------------

/// The component a cable is being built in, and the one that was active before, to go back to.
pub struct Place {
    pub component: u64,
    before: (u64, Vec<u64>),
}

/// The active component and its placement path, and every component's id.
/// The active component and its placement path; every component's id; every component's name.
type Components = ((u64, Vec<u64>), BTreeSet<u64>, BTreeSet<String>);

fn components(h: &mut dyn Host) -> Result<Components> {
    let r = h.run("component.list", &json!({"compact": true}))?;
    let active = r.get("active").and_then(Value::as_u64).unwrap_or(0);
    let path: Vec<u64> = r
        .get("active_path")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default();
    let mut ids = BTreeSet::from([0]);
    let mut names = BTreeSet::new();
    fn walk(v: &Value, ids: &mut BTreeSet<u64>, names: &mut BTreeSet<String>) {
        match v {
            Value::Object(m) => {
                if let (Some(id), Some(name)) = (
                    m.get("id").and_then(Value::as_u64),
                    m.get("name").and_then(Value::as_str),
                ) {
                    ids.insert(id);
                    names.insert(name.to_string());
                }
                m.values().for_each(|x| walk(x, ids, names));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, ids, names)),
            _ => {}
        }
    }
    walk(
        r.get("components").unwrap_or(&Value::Null),
        &mut ids,
        &mut names,
    );
    Ok(((active, path), ids, names))
}

impl Place {
    /// A new grounded component named `name` (or `name (2)`… when taken), made active.
    pub fn enter_new(h: &mut dyn Host, name: &str) -> Result<Place> {
        let (before, _, names) = components(h)?;
        let name = if names.contains(name) {
            (2..10_000)
                .map(|k| format!("{name} ({k})"))
                .find(|n| !names.contains(n))
                .unwrap_or_default()
        } else {
            name.to_string()
        };
        // (At the top of the design, whatever component is active: every cable at one level.)
        let r = h.run(
            "component.create",
            &json!({"name": name, "activate": true, "grounded": true, "parent": 0}),
        )?;
        let component = get_u64(&r, "component", "component.create")?;
        Ok(Place { component, before })
    }

    /// The cable's own component made active, when it still exists.
    pub fn enter(h: &mut dyn Host, component: Option<u64>) -> Result<Option<Place>> {
        let Some(c) = component else { return Ok(None) };
        let (before, ids, _) = components(h)?;
        if !ids.contains(&c) || before.0 == c {
            return Ok(None);
        }
        h.run("component.activate", &json!({"component": c}))?;
        Ok(Some(Place {
            component: c,
            before,
        }))
    }

    /// Back to the component that was active before.
    pub fn leave(self, h: &mut dyn Host) -> Result<()> {
        let (active, path) = self.before;
        match path.last() {
            Some(occ) => h.run(
                "component.activate",
                &json!({"component": active, "occurrence": occ, "path": path}),
            )?,
            None => h.run("component.activate", &json!({"component": active}))?,
        };
        Ok(())
    }
}

// ---- Route Cable ---------------------------------------------------------------------------

/// What one cable build did.
pub struct Built {
    pub record: CableRecord,
    pub summary: Value,
}

/// Picks from a selection field, as path pieces (sketch curves or model edges).
pub fn path_picks(p: &Value, field: &str) -> Result<Vec<PathPick>> {
    let picks = p
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| Error::invalid(field, "pick the curves or edges the cable follows"))?;
    picks
        .iter()
        .map(|v| PathPick::from_pick(v, field))
        .collect()
}

/// How to read the picks into a path: follow connected curves on past them, and run it the
/// other way round.
#[derive(Debug, Clone, Copy, Default)]
pub struct PathOptions {
    pub follow: bool,
    pub reverse: bool,
    /// Build the cable in a component of its own, named after it.
    pub component: bool,
}

impl PathOptions {
    pub fn from_params(p: &Value) -> Result<Self> {
        let flag = |k: &str, d: bool| match p.get(k) {
            None | Some(Value::Null) => Ok(d),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(Error::invalid(k, "must be true or false")),
        };
        Ok(PathOptions {
            follow: flag("follow", true)?,
            reverse: flag("reverse", false)?,
            component: flag("component", true)?,
        })
    }
}

/// The `route` entry.
pub fn route(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let spec = CableSpec::from_params(p)?;
    let picks = path_picks(p, "path")?;
    let options = PathOptions::from_params(p)?;
    let mut doc = Document::load(h)?;
    refuse_own_route(&doc, &picks)?;
    // Check the path, its bends and the strip lengths before anything is made, then name the
    // cable and give it its component.
    check_route(h, &spec, &picks, options)?;
    let tag = unique_tag(h, &spec.name, &doc)?;
    let place = if options.component {
        Some(Place::enter_new(h, &tag)?)
    } else {
        None
    };
    let mut built = build(h, &spec, &picks, options, &mut doc, Some(tag), &[], &[])?;
    if let Some(place) = place {
        built.record.component = Some(place.component);
        place.leave(h)?;
    }
    doc.upsert(built.record);
    doc.save(h)?;
    Ok(built.summary)
}

/// A cable's own route sketch follows its edits by itself: a new cable along it would be a
/// second cable on the same route.
pub fn refuse_own_route(doc: &Document, picks: &[PathPick]) -> Result<()> {
    for p in picks {
        if let PathPick::Curve(c) = p
            && let Some(rec) = doc.cables.iter().find(|r| {
                r.kind == "insert"
                    && r.path
                        .iter()
                        .any(|x| matches!(x, PathPick::Curve(y) if y.sketch == c.sketch))
            })
        {
            return Err(Error::invalid(
                "path",
                format!(
                    "that's {}'s own route: the cable follows it as you edit it (open it in the Cables panel or the Cable dialog to change it)",
                    rec.tag
                ),
            ));
        }
    }
    Ok(())
}

/// What `build` checks before it makes anything, for callers that make something first.
pub fn check_route(
    h: &mut dyn Host,
    spec: &CableSpec,
    picks: &[PathPick],
    options: PathOptions,
) -> Result<()> {
    let path = Path::resolve(h, picks, options.follow)?;
    path.check_bends(Section::new(spec).outside())?;
    if !spec.strip.is_none() {
        if path.is_closed() {
            return Err(Error::invalid(
                "strip_a_jacket",
                "a closed path has no ends to strip",
            ));
        }
        spec.strip.check(path.length(), spec.jacket, "strip_")?;
    }
    Ok(())
}

/// Build one cable along the picked curves or edges. `tag` names it; `None` picks the next free
/// one.
pub fn build(
    h: &mut dyn Host,
    spec: &CableSpec,
    picks: &[PathPick],
    options: PathOptions,
    doc: &mut Document,
    tag: Option<String>,
    lead_features: &[u64],
    fixed: &[(V3, V3)],
) -> Result<Built> {
    // Everything checkable first: the path, its bends, the strip lengths, the name.
    let mut path = Path::resolve(h, picks, options.follow)?;
    if options.reverse {
        path.reverse();
    }
    let section = Section::new(spec);
    path.check_bends(section.outside())?;
    let est = path.length();
    if !spec.strip.is_none() {
        if path.is_closed() {
            return Err(Error::invalid(
                "strip_a_jacket",
                "a closed path has no ends to strip",
            ));
        }
        spec.strip.check(est, spec.jacket, "strip_")?;
    }
    let tag = match tag {
        Some(t) => t,
        None => unique_tag(h, &spec.name, doc)?,
    };
    let mut notes: Vec<String> = Vec::new();
    if path.followed > 0 {
        notes.push(format!("followed {} connected curve(s) past the ones picked (turn off Follow connected curves to stop at the picks)", path.followed));
    }
    let corners = path.corners();
    if !corners.is_empty() {
        let worst = corners.iter().map(|c| c.1).fold(0.0, f64::max);
        notes.push(format!(
            "{} sharp corner(s) in the path (up to {worst:.0} deg) are mitred, not bent: fillet them in the sketch (radius {:.0} mm or more) for a real bend",
            corners.len(),
            (4.0 * section.outside()).max(section.outside())
        ));
    }
    let mut features: Vec<u64> = lead_features.to_vec();

    // Twist: one turn per lay length, within the sweep's limit.
    let (mut turns, mut limited) = (0.0, false);
    if spec.twist {
        turns = est / spec.lay_length;
        if turns > MAX_TWIST_TURNS {
            turns = MAX_TWIST_TURNS;
            limited = true;
            notes.push(format!(
                "twist limited to {MAX_TWIST_TURNS} turns over the cable's {est:.0} mm (SolidCraft's sweep limit): one turn every {:.0} mm instead of {:.0} mm",
                est / MAX_TWIST_TURNS,
                spec.lay_length
            ));
        }
    }
    if path.has_estimates() && spec.twist {
        notes
            .push("the path has splines: their length, and so the lay length, is estimated".into());
    }

    // The profile: a sketch on a plane square to the path at end A. The plane follows the
    // route (construct.plane.along_path), so dragging the route sketch rebuilds the cable; it is
    // hidden, as are the cut planes.
    h.progress(0.05, "Profile");
    let (first, t0) = path.start_ref();
    let held = path.segments.first().is_some_and(|s| on_fixed(s, fixed)) && !path.is_closed();
    // Named after the cable, so the browser shows what it is (not "Sketch1").
    let taken: BTreeSet<String> = timeline(h)?.into_values().collect();
    let free = |name: String| -> String {
        if !taken.contains(&name) {
            return name;
        }
        (2..10_000)
            .map(|k| format!("{name} ({k})"))
            .find(|n| !taken.contains(n))
            .unwrap_or(name)
    };
    let profile_name = free(format!("{tag} profile"));
    let sk = if held {
        // On a fixed lead: the profile's plane is fixed too, so no plane to follow it.
        let dir = path.segments[0].entry_dir().unwrap_or([1.0, 0.0, 0.0]);
        let f = square_frame(path.start(), dir);
        h.run("sketch.create", &json!({"plane": {"origin": f.origin, "x_dir": f.x, "y_dir": f.y}, "name": profile_name}))?
    } else {
        let pname = free(format!("{tag} profile plane"));
        let plane_id = following_plane(h, &first, t0, &pname)?;
        features.push(plane_id);
        h.run(
            "sketch.create",
            &json!({"plane": plane_id, "name": profile_name}),
        )?
    };
    let sketch = get_u64(&sk, "sketch", "sketch.create")?;
    features.push(sketch);
    let info = h.run("sketch.inspect", &json!({"sketch": sketch}))?;
    let frame = info
        .get("world_plane")
        .and_then(frame_of)
        .ok_or_else(|| Error::reply("sketch.inspect", "no world_plane in the reply"))?;
    // The plane sits on the path at end A; if it doesn't, the piece runs the other way in
    // SolidCraft than its ends say: stop (everything is undone).
    let off = dist(frame.origin, path.start());
    if !path.is_closed() && off > 0.01 + 1e-4 * est {
        return Err(Error::unsupported(format!(
            "the profile plane on {} landed {off:.3} mm from end A: SolidCraft runs that piece the other way. Pick another piece first, or report this",
            first.name()
        )));
    }
    let at = if path.is_closed() {
        [0.0, 0.0]
    } else {
        frame.local(path.start())
    };
    let sec = section.place(spec.roll_deg.to_radians(), at);
    draw_section(h, &sec)?;
    h.run("sketch.finish", &json!({}))?;
    hide_sketches(h, &[sketch])?;

    // Sweep each layer into bodies of its own.
    let colors = spec.insulation();
    let twist = (turns > 0.0).then(|| format!("{:.6} deg", 360.0 * turns));
    let path_args = path.sweep_args();
    // `names`: one per picked region, in order (None: SolidCraft names them after `name`).
    let sweep = |h: &mut dyn Host,
                 picks: &[[f64; 2]],
                 name: &str,
                 names: Option<&[String]>,
                 twisted: bool|
     -> Result<(u64, Vec<String>)> {
        let mut args = json!({
            "sketch": sketch,
            "profiles": picks.iter().map(|p| json!({"point": p})).collect::<Vec<_>>(),
            "exact_regions": true,
            "name": name,
        });
        match names {
            Some(n) => args["body_names"] = json!(n),
            None => args["body_name"] = json!(name),
        }
        if let (Some(a), Some(p)) = (args.as_object_mut(), path_args.as_object()) {
            a.extend(p.clone());
        }
        if twisted && let Some(t) = &twist {
            args["twist"] = json!(t);
        }
        let r = h.run("solid.sweep", &args)?;
        let made = strings(&r, "created_bodies");
        if made.is_empty() {
            return Err(Error::reply(
                "solid.sweep",
                format!("{name}: the sweep made no body"),
            ));
        }
        Ok((get_u64(&r, "feature", "solid.sweep")?, made))
    };
    // A point just inside the start of the region picked at `pick`: what its body holds.
    let along = {
        let n = frame.normal();
        let ahead = sub(
            path.point_near(End::A, path.length().min(1.0) / 2.0),
            path.start(),
        );
        if dot(n, ahead) >= 0.0 {
            n
        } else {
            crate::geom::scale(n, -1.0)
        }
    };
    let inside_at =
        |pick: [f64; 2]| crate::geom::add(frame.world(pick), crate::geom::scale(along, 0.02));
    // One sweep for a whole layer (every conductor's copper, every insulation), its bodies named
    // in the order of their regions. Checked: the first and last body must hold their own
    // region's start; if SolidCraft named them in another order, the layer is swept again one
    // region at a time.
    let layer = |h: &mut dyn Host,
                 picks: &[[f64; 2]],
                 names: &[String],
                 label: &str,
                 features: &mut Vec<u64>|
     -> Result<Vec<String>> {
        let (f, made) = sweep(h, picks, label, Some(names), true)?;
        let mut ok = made.len() == names.len() && made.iter().all(|m| names.contains(m));
        if ok {
            for k in [0, names.len() - 1] {
                let r = h.run(
                    "inspect.classify_points",
                    &json!({"body": names[k], "points": [inside_at(picks[k])]}),
                )?;
                ok &= r.pointer("/results/0/class").and_then(Value::as_str) == Some("inside");
            }
        }
        if ok {
            features.push(f);
            return Ok(names.to_vec());
        }
        h.run("timeline.delete", &json!({"feature": f}))?;
        let mut out = Vec::new();
        for (pick, name) in picks.iter().zip(names) {
            let (f, made) = sweep(h, std::slice::from_ref(pick), name, None, true)?;
            features.push(f);
            out.extend(made);
        }
        Ok(out)
    };
    let mut bodies = Bodies::default();
    let mut looks = BTreeMap::new();
    let n = sec.centers.len();
    // Copper: every conductor (each strand) in one sweep.
    h.progress(0.1, "Conductors");
    let mut picks = Vec::new();
    let mut names = Vec::new();
    let mut owner = Vec::new();
    for i in 0..n {
        let base = format!("{tag} conductor {}", i + 1);
        for (j, pk) in sec.conductor_picks(i).into_iter().enumerate() {
            picks.push(pk);
            names.push(if j == 0 {
                base.clone()
            } else {
                format!("{base} ({})", j + 1)
            });
            owner.push(i);
        }
    }
    let made = layer(
        h,
        &picks,
        &names,
        &format!("{tag} conductors"),
        &mut features,
    )?;
    bodies.conductors = vec![Vec::new(); n];
    for (b, i) in made.iter().zip(&owner) {
        looks.insert(b.clone(), copper_look());
        bodies.conductors[*i].push(b.clone());
    }
    // Insulation: every conductor's in one sweep.
    h.progress(0.4, "Insulation");
    let picks: Vec<[f64; 2]> = (0..n).map(|i| sec.insulation_pick(i)).collect();
    let names: Vec<String> = colors
        .iter()
        .take(n)
        .enumerate()
        .map(|(i, c)| format!("{tag} insulation {} {}", i + 1, c.name))
        .collect();
    let made = layer(
        h,
        &picks,
        &names,
        &format!("{tag} insulation"),
        &mut features,
    )?;
    for (b, c) in made.iter().zip(colors.iter()) {
        looks.insert(b.clone(), plastic_look(c.hex));
    }
    bodies.insulation = made;
    if let Some(pick) = sec.jacket_pick() {
        h.progress(0.75, "Jacket");
        let jname = format!("{tag} jacket");
        let (f, made) = sweep(h, &[pick], &jname, None, false)?;
        features.push(f);
        let hex = spec
            .jacket_color
            .clone()
            .unwrap_or_else(|| spec.scheme.jacket(&spec.awg).hex.to_string());
        for b in &made {
            looks.insert(b.clone(), plastic_look(&hex));
        }
        if made.len() != 1 {
            return Err(Error::reply(
                "solid.sweep",
                format!("the jacket came out as {} bodies", made.len()),
            ));
        }
        bodies.jacket = made.into_iter().next();
    }

    // The real length, from the copper: the conductors sit evenly round the path, so together
    // they hold exactly their area times its length, bends and twist included.
    // (Lines, arcs and control point splines are known exactly: nothing to measure.)
    let copper: Vec<String> = bodies.conductors.iter().flatten().cloned().collect();
    let volume: Option<f64> = if path.has_estimates() {
        let m = measure(h, &copper)?;
        copper.iter().map(|b| m.get(b).and_then(|x| x.0)).sum()
    } else {
        None
    };
    let length = match volume {
        Some(v) if v > 0.0 => {
            let l = v / sec.copper_area();
            path.calibrate(l);
            l
        }
        _ => est,
    };

    h.progress(0.85, "Colors");
    let plastic: Vec<String> = bodies
        .jacket
        .iter()
        .cloned()
        .chain(bodies.insulation.iter().cloned())
        .collect();
    notes.extend(assign_materials(h, &copper, &plastic)?);
    assign_looks(h, &looks)?;

    let group = h.run(
        "timeline.group",
        &json!({"name": tag, "features": features}),
    )?;
    let group = group.get("group").and_then(Value::as_u64);

    let mut record = CableRecord {
        tag: tag.clone(),
        spec: spec.clone(),
        path: path.picks(),
        kind: "route".into(),
        fixed: fixed.to_vec(),
        ends: Vec::new(),
        waypoints: Vec::new(),
        insert_length: None,
        end_a: Some(path.start()),
        component: None,
        bodies,
        looks,
        group,
        features,
        outside: sec.outside(),
        length,
        strip: StripState::default(),
        corners: Vec::new(),
        corner_r: Vec::new(),
        bunched: false,
    };

    let mut stripped = Value::Null;
    if !spec.strip.is_none() {
        h.progress(0.9, "Strip");
        spec.strip.check(length, spec.jacket, "strip_")?;
        stripped = apply_strip(h, &mut record, &path, &spec.strip, &mut notes)?;
    }
    h.progress(1.0, "Done");

    let summary = json!({
        "cable": tag,
        "description": spec.describe(),
        "length_mm": round3(length),
        "outside_mm": round3(sec.outside()),
        "bodies": serde_json::to_value(&record.bodies).unwrap_or(Value::Null),
        "twist": if spec.twist { json!({"turns": round3(turns), "lay_mm": round3(if turns > 0.0 { length / turns } else { 0.0 }), "limited": limited}) } else { Value::Null },
        "strip": stripped,
        "notes": notes,
    });
    Ok(Built { record, summary })
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// Draw the section's circles (and a flat jacket's slot) into the open sketch.
fn draw_section(h: &mut dyn Host, sec: &Section) -> Result<()> {
    let circle = |h: &mut dyn Host, c: [f64; 2], r: f64| -> Result<()> {
        h.run("sketch.circle.center", &json!({"center": c, "radius": r}))?;
        Ok(())
    };
    for c in &sec.centers {
        circle(h, *c, sec.r_conductor)?;
        if let Some((r_s, offs)) = &sec.strands {
            for o in offs {
                circle(h, [c[0] + o[0], c[1] + o[1]], *r_s)?;
            }
        }
        circle(h, *c, sec.r_insulation)?;
    }
    match &sec.jacket {
        Some(Jacket::Ring { r_in, r_out }) => {
            let a = sec.axis();
            circle(h, a, *r_in)?;
            circle(h, a, *r_out)?;
        }
        Some(Jacket::Slot { p0, p1, half_width }) => {
            h.run(
                "sketch.slot.center_to_center",
                &json!({"p0": p0, "p1": p1, "width": 2.0 * half_width}),
            )?;
        }
        None => {}
    }
    Ok(())
}

// ---- Strip, Breakout, Colors -------------------------------------------------------------

/// The cable a body pick belongs to.
pub fn picked_cable(p: &Value, field: &str, doc: &Document) -> Result<CableRecord> {
    let pick = p
        .get(field)
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .ok_or_else(|| Error::invalid(field, "pick any body of the cable"))?;
    let body = pick
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::invalid(field, "pick a body of the cable"))?;
    doc.cables
        .iter()
        .find(|c| c.owns(body))
        .cloned()
        .ok_or_else(|| {
            Error::invalid(
                field,
                format!("`{body}` is not part of a cable made by CableCauldron in this design"),
            )
        })
}

/// The cable's main route as it is now, end A first, its length measured from the copper.
/// Every curve of the sketches a cable's route is drawn in, as they are now.
pub fn route_as_drawn(h: &mut dyn Host, path: &[PathPick]) -> Result<Vec<PathPick>> {
    let ids = route_sketches(path);
    let sketches = crate::path::inspect_sketches(h, ids.iter().copied())?;
    let mut out = Vec::new();
    for id in ids {
        let Some(sk) = sketches.get(&id) else {
            continue;
        };
        for w in sk
            .get("wires")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(curve) = w.get("id").and_then(Value::as_str) {
                out.push(PathPick::Curve(crate::path::CurveRef {
                    sketch: id,
                    curve: curve.to_string(),
                }));
            }
        }
    }
    if out.is_empty() {
        return Err(Error::invalid(
            "cable",
            "its route sketch has no curves left: plan the route again",
        ));
    }
    Ok(out)
}

/// A route as drawn, as a plan to draw it again (lines and arcs): its sharp corners where its
/// pieces meet (lines drawn in place of part of it, say) rounded at the cable's bend radius,
/// and the number of them. None when it has no sharp corners, unless `always` (new leads to
/// draw on it). Pieces whose ends were left up to 0.5 mm apart are joined too.
pub fn drawn_plan(
    h: &mut dyn Host,
    picks: &[PathPick],
    spec: &CableSpec,
    always: bool,
) -> Result<Option<(crate::route::Plan, usize)>> {
    use crate::path::{CORNER, JOINT_3D, find, segment, v3};
    let curves: Vec<&crate::path::CurveRef> = picks
        .iter()
        .filter_map(|p| {
            if let PathPick::Curve(c) = p {
                Some(c)
            } else {
                None
            }
        })
        .collect();
    if curves.len() < 2 && !always {
        return Ok(None);
    }
    let sketches = crate::path::inspect_sketches(h, curves.iter().map(|c| c.sketch))?;
    let segments = curves
        .iter()
        .map(|c| segment(&sketches[&c.sketch], c))
        .collect::<Result<Vec<_>>>()?;
    let path = match Path::chain(segments.clone(), JOINT_3D) {
        Ok(p) => p,
        Err(e) => Path::chain(segments, 0.5).map_err(|_| e)?,
    };
    // Each piece as points along the path, in order; a spline by its control points.
    let mut runs: Vec<Vec<V3>> = Vec::new();
    for s in &path.segments {
        let mut pts: Vec<V3> = match (&s.pick, s.radius) {
            (_, Some(r)) if s.dir_start.is_some() => {
                let n = ((s.length / r) / (std::f64::consts::PI / 16.0))
                    .ceil()
                    .max(2.0) as usize;
                (0..=n)
                    .filter_map(|k| s.at(k as f64 / n as f64).map(|x| x.0))
                    .collect()
            }
            (PathPick::Curve(c), None) => {
                let ctrl: Vec<V3> = find(&sketches[&c.sketch], "wires", &c.curve)
                    .and_then(|w| w.get("control"))
                    .and_then(|c| c.get("points"))
                    .and_then(Value::as_array)
                    .map(|p| p.iter().filter_map(|x| v3(Some(x))).collect())
                    .unwrap_or_default();
                if ctrl.len() >= 2 {
                    ctrl
                } else {
                    vec![s.start, s.end]
                }
            }
            _ => vec![s.start, s.end],
        };
        if s.reversed {
            pts.reverse();
        }
        // Its own ends exactly where the path has them.
        if let (Some(f), Some(l)) = (pts.first_mut(), Some(s.entry())) {
            *f = l;
        }
        if let Some(l) = pts.last_mut() {
            *l = s.exit();
        }
        runs.push(pts);
    }
    // The sharp corners: where one piece leaves in another direction than the next one enters.
    let leave = |r: &[V3]| {
        r.len()
            .checked_sub(2)
            .and_then(|i| crate::geom::unit(sub(r[i + 1], r[i])))
    };
    let enter = |r: &[V3]| {
        if r.len() >= 2 {
            crate::geom::unit(sub(r[1], r[0]))
        } else {
            None
        }
    };
    let corners = runs
        .windows(2)
        .filter(|w| match (leave(&w[0]), enter(&w[1])) {
            (Some(u), Some(v)) => crate::geom::dot(u, v).clamp(-1.0, 1.0).acos() > CORNER,
            _ => false,
        })
        .count();
    if corners == 0 && !always {
        return Ok(None);
    }
    let mut points: Vec<V3> = Vec::new();
    for r in runs {
        for p in r {
            if points.last().is_none_or(|l| dist(*l, p) > 1e-6) {
                points.push(p);
            }
        }
    }
    let section = Section::new(spec);
    let bends = spec.bends(&section);
    let plan = crate::route::fillet(&points, bends.radius);
    if plan.min_radius < bends.hard {
        return Err(Error::invalid(
            "path",
            format!(
                "a corner of the route as drawn can only be rounded to {:.2} mm, too tight for this {:.2} mm cable: give the lines either side of each corner more length (at least {:.0} mm), or round it in the sketch",
                plan.min_radius,
                section.outside(),
                bends.radius
            ),
        ));
    }
    Ok(Some((plan, corners)))
}

/// The sketches a cable's path is drawn in.
pub fn route_sketches(path: &[PathPick]) -> Vec<u64> {
    let mut out: Vec<u64> = Vec::new();
    for p in path {
        if let PathPick::Curve(c) = p
            && !out.contains(&c.sketch)
        {
            out.push(c.sketch);
        }
    }
    out
}

/// A cable's route as it is now. An inserted cable's is every curve of its route sketch (hand
/// edits can renumber them), so it is read afresh.
pub fn current_path(h: &mut dyn Host, rec: &mut CableRecord) -> Result<Path> {
    if rec.kind == "insert" {
        rec.path = route_as_drawn(h, &rec.path)?;
    }
    let mut path = Path::resolve(h, &rec.path, false)?;
    if let Some(a) = rec.end_a
        && dist(path.end(), a) < dist(path.start(), a)
    {
        path.reverse();
    }
    if path.is_closed() {
        return Err(Error::invalid(
            "cable",
            "this cable's route is closed: it has no ends to strip",
        ));
    }
    // Lines, arcs and control point splines are known exactly: no measuring (which is slow on
    // swept bodies). Only other curves are measured, by the copper's volume.
    if !path.has_estimates() {
        rec.length = path.length();
        return Ok(path);
    }
    let section = Section::new(&rec.spec);
    let copper: Vec<String> = rec.bodies.conductors.iter().flatten().cloned().collect();
    let m = measure(h, &copper)?;
    let volume: Option<f64> = copper.iter().map(|b| m.get(b).and_then(|x| x.0)).sum();
    if let Some(v) = volume.filter(|v| *v > 0.0) {
        let l = v / section.copper_area();
        path.calibrate(l);
        rec.length = l;
    }
    Ok(path)
}

/// The `strip` entry: new strip lengths for a cable's ends; breakouts stay where they go.
pub fn strip(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let lengths = Strip::from_params(p, "")?;
    let mut doc = Document::load(h)?;
    let mut rec = picked_cable(p, "cable", &doc)?;
    let state = StripState {
        lengths,
        breakouts: rec.strip.breakouts.clone(),
        styles: rec.strip.styles.clone(),
        solder: rec.strip.solder,
        in_place: rec.strip.in_place.clone(),
        ..Default::default()
    };
    retire(h, &mut doc, rec.clone(), &mut rec, state)
}

/// The `breakout` entry: at one end, each picked conductor leaves the jacket on a route of its
/// own to its terminal, and is stripped there.
pub fn breakout(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let mut doc = Document::load(h)?;
    let mut rec = picked_cable(p, "cable", &doc)?;
    let end = match p.get("end").and_then(Value::as_str).unwrap_or("b") {
        "a" => "a",
        "b" => "b",
        o => return Err(Error::invalid("end", format!("`{o}`: end a or b"))),
    };
    let n = rec.bodies.insulation.len();
    let mut targets: Vec<Option<Value>> = vec![None; n];
    for (i, slot) in targets.iter_mut().enumerate() {
        let key = format!("conductor_{}", i + 1);
        if let Some(v) = p
            .get(&key)
            .and_then(Value::as_array)
            .and_then(|a| a.first())
        {
            // Check now that it names a place, before anything changes.
            crate::entries::pick_end(h, v).map_err(|e| match e {
                Error::Invalid { reason, .. } => Error::invalid(&key, reason),
                other => other,
            })?;
            *slot = Some(v.clone());
        }
    }
    if let Some(k) = (n + 1..=10).find(|k| {
        p.get(format!("conductor_{k}"))
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
    }) {
        return Err(Error::invalid(
            &format!("conductor_{k}"),
            format!("this cable has {n} conductors"),
        ));
    }
    let mut lengths = rec.strip.lengths;
    let num = |k: &str, d: f64| -> Result<f64> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(d),
            Some(v) => v
                .as_f64()
                .filter(|x| (0.0..=100_000.0).contains(x))
                .ok_or_else(|| Error::invalid(k, "a length of 0 mm or more")),
        }
    };
    let (jacket, insulation) = if end == "a" {
        (lengths.a_jacket, lengths.a_insulation)
    } else {
        (lengths.b_jacket, lengths.b_insulation)
    };
    let jacket = num("jacket", if jacket > 0.0 { jacket } else { 30.0 })?;
    let insulation = num(
        "insulation",
        if insulation > 0.0 { insulation } else { 6.0 },
    )?;
    if targets.iter().any(Option::is_some) && rec.spec.jacket && jacket <= 0.0 {
        return Err(Error::invalid(
            "jacket",
            "the conductors leave the jacket where it is stripped back to: give it a length",
        ));
    }
    if end == "a" {
        (lengths.a_jacket, lengths.a_insulation) = (jacket, insulation);
    } else {
        (lengths.b_jacket, lengths.b_insulation) = (jacket, insulation);
    }
    let mut breakouts = rec.strip.breakouts.clone();
    let mut styles = rec.strip.styles.clone();
    styles.remove(end);
    if targets.iter().any(Option::is_some) {
        breakouts.insert(end.to_string(), targets);
    } else {
        breakouts.remove(end);
    }
    let state = StripState {
        lengths,
        breakouts,
        styles,
        solder: rec.strip.solder,
        in_place: rec.strip.in_place.clone(),
        ..Default::default()
    };
    retire(h, &mut doc, rec.clone(), &mut rec, state)
}

/// How one end of a cable ends, as a dialog gives it: `none` (plain, stripped by the lengths),
/// `free` (each picked conductor to its own terminal, stripped there by the insulation length),
/// `through` or `against` (each picked conductor terminated on its contact, soldered).
#[derive(Debug, Clone, PartialEq)]
pub struct EndSetup {
    pub style: String,
    /// Jacket stripped back (where conductors fan out from, when terminating; 0: enough to fan
    /// out), and bare copper.
    pub jacket: f64,
    pub insulation: f64,
    pub targets: Vec<Option<Value>>,
}

impl EndSetup {
    /// Read an end's fields (`{prefix}style`, `{prefix}jacket`, `{prefix}insulation`,
    /// `{prefix}conductor_1`…) for a cable of `n` conductors. Contacts are checked now, before
    /// anything changes. `stored`: the end's contacts as they are, kept when none are picked.
    pub fn from_params(
        h: &mut dyn Host,
        p: &Value,
        prefix: &str,
        n: usize,
        stored: Option<&Vec<Option<Value>>>,
    ) -> Result<EndSetup> {
        let key = |k: &str| format!("{prefix}{k}");
        // A new cable's dialog: "Terminate end A" on, then its style.
        let off = p.get(key("terminate")).and_then(Value::as_bool) == Some(false);
        let style = match p
            .get(key("style"))
            .and_then(Value::as_str)
            .unwrap_or("none")
        {
            _ if off => "none",
            "none" => "none",
            "free" | "route" => "route",
            "spade" => "spade",
            "solder" => "solder",
            "crimp" => "crimp",
            // Before 0.7: through the face (soldered as asked), against it.
            "through" => "through",
            "against" => "against",
            o => {
                return Err(Error::invalid(
                    &key("style"),
                    format!("`{o}`: spade, solder, crimp, free or none"),
                ));
            }
        }
        .to_string();
        let num = |k: &str| -> Result<f64> {
            let k = key(k);
            match p.get(&k) {
                None | Some(Value::Null) => Ok(0.0),
                Some(v) => v
                    .as_f64()
                    .filter(|x| (0.0..=100_000.0).contains(x))
                    .ok_or_else(|| Error::invalid(&k, "a length of 0 mm or more")),
            }
        };
        let (jacket, insulation) = (num("jacket")?, num("insulation")?);
        let mut targets: Vec<Option<Value>> = vec![None; n];
        // `{prefix}contacts`: every conductor's contact in one list, in conductor order (the
        // faces selected before the dialog opened land there); a `conductor_k` pick wins.
        let contacts: Vec<Value> = p
            .get(key("contacts"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if style != "none" && contacts.len() > n {
            return Err(Error::invalid(
                &key("contacts"),
                format!(
                    "{} contacts picked for a cable of {n} conductors",
                    contacts.len()
                ),
            ));
        }
        if style != "none" {
            for (i, slot) in targets.iter_mut().enumerate() {
                let k = key(&format!("conductor_{}", i + 1));
                let picked = p
                    .get(&k)
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .or(contacts.get(i));
                if let Some(v) = picked {
                    let e = crate::entries::pick_end(h, v).map_err(|e| match e {
                        Error::Invalid { reason, .. } => Error::invalid(&k, reason),
                        other => other,
                    })?;
                    if style != "route" && e.out.is_none() {
                        return Err(Error::invalid(
                            &k,
                            "pick the contact's face (or a hole's edge): a termination needs to know which way the face looks",
                        ));
                    }
                    *slot = Some(v.clone());
                }
            }
            if let Some(k) = (n + 1..=10).find(|k| {
                p.get(key(&format!("conductor_{k}")))
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty())
            }) {
                return Err(Error::invalid(
                    &key(&format!("conductor_{k}")),
                    format!("this cable has {n} conductors"),
                ));
            }
            if targets.iter().all(Option::is_none) {
                match stored {
                    Some(t) if t.len() == n && t.iter().any(Option::is_some) => targets = t.clone(),
                    _ => {
                        return Err(Error::invalid(
                            &key("contacts"),
                            "select each conductor's contact face (in conductor order) before starting, or pick them under Contacts",
                        ));
                    }
                }
            }
        }
        Ok(EndSetup {
            style,
            jacket,
            insulation,
            targets,
        })
    }

    /// Put this end ("a" or "b") into `state`, for a cable `length` mm long whose jacket is
    /// `size` across.
    pub fn apply(
        &self,
        state: &mut StripState,
        end: &str,
        length: f64,
        size: f64,
        jacketed: bool,
    ) -> Result<()> {
        let (mut jacket, mut insulation) = (self.jacket, self.insulation);
        match self.style.as_str() {
            "none" => {
                state.breakouts.remove(end);
                state.styles.remove(end);
            }
            style => {
                if jacket <= 0.0 {
                    jacket = (4.0 * size).max(12.0).min(0.45 * length);
                }
                if style != "route" {
                    insulation = 0.0;
                }
                if !jacketed && jacket <= 0.0 {
                    return Err(Error::invalid(
                        "jacket",
                        "give the length the conductors leave together",
                    ));
                }
                state
                    .breakouts
                    .insert(end.to_string(), self.targets.clone());
                state.styles.insert(end.to_string(), style.to_string());
            }
        }
        if end == "a" {
            (state.lengths.a_jacket, state.lengths.a_insulation) = (jacket, insulation);
        } else {
            (state.lengths.b_jacket, state.lengths.b_insulation) = (jacket, insulation);
        }
        Ok(())
    }
}

/// The `terminate` entry: how one end of a cable ends. Each picked conductor goes to its
/// contact and is terminated there, through the face (bent square into it, soldered on the far
/// side), against it (laid on it, soldered over) or free (stripped where it ends); the jacket
/// and insulation come back as far as that needs. `none` takes the termination off again (the
/// end goes back to unstripped). Run it again to change it.
pub fn terminate_entry(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let mut doc = Document::load(h)?;
    // The cable: as picked, else a body of one selected, the one clicked in the Cables panel, or
    // the only one.
    let mut rec = if p
        .get("cable")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty())
    {
        picked_cable(p, "cable", &doc)?
    } else {
        let names = body_names(h)?;
        let live: Vec<&CableRecord> = doc
            .cables
            .iter()
            .filter(|c| {
                c.bodies
                    .all()
                    .iter()
                    .any(|b| names.contains(b) || names.contains(&c.current(b)))
            })
            .collect();
        let r = h.run("document.inspect", &json!({"timeline": false, "bodies": false, "sketches": false, "measure": false, "joints": false}))?;
        let selected = r
            .get("selection")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|s| {
                s.get("name")
                    .or_else(|| s.get("body"))
                    .and_then(Value::as_str)
            })
            .find_map(|b| live.iter().find(|c| c.owns(b)).copied());
        let clicked = crate::store::PanelState::load(h)
            .cable
            .and_then(|t| live.iter().find(|c| c.tag == t).copied());
        match (selected.or(clicked), live.as_slice()) {
            (Some(c), _) => c.clone(),
            (None, [c]) => (*c).clone(),
            (None, []) => {
                return Err(Error::invalid(
                    "cable",
                    "there's no cable in this design to terminate",
                ));
            }
            _ => {
                return Err(Error::invalid(
                    "cable",
                    "pick the cable (or click it in the Cables panel)",
                ));
            }
        }
    };
    // Contacts given (scripts, as before 0.11): its conductors broken out to them.
    let contacts = p
        .get("contacts")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty())
        || (1..=8).any(|k| {
            p.get(format!("conductor_{k}"))
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
        });
    if contacts {
        let end = match p.get("end").and_then(Value::as_str).unwrap_or("b") {
            "a" => "a",
            "b" | "both" | "auto" => "b",
            o => return Err(Error::invalid("end", format!("`{o}`: end a or b"))),
        };
        let mut params = p.clone();
        if params.get("style").is_none() {
            params["style"] = json!("solder");
        }
        let n = rec.bodies.insulation.len();
        let setup = EndSetup::from_params(h, &params, "", n, rec.strip.breakouts.get(end))?;
        let mut state = StripState {
            lengths: rec.strip.lengths,
            breakouts: rec.strip.breakouts.clone(),
            styles: rec.strip.styles.clone(),
            solder: p
                .get("solder")
                .and_then(Value::as_bool)
                .unwrap_or(rec.strip.solder),
            in_place: rec.strip.in_place.clone(),
            ..Default::default()
        };
        state.in_place.remove(end);
        setup.apply(
            &mut state,
            end,
            rec.length,
            Section::new(&rec.spec).outside(),
            rec.spec.jacket,
        )?;
        return retire(h, &mut doc, rec.clone(), &mut rec, state);
    }
    let style = p
        .get("style")
        .and_then(Value::as_str)
        .unwrap_or("solder")
        .to_string();
    if !["solder", "crimp"].contains(&style.as_str()) {
        return Err(Error::invalid(
            "style",
            "solder or crimp ferrule (a spade lug lies along its face: use Breakout)",
        ));
    }
    let ends: Vec<&str> = match p.get("end").and_then(Value::as_str).unwrap_or("both") {
        "a" => vec!["a"],
        "b" => vec!["b"],
        "both" | "auto" => vec!["a", "b"],
        o => return Err(Error::invalid("end", format!("`{o}`: end a, b or both"))),
    };
    // Finished where the ends are: its strips and the other end as they were.
    let mut state = StripState {
        lengths: rec.strip.lengths,
        breakouts: rec.strip.breakouts.clone(),
        styles: rec.strip.styles.clone(),
        solder: rec.strip.solder,
        in_place: rec.strip.in_place.clone(),
        ..Default::default()
    };
    for e in ends {
        state.breakouts.remove(e);
        state.styles.remove(e);
        state.in_place.insert(e.to_string(), style.clone());
    }
    retire(h, &mut doc, rec.clone(), &mut rec, state)
}

/// Take off the cable's old strip and breakouts, then strip and break it out as `state` says.
fn retire(
    h: &mut dyn Host,
    doc: &mut Document,
    _was: CableRecord,
    rec: &mut CableRecord,
    state: StripState,
) -> Result<Value> {
    let mut path = current_path(h, rec)?;
    // A breakout end's insulation length is each conductor's own: the main route keeps only the
    // jacket check.
    let mut check = state.lengths;
    for end in state.breakouts.keys() {
        if end == "a" {
            check.a_insulation = 0.0;
        } else {
            check.b_insulation = 0.0;
        }
    }
    check.check(rec.length, rec.spec.jacket, "")?;
    undo_strip(h, rec)?;
    let mut notes = Vec::new();
    let place = Place::enter(h, rec.component)?;
    let result = terminate(h, rec, &mut path, state, &mut notes)?;
    if let Some(place) = place {
        place.leave(h)?;
    }
    let tag = rec.tag.clone();
    doc.upsert(rec.clone());
    doc.save(h)?;
    Ok(json!({"cable": tag, "strip": result, "notes": notes}))
}

/// Delete the strip's features, which brings the layers back whole under their first names.
pub fn undo_strip(h: &mut dyn Host, rec: &mut CableRecord) -> Result<()> {
    if rec.strip.group.is_none() && rec.strip.features.is_empty() {
        rec.strip = StripState::default();
        return Ok(());
    }
    // Only what is still there: someone may have deleted some or all of it by hand, and deleting
    // a feature that is gone would fail the run.
    let existing = feature_ids(h)?;
    let live: Vec<u64> = rec
        .strip
        .features
        .iter()
        .copied()
        .filter(|f| existing.contains(f))
        .collect();
    if !live.is_empty() {
        match rec.strip.group {
            // The folder with everything in it: delete it whole.
            Some(g) if live.len() == rec.strip.features.len() => {
                h.run("timeline.delete", &json!({"groups": [g]}))?;
            }
            _ => {
                h.run("timeline.delete", &json!({"features": live}))?;
            }
        }
    }
    rec.strip = StripState::default();
    Ok(())
}

/// Delete the cable's own features (its route sketch, profile and sweeps): its bodies go.
/// Its features in `keep` (a route sketch it is rebuilt along) stay.
pub fn remove_cable(h: &mut dyn Host, rec: &mut CableRecord, keep: &[u64]) -> Result<()> {
    undo_strip(h, rec)?;
    let existing = feature_ids(h)?;
    let live: Vec<u64> = rec
        .features
        .iter()
        .copied()
        .filter(|f| existing.contains(f) && !keep.contains(f))
        .collect();
    if !live.is_empty() {
        match rec.group {
            Some(g) if live.len() == rec.features.len() && keep.is_empty() => {
                h.run("timeline.delete", &json!({"groups": [g]}))?
            }
            _ => h.run("timeline.delete", &json!({"features": live}))?,
        };
    }
    Ok(())
}

/// The timeline's features: id → name.
pub(crate) fn timeline(h: &mut dyn Host) -> Result<BTreeMap<u64, String>> {
    let r = h.run("document.inspect", &json!({"timeline": "summary", "bodies": false, "sketches": false, "measure": false, "joints": false}))?;
    let mut out = BTreeMap::new();
    fn walk(v: &Value, out: &mut BTreeMap<u64, String>) {
        match v {
            Value::Object(m) => {
                if let Some(id) = m.get("id").and_then(Value::as_u64) {
                    out.insert(
                        id,
                        m.get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    );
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

fn feature_ids(h: &mut dyn Host) -> Result<BTreeSet<u64>> {
    Ok(timeline(h)?.into_keys().collect())
}

/// `name`, or `name (2)`, `name (3)`…: the first no feature in the timeline has (sketch names
/// must be unique).
pub fn free_sketch_name(h: &mut dyn Host, name: &str) -> Result<String> {
    let taken: BTreeSet<String> = timeline(h)?.into_values().collect();
    if !taken.contains(name) {
        return Ok(name.to_string());
    }
    (2..10_000)
        .map(|k| format!("{name} ({k})"))
        .find(|n| !taken.contains(n))
        .ok_or_else(|| Error::invalid("name", "no free sketch name"))
}

/// Strip each end, and break out the ends that have targets: the jacket cut back, each picked
/// conductor cut where the jacket ends and continued on a route of its own, stripped at its end.
pub fn apply_strip(
    h: &mut dyn Host,
    rec: &mut CableRecord,
    path: &Path,
    lengths: &Strip,
    notes: &mut Vec<String>,
) -> Result<Value> {
    let mut path = path.clone();
    let state = StripState {
        lengths: *lengths,
        ..Default::default()
    };
    terminate(h, rec, &mut path, state, notes)
}

/// Pieces a strip's cut also made further along (the route comes back across the cut's plane:
/// up out of a terminal and back down past it): kept as bodies of their own with the cable, each
/// looking like what it was cut from. (Joining them back on can be refused by SolidCraft where
/// the pieces meet on the plane.)
fn keep_pieces(
    rec: &CableRecord,
    pieces: Vec<(String, String)>,
    state: &mut StripState,
    looks: &mut BTreeMap<String, Look>,
) {
    for (orig, piece) in pieces {
        let copper = rec.bodies.conductors.iter().flatten().any(|c| *c == orig);
        let conductor = rec
            .bodies
            .conductors
            .iter()
            .position(|c| c.contains(&orig))
            .or_else(|| rec.bodies.insulation.iter().position(|c| *c == orig))
            .unwrap_or(0);
        looks.insert(
            piece.clone(),
            rec.looks.get(&orig).cloned().unwrap_or_else(copper_look),
        );
        state.extra.push(crate::store::ExtraBody {
            name: piece,
            conductor,
            copper,
            of: Some(orig),
            ..Default::default()
        });
    }
}

/// The cable's other end.
fn other(end: End) -> End {
    if end == End::A { End::B } else { End::A }
}

pub fn terminate(
    h: &mut dyn Host,
    rec: &mut CableRecord,
    path: &mut Path,
    mut state: StripState,
    notes: &mut Vec<String>,
) -> Result<Value> {
    let section = Section::new(&rec.spec);
    // An end finished in place is stripped as far as its fittings need at least.
    let mut lengths = state.lengths;
    for (key, style) in &state.in_place {
        // (Its set lengths, whatever was asked: see `in_place_strips`.)
        let (j, i) = in_place_strips(style, &section);
        let j = if rec.spec.jacket { j } else { 0.0 };
        match key.as_str() {
            "a" => {
                lengths.a_jacket = j;
                lengths.a_insulation = i;
            }
            _ => {
                lengths.b_jacket = j;
                lengths.b_insulation = i;
            }
        }
    }
    if lengths.is_none() && state.breakouts.is_empty() && state.in_place.is_empty() {
        rec.strip = state;
        return Ok(Value::Null);
    }
    let mut current: BTreeMap<String, String> = rec
        .bodies
        .all()
        .into_iter()
        .map(|b| (b.clone(), b))
        .collect();
    // Pieces kept beside each body by its cuts (see `cut_back_keeping`).
    let mut others: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut features = Vec::new();
    let mut extra_looks: BTreeMap<String, Look> = BTreeMap::new();
    for (end, key, jacket, insulation) in [
        (End::A, "a", lengths.a_jacket, lengths.a_insulation),
        (End::B, "b", lengths.b_jacket, lengths.b_insulation),
    ] {
        let targets = state.breakouts.get(key).cloned().unwrap_or_default();
        let broken: Vec<usize> = (0..targets.len())
            .filter(|i| targets[*i].is_some())
            .collect();
        if let (Some(j), true) = (&rec.bodies.jacket, jacket > 0.0) {
            // Stripped past the straight lead (an end finished in place, bending out of a crowded
            // terminal): cut square to the drawn curve itself, where it is that far along.
            let on_curve = if state.in_place.contains_key(key) {
                curve_cut(h, rec, end, jacket)?
            } else {
                None
            };
            let cut = match on_curve {
                Some(c) => c,
                None => cut_plane(h, path, end, jacket, &rec.tag, &rec.fixed)?,
            };
            let pieces = cut_back_keeping(
                h,
                &cut,
                std::slice::from_ref(j),
                &mut current,
                &mut others,
                rec.outside,
                &mut features,
                &format!("end {}", key.to_uppercase()),
                false,
                Some(path.endpoint(other(end))),
            )?;
            keep_pieces(rec, pieces, &mut state, &mut extra_looks);
        }
        // Conductors with a target leave where the jacket ends (or 20 mm in, without a jacket).
        if !broken.is_empty() {
            let at = if jacket > 0.0 {
                jacket
            } else {
                20.0_f64.min(rec.length / 2.0)
            };
            let cut = cut_plane(h, path, end, at, &rec.tag, &rec.fixed)?;
            let mut layers: Vec<String> = Vec::new();
            for &i in &broken {
                layers.push(rec.bodies.insulation[i].clone());
                layers.extend(rec.bodies.conductors[i].iter().cloned());
            }
            let pieces = cut_back_keeping(
                h,
                &cut,
                &layers,
                &mut current,
                &mut others,
                rec.outside,
                &mut features,
                &format!("breakout {}", key.to_uppercase()),
                false,
                Some(path.endpoint(other(end))),
            )?;
            keep_pieces(rec, pieces, &mut state, &mut extra_looks);
            let style = state
                .styles
                .get(key)
                .cloned()
                .unwrap_or_else(|| "route".into());
            let made = break_out(
                h,
                rec,
                &current,
                &section,
                &cut,
                &broken,
                &targets,
                insulation,
                &style,
                state.solder,
                &mut features,
                notes,
            )?;
            for b in made {
                let look = if b.solder || b.copper || b.lug || b.collar.is_some() {
                    extra_look(&b, &rec.spec.insulation())
                } else {
                    rec.looks
                        .get(&rec.bodies.insulation[b.conductor])
                        .cloned()
                        .unwrap_or_else(copper_look)
                };
                extra_looks.insert(b.name.clone(), look);
                state.extra.push(b);
            }
        }
        // The rest of the conductors' insulation, at the end of the main route.
        let rest: Vec<String> = (0..rec.bodies.insulation.len())
            .filter(|i| !broken.contains(i))
            .map(|i| rec.bodies.insulation[i].clone())
            .collect();
        if insulation > 0.0 && !rest.is_empty() {
            let cut = cut_plane(h, path, end, insulation, &rec.tag, &rec.fixed)?;
            let pieces = cut_back_keeping(
                h,
                &cut,
                &rest,
                &mut current,
                &mut others,
                rec.outside,
                &mut features,
                &format!("end {}", key.to_uppercase()),
                false,
                Some(path.endpoint(other(end))),
            )?;
            keep_pieces(rec, pieces, &mut state, &mut extra_looks);
        }
        // Finished in place: each conductor's end fitted on the face it arrives at.
        if let Some(style) = state.in_place.get(key).cloned() {
            for b in fit_in_place(h, rec, path, end, &style, &section, &current, &mut features)? {
                extra_looks.insert(b.name.clone(), extra_look(&b, &rec.spec.insulation()));
                state.extra.push(b);
            }
        }
    }
    if path.has_estimates() {
        notes.push("the route has splines: strip lengths are measured along the end's direction, exact where the ends run straight".into());
    }
    // (Only pieces still there: one kept from a cut can have turned out to be the offcut of a
    // later one, and been removed.)
    let there: BTreeSet<String> = h
        .run("inspect.measure", &json!({"names_only": true}))?
        .get("bodies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|b| b.get("name").and_then(Value::as_str).map(String::from))
        .collect();
    state.extra.retain(|e| there.contains(&e.name));
    extra_looks.retain(|k, _| there.contains(k));
    // Pieces that changed name get their look and material again; breakout bodies get theirs.
    let renamed: BTreeMap<String, String> = current
        .iter()
        .filter(|(a, b)| a != b && there.contains(*b))
        .map(|(a, b)| (a.clone(), b.clone()))
        .collect();
    let mut looks = extra_looks.clone();
    for (orig, now) in &renamed {
        if let Some(l) = rec.looks.get(orig) {
            looks.insert(now.clone(), l.clone());
        }
    }
    let copper: Vec<String> = state
        .extra
        .iter()
        .filter(|e| e.copper)
        .map(|e| e.name.clone())
        .collect();
    let solder: Vec<String> = state
        .extra
        .iter()
        .filter(|e| e.solder)
        .map(|e| e.name.clone())
        .collect();
    let copper_now: Vec<String> = renamed
        .iter()
        .filter(|(o, _)| rec.bodies.conductors.iter().flatten().any(|c| c == *o))
        .map(|(_, n)| n.clone())
        .collect();
    let plastic: Vec<String> = state
        .extra
        .iter()
        .filter(|e| !e.copper && !e.solder)
        .map(|e| e.name.clone())
        .chain(
            renamed
                .iter()
                .filter(|(o, _)| !rec.bodies.conductors.iter().flatten().any(|c| c == *o))
                .map(|(_, n)| n.clone()),
        )
        .collect();
    if !looks.is_empty() {
        let copper: Vec<String> = copper.into_iter().chain(copper_now).collect();
        notes.extend(assign_materials(h, &copper, &plastic)?);
        assign_solder(h, &solder)?;
        assign_looks(h, &looks)?;
    }
    let group = h.run(
        "timeline.group",
        &json!({"name": format!("{} ends", rec.tag), "features": features}),
    )?;
    state.group = group.get("group").and_then(Value::as_u64);
    state.features = features;
    // Record every cut body, renamed or not.
    let mut all = BTreeMap::new();
    for (orig, now) in &current {
        if renamed.contains_key(orig)
            || rec.bodies.jacket.as_ref() == Some(orig)
            || rec.bodies.insulation.contains(orig)
        {
            all.insert(orig.clone(), now.clone());
        }
    }
    state.renamed = all;
    let ends = json!({
        "a": {"jacket_mm": lengths.a_jacket, "insulation_mm": lengths.a_insulation, "breakout": state.breakouts.get("a").map(|t| t.iter().filter(|x| x.is_some()).count())},
        "b": {"jacket_mm": lengths.b_jacket, "insulation_mm": lengths.b_insulation, "breakout": state.breakouts.get("b").map(|t| t.iter().filter(|x| x.is_some()).count())},
    });
    rec.strip = state;
    Ok(ends)
}

/// A plane square to `dir` through `origin`, as a sketch plane: its x leans level.
pub fn square_frame(origin: V3, dir: V3) -> crate::geom::Frame {
    let n = crate::geom::unit(dir).unwrap_or([0.0, 0.0, 1.0]);
    let x = crate::geom::unit(sub(
        [0.0, 0.0, 1.0],
        crate::geom::scale(n, dot([0.0, 0.0, 1.0], n)),
    ))
    .map(|up| crate::geom::cross(up, n))
    .and_then(crate::geom::unit)
    .unwrap_or_else(|| {
        crate::geom::unit(crate::geom::cross(n, [0.0, 1.0, 0.0])).unwrap_or([1.0, 0.0, 0.0])
    });
    let y = crate::geom::cross(n, x);
    crate::geom::Frame { origin, x, y }
}

/// A cutting plane: a point on it, its normal, and the end of the route it cuts toward.
struct Cut {
    q: V3,
    n: V3,
    tip: V3,
    d: f64,
    /// The plane that follows the route there (feature, name): what the split uses, so it
    /// moves with the route. None on a spline end, cut at a fixed plane.
    plane: Option<(u64, String)>,
}

/// The plane square to the route `d` mm in from `end`. On lines and arcs it is placed by
/// length along the piece; on a spline (whose own parameter isn't length) it is `d` mm in along
/// the end's own direction, exact where the end runs straight.
fn cut_plane(
    h: &mut dyn Host,
    path: &Path,
    end: End,
    d: f64,
    tag: &str,
    fixed: &[(V3, V3)],
) -> Result<Cut> {
    let (piece, t) = path.locate(end, d);
    let seg = path.segments.iter().find(|s| s.pick == piece);
    let exact = seg.is_some_and(|s| s.dir_start.is_some());
    let tip = path.endpoint(end);
    // On a fixed lead the cut can't move: a fixed plane, nothing made.
    if let Some(s) = seg
        && on_fixed(s, fixed)
        && let Some((q, n)) = s.at(t)
    {
        return Ok(Cut {
            q,
            n,
            tip,
            d,
            plane: None,
        });
    }
    if exact {
        let name = free_sketch_name(h, &format!("{tag} cut"))?;
        let id = following_plane(h, &piece, t, &name)?;
        // Where it is, from the piece itself (no sketch on the plane to read it back).
        let seg = path.segments.iter().find(|s| s.pick == piece);
        let (q, n) = match seg.and_then(|s| s.at(t)) {
            Some(x) => x,
            None => {
                let f = plane_frame(h, id)?;
                (f.origin, f.normal())
            }
        };
        return Ok(Cut {
            q,
            n,
            tip,
            d,
            plane: Some((id, name)),
        });
    }
    let s = match end {
        End::A => &path.segments[0],
        End::B => &path.segments[path.segments.len() - 1],
    };
    let t_end = match end {
        End::A if !s.reversed => 0.0,
        End::A => 1.0,
        End::B if !s.reversed => 1.0,
        End::B => 0.0,
    };
    let f = plane_at(h, &s.pick, t_end)?;
    let n = f.normal();
    // Inward: toward the rest of the route.
    let inward = if dot(
        n,
        sub(path.point_near(end, d.min(path.length() / 2.0)), f.origin),
    ) >= 0.0
    {
        n
    } else {
        crate::geom::scale(n, -1.0)
    };
    Ok(Cut {
        q: crate::geom::add(f.origin, crate::geom::scale(inward, d)),
        n,
        tip,
        d,
        plane: None,
    })
}

/// The frame of a plane square to a path piece at `t`, read back and then dropped.
fn plane_at(h: &mut dyn Host, piece: &PathPick, t: f64) -> Result<crate::geom::Frame> {
    let plane = h.run(
        "construct.plane.along_path",
        &json!({"path": piece.along(), "t": t}),
    )?;
    let plane_id = get_u64(&plane, "feature", "construct.plane.along_path")?;
    let f = plane_frame(h, plane_id)?;
    h.run("timeline.delete", &json!({"feature": plane_id}))?;
    Ok(f)
}

/// A plane square to a path piece at `t` that stays, following the piece when the route is
/// edited, and hidden: named `name`.
fn following_plane(h: &mut dyn Host, piece: &PathPick, t: f64, name: &str) -> Result<u64> {
    let plane = h.run(
        "construct.plane.along_path",
        &json!({"path": piece.along(), "t": t, "name": name}),
    )?;
    let id = get_u64(&plane, "feature", "construct.plane.along_path")?;
    h.run(
        "browser.visibility",
        &json!({"visible": false, "items": [name]}),
    )?;
    Ok(id)
}

/// Where a plane is: read through a sketch on it, which is dropped again.
fn plane_frame(h: &mut dyn Host, plane_id: u64) -> Result<crate::geom::Frame> {
    let sk = h.run("sketch.create", &json!({"plane": plane_id}))?;
    let sketch = get_u64(&sk, "sketch", "sketch.create")?;
    let info = h.run("sketch.inspect", &json!({"sketch": sketch}))?;
    h.run("sketch.finish", &json!({}))?;
    h.run("timeline.delete", &json!({"feature": sketch}))?;
    info.get("world_plane")
        .and_then(frame_of)
        .ok_or_else(|| Error::reply("sketch.inspect", "no world_plane in the reply"))
}

/// Split `bodies` with the cut and remove the pieces at its end. `at` names where, for the
/// features' names ("Cable 1 jacket strip, end A"; "... offcut"). With `rejoin` false, a route
/// that crosses the plane again keeps those pieces as bodies of their own (returned, with the
/// body each was cut from) instead of joining them (SolidCraft can refuse that join where the
/// pieces meet on the plane).
#[allow(clippy::too_many_arguments)]
fn cut_back_keeping(
    h: &mut dyn Host,
    cut: &Cut,
    bodies: &[String],
    current: &mut BTreeMap<String, String>,
    others: &mut BTreeMap<String, Vec<String>>,
    outside: f64,
    features: &mut Vec<u64>,
    at: &str,
    rejoin: bool,
    far: Option<V3>,
) -> Result<Vec<(String, String)>> {
    let mut extra: Vec<(String, String)> = Vec::new();
    let (q, n, tip, d) = (cut.q, cut.n, cut.tip, cut.d);
    let tip_side = dot(sub(tip, q), n).signum();
    let plane = match &cut.plane {
        Some((id, name)) => {
            if !features.contains(id) {
                features.push(*id);
            }
            json!(name)
        }
        None => json!({"origin": q, "normal": n}),
    };
    for orig in bodies {
        let main = current.get(orig).cloned().unwrap_or_else(|| orig.clone());
        // The piece this cut is in (an earlier cut can have left several: the route comes back
        // across a cut's plane), by its shape: one that the plane crosses near the cable's end
        // (the offcut is there). One wholly on the end's side of it, near the end, is already
        // the offcut (an earlier cut, the other end's at the same height, cut it off): removed as
        // it is. Neither: refused, saying what's there (SolidCraft would end the run).
        let kept = others.get(orig).cloned().unwrap_or_default();
        let all: Vec<String> = std::iter::once(main.clone())
            .chain(kept.iter().cloned())
            .collect();
        let reach = d + 2.0 * outside + 1.0;
        let mut target: Option<(String, f64)> = None;
        let mut whole: Option<String> = None;
        let mut seen_any = false;
        let mut said: Vec<String> = Vec::new();
        for p in &all {
            // (A piece SolidCraft sends no mesh of: by the corners of its box.)
            let mut boxed = None;
            let pts = match crate::mesh::fresh_corners(h, p) {
                Some(pts) if !pts.is_empty() => pts,
                _ => {
                    said.push(format!("{p}: no mesh"));
                    let Some((lo, hi)) = body_bboxes(h, std::slice::from_ref(p))?.remove(p) else {
                        continue;
                    };
                    let nearest: V3 = std::array::from_fn(|k| tip[k].clamp(lo[k], hi[k]));
                    boxed = Some(dist(nearest, tip));
                    (0..8)
                        .map(|c| std::array::from_fn(|k| if c >> k & 1 == 0 { lo[k] } else { hi[k] }))
                        .collect()
                }
            };
            seen_any = true;
            let near = boxed.unwrap_or_else(|| {
                pts.iter()
                    .map(|v| dist(*v, tip))
                    .fold(f64::INFINITY, f64::min)
            });
            let side = |v: &V3| dot(sub(*v, q), n) * tip_side;
            let on_tip = pts.iter().any(|v| side(v) > 1e-3);
            let on_far = pts.iter().any(|v| side(v) < -1e-3);
            said.push(format!(
                "{p}: {}{} {near:.1} mm from the end",
                if on_tip { "end side" } else { "" },
                if on_far { " far side" } else { "" }
            ));
            if near > reach {
                continue;
            }
            if on_tip && on_far {
                if target.as_ref().is_none_or(|t| near < t.1) {
                    target = Some((p.clone(), near));
                }
            } else if on_tip && whole.is_none() {
                whole = Some(p.clone());
            }
        }
        let body = match (target, whole) {
            (Some((t, _)), _) => t,
            (None, Some(stub)) => {
                let r = h.run(
                    "solid.remove",
                    &json!({"bodies": [stub.clone()], "name": format!("{orig} offcut, {at}")}),
                )?;
                features.push(get_u64(&r, "feature", "solid.remove")?);
                if stub == main {
                    // (The cable's own run was that piece: it goes on as the biggest left.)
                    if !kept.is_empty() {
                        let boxes = body_bboxes(h, &kept)?;
                        let size = |p: &String| {
                            boxes.get(p).map_or(0.0, |(lo, hi)| {
                                (0..3).map(|k| hi[k] - lo[k]).product::<f64>()
                            })
                        };
                        if let Some(next) = kept
                            .iter()
                            .max_by(|a, b| size(a).total_cmp(&size(b)))
                            .cloned()
                        {
                            current.insert(orig.clone(), next.clone());
                            others
                                .entry(orig.clone())
                                .or_default()
                                .retain(|p| *p != next);
                        }
                    }
                } else {
                    others
                        .entry(orig.clone())
                        .or_default()
                        .retain(|p| *p != stub);
                }
                continue;
            }
            (None, None) if seen_any => {
                return Err(Error::unsupported(format!(
                    "couldn't find where to cut {orig} {d:.1} mm from its end (at {:?}): {}",
                    q.map(|x| (x * 10.0).round() / 10.0),
                    said.join("; ")
                )));
            }
            // (No shapes to go by: the cable's own piece, as always.)
            (None, None) => main.clone(),
        };
        let r = h.run(
            "solid.split_body",
            &json!({"body": body, "plane": plane, "name": format!("{orig} strip, {at}")}),
        )?;
        features.push(get_u64(&r, "feature", "solid.split_body")?);
        let after: BTreeSet<String> = strings(&r, "bodies").into_iter().collect();
        let mut pieces: Vec<String> = strings(&r, "changed_bodies")
            .into_iter()
            .chain(strings(&r, "created_bodies"))
            .collect();
        if after.contains(&body) {
            pieces.push(body.clone());
        }
        let mut seen = BTreeSet::new();
        pieces.retain(|p| (after.is_empty() || after.contains(p)) && seen.insert(p.clone()));
        // The stub is what lies wholly in the short stretch between the cut and the tip: one
        // query of names in a box, nothing measured (measuring volumes is slow).
        let inside = stubs_in_box(h, q, tip, outside)?;
        let (mut stubs, mut keep): (Vec<String>, Vec<String>) =
            pieces.iter().cloned().partition(|p| inside.contains(p));
        if stubs.is_empty() || keep.is_empty() {
            // The route bends inside the strip, or the box caught too much: by centers of mass.
            let m = measure(h, &pieces)?;
            (stubs, keep) = (Vec::new(), Vec::new());
            for p in &pieces {
                let Some((_, c)) = m.get(p) else { continue };
                let side = dot(sub(*c, q), n).signum();
                if side == tip_side && dist(*c, tip) <= d + 2.0 * outside + 1.0 {
                    stubs.push(p.clone());
                } else {
                    keep.push(p.clone());
                }
            }
        }
        if stubs.is_empty() || keep.is_empty() {
            return Err(Error::unsupported(format!(
                "couldn't tell which piece of {body} to cut {d} mm from its end: is the route's end inside a bend?"
            )));
        }
        let r = h.run(
            "solid.remove",
            &json!({"bodies": stubs, "name": format!("{orig} offcut, {at}")}),
        )?;
        features.push(get_u64(&r, "feature", "solid.remove")?);
        // A route that comes back across the plane can be cut there too (up out of a terminal and
        // back down past it): the body goes on as the piece that holds the cable's other end
        // (where it's cut next), else the biggest; the others beside it.
        if keep.len() > 1 {
            let boxes = body_bboxes(h, &keep)?;
            let holds = |p: &String| -> Option<f64> {
                let (lo, hi) = boxes.get(p)?;
                let f = far?;
                (0..3)
                    .all(|k| f[k] >= lo[k] - outside && f[k] <= hi[k] + outside)
                    .then(|| {
                        (0..3)
                            .map(|k| hi[k] - lo[k] + 2.0 * outside)
                            .product::<f64>()
                    })
            };
            let size = |p: &String| {
                boxes.get(p).map_or(0.0, |(lo, hi)| {
                    (0..3).map(|k| hi[k] - lo[k]).product::<f64>()
                })
            };
            keep.sort_by(|a, b| match (holds(a), holds(b)) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => size(b).total_cmp(&size(a)),
            });
        }
        if body != main {
            // An earlier piece cut again: its pieces kept beside it.
            let list = others.entry(orig.clone()).or_default();
            list.retain(|p| *p != body);
            for k in &keep {
                if !list.contains(k) {
                    list.push(k.clone());
                }
                if *k != body {
                    extra.push((orig.clone(), k.clone()));
                }
            }
            continue;
        }
        if keep.len() > 1 && !rejoin {
            extra.extend(keep[1..].iter().map(|k| (orig.clone(), k.clone())));
            others
                .entry(orig.clone())
                .or_default()
                .extend(keep[1..].iter().cloned());
        } else if keep.len() > 1 {
            let r = h.run("solid.combine", &json!({"target": keep[0], "tools": &keep[1..], "operation": "join", "name": format!("{orig} rejoined, {at}")}))?;
            features.push(get_u64(&r, "feature", "solid.combine")?);
        }
        current.insert(orig.clone(), keep[0].clone());
    }
    Ok(extra)
}

/// The bodies lying wholly within the box round the stretch from `q` (a cut) to `tip` (the end),
/// as wide as the cable.
fn stubs_in_box(h: &mut dyn Host, q: V3, tip: V3, outside: f64) -> Result<BTreeSet<String>> {
    let r = outside / 2.0 + 0.1;
    let min: V3 = std::array::from_fn(|k| q[k].min(tip[k]) - r);
    let max: V3 = std::array::from_fn(|k| q[k].max(tip[k]) + r);
    let m = h.run(
        "inspect.measure",
        &json!({"names_only": true, "mode": "inside", "within": {"min": min, "max": max}}),
    )?;
    Ok(m.get("bodies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|b| b.get("name").and_then(Value::as_str))
        .map(String::from)
        .collect())
}

/// The run of one broken-out conductor, from where it leaves the jacket (`from`, leaving along
/// `out`) to its termination `to`: planned as a wire is (along the pathways, else on the grid),
/// rounded at its bends; the best that only touches other cables if none is clear, else a
/// straight placeholder (never a way through the air).
/// `mates`: the cable's other cores laid already (their whole runs): it keeps clear of them from
/// the jacket on, turning off later than they do where it has to.
#[allow(clippy::too_many_arguments)]
fn core_run(
    h: &mut dyn Host,
    probe: &mut PartProbe,
    from: V3,
    out: V3,
    to: crate::route::End,
    bends: crate::route::Bends,
    size: f64,
    lead_b: f64,
    mates: &[(String, Vec<V3>)],
) -> Result<(crate::route::Plan, Vec<String>)> {
    use crate::route;
    let b = crate::grid::Tip {
        at: to.at,
        out: to.out,
        lead: lead_b.max(size),
    };
    let costs = crate::grid::Costs::new(bends.radius, size);
    let mut why = String::new();
    let keep = [0.5, lead_b + 0.5];
    let mut best: Option<(route::Plan, Vec<String>)> = None;
    // Along the ducts first, then the grid's ways; with others laid, straight on a little
    // further before it turns, too (the cores nest at their bends, not run through each other).
    let leads: &[f64] = if mates.is_empty() {
        &[1.0]
    } else {
        &[1.0, 2.2, 3.4, 4.6]
    };
    for lead in leads {
    let a = crate::grid::Tip {
        at: from,
        out: Some(out),
        lead: (lead * size).max(1.0),
    };
    crate::grid::NET_TRY.with(|n| n.set(true));
    for _ in 0..2 {
        let found = crate::grid::route_tight(
            a,
            b,
            costs.clone(),
            &mut ProbeSpace {
                probe: &*probe,
                h: &mut *h,
                exact_near: vec![from, to.at],
                exact_within: 15.0,
            },
            &mut why,
        )?
        .unwrap_or_default();
        let on_net = crate::grid::NET_ROUTE.with(|r| r.get());
        for pts in found {
        let radii = route::radii_keeping_ends(&pts, bends.radius, keep, bends.hard);
        let plan = route::fillet_radii(&pts, &radii);
        if plan.pieces.is_empty()
            || plan.min_radius < bends.hard - 1e-9
            || route::self_crosses(&plan, size)
        {
            continue;
        }
        let probes = route::probe_points(
            &plan,
            size / 2.0 * 0.9,
            (size / 2.0).max(0.5),
            (1.5 * size).min(plan.length / 4.0),
        );
        let mut hits = probe.hits(h, &probes)?;
        for m in mates_met(&plan_points(&plan), size, mates) {
            if !hits.contains(&m) {
                hits.push(m);
            }
        }
        if hits.is_empty() {
            return Ok((plan, hits));
        }
        if hits
            .iter()
            .all(|x| probe.is_cable(x) || mates.iter().any(|m| m.0 == *x))
            && best.as_ref().is_none_or(|(_, b)| hits.len() < b.len())
        {
            best = Some((plan, hits));
        }
    }
        if !on_net {
            break;
        }
    }
    }
    if let Some(b) = best {
        return Ok(b);
    }
    let tip_b = to.out.map_or(to.at, |o| {
        crate::geom::add(to.at, crate::geom::scale(o, lead_b.max(size)))
    });
    let corners = vec![from, tip_b, to.at];
    let radii = route::radii_keeping_ends(&corners, bends.radius, keep, bends.hard);
    Ok((
        route::fillet_radii(&corners, &radii),
        vec!["no route found (a straight placeholder)".into()],
    ))
}

/// Which of a cable's other cores (`mates`) a core's run through `pts` runs into, both `size`
/// across. They leave the jacket touching: a hair less than touching is clear.
fn mates_met(pts: &[V3], size: f64, mates: &[(String, Vec<V3>)]) -> Vec<String> {
    mates
        .iter()
        .filter(|(_, run)| {
            pts.windows(2).any(|p| {
                run.windows(2)
                    .any(|q| crate::geom::segment_dist(p[0], p[1], q[0], q[1]) < 0.97 * size)
            })
        })
        .map(|m| m.0.clone())
        .collect()
}

/// Points along a plan (each piece's ends and a few between): to keep the next route off it.
fn plan_points(plan: &crate::route::Plan) -> Vec<V3> {
    let mut pts = Vec::new();
    for p in &plan.pieces {
        let n = ((p.length() / 2.0).ceil() as usize).max(1);
        for j in 0..n {
            pts.push(p.at(j as f64 / n as f64).0);
        }
    }
    if let Some(p) = plan.pieces.last() {
        pts.push(p.end());
    }
    pts
}

/// [`cut_center`] on the body named `body`, or, when it's no longer there under that name (a
/// strip cut it in pieces: "... (1)", "... (2)"), on whichever of its pieces has the cut.
fn cut_center_any(h: &mut dyn Host, body: &str, cut: &Cut) -> Result<V3> {
    let r = h.run("inspect.measure", &json!({"names_only": true}))?;
    let names: Vec<String> = r
        .get("bodies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|b| b.get("name").and_then(Value::as_str).map(String::from))
        .collect();
    if names.iter().any(|n| n == body) {
        return cut_center(h, body, cut);
    }
    let piece = format!("{body} (");
    for n in names.iter().filter(|n| n.starts_with(&piece)) {
        if let Ok(c) = cut_center(h, n, cut) {
            return Ok(c);
        }
    }
    Err(Error::unsupported(format!(
        "couldn't find where {body} was cut"
    )))
}

/// Where conductor `i` is on the cut: the center of its insulation's cut face.
fn cut_center(h: &mut dyn Host, body: &str, cut: &Cut) -> Result<V3> {
    let r = h.run("model.faces", &json!({"body": body}))?;
    let faces = r
        .get("faces")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    faces
        .iter()
        .filter_map(|f| {
            let n = point(f.get("plane_normal"))?;
            let c = point(f.get("centroid"))?;
            (dot(n, cut.n).abs() > 0.999 && dot(sub(c, cut.q), cut.n).abs() < 0.01).then_some(c)
        })
        .next()
        .ok_or_else(|| Error::unsupported(format!("couldn't find where {body} was cut")))
}

/// A solder cone: base center, axis (out of the base), radii, height.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cone {
    base: V3,
    axis: V3,
    radius: f64,
    top: f64,
    height: f64,
}

/// How a broken-out conductor ends at its terminal: where its run stops and which way it
/// arrives, the straight run it needs there, how much insulation comes off, its solder, and
/// the terminal's body (which the run goes into on purpose).
#[derive(Debug, Clone)]
struct Termination {
    end: crate::route::End,
    min_lead: f64,
    strip: f64,
    /// Its solder: the main cone first, then any fillet.
    cones: Vec<Cone>,
    body: Option<String>,
    /// A spade lug or a ferrule, crimped on the bare copper.
    fitting: Option<Fitting>,
}

/// A crimped fitting, sized from the conductor. Each is drawn as plain solids: a profile
/// sketch on a plane square to its axis (or on the contact's face), extruded.
#[derive(Debug, Clone)]
enum Fitting {
    /// A fork (spade) lug lying flat on the face, its slot round the stud at `stud` (on the
    /// face): its tongue on the face, its barrel round the copper. `back` points from the fork
    /// toward the cable, `n` out of the face.
    Spade {
        stud: V3,
        back: V3,
        n: V3,
        size: SpadeSize,
        lift: f64,
    },
    /// A bootlace ferrule: its tube over the copper from `tip` back along `axis` (toward the
    /// cable), its plastic collar over the end of the insulation.
    Ferrule {
        tip: V3,
        axis: V3,
        size: FerruleSize,
    },
}

/// A spade lug's sizes, mm.
#[derive(Debug, Clone, Copy)]
pub struct SpadeSize {
    pub stud: f64,
    pub tongue_width: f64,
    pub tongue_thick: f64,
    /// Tongue length behind the stud's center, and in front of it (to the fork's tips).
    pub behind: f64,
    pub ahead: f64,
    pub barrel_in: f64,
    pub barrel_out: f64,
    pub barrel_length: f64,
    /// The insulated boot over the barrel and the wire behind it: its outside radius, its
    /// length and color (red, blue, yellow by size, as insulated lugs are).
    pub boot_out: f64,
    pub boot_length: f64,
    pub boot_color: &'static str,
}

impl SpadeSize {
    /// For bare copper `d` across: the stud the gauge usually takes (#4, #6, #8, #10, 1/4"), a
    /// barrel that fits the copper, a tongue in proportion.
    /// For copper `d` on a screw of head radius `screw` (when known): the fork and tongue to
    /// the screw (a thick wire on a small terminal gets a small tongue, as lugs are made), the
    /// barrel and boot to the wire.
    pub fn fitted(d: f64, screw: Option<f64>) -> SpadeSize {
        let mut s = SpadeSize::for_copper(d);
        if let Some(r) = screw {
            let stud = s.stud.min((1.2 * r).max(2.5));
            s.stud = stud;
            s.tongue_width = (2.2 * stud - 1.0).max(2.0 * s.barrel_out + 0.6);
            s.behind = 1.6 * stud + 1.5;
            s.ahead = 1.1 * stud;
        }
        s
    }

    pub fn for_copper(d: f64) -> SpadeSize {
        let stud = match d {
            d if d <= 0.65 => 3.2,
            d if d <= 1.03 => 3.7,
            d if d <= 1.63 => 4.3,
            d if d <= 2.6 => 5.3,
            _ => 6.5,
        };
        let barrel_in = d / 2.0 + 0.1;
        let barrel_out = barrel_in + (0.12 * d + 0.15).max(0.25);
        let area = std::f64::consts::PI * d * d / 4.0;
        let boot_color = match area {
            a if a <= 1.5 => "#c62828",
            a if a <= 2.6 => "#2f63c4",
            _ => "#f2c40f",
        };
        let barrel_length = (3.5 * d).max(4.0);
        SpadeSize {
            stud,
            tongue_width: (2.2 * stud - 1.0).max(2.0 * barrel_out + 0.6),
            tongue_thick: (0.3 * d + 0.35).clamp(0.5, 1.5),
            // Its tongue runs out past the terminal's edge a little before the barrel.
            behind: 1.6 * stud + 1.5,
            ahead: 1.1 * stud,
            barrel_in,
            barrel_out,
            barrel_length,
            boot_out: (barrel_out + 0.6).max(d * 1.1 + 0.8),
            boot_length: barrel_length + (2.0 * d).max(3.0),
            boot_color,
        }
    }
}

/// A ferrule's sizes, mm, and its collar's color.
#[derive(Debug, Clone)]
pub struct FerruleSize {
    pub tube_in: f64,
    pub tube_out: f64,
    pub tube_length: f64,
    pub collar_in: f64,
    pub collar_out: f64,
    pub collar_length: f64,
    pub color: &'static str,
}

impl FerruleSize {
    /// For bare copper `d` across in insulation `di` across: the tube over the copper, its length
    /// and its collar's color by cross-section (DIN 46228-4 colors).
    pub fn for_copper(d: f64, di: f64) -> FerruleSize {
        let area = std::f64::consts::PI * d * d / 4.0;
        let (tube_length, color) = match area {
            a if a <= 0.3 => (6.0, "#8e5bb5"),
            a if a <= 0.6 => (8.0, "#f2f2f2"),
            a if a <= 0.85 => (8.0, "#9a9a9a"),
            a if a <= 1.2 => (8.0, "#c62828"),
            a if a <= 1.8 => (8.0, "#1c1c1c"),
            a if a <= 3.0 => (8.0, "#2f63c4"),
            a if a <= 5.0 => (10.0, "#9a9a9a"),
            a if a <= 7.5 => (12.0, "#f2c40f"),
            a if a <= 12.0 => (12.0, "#c62828"),
            _ => (18.0, "#2f63c4"),
        };
        let tube_in = d / 2.0 + 0.05;
        let collar_in = di / 2.0 + 0.05;
        FerruleSize {
            tube_in,
            tube_out: tube_in + (0.08 * d + 0.08).max(0.1),
            // Half the catalogue lengths: they read better at a cable's scale.
            tube_length: (tube_length / 2.0 - 2.0_f64).max(1.5),
            collar_in,
            collar_out: collar_in + 0.3,
            collar_length: (0.6 * di).max(1.5),
            color,
        }
    }
}

/// Copper sticking out past the far side of a through termination, and the gap kept between
/// the insulation and the face, mm.
const PROTRUDE: f64 = 1.0;
const GAP: f64 = 1.0;

/// The strips an end finished in place needs (jacket, insulation), mm: a ferrule's tube of bare
/// copper and its collar, or a little bare copper for solder.
pub fn in_place_strips(style: &str, section: &Section) -> (f64, f64) {
    let (d, di) = (2.0 * section.r_conductor, 2.0 * section.r_insulation);
    // Set lengths (for now, not the user's): solder, 1 mm of copper showing and the jacket 1.5 mm
    // further back; a ferrule, its tube's copper and 0.5 mm showing above it, the jacket 2 mm
    // back from that.
    match style {
        "crimp" => {
            let insulation = FerruleSize::for_copper(d, di).tube_length + 0.5;
            (insulation + 2.0, insulation)
        }
        // A spade: the copper in its barrel, the insulation into its boot, the jacket stopping
        // half a millimeter short of the boot.
        "spade" => {
            let s = SpadeSize::for_copper(d);
            (s.boot_length + 0.5, s.barrel_length)
        }
        _ => (1.0 + 1.5, 1.0),
    }
}

/// How far an end finished as `style` goes into its terminal past the face it was picked on: a
/// ferrule's tube (pushed in, its collar showing); nothing for solder (into its cup's face) or a
/// spade (on the face).
pub fn insert_depth(style: &str, section: &Section) -> f64 {
    match style {
        "crimp" => {
            FerruleSize::for_copper(2.0 * section.r_conductor, 2.0 * section.r_insulation)
                .tube_length
        }
        _ => 0.0,
    }
}

/// [`insert_depth`] for an end picked by `pick`, no deeper than there is room behind the point
/// picked: a terminal block picked at the mouth of its entry hole (or at the hole's bottom: its
/// end is moved to the mouth, see `entries::pick_end`) takes the ferrule's tube in, as far as the
/// hole goes; a plain face, none.
pub fn insert_depth_at(
    h: &mut dyn Host,
    style: &str,
    section: &Section,
    pick: Option<&Value>,
) -> Result<f64> {
    let depth = insert_depth(style, section);
    let Some(pick) =
        pick.filter(|p| depth > 0.0 && p.get("type").and_then(Value::as_str) == Some("face"))
    else {
        return Ok(depth);
    };
    let Some(body) = pick.get("body").and_then(Value::as_str) else {
        return Ok(depth);
    };
    let end = crate::entries::pick_end(h, pick)?;
    let Some(out) = end.out else { return Ok(depth) };
    // As far as there's room behind the face (a hole's depth), up to its tube.
    let pts: Vec<V3> = (1..=((depth / 0.5).ceil() as usize))
        .map(|i| sub(end.at, crate::geom::scale(out, 0.5 * i as f64 + 0.1)))
        .collect();
    let Ok(inside) = crate::mesh::classify(h, body, &pts) else {
        return Ok(depth);
    };
    let room = inside.iter().take_while(|x| !**x).count() as f64 * 0.5;
    Ok(depth.min(room))
}

/// How much straight an end pushed into its terminal (see [`insert_depth`]) still needs above the
/// face: the ferrule's collar and a little.
pub fn insert_min_lead(style: &str, section: &Section) -> f64 {
    match style {
        "crimp" => {
            FerruleSize::for_copper(2.0 * section.r_conductor, 2.0 * section.r_insulation)
                .collar_length
                + 0.5
        }
        _ => 0.0,
    }
}

/// How far above its contact's face a conductor runs straight into a termination of `style`
/// (copper `d`, insulation `di` across), before it may bend: where a placed end must leave room.
pub fn termination_rise(style: &str, d: f64, di: f64) -> f64 {
    match style {
        // A ferrule stands on the face: its tube and collar, then the insulation.
        "crimp" => {
            let f = FerruleSize::for_copper(d, di);
            f.tube_length + f.collar_length + di
        }
        // A lug lies on the face: the conductor comes down to its barrel.
        "spade" => SpadeSize::for_copper(d).barrel_out.max(di / 2.0) + di,
        // Solder: square into the face, a gap of bare copper, then the insulation.
        _ => GAP + di,
    }
}

#[allow(clippy::too_many_arguments)]
fn termination(
    h: &mut dyn Host,
    probe: &PartProbe,
    target: &Value,
    to: &crate::entries::WireEnd,
    from: V3,
    style: &str,
    section: &Section,
    insulation: f64,
    notes: &mut Vec<String>,
) -> Result<Termination> {
    use crate::geom::{add, scale, unit};
    let body = target.get("body").and_then(Value::as_str).map(String::from);
    if style == "route" {
        return Ok(Termination {
            end: crate::route::End {
                at: to.at,
                out: to.way(from),
            },
            min_lead: 0.0,
            strip: insulation,
            cones: Vec::new(),
            body: None,
            fitting: None,
        });
    }
    // The face's normal, out of it toward where the conductor comes from for a hole's axis.
    let n = to.way(from).ok_or_else(|| {
        Error::invalid(
            "conductor",
            "pick the contact's face (or a hole's edge) to terminate on, not a point",
        )
    })?;
    let (r_c, r_i) = (section.r_conductor, section.r_insulation);
    let p = to.at;
    match style {
        "spade" => {
            // Lying on the face: the fork round the screw nearest the point picked (else the
            // point), the barrel toward where the conductor comes from.
            let screw = match &body {
                Some(b) => crate::entries::screw_near(h, b, p, n)?,
                None => None,
            };
            let p = screw.map_or(p, |s| s.0);
            let toward = sub(from, p);
            let back =
                unit(sub(toward, scale(n, dot(toward, n)))).unwrap_or_else(|| square_frame(p, n).x);
            let size = SpadeSize::fitted(2.0 * r_c, screw.map(|s| s.1));
            // The barrel's axis: high enough that neither it nor the insulation coming to it
            // goes into the face.
            let lift = size.boot_out.max(r_i);
            let mouth = add(
                add(p, scale(back, size.behind + size.barrel_length)),
                scale(n, lift),
            );
            Ok(Termination {
                end: crate::route::End {
                    at: add(mouth, scale(back, -size.barrel_length)),
                    out: Some(back),
                },
                min_lead: size.barrel_length + GAP / 2.0 + 2.0 * r_i,
                strip: size.barrel_length + GAP / 2.0,
                cones: Vec::new(),
                body,
                fitting: Some(Fitting::Spade {
                    stud: p,
                    back,
                    n,
                    size,
                    lift,
                }),
            })
        }
        "crimp" => {
            // Square to the face (along a hole's axis, into it): its tip on the face, or pushed
            // into a hole (a terminal block's clamp) by its tube's length.
            let size = FerruleSize::for_copper(2.0 * r_c, 2.0 * r_i);
            let into = if to.either_way {
                0.9 * size.tube_length
            } else {
                0.0
            };
            let tip = add(p, scale(n, -into));
            Ok(Termination {
                end: crate::route::End {
                    at: tip,
                    out: Some(n),
                },
                min_lead: size.tube_length + size.collar_length + 2.0 * r_i,
                strip: size.tube_length,
                cones: Vec::new(),
                body: if to.either_way { None } else { body },
                fitting: Some(Fitting::Ferrule { tip, axis: n, size }),
            })
        }
        "solder" | "through" => {
            let t = match &body {
                Some(b) if probe.has(b) => thickness(h, b, p, n, r_i)?,
                _ => None,
            };
            let t = t.unwrap_or_else(|| {
                notes.push(
                    "couldn't measure the terminal's thickness (not a solid part): assumed 1.6 mm"
                        .into(),
                );
                1.6
            });
            // Square into the face, through, and out past the far side's solder cone; a small
            // fillet where it goes in.
            let out = PROTRUDE.max(3.0 * r_c);
            let far = Cone {
                base: add(p, scale(n, -t)),
                axis: scale(n, -1.0),
                radius: r_c + (2.5 * r_c).max(0.5),
                top: r_c * 1.1,
                height: 0.6 * out,
            };
            let near = Cone {
                base: p,
                axis: n,
                radius: r_c + (1.5 * r_c).max(0.35),
                top: r_c * 1.05,
                height: (0.6 * GAP).min(r_c.max(0.3)),
            };
            Ok(Termination {
                end: crate::route::End {
                    at: add(p, scale(n, -(t + out))),
                    out: Some(n),
                },
                min_lead: t + out + GAP + 2.0 * r_i,
                strip: t + out + GAP,
                cones: vec![far, near],
                body,
                fitting: None,
            })
        }
        "against" => {
            // Lying on the face, across its center, from the side the conductor comes from.
            let toward = sub(from, p);
            let along =
                unit(sub(toward, scale(n, dot(toward, n)))).unwrap_or_else(|| square_frame(p, n).x);
            let contact = (4.0 * 2.0 * r_c).max(3.0);
            let lift = add(p, scale(n, r_c));
            Ok(Termination {
                end: crate::route::End {
                    at: add(lift, scale(along, -contact / 2.0)),
                    out: Some(along),
                },
                min_lead: contact + GAP / 2.0 + r_i,
                strip: contact + GAP / 2.0,
                cones: vec![Cone {
                    base: p,
                    axis: n,
                    radius: contact / 2.0 + r_c,
                    top: 0.4 * r_c,
                    height: 2.0 * r_c + 0.3,
                }],
                body,
                fitting: None,
            })
        }
        other => Err(Error::invalid(
            "style",
            format!("unknown termination `{other}` (spade, solder or crimp)"),
        )),
    }
}

/// Draw a fitting: its solids, each extruded from a profile, named after the cable and
/// conductor ("Cable 1 spade 2", "Cable 1 ferrule 2 collar").
fn build_fitting(
    h: &mut dyn Host,
    tag: &str,
    i: usize,
    fit: &Fitting,
    features: &mut Vec<u64>,
) -> Result<Vec<crate::store::ExtraBody>> {
    use crate::geom::{add, cross, scale};
    let mut out = Vec::new();
    // A profile on the plane through `origin` square to `axis` (x along `x`), extruded `length`
    // along `axis`, picked at `pick` (plane coordinates).
    let mut extrude = |h: &mut dyn Host,
                       origin: V3,
                       axis: V3,
                       x: V3,
                       draw: &dyn Fn(&mut dyn Host) -> Result<()>,
                       pick: [f64; 2],
                       length: f64,
                       name: &str|
     -> Result<String> {
        let y = cross(axis, x);
        let pname = free_sketch_name(h, &format!("{name} profile"))?;
        let sk = h.run(
            "sketch.create",
            &json!({"plane": {"origin": origin, "x_dir": x, "y_dir": y}, "name": pname}),
        )?;
        let sketch = get_u64(&sk, "sketch", "sketch.create")?;
        features.push(sketch);
        draw(h)?;
        h.run("sketch.finish", &json!({}))?;
        hide_sketches(h, &[sketch])?;
        let r = h.run(
            "solid.extrude",
            &json!({"sketch": sketch, "profiles": [{"point": pick}], "exact_regions": true, "distance": length, "operation": "new", "name": name, "body_name": name}),
        )?;
        features.push(get_u64(&r, "feature", "solid.extrude")?);
        strings(&r, "created_bodies")
            .into_iter()
            .next()
            .ok_or_else(|| Error::reply("solid.extrude", format!("{name}: no body")))
    };
    let ring = |r_in: f64, r_out: f64| {
        move |h: &mut dyn Host| -> Result<()> {
            h.run(
                "sketch.circle.center",
                &json!({"center": [0.0, 0.0], "radius": r_out}),
            )?;
            h.run(
                "sketch.circle.center",
                &json!({"center": [0.0, 0.0], "radius": r_in}),
            )?;
            Ok(())
        }
    };
    match fit {
        Fitting::Spade {
            stud,
            back,
            n,
            size,
            lift,
        } => {
            let s = *size;
            let name = format!("{tag} spade {}", i + 1);
            // The tongue: on the face, the fork's slot open at its tip (ahead of the stud).
            let forward = scale(*back, -1.0);
            let side = cross(*n, forward);
            let len = s.behind + s.ahead;
            let center_x = (s.ahead - s.behind) / 2.0;
            let tongue = move |h: &mut dyn Host| -> Result<()> {
                h.run("sketch.rectangle.center", &json!({"center": [center_x, 0.0], "corner": [center_x + len / 2.0, s.tongue_width / 2.0]}))?;
                h.run(
                    "sketch.slot.center_to_center",
                    &json!({"p0": [0.0, 0.0], "p1": [s.ahead + s.stud, 0.0], "width": s.stud}),
                )?;
                Ok(())
            };
            // Picked behind the slot, inside the tongue.
            let pick = [-(s.behind + s.stud / 2.0) / 2.0 - s.stud / 4.0, 0.0];
            let plate = extrude(h, *stud, *n, forward, &tongue, pick, s.tongue_thick, &name)?;
            out.push(crate::store::ExtraBody {
                name: plate,
                conductor: i,
                lug: true,
                ..Default::default()
            });
            // The barrel, behind the tongue, round the copper; a neck under it to the tongue
            // when it sits above it.
            let start = add(add(*stud, scale(*back, s.behind)), scale(*n, *lift));
            let barrel = extrude(
                h,
                start,
                *back,
                side,
                &ring(s.barrel_in, s.barrel_out),
                [(s.barrel_in + s.barrel_out) / 2.0, 0.0],
                s.barrel_length,
                &format!("{name} barrel"),
            )?;
            out.push(crate::store::ExtraBody {
                name: barrel,
                conductor: i,
                lug: true,
                ..Default::default()
            });
            // Its boot: over the barrel and on back over the wire's insulation.
            let boot_in = s.barrel_out;
            let boot = extrude(
                h,
                start,
                *back,
                side,
                &ring(boot_in, s.boot_out),
                [(boot_in + s.boot_out) / 2.0, 0.0],
                s.boot_length,
                &format!("{name} boot"),
            )?;
            out.push(crate::store::ExtraBody {
                name: boot,
                conductor: i,
                collar: Some(s.boot_color.to_string()),
                ..Default::default()
            });
            let gap = lift - s.barrel_out;
            if gap > 0.02 {
                let w = s.barrel_out;
                let neck = move |h: &mut dyn Host| -> Result<()> {
                    h.run("sketch.rectangle.center", &json!({"center": [-(s.behind + s.barrel_length / 2.0), 0.0], "corner": [-s.behind, w]}))?;
                    Ok(())
                };
                let b = extrude(
                    h,
                    *stud,
                    *n,
                    forward,
                    &neck,
                    [-(s.behind + s.barrel_length / 2.0), 0.0],
                    gap + s.tongue_thick.min(0.2),
                    &format!("{name} neck"),
                )?;
                out.push(crate::store::ExtraBody {
                    name: b,
                    conductor: i,
                    lug: true,
                    ..Default::default()
                });
            }
        }
        Fitting::Ferrule { tip, axis, size } => {
            let name = format!("{tag} ferrule {}", i + 1);
            let x = square_frame(*tip, *axis).x;
            let tube = extrude(
                h,
                *tip,
                *axis,
                x,
                &ring(size.tube_in, size.tube_out),
                [(size.tube_in + size.tube_out) / 2.0, 0.0],
                size.tube_length,
                &name,
            )?;
            out.push(crate::store::ExtraBody {
                name: tube,
                conductor: i,
                lug: true,
                ..Default::default()
            });
            let start = add(*tip, scale(*axis, size.tube_length));
            let collar = extrude(
                h,
                start,
                *axis,
                x,
                &ring(size.collar_in, size.collar_out),
                [(size.collar_in + size.collar_out) / 2.0, 0.0],
                size.collar_length,
                &format!("{name} collar"),
            )?;
            out.push(crate::store::ExtraBody {
                name: collar,
                conductor: i,
                collar: Some(size.color.to_string()),
                ..Default::default()
            });
        }
    }
    Ok(out)
}

/// How thick a part is under a point of its face, along `-n`: the first run of material met
/// going in, tried at the point and beside it (a hole's center is empty). `None` when it never
/// meets any within 25 mm.
fn thickness(h: &mut dyn Host, body: &str, p: V3, n: V3, r: f64) -> Result<Option<f64>> {
    use crate::geom::{add, scale};
    const STEP: f64 = 0.1;
    let x = square_frame(p, n).x;
    for off in [0.0, 1.5 * r, 3.0 * r, 6.0 * r] {
        let start = add(p, scale(x, off));
        let pts: Vec<V3> = (0..250)
            .map(|k| add(start, scale(n, -(0.02 + STEP * k as f64))))
            .collect();
        let r = h.run(
            "inspect.classify_points",
            &json!({"body": body, "points": pts}),
        )?;
        let inside: Vec<bool> = r
            .get("results")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|x| x.get("class").and_then(Value::as_str) == Some("inside"))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(first) = inside.iter().position(|x| *x) {
            let last = inside[first..]
                .iter()
                .position(|x| !*x)
                .map_or(inside.len(), |k| first + k);
            return Ok(Some(0.02 + STEP * last as f64));
        }
    }
    Ok(None)
}

/// The orders to lay a cable's cores in: `first`, then its others (all of them for up to three
/// cores; for more, each core in turn moved to the front, and the reverse).
fn lay_orders(first: &[usize]) -> Vec<Vec<usize>> {
    let mut out = vec![first.to_vec()];
    let mut add = |o: Vec<usize>| {
        if !out.contains(&o) {
            out.push(o);
        }
    };
    add(first.iter().rev().copied().collect());
    for k in 0..first.len() {
        let mut o = first.to_vec();
        let x = o.remove(k);
        o.insert(0, x);
        add(o.clone());
        if first.len() == 3 {
            o.swap(1, 2);
            add(o);
        }
    }
    out
}

/// Each picked conductor's own route, from where it leaves the jacket to its terminal, swept as
/// its copper and insulation, the insulation stripped back `insulation` mm at the terminal.
#[allow(clippy::too_many_arguments)]
fn break_out(
    h: &mut dyn Host,
    rec: &CableRecord,
    names: &BTreeMap<String, String>,
    section: &Section,
    cut: &Cut,
    broken: &[usize],
    targets: &[Option<Value>],
    insulation: f64,
    style: &str,
    solder: bool,
    features: &mut Vec<u64>,
    notes: &mut Vec<String>,
) -> Result<Vec<crate::store::ExtraBody>> {
    use crate::route;
    // Out of the jacket: away from the cut, toward the end it was cut toward.
    let out = if dot(sub(cut.tip, cut.q), cut.n) >= 0.0 {
        cut.n
    } else {
        crate::geom::scale(cut.n, -1.0)
    };
    let size = 2.0 * section.r_insulation;
    let bends = route::Bends {
        radius: rec.spec.min_bend * size,
        hard: 0.55 * size,
    };
    let near: Vec<V3> = targets
        .iter()
        .flatten()
        .filter_map(|t| {
            crate::entries::pick_contact(h, t, targets)
                .ok()
                .map(|e| e.at)
        })
        .chain([cut.q])
        .collect();
    let probe = part_probe(h, &rec.tag, &near)?;
    let mut plans = Vec::new();
    let mut terms: BTreeMap<usize, Termination> = BTreeMap::new();
    let mut cores: Vec<(usize, V3, Termination)> = Vec::new();
    for &i in broken {
        let Some(target) = &targets[i] else { continue };
        let now = |b: &String| names.get(b).cloned().unwrap_or_else(|| b.clone());
        let from = cut_center_any(h, &now(&rec.bodies.insulation[i]), cut)?;
        let to = crate::entries::pick_contact(h, target, targets)?;
        let field = format!("conductor_{}", i + 1);
        if dist(from, to.at) < size {
            return Err(Error::invalid(
                &field,
                "its terminal is where it leaves the jacket",
            ));
        }
        let term = termination(
            h, &probe, target, &to, from, style, section, insulation, notes,
        )
        .map_err(|e| match e {
            Error::Invalid { reason, .. } => Error::invalid(&field, reason),
            other => other,
        })?;
        cores.push((i, from, term));
    }
    // The one whose terminal is nearest first: each of the rest then goes round it. When one
    // finds no clear way past those laid before it, they're laid in other orders, and the order
    // with the fewest runs into anything is kept.
    let mut first: Vec<usize> = (0..cores.len()).collect();
    first.sort_by(|a, b| {
        let far = |n: &usize| dist(cores[*n].1, cores[*n].2.end.at);
        far(a).total_cmp(&far(b))
    });
    let mut best: Option<(usize, Vec<(usize, route::Plan, Vec<String>)>)> = None;
    for order in lay_orders(&first) {
        // (Those laid already: in the way of the next.)
        let mut laid: Vec<(String, Vec<V3>, f64)> = Vec::new();
        let mut mates: Vec<(String, Vec<V3>)> = Vec::new();
        let mut runs = Vec::new();
        for n in order {
            let (i, from, term) = &cores[n];
            let (i, from) = (*i, *from);
            let field = format!("conductor_{}", i + 1);
            let mut probe_here = probe.without(term.body.as_deref());
            probe_here.cables.extend(laid.iter().cloned());
            let (plan, hits) = core_run(
                h,
                &mut probe_here,
                from,
                out,
                term.end,
                bends,
                size,
                term.min_lead,
                &mates,
            )
            .map_err(|e| match e {
                Error::Invalid { reason, .. } => Error::invalid(&field, reason),
                other => other,
            })?;
            // (The search keeps off them past where they all leave the jacket together,
            // touching; `mates` checks each run whole.)
            let name = format!("{} conductor {}", rec.tag, i + 1);
            let pts = plan_points(&plan);
            laid.push((
                name.clone(),
                pts.iter()
                    .copied()
                    .filter(|p| dist(*p, cut.q) > 1.5 * size + section.outside() / 2.0)
                    .collect(),
                size / 2.0,
            ));
            mates.push((name, pts));
            runs.push((n, plan, hits));
        }
        let bad: usize = runs.iter().map(|r| r.2.len()).sum();
        if best.as_ref().is_none_or(|b| bad < b.0) {
            best = Some((bad, runs));
        }
        if bad == 0 {
            break;
        }
    }
    for (n, plan, hits) in best.map(|b| b.1).unwrap_or_default() {
        let i = cores[n].0;
        if !hits.is_empty() {
            notes.push(format!(
                "conductor {}'s run passes through {}",
                i + 1,
                hits.join(", ")
            ));
        }
        plans.push((i, plan));
        terms.insert(i, cores[n].2.clone());
    }
    // Each run's last straight is drawn in two where its insulation ends (the strip its
    // termination needs): the insulation is swept only up to there, the copper all the way. No
    // cut to make, so nothing for SolidCraft to refuse where a run crosses the cut's plane.
    let mut stripped_at: BTreeSet<usize> = BTreeSet::new();
    for (i, plan) in plans.iter_mut() {
        let strip = terms.get(i).map_or(insulation, |t| t.strip);
        if strip <= 0.0 {
            continue;
        }
        if let Some(&crate::route::Piece::Line { a, b }) = plan.pieces.last() {
            let len = dist(a, b);
            if len > strip + 0.2 {
                let m = crate::geom::lerp(b, a, strip / len);
                let k = plan.pieces.len() - 1;
                plan.pieces[k] = crate::route::Piece::Line { a, b: m };
                plan.pieces.push(crate::route::Piece::Line { a: m, b });
                stripped_at.insert(*i);
            }
        }
    }
    let name = free_sketch_name(h, &format!("{} breakout", rec.tag))?;
    // Each run starts fixed where it leaves the jacket and keeps its lead into the terminal.
    let (sketch, drawn, run_fixed) = draw_plans(
        h,
        &name,
        &plans
            .iter()
            .map(|(_, p)| (p, [Fix::Point, Fix::Lead]))
            .collect::<Vec<_>>(),
    )?;
    features.push(sketch);
    let curves: Vec<(usize, Vec<PathPick>)> = plans.iter().map(|(i, _)| *i).zip(drawn).collect();
    let routes: Vec<(usize, V3)> = plans
        .iter()
        .map(|(i, p)| (*i, p.pieces[0].start()))
        .collect();
    notes.push(format!(
        "each broken-out conductor's run is in sketch \"{name}\""
    ));

    let mut out_bodies = Vec::new();
    for (i, picks) in curves {
        let mut sub_path = Path::resolve(h, &picks, false)?;
        // Each run starts where the conductor leaves the jacket: its end A is there.
        if let Some((_, start)) = routes.iter().find(|r| r.0 == i)
            && dist(sub_path.end(), *start) < dist(sub_path.start(), *start)
        {
            sub_path.reverse();
        }
        let f = {
            let start = plans
                .iter()
                .find(|(k, _)| *k == i)
                .map(|(_, p)| p.pieces[0].at(0.0))
                .unwrap_or((sub_path.start(), [1.0, 0.0, 0.0]));
            let frame = square_frame(start.0, start.1);
            let pname = free_sketch_name(
                h,
                &format!("{} conductor {} breakout profile", rec.tag, i + 1),
            )?;
            let sk = h.run("sketch.create", &json!({"plane": {"origin": frame.origin, "x_dir": frame.x, "y_dir": frame.y}, "name": pname}))?;
            let profile = get_u64(&sk, "sketch", "sketch.create")?;
            features.push(profile);
            let c = [0.0, 0.0];
            h.run(
                "sketch.circle.center",
                &json!({"center": c, "radius": section.r_conductor}),
            )?;
            if let Some((r_s, offs)) = &section.strands {
                for o in offs {
                    h.run(
                        "sketch.circle.center",
                        &json!({"center": [c[0] + o[0], c[1] + o[1]], "radius": r_s}),
                    )?;
                }
            }
            h.run(
                "sketch.circle.center",
                &json!({"center": c, "radius": section.r_insulation}),
            )?;
            h.run("sketch.finish", &json!({}))?;
            hide_sketches(h, &[profile])?;
            (profile, c)
        };
        let (profile, c) = f;
        let base = rec.bodies.insulation[i].clone();
        // The insulation's path: the run without its stripped last piece (when it was drawn so).
        let ins_path = if stripped_at.contains(&i) && picks.len() > 1 {
            let mut p = Path::resolve(h, &picks[..picks.len() - 1], false)?;
            if dist(p.start(), sub_path.start()) > dist(p.end(), sub_path.start()) {
                p.reverse();
            }
            Some(p)
        } else {
            None
        };
        let sweep = |h: &mut dyn Host,
                     picks: Vec<[f64; 2]>,
                     name: &str,
                     along: &Path|
         -> Result<(u64, Vec<String>)> {
            let mut args = json!({
                "sketch": profile,
                "profiles": picks.iter().map(|p| json!({"point": p})).collect::<Vec<_>>(),
                "exact_regions": true, "name": name, "body_name": name,
            });
            if let (Some(a), Some(p)) = (args.as_object_mut(), along.sweep_args().as_object()) {
                a.extend(p.clone());
            }
            let r = h.run("solid.sweep", &args)?;
            Ok((
                get_u64(&r, "feature", "solid.sweep")?,
                strings(&r, "created_bodies"),
            ))
        };
        let copper_picks: Vec<[f64; 2]> = match &section.strands {
            Some((_, offs)) => offs.iter().map(|o| [c[0] + o[0], c[1] + o[1]]).collect(),
            None => vec![c],
        };
        let (fc, copper) = sweep(
            h,
            copper_picks,
            &format!("{} conductor {} breakout", rec.tag, i + 1),
            &sub_path,
        )?;
        features.push(fc);
        let (fi, ins) = sweep(
            h,
            vec![[
                c[0] + (section.r_conductor + section.r_insulation) / 2.0,
                c[1],
            ]],
            &format!("{base} breakout"),
            ins_path.as_ref().unwrap_or(&sub_path),
        )?;
        features.push(fi);
        // Strip it at its terminal: as far as the termination needs (already, when its
        // insulation stops short of the last piece).
        let strip = terms.get(&i).map_or(insulation, |t| t.strip);
        let mut current: BTreeMap<String, String> =
            ins.iter().map(|b| (b.clone(), b.clone())).collect();
        if strip > 0.0 && ins_path.is_none() {
            if strip >= sub_path.length() {
                return Err(Error::invalid(
                    "insulation",
                    format!(
                        "conductor {}'s run is only {:.1} mm long",
                        i + 1,
                        sub_path.length()
                    ),
                ));
            }
            let cut = cut_plane(h, &sub_path, End::B, strip, &rec.tag, &run_fixed)?;
            let pieces = cut_back_keeping(
                h,
                &cut,
                &ins,
                &mut current,
                &mut BTreeMap::new(),
                2.0 * section.r_insulation,
                features,
                "terminal",
                false,
                None,
            )?;
            for (k, (_, b)) in pieces.into_iter().enumerate() {
                current.insert(format!("{base} breakout piece {}", k + 2), b);
            }
        }
        // (Its run, on its first piece of copper: for other cables to keep off.)
        let mut run = plans
            .iter()
            .find(|(k, _)| *k == i)
            .map(|(_, p)| plan_points(p))
            .unwrap_or_default();
        for b in copper {
            out_bodies.push(crate::store::ExtraBody {
                name: b,
                conductor: i,
                copper: true,
                solder: false,
                run_r: if run.is_empty() {
                    0.0
                } else {
                    section.r_insulation
                },
                run: std::mem::take(&mut run),
                ..Default::default()
            });
        }
        for b in current.into_values() {
            out_bodies.push(crate::store::ExtraBody {
                name: b,
                conductor: i,
                copper: false,
                solder: false,
                ..Default::default()
            });
        }
        // Its lug or ferrule.
        if let Some(fit) = terms.get(&i).and_then(|t| t.fitting.clone()) {
            out_bodies.extend(build_fitting(h, &rec.tag, i, &fit, features)?);
        }
        // Its solder (a soldered termination always has it; an older "through" or "against"
        // one as it was set).
        let soldered = solder || style == "solder";
        let cones = if soldered {
            terms.get(&i).map(|t| t.cones.clone()).unwrap_or_default()
        } else {
            Vec::new()
        };
        for (k, cone) in cones.iter().enumerate() {
            let name = if k == 0 {
                format!("{} solder {}", rec.tag, i + 1)
            } else {
                format!("{} solder {} fillet", rec.tag, i + 1)
            };
            let r = h.run(
                "solid.cone",
                &json!({"radius": cone.radius, "top_radius": cone.top, "height": cone.height, "base": cone.base, "axis": cone.axis, "operation": "new", "name": name, "body_name": name}),
            )?;
            features.push(get_u64(&r, "feature", "solid.cone")?);
            for b in strings(&r, "created_bodies") {
                out_bodies.push(crate::store::ExtraBody {
                    name: b,
                    conductor: i,
                    copper: false,
                    solder: true,
                    ..Default::default()
                });
            }
        }
    }
    Ok(out_bodies)
}

/// The `recolor` entry: a new color scheme (and jacket color) for every cable a picked body
/// belongs to.
pub fn recolor(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let picks = p
        .get("cables")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| Error::invalid("cables", "pick a body of each cable to recolor"))?;
    let scheme = match p.get("colors").and_then(Value::as_str).unwrap_or("keep") {
        "keep" => None,
        s => Some(
            crate::colors::Scheme::parse(s)
                .ok_or_else(|| Error::invalid("colors", format!("unknown color scheme `{s}`")))?,
        ),
    };
    let jacket_color = match p
        .get("jacket_color")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "scheme")
    {
        None => None,
        Some(c) => Some(crate::catalog::parse_color(c).ok_or_else(|| {
            Error::invalid(
                "jacket_color",
                format!("`{c}` is not a color: #rrggbb or a name like red, blue, black"),
            )
        })?),
    };
    let mut doc = Document::load(h)?;
    let mut tags: Vec<String> = Vec::new();
    for pick in picks {
        let body = pick
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::invalid("cables", "pick bodies of the cables"))?;
        let rec = doc.cables.iter().find(|c| c.owns(body)).ok_or_else(|| {
            Error::invalid(
                "cables",
                format!("`{body}` is not part of a cable made by CableCauldron"),
            )
        })?;
        if !tags.contains(&rec.tag) {
            tags.push(rec.tag.clone());
        }
    }
    let names = body_names(h)?;
    let mut colored = 0;
    for tag in &tags {
        let Some(rec) = doc.cables.iter_mut().find(|c| &c.tag == tag) else {
            continue;
        };
        if let Some(s) = scheme {
            rec.spec.scheme = s;
        }
        rec.spec.jacket_color = jacket_color.clone();
        let colors = rec.spec.insulation();
        let jacket_hex = rec
            .spec
            .jacket_color
            .clone()
            .unwrap_or_else(|| rec.spec.scheme.jacket(&rec.spec.awg).hex.to_string());
        if let Some(j) = &rec.bodies.jacket {
            rec.looks.insert(j.clone(), plastic_look(&jacket_hex));
        }
        for (i, b) in rec.bodies.insulation.iter().enumerate() {
            rec.looks.insert(b.clone(), plastic_look(colors[i].hex));
        }
        // Every body there now, under its name now: as recorded, else as first made, else the
        // pieces SolidCraft named after it ("Cable 1 jacket (2)") when it was cut.
        let mut looks = BTreeMap::new();
        for (orig, look) in &rec.looks {
            let now = rec.current(orig);
            let found: Vec<String> = if names.contains(&now) {
                vec![now]
            } else if names.contains(orig) {
                vec![orig.clone()]
            } else {
                let piece = format!("{orig} (");
                names
                    .iter()
                    .filter(|n| n.starts_with(&piece))
                    .cloned()
                    .collect()
            };
            for b in found {
                looks.insert(b, look.clone());
            }
        }
        for e in &rec.strip.extra {
            if names.contains(&e.name) {
                // (A piece of the cable's own jacket or insulation: colored as that is now.)
                // (Saved before pieces knew what they were cut from: by name, "Cable 1 jacket (2)".)
                let of = e.of.clone().or_else(|| {
                    rec.looks
                        .keys()
                        .find(|o| e.name == **o || e.name.starts_with(&format!("{o} (")))
                        .cloned()
                });
                let look = of
                    .as_ref()
                    .and_then(|o| rec.looks.get(o))
                    .cloned()
                    .unwrap_or_else(|| extra_look(e, &colors));
                looks.insert(e.name.clone(), look);
            }
        }
        if looks.is_empty() {
            return Err(Error::invalid(
                "cables",
                format!(
                    "none of {tag}'s bodies are in the design under the names it knows: press Apply with nothing noted (or apply its Cable dialog) to build it again"
                ),
            ));
        }
        colored += looks.len();
        // In the cable's own component, as when it was built.
        let place = Place::enter(h, rec.component)?;
        assign_looks(h, &looks)?;
        if let Some(place) = place {
            place.leave(h)?;
        }
    }
    doc.save(h)?;
    Ok(
        json!({"cables": tags, "colors": scheme.map(|s| s.id()), "jacket_color": jacket_color, "bodies": colored}),
    )
}

/// How a body a termination or breakout added looks: solder, copper, a lug's tinned metal, a
/// ferrule's collar in its size's color, or its conductor's insulation.
/// A cut `d` mm in from `end`, along the route as drawn (its curves evaluated), square to it.
/// None when the route can't be read or isn't that long.
fn curve_cut(h: &mut dyn Host, rec: &CableRecord, end: End, d: f64) -> Result<Option<Cut>> {
    let Ok(picks) = route_as_drawn(h, &rec.path) else {
        return Ok(None);
    };
    let ids: BTreeSet<u64> = picks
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
    // The route's pieces joined end to end, end A first.
    let mut pieces: Vec<Vec<V3>> = picks
        .iter()
        .filter_map(|p| {
            if let PathPick::Curve(r) = p {
                sketches
                    .get(&r.sketch)
                    .map(|sk| crate::path::curve_points(sk, r))
            } else {
                None
            }
        })
        .filter(|v| v.len() >= 2)
        .collect();
    let Some(a) = rec.end_a else { return Ok(None) };
    let mut line: Vec<V3> = Vec::new();
    // Where one piece meets the next, as points on the line.
    let mut joints: Vec<V3> = Vec::new();
    while !pieces.is_empty() {
        let at = line.last().copied().unwrap_or(a);
        let (k, flip) = pieces
            .iter()
            .enumerate()
            .map(|(k, p)| (k, dist(p[0], at), dist(*p.last().expect("points"), at)))
            .map(|(k, s, e)| if s <= e { (k, false, s) } else { (k, true, e) })
            .min_by(|x, y| x.2.total_cmp(&y.2))
            .map(|(k, f, _)| (k, f))
            .expect("pieces");
        let mut p = pieces.remove(k);
        if flip {
            p.reverse();
        }
        if !line.is_empty() {
            joints.push(p[0]);
        }
        line.extend(p);
    }
    line.dedup_by(|x, y| dist(*x, *y) < 1e-9);
    if end == End::B {
        line.reverse();
    }
    let tip = line[0];
    // (Not right where a straight meets a bend: the sweep has an edge there, and a cut lying on
    // it can't split the body. Half a millimeter on.)
    let mut d = d;
    {
        let mut acc = 0.0;
        for w in line.windows(2) {
            if joints.iter().any(|j| dist(*j, w[0]) < 1e-6) && (acc - d).abs() < 0.3 {
                d = acc + 0.5;
                break;
            }
            acc += dist(w[0], w[1]);
        }
    }
    let mut along = 0.0;
    for w in line.windows(2) {
        let l = dist(w[0], w[1]);
        if along + l >= d && l > 1e-9 {
            let t = (d - along) / l;
            let q = crate::geom::lerp(w[0], w[1], t);
            let n = crate::geom::unit(sub(w[1], w[0])).unwrap_or([1.0, 0.0, 0.0]);
            return Ok(Some(Cut {
                q,
                n,
                tip,
                d,
                plane: None,
            }));
        }
        along += l;
    }
    Ok(None)
}

/// An end finished where it is: a ferrule, or a solder joint, on each conductor's bare end, on
/// the face the cable arrives at (named "Cable 1 end A ferrule 1"...).
#[allow(clippy::too_many_arguments)]
fn fit_in_place(
    h: &mut dyn Host,
    rec: &CableRecord,
    path: &Path,
    end: End,
    style: &str,
    section: &Section,
    current: &BTreeMap<String, String>,
    features: &mut Vec<u64>,
) -> Result<Vec<crate::store::ExtraBody>> {
    use crate::geom::{add, scale};
    let tip = path.endpoint(end);
    // Into the cable from its end.
    let inward = crate::geom::unit(sub(path.point_near(end, path.length().min(2.0) / 2.0), tip))
        .unwrap_or([1.0, 0.0, 0.0]);
    let cut = Cut {
        q: tip,
        n: inward,
        tip,
        d: 0.0,
        plane: None,
    };
    let label = format!("{} end {}", rec.tag, if end == End::A { "A" } else { "B" });
    let mut out = Vec::new();
    for (i, copper) in rec.bodies.conductors.iter().enumerate() {
        let Some(first) = copper.first() else {
            continue;
        };
        let body = current.get(first).cloned().unwrap_or_else(|| first.clone());
        // The copper's own end face: where it is and which way it faces (square to the part's
        // face, as the cable leaves it), whatever the route's sketch says.
        let (center, inward) = match copper_end(
            h,
            &body,
            tip,
            section
                .centers
                .iter()
                .map(|c| c[0].hypot(c[1]))
                .fold(0.0, f64::max)
                + section.r_insulation
                + 1.0,
        ) {
            Some((c, n)) => (c, scale(n, -1.0)),
            None => (
                if rec.bodies.conductors.len() == 1 {
                    tip
                } else {
                    cut_center(h, &body, &cut).unwrap_or(tip)
                },
                inward,
            ),
        };
        match style {
            "crimp" => {
                let size =
                    FerruleSize::for_copper(2.0 * section.r_conductor, 2.0 * section.r_insulation);
                out.extend(build_fitting(
                    h,
                    &label,
                    i,
                    &Fitting::Ferrule {
                        tip: center,
                        axis: inward,
                        size,
                    },
                    features,
                )?);
            }
            "spade" => {
                // The lug the end was placed for (insert: `spade_end`): its barrel round this
                // copper, its tongue on the face under the screw.
                let pick = if end == End::A {
                    rec.ends.first()
                } else {
                    rec.ends.last()
                };
                let n = pick
                    .and_then(|p| point(p.get("face_out")))
                    .unwrap_or([0.0, 0.0, 1.0]);
                let screw = pick
                    .and_then(|p| p.get("screw"))
                    .and_then(Value::as_f64)
                    .filter(|r| *r > 0.0);
                let size = SpadeSize::fitted(2.0 * section.r_conductor, screw);
                let lift = size.boot_out.max(section.r_insulation);
                let back = inward;
                let stud = sub(sub(center, scale(back, size.behind)), scale(n, lift));
                out.extend(build_fitting(
                    h,
                    &label,
                    i,
                    &Fitting::Spade {
                        stud,
                        back,
                        n,
                        size,
                        lift,
                    },
                    features,
                )?);
            }
            _ => {
                // Soldered into the face: the copper goes on into it, and the joint sits round it
                // from inside the face out.
                let r_c = section.r_conductor;
                let into = (2.0 * r_c).max(1.5);
                let out_ = scale(inward, -1.0);
                let pin = format!("{label} lead-in {}", i + 1);
                let r = h.run(
                    "solid.cone",
                    &json!({"radius": r_c, "top_radius": r_c, "height": into, "base": center, "axis": out_, "operation": "new", "name": pin, "body_name": pin}),
                )?;
                features.push(get_u64(&r, "feature", "solid.cone")?);
                for b in strings(&r, "created_bodies") {
                    out.push(crate::store::ExtraBody {
                        name: b,
                        conductor: i,
                        copper: true,
                        solder: false,
                        ..Default::default()
                    });
                }
                let name = format!("{label} solder {}", i + 1);
                let sink = 0.6 * into;
                let r = h.run(
                    "solid.cone",
                    &json!({"radius": r_c + (2.0 * r_c).max(0.4), "top_radius": r_c * 1.1, "height": sink + (1.5 * r_c).max(0.6), "base": add(center, scale(out_, sink)), "axis": inward, "operation": "new", "name": name, "body_name": name}),
                )?;
                features.push(get_u64(&r, "feature", "solid.cone")?);
                for b in strings(&r, "created_bodies") {
                    out.push(crate::store::ExtraBody {
                        name: b,
                        conductor: i,
                        copper: false,
                        solder: true,
                        ..Default::default()
                    });
                }
            }
        }
    }
    Ok(out)
}

/// A conductor's flat end face near `near` (within `reach` mm): its center and outward normal.
fn copper_end(h: &mut dyn Host, body: &str, near: V3, reach: f64) -> Option<(V3, V3)> {
    let r = h.run("model.faces", &json!({"body": body})).ok()?;
    let v3 = |v: &Value| -> Option<V3> {
        let a = v.as_array()?;
        Some([
            a.first()?.as_f64()?,
            a.get(1)?.as_f64()?,
            a.get(2)?.as_f64()?,
        ])
    };
    r.get("faces")?
        .as_array()?
        .iter()
        .filter_map(|f| Some((v3(f.get("centroid")?)?, v3(f.get("plane_normal")?)?)))
        .map(|(c, n)| (dist(c, near), c, n))
        .filter(|(d, _, _)| *d <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, c, n)| (c, n))
}

fn extra_look(e: &crate::store::ExtraBody, colors: &[crate::colors::Color]) -> Look {
    if e.solder {
        solder_look()
    } else if e.copper {
        copper_look()
    } else if e.lug {
        tin_look()
    } else if let Some(c) = &e.collar {
        plastic_look(c)
    } else {
        plastic_look(colors[e.conductor].hex)
    }
}

/// For samples: is a flat variant worth showing.
pub fn shapes_for(t: crate::catalog::CableType) -> Vec<Shape> {
    if t.can_be_flat() {
        vec![Shape::Round, Shape::Flat]
    } else {
        vec![Shape::Round]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stations of five along x from 0 to `len`, `step` apart, radius 1 (as route::probe_points).
    fn stations(len: f64, step: f64) -> Vec<V3> {
        let n = (len / step) as usize;
        (0..=n)
            .flat_map(|k| {
                let x = k as f64 * step;
                [
                    [x, 0.0, 0.0],
                    [x, 0.9, 0.0],
                    [x, 0.0, 0.9],
                    [x, -0.9, 0.0],
                    [x, 0.0, -0.9],
                ]
            })
            .collect()
    }

    #[test]
    fn a_cables_cores_are_laid_in_every_order_and_kept_apart() {
        assert_eq!(lay_orders(&[0]), vec![vec![0]]);
        assert_eq!(lay_orders(&[1, 0]), vec![vec![1, 0], vec![0, 1]]);
        let three: BTreeSet<Vec<usize>> = lay_orders(&[2, 0, 1]).into_iter().collect();
        assert_eq!(three.len(), 6);
        assert_eq!(lay_orders(&[2, 0, 1])[0], vec![2, 0, 1]);
        assert!(lay_orders(&[0, 1, 2, 3, 4]).len() <= 6);
        // Two cores leave the jacket touching, side by side: clear; one turning down through
        // the other: not.
        let laid = vec![("blue".to_string(), vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0]])];
        let beside = [[0.0, 0.0, 4.0], [20.0, 0.0, 4.0]];
        assert!(mates_met(&beside, 4.0, &laid).is_empty());
        let down = [[0.0, 0.0, 4.0], [10.0, 0.0, 4.0], [10.0, 0.0, -20.0]];
        assert_eq!(mates_met(&down, 4.0, &laid), vec!["blue".to_string()]);
    }

    #[test]
    fn a_thin_part_between_stations_is_found_on_the_second_look() {
        // A 0.8 mm pin at x = 10.1..10.9: no station of a 2 mm step lands in it.
        let pin = ("Pin".to_string(), [10.1, -3.0, -3.0], [10.9, 3.0, 3.0]);
        let coarse = stations(30.0, 2.0);
        assert!(!coarse.iter().any(|p| p[0] > 10.1 && p[0] < 10.9));
        let fine = refine(&coarse, 0.4, std::slice::from_ref(&pin));
        assert!(
            fine.iter().any(|p| p[0] > 10.1 && p[0] < 10.9),
            "refined points land in the pin"
        );
        // Only near the part: none far from its box.
        assert!(fine.iter().all(|p| p[0] > 7.0 && p[0] < 14.0));
    }

    #[test]
    fn another_cable_in_the_way_is_a_hit() {
        let probe = PartProbe {
            bodies: Vec::new(),
            detailed: BTreeSet::new(),
            channels: Vec::new(),
            bunched: BTreeSet::new(),
            cables: vec![
                (
                    "Cable 1".into(),
                    vec![[15.0, -20.0, 0.0], [15.0, 20.0, 0.0]],
                    1.0,
                ),
                (
                    "Cable 2".into(),
                    vec![[15.0, 10.0, 5.0], [15.0, 10.0, 40.0]],
                    1.0,
                ),
            ],
            known: None,
        };
        // Crosses Cable 1 square; passes Cable 2 by 5 mm.
        assert_eq!(
            probe.cable_hits(&stations(30.0, 0.5)),
            vec!["Cable 1".to_string()]
        );
    }

    use crate::geom::{V3, cross, dist, dot, norm, sub};
    use crate::route::{Bends, End, plan_with};

    /// The turn at each inside point of a polyline, radians.
    fn turns(q: &[V3]) -> Vec<f64> {
        q.windows(3)
            .map(|w| {
                let (a, b) = (sub(w[1], w[0]), sub(w[2], w[1]));
                (dot(a, b) / (norm(a) * norm(b))).clamp(-1.0, 1.0).acos()
            })
            .collect()
    }

    /// Points along the clamped uniform cubic B-spline over `q`.
    fn bspline(q: &[V3], per: usize) -> Vec<V3> {
        let n = q.len();
        let mut knots = vec![0.0; 4];
        let inner = n - 4;
        knots.extend((1..=inner).map(|k| k as f64 / (inner + 1) as f64));
        knots.extend([1.0; 4]);
        let basis = |i: usize, t: f64| -> f64 {
            // Cox-de Boor, degree 3.
            fn b(k: &[f64], i: usize, p: usize, t: f64) -> f64 {
                if p == 0 {
                    let last = t >= 1.0 && k[i + 1] >= 1.0 && k[i] < 1.0;
                    return if (k[i] <= t && t < k[i + 1]) || last {
                        1.0
                    } else {
                        0.0
                    };
                }
                let l = if k[i + p] > k[i] {
                    (t - k[i]) / (k[i + p] - k[i]) * b(k, i, p - 1, t)
                } else {
                    0.0
                };
                let r = if k[i + p + 1] > k[i + 1] {
                    (k[i + p + 1] - t) / (k[i + p + 1] - k[i + 1]) * b(k, i + 1, p - 1, t)
                } else {
                    0.0
                };
                l + r
            }
            b(&knots, i, 3, t)
        };
        (0..=per * n)
            .map(|s| {
                let t = s as f64 / (per * n) as f64;
                let mut p = [0.0; 3];
                for (i, c) in q.iter().enumerate() {
                    let w = basis(i, t);
                    for k in 0..3 {
                        p[k] += w * c[k];
                    }
                }
                p
            })
            .collect()
    }

    /// The smallest radius through three neighboring samples.
    fn tightest(pts: &[V3]) -> f64 {
        pts.windows(3)
            .filter_map(|w| {
                let (a, b, c) = (dist(w[0], w[1]), dist(w[1], w[2]), dist(w[0], w[2]));
                let area2 = norm(cross(sub(w[1], w[0]), sub(w[2], w[0])));
                (area2 > 1e-12).then(|| a * b * c / (2.0 * area2))
            })
            .fold(f64::INFINITY, f64::min)
    }

    #[test]
    fn the_spline_keeps_the_bend_and_a_control_net_that_sweeps() {
        // A cable 6 mm across (bends of 12 mm), a U turn and a right angle.
        let size = 6.0;
        let bends = Bends {
            radius: 2.0 * size,
            hard: 0.55 * size,
        };
        let probe = &mut |_: &[V3]| Ok(Vec::new());
        for (a, b) in [
            (
                End {
                    at: [0.0; 3],
                    out: Some([0.0, 0.0, 1.0]),
                },
                End {
                    at: [40.0, 0.0, 0.0],
                    out: Some([0.0, 0.0, 1.0]),
                },
            ),
            (
                End {
                    at: [0.0; 3],
                    out: Some([1.0, 0.0, 0.0]),
                },
                End {
                    at: [60.0, 50.0, 0.0],
                    out: Some([0.0, -1.0, 0.0]),
                },
            ),
        ] {
            let (plan, _) = plan_with(a, b, &[], bends, size, [10.0, 10.0], probe).unwrap();
            let q = super::spline_points(&plan.pieces, bends.radius, 3.0 * bends.radius);
            // No sharp turn anywhere in the control net, and each stretch longer than the
            // jacket's radius takes off it at both ends where it turns (so an offset net by the
            // jacket's radius never doubles back).
            let t = turns(&q);
            // (Square corners in the net are fine: each bend is its corner and the points either
            // side of it.)
            assert!(t.iter().all(|x| *x <= 46.0_f64.to_radians()), "{t:?}");
            let r = size / 2.0;
            for (i, w) in q.windows(2).enumerate() {
                let ta = if i == 0 { 0.0 } else { t[i - 1] };
                let tb = t.get(i).copied().unwrap_or(0.0);
                assert!(
                    dist(w[0], w[1]) > r * ((ta / 2.0).tan() + (tb / 2.0).tan()),
                    "stretch {i}"
                );
            }
            // The curve bends no tighter than about the planned radius.
            let tight = tightest(&bspline(&q, 30));
            assert!(tight > 0.7 * bends.radius, "{tight} vs {}", bends.radius);
        }
    }
}
