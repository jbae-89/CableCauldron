//! The cable choices, their sizes per AWG and the Route Cable parameters.

use crate::colors::Scheme;
use crate::host::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The AWG table shared with the manifest generator (tools/gen_manifest.py).
const AWG_JSON: &str = include_str!("../data/awg.json");

#[derive(Debug, Clone, Deserialize)]
pub struct AwgSize {
    pub awg: String,
    /// Solid bare conductor diameter, mm.
    pub conductor: f64,
    /// Insulation wall, mm.
    pub insulation: f64,
    /// Jacket wall, mm.
    pub jacket: f64,
    /// Default lay length, mm.
    pub lay: f64,
}

#[derive(Debug, Deserialize)]
struct AwgTable {
    sizes: Vec<AwgSize>,
    stranded_scale: f64,
}

/// The gauge table, read once.
fn table() -> &'static AwgTable {
    static TABLE: std::sync::OnceLock<AwgTable> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(AWG_JSON).expect("data/awg.json is valid"))
}

pub fn awg_size(awg: &str) -> Option<AwgSize> {
    table().sizes.iter().find(|s| s.awg == awg).cloned()
}

/// Every gauge in the table, thinnest first.
pub fn awg_sizes() -> Vec<String> {
    table().sizes.iter().map(|s| s.awg.clone()).collect()
}

/// How much larger a 7-strand conductor is than a solid one of the same gauge.
pub fn stranded_scale() -> f64 {
    table().stranded_scale
}

/// The nine cable choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CableType {
    /// `n` single conductors, 1..=5 (up to 10 for an assembled cable).
    Conductors(u8),
    /// `n` pairs, 1..=4.
    Pairs(u8),
}

impl CableType {
    pub fn parse(s: &str) -> Option<Self> {
        let (kind, n) = s.split_at(1);
        let n: u8 = n.parse().ok()?;
        match kind {
            "c" if (1..=10).contains(&n) => Some(CableType::Conductors(n)),
            "p" if (1..=4).contains(&n) => Some(CableType::Pairs(n)),
            _ => None,
        }
    }
    pub fn id(self) -> String {
        match self {
            CableType::Conductors(n) => format!("c{n}"),
            CableType::Pairs(n) => format!("p{n}"),
        }
    }
    pub fn title(self) -> String {
        match self {
            CableType::Conductors(1) => "1 conductor".into(),
            CableType::Conductors(n) if n > 5 => format!("{n} core"),
            CableType::Conductors(n) => format!("{n} conductor"),
            CableType::Pairs(1) => "1 pair".into(),
            CableType::Pairs(n) => format!("{n} pair"),
        }
    }
    /// How many insulated conductors it holds.
    pub fn count(self) -> usize {
        match self {
            CableType::Conductors(n) => n as usize,
            CableType::Pairs(n) => 2 * n as usize,
        }
    }
    /// Whether it can be made flat: 2-5 conductors, 2-4 pairs.
    pub fn can_be_flat(self) -> bool {
        matches!(self, CableType::Conductors(2..=5) | CableType::Pairs(2..=4))
    }
    pub fn is_pairs(self) -> bool {
        matches!(self, CableType::Pairs(_))
    }
    pub fn all() -> Vec<CableType> {
        (1..=5)
            .map(CableType::Conductors)
            .chain((1..=4).map(CableType::Pairs))
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Round,
    Flat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Conductor {
    Solid,
    /// Seven strands: one in the middle, six round it.
    Stranded,
}

/// How far to strip back each layer at each end, mm from the end. 0: not stripped.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Strip {
    pub a_jacket: f64,
    pub a_insulation: f64,
    pub b_jacket: f64,
    pub b_insulation: f64,
}

impl Strip {
    pub fn is_none(&self) -> bool {
        self.a_jacket <= 0.0
            && self.a_insulation <= 0.0
            && self.b_jacket <= 0.0
            && self.b_insulation <= 0.0
    }

    /// Read `<prefix>a_jacket` and the rest from params (absent: 0).
    pub fn from_params(p: &Value, prefix: &str) -> Result<Self> {
        let get = |k: &str| -> Result<f64> {
            let key = format!("{prefix}{k}");
            match p.get(&key) {
                None | Some(Value::Null) => Ok(0.0),
                Some(v) => {
                    let x = v
                        .as_f64()
                        .ok_or_else(|| Error::invalid(&key, "must be a number of mm"))?;
                    if !(0.0..=100_000.0).contains(&x) {
                        return Err(Error::invalid(&key, "must be 0 or more (mm)"));
                    }
                    Ok(x)
                }
            }
        };
        Ok(Strip {
            a_jacket: get("a_jacket")?,
            a_insulation: get("a_insulation")?,
            b_jacket: get("b_jacket")?,
            b_insulation: get("b_insulation")?,
        })
    }

    /// Checks the lengths make sense for a cable `length` mm long, with or without a jacket.
    pub fn check(&self, length: f64, jacket: bool, prefix: &str) -> Result<()> {
        let f = |k: &str| format!("{prefix}{k}");
        if jacket {
            if self.a_insulation > self.a_jacket + 1e-9 {
                return Err(Error::invalid(
                    &f("a_insulation"),
                    "end A: strip the jacket at least as far back as the insulation",
                ));
            }
            if self.b_insulation > self.b_jacket + 1e-9 {
                return Err(Error::invalid(
                    &f("b_insulation"),
                    "end B: strip the jacket at least as far back as the insulation",
                ));
            }
            if self.a_jacket + self.b_jacket >= length - 1e-6
                && (self.a_jacket > 0.0 || self.b_jacket > 0.0)
            {
                return Err(Error::invalid(
                    &f("a_jacket"),
                    format!(
                        "the jacket strip lengths ({:.1} + {:.1} mm) leave no jacket on a {:.1} mm cable",
                        self.a_jacket, self.b_jacket, length
                    ),
                ));
            }
        }
        if self.a_insulation + self.b_insulation >= length - 1e-6
            && (self.a_insulation > 0.0 || self.b_insulation > 0.0)
        {
            return Err(Error::invalid(
                &f("a_insulation"),
                format!(
                    "the insulation strip lengths ({:.1} + {:.1} mm) leave no insulation on a {:.1} mm cable",
                    self.a_insulation, self.b_insulation, length
                ),
            ));
        }
        Ok(())
    }
}

/// Everything Route Cable needs to know about the cable itself (not its path).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CableSpec {
    pub name: String,
    pub cable_type: CableType,
    pub shape: Shape,
    pub awg: String,
    pub conductor: Conductor,
    /// Conductor outside diameter, mm.
    pub conductor_diameter: f64,
    /// Insulation wall, mm.
    pub insulation_wall: f64,
    pub jacket: bool,
    /// Jacket wall, mm.
    pub jacket_wall: f64,
    pub scheme: Scheme,
    /// `#rrggbb`, overriding the scheme's jacket color.
    pub jacket_color: Option<String>,
    /// Whether the conductors twist along the path (round cables only).
    pub twist: bool,
    /// One full turn every this many mm.
    pub lay_length: f64,
    /// Turns the cross-section about the path, degrees: which way a flat cable lies.
    pub roll_deg: f64,
    /// The tightest bend a new route gets, as a multiple of the cable's outside size.
    #[serde(default = "default_min_bend")]
    pub min_bend: f64,
    pub strip: Strip,
    /// A stranded conductor drawn as its seven strands (else as one round conductor of the
    /// stranded size: far quicker to build). Cables from before 0.7 drew them.
    #[serde(default = "drawn_before")]
    pub draw_strands: bool,
    /// The straight lead out of each end (A, B), mm: 0 is automatic (the end's strip + 1 mm,
    /// at least 2x the cable's size).
    #[serde(default)]
    pub leads: [f64; 2],
}

fn drawn_before() -> bool {
    true
}

fn default_min_bend() -> f64 {
    2.0
}

fn num(p: &Value, key: &str, default: f64, min: f64, max: f64) -> Result<f64> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => {
            let x = v
                .as_f64()
                .ok_or_else(|| Error::invalid(key, "must be a number"))?;
            if !(min..=max).contains(&x) {
                return Err(Error::invalid(
                    key,
                    format!("must be between {min} and {max}"),
                ));
            }
            Ok(x)
        }
    }
}

fn text<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn flag(p: &Value, key: &str, default: bool) -> Result<bool> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(Error::invalid(key, "must be true or false")),
    }
}

pub fn valid_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// The color picker's named colors: id, title, #rrggbb. (`scheme`: the scheme's own;
/// `custom`: the #rrggbb field.)
pub const COLORS: [(&str, &str, &str); 14] = [
    ("black", "Black", "#1c1c1c"),
    ("white", "White", "#f2f2f2"),
    ("gray", "Gray", "#8c8c8c"),
    ("red", "Red", "#c62828"),
    ("orange", "Orange", "#ef7d1a"),
    ("yellow", "Yellow", "#f2c40f"),
    ("green", "Green", "#2e9a3c"),
    ("blue", "Blue", "#2f63c4"),
    ("purple", "Purple", "#7b3fb0"),
    ("brown", "Brown", "#6d4022"),
    ("pink", "Pink", "#e86aa0"),
    ("green-yellow", "Green-yellow", "#9cc43a"),
    ("tan", "Tan", "#c9a86b"),
    ("clear", "Clear / natural", "#e8e2cf"),
];

/// The picker's id for a color: a named one, or `custom`.
pub fn color_id(hex: &str) -> &'static str {
    COLORS
        .iter()
        .find(|c| c.2.eq_ignore_ascii_case(hex))
        .map_or("custom", |c| c.0)
}

/// A color as #rrggbb: given so (`#a1b2c3`, `a1b2c3`, `#abc`), or by a common name.
pub fn parse_color(s: &str) -> Option<String> {
    let t = s.trim().to_ascii_lowercase();
    let bare = t.trim_start_matches('#');
    if bare.len() == 6 && bare.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!("#{bare}"));
    }
    if bare.len() == 3 && t.starts_with('#') && bare.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!(
            "#{}",
            bare.chars().flat_map(|c| [c, c]).collect::<String>()
        ));
    }
    let key = match t.replace([' ', '-', '_'], "").as_str() {
        "grey" => "gray".to_string(),
        "violet" => "purple".to_string(),
        "natural" | "clear/natural" => "clear".to_string(),
        other => other.to_string(),
    };
    COLORS
        .iter()
        .find(|c| c.0.replace('-', "") == key)
        .map(|c| c.2.to_string())
}

impl CableSpec {
    /// Each conductor's insulation color, in layout order: the scheme's, but a single wire with no
    /// jacket takes the color picked for it (the Color picker colors the jacket, or a lone wire).
    pub fn insulation(&self) -> Vec<crate::colors::Color> {
        let mut v = self.scheme.insulation(self.cable_type);
        if self.cable_type == CableType::Conductors(1)
            && !self.jacket
            && let Some(hex) = &self.jacket_color
        {
            let named = COLORS.iter().find(|c| c.2.eq_ignore_ascii_case(hex));
            let (name, hex): (&'static str, &'static str) = match named {
                Some(c) => (c.0, c.2),
                // (A custom color: kept for the run; there are few.)
                None => ("custom", Box::leak(hex.clone().into_boxed_str())),
            };
            v = vec![crate::colors::Color { name, hex }];
        }
        v
    }

    /// Read the Route Cable parameters. Absent fields (a hidden dialog row, an agent leaving one
    /// out) take the same defaults the dialog shows.
    pub fn from_params(p: &Value) -> Result<Self> {
        let type_id = text(p, "cable_type").unwrap_or("p1");
        let cable_type = CableType::parse(type_id).ok_or_else(|| {
            Error::invalid(
                "cable_type",
                format!("unknown cable type `{type_id}` (c1..c5 conductors, p1..p4 pairs)"),
            )
        })?;
        let shape = match text(p, "layout") {
            None | Some("round") => Shape::Round,
            Some("flat") if cable_type.can_be_flat() => Shape::Flat,
            Some("flat") => {
                return Err(Error::invalid(
                    "layout",
                    format!("a {} cable is round only", cable_type.title()),
                ));
            }
            Some(o) => {
                return Err(Error::invalid(
                    "layout",
                    format!("unknown layout `{o}` (round or flat)"),
                ));
            }
        };
        let awg = text(p, "awg").unwrap_or("22").to_string();
        let size = awg_size(&awg)
            .ok_or_else(|| Error::invalid("awg", format!("unknown gauge `{awg}`")))?;
        let conductor = match text(p, "conductor") {
            None | Some("solid") => Conductor::Solid,
            Some("stranded") => Conductor::Stranded,
            Some(o) => {
                return Err(Error::invalid(
                    "conductor",
                    format!("unknown conductor `{o}` (solid or stranded)"),
                ));
            }
        };
        let default_d = match conductor {
            Conductor::Solid => size.conductor,
            Conductor::Stranded => size.conductor * stranded_scale(),
        };
        // Sizes: from the gauge's table, or each layer's own outside diameter (custom). Older
        // fields (walls) are still read.
        let custom = match text(p, "sizes") {
            None => [
                "conductor_diameter",
                "insulation_diameter",
                "jacket_diameter",
                "insulation_wall",
                "jacket_wall",
            ]
            .iter()
            .any(|k| p.get(*k).is_some_and(|v| !v.is_null())),
            Some("gauge") => false,
            Some("custom") => true,
            Some(o) => {
                return Err(Error::invalid(
                    "sizes",
                    format!("unknown sizes `{o}` (gauge or custom)"),
                ));
            }
        };
        let jacket = flag(p, "jacket", cable_type != CableType::Conductors(1))?;
        let (conductor_diameter, insulation_wall, jacket_wall) = if custom {
            let d_c = num(p, "conductor_diameter", default_d, 0.05, 50.0)?;
            let ins = match p.get("insulation_diameter").and_then(Value::as_f64) {
                Some(d) => {
                    if d < d_c + 0.04 - 1e-9 {
                        return Err(Error::invalid(
                            "insulation_diameter",
                            format!(
                                "at least {:.2} mm: the conductor is {d_c:.2} mm",
                                d_c + 0.04
                            ),
                        ));
                    }
                    (d - d_c) / 2.0
                }
                None => num(p, "insulation_wall", size.insulation, 0.02, 20.0)?,
            };
            (d_c, ins, 0.0)
        } else {
            (default_d, size.insulation, size.jacket)
        };
        let jacket_given = custom
            .then(|| p.get("jacket_diameter").and_then(Value::as_f64))
            .flatten();
        let jacket_wall = if custom && jacket_given.is_none() {
            num(p, "jacket_wall", size.jacket, 0.05, 20.0)?
        } else {
            jacket_wall
        };
        let scheme_id = text(p, "colors").unwrap_or(if cable_type.is_pairs() {
            "tia568"
        } else {
            "nec"
        });
        let scheme = Scheme::parse(scheme_id).ok_or_else(|| {
            Error::invalid("colors", format!("unknown color scheme `{scheme_id}`"))
        })?;
        // The picker: the scheme's own, a named color, or Custom with its #rrggbb.
        let jacket_color = match text(p, "jacket_color")
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            None | Some("scheme") => None,
            Some("custom") => {
                let c = text(p, "jacket_color_hex").map(str::trim).unwrap_or("");
                Some(parse_color(c).ok_or_else(|| {
                    Error::invalid(
                        "jacket_color_hex",
                        format!("`{c}` is not a color: #rrggbb (or a name like red)"),
                    )
                })?)
            }
            Some(c) => Some(parse_color(c).ok_or_else(|| {
                Error::invalid(
                    "jacket_color",
                    format!("`{c}` is not a color: #rrggbb or a name like red, blue, black"),
                )
            })?),
        };
        let can_twist = shape == Shape::Round && cable_type.count() > 1;
        // Off unless asked for: a twisted sweep is 10-25x slower, and a jacket hides it.
        let twist = can_twist && flag(p, "twist", false)?;
        let lay_length = num(p, "lay_length", size.lay, 1.0, 100_000.0)?;
        let roll_deg = num(p, "roll", 0.0, -360.0, 360.0)?;
        let min_bend = num(p, "min_bend", default_min_bend(), 0.6, 50.0)?;
        let name = text(p, "name").unwrap_or("Cable").to_string();
        if name.len() > 60 || name.chars().any(char::is_control) {
            return Err(Error::invalid(
                "name",
                "use at most 60 printable characters",
            ));
        }
        let mut strip = Strip::from_params(p, "strip_")?;
        // Insulation stripped further than the jacket: the jacket comes back with it (it can't
        // be stripped from under the jacket).
        if flag(p, "jacket", cable_type != CableType::Conductors(1))? {
            strip.a_jacket = strip.a_jacket.max(strip.a_insulation);
            strip.b_jacket = strip.b_jacket.max(strip.b_insulation);
        }
        let draw_strands = conductor == Conductor::Stranded && flag(p, "draw_strands", false)?;
        let leads = [
            num(p, "lead_a", 0.0, 0.0, 100_000.0)?,
            num(p, "lead_b", 0.0, 0.0, 100_000.0)?,
        ];
        let mut spec = CableSpec {
            name,
            cable_type,
            shape,
            awg,
            conductor,
            conductor_diameter,
            insulation_wall,
            jacket,
            jacket_wall,
            scheme,
            jacket_color,
            twist,
            lay_length,
            roll_deg,
            min_bend,
            strip,
            draw_strands,
            leads,
        };
        // A jacket given by its outside diameter: its wall is what's left round the conductors.
        if let (Some(d), true) = (jacket_given, spec.jacket) {
            let base = spec.bare_size();
            if d < base + 0.1 - 1e-9 {
                return Err(Error::invalid(
                    "jacket_diameter",
                    format!(
                        "at least {:.2} mm: the insulated conductors take {base:.2} mm",
                        base + 0.1
                    ),
                ));
            }
            spec.jacket_wall = (d - base) / 2.0;
        }
        Ok(spec)
    }

    /// The jacket's size across (a flat jacket's thickness) with no wall: what the insulated
    /// conductors inside it take.
    pub fn bare_size(&self) -> f64 {
        let mut s = self.clone();
        s.jacket = true;
        s.jacket_wall = 0.0;
        crate::layout::Section::new(&s).bend_size()
    }

    /// Each layer's outside diameter (a flat jacket: its thickness): conductor, insulation,
    /// jacket (None without one).
    pub fn diameters(&self) -> (f64, f64, Option<f64>) {
        let ins = self.conductor_diameter + 2.0 * self.insulation_wall;
        (
            self.conductor_diameter,
            ins,
            self.jacket
                .then(|| self.bare_size() + 2.0 * self.jacket_wall),
        )
    }

    /// Whether the sizes are the gauge's own.
    pub fn sizes_from_gauge(&self) -> bool {
        let Some(size) = awg_size(&self.awg) else {
            return false;
        };
        let d = match self.conductor {
            Conductor::Solid => size.conductor,
            Conductor::Stranded => size.conductor * stranded_scale(),
        };
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        near(self.conductor_diameter, d)
            && near(self.insulation_wall, size.insulation)
            && (!self.jacket || near(self.jacket_wall, size.jacket))
    }

    /// The bends a new route of this cable gets: `min_bend` times the jacket's size across (a
    /// flat cable's thickness), and never below what the sweep can make without folding.
    pub fn bends(&self, section: &crate::layout::Section) -> crate::route::Bends {
        let size = section.bend_size();
        // (Never under its whole width: a flat cable is bent edgeways at some corners, where a
        // radius set by its thickness folds the sweep into itself.)
        // (And never under its whole width (diameter) anywhere: the cable is swept whole round
        // every bend, and a sweep tighter than that folds into itself.)
        crate::route::Bends {
            radius: (self.min_bend * size).max(section.outside()),
            hard: section.outside(),
        }
    }

    pub fn describe(&self) -> String {
        let shape = match self.shape {
            Shape::Round => "round",
            Shape::Flat => "flat",
        };
        let cond = match self.conductor {
            Conductor::Solid => "solid",
            Conductor::Stranded => "stranded",
        };
        format!(
            "{} {} AWG {} {}, {}",
            self.cable_type.title(),
            self.awg,
            cond,
            shape,
            self.scheme.title()
        )
    }

    /// The cable as Insert Wire's and Edit Cable's fields hold it: reading these back gives the
    /// same cable.
    pub fn to_params(&self) -> Value {
        json!({
            "cable_type": self.cable_type.id(),
            "layout": match self.shape { Shape::Round => "round", Shape::Flat => "flat" },
            "conductor": match self.conductor { Conductor::Solid => "solid", Conductor::Stranded => "stranded" },
            "awg": self.awg,
            "jacket": self.jacket,
            "name": self.name,
            "colors": self.scheme.id(),
            "jacket_color": self.jacket_color.as_deref().map_or("scheme", color_id),
            "jacket_color_hex": self.jacket_color.clone().unwrap_or_default(),
            "sizes": if self.sizes_from_gauge() { "gauge" } else { "custom" },
            "conductor_diameter": self.conductor_diameter,
            "insulation_diameter": self.diameters().1,
            "jacket_diameter": self.diameters().2.unwrap_or(0.0),
            "min_bend": self.min_bend,
            "twist": self.twist,
            "lay_length": self.lay_length,
            "roll": self.roll_deg,
            "draw_strands": self.draw_strands && self.conductor == Conductor::Stranded,
            "lead_a": self.leads[0],
            "lead_b": self.leads[1],
        })
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_ordered_and_sane() {
        let t = table();
        assert_eq!(t.sizes.len(), 13);
        for w in t.sizes.windows(2) {
            assert!(
                w[0].conductor < w[1].conductor,
                "{} then {}",
                w[0].awg,
                w[1].awg
            );
        }
        // 24 AWG is 0.511 mm.
        assert!((awg_size("24").unwrap().conductor - 0.511).abs() < 1e-9);
    }

    #[test]
    fn defaults_follow_the_type() {
        let s = CableSpec::from_params(&json!({"cable_type": "c1"})).unwrap();
        assert!(!s.jacket, "a single conductor has no jacket by default");
        assert!(!s.twist);
        let s = CableSpec::from_params(&json!({"cable_type": "p4", "awg": "24"})).unwrap();
        assert!(
            s.jacket && !s.twist,
            "twist is off unless asked for (slow, and the jacket hides it)"
        );
        assert_eq!(s.scheme, Scheme::Tia568);
        assert!((s.conductor_diameter - 0.511).abs() < 1e-9);
        let s =
            CableSpec::from_params(&json!({"cable_type": "c3", "layout": "flat", "twist": true}))
                .unwrap();
        assert!(!s.twist, "flat cables do not twist");
    }

    #[test]
    fn refuses_flat_singles_and_bad_colors() {
        assert!(CableSpec::from_params(&json!({"cable_type": "p1", "layout": "flat"})).is_err());
        assert!(CableSpec::from_params(&json!({"cable_type": "c1", "layout": "flat"})).is_err());
        assert!(CableSpec::from_params(&json!({"jacket_color": "reddish"})).is_err());
        assert_eq!(
            CableSpec::from_params(&json!({"jacket_color": "Red"}))
                .unwrap()
                .jacket_color
                .as_deref(),
            Some("#c62828")
        );
        assert!(CableSpec::from_params(&json!({"jacket_color": "#A0B0C0"})).is_ok());
        assert!(CableSpec::from_params(&json!({"cable_type": "x9"})).is_err());
    }

    #[test]
    fn stranded_is_larger() {
        let solid = CableSpec::from_params(&json!({"awg": "14"})).unwrap();
        let stranded =
            CableSpec::from_params(&json!({"awg": "14", "conductor": "stranded"})).unwrap();
        assert!(stranded.conductor_diameter > solid.conductor_diameter * 1.1);
    }

    #[test]
    fn reads_back_its_own_fields() {
        for p in [
            json!({"cable_type": "p3", "awg": "24", "colors": "dc", "jacket_color": "#123456", "lay_length": 30}),
            json!({"cable_type": "c4", "layout": "flat", "conductor": "stranded", "roll": 45, "min_bend": 3}),
        ] {
            let s = CableSpec::from_params(&p).unwrap();
            assert_eq!(CableSpec::from_params(&s.to_params()).unwrap(), s);
        }
    }

    #[test]
    fn sizes_by_outside_diameter() {
        let s = CableSpec::from_params(&json!({"cable_type": "c3", "awg": "14", "sizes": "custom", "conductor_diameter": 1.7, "insulation_diameter": 2.9, "jacket_diameter": 9.0})).unwrap();
        let (c, i, j) = s.diameters();
        assert!(
            (c - 1.7).abs() < 1e-9 && (i - 2.9).abs() < 1e-9 && (j.unwrap() - 9.0).abs() < 1e-9,
            "{c} {i} {j:?}"
        );
        assert!((crate::layout::Section::new(&s).outside() - 9.0).abs() < 1e-9);
        // Too small to hold what's inside.
        let e = CableSpec::from_params(
            &json!({"cable_type": "c3", "sizes": "custom", "conductor_diameter": 1.7, "insulation_diameter": 2.9, "jacket_diameter": 5.0}),
        );
        assert!(
            matches!(e, Err(Error::Invalid { ref field, .. }) if field == "jacket_diameter"),
            "{e:?}"
        );
        let e = CableSpec::from_params(
            &json!({"cable_type": "c3", "sizes": "custom", "conductor_diameter": 1.7, "insulation_diameter": 1.7}),
        );
        assert!(
            matches!(e, Err(Error::Invalid { ref field, .. }) if field == "insulation_diameter"),
            "{e:?}"
        );
        // From the gauge, sizes given are ignored; and either way it reads back.
        let g = CableSpec::from_params(
            &json!({"cable_type": "c3", "awg": "14", "sizes": "gauge", "jacket_diameter": 99.0}),
        )
        .unwrap();
        assert!(g.sizes_from_gauge());
        for x in [s, g] {
            let back = CableSpec::from_params(&x.to_params()).unwrap();
            assert_eq!(back.sizes_from_gauge(), x.sizes_from_gauge());
            assert!(
                (back.jacket_wall - x.jacket_wall).abs() < 1e-9
                    && (back.insulation_wall - x.insulation_wall).abs() < 1e-9
            );
        }
    }

    #[test]
    fn strip_checks() {
        let s = Strip {
            a_jacket: 20.0,
            a_insulation: 8.0,
            b_jacket: 0.0,
            b_insulation: 0.0,
        };
        assert!(s.check(100.0, true, "strip_").is_ok());
        let s = Strip {
            a_jacket: 5.0,
            a_insulation: 8.0,
            ..Default::default()
        };
        assert!(
            s.check(100.0, true, "strip_").is_err(),
            "insulation past the jacket"
        );
        assert!(
            s.check(100.0, false, "strip_").is_ok(),
            "no jacket: insulation alone"
        );
        let s = Strip {
            a_jacket: 60.0,
            b_jacket: 50.0,
            ..Default::default()
        };
        assert!(s.check(100.0, true, "strip_").is_err(), "nothing left");
    }
}

#[cfg(test)]
mod color_names {
    #[test]
    fn hyphenated_names_are_colors() {
        assert_eq!(
            super::parse_color("green-yellow").as_deref(),
            Some("#9cc43a")
        );
        assert_eq!(
            super::parse_color("Green Yellow").as_deref(),
            Some("#9cc43a")
        );
    }
}
