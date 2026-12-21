//! What the plugin keeps in the design (`storage@0.1`): one record per cable, so Strip Cable
//! Ends can find a cable from any of its bodies and strip it again.

use crate::catalog::{CableSpec, Strip};
use crate::geom::V3;
use crate::host::{Error, Host, Result};
use crate::path::PathPick;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The data format this version writes (the manifest's `data_format`).
pub const DATA_FORMAT: u64 = 1;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Bodies {
    pub jacket: Option<String>,
    /// One per conductor, in layout order.
    pub insulation: Vec<String>,
    /// One list per conductor: one body, or a body per strand.
    pub conductors: Vec<Vec<String>>,
}

impl Bodies {
    pub fn all(&self) -> Vec<String> {
        let mut v: Vec<String> = self.jacket.iter().cloned().collect();
        v.extend(self.insulation.iter().cloned());
        v.extend(self.conductors.iter().flatten().cloned());
        v
    }
}

/// A body's look, kept so pieces left by stripping get it again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub color: String,
    pub metallic: f64,
    pub roughness: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StripState {
    pub lengths: Strip,
    /// Per end ("a", "b"): where each conductor goes once it leaves the jacket, as the picks
    /// were made (`None`: it carries on along the main route). Empty: no breakout there.
    #[serde(default)]
    pub breakouts: BTreeMap<String, Vec<Option<Value>>>,
    /// The timeline folder holding the strip's and breakouts' features, to delete before
    /// terminating the cable again.
    pub group: Option<u64>,
    /// Those features (when there is no folder).
    pub features: Vec<u64>,
    /// Each stripped body's name now: original name → the piece that is left.
    pub renamed: BTreeMap<String, String>,
    /// Bodies the breakouts added: each conductor's own run to its terminal.
    #[serde(default)]
    pub extra: Vec<ExtraBody>,
    /// Per end ("a", "b"): how its broken-out conductors end: "route" (where picked, stripped by
    /// the end's insulation length), "through" (bent through the face, soldered on the far
    /// side) or "against" (laid on the face, soldered over).
    #[serde(default)]
    pub styles: BTreeMap<String, String>,
    /// Whether terminations get solder.
    #[serde(default = "yes")]
    pub solder: bool,
    /// Per end ("a", "b"): finished where it is, its conductors' ends fitted ("crimp": a
    /// ferrule each; "solder": a solder joint each) on the face the end was picked on.
    #[serde(default)]
    pub in_place: BTreeMap<String, String>,
}

impl Default for StripState {
    fn default() -> Self {
        StripState {
            lengths: Default::default(),
            breakouts: BTreeMap::new(),
            group: None,
            features: Vec::new(),
            renamed: BTreeMap::new(),
            extra: Vec::new(),
            styles: BTreeMap::new(),
            solder: true,
            in_place: BTreeMap::new(),
        }
    }
}

fn yes() -> bool {
    true
}

/// A body a breakout added.
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtraBody {
    pub name: String,
    /// Which conductor, in layout order.
    pub conductor: usize,
    /// Copper (else the conductor's insulation).
    pub copper: bool,
    /// Solder at a termination.
    #[serde(default)]
    pub solder: bool,
    /// A spade lug or a ferrule's metal tube.
    #[serde(default)]
    pub lug: bool,
    /// A ferrule's plastic collar, its color (#rrggbb).
    #[serde(default)]
    pub collar: Option<String>,
    /// A piece of one of the cable's own bodies (a strip's cut crossed it further along): which,
    /// so it's colored as that body is.
    #[serde(default)]
    pub of: Option<String>,
    /// A broken-out conductor's run (points along it) and its radius, on one of its bodies:
    /// other cables keep off it as they do off a cable's route.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub run: Vec<V3>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub run_r: f64,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CableRecord {
    /// The cable's unique name prefix, e.g. "Cable 3".
    pub tag: String,
    pub spec: CableSpec,
    /// The path's pieces in order from end A.
    pub path: Vec<PathPick>,
    /// How it was made: "insert" (a planned route between `ends`) or "route" (along curves).
    #[serde(default)]
    pub kind: String,
    /// Insert Wire's ends as they were picked, and the points it passes through.
    #[serde(default)]
    pub ends: Vec<Value>,
    #[serde(default)]
    pub waypoints: Vec<Value>,
    /// The straight leads its route sketch holds fixed (start, end): its ends.
    #[serde(default)]
    pub fixed: Vec<(V3, V3)>,
    /// Insert Wire's length, for fewer than two ends.
    #[serde(default)]
    pub insert_length: Option<f64>,
    /// Where end A was, so a one-piece path is read the same way round again.
    #[serde(default)]
    pub end_a: Option<V3>,
    pub bodies: Bodies,
    pub looks: BTreeMap<String, Look>,
    /// The component the cable is built in, when it has one of its own.
    #[serde(default)]
    pub component: Option<u64>,
    /// The timeline folder holding the cable's features.
    pub group: Option<u64>,
    pub features: Vec<u64>,
    /// The cable's outside size, mm.
    pub outside: f64,
    /// Its length, mm, when it was last built or stripped.
    pub length: f64,
    #[serde(default)]
    pub strip: StripState,
    /// The route's corners as planned (its ends, its turns) and each one's radius: what Bunch
    /// lays the others beside (checked against the route as drawn: a route dragged since is read
    /// from its drawing instead).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corners: Vec<V3>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corner_r: Vec<f64>,
    /// Laid with others by Bunch (and maybe dressed): a run later wires join, as they would a
    /// harness, rather than run beside it on their own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bunched: bool,
}

impl CableRecord {
    /// Whether `body` is one of this cable's bodies, under its first name or as a piece left by
    /// stripping.
    pub fn owns(&self, body: &str) -> bool {
        self.bodies.all().iter().any(|b| b == body)
            || self.strip.renamed.values().any(|b| b == body)
            || self.strip.extra.iter().any(|e| e.name == body)
    }

    /// Each body's name now: stripped layers by the piece that is left.
    pub fn current(&self, body: &str) -> String {
        self.strip
            .renamed
            .get(body)
            .cloned()
            .unwrap_or_else(|| body.to_string())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    #[serde(default)]
    pub cables: Vec<CableRecord>,
    /// Older versions kept the Cables panel's state here (now in the user's own storage, so
    /// the panel never changes the design): read and dropped.
    #[serde(default, skip_serializing)]
    pub panel: PanelState,
}

/// The Cables panel's state for one design: the cable it edits and the changes noted for it,
/// not yet applied. Kept in the user's own storage (SolidCraft's user storage), not in the
/// design: clicking and typing in the panel changes nothing in the design, and makes no undo
/// step, until Apply.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PanelState {
    /// The design it is for (another design's panel state is ignored).
    #[serde(default)]
    pub design: String,
    pub cable: Option<String>,
    pub staged: BTreeMap<String, Value>,
}

impl PanelState {
    const KEY: &'static str = "panel";

    /// The open design's panel state (empty for a design it wasn't kept for).
    pub fn load(h: &mut dyn Host) -> PanelState {
        let design = h.design_id().unwrap_or_default();
        match h
            .user_get(Self::KEY)
            .and_then(|v| serde_json::from_value::<PanelState>(v).ok())
        {
            Some(p) if p.design == design => p,
            _ => PanelState {
                design,
                ..Default::default()
            },
        }
    }

    pub fn save(&self, h: &mut dyn Host) -> Result<()> {
        let v = serde_json::to_value(self).map_err(|e| Error::unsupported(e.to_string()))?;
        h.user_set(Self::KEY, &v)
    }
}

impl Document {
    pub fn load(h: &mut dyn Host) -> Result<Document> {
        let reply = h.run("storage.get", &json!({}))?;
        if reply.get("read_only").and_then(Value::as_bool) == Some(true) {
            return Err(Error::unsupported(
                "this design's cable data was saved by a newer version of CableCauldron: update the plugin to edit it",
            ));
        }
        match reply.get("document") {
            None | Some(Value::Null) => Ok(Document::default()),
            Some(doc) => serde_json::from_value(doc.clone()).map_err(|e| {
                Error::unsupported(format!("the design's cable data can't be read: {e}"))
            }),
        }
    }

    pub fn save(&self, h: &mut dyn Host) -> Result<()> {
        let doc = serde_json::to_value(self).map_err(|e| Error::unsupported(e.to_string()))?;
        h.run("storage.set", &json!({"document": doc}))?;
        Ok(())
    }

    pub fn find_by_body(&mut self, body: &str) -> Option<&mut CableRecord> {
        self.cables.iter_mut().find(|c| c.owns(body))
    }

    pub fn upsert(&mut self, rec: CableRecord) {
        match self.cables.iter_mut().find(|c| c.tag == rec.tag) {
            Some(slot) => *slot = rec,
            None => self.cables.push(rec),
        }
    }
}
