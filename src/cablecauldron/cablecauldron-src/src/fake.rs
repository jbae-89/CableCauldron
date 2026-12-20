//! A stand-in for SolidCraft in native tests: just enough of the commands the plugin calls,
//! for cables on straight paths, to check the plugin's own logic end to end (which piece is the
//! stub, what gets colored, what a re-strip deletes). It does not check SolidCraft itself.

use crate::geom::{Frame, V2, V3, add, cross, dist, dist2, dot, lerp, scale, sub, unit};
use crate::host::{Error, Host, Result};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::f64::consts::PI;

#[derive(Debug, Clone)]
enum Shape2 {
    Circle { c: V2, r: f64 },
    Slot { p0: V2, p1: V2, w: f64 },
}

impl Shape2 {
    fn area(&self) -> f64 {
        match self {
            Shape2::Circle { r, .. } => PI * r * r,
            Shape2::Slot { p0, p1, w } => dist2(*p0, *p1) * w + PI * (w / 2.0).powi(2),
        }
    }
    fn center(&self) -> V2 {
        match self {
            Shape2::Circle { c, .. } => *c,
            Shape2::Slot { p0, p1, .. } => [(p0[0] + p1[0]) / 2.0, (p0[1] + p1[1]) / 2.0],
        }
    }
    fn seg_dist(&self, p: V2) -> f64 {
        match self {
            Shape2::Circle { c, .. } => dist2(*c, p),
            Shape2::Slot { p0, p1, .. } => {
                let d = [p1[0] - p0[0], p1[1] - p0[1]];
                let l2 = d[0] * d[0] + d[1] * d[1];
                let t = if l2 > 0.0 {
                    (((p[0] - p0[0]) * d[0] + (p[1] - p0[1]) * d[1]) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                dist2([p0[0] + t * d[0], p0[1] + t * d[1]], p)
            }
        }
    }
    fn radius(&self) -> f64 {
        match self {
            Shape2::Circle { r, .. } => *r,
            Shape2::Slot { w, .. } => w / 2.0,
        }
    }
    fn contains(&self, p: V2) -> bool {
        self.seg_dist(p) < self.radius()
    }
    /// Whether circle `o` lies inside this shape.
    fn holds(&self, o: &Shape2) -> bool {
        match o {
            Shape2::Circle { c, r } => {
                self.seg_dist(*c) + r <= self.radius() + 1e-12 && self.area() > o.area()
            }
            Shape2::Slot { .. } => false,
        }
    }
}

#[derive(Debug, Clone)]
struct Sketch {
    frame: Frame,
    shapes: Vec<Shape2>,
    wires: Vec<(String, V3, V3, usize)>,
    curves: Vec<Value>,
    points: Vec<Value>,
}

/// A body: a prism along the straight path from `s0` to `s1` mm, its section's area and the
/// section centroid's world offset from the path.
#[derive(Debug, Clone)]
pub struct Body {
    pub s0: f64,
    pub s1: f64,
    pub area: f64,
    pub offset: V3,
    /// Its path's start and unit direction.
    pub o: V3,
    pub d: V3,
    /// A hole down its middle (insulation, a round jacket), mm: classify_points' inside test.
    pub hole: f64,
}

#[derive(Debug, Clone)]
struct Feature {
    id: u64,
    /// The bodies before it, when it changed bodies.
    before: Option<BTreeMap<String, Body>>,
}

pub struct Fake {
    next: u64,
    sketches: BTreeMap<u64, Sketch>,
    planes: BTreeMap<u64, Frame>,
    active: Option<u64>,
    pub bodies: BTreeMap<String, Body>,
    features: Vec<Feature>,
    groups: BTreeMap<u64, Vec<u64>>,
    storage: Option<Value>,
    pub calls: Vec<(String, Value)>,
    pub looks: BTreeMap<String, String>,
    pub materials: BTreeMap<String, String>,
    pub forms: Vec<(String, Value)>,
    /// Which split piece keeps the body's name: alternated, so the plugin can't rely on it.
    flip: bool,
    pub model_edges: BTreeMap<String, Value>,
    pub model_faces: BTreeMap<String, Value>,
    three_d: std::collections::BTreeSet<u64>,
    /// Each 3D spline's fit points.
    pub splines: BTreeMap<(u64, String), Vec<V3>>,
    /// Components by id (0 is the design) and the active one.
    pub components: BTreeMap<u64, String>,
    pub active_component: u64,
    /// Which component each feature and body was made in.
    pub made_in: BTreeMap<String, u64>,
    /// Parts: boxes by name (min, max corners), solid and exactly modeled.
    pub boxes: BTreeMap<String, (V3, V3)>,
    /// A mesh part, which `inspect.classify_points` refuses.
    pub meshes: BTreeMap<String, (V3, V3)>,
    /// Name a multi-region sweep's bodies in reverse (to test the plugin's check).
    pub misname: bool,
    /// The Cables panel's data, as last set; whether it was asked to show.
    pub panel: BTreeMap<String, Value>,
    /// Times every body in the design was listed or measured (slow in a big design).
    pub measured_everything: usize,
    /// The user's own settings (user storage), and the open design's id.
    pub user: BTreeMap<String, Value>,
    pub design: String,
    pub panel_shown: bool,
    /// What's selected in the design: body names.
    pub selection: Vec<String>,
    /// Faces and edges selected (as `document.inspect` lists them).
    pub selected: Vec<Value>,
    /// Sketches hidden.
    pub hidden_sketches: std::collections::BTreeSet<u64>,
    /// Control-point splines' control points.
    pub control: BTreeMap<(u64, String), Vec<V3>>,
    /// Fixed 3D points: sketch, where.
    pub fixed: Vec<(u64, V3)>,
    /// Tangent constraints: sketch, line, arc.
    pub tangents: Vec<(u64, String, String)>,
    /// Construction planes' names, and those hidden.
    pub plane_names: BTreeMap<u64, String>,
    pub hidden: std::collections::BTreeSet<String>,
    /// 3D arcs drawn: sketch, curve → (center, radius, sweep in degrees).
    pub arcs: BTreeMap<(u64, String), (V3, f64, f64)>,
}

impl Fake {
    pub fn new() -> Fake {
        Fake {
            next: 1,
            sketches: BTreeMap::new(),
            planes: BTreeMap::new(),
            active: None,
            bodies: BTreeMap::new(),
            features: Vec::new(),
            groups: BTreeMap::new(),
            storage: None,
            calls: Vec::new(),
            looks: BTreeMap::new(),
            materials: BTreeMap::new(),
            forms: Vec::new(),
            flip: false,
            model_edges: BTreeMap::new(),
            model_faces: BTreeMap::new(),
            three_d: Default::default(),
            splines: BTreeMap::new(),
            components: BTreeMap::from([(0, "Design".to_string())]),
            active_component: 0,
            made_in: BTreeMap::new(),
            boxes: BTreeMap::new(),
            plane_names: BTreeMap::new(),
            tangents: Vec::new(),
            fixed: Vec::new(),
            control: BTreeMap::new(),
            hidden_sketches: Default::default(),
            panel: BTreeMap::new(),
            panel_shown: false,
            measured_everything: 0,
            user: BTreeMap::new(),
            design: "design-1".into(),
            selection: Vec::new(),
            selected: Vec::new(),
            misname: false,
            hidden: Default::default(),
            meshes: BTreeMap::new(),
            arcs: BTreeMap::new(),
        }
    }

    fn id(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }

    /// A sketch holding straight 3D lines; returns its id.
    pub fn add_lines(&mut self, lines: &[(&str, V3, V3)]) -> u64 {
        let id = self.id();
        self.features.push(Feature { id, before: None });
        let frame = Frame {
            origin: [0.0; 3],
            x: [1.0, 0.0, 0.0],
            y: [0.0, 1.0, 0.0],
        };
        let wires = lines
            .iter()
            .map(|(n, a, b)| (n.to_string(), *a, *b, 2))
            .collect();
        self.sketches.insert(
            id,
            Sketch {
                frame,
                shapes: vec![],
                wires,
                curves: vec![],
                points: vec![],
            },
        );
        id
    }

    pub fn edits(&self) -> usize {
        self.calls
            .iter()
            .filter(|(c, _)| !READS.contains(&c.as_str()))
            .count()
    }

    pub fn storage(&self) -> Option<&Value> {
        self.storage.as_ref()
    }

    /// A path piece's ends: a sketch wire, or `{"edge": point}` on a body's edge from `model_edges`.
    fn piece(&self, v: &Value) -> Result<(V3, V3)> {
        if let Some(at) = v.get("edge") {
            return self.edge_at(&arr3(at));
        }
        self.wire(v)
    }

    fn edge_at(&self, at: &V3) -> Result<(V3, V3)> {
        for list in self.model_edges.values() {
            for e in list["edges"].as_array().unwrap() {
                if dist(arr3(&e["mid"]), *at) < 1e-6 {
                    return Ok((arr3(&e["start"]), arr3(&e["end"])));
                }
            }
        }
        Err(bad("fake", format!("no edge at {at:?}")))
    }

    fn wire(&self, v: &Value) -> Result<(V3, V3)> {
        let sk = v["sketch"]
            .as_u64()
            .ok_or_else(|| Error::reply("fake", "path without sketch"))?;
        let c = v["curve"].as_str().unwrap_or("");
        let s = self
            .sketches
            .get(&sk)
            .ok_or_else(|| Error::reply("fake", format!("no sketch {sk}")))?;
        s.wires
            .iter()
            .find(|w| w.0 == c)
            .map(|w| (w.1, w.2))
            .ok_or_else(|| Error::reply("fake", format!("no curve {c}")))
    }

    fn com(&self, b: &Body) -> V3 {
        add(add(b.o, scale(b.d, (b.s0 + b.s1) / 2.0)), b.offset)
    }

    fn snapshot(&mut self, id: u64) {
        let before = Some(self.bodies.clone());
        self.features.push(Feature { id, before });
    }
}

const READS: &[&str] = &[
    "view.pick",
    "sketch.inspect",
    "inspect.measure",
    "storage.get",
    "material.list",
    "document.inspect",
    "model.edges",
    "model.faces",
    "model.mesh",
    "timeline.inspect",
];

fn arr3(v: &Value) -> V3 {
    [
        v[0].as_f64().unwrap(),
        v[1].as_f64().unwrap(),
        v[2].as_f64().unwrap(),
    ]
}
fn arr2(v: &Value) -> V2 {
    [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
}
fn bad(c: &str, why: impl Into<String>) -> Error {
    Error::reply(c, why)
}

fn v3_of(v: &Value) -> V3 {
    std::array::from_fn(|k| v[k].as_f64().unwrap_or(0.0))
}

impl Host for Fake {
    fn open_form(&mut self, entry: &str, params: &Value) -> bool {
        self.forms.push((entry.to_string(), params.clone()));
        true
    }
    fn set_panel(&mut self, data: &[(String, Value)], show: bool) {
        self.panel = data.iter().cloned().collect();
        self.panel_shown |= show;
    }
    fn update_panel(&mut self, data: &[(String, Value)]) {
        self.panel.extend(data.iter().cloned());
    }
    fn user_get(&mut self, key: &str) -> Option<Value> {
        self.user.get(key).cloned()
    }
    fn user_set(&mut self, key: &str, value: &Value) -> Result<()> {
        self.user.insert(key.to_string(), value.clone());
        Ok(())
    }
    fn design_id(&mut self) -> Option<String> {
        Some(self.design.clone())
    }

    fn run(&mut self, command: &str, p: &Value) -> Result<Value> {
        self.calls.push((command.to_string(), p.clone()));
        // As SolidCraft does: only the commands plugin.json declares.
        static DECLARED: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        let declared = DECLARED.get_or_init(|| {
            let m: Value = serde_json::from_str(include_str!("../../cablecauldron/plugin.json"))
                .expect("plugin.json");
            m["runtime"]["commands"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c.as_str().map(String::from))
                .collect()
        });
        if !declared.iter().any(|x| x == command) {
            return Err(bad(
                command,
                format!(
                    "permission denied: command {command} is not granted (add it to plugin.json's commands)"
                ),
            ));
        }
        match command {
            "component.list" => Ok(json!({
                "active": self.active_component, "active_path": [],
                "components": self.components.iter().map(|(id, n)| json!({"id": id, "name": n})).collect::<Vec<_>>(),
            })),
            "component.create" => {
                let name = p["name"].as_str().unwrap().to_string();
                if self.components.values().any(|n| *n == name) {
                    return Err(bad(command, "a component has that name"));
                }
                let id = self.id();
                self.components.insert(id, name.clone());
                if p["activate"] == json!(true) {
                    self.active_component = id;
                }
                Ok(
                    json!({"component": id, "name": name, "parent": 0, "occurrence": id + 1000, "grounded": true}),
                )
            }
            "component.activate" => {
                let c = p["component"].as_u64().unwrap();
                if !self.components.contains_key(&c) {
                    return Err(bad(command, "no component"));
                }
                self.active_component = c;
                Ok(json!({}))
            }
            "storage.get" => Ok(
                json!({"document": self.storage, "format": 1, "plugin_format": 1, "read_only": false}),
            ),
            "storage.set" => {
                self.storage = Some(p["document"].clone());
                Ok(json!({}))
            }
            "inspect.classify_points" => {
                let name = p["body"].as_str().unwrap();
                let pts: Vec<V3> = p["points"].as_array().unwrap().iter().map(arr3).collect();
                if pts.is_empty() || pts.len() > 256 {
                    return Err(bad(command, "1-256 points"));
                }
                if self.meshes.contains_key(name) {
                    return Err(bad(command, "mesh bodies are refused"));
                }
                let inside = |q: &V3| -> bool {
                    if let Some((lo, hi)) = self.boxes.get(name) {
                        return (0..3).all(|k| q[k] > lo[k] && q[k] < hi[k]);
                    }
                    if let Some(b) = self.bodies.get(name) {
                        let s_ = dot(sub(*q, b.o), b.d);
                        let axis = add(add(b.o, scale(b.d, s_)), b.offset);
                        let r = dist(*q, axis);
                        return s_ > b.s0
                            && s_ < b.s1
                            && r < ((b.area + PI * b.hole * b.hole) / PI).sqrt()
                            && (b.hole == 0.0 || r > b.hole);
                    }
                    false
                };
                if !self.boxes.contains_key(name) && !self.bodies.contains_key(name) {
                    return Err(bad(command, format!("no body `{name}`")));
                }
                let results: Vec<Value> = pts
                    .iter()
                    .map(|q| json!({"class": if inside(q) { "inside" } else { "outside" }}))
                    .collect();
                Ok(json!({"body": name, "results": results}))
            }
            "inspect.measure" => {
                // Bodies with their boxes; the parts; the meshes (measured by mesh).
                let mut all: Vec<(String, V3, V3, &str)> = Vec::new();
                for (n, b) in &self.bodies {
                    let r = (b.area / PI).sqrt();
                    let (p0, p1) = (
                        add(add(b.o, scale(b.d, b.s0)), b.offset),
                        add(add(b.o, scale(b.d, b.s1)), b.offset),
                    );
                    let lo: V3 = std::array::from_fn(|k| p0[k].min(p1[k]) - r);
                    let hi: V3 = std::array::from_fn(|k| p0[k].max(p1[k]) + r);
                    all.push((n.clone(), lo, hi, "smlib"));
                }
                for (n, (lo, hi)) in &self.boxes {
                    all.push((n.clone(), *lo, *hi, "smlib"));
                }
                for (n, (lo, hi)) in &self.meshes {
                    all.push((n.clone(), *lo, *hi, "mesh"));
                }
                if let Some(w) = p.get("within") {
                    let (lo, hi) = (v3_of(&w["min"]), v3_of(&w["max"]));
                    if p["mode"] == json!("inside") {
                        all.retain(|(_, a, b, _)| {
                            (0..3).all(|k| a[k] >= lo[k] - 1e-6 && b[k] <= hi[k] + 1e-6)
                        });
                    } else {
                        all.retain(|(_, a, b, _)| (0..3).all(|k| a[k] <= hi[k] && b[k] >= lo[k]));
                    }
                }
                if p["names_only"] == json!(true) {
                    let b: Vec<Value> = all
                        .iter()
                        .filter(|x| p.get("within").is_some() || self.bodies.contains_key(&x.0))
                        .map(|x| json!({"name": x.0, "definition": x.0}))
                        .collect();
                    return Ok(json!({"body_count": b.len(), "bodies": b}));
                }
                let Some(names) = p["bodies"].as_array() else {
                    self.measured_everything += 1;
                    let out: Vec<Value> = all.iter().map(|(n, lo, hi, by)| json!({"name": n, "closed": true, "measured_by": by, "bbox": {"min": lo, "max": hi}})).collect();
                    return Ok(json!({"body_count": out.len(), "bodies": out, "total": {}}));
                };
                let mut out = Vec::new();
                for n in names.iter().map(|v| v.as_str().unwrap().to_string()) {
                    let (_, lo, hi, by) = all
                        .iter()
                        .find(|x| x.0 == n)
                        .cloned()
                        .ok_or_else(|| bad(command, format!("no body `{n}`")))?;
                    let mut m = json!({"name": n, "closed": true, "measured_by": by, "bbox": {"min": lo, "max": hi}, "material": "Steel"});
                    if let Some(b) = self.bodies.get(&n) {
                        m["volume_mm3"] = json!(b.area * (b.s1 - b.s0));
                        m["center_of_mass"] = json!(self.com(b));
                    }
                    out.push(m);
                }
                Ok(json!({"body_count": out.len(), "bodies": out, "total": {}}))
            }
            "sketch.inspect" => {
                let id = p["sketch"].as_u64().unwrap();
                let s = self
                    .sketches
                    .get(&id)
                    .ok_or_else(|| bad(command, "no sketch"))?;
                let f = s.frame;
                let wires: Vec<Value> = s
                    .wires
                    .iter()
                    .map(|(n, a, b, k)| {
                        let arc = self.arcs.get(&(id, n.clone())).map(|(c, r, sw)| json!({"center": c, "radius": r, "start": a, "end": b, "sweep_deg": sw}));
                        let control = self.control.get(&(id, n.clone())).map(|pts| json!({"points": pts}));
                        json!({"id": n, "points": if *k > 2 { 40 } else { 2 }, "start": a, "end": b, "arc": arc, "control": control})
                    })
                    .collect();
                Ok(json!({"id": id, "name": format!("Sketch{id}"),
                    "plane": {"origin": f.origin, "x_dir": f.x, "y_dir": f.y},
                    "world_plane": {"origin": f.origin, "x_dir": f.x, "y_dir": f.y},
                    "curves": s.curves, "points": s.points, "wires": wires}))
            }
            "construct.plane.along_path" => {
                let (a, b) = self.piece(&p["path"])?;
                let t = p["t"].as_f64().unwrap();
                let d = unit(sub(b, a)).unwrap();
                // Any two axes square to the line.
                let up = if d[2].abs() < 0.9 {
                    [0.0, 0.0, 1.0]
                } else {
                    [1.0, 0.0, 0.0]
                };
                let x = unit(cross(up, d)).unwrap();
                let y = cross(d, x);
                let id = self.id();
                self.planes.insert(
                    id,
                    Frame {
                        origin: lerp(a, b, t),
                        x,
                        y,
                    },
                );
                self.features.push(Feature { id, before: None });
                let name = p
                    .get("name")
                    .and_then(Value::as_str)
                    .map_or(format!("Plane{id}"), String::from);
                if self.plane_names.values().any(|n| *n == name) {
                    return Err(bad(command, "a construction has that name"));
                }
                self.plane_names.insert(id, name.clone());
                Ok(
                    json!({"feature": id, "name": name, "bodies": [], "created_bodies": [], "changed_bodies": [], "removed_bodies": []}),
                )
            }
            "sketch.create" => {
                let frame = match &p["plane"] {
                    Value::String(s) if s == "XY" => Frame {
                        origin: [0.0; 3],
                        x: [1.0, 0.0, 0.0],
                        y: [0.0, 1.0, 0.0],
                    },
                    Value::Object(o) => {
                        let (x, y) = (arr3(&o["x_dir"]), arr3(&o["y_dir"]));
                        assert!(
                            dot(x, y).abs() < 1e-9
                                && (dot(x, x) - 1.0).abs() < 1e-9
                                && (dot(y, y) - 1.0).abs() < 1e-9,
                            "an orthonormal plane"
                        );
                        Frame {
                            origin: arr3(&o["origin"]),
                            x,
                            y,
                        }
                    }
                    v => *self
                        .planes
                        .get(&v.as_u64().ok_or_else(|| bad(command, "plane id"))?)
                        .ok_or_else(|| bad(command, "no plane"))?,
                };
                let id = self.id();
                self.sketches.insert(
                    id,
                    Sketch {
                        frame,
                        shapes: vec![],
                        wires: vec![],
                        curves: vec![],
                        points: vec![],
                    },
                );
                self.features.push(Feature { id, before: None });
                self.active = Some(id);
                Ok(json!({"sketch": id, "name": format!("Sketch{id}"), "sketching_view": 1}))
            }
            "sketch.options" => {
                let id = p["sketch"]
                    .as_u64()
                    .ok_or_else(|| bad(command, "sketch id"))?;
                if !self.sketches.contains_key(&id) || p["sketch_3d"] != json!(true) {
                    return Err(bad(command, "expected sketch_3d on an existing sketch"));
                }
                self.three_d.insert(id);
                Ok(json!({"sketch_3d": true}))
            }
            "sketch.create3d" => Err(bad(command, "not in SolidCraft 0.49")),
            "sketch.line3d" => {
                let s = self.active.ok_or_else(|| bad(command, "not sketching"))?;
                if !self.three_d.contains(&s) {
                    return Err(bad(command, "needs 3D Sketch on"));
                }
                let pts = p["points"].as_array().unwrap();
                let sk = self.sketches.get_mut(&s).unwrap();
                let name = format!("w{}", sk.wires.len() + 1);
                sk.wires
                    .push((name.clone(), arr3(&pts[0]), arr3(&pts[1]), 2));
                Ok(json!({"curves": [name], "constraints": [], "sketch": {}}))
            }
            "sketch.arc3d" => {
                let s = self.active.ok_or_else(|| bad(command, "not sketching"))?;
                if !self.three_d.contains(&s) {
                    return Err(bad(command, "needs 3D Sketch on"));
                }
                let (a, m, b) = (arr3(&p["start"]), arr3(&p["through"]), arr3(&p["end"]));
                let c = crate::geom::circumcenter(a, m, b)
                    .ok_or_else(|| bad(command, "the three points are in a line"))?;
                let r = dist(a, c);
                // The angle from start through the middle to the end.
                let ang = |x: V3, y: V3| {
                    (dot(sub(x, c), sub(y, c)) / (r * r))
                        .clamp(-1.0, 1.0)
                        .acos()
                };
                let sweep = (ang(a, m) + ang(m, b)).to_degrees();
                let sk = self.sketches.get_mut(&s).unwrap();
                let name = format!("w{}", sk.wires.len() + 1);
                sk.wires.push((name.clone(), a, b, 2));
                self.arcs.insert((s, name.clone()), (c, r, sweep));
                Ok(json!({"curves": [name], "constraints": [], "sketch": {}}))
            }
            "sketch.spline3d" => {
                let s = self.active.ok_or_else(|| bad(command, "not sketching"))?;
                if !self.three_d.contains(&s) {
                    return Err(bad(command, "needs 3D Sketch on"));
                }
                let pts: Vec<V3> = p["points"].as_array().unwrap().iter().map(arr3).collect();
                // The fake sweeps a spline as its chord: keep test routes straight.
                let sk = self.sketches.get_mut(&s).unwrap();
                let name = format!("w{}", sk.wires.len() + 1);
                sk.wires
                    .push((name.clone(), pts[0], pts[pts.len() - 1], pts.len()));
                self.splines.insert((s, name.clone()), pts);
                Ok(json!({"curves": [name], "constraints": [], "sketch": {}}))
            }
            "sketch.spline3d.control_point" => {
                let s = self.active.ok_or_else(|| bad(command, "not sketching"))?;
                if !self.three_d.contains(&s) {
                    return Err(bad(command, "needs 3D Sketch on"));
                }
                let pts: Vec<V3> = p["points"].as_array().unwrap().iter().map(arr3).collect();
                if pts.len() < 3 {
                    return Err(bad(command, "3 or more control points"));
                }
                // The fake sweeps a spline as its chord: keep test routes straight.
                let sk = self.sketches.get_mut(&s).unwrap();
                let name = format!("w{}", sk.wires.len() + 1);
                sk.wires
                    .push((name.clone(), pts[0], pts[pts.len() - 1], pts.len()));
                self.control.insert((s, name.clone()), pts);
                Ok(json!({"curves": [name], "constraints": [], "sketch": {}}))
            }
            "sketch.circle.center" => {
                let s = self.active.ok_or_else(|| bad(command, "not sketching"))?;
                let c = arr2(&p["center"]);
                let r = p["radius"].as_f64().unwrap();
                self.sketches
                    .get_mut(&s)
                    .unwrap()
                    .shapes
                    .push(Shape2::Circle { c, r });
                Ok(json!({"curves": ["c"], "constraints": [], "sketch": {}}))
            }
            "sketch.slot.center_to_center" => {
                let s = self.active.ok_or_else(|| bad(command, "not sketching"))?;
                let (p0, p1, w) = (arr2(&p["p0"]), arr2(&p["p1"]), p["width"].as_f64().unwrap());
                self.sketches
                    .get_mut(&s)
                    .unwrap()
                    .shapes
                    .push(Shape2::Slot { p0, p1, w });
                Ok(json!({"curves": ["s"], "constraints": [], "sketch": {}}))
            }
            "sketch.rectangle.center" => {
                let s = self.active.ok_or_else(|| bad(command, "not sketching"))?;
                let (c, k) = (arr2(&p["center"]), arr2(&p["corner"]));
                let (w, hgt) = (2.0 * (k[0] - c[0]).abs(), 2.0 * (k[1] - c[1]).abs());
                if w <= 1e-9 || hgt <= 1e-9 {
                    return Err(bad(command, "a rectangle needs a size"));
                }
                // As a slot as wide as the rectangle is high (the fake only needs its area).
                self.sketches
                    .get_mut(&s)
                    .unwrap()
                    .shapes
                    .push(Shape2::Slot {
                        p0: [c[0] - (w - hgt).max(0.0) / 2.0, c[1]],
                        p1: [c[0] + (w - hgt).max(0.0) / 2.0, c[1]],
                        w: hgt,
                    });
                Ok(json!({"curves": ["r"], "constraints": [], "sketch": {}}))
            }
            "solid.extrude" => {
                if self.active.is_some() {
                    return Err(bad(command, "finish the sketch first"));
                }
                if p["operation"] != json!("new") {
                    return Err(bad(command, "expected a new body"));
                }
                let sk = self
                    .sketches
                    .get(&p["sketch"].as_u64().unwrap())
                    .cloned()
                    .ok_or_else(|| bad(command, "no sketch"))?;
                let pick = arr2(&p["profiles"][0]["point"]);
                if !sk.shapes.iter().any(|sh| sh.contains(pick)) {
                    return Err(bad(command, "no region at the point picked"));
                }
                let name = p["body_name"].as_str().unwrap().to_string();
                if self.bodies.contains_key(&name) {
                    return Err(bad(command, "a body has that name"));
                }
                let d = p["distance"].as_f64().unwrap();
                if d <= 1e-6 {
                    return Err(bad(command, "bad distance"));
                }
                let id = self.id();
                self.snapshot(id);
                self.made_in.insert(name.clone(), self.active_component);
                let f = sk.frame;
                let n = cross(f.x, f.y);
                let o = add(f.origin, add(scale(f.x, pick[0]), scale(f.y, pick[1])));
                self.bodies.insert(
                    name.clone(),
                    Body {
                        s0: 0.0,
                        s1: d,
                        area: 1.0,
                        offset: [0.0; 3],
                        o,
                        d: n,
                        hole: 0.0,
                    },
                );
                Ok(
                    json!({"feature": id, "name": name, "created_bodies": [name], "changed_bodies": [], "removed_bodies": []}),
                )
            }
            "sketch.finish" => {
                self.active
                    .take()
                    .ok_or_else(|| bad(command, "not sketching"))?;
                Ok(json!({}))
            }
            "solid.sweep" => {
                if self.active.is_some() {
                    return Err(bad(command, "finish the sketch first"));
                }
                let sk = self
                    .sketches
                    .get(&p["sketch"].as_u64().unwrap())
                    .cloned()
                    .ok_or_else(|| bad(command, "no sketch"))?;
                // The path: from the start of the chain to its end, assumed straight.
                let path: Vec<(V3, V3)> = match p.get("path_body") {
                    Some(_) => p["path_edges"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|e| self.edge_at(&arr3(e)))
                        .collect::<Result<_>>()?,
                    None => p["path"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|e| self.wire(e))
                        .collect::<Result<_>>()?,
                };
                let ends: Vec<V3> = path.iter().flat_map(|(a, b)| [*a, *b]).collect();
                let (mut s, mut e) = (ends[0], ends[1]);
                for a in &ends {
                    for b in &ends {
                        if dist(*a, *b) > dist(s, e) {
                            (s, e) = (*a, *b);
                        }
                    }
                }
                // The profile sits at one end: the chain starts there.
                if dist(sk.frame.origin, e) < dist(sk.frame.origin, s) {
                    std::mem::swap(&mut s, &mut e);
                }
                let d = unit(sub(e, s)).unwrap();
                let len = dist(s, e);
                let names: Option<Vec<String>> = p
                    .get("body_names")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().map(|v| v.as_str().unwrap().to_string()).collect());
                let name = match &names {
                    Some(n) => {
                        if n.len() != p["profiles"].as_array().unwrap().len() {
                            return Err(bad(command, "one body name per profile"));
                        }
                        n[0].clone()
                    }
                    None => p["body_name"].as_str().unwrap().to_string(),
                };
                let id = self.id();
                self.snapshot(id);
                let mut made = Vec::new();
                for (k, pick) in p["profiles"].as_array().unwrap().iter().enumerate() {
                    let pt = arr2(&pick["point"]);
                    let holder = sk
                        .shapes
                        .iter()
                        .filter(|x| x.contains(pt))
                        .min_by(|a, b| a.area().total_cmp(&b.area()))
                        .ok_or_else(|| bad(command, format!("no profile at {pt:?}")))?
                        .clone();
                    let holes: Vec<&Shape2> = sk
                        .shapes
                        .iter()
                        .filter(|o| holder.holds(o) && !o.contains(pt))
                        .collect();
                    // Only the outermost holes.
                    let top: Vec<&Shape2> = holes
                        .iter()
                        .copied()
                        .filter(|h| !holes.iter().any(|o| o.area() > h.area() && o.holds(h)))
                        .collect();
                    let area = holder.area() - top.iter().map(|h| h.area()).sum::<f64>();
                    let mut c = scale([holder.center()[0], holder.center()[1], 0.0], holder.area());
                    for h in &top {
                        c = sub(c, scale([h.center()[0], h.center()[1], 0.0], h.area()));
                    }
                    let c2 = [c[0] / area, c[1] / area];
                    let offset = sub(sk.frame.world(c2), sk.frame.origin);
                    let bn = match &names {
                        Some(n) if self.misname => n[n.len() - 1 - k].clone(),
                        Some(n) => n[k].clone(),
                        None if k == 0 => name.clone(),
                        None => format!("{name} ({})", k + 1),
                    };
                    if self.bodies.contains_key(&bn) {
                        return Err(bad(command, format!("a body is named `{bn}`")));
                    }
                    let hole = (top.iter().map(|h| h.area()).sum::<f64>() / PI).sqrt();
                    self.made_in.insert(bn.clone(), self.active_component);
                    self.bodies.insert(
                        bn.clone(),
                        Body {
                            s0: 0.0,
                            s1: len,
                            area,
                            offset,
                            o: s,
                            d,
                            hole,
                        },
                    );
                    made.push(bn);
                }
                Ok(
                    json!({"feature": id, "name": name, "bodies": self.bodies.keys().collect::<Vec<_>>(), "created_bodies": made, "changed_bodies": [], "removed_bodies": []}),
                )
            }
            "solid.cone" => {
                if p["operation"] != json!("new") {
                    return Err(bad(command, "expected a new body"));
                }
                let name = p["body_name"].as_str().unwrap().to_string();
                if self.bodies.contains_key(&name) {
                    return Err(bad(command, "a body has that name"));
                }
                let (r, top, hgt) = (
                    p["radius"].as_f64().unwrap(),
                    p["top_radius"].as_f64().unwrap_or(0.0),
                    p["height"].as_f64().unwrap(),
                );
                if r <= 1e-6 || top < 0.0 || hgt <= 1e-6 {
                    return Err(bad(command, "bad size"));
                }
                let id = self.id();
                self.snapshot(id);
                self.made_in.insert(name.clone(), self.active_component);
                let d = unit(arr3(&p["axis"])).unwrap();
                // As a prism of the mean section.
                let area = PI * (r * r + r * top + top * top) / 3.0;
                self.bodies.insert(
                    name.clone(),
                    Body {
                        s0: 0.0,
                        s1: hgt,
                        area,
                        offset: [0.0; 3],
                        o: arr3(&p["base"]),
                        d,
                        hole: 0.0,
                    },
                );
                Ok(
                    json!({"feature": id, "name": name, "created_bodies": [name], "changed_bodies": [], "removed_bodies": []}),
                )
            }
            "solid.split_body" => {
                let name = p["body"].as_str().unwrap().to_string();
                let b = self
                    .bodies
                    .get(&name)
                    .cloned()
                    .ok_or_else(|| bad(command, format!("no body `{name}`")))?;
                let q = match &p["plane"] {
                    Value::String(n) => {
                        let id = self
                            .plane_names
                            .iter()
                            .find(|(id, x)| *x == n && self.features.iter().any(|f| f.id == **id))
                            .map(|(id, _)| *id)
                            .ok_or_else(|| bad(command, format!("no plane `{n}`")))?;
                        self.planes[&id].origin
                    }
                    v => arr3(&v["origin"]),
                };
                let sq = dot(sub(q, b.o), b.d);
                if !(b.s0 < sq && sq < b.s1) {
                    return Err(bad(
                        command,
                        format!("the plane misses {name} ({} at {sq})", b.s0),
                    ));
                }
                let id = self.id();
                self.snapshot(id);
                self.made_in
                    .insert(format!("split {name} at {sq:.3}"), self.active_component);
                let low = Body {
                    s1: sq,
                    ..b.clone()
                };
                let high = Body { s0: sq, ..b };
                let other = format!("{name} (2)");
                self.flip = !self.flip;
                let (keep_name, new_name) = (name.clone(), other.clone());
                let (a, z) = if self.flip { (low, high) } else { (high, low) };
                self.bodies.insert(keep_name, a);
                self.bodies.insert(new_name, z);
                Ok(
                    json!({"feature": id, "name": "Split", "bodies": self.bodies.keys().collect::<Vec<_>>(), "created_bodies": [other], "changed_bodies": [name], "removed_bodies": []}),
                )
            }
            "solid.remove" => {
                let id = self.id();
                self.snapshot(id);
                for b in p["bodies"].as_array().unwrap() {
                    self.bodies
                        .remove(b.as_str().unwrap())
                        .ok_or_else(|| bad(command, "no body"))?;
                }
                Ok(
                    json!({"feature": id, "name": "Remove", "bodies": [], "created_bodies": [], "changed_bodies": [], "removed_bodies": p["bodies"]}),
                )
            }
            "solid.combine" => Err(bad(command, "not expected on a straight path")),
            "material.list" => Ok(json!({"materials": [{"name": "Steel"}, {"name": "Copper"}]})),
            "material.create" => Ok(json!({"name": p["name"]})),
            "material.assign" => {
                for b in p["bodies"].as_array().unwrap() {
                    self.materials.insert(
                        b.as_str().unwrap().to_string(),
                        p["material"].as_str().unwrap().to_string(),
                    );
                }
                Ok(json!({}))
            }
            "appearance.assign" => {
                for b in p["bodies"].as_array().unwrap() {
                    let n = b.as_str().unwrap();
                    if !self.bodies.contains_key(n) {
                        return Err(bad(command, format!("no body `{n}`")));
                    }
                    self.looks
                        .insert(n.to_string(), p["color"].as_str().unwrap().to_string());
                }
                Ok(json!({}))
            }
            "timeline.group" => {
                let g = 10_000 + self.groups.len() as u64;
                let f: Vec<u64> = p["features"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap())
                    .collect();
                for id in &f {
                    if !self.features.iter().any(|x| x.id == *id) {
                        return Err(bad(command, format!("no feature {id}")));
                    }
                }
                self.groups.insert(g, f);
                Ok(json!({"group": g, "name": p["name"], "parent": null, "groups": []}))
            }
            "timeline.inspect" => {
                let g = p["group"].as_u64().unwrap();
                let f = self.groups.get(&g).ok_or_else(|| bad(command, "no folder"))?;
                let live: Vec<u64> = f.iter().copied().filter(|id| self.features.iter().any(|x| x.id == *id)).collect();
                Ok(json!({"group": g, "features": live, "joints": [], "parent": null}))
            }
            "timeline.ungroup" => {
                let g = p["group"].as_u64().unwrap();
                self.groups.remove(&g).ok_or_else(|| bad(command, "no folder"))?;
                Ok(json!({}))
            }
            "timeline.delete" => {
                let mut ids: Vec<u64> = Vec::new();
                if let Some(f) = p["feature"].as_u64() {
                    ids.push(f);
                }
                if let Some(a) = p["features"].as_array() {
                    ids.extend(a.iter().map(|v| v.as_u64().unwrap()));
                }
                if let Some(a) = p["groups"].as_array() {
                    for g in a {
                        ids.extend(
                            self.groups
                                .remove(&g.as_u64().unwrap())
                                .ok_or_else(|| bad(command, "no folder"))?,
                        );
                    }
                }
                for id in &ids {
                    if !self.features.iter().any(|x| x.id == *id) {
                        return Err(bad(command, format!("no feature {id}")));
                    }
                }
                // Body features: back to the bodies before the earliest one deleted.
                if let Some(pos) = self
                    .features
                    .iter()
                    .position(|f| ids.contains(&f.id) && f.before.is_some())
                {
                    self.bodies = self.features[pos].before.clone().unwrap();
                    let later: Vec<u64> = self.features[pos..]
                        .iter()
                        .filter(|f| f.before.is_some())
                        .map(|f| f.id)
                        .collect();
                    assert!(
                        later.iter().all(|f| ids.contains(f)),
                        "the fake only deletes the last body features"
                    );
                }
                self.features.retain(|f| !ids.contains(&f.id));
                for id in &ids {
                    self.sketches.remove(id);
                    self.planes.remove(id);
                    if let Some(n) = self.plane_names.remove(id) {
                        self.hidden.remove(&n);
                    }
                }
                Ok(json!({"deleted": ids}))
            }
            "sketch.constraint.fix" => {
                let id = p["sketch"]
                    .as_u64()
                    .or(self.active)
                    .ok_or_else(|| bad(command, "which sketch"))?;
                if p["fixed"] != json!(true) {
                    return Err(bad(command, "the plugin always fixes explicitly"));
                }
                let sk = self
                    .sketches
                    .get(&id)
                    .ok_or_else(|| bad(command, "no sketch"))?;
                for e in p["entities"]
                    .as_array()
                    .ok_or_else(|| bad(command, "entities"))?
                {
                    let r = e.as_str().unwrap();
                    let (w, role) = r
                        .rsplit_once('.')
                        .ok_or_else(|| bad(command, format!("`{r}`: a 3D point")))?;
                    let wire = sk
                        .wires
                        .iter()
                        .find(|x| x.0 == w)
                        .ok_or_else(|| bad(command, format!("no curve `{w}`")))?;
                    let at = match (role, self.control.get(&(id, w.to_string()))) {
                        ("start", _) => wire.1,
                        ("end", _) => wire.2,
                        (i, Some(pts)) if i.parse::<usize>().is_ok_and(|i| i < pts.len()) => {
                            pts[i.parse::<usize>().unwrap()]
                        }
                        _ => return Err(bad(command, format!("`{r}`"))),
                    };
                    self.fixed.push((id, at));
                }
                Ok(json!({}))
            }
            "sketch.constraint.tangent" => {
                let s = self.active.ok_or_else(|| bad(command, "not sketching"))?;
                let sk = &self.sketches[&s];
                let (a, b) = (p["a"].as_str().unwrap(), p["b"].as_str().unwrap());
                let line = sk
                    .wires
                    .iter()
                    .find(|w| w.0 == a && !self.arcs.contains_key(&(s, a.to_string())))
                    .ok_or_else(|| bad(command, "a: not a drawn 3D line"))?;
                let arc = sk
                    .wires
                    .iter()
                    .find(|w| w.0 == b && self.arcs.contains_key(&(s, b.to_string())))
                    .ok_or_else(|| bad(command, "b: not a drawn 3D arc"))?;
                let meet = [line.1, line.2]
                    .iter()
                    .any(|x| dist(*x, arc.1) < 1e-6 || dist(*x, arc.2) < 1e-6);
                if !meet {
                    return Err(bad(command, "the line and the arc don't meet at an end"));
                }
                self.tangents.push((s, a.to_string(), b.to_string()));
                Ok(json!({"constraints": [format!("t{}", self.tangents.len())]}))
            }
            "select.set" => {
                let mut names = Vec::new();
                for it in p["items"].as_array().ok_or_else(|| bad(command, "items"))? {
                    let n = it["name"]
                        .as_str()
                        .ok_or_else(|| bad(command, "a body by name"))?;
                    if !self.bodies.contains_key(n) {
                        return Err(bad(command, format!("no body `{n}`")));
                    }
                    names.push(n.to_string());
                }
                self.selection = names;
                Ok(json!({}))
            }
            "selection.get" => Ok(
                json!({"count": self.selection.len(), "items": self.selection.iter().map(|n| json!({"kind": "body", "type": "body", "name": n})).collect::<Vec<_>>()}),
            ),
            "browser.visibility" => {
                let items = p["items"].as_array().ok_or_else(|| bad(command, "items"))?;
                for it in items {
                    if let Some(id) = it.as_u64() {
                        if !self.sketches.contains_key(&id) {
                            return Err(bad(command, format!("no sketch {id}")));
                        }
                        self.hidden_sketches.insert(id);
                        continue;
                    }
                    let n = it.as_str().unwrap().to_string();
                    if !self.plane_names.values().any(|x| *x == n) {
                        return Err(bad(command, format!("no item `{n}`")));
                    }
                    if p["visible"] == json!(false) {
                        self.hidden.insert(n);
                    } else {
                        self.hidden.remove(&n);
                    }
                }
                Ok(json!({}))
            }
            "document.inspect" => Ok(
                json!({"timeline": self.features.iter().map(|f| json!({"id": f.id, "name": self.plane_names.get(&f.id).cloned().unwrap_or(format!("F{}", f.id))})).collect::<Vec<_>>(), "selection": self.selected}),
            ),
            "model.mesh" => {
                // A box part's twelve triangles (a mesh body has none to give).
                let b = p["body"].as_str().unwrap();
                let Some((lo, hi)) = self.boxes.get(b).copied() else {
                    return Err(bad(command, "no body"));
                };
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
                let positions: Vec<V3> = (0..8).map(c).collect();
                let triangles: Vec<[usize; 3]> = faces
                    .iter()
                    .flat_map(|f| [[f[0], f[1], f[2]], [f[0], f[2], f[3]]])
                    .collect();
                Ok(
                    json!({"body": b, "component": 0, "frame": "component-local-mm", "positions": positions, "triangles": triangles}),
                )
            }
            "model.edges" => {
                let b = p["body"].as_str().unwrap();
                if let Some(e) = self.model_edges.get(b) {
                    return Ok(e.clone());
                }
                // A mesh has no edges; a box part, two across its diagonal (enough for its box).
                if self.meshes.contains_key(b) {
                    return Ok(json!({"edges": []}));
                }
                match self.boxes.get(b) {
                    Some((lo, hi)) => Ok(
                        json!({"edges": [{"index": 0, "start": lo, "end": hi, "mid": lerp(*lo, *hi, 0.5)}, {"index": 1, "start": hi, "end": lo, "mid": lerp(*lo, *hi, 0.5)}]}),
                    ),
                    None => Err(bad(command, "no body")),
                }
            }
            "view.pick" => {
                // Rays against the parts' boxes (slab test): each box a ray enters, nearest first.
                let rays = p["rays"].as_array().cloned().unwrap_or_default();
                let hits: Vec<Value> = rays
                    .iter()
                    .map(|r| {
                        let (o, d) = (v3_of(&r["origin"]), v3_of(&r["dir"]));
                        let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-12);
                        let d = [d[0] / n, d[1] / n, d[2] / n];
                        let mut out: Vec<(f64, String)> = Vec::new();
                        for (name, (lo, hi)) in &self.boxes {
                            let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
                            for k in 0..3 {
                                if d[k].abs() < 1e-12 {
                                    if o[k] < lo[k] || o[k] > hi[k] {
                                        t0 = f64::INFINITY;
                                    }
                                } else {
                                    let (a, b) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
                                    t0 = t0.max(a.min(b));
                                    t1 = t1.min(a.max(b));
                                }
                            }
                            // Entered ahead of the origin (a ray from inside sees nothing, as SolidCraft's).
                            if t0 <= t1 && t0 > 0.0 {
                                out.push((t0, name.clone()));
                            }
                        }
                        out.sort_by(|a, b| a.0.total_cmp(&b.0));
                        json!(
                            out.into_iter()
                                .map(|(t, b)| json!({"body": b, "depth": t}))
                                .collect::<Vec<_>>()
                        )
                    })
                    .collect();
                Ok(json!({"frame": "rays", "hits": hits}))
            }
            "model.faces" => {
                let name = p["body"].as_str().unwrap();
                if let Some(v) = self.model_faces.get(name) {
                    return Ok(v.clone());
                }
                let b = self
                    .bodies
                    .get(name)
                    .ok_or_else(|| bad(command, "no body"))?;
                let cap = |s_: f64, sign: f64| json!({"centroid": add(add(b.o, scale(b.d, s_)), b.offset), "plane_normal": scale(b.d, sign), "area": b.area, "exact": true});
                Ok(json!({"body": name, "faces": [cap(b.s0, -1.0), cap(b.s1, 1.0)]}))
            }
            other => Err(bad(other, "the fake doesn't know this command")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::CableSpec;
    use crate::dispatch;
    use crate::host::Error;

    /// A sketch's 3D curves: their ends, and an arc's radius.
    fn route(f: &Fake, sketch: u64) -> Vec<(V3, V3, Option<f64>)> {
        f.sketches[&sketch]
            .wires
            .iter()
            .map(|(n, a, b, _)| (*a, *b, f.arcs.get(&(sketch, n.clone())).map(|x| x.1)))
            .collect()
    }

    /// Where the cable's profile sketch sits: its plane's origin (end A).
    fn profile_origin(f: &Fake) -> V3 {
        let id = f
            .plane_names
            .iter()
            .filter(|(_, n)| n.ends_with("profile plane"))
            .map(|(id, _)| *id)
            .max()
            .expect("a profile plane");
        f.planes[&id].origin
    }

    fn pick(sketch: u64, id: &str) -> Value {
        json!({"type": "external_sketch_curve", "sketch": sketch, "id": id})
    }

    /// A body's extent along the path.
    fn span(f: &Fake, name: &str) -> (f64, f64) {
        let b = &f.bodies[name];
        (b.s0, b.s1)
    }

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    #[test]
    fn routes_and_strips_a_pair() {
        let mut f = Fake::new();
        let s = f.add_lines(&[("w1", [0.0, 0.0, 0.0], [0.0, 100.0, 0.0])]);
        let r = dispatch(
            &mut f,
            "route",
            &json!({"path": [pick(s, "w1")], "cable_type": "p1", "awg": "24", "twist": true, "strip_a_jacket": 20, "strip_a_insulation": 8}),
        )
        .unwrap();
        assert_eq!(r["cable"], "Cable 1");
        assert!(
            (r["length_mm"].as_f64().unwrap() - 100.0).abs() < 1e-6,
            "{r}"
        );
        // Two conductors, two insulations, a jacket.
        assert_eq!(
            f.bodies.len(),
            5,
            "{:?}",
            f.bodies.keys().collect::<Vec<_>>()
        );
        let jacket = r["bodies"]["jacket"].as_str().unwrap();
        let ins: Vec<&str> = r["bodies"]["insulation"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        // End A is the line's start: the stub there is gone, whichever piece kept the name.
        let rec = &f.storage().unwrap()["cables"][0];
        let j_now = rec["strip"]["renamed"][jacket].as_str().unwrap();
        assert!(
            near(span(&f, j_now), (20.0, 100.0)),
            "{:?}",
            span(&f, j_now)
        );
        for i in &ins {
            let now = rec["strip"]["renamed"][*i].as_str().unwrap();
            assert!(
                near(span(&f, now), (8.0, 100.0)),
                "{i}: {:?}",
                span(&f, now)
            );
        }
        for c in r["bodies"]["conductors"].as_array().unwrap() {
            assert!(near(span(&f, c[0].as_str().unwrap()), (0.0, 100.0)));
        }
        // Colored: TIA-568 white-blue and blue, copper conductors, blue jacket.
        assert_eq!(f.looks[j_now], "#3a73c9");
        assert_eq!(
            f.looks[r["bodies"]["conductors"][0][0].as_str().unwrap()],
            "#c87533"
        );
        assert!(ins[0].ends_with("white-blue") && ins[1].ends_with("blue"));
        assert_eq!(
            f.materials[r["bodies"]["conductors"][0][0].as_str().unwrap()],
            "Copper"
        );
        assert_eq!(f.materials[jacket], "Cable PVC");
        // Twisted: 100 mm at an 18 mm lay is over the 4-turn limit.
        assert_eq!(r["twist"]["limited"], json!(true));
        let sweep = f.calls.iter().find(|(c, _)| c == "solid.sweep").unwrap();
        assert_eq!(sweep.1["twist"], json!("1440.000000 deg"));
        // No temporary sketches are left: only the path sketch, the profile plane and sketch,
        // three sweeps (copper, insulation, jacket), and the strip's two cut planes, splits and
        // removes; no layer swept twice.
        assert_eq!(
            f.calls.iter().filter(|(c, _)| c == "solid.sweep").count(),
            3
        );
        assert_eq!(f.features.len(), 1 + 2 + 3 + 2 + 3 * 2);
    }

    #[test]
    fn strips_again_from_any_body() {
        let mut f = Fake::new();
        let s = f.add_lines(&[("w1", [0.0, 0.0, 0.0], [50.0, 0.0, 0.0])]);
        let r = dispatch(&mut f, "route", &json!({"path": [pick(s, "w1")], "cable_type": "c3", "awg": "14", "strip_a_jacket": 15, "strip_a_insulation": 6})).unwrap();
        let ins0 = r["bodies"]["insulation"][0].as_str().unwrap().to_string();
        let jacket = r["bodies"]["jacket"].as_str().unwrap().to_string();
        let cond = r["bodies"]["conductors"][1][0]
            .as_str()
            .unwrap()
            .to_string();
        // Pick a conductor; strip end B only, now.
        let out = dispatch(
            &mut f,
            "strip",
            &json!({"cable": [{"type": "body", "name": cond}], "a_jacket": 0, "a_insulation": 0, "b_jacket": 10, "b_insulation": 4}),
        )
        .unwrap();
        assert_eq!(out["cable"], "Cable 1");
        let rec = &f.storage().unwrap()["cables"][0];
        let j_now = rec["strip"]["renamed"][&jacket]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            near(span(&f, &j_now), (0.0, 40.0)),
            "{:?}",
            span(&f, &j_now)
        );
        let i_now = rec["strip"]["renamed"][&ins0].as_str().unwrap();
        assert!(near(span(&f, i_now), (0.0, 46.0)), "{:?}", span(&f, i_now));
        // Seven bodies: three conductors, three insulations, the jacket.
        assert_eq!(f.bodies.len(), 7);
        // Every remaining body is colored.
        assert!(f.bodies.keys().all(|b| f.looks.contains_key(b)));
        // And no strip at all puts the layers back whole.
        dispatch(
            &mut f,
            "strip",
            &json!({"cable": [{"type": "body", "name": j_now}]}),
        )
        .unwrap();
        assert!(near(span(&f, &jacket), (0.0, 50.0)));
    }

    #[test]
    fn a_path_drawn_backwards_strips_the_right_end() {
        let mut f = Fake::new();
        // Two lines making one straight path from x = 0 to 60; the first drawn from 30 to 0.
        let s = f.add_lines(&[
            ("a", [30.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
            ("b", [30.0, 0.0, 0.0], [60.0, 0.0, 0.0]),
        ]);
        let r = dispatch(
            &mut f,
            "route",
            &json!({"path": [pick(s, "a"), pick(s, "b")], "cable_type": "c2", "layout": "flat", "strip_a_jacket": 12, "strip_b_jacket": 5}),
        )
        .unwrap();
        // The profile went on the first line's end: end A is x = 0.
        assert_eq!(profile_origin(&f), [0.0; 3]);
        let jacket = r["bodies"]["jacket"].as_str().unwrap();
        let rec = &f.storage().unwrap()["cables"][0];
        let now = rec["strip"]["renamed"][jacket].as_str().unwrap();
        assert!(near(span(&f, now), (12.0, 55.0)), "{:?}", span(&f, now));
        assert!(r["twist"].is_null(), "flat cables don't twist");
    }

    #[test]
    fn checks_before_it_edits() {
        let mut f = Fake::new();
        let s = f.add_lines(&[("w1", [0.0; 3], [40.0, 0.0, 0.0])]);
        // Insulation stripped further than the jacket: the jacket is stripped as far.
        let r = dispatch(&mut f, "route", &json!({"path": [pick(s, "w1")], "cable_type": "p2", "strip_a_jacket": 5, "strip_a_insulation": 9})).unwrap();
        assert_eq!(r["strip"]["a"]["jacket_mm"], json!(9.0));
        let mut f = Fake::new();
        let s = f.add_lines(&[("w1", [0.0; 3], [40.0, 0.0, 0.0])]);
        let e = dispatch(
            &mut f,
            "route",
            &json!({"path": [pick(s, "w1")], "strip_a_jacket": 25, "strip_b_jacket": 20}),
        )
        .unwrap_err();
        assert!(matches!(e, Error::Invalid { .. }), "{e:?}");
        let e = dispatch(&mut f, "route", &json!({"path": [pick(s, "nope")]})).unwrap_err();
        assert!(matches!(e, Error::Invalid { .. }), "{e:?}");
        assert_eq!(f.edits(), 0, "{:?}", f.calls);
    }

    #[test]
    fn names_the_next_cable() {
        let mut f = Fake::new();
        let s = f.add_lines(&[("w1", [0.0; 3], [40.0, 0.0, 0.0])]);
        dispatch(
            &mut f,
            "route",
            &json!({"path": [pick(s, "w1")], "cable_type": "c1"}),
        )
        .unwrap();
        let mut g = Fake::new();
        std::mem::swap(&mut f.storage, &mut g.storage);
        // Same design: a second cable along the same path is Cable 2.
        f.storage = g.storage.take();
        let r = dispatch(&mut f, "route", &json!({"path": [pick(s, "w1")], "cable_type": "c1", "conductor": "stranded", "draw_strands": true})).unwrap();
        assert_eq!(r["cable"], "Cable 2");
        // Seven strands: seven conductor bodies, measured together for the length.
        assert_eq!(r["bodies"]["conductors"][0].as_array().unwrap().len(), 7);
        assert!((r["length_mm"].as_f64().unwrap() - 40.0).abs() < 1e-6);
        assert!(
            r["bodies"]["jacket"].is_null(),
            "a single conductor has no jacket"
        );
    }

    #[test]
    fn every_type_and_layout_routes() {
        for t in crate::catalog::CableType::all() {
            for shape in crate::cable::shapes_for(t) {
                for conductor in ["solid", "stranded"] {
                    let mut f = Fake::new();
                    let s = f.add_lines(&[("w1", [0.0, 0.0, 5.0], [0.0, 0.0, 85.0])]);
                    let layout = if shape == crate::catalog::Shape::Flat {
                        "flat"
                    } else {
                        "round"
                    };
                    let jacket = t != crate::catalog::CableType::Conductors(1);
                    let mut p = json!({"path": [pick(s, "w1")], "cable_type": t.id(), "layout": layout, "conductor": conductor, "strip_a_insulation": 5, "strip_b_insulation": 5});
                    if jacket {
                        p["strip_a_jacket"] = json!(10);
                        p["strip_b_jacket"] = json!(7);
                    }
                    let r = dispatch(&mut f, "route", &p)
                        .unwrap_or_else(|e| panic!("{t:?} {layout} {conductor}: {e}"));
                    assert!(
                        (r["length_mm"].as_f64().unwrap() - 80.0).abs() < 1e-6,
                        "{t:?} {layout} {conductor}: {r}"
                    );
                    let rec = &f.storage().unwrap()["cables"][0];
                    for ins in r["bodies"]["insulation"].as_array().unwrap() {
                        let now = rec["strip"]["renamed"][ins.as_str().unwrap()]
                            .as_str()
                            .unwrap();
                        assert!(
                            near(span(&f, now), (5.0, 75.0)),
                            "{t:?} {layout}: {:?}",
                            span(&f, now)
                        );
                    }
                    if let Some(j) = r["bodies"]["jacket"].as_str() {
                        let now = rec["strip"]["renamed"][j].as_str().unwrap();
                        assert!(
                            near(span(&f, now), (10.0, 73.0)),
                            "{t:?} {layout}: {:?}",
                            span(&f, now)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn picks_in_any_order_and_follows_the_run() {
        let mut f = Fake::new();
        // Four 3D lines end to end along Y, and a side branch at y = 30.
        let s = f.add_lines(&[
            ("a", [0.0, 0.0, 0.0], [0.0, 10.0, 0.0]),
            ("b", [0.0, 20.0, 0.0], [0.0, 10.0, 0.0]),
            ("c", [0.0, 20.0, 0.0], [0.0, 30.0, 0.0]),
            ("d", [0.0, 30.0, 0.0], [0.0, 40.0, 0.0]),
            ("x", [0.0, 30.0, 0.0], [9.0, 30.0, 0.0]),
        ]);
        // Out of order, end piece first, not following: a, b, c in path order from y = 0.
        let r = dispatch(&mut f, "route", &json!({"path": [pick(s, "a"), pick(s, "c"), pick(s, "b")], "cable_type": "c2", "follow": false, "strip_b_jacket": 5})).unwrap();
        assert!(
            (r["length_mm"].as_f64().unwrap() - 30.0).abs() < 1e-6,
            "{r}"
        );
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert_eq!(
            rec["path"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["curve"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        let j = r["bodies"]["jacket"].as_str().unwrap();
        let now = rec["strip"]["renamed"][j].as_str().unwrap();
        assert!(near(span(&f, now), (0.0, 25.0)), "{:?}", span(&f, now));

        // One pick, following: on to y = 0, and up to the branch at y = 30, where it stops.
        let mut g = Fake::new();
        let s = g.add_lines(&[
            ("a", [0.0, 0.0, 0.0], [0.0, 10.0, 0.0]),
            ("b", [0.0, 20.0, 0.0], [0.0, 10.0, 0.0]),
            ("c", [0.0, 20.0, 0.0], [0.0, 30.0, 0.0]),
            ("d", [0.0, 30.0, 0.0], [0.0, 40.0, 0.0]),
            ("x", [0.0, 30.0, 0.0], [9.0, 30.0, 0.0]),
        ]);
        let r = dispatch(
            &mut g,
            "route",
            &json!({"path": [pick(s, "b")], "cable_type": "c1"}),
        )
        .unwrap();
        assert!(
            (r["length_mm"].as_f64().unwrap() - 30.0).abs() < 1e-6,
            "{r}"
        );
        assert!(
            r["notes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n.as_str().unwrap().starts_with("followed 2")),
            "{r}"
        );
    }

    #[test]
    fn swaps_ends() {
        let mut f = Fake::new();
        let s = f.add_lines(&[("w1", [0.0, 0.0, 0.0], [60.0, 0.0, 0.0])]);
        let r = dispatch(&mut f, "route", &json!({"path": [pick(s, "w1")], "cable_type": "c2", "reverse": true, "strip_a_jacket": 10})).unwrap();
        assert_eq!(
            profile_origin(&f),
            [60.0, 0.0, 0.0],
            "end A is the line's end"
        );
        let rec = f.storage().unwrap()["cables"][0].clone();
        let j = r["bodies"]["jacket"].as_str().unwrap();
        // Spans run from the profile's end: end A at x = 60 is s = 0.
        assert!(near(
            span(&f, rec["strip"]["renamed"][j].as_str().unwrap()),
            (10.0, 60.0)
        ));
        // Strip again later: end A is still x = 60.
        dispatch(
            &mut f,
            "strip",
            &json!({"cable": [{"type": "body", "name": j}], "b_jacket": 20}),
        )
        .unwrap();
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert!(near(
            span(&f, rec["strip"]["renamed"][j].as_str().unwrap()),
            (0.0, 40.0)
        ));
    }

    #[test]
    fn routes_along_model_edges() {
        let mut f = Fake::new();
        // Two edges of a wire body, end to end along Z, picked last-first.
        f.model_edges.insert("Rail".into(), json!({"body": "Rail", "edges": [
            {"index": 0, "mid": [5, 5, 10], "length": 20, "start": [5, 5, 0], "end": [5, 5, 20]},
            {"index": 1, "mid": [5, 5, 35], "length": 30, "start": [5, 5, 50], "end": [5, 5, 20]}
        ]}));
        let r = dispatch(
            &mut f,
            "route",
            &json!({"path": [{"type": "edge", "body": "Rail", "index": 1, "point": [5, 5, 40]}, {"type": "edge", "body": "Rail", "index": 0, "point": [5, 5, 3]}], "cable_type": "p1", "strip_a_jacket": 12, "strip_a_insulation": 6}),
        )
        .unwrap();
        assert!(
            (r["length_mm"].as_f64().unwrap() - 50.0).abs() < 1e-6,
            "{r}"
        );
        let sweep = f.calls.iter().find(|(c, _)| c == "solid.sweep").unwrap();
        assert_eq!(sweep.1["path_body"], "Rail");
        assert_eq!(
            sweep.1["path_edges"],
            json!([[5.0, 5.0, 35.0], [5.0, 5.0, 10.0]])
        );
        assert!(sweep.1.get("path").is_none());
        // End A is the free end of the first pick: z = 50.
        assert_eq!(profile_origin(&f), [5.0, 5.0, 50.0]);
        // Mixing edges and curves is refused before anything is made.
        let s = f.add_lines(&[("w1", [0.0; 3], [1.0, 0.0, 0.0])]);
        let before = f.edits();
        let e = dispatch(
            &mut f,
            "route",
            &json!({"path": [pick(s, "w1"), {"type": "edge", "body": "Rail", "index": 0}]}),
        );
        assert!(matches!(e, Err(Error::Invalid { .. })));
        assert_eq!(f.edits(), before);
    }

    #[test]
    fn refuses_a_bend_tighter_than_the_cable() {
        let mut f = Fake::new();
        f.model_edges.insert("Hook".into(), json!({"body": "Hook", "edges": [
            {"index": 0, "mid": [1.0 / 2f64.sqrt(), 1.0 / 2f64.sqrt(), 0], "length": std::f64::consts::FRAC_PI_2, "start": [1, 0, 0], "end": [0, 1, 0]}
        ]}));
        // A 1 mm bend radius for a 14 AWG 3-conductor cable (about 9 mm across).
        let e = dispatch(&mut f, "route", &json!({"path": [{"type": "edge", "body": "Hook", "index": 0}], "cable_type": "c3", "awg": "14"})).unwrap_err();
        match e {
            Error::Invalid { field, reason } => {
                assert!(field == "path" && reason.contains("too tight"), "{reason}")
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(f.edits(), 0);
    }

    #[test]
    fn inserts_a_wire_with_nothing_picked() {
        let mut f = Fake::new();
        let r = dispatch(&mut f, "insert", &json!({"cable_type": "c2", "awg": "18"})).unwrap();
        assert!(
            (r["length_mm"].as_f64().unwrap() - 50.0).abs() < 1e-6,
            "{r}"
        );
        let name = r["route_sketch"]["name"].as_str().unwrap();
        assert_eq!(name, "Cable 1 route");
        // Straight from the origin along X: a fixed lead, a spline to drag, a fixed lead.
        let sk = r["route_sketch"]["id"].as_u64().unwrap();
        let pieces = route(&f, sk);
        assert_eq!(pieces.len(), 3);
        assert_eq!((pieces[0].0, pieces[2].1), ([0.0; 3], [50.0, 0.0, 0.0]));
        assert!(
            pieces
                .iter()
                .all(|p| p.0[1] == 0.0 && p.0[2] == 0.0 && p.1[1] == 0.0 && p.1[2] == 0.0)
        );
        // Two conductors, two insulations, a jacket; all colored; the route sketch is in the
        // cable's folder.
        assert_eq!(f.bodies.len(), 5);
        assert!(f.bodies.keys().all(|b| f.looks.contains_key(b)));
        let group = f.calls.iter().find(|(c, _)| c == "timeline.group").unwrap();
        assert_eq!(group.1["features"][0], r["route_sketch"]["id"]);
    }

    #[test]
    fn makes_planes_only_where_a_route_can_move_and_hides_them() {
        let mut f = Fake::new();
        // An inserted cable: its ends are held fixed, so its profile and strip cuts need no planes.
        let r = dispatch(&mut f, "insert", &json!({"cable_type": "p2", "length": 80, "strip_a_jacket": 10, "strip_a_insulation": 4})).unwrap();
        let j = r["bodies"]["jacket"].as_str().unwrap();
        dispatch(
            &mut f,
            "edit",
            &json!({"cable": [{"type": "body", "name": j}]}),
        )
        .unwrap();
        let live: Vec<u64> = f.features.iter().map(|x| x.id).collect();
        let planes = |f: &Fake| {
            f.plane_names
                .iter()
                .filter(|(id, _)| live.contains(id) && f.planes.contains_key(id))
                .map(|(_, n)| n.clone())
                .collect::<Vec<_>>()
        };
        assert!(planes(&f).is_empty(), "{:?}", planes(&f));
        assert!(
            f.calls
                .iter()
                .all(|(c, _)| c != "construct.plane.along_path"),
            "not even for a moment"
        );
        // Its profile sketch is hidden; its route sketch isn't, and holds its ends.
        let rs = r["route_sketch"]["id"].as_u64().unwrap();
        assert!(!f.hidden_sketches.contains(&rs));
        assert!(!f.hidden_sketches.is_empty());
        assert!(
            f.fixed
                .iter()
                .any(|(s, p)| *s == rs && dist(*p, [0.0, 0.0, 0.0]) < 1e-9)
        );
        assert!(
            f.fixed
                .iter()
                .any(|(s, p)| *s == rs && dist(*p, [80.0, 0.0, 0.0]) < 1e-9)
        );
        // A cable along a path of your own: that path can move, so its profile follows it on a
        // plane, hidden.
        let s = f.add_lines(&[("w1", [0.0, 50.0, 0.0], [60.0, 50.0, 0.0])]);
        dispatch(
            &mut f,
            "route",
            &json!({"path": [pick(s, "w1")], "cable_type": "c2"}),
        )
        .unwrap();
        let live: Vec<u64> = f.features.iter().map(|x| x.id).collect();
        let left: Vec<String> = f
            .plane_names
            .iter()
            .filter(|(id, _)| live.contains(id) && f.planes.contains_key(id))
            .map(|(_, n)| n.clone())
            .collect();
        assert_eq!(left.len(), 1, "{left:?}");
        assert!(left.iter().all(|n| f.hidden.contains(n)));
    }

    #[test]
    fn insert_goes_round_a_part_and_ignores_meshes() {
        let mut f = Fake::new();
        // Two faces 120 mm apart looking at each other, a block between, and a mesh part.
        f.model_faces.insert("Left".into(), json!({"body": "Left", "faces": [{"index": 0, "centroid": [0, 0, 0], "plane_normal": [1, 0, 0], "area": 4, "exact": true}]}));
        f.model_faces.insert("Right".into(), json!({"body": "Right", "faces": [{"index": 0, "centroid": [120, 0, 0], "plane_normal": [-1, 0, 0], "area": 4, "exact": true}]}));
        f.boxes
            .insert("Block".into(), ([50.0, -10.0, -10.0], [70.0, 10.0, 10.0]));
        f.meshes.insert("Scan".into(), ([-500.0; 3], [500.0; 3]));
        let r = dispatch(&mut f, "insert", &json!({"ends": [{"type": "face", "body": "Left", "index": 0}, {"type": "face", "body": "Right", "index": 0}], "cable_type": "c2", "awg": "18"})).unwrap();
        assert!(r.get("passes_through").is_none(), "{r}");
        let sk = r["route_sketch"]["id"].as_u64().unwrap();
        let pieces = route(&f, sk);
        // A fixed lead out of each face, square to it, and a spline between whose control
        // points go round the block.
        assert_eq!(pieces.len(), 3, "{pieces:?}");
        assert_eq!(pieces[0].0, [0.0; 3]);
        assert_eq!(pieces[2].1, [120.0, 0.0, 0.0]);
        assert!(pieces[0].1[1].abs() < 1e-9 && pieces[0].1[2].abs() < 1e-9 && pieces[0].1[0] > 0.0);
        for w in pieces.windows(2) {
            assert!(dist(w[0].1, w[1].0) < 1e-9);
        }
        let ctrl = f
            .control
            .iter()
            .find(|((s, _), _)| *s == sk)
            .map(|(_, p)| p.clone())
            .unwrap();
        assert!(
            ctrl.iter().any(|q| q[1].abs() > 10.0 || q[2].abs() > 10.0),
            "round the block: {ctrl:?}"
        );
        // Its two end points either side are fixed (so it leaves the leads in line); the rest drag.
        let held = f
            .fixed
            .iter()
            .filter(|(s, p)| *s == sk && ctrl.contains(p))
            .count();
        assert!(held >= 4 && ctrl.len() > held, "{held} of {}", ctrl.len());
        let full = 2.0
            * crate::layout::Section::new(
                &crate::catalog::CableSpec::from_params(&json!({"cable_type": "c2", "awg": "18"}))
                    .unwrap(),
            )
            .bend_size();
        // (Full in the run; at a terminal it may be tighter, to half that.)
        let m = r["min_bend_mm"].as_f64().unwrap();
        assert!(m <= full + 1e-3 && m >= 0.5 * full - 1e-3, "{m} of {full}");
        // The mesh was never asked.
        assert!(
            f.calls
                .iter()
                .all(|(c, a)| c != "inspect.classify_points" || a["body"] != "Scan")
        );
        // Blocked all round: built anyway, saying what it passes through.
        f.boxes.insert(
            "Wall".into(),
            ([55.0, -500.0, -500.0], [65.0, 500.0, 500.0]),
        );
        let r = dispatch(&mut f, "insert", &json!({"ends": [{"type": "face", "body": "Left", "index": 0}, {"type": "face", "body": "Right", "index": 0}], "cable_type": "c1"})).unwrap();
        assert!(
            r["passes_through"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x == "Wall"),
            "{r}"
        );
    }

    #[test]
    fn each_cable_is_its_own_component() {
        let mut f = Fake::new();
        // Working in a part of their own when they insert.
        f.components.insert(500, "Panel".into());
        f.active_component = 500;
        let r = dispatch(&mut f, "insert", &json!({"cable_type": "c2"})).unwrap();
        let c1 = f
            .components
            .iter()
            .find(|(_, n)| *n == "Cable 1")
            .map(|(id, _)| *id)
            .expect("a Cable 1 component");
        assert!(
            f.made_in
                .iter()
                .filter(|(k, _)| k.starts_with("Cable 1"))
                .all(|(_, c)| *c == c1),
            "{:?}",
            f.made_in
        );
        assert_eq!(f.active_component, 500, "back where they were");
        assert_eq!(f.storage().unwrap()["cables"][0]["component"], json!(c1));
        // Stripping it cuts inside its component, and comes back.
        let j = r["bodies"]["jacket"].as_str().unwrap();
        dispatch(
            &mut f,
            "strip",
            &json!({"cable": [{"type": "body", "name": j}], "a_jacket": 10}),
        )
        .unwrap();
        assert!(
            f.made_in
                .iter()
                .filter(|(k, _)| k.starts_with("split"))
                .all(|(_, c)| *c == c1)
        );
        assert_eq!(f.active_component, 500);
        // A second cable: its own component. And one without, when asked.
        dispatch(&mut f, "insert", &json!({"cable_type": "c1"})).unwrap();
        assert!(f.components.values().any(|n| n == "Cable 2"));
        dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c1", "component": false}),
        )
        .unwrap();
        assert!(!f.components.values().any(|n| n == "Cable 3"));
        assert!(
            f.made_in
                .iter()
                .filter(|(k, _)| k.starts_with("Cable 3"))
                .all(|(_, c)| *c == 500)
        );
    }

    #[test]
    fn inserts_a_wire_between_a_hole_and_a_face() {
        let mut f = Fake::new();
        // A round hole rim (radius 2 round (10, 0, 0)) on "Box", and a face of "Plug" looking
        // down -Z at z = 30.
        f.model_edges.insert("Box".into(), json!({"body": "Box", "edges": [
            {"index": 3, "mid": [8, 0, 0], "length": 12.566370614, "start": [12, 0, 0], "end": [12, 0, 0]}
        ]}));
        f.model_faces.insert("Plug".into(), json!({"body": "Plug", "faces": [
            {"index": 2, "centroid": [10, 0, 30], "area": 4, "exact": true, "plane_normal": [0, 0, -1], "point": [10, 0, 30]}
        ]}));
        let r = dispatch(
            &mut f,
            "insert",
            &json!({"ends": [{"type": "edge", "body": "Box", "index": 3, "point": [12, 0, 0]}, {"type": "face", "body": "Plug", "index": 2}], "cable_type": "p1"}),
        )
        .unwrap();
        // From the hole's center straight up into the face, which looks back down at it.
        let sk = r["route_sketch"]["id"].as_u64().unwrap();
        let pieces = route(&f, sk);
        assert_eq!(
            (pieces[0].0, pieces[pieces.len() - 1].1),
            ([10.0, 0.0, 0.0], [10.0, 0.0, 30.0])
        );
        assert!(
            pieces
                .iter()
                .all(|p| p.0[0] == 10.0 && p.1[0] == 10.0 && p.0[1] == 0.0 && p.1[1] == 0.0)
        );
        assert!(
            (r["length_mm"].as_f64().unwrap() - 30.0).abs() < 1e-6,
            "{r}"
        );
        // Too many ends.
        let e = dispatch(
            &mut f,
            "insert",
            &json!({"ends": [{"type": "face"}, {"type": "face"}, {"type": "face"}]}),
        );
        assert!(matches!(e, Err(Error::Invalid { .. })));
    }

    #[test]
    fn breaks_out_conductors_to_their_terminals() {
        let mut f = Fake::new();
        // A 3-conductor cable 100 mm along X from the origin.
        f.model_faces.insert("Socket".into(), json!({"body": "Socket", "faces": [
            {"index": 0, "centroid": [140, 10, 0], "plane_normal": [-1, 0, 0], "area": 4, "exact": true},
            {"index": 1, "centroid": [140, -10, 0], "plane_normal": [-1, 0, 0], "area": 4, "exact": true}
        ]}));
        let r = dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c3", "awg": "14", "length": 100}),
        )
        .unwrap();
        let jacket = r["bodies"]["jacket"].as_str().unwrap().to_string();
        let ins: Vec<String> = r["bodies"]["insulation"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let cu: Vec<String> = r["bodies"]["conductors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v[0].as_str().unwrap().to_string())
            .collect();
        // End B: conductors 1 and 3 to the socket's faces; 2 carries on along the main route.
        let out = dispatch(
            &mut f,
            "breakout",
            &json!({"cable": [{"type": "body", "name": cu[0]}], "end": "b", "jacket": 20, "insulation": 5,
                    "conductor_1": [{"type": "face", "body": "Socket", "index": 0}],
                    "conductor_3": [{"type": "face", "body": "Socket", "index": 1}]}),
        )
        .unwrap();
        assert_eq!(out["strip"]["b"]["breakout"], json!(2), "{out}");
        let rec = f.storage().unwrap()["cables"][0].clone();
        let now = |b: &str| {
            rec["strip"]["renamed"][b]
                .as_str()
                .map(String::from)
                .unwrap_or(b.to_string())
        };
        // The jacket ends 20 mm from end B; conductors 1 and 3 end there too, 2 runs on to the
        // end with 5 mm of its insulation off.
        assert!(
            near(span(&f, &now(&jacket)), (0.0, 80.0)),
            "{:?}",
            span(&f, &now(&jacket))
        );
        for i in [0, 2] {
            assert!(near(span(&f, &now(&ins[i])), (0.0, 80.0)), "insulation {i}");
            assert!(
                near(span(&f, &cu[i]), (0.0, 80.0)),
                "copper {i}: {:?}",
                span(&f, &cu[i])
            );
        }
        assert!(near(span(&f, &now(&ins[1])), (0.0, 95.0)));
        assert!(near(span(&f, &cu[1]), (0.0, 100.0)));
        // Each broken-out conductor runs from where it left the jacket to its face, copper and
        // insulation, the insulation stripped back at the face.
        let extra = rec["strip"]["extra"].as_array().unwrap();
        assert_eq!(extra.len(), 4, "{extra:?}");
        let len = |n: &str| f.bodies[n].s1 - f.bodies[n].s0;
        for k in [0, 2] {
            let cu_len = extra
                .iter()
                .filter(|e| e["conductor"] == json!(k) && e["copper"] == json!(true))
                .map(|e| len(e["name"].as_str().unwrap()))
                .sum::<f64>();
            let ins_len = extra
                .iter()
                .filter(|e| e["conductor"] == json!(k) && e["copper"] == json!(false))
                .map(|e| len(e["name"].as_str().unwrap()))
                .sum::<f64>();
            assert!(
                cu_len - ins_len > 3.0 && cu_len - ins_len < 5.0 + 1e-6,
                "conductor {k}: {cu_len} vs {ins_len}"
            );
        }
        for e in extra {
            assert!(f.looks.contains_key(e["name"].as_str().unwrap()));
        }
        // The runs: one sketch, each run from x = 80 (where the jacket ends) to a socket face,
        // leaving along the cable and arriving square to the face.
        let sk = f
            .sketches
            .iter()
            .find(|(id, _)| route(&f, **id).iter().any(|w| (w.0[0] - 80.0).abs() < 1e-9))
            .map(|(id, _)| *id)
            .unwrap();
        let runs = route(&f, sk);
        let starts: Vec<&(V3, V3, Option<f64>)> = runs
            .iter()
            .filter(|w| (w.0[0] - 80.0).abs() < 1e-9)
            .collect();
        assert_eq!(starts.len(), 2, "{runs:?}");
        let ends: Vec<V3> = runs.iter().map(|w| w.1).filter(|p| p[0] == 140.0).collect();
        assert_eq!(ends.len(), 2, "{runs:?}");
        // Recolor the cable from one of the breakout bodies: IEC, brown/blue/green-yellow.
        let any = extra[0]["name"].as_str().unwrap();
        dispatch(
            &mut f,
            "recolor",
            &json!({"cables": [{"type": "body", "name": any}], "colors": "iec"}),
        )
        .unwrap();
        assert_eq!(f.looks[&now(&ins[0])], "#6d4022");
        assert_eq!(f.looks[&now(&ins[2])], "#9cc43a");
        let green_yellow: Vec<&Value> = extra
            .iter()
            .filter(|e| e["conductor"] == json!(2) && e["copper"] == json!(false))
            .collect();
        assert_eq!(
            f.looks[green_yellow[0]["name"].as_str().unwrap()],
            "#9cc43a"
        );
        assert_eq!(f.looks[&now(&jacket)], "#2b2b2b");
        // Strip again: the breakout stays, the other end gets stripped.
        dispatch(&mut f, "strip", &json!({"cable": [{"type": "body", "name": cu[1]}], "a_jacket": 10, "a_insulation": 4, "b_jacket": 20, "b_insulation": 5})).unwrap();
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert_eq!(rec["strip"]["extra"].as_array().unwrap().len(), 4);
        let j = rec["strip"]["renamed"][&jacket].as_str().unwrap();
        assert!(near(span(&f, j), (10.0, 80.0)), "{:?}", span(&f, j));
        // Unknown bodies and conductors are refused.
        assert!(
            dispatch(
                &mut f,
                "recolor",
                &json!({"cables": [{"type": "body", "name": "Socket"}]})
            )
            .is_err()
        );
        let e = dispatch(
            &mut f,
            "breakout",
            &json!({"cable": [{"type": "body", "name": cu[0]}], "conductor_5": [{"type": "face", "body": "Socket", "index": 0}]}),
        );
        assert!(
            matches!(e, Err(Error::Invalid { ref field, .. }) if field == "conductor_5"),
            "{e:?}"
        );
    }

    /// A 2 mm panel at x = 140..142 with two contact faces looking back at the origin.
    fn panel(f: &mut Fake) {
        f.boxes
            .insert("Panel".into(), ([140.0, -20.0, -20.0], [142.0, 20.0, 20.0]));
        f.model_faces.insert("Panel".into(), json!({"body": "Panel", "faces": [
            {"index": 0, "centroid": [140, 6, 0], "plane_normal": [-1, 0, 0], "area": 4, "exact": true},
            {"index": 1, "centroid": [140, -6, 0], "plane_normal": [-1, 0, 0], "area": 4, "exact": true}
        ]}));
    }

    fn cable_bodies(r: &Value) -> (String, Vec<String>) {
        let cu: Vec<String> = r["bodies"]["conductors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v[0].as_str().unwrap().to_string())
            .collect();
        (r["bodies"]["jacket"].as_str().unwrap().to_string(), cu)
    }

    #[test]
    fn the_panel_changes_how_many_conductors_a_cable_has() {
        let mut f = Fake::new();
        f.boxes
            .insert("Panel".into(), ([140.0, -20.0, -20.0], [142.0, 20.0, 20.0]));
        let faces: Vec<Value> = (0..4).map(|i| json!({"index": i, "centroid": [140, -9 + 6 * i, 0], "plane_normal": [-1, 0, 0], "area": 4, "exact": true})).collect();
        f.model_faces
            .insert("Panel".into(), json!({"body": "Panel", "faces": faces}));
        let r = dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c4", "awg": "18", "length": 100}),
        )
        .unwrap();
        let (jacket, _) = cable_bodies(&r);
        let mut p =
            json!({"cable": [{"type": "body", "name": jacket}], "end": "b", "style": "through"});
        for i in 0..4 {
            p[format!("conductor_{}", i + 1)] =
                json!([{"type": "face", "body": "Panel", "index": i}]);
        }
        dispatch(&mut f, "terminate", &p).unwrap();
        let count = |f: &Fake| {
            f.storage().unwrap()["cables"][0]["bodies"]["conductors"]
                .as_array()
                .unwrap()
                .len()
        };
        let contacts = |f: &Fake| {
            f.storage().unwrap()["cables"][0]["strip"]["breakouts"]["b"]
                .as_array()
                .map(|t| t.iter().filter(|x| !x.is_null()).count())
                .unwrap_or(0)
        };
        assert_eq!((count(&f), contacts(&f)), (4, 4));
        let change = |f: &mut Fake, t: &str| {
            dispatch(f, "panel", &json!({"panel": "cables", "event": "select", "path": "/cables", "row": "Cable 1", "value": null})).unwrap();
            dispatch(f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/cable_type", "row": null, "value": {"text": t}})).unwrap();
            dispatch(f, "apply", &json!({})).unwrap()
        };
        // Fewer: the contacts of conductors it no longer has go, the rest are terminated again.
        let out = change(&mut f, "2 conductor");
        assert_eq!((count(&f), contacts(&f)), (2, 2), "{out}");
        assert!(
            out["notes"].to_string().contains("2 contact(s) dropped"),
            "{out}"
        );
        // More: the new ones carry on along the route, and it says so.
        let out = change(&mut f, "3 conductor");
        assert_eq!((count(&f), contacts(&f)), (3, 2), "{out}");
        assert!(
            out["notes"]
                .to_string()
                .contains("conductor(s) 3-3 are new"),
            "{out}"
        );
        // Custom sizes: the jacket keeps its wall round the new conductors.
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/sizes", "row": null, "value": {"text": "Custom"}})).unwrap();
        dispatch(&mut f, "apply", &json!({})).unwrap();
        let wall = f.storage().unwrap()["cables"][0]["spec"]["jacket_wall"]
            .as_f64()
            .unwrap();
        change(&mut f, "5 conductor");
        let spec = f.storage().unwrap()["cables"][0]["spec"].clone();
        assert_eq!(count(&f), 5);
        assert!(
            (spec["jacket_wall"].as_f64().unwrap() - wall).abs() < 1e-6,
            "{spec}"
        );
    }

    #[test]
    fn panel_edits_arrive_as_a_path_and_a_value() {
        // SolidCraft 0.50 sends a form change as only its path and value, and a click in the
        // list as the row: no "event". Both are noted, and Apply applies them.
        let mut f = Fake::new();
        dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c3", "awg": "18", "length": 80}),
        )
        .unwrap();
        dispatch(
            &mut f,
            "panel",
            &json!({"path": "/cables", "row": "Cable 1"}),
        )
        .unwrap();
        dispatch(
            &mut f,
            "panel",
            &json!({"path": "/edit/colors", "value": {"text": "IEC / EU"}}),
        )
        .unwrap();
        let state = f.user.get("panel").cloned().unwrap_or_default();
        assert_eq!(state["staged"]["colors"], "iec", "{state}");
        let r = dispatch(&mut f, "apply", &json!({})).unwrap();
        assert_eq!(r["changed"], json!(["colors"]), "{r}");
        // Nested as ui_event too.
        dispatch(&mut f, "panel", &json!({"ui_event": {"panel": "cables", "event": "change", "path": "/edit/colors", "value": {"text": "DC / low voltage"}}})).unwrap();
        assert_eq!(f.user["panel"]["staged"]["colors"], "dc");
    }

    #[test]
    fn bunch_needs_two_cables() {
        // (Bunching itself lays earlier cables again, which the fake can't: tools/flows has it.)
        let mut f = Fake::new();
        let r1 = dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "awg": "18", "length": 120}),
        )
        .unwrap();
        let (j1, _) = cable_bodies(&r1);
        let e = dispatch(
            &mut f,
            "bunch",
            &json!({"cables": [{"type": "body", "name": j1}]}),
        )
        .unwrap_err();
        assert!(e.to_string().contains("two or more"), "{e}");
    }

    #[test]
    fn terminate_finishes_the_ends_where_they_are() {
        // Terminate with only a style: the only cable, both its ends, each conductor's bare end
        // in a ferrule where it is: no second pick, no run planned to a contact.
        let mut f = Fake::new();
        dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "awg": "18", "length": 100}),
        )
        .unwrap();
        let sweeps_before = f.calls.iter().filter(|(c, _)| c == "solid.sweep").count();
        let r = dispatch(&mut f, "terminate", &json!({"style": "crimp"}))
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(r["cable"], "Cable 1");
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert_eq!(
            rec["strip"]["in_place"],
            json!({"a": "crimp", "b": "crimp"})
        );
        let extra: Vec<String> = rec["strip"]["extra"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap().to_string())
            .collect();
        for e in ["A", "B"] {
            for k in 1..=2 {
                assert!(
                    extra.contains(&format!("Cable 1 end {e} ferrule {k}")),
                    "{extra:?}"
                );
            }
        }
        assert_eq!(
            f.calls.iter().filter(|(c, _)| c == "solid.sweep").count(),
            sweeps_before,
            "nothing routed"
        );
        // Solder on end A only: end B keeps its ferrules.
        dispatch(&mut f, "terminate", &json!({"style": "solder", "end": "a"})).unwrap();
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert_eq!(
            rec["strip"]["in_place"],
            json!({"a": "solder", "b": "crimp"})
        );
    }

    #[test]
    fn insert_wire_terminates_a_cable_that_has_strips_of_its_own() {
        // Strips set for the cable (or carried over from the last one) and an end terminated:
        // each end is stripped once, after the cable is built (stripping it while building as
        // well cut bodies the first strip had renamed: "no body `Cable 1 jacket`").
        let mut f = Fake::new();
        panel(&mut f);
        let r = dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "awg": "18", "length": 80,
            "strip_a_jacket": 15, "strip_a_insulation": 5, "strip_b_jacket": 15, "strip_b_insulation": 5,
            "b_terminate": true, "b_style": "crimp",
            "b_conductor_1": [{"type": "face", "body": "Panel", "index": 0}], "b_conductor_2": [{"type": "face", "body": "Panel", "index": 1}]}),
        );
        r.unwrap_or_else(|e| panic!("{e:?}"));
        let splits = f
            .calls
            .iter()
            .filter(|(c, p)| {
                c == "solid.split_body" && p["body"].as_str().is_some_and(|b| b.contains("jacket"))
            })
            .count();
        assert_eq!(splits, 2, "the jacket is cut once at each end");
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert_eq!(
            rec["spec"]["strip"]["a_jacket"],
            json!(15.0),
            "the cable keeps its own strips: {}",
            rec["spec"]
        );
    }

    #[test]
    fn insert_wire_terminates_with_spades_and_ferrules_picked_first() {
        // (Spades lie along the face: the fake's straight bodies can't follow that bend from
        // here; see terminates_with_spade_lugs.)
        for style in ["crimp", "solder"] {
            let mut f = Fake::new();
            panel(&mut f);
            // End B's contacts picked, its place not: the cable is planned to arrive at them.
            let r = dispatch(
                &mut f,
                "insert",
                &json!({"cable_type": "c2", "awg": "18", "length": 80,
                "b_terminate": true, "b_style": style,
                "b_conductor_1": [{"type": "face", "body": "Panel", "index": 0}], "b_conductor_2": [{"type": "face", "body": "Panel", "index": 1}]}),
            );
            let r = r.unwrap_or_else(|e| panic!("{style}: {e:?}"));
            let rec = f.storage().unwrap()["cables"][0].clone();
            // The terminated end (its only placed end: end A of the route) has both contacts.
            let (end, targets) = rec["strip"]["breakouts"]
                .as_object()
                .unwrap()
                .iter()
                .next()
                .map(|(k, v)| (k.clone(), v.clone()))
                .unwrap();
            assert_eq!(
                targets
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|t| !t.is_null())
                    .count(),
                2,
                "{style}: {rec}"
            );
            assert_eq!(rec["strip"]["styles"][&end], style);
            // Placed back from the panel (it faces -X at x = 140), leaving away from it.
            let placed = &rec["ends"][0];
            assert_eq!(placed["type"], "placed", "{style}");
            assert!(
                placed["point"][0].as_f64().unwrap() < 140.0 - 10.0,
                "{style}: {placed}"
            );
            let extra: Vec<String> = rec["strip"]["extra"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["name"].as_str().unwrap().to_string())
                .collect();
            match style {
                "crimp" => {
                    for k in 1..=2 {
                        assert!(
                            extra.contains(&format!("Cable 1 ferrule {k}"))
                                && extra.contains(&format!("Cable 1 ferrule {k} collar")),
                            "{extra:?}"
                        );
                    }
                    // 18 AWG is about 0.82 mm²: a gray collar (DIN 46228-4 0.75 mm²).
                    assert!(
                        f.looks[&"Cable 1 ferrule 1 collar".to_string()].contains("9a9a9a"),
                        "{:?}",
                        f.looks.get("Cable 1 ferrule 1 collar")
                    );
                }
                _ => {
                    assert!(extra.iter().any(|e| e == "Cable 1 solder 1"), "{extra:?}");
                }
            }
            let _ = r;
        }
    }

    #[test]
    fn terminates_with_spade_lugs() {
        let mut f = Fake::new();
        // A terminal strip under the cable's end, its top face 3 mm below the cable's axis: the
        // lugs lie on it, their forks round the studs picked.
        f.boxes
            .insert("Strip".into(), ([130.0, -20.0, -13.0], [160.0, 20.0, -3.0]));
        f.model_faces.insert("Strip".into(), json!({"body": "Strip", "faces": [
            {"index": 0, "centroid": [145, 3, -3], "plane_normal": [0, 0, 1], "area": 4, "exact": true},
            {"index": 1, "centroid": [145, -3, -3], "plane_normal": [0, 0, 1], "area": 4, "exact": true}]}));
        let r = dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "awg": "18", "length": 100}),
        )
        .unwrap();
        let (jacket, _) = cable_bodies(&r);
        let out = dispatch(
            &mut f,
            "terminate",
            &json!({"cable": [{"type": "body", "name": jacket}], "end": "b", "style": "spade",
            "conductor_1": [{"type": "face", "body": "Strip", "index": 0}], "conductor_2": [{"type": "face", "body": "Strip", "index": 1}]}),
        );
        let out = out.unwrap();
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert_eq!(rec["strip"]["styles"]["b"], "spade", "{out}");
        let extra: Vec<String> = rec["strip"]["extra"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap().to_string())
            .collect();
        for k in 1..=2 {
            assert!(
                extra.contains(&format!("Cable 1 spade {k}"))
                    && extra.contains(&format!("Cable 1 spade {k} barrel")),
                "{extra:?}"
            );
        }
        assert!(
            !extra.iter().any(|e| e.contains("solder")),
            "no solder on a lug: {extra:?}"
        );
        // The tongue on the face, its fork at the stud; the barrel behind it, toward the cable.
        let tongue = &f.bodies["Cable 1 spade 1"];
        assert!(
            (tongue.o[2] + 3.0).abs() < 1e-6 && (tongue.d[2] - 1.0).abs() < 1e-9,
            "{tongue:?}"
        );
        let barrel = &f.bodies["Cable 1 spade 1 barrel"];
        assert!(barrel.o[0] < 145.0 && barrel.d[0] < -0.99, "{barrel:?}");
        assert!(
            f.looks[&"Cable 1 spade 1".to_string()].contains("b9bcc1"),
            "tinned"
        );
    }

    #[test]
    fn fittings_are_sized_from_the_conductor() {
        use crate::cable::{FerruleSize, SpadeSize};
        let small = SpadeSize::for_copper(0.51);
        let big = SpadeSize::for_copper(2.05);
        assert!(
            small.stud < big.stud
                && small.barrel_in < big.barrel_in
                && small.tongue_width < big.tongue_width
        );
        assert!(big.barrel_in > 2.05 / 2.0 && big.barrel_out > big.barrel_in);
        assert!(
            big.tongue_width > 2.0 * big.barrel_out,
            "the barrel sits on the tongue"
        );
        let f = FerruleSize::for_copper(1.38, 2.2);
        assert!(f.tube_in > 0.69 && f.collar_in > 1.1 && f.tube_length >= 1.5);
        assert_eq!(f.color, "#1c1c1c", "1.5 mm² is black");
    }

    #[test]
    fn terminates_through_a_panel() {
        let mut f = Fake::new();
        panel(&mut f);
        let r = dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "awg": "18", "length": 100}),
        )
        .unwrap();
        let (jacket, cu) = cable_bodies(&r);
        let out = dispatch(&mut f, "terminate", &json!({"cable": [{"type": "body", "name": jacket}], "end": "b", "style": "through",
            "conductor_1": [{"type": "face", "body": "Panel", "index": 0}], "conductor_2": [{"type": "face", "body": "Panel", "index": 1}]}))
        .unwrap();
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert_eq!(rec["strip"]["styles"]["b"], "through");
        // The jacket comes back far enough to fan out: 4x the cable's size, at least 12 mm.
        let now = |b: &str| {
            rec["strip"]["renamed"][b]
                .as_str()
                .map(String::from)
                .unwrap_or(b.to_string())
        };
        let back = (4.0 * rec["outside"].as_f64().unwrap()).max(12.0);
        assert!(
            near(span(&f, &now(&jacket)), (0.0, 100.0 - back)),
            "{:?} vs {back}",
            span(&f, &now(&jacket))
        );
        // Each run goes through the 2 mm panel and 1 mm out of its far side, arriving square.
        let r_c0 = f.storage().unwrap()["cables"][0]["spec"]["conductor_diameter"]
            .as_f64()
            .unwrap()
            / 2.0;
        let tip = 142.0 + (3.0 * r_c0).max(1.0);
        let sk = f
            .sketches
            .keys()
            .copied()
            .find(|id| route(&f, *id).iter().any(|w| (w.1[0] - tip).abs() < 0.05))
            .expect("runs through the panel");
        let ends: Vec<V3> = route(&f, sk)
            .iter()
            .map(|w| w.1)
            .filter(|p| (p[0] - tip).abs() < 0.05)
            .collect();
        assert_eq!(ends.len(), 2, "{:?}", route(&f, sk));
        assert!(
            ends.iter().any(|p| (p[1] - 6.0).abs() < 1e-6)
                && ends.iter().any(|p| (p[1] + 6.0).abs() < 1e-6)
        );
        // The panel doesn't count as in the way.
        assert!(out.get("passes_through").is_none(), "{out}");
        // A solder cone on the far side of each, silver, in solder.
        let extra = rec["strip"]["extra"].as_array().unwrap();
        let solder: Vec<&str> = extra
            .iter()
            .filter(|e| e["solder"] == json!(true))
            .map(|e| e["name"].as_str().unwrap())
            .collect();
        // Per conductor: a cone on the far side, its copper sticking out past it, and a fillet
        // where it goes in (as a 90 degree through-hole joint).
        assert_eq!(solder.len(), 4, "{extra:?}");
        let r_c = rec["spec"]["conductor_diameter"].as_f64().unwrap() / 2.0;
        let out = (3.0 * r_c).max(1.0);
        for s in &solder {
            let b = &f.bodies[*s];
            if s.ends_with("fillet") {
                assert!(
                    (b.o[0] - 140.0).abs() < 0.05 && b.d == [-1.0, 0.0, 0.0],
                    "{b:?}"
                );
            } else {
                assert!(
                    (b.o[0] - 142.0).abs() < 0.05 && b.d == [1.0, 0.0, 0.0],
                    "{b:?}"
                );
                assert!(b.s1 < out - 1e-6, "the copper sticks out past the cone");
            }
            assert_eq!(f.looks[*s], "#c9ccd1");
            assert_eq!(f.materials[*s], "Cable solder");
        }
        // Insulation stops 1 mm short of the face: copper is bare from there through the panel.
        let len = |n: &str| f.bodies[n].s1 - f.bodies[n].s0;
        let bare = |k: u64| {
            let of = |copper: bool| {
                extra
                    .iter()
                    .filter(|e| {
                        e["conductor"] == json!(k)
                            && e["copper"] == json!(copper)
                            && e["solder"] != json!(true)
                    })
                    .map(|e| len(e["name"].as_str().unwrap()))
                    .sum::<f64>()
            };
            of(true) - of(false)
        };
        assert!(
            (bare(0) - (2.02 + tip - 142.0 + 1.0)).abs() < 0.11,
            "{}",
            bare(0)
        );
        // Recoloring keeps the solder silver; stripping the other end keeps the termination.
        dispatch(
            &mut f,
            "recolor",
            &json!({"cables": [{"type": "body", "name": cu[0]}], "colors": "dc"}),
        )
        .unwrap();
        dispatch(
            &mut f,
            "strip",
            &json!({"cable": [{"type": "body", "name": cu[0]}], "a_jacket": 10, "a_insulation": 4}),
        )
        .unwrap();
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert_eq!(rec["strip"]["styles"]["b"], "through");
        let solder: Vec<&str> = rec["strip"]["extra"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["solder"] == json!(true))
            .map(|e| e["name"].as_str().unwrap())
            .collect();
        assert_eq!(solder.len(), 4);
        assert!(solder.iter().all(|s| f.looks[*s] == "#c9ccd1"));
        // A point can't be terminated on: it has no face to go through.
        let rs = r["route_sketch"]["id"].as_u64().unwrap();
        let wire = f.sketches[&rs].wires[0].0.clone();
        let e = dispatch(
            &mut f,
            "terminate",
            &json!({"cable": [{"type": "body", "name": jacket}], "conductor_1": [{"type": "sketch_curve", "sketch": rs, "id": wire}]}),
        );
        assert!(
            matches!(e, Err(Error::Invalid { ref field, .. }) if field == "conductor_1"),
            "{e:?}"
        );
    }

    #[test]
    fn terminates_against_a_face() {
        let mut f = Fake::new();
        panel(&mut f);
        let r = dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "awg": "18", "length": 100}),
        )
        .unwrap();
        let (jacket, _) = cable_bodies(&r);
        dispatch(
            &mut f,
            "terminate",
            &json!({"cable": [{"type": "body", "name": jacket}], "style": "against", "solder": true,
            "conductor_1": [{"type": "face", "body": "Panel", "index": 0}]}),
        )
        .unwrap();
        let rec = f.storage().unwrap()["cables"][0].clone();
        // The run ends lying on the face (lifted by the copper's radius), past its center.
        let r_c = rec["spec"]["conductor_diameter"].as_f64().unwrap() / 2.0;
        let lies = f
            .sketches
            .keys()
            .copied()
            .flat_map(|id| route(&f, id))
            .any(|w| (w.1[0] - (140.0 - r_c)).abs() < 1e-6 && w.1[1] > 6.0);
        assert!(lies, "no run ends on the face");
        let solder: Vec<&Value> = rec["strip"]["extra"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["solder"] == json!(true))
            .collect();
        assert_eq!(solder.len(), 1);
        let b = &f.bodies[solder[0]["name"].as_str().unwrap()];
        assert_eq!((b.o, b.d), ([140.0, 6.0, 0.0], [-1.0, 0.0, 0.0]));
        // Without solder, none.
        dispatch(&mut f, "terminate", &json!({"cable": [{"type": "body", "name": jacket}], "style": "against", "solder": false,
            "conductor_1": [{"type": "face", "body": "Panel", "index": 0}]}))
        .unwrap();
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert!(
            rec["strip"]["extra"]
                .as_array()
                .unwrap()
                .iter()
                .all(|e| e["solder"] != json!(true))
        );
        assert!(
            !f.bodies.keys().any(|k| k.contains("solder")),
            "{:?}",
            f.bodies.keys().collect::<Vec<_>>()
        );
    }

    #[test]
    fn edits_a_cable_in_place() {
        let mut f = Fake::new();
        panel(&mut f);
        f.model_faces.insert("Plug".into(), json!({"body": "Plug", "faces": [
            {"index": 0, "centroid": [0, 6, 0], "plane_normal": [1, 0, 0], "area": 4, "exact": true}
        ]}));
        // (Straight: the fake's bodies are straight prisms.)
        let ends = json!([{"type": "face", "body": "Plug", "index": 0}, {"type": "face", "body": "Panel", "index": 0}]);
        let r = dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "awg": "18", "ends": ends}),
        )
        .unwrap();
        let (jacket, _) = cable_bodies(&r);
        dispatch(&mut f, "terminate", &json!({"cable": [{"type": "body", "name": jacket}], "end": "b", "style": "through",
            "conductor_1": [{"type": "face", "body": "Panel", "index": 0}], "conductor_2": [{"type": "face", "body": "Panel", "index": 1}]}))
        .unwrap();
        let before = f.storage().unwrap()["cables"][0].clone();
        let component = before["component"].clone();
        // Thicker wire, and through a point (on the line, for the fake).
        let marks = f.add_lines(&[]);
        f.sketches
            .get_mut(&marks)
            .unwrap()
            .points
            .push(json!({"id": "m1", "world": [70.0, 6.0, 0.0]}));
        let mark = json!({"type": "sketch_point", "sketch": marks, "id": "m1"});
        let out = dispatch(&mut f, "edit", &json!({"cable": [{"type": "body", "name": jacket}], "change_cable": true, "awg": "16", "waypoints": [mark]})).unwrap();
        assert_eq!(out["route"], "planned again");
        let doc = f.storage().unwrap();
        assert_eq!(doc["cables"].as_array().unwrap().len(), 1);
        let rec = doc["cables"][0].clone();
        assert_eq!(rec["tag"], before["tag"]);
        assert_eq!(rec["component"], component);
        assert_eq!(rec["spec"]["awg"], "16");
        assert_eq!(rec["waypoints"], json!([mark]));
        // The termination is done again on the new route.
        assert_eq!(rec["strip"]["styles"]["b"], "through");
        assert_eq!(
            rec["strip"]["extra"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|e| e["solder"] == json!(true))
                .count(),
            4,
            "{out}"
        );
        // Only the new cable's bodies: none of the old ones left.
        let named: Vec<&String> = f
            .bodies
            .keys()
            .filter(|k| k.starts_with(before["tag"].as_str().unwrap()))
            .collect();
        let owned = |n: &str| {
            serde_json::to_string(&rec)
                .unwrap()
                .contains(&format!("\"{n}\""))
        };
        assert!(named.iter().all(|n| owned(n)), "{named:?}");
        // Clearing the waypoint goes straight again; an edit with no changes is the same cable.
        dispatch(
            &mut f,
            "edit",
            &json!({"cable": [{"type": "body", "name": jacket}], "clear_waypoints": true}),
        )
        .unwrap();
        assert_eq!(f.storage().unwrap()["cables"][0]["waypoints"], json!([]));
        assert_eq!(f.storage().unwrap()["cables"][0]["spec"]["awg"], "16");
        // A bad change leaves the cable as it was.
        // (Cable fields are ignored unless Change cable is on.)
        dispatch(
            &mut f,
            "edit",
            &json!({"cable": [{"type": "body", "name": jacket}], "awg": "10", "cable_type": "p1"}),
        )
        .unwrap();
        assert_eq!(f.storage().unwrap()["cables"][0]["spec"]["awg"], "16");
        let calls = f.calls.len();
        let e = dispatch(
            &mut f,
            "edit",
            &json!({"cable": [{"type": "body", "name": jacket}], "change_cable": true, "awg": "nope"}),
        );
        assert!(e.is_err());
        assert!(
            f.calls[calls..]
                .iter()
                .all(|(c, _)| !c.starts_with("timeline.delete"))
        );
    }

    #[test]
    fn rebuilds_along_a_dragged_route() {
        let mut f = Fake::new();
        let r = dispatch(&mut f, "insert", &json!({"cable_type": "c3", "awg": "18"})).unwrap();
        let (jacket, _) = cable_bodies(&r);
        dispatch(&mut f, "strip", &json!({"cable": [{"type": "body", "name": jacket}], "b_jacket": 10, "b_insulation": 4})).unwrap();
        // Editing the route sketch by hand (the fake's bodies are straight, so it stays straight)
        // may give its curves new ids.
        let rs = r["route_sketch"]["id"].as_u64().unwrap();
        let wires = &mut f.sketches.get_mut(&rs).unwrap().wires;
        assert_eq!(wires.len(), 3);
        for (k, w) in wires.iter_mut().enumerate() {
            w.0 = format!("e{k}");
        }
        let calls = f.calls.len();
        let out = dispatch(
            &mut f,
            "edit",
            &json!({"cable": [{"type": "body", "name": jacket}]}),
        )
        .unwrap();
        assert_eq!(out["route"], "as drawn");
        // Regenerated: the route drawn again as it was (a new sketch at the end of the timeline,
        // the old one gone), the cable built again on it and stripped again: still one cable.
        assert!(!f.sketches.contains_key(&rs));
        assert!(f.calls[calls..].iter().any(|(c, _)| c == "sketch.line3d"));
        let rec = f.storage().unwrap()["cables"][0].clone();
        let rs = rec["path"][0]["sketch"].as_u64().unwrap();
        let first = rec["path"][1]["curve"].as_str().unwrap().to_string();
        let now = rec["strip"]["renamed"][&jacket]
            .as_str()
            .unwrap_or(&jacket)
            .to_string();
        assert!(near(span(&f, &now), (0.0, 40.0)), "{:?}", span(&f, &now));
        assert!((rec["length"].as_f64().unwrap() - 50.0).abs() < 1e-6);
        assert_eq!(rec["kind"], "insert");
        // Route Cable along it would be a second cable on the same route: refused.
        let e = dispatch(
            &mut f,
            "route",
            &json!({"path": [pick(rs, &first)], "cable_type": "c2"}),
        );
        assert!(
            matches!(e, Err(Error::Invalid { ref field, .. }) if field == "path"),
            "{e:?}"
        );
        assert_eq!(f.storage().unwrap()["cables"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn rounds_lines_drawn_in_place_of_part_of_a_route() {
        let mut f = Fake::new();
        let r = dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "awg": "18", "length": 120}),
        )
        .unwrap();
        let rs = r["route_sketch"]["id"].as_u64().unwrap();
        // The middle curve replaced by hand with two lines: a dogleg, sharp corners at each end
        // and in the middle.
        let wires = &mut f.sketches.get_mut(&rs).unwrap().wires;
        assert_eq!(wires.len(), 3);
        let (a, b) = (wires[0].2, wires[2].1);
        let top = [60.0, 30.0, 0.0];
        wires.remove(1);
        wires.push(("u1".into(), a, top, 2));
        wires.push(("u2".into(), top, b, 2));
        let out = dispatch(&mut f, "apply", &json!({"row": "Cable 1"})).unwrap();
        assert_eq!(out["route"], "as drawn, corners rounded", "{out}");
        assert!(
            out["notes"].to_string().contains("3 sharp corner(s)"),
            "{out}"
        );
        // Drawn again: its ends where they were, still one cable (the same one), and its route
        // still the draggable curve between fixed leads.
        let rec = f.storage().unwrap()["cables"].as_array().unwrap().clone();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0]["tag"], "Cable 1");
        let new_rs = rec[0]["path"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["sketch"].as_u64())
            .next()
            .unwrap();
        let wires = &f.sketches[&new_rs].wires;
        assert_eq!(wires.len(), 3, "{wires:?}");
        assert!(
            dist(wires[0].1, [0.0; 3]) < 1e-6 && dist(wires[2].2, [120.0, 0.0, 0.0]) < 1e-6,
            "{wires:?}"
        );
        assert!(wires[1].3 >= 5, "a curve to drag");
        // The curve goes up toward where the lines went.
        let ctrl = f
            .control
            .iter()
            .find(|((s, _), _)| *s == new_rs)
            .map(|(_, c)| c.clone())
            .unwrap();
        let high = ctrl.iter().map(|p| p[1]).fold(0.0, f64::max);
        assert!(high > 15.0 && high <= 30.5, "{high}");
        // Drawn again, it has no sharp corners: nothing more to do.
        let out = dispatch(&mut f, "apply", &json!({})).unwrap();
        assert_eq!(out["changed"], json!([]), "{out}");
    }

    #[test]
    fn leads_can_be_set_and_changed() {
        let mut f = Fake::new();
        let r = dispatch(&mut f, "insert", &json!({"cable_type": "c2", "awg": "18", "length": 120, "lead_a": 30, "strip_a_jacket": 10})).unwrap();
        let lead = |f: &Fake| {
            let rec = f.storage().unwrap()["cables"][0].clone();
            let rs = rec["path"][0]["sketch"].as_u64().unwrap();
            let w = &f.sketches[&rs].wires;
            (dist(w[0].1, w[0].2), dist(w[2].1, w[2].2))
        };
        assert!((lead(&f).0 - 30.0).abs() < 1e-6, "{:?}", lead(&f));
        let auto_b = lead(&f).1;
        // Shorter than its strip: refused.
        let e = dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "length": 120, "lead_a": 5, "strip_a_jacket": 10}),
        )
        .unwrap_err();
        assert!(
            matches!(e, Error::Invalid { ref field, .. } if field == "lead_a"),
            "{e:?}"
        );
        // From the panel: drawn again along the route as it is, the other lead as it was.
        let _ = r;
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "select", "path": "/cables", "row": "Cable 1", "value": null})).unwrap();
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/lead_a", "row": null, "value": {"text": "15"}})).unwrap();
        let out = dispatch(&mut f, "apply", &json!({})).unwrap();
        assert_eq!(out["route"], "as drawn, new leads", "{out}");
        assert!((lead(&f).0 - 15.0).abs() < 1e-6, "{:?}", lead(&f));
        assert!((lead(&f).1 - auto_b).abs() < 1e-6, "{:?}", lead(&f));
        assert_eq!(f.storage().unwrap()["cables"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn inserting_measures_only_nearby_parts_and_no_cables() {
        let mut f = Fake::new();
        for k in 0..3 {
            dispatch(
                &mut f,
                "insert",
                &json!({"cable_type": "c3", "length": 60, "name": format!("Old{k}")}),
            )
            .unwrap();
        }
        f.boxes
            .insert("Near".into(), ([30.0, -20.0, -20.0], [32.0, 20.0, 20.0]));
        f.boxes.insert(
            "Far away".into(),
            ([5000.0, 0.0, 0.0], [5010.0, 10.0, 10.0]),
        );
        let n0 = f.calls.len();
        dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "length": 100, "name": "New"}),
        )
        .unwrap();
        assert_eq!(f.measured_everything, 0, "nothing measures every body");
        // (Boxes come from the parts' edges.)
        let measured: Vec<String> = f.calls[n0..]
            .iter()
            .filter(|(c, _)| c == "model.edges")
            .map(|(_, p)| p["body"].as_str().unwrap().to_string())
            .collect();
        assert!(measured.contains(&"Near".to_string()), "{measured:?}");
        assert!(
            !measured.iter().any(|b| b.starts_with("Old")
                || b == "Far away"
                || b.starts_with("New 1 conductor")),
            "{measured:?}"
        );
    }

    #[test]
    fn the_panel_lists_only_cables_in_the_design() {
        let mut f = Fake::new();
        dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "length": 60, "name": "Gone"}),
        )
        .unwrap();
        dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "length": 60, "name": "Kept"}),
        )
        .unwrap();
        // The first cable's bodies deleted by hand (or undone): its record is still there.
        f.bodies.retain(|b, _| !b.starts_with("Gone 1"));
        dispatch(&mut f, "panel", &json!({})).unwrap();
        assert_eq!(f.panel["/cables/0/id"], "Kept 1");
        assert!(
            f.panel.get("/cables/1/id").is_none(),
            "{:?}",
            f.panel
                .keys()
                .filter(|k| k.starts_with("/cables"))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn lays_on_faces_edges_points_and_holes() {
        use crate::route::Via;
        let mut f = Fake::new();
        // A flat face, picked at a point; a hole's wall; a pin; a block's top edge.
        f.model_faces.insert("Plate".into(), json!({"body": "Plate", "faces": [
            {"index": 0, "centroid": [0, 0, 0], "plane_normal": [0, 0, 1], "area": 100, "exact": true}]}));
        f.boxes
            .insert("Plate".into(), ([-50.0, -50.0, -5.0], [50.0, 50.0, 0.0]));
        f.model_faces.insert("Holed".into(), json!({"body": "Holed", "faces": [
            {"index": 0, "centroid": [0, 0, 0], "plane_normal": null, "point": [3, 0, 0], "area": 50, "exact": true,
             "cylinder": {"origin": [0, 0, 0], "axis": [0, 0, 1], "radius": 3}}]}));
        f.boxes
            .insert("Holed".into(), ([3.0, -20.0, -5.0], [20.0, 20.0, 5.0]));
        f.model_faces.insert("Pin".into(), json!({"body": "Pin", "faces": [
            {"index": 0, "centroid": [0, 0, 0], "plane_normal": null, "point": [0, 2, 0], "area": 50, "exact": true,
             "cylinder": {"origin": [0, 0, 0], "axis": [1, 0, 0], "radius": 2}}]}));
        f.boxes
            .insert("Pin".into(), ([-10.0, -2.0, -2.0], [10.0, 2.0, 2.0]));
        let r = 1.5;
        let face = crate::entries::lay_on(
            &mut f,
            &json!({"type": "face", "body": "Plate", "index": 0, "point": [10, 5, 0]}),
            r,
        )
        .unwrap();
        assert_eq!(
            face,
            Via::Rest {
                at: [10.0, 5.0, 1.5],
                normal: [0.0, 0.0, 1.0]
            }
        );
        let hole = crate::entries::lay_on(
            &mut f,
            &json!({"type": "face", "body": "Holed", "index": 0}),
            r,
        )
        .unwrap();
        assert_eq!(
            hole,
            Via::Axis {
                at: [0.0, 0.0, 0.0],
                axis: [0.0, 0.0, 1.0]
            }
        );
        let pin = crate::entries::lay_on(
            &mut f,
            &json!({"type": "face", "body": "Pin", "index": 0}),
            r,
        )
        .unwrap();
        assert_eq!(
            pin,
            Via::Rest {
                at: [0.0, 3.5, 0.0],
                normal: [0.0, 1.0, 0.0]
            }
        );
        // An edge along Y on top of a block whose middle is below and to -X: over it, its side
        // on the edge.
        f.bodies.insert(
            "Block".into(),
            Body {
                s0: 0.0,
                s1: 20.0,
                area: 100.0,
                offset: [0.0; 3],
                o: [0.0, 0.0, 0.0],
                d: [0.0, 1.0, 0.0],
                hole: 0.0,
            },
        );
        f.model_edges.insert("Block".into(), json!({"body": "Block", "edges": [{"index": 0, "mid": [5.0, 10.0, 5.0], "start": [5.0, 0.0, 5.0], "end": [5.0, 20.0, 5.0], "length": 20.0}]}));
        let Via::Rest { at, normal } = crate::entries::lay_on(
            &mut f,
            &json!({"type": "edge", "body": "Block", "index": 0}),
            r,
        )
        .unwrap() else {
            panic!()
        };
        let s = 0.5_f64.sqrt();
        assert!(
            dist(normal, [s, 0.0, s]) < 1e-9
                && dist(at, [5.0 + 1.5 * s, 10.0, 5.0 + 1.5 * s]) < 1e-9,
            "{at:?} {normal:?}"
        );
        // A sketch point: the center through it.
        let marks = f.add_lines(&[]);
        f.sketches
            .get_mut(&marks)
            .unwrap()
            .points
            .push(json!({"id": "m", "world": [1.0, 2.0, 3.0]}));
        assert_eq!(
            crate::entries::lay_on(
                &mut f,
                &json!({"type": "sketch_point", "sketch": marks, "id": "m"}),
                r
            )
            .unwrap(),
            Via::Point([1.0, 2.0, 3.0])
        );
    }

    #[test]
    fn sweeps_each_layer_once_and_checks_the_names() {
        let mut f = Fake::new();
        let r = dispatch(&mut f, "insert", &json!({"cable_type": "c3", "awg": "18", "conductor": "stranded", "draw_strands": true})).unwrap();
        let sweeps = f.calls.iter().filter(|(c, _)| c == "solid.sweep").count();
        assert_eq!(sweeps, 3, "copper, insulation, jacket");
        assert_eq!(r["bodies"]["conductors"][2].as_array().unwrap().len(), 7);
        // Stranded, strands not drawn: one round conductor each, of the stranded size.
        let mut g = Fake::new();
        let r = dispatch(
            &mut g,
            "insert",
            &json!({"cable_type": "c3", "awg": "18", "conductor": "stranded"}),
        )
        .unwrap();
        assert_eq!(r["bodies"]["conductors"][2].as_array().unwrap().len(), 1);
        // Named out of order: noticed, and each region swept on its own instead.
        let mut f = Fake::new();
        f.misname = true;
        let r = dispatch(&mut f, "insert", &json!({"cable_type": "c3", "awg": "18"})).unwrap();
        let sweeps = f.calls.iter().filter(|(c, _)| c == "solid.sweep").count();
        assert_eq!(sweeps, 1 + 3 + 1 + 3 + 1, "{sweeps}");
        let ins = r["bodies"]["insulation"].as_array().unwrap();
        assert!(ins[0].as_str().unwrap().contains("insulation 1"));
        // Each insulation body holds its own conductor's place.
        let off = |n: &str| f.bodies[n].offset;
        let cu = r["bodies"]["conductors"].as_array().unwrap();
        for i in 0..3 {
            assert!(
                dist(
                    off(ins[i].as_str().unwrap()),
                    off(cu[i][0].as_str().unwrap())
                ) < 1e-6
            );
        }
    }

    #[test]
    fn the_cable_dialog_redoes_only_what_changed() {
        let mut f = Fake::new();
        let r = dispatch(&mut f, "insert", &json!({"cable_type": "c2", "awg": "18", "colors": "nec", "length": 80, "strip_a_jacket": 10, "strip_a_insulation": 4})).unwrap();
        let jacket = r["bodies"]["jacket"].as_str().unwrap().to_string();
        let sweeps = |f: &Fake| f.calls.iter().filter(|(c, _)| c == "solid.sweep").count();
        let before = sweeps(&f);
        // Colors only: recolored, nothing built.
        let mut p =
            crate::object::dialog_params(&crate::store::Document::load(&mut f).unwrap().cables[0]);
        assert_eq!(p["editing"], "Cable 1");
        assert_eq!(p["strip_a_jacket"], 10.0);
        p["colors"] = json!("dc");
        let out = dispatch(&mut f, "cable", &p).unwrap();
        assert_eq!(out["changed"], json!(["colors"]), "{out}");
        assert_eq!(sweeps(&f), before);
        assert_eq!(
            f.storage().unwrap()["cables"][0]["spec"]["scheme"],
            json!("dc")
        );
        // Strips only: stripped again, nothing built.
        let mut p =
            crate::object::dialog_params(&crate::store::Document::load(&mut f).unwrap().cables[0]);
        p["strip_b_jacket"] = json!(12.0);
        p["strip_b_insulation"] = json!(5.0);
        let out = dispatch(&mut f, "cable", &p).unwrap();
        assert_eq!(out["changed"], json!(["strips"]), "{out}");
        assert_eq!(sweeps(&f), before);
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert_eq!(rec["strip"]["lengths"]["b_jacket"], 12.0);
        assert_eq!(rec["strip"]["lengths"]["a_jacket"], 10.0);
        // A thicker gauge: built again, same name, strips redone.
        let mut p =
            crate::object::dialog_params(&crate::store::Document::load(&mut f).unwrap().cables[0]);
        p["awg"] = json!("14");
        let out = dispatch(&mut f, "cable", &p).unwrap();
        assert_eq!(out["changed"], "rebuilt", "{out}");
        assert!(sweeps(&f) > before);
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert_eq!(rec["spec"]["awg"], "14");
        assert_eq!(rec["spec"]["scheme"], json!("dc"));
        assert_eq!(rec["strip"]["lengths"]["b_jacket"], 12.0);
        assert_eq!(f.storage().unwrap()["cables"].as_array().unwrap().len(), 1);
        // Custom outside diameters.
        let mut p =
            crate::object::dialog_params(&crate::store::Document::load(&mut f).unwrap().cables[0]);
        let j = p["jacket_diameter"].as_f64().unwrap();
        p["sizes"] = json!("custom");
        p["jacket_diameter"] = json!(j + 1.0);
        dispatch(&mut f, "cable", &p).unwrap();
        let rec = f.storage().unwrap()["cables"][0].clone();
        assert!(
            (rec["outside"].as_f64().unwrap() - (j + 1.0)).abs() < 1e-6,
            "{}",
            rec["outside"]
        );
        // A dialog that wasn't filled in from this cable is refused, changing nothing.
        let calls = f.calls.len();
        let e = dispatch(
            &mut f,
            "cable",
            &json!({"cable": [{"type": "body", "name": jacket}], "awg": "10"}),
        );
        assert!(
            matches!(e, Err(Error::Invalid { ref field, .. }) if field == "editing"),
            "{e:?}"
        );
        assert!(
            f.calls[calls..]
                .iter()
                .all(|(c, _)| !c.starts_with("solid.") && !c.starts_with("timeline."))
        );
    }

    #[test]
    fn the_cables_panel_edits_the_cable_clicked() {
        let mut f = Fake::new();
        // (Data clear of Power, and last: the fake's bodies are straight, and it only takes
        // down the last features.)
        f.model_faces.insert("Far".into(), json!({"body": "Far", "faces": [{"index": 0, "centroid": [0, 50, 0], "plane_normal": [1, 0, 0], "area": 4, "exact": true}]}));
        dispatch(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "awg": "18", "length": 80, "name": "Power"}),
        )
        .unwrap();
        dispatch(&mut f, "insert", &json!({"cable_type": "p2", "awg": "24", "length": 60, "name": "Data", "ends": [{"type": "face", "body": "Far", "index": 0}]})).unwrap();
        let sweeps = |f: &Fake| f.calls.iter().filter(|(c, _)| c == "solid.sweep").count();
        // The ribbon button: the list, the panel shown, no cable yet.
        dispatch(&mut f, "panel", &json!({})).unwrap();
        assert!(f.panel_shown);
        assert_eq!(f.panel["/cables/0/id"], "Power 1");
        assert_eq!(f.panel["/cables/1/gauge"], "24 AWG");
        assert_eq!(f.panel["/edit/cable"], "(pick one in the list below)");
        // A field changed before a cable is clicked: refused.
        let e = dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/twist", "row": null, "value": {"flag": true}})).unwrap();
        assert!(e.get("refused").is_some());
        assert!(
            f.panel["/edit/pending"]
                .as_str()
                .unwrap()
                .starts_with("Not taken")
        );
        // Click a row: it's the panel's cable, its values fill the form, it's selected.
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "select", "path": "/cables", "row": "Data 1", "value": null})).unwrap();
        assert!(f.selection[0].starts_with("Data 1"));
        assert_eq!(f.panel["/edit/cable"], "Data 1");
        // (Dropdowns hold their choice's title.)
        let title = |k: &str, i: usize| json!(crate::object::choices(k).unwrap()[i].1);
        assert_eq!(f.panel["/edit/cable_type"], title("cable_type", 6));
        assert_eq!(f.panel["/edit/awg"], title("awg", 3));
        assert_eq!(f.panel["/edit/colors"], title("colors", 0));
        assert_eq!(f.panel["/edit/pending"], "none");
        // Changes are noted, shown, not built: a gauge (as shown), a dragged strip length, a
        // color by name.
        let before = sweeps(&f);
        let design_writes = |f: &Fake| f.calls.iter().filter(|(c, _)| c == "storage.set").count();
        let writes = design_writes(&f);
        assert_eq!(
            f.panel["/edit/strip_b_jacket"], "0",
            "numbers are typed, as text"
        );
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/awg", "row": null, "value": {"text": "22 AWG"}})).unwrap();
        // Typed a key at a time: each comes back as typed; "8." isn't a number yet.
        for x in ["8", "8.", "8.5"] {
            dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/strip_b_jacket", "row": null, "value": {"text": x}})).unwrap();
            assert_eq!(f.panel["/edit/strip_b_jacket"], x);
        }
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/strip_b_jacket", "row": null, "value": {"text": "8 mm"}})).unwrap();
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/jacket_color", "row": null, "value": {"text": "Red"}})).unwrap();
        assert_eq!(sweeps(&f), before);
        assert_eq!(
            design_writes(&f),
            writes,
            "the panel doesn't change the design before Apply"
        );
        assert_eq!(f.panel["/edit/awg"], title("awg", 4));
        assert!(
            f.panel["/edit/pending"]
                .as_str()
                .unwrap()
                .starts_with("3 not applied"),
            "{}",
            f.panel["/edit/pending"]
        );
        // A number that isn't one: noted, and Apply says so (and changes nothing).
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/strip_a_jacket", "row": null, "value": {"text": "abc"}})).unwrap();
        assert!(
            f.panel["/edit/pending"]
                .as_str()
                .unwrap()
                .contains("isn't a number"),
            "{}",
            f.panel["/edit/pending"]
        );
        let e = dispatch(&mut f, "apply", &json!({})).unwrap_err();
        assert!(
            matches!(e, Error::Invalid { ref field, .. } if field == "strip_a_jacket"),
            "{e:?}"
        );
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/strip_a_jacket", "row": null, "value": {"text": "0"}})).unwrap();
        // Even across a fresh look at the panel.
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "press", "path": "panel", "row": null, "value": null})).unwrap();
        assert_eq!(f.panel["/edit/awg"], title("awg", 4));
        // Apply: built once with all three.
        let out = dispatch(&mut f, "apply", &json!({"panel": "cables", "event": "press", "path": "apply", "row": null, "value": null})).unwrap();
        assert_eq!(out["changed"], "rebuilt", "{out}");
        assert_eq!(sweeps(&f), before + 3);
        let doc = f.storage().unwrap()["cables"].clone();
        let data = doc
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tag"] == "Data 1")
            .unwrap();
        assert_eq!(data["spec"]["awg"], "22");
        assert_eq!(data["spec"]["jacket_color"], "#c62828");
        assert_eq!(data["strip"]["lengths"]["b_jacket"], 8.0);
        assert_eq!(f.panel["/edit/pending"], "none");
        assert_eq!(f.panel["/edit/strip_b_jacket"], "8");
        // Apply with nothing noted, its route as built: nothing to do (nothing swept).
        let before = sweeps(&f);
        let out = dispatch(&mut f, "apply", &json!({})).unwrap();
        assert_eq!(out["changed"], json!([]), "{out}");
        assert_eq!(sweeps(&f), before);
        // A color alone: recolored, nothing built again.
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/jacket_color", "row": null, "value": {"text": "Blue"}})).unwrap();
        let out = dispatch(&mut f, "apply", &json!({})).unwrap();
        assert_eq!(out["changed"], json!(["colors"]), "{out}");
        assert_eq!(sweeps(&f), before);
        let jacket = f.storage().unwrap()["cables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tag"] == "Data 1")
            .unwrap()["bodies"]["jacket"]
            .as_str()
            .unwrap()
            .to_string();
        let now: Vec<&String> = f.looks.keys().filter(|b| b.starts_with(&jacket)).collect();
        assert!(
            !now.is_empty() && now.iter().all(|b| f.looks[*b].contains("2f63c4")),
            "{:?}",
            f.looks
        );
        // A setting it doesn't use (no jacket color without a jacket... here: roll, round cable):
        // not noted, shown back as "not used".
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/roll", "row": null, "value": {"text": "45"}})).unwrap();
        assert_eq!(
            f.panel["/edit/pending"]
                .as_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap(),
            "roll isn't used by this cable (only a flat cable rolls)"
        );
        assert!(
            f.panel["/edit/roll"]
                .as_str()
                .unwrap()
                .starts_with("not used"),
            "{}",
            f.panel["/edit/roll"]
        );
        let out = dispatch(&mut f, "apply", &json!({})).unwrap();
        assert_eq!(out["changed"], json!([]), "{out}");
        // Discard forgets noted changes; a change back to the cable's own value isn't one.
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/twist", "row": null, "value": {"flag": false}})).unwrap();
        dispatch(&mut f, "discard", &json!({})).unwrap();
        assert_eq!(f.panel["/edit/pending"], "none");
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "change", "path": "/edit/awg", "row": null, "value": {"text": "22 AWG"}})).unwrap();
        assert_eq!(f.panel["/edit/pending"], "none");
        // The other cable is untouched.
        let doc = f.storage().unwrap()["cables"].clone();
        let power = doc
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tag"] == "Power 1")
            .unwrap();
        assert_eq!(power["spec"]["awg"], "18");
        // A stripped cable whose stored piece names went stale still selects (by a body that's there).
        dispatch(&mut f, "panel", &json!({"panel": "cables", "event": "select", "path": "/cables", "row": "Power 1", "value": null})).unwrap();
        assert!(f.selection.iter().all(|b| f.bodies.contains_key(b)));
    }

    #[test]
    fn a_last_cable_saved_with_british_color_names_opens_with_american_ones() {
        let mut f = Fake::new();
        let fresh: Value =
            serde_json::from_str::<Value>(include_str!("../data/new_cable_defaults.json"))
                .map(|d| {
                    Value::Object(
                        d.as_object()
                            .unwrap()
                            .iter()
                            .map(|(k, v)| (k.clone(), v[0].clone()))
                            .collect(),
                    )
                })
                .unwrap();
        dispatch(&mut f, "insert", &json!({"cable_type": "c1", "awg": "18", "jacket": true, "jacket_color": "red"})).unwrap();
        for (old, new) in [("grey", "gray"), ("violet", "purple")] {
            let mut last = f.user_get("last-cable").unwrap();
            last["jacket_color"] = json!(old);
            f.user_set("last-cable", &last).unwrap();
            let out = crate::update_fields(&mut f, "insert", &fresh);
            assert_eq!(out["jacket_color"]["value"], json!(new), "{out}");
        }
    }

    #[test]
    fn the_next_cable_starts_from_the_last_ones_settings() {
        let mut f = Fake::new();
        let fresh: Value =
            serde_json::from_str::<Value>(include_str!("../data/new_cable_defaults.json"))
                .map(|d| {
                    Value::Object(
                        d.as_object()
                            .unwrap()
                            .iter()
                            .map(|(k, v)| (k.clone(), v[0].clone()))
                            .collect(),
                    )
                })
                .unwrap();
        // Nothing made yet: the dialog's own defaults stand (no values sent).
        let out = crate::update_fields(&mut f, "insert", &fresh);
        assert!(out.get("cable_type").is_none(), "{out}");
        dispatch(&mut f, "insert", &json!({"cable_type": "c3", "awg": "14", "length": 80, "name": "Power", "colors": "iec", "strip_a_jacket": 10.0, "component": false})).unwrap();
        // The next dialog: those settings in every field (ends and length aside), sizes from them.
        let out = crate::update_fields(&mut f, "insert", &fresh);
        for (k, v) in [
            ("cable_type", json!("c3")),
            ("awg", json!("14")),
            ("name", json!("Power")),
            ("colors", json!("iec")),
            ("strip_a_jacket", json!(10.0)),
            ("component", json!(false)),
        ] {
            assert_eq!(out[k]["value"], v, "{k}: {out}");
        }
        assert!(out.get("length").is_none_or(|l| l.get("value").is_none()));
        let c3_14 = CableSpec::from_params(&json!({"cable_type": "c3", "awg": "14"}))
            .unwrap()
            .diameters()
            .2
            .unwrap();
        assert!(
            (out["jacket_diameter"]["value"].as_f64().unwrap() - c3_14).abs() < 1e-3,
            "{out}"
        );
        // A different type chosen: its own colors (the dialog's default for it), its own sizes.
        let mut pairs = fresh.clone();
        pairs["cable_type"] = json!("p2");
        pairs["colors"] = json!("tia568");
        let out = crate::update_fields(&mut f, "insert", &pairs);
        assert!(out.get("colors").is_none(), "{out}");
        let p2_14 = CableSpec::from_params(&json!({"cable_type": "p2", "awg": "14"}))
            .unwrap()
            .diameters()
            .2
            .unwrap();
        assert!(
            (out["jacket_diameter"]["value"].as_f64().unwrap() - p2_14).abs() < 1e-3,
            "{out}"
        );
        // Kept in the user's own storage (other designs too), not the design.
        assert_eq!(f.user["last-cable"]["awg"], "14");
    }

    #[test]
    fn samples_make_every_type() {
        let mut f = Fake::new();
        assert!(
            dispatch(&mut f, "samples", &json!({"length": 10})).is_err(),
            "too short"
        );
        let r = dispatch(&mut f, "samples", &json!({"length": 60, "colors": "iec"})).unwrap();
        assert_eq!(r["cables"], json!(16));
        let names: Vec<&str> = r["made"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["cable"].as_str().unwrap())
            .collect();
        assert!(
            names.contains(&"Sample 4 pair flat 1") && names.contains(&"Sample 1 conductor 1"),
            "{names:?}"
        );
        // Sixteen cables stored, every body colored, end A stripped (12 mm jacket, 5 mm insulation).
        let doc = f.storage().unwrap();
        assert_eq!(doc["cables"].as_array().unwrap().len(), 16);
        assert!(f.bodies.keys().all(|b| f.looks.contains_key(b)));
        for rec in doc["cables"].as_array().unwrap() {
            for (orig, now) in rec["strip"]["renamed"].as_object().unwrap() {
                let (s0, s1) = span(&f, now.as_str().unwrap());
                let want = if orig.ends_with("jacket") { 12.0 } else { 5.0 };
                assert!(
                    (s0 - want).abs() < 1e-6 && (s1 - 60.0).abs() < 1e-6,
                    "{orig}: {s0}..{s1}"
                );
            }
        }
    }
}
