//! A cable as one object: its dialog (every property, each layer's size and strips, its
//! colors, its route), the docked Cables panel that lists the cables and opens that dialog,
//! and the dialog hooks that fill it in.

use crate::cable;
use crate::catalog::{CableSpec, Strip};
use crate::entries::{RouteChange, rebuild};
use crate::host::{Error, Host, Result};
use crate::store::{CableRecord, Document, PanelState, StripState};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The cable fields the dialog shows (all but its name), as `CableSpec::to_params` gives them.
const SPEC_FIELDS: [&str; 20] = [
    "draw_strands",
    "lead_a",
    "lead_b",
    "jacket_color_hex",
    "cable_type",
    "layout",
    "conductor",
    "awg",
    "jacket",
    "colors",
    "jacket_color",
    "sizes",
    "conductor_diameter",
    "insulation_diameter",
    "jacket_diameter",
    "min_bend",
    "twist",
    "lay_length",
    "roll",
    "name",
];

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// The panel's number fields: typed as text (a dragged number field sends a change every frame,
/// more runs than SolidCraft queues), in mm (Roll in degrees, Minimum bend a factor).
pub const NUMBER_FIELDS: [&str; 12] = [
    "lead_a",
    "lead_b",
    "conductor_diameter",
    "insulation_diameter",
    "jacket_diameter",
    "strip_a_insulation",
    "strip_b_insulation",
    "strip_a_jacket",
    "strip_b_jacket",
    "lay_length",
    "roll",
    "min_bend",
];

/// A number as the panel shows it: no more than 3 decimals, no trailing zeros.
fn number_text(x: f64) -> String {
    let r = round3(x);
    if r == r.trunc() {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

/// A number typed in the panel: "12.5", "12,5", "12.5 mm", "1.2 cm", "0.5 in" (or 0.5"), "15°",
/// "2x". None if it isn't one.
pub fn parse_number(text: &str) -> Option<f64> {
    let t = text.trim().to_lowercase().replace(',', ".");
    let (num, scale) = [
        ("mm", 1.0),
        ("cm", 10.0),
        ("in", 25.4),
        ("\"", 25.4),
        ("°", 1.0),
        ("deg", 1.0),
        ("x", 1.0),
    ]
    .iter()
    .find_map(|(u, k)| t.strip_suffix(u).map(|n| (n.trim().to_string(), *k)))
    .unwrap_or((t.clone(), 1.0));
    num.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .map(|x| x * scale)
}

/// The cable's current strip lengths, as the dialog's strip fields.
fn strip_params(s: &Strip) -> Value {
    json!({"strip_a_jacket": round3(s.a_jacket), "strip_a_insulation": round3(s.a_insulation), "strip_b_jacket": round3(s.b_jacket), "strip_b_insulation": round3(s.b_insulation)})
}

/// Any body of the cable as it is now, as a selection field holds it.
fn body_pick(rec: &CableRecord) -> Value {
    let name = rec
        .bodies
        .jacket
        .clone()
        .or_else(|| rec.bodies.insulation.first().cloned())
        .map(|b| rec.current(&b))
        .unwrap_or_default();
    json!([{"type": "body", "name": name}])
}

/// The Cable dialog filled in from a cable: what the panel opens it with.
pub fn dialog_params(rec: &CableRecord) -> Value {
    let mut p = rec.spec.to_params();
    if let (Some(o), Some(s)) = (
        p.as_object_mut(),
        strip_params(&rec.strip.lengths).as_object(),
    ) {
        o.remove("name");
        o.extend(s.clone());
        o.insert("cable".into(), body_pick(rec));
        o.insert("editing".into(), json!(rec.tag));
        o.insert("length".into(), json!(round3(rec.length)));
        for e in ["a", "b"] {
            o.insert(format!("end_{e}"), json!(end_finish(rec, e)));
        }
    }
    p
}

/// How an end is finished, as the panel's End A / End B settings say it: "none", "solder" or
/// "crimp" (a termination in place), else what the Terminate or Breakout commands made there.
fn end_finish(rec: &CableRecord, e: &str) -> String {
    if let Some(st) = rec.strip.in_place.get(e) {
        return st.clone();
    }
    match rec.strip.styles.get(e).map(String::as_str) {
        Some("crimp") => "crimp".into(),
        Some("solder" | "through") => "solder".into(),
        _ => "none".into(),
    }
}

/// The `cable` entry: apply the Cable dialog. Only what changed is redone: colors alone are
/// recolored, strips alone are stripped again, anything else (the cable's type, sizes, twist,
/// or its route) builds it again in place with its ends redone.
pub fn cable_entry(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let mut doc = Document::load(h)?;
    // Edit… in the Cables panel: no cable picked, nothing filled in. Open the Cable dialog
    // filled in from the cable clicked there.
    if p.get("cable")
        .and_then(Value::as_array)
        .is_none_or(|a| a.is_empty())
        && p.get("editing").is_none()
    {
        let tag = PanelState::load(h)
            .cable
            .ok_or_else(|| Error::invalid("cable", "click a cable in the Cables panel first"))?;
        let rec = doc
            .cables
            .iter()
            .find(|c| c.tag == tag)
            .cloned()
            .ok_or_else(|| Error::invalid("cable", format!("no cable {tag}: press Refresh")))?;
        let mut form = dialog_params(&rec);
        if let Some(body) = live_body(h, &rec)? {
            form["cable"] = json!([{"type": "body", "name": body}]);
        }
        h.log(&format!("panel: edit {tag}"));
        if h.open_form("cable", &form) {
            return Ok(json!({"cable": tag, "opened": "cable dialog"}));
        }
        select(h, &rec)?;
        return Err(Error::invalid(
            "cable",
            format!("{tag} is selected: press Cable on the ribbon to edit it"),
        ));
    }
    let rec = cable::picked_cable(p, "cable", &doc)?;
    // The fields must have been filled in from this cable (by the dialog's hook, or the panel),
    // or defaults would replace its settings.
    let editing = p.get("editing").and_then(Value::as_str).unwrap_or("");
    if editing != rec.tag {
        return Err(Error::invalid(
            "editing",
            format!(
                "the dialog wasn't filled in from {}: pick the cable again (or open it from the Cables panel) so its settings load",
                rec.tag
            ),
        ));
    }
    let mut params = rec.spec.to_params();
    if let (Some(base), Some(given)) = (params.as_object_mut(), p.as_object()) {
        for (k, v) in given {
            if base.contains_key(k) && k != "name" && !v.is_null() {
                base.insert(k.clone(), v.clone());
            }
        }
    }
    // A new type with custom sizes: the jacket keeps its wall, round the new conductors (unless
    // its outside diameter was changed too).
    let new_type = params.get("cable_type") != Some(&json!(rec.spec.cable_type.id()));
    let kept_jacket = params
        .get("jacket_diameter")
        .and_then(Value::as_f64)
        .zip(rec.spec.diameters().2)
        .is_some_and(|(a, b)| (a - b).abs() < 1e-3);
    if new_type && kept_jacket && params.get("sizes") == Some(&json!("custom")) && rec.spec.jacket {
        if let Some(o) = params.as_object_mut() {
            o.remove("jacket_diameter");
            o.insert("jacket_wall".into(), json!(rec.spec.jacket_wall));
        }
    }
    let mut spec = CableSpec::from_params(&params)?;
    spec.name = rec.spec.name.clone();
    let mut strips = Strip::from_params(p, "strip_")?;
    // Insulation stripped further than the jacket: the jacket comes back with it.
    if spec.jacket {
        strips.a_jacket = strips.a_jacket.max(strips.a_insulation);
        strips.b_jacket = strips.b_jacket.max(strips.b_insulation);
    }
    strips.check(rec.length, spec.jacket, "strip_")?;
    // Its ends stay where they are (moving them may come later).
    let mut route = RouteChange::from_params(p);
    route.ends = None;
    // Each end's finish (the panel's End A / End B): terminated in place, or not.
    let mut in_place = rec.strip.in_place.clone();
    let mut styles = rec.strip.styles.clone();
    let mut old_breakouts = rec.strip.breakouts.clone();
    for e in ["a", "b"] {
        let Some(f) = p.get(format!("end_{e}")).and_then(Value::as_str) else {
            continue;
        };
        if f == end_finish(&rec, e) {
            continue;
        }
        styles.remove(e);
        if f == "none" {
            in_place.remove(e);
        } else if ["solder", "crimp"].contains(&f) {
            in_place.insert(e.to_string(), f.to_string());
            old_breakouts.remove(e);
        } else {
            return Err(Error::invalid(
                &format!("end_{e}"),
                format!("`{f}`: not terminated, solder or crimp ferrule"),
            ));
        }
    }
    let finishes = in_place != rec.strip.in_place || styles != rec.strip.styles;
    let rebuilt = route.plans() || !same_shape(&spec, &rec.spec) || finishes;
    let colors = spec.scheme != rec.spec.scheme || spec.jacket_color != rec.spec.jacket_color;
    let stripped = strips != rec.strip.lengths;
    if rebuilt {
        let (breakouts, notes) = breakouts_for(&old_breakouts, spec.cable_type.count());
        let saved = StripState {
            lengths: strips,
            breakouts,
            styles,
            solder: rec.strip.solder,
            in_place,
            ..Default::default()
        };
        let mut out = rebuild(h, &mut doc, rec, &spec, &route, saved)?;
        out["changed"] = json!("rebuilt");
        if let Some(n) = out["notes"].as_array_mut() {
            n.extend(notes.into_iter().map(Value::from));
        }
        return Ok(out);
    }
    let mut out = json!({"cable": rec.tag, "changed": []});
    let pick = body_pick(&rec);
    if stripped {
        let mut sp = json!({"cable": pick});
        if let (Some(o), Some(s)) = (sp.as_object_mut(), strip_params(&strips).as_object()) {
            for (k, v) in s {
                o.insert(k.trim_start_matches("strip_").to_string(), v.clone());
            }
        }
        out["strip"] = cable::strip(h, &sp)?;
        out["changed"]
            .as_array_mut()
            .map(|a| a.push(json!("strips")));
    }
    if colors {
        // Picked again by name: stripping renames pieces, so read the record anew.
        let doc = Document::load(h)?;
        let rec = doc
            .cables
            .iter()
            .find(|c| c.tag == out["cable"])
            .cloned()
            .ok_or_else(|| Error::reply("storage.get", "the cable went missing"))?;
        out["colors"] = cable::recolor(
            h,
            &json!({"cables": body_pick(&rec), "colors": spec.scheme.id(), "jacket_color": spec.jacket_color.clone().unwrap_or_default()}),
        )?;
        out["changed"]
            .as_array_mut()
            .map(|a| a.push(json!("colors")));
    }
    Ok(out)
}

/// A cable's breakouts and terminations (each end's contact per conductor) for a cable of `n`
/// conductors now: those of conductors it no longer has are dropped, new conductors have none
/// (they carry on along the route). Notes say which.
fn breakouts_for(
    old: &BTreeMap<String, Vec<Option<Value>>>,
    n: usize,
) -> (BTreeMap<String, Vec<Option<Value>>>, Vec<String>) {
    let mut out = BTreeMap::new();
    let mut notes = Vec::new();
    for (end, targets) in old {
        let mut t = targets.clone();
        let had = t.iter().filter(|x| x.is_some()).count();
        if t.len() > n {
            let lost = t[n..].iter().filter(|x| x.is_some()).count();
            if lost > 0 {
                notes.push(format!(
                    "end {}: {lost} contact(s) dropped, for conductors the cable no longer has",
                    end.to_uppercase()
                ));
            }
            t.truncate(n);
        } else if t.len() < n && had > 0 {
            notes.push(format!(
                "end {}: conductor(s) {}-{n} are new and carry on along the route: Terminate or Break out that end again to give them contacts",
                end.to_uppercase(),
                t.len() + 1
            ));
            t.resize(n, None);
        }
        if t.iter().any(Option::is_some) {
            out.insert(end.clone(), t);
        }
    }
    (out, notes)
}

/// Whether two cables are built the same (colors and names aside): numbers within 0.001 mm,
/// as a dialog may round them.
fn same_shape(a: &CableSpec, b: &CableSpec) -> bool {
    let (pa, pb) = (a.to_params(), b.to_params());
    let (Some(pa), Some(pb)) = (pa.as_object(), pb.as_object()) else {
        return false;
    };
    pa.iter()
        .filter(|(k, _)| {
            !["name", "colors", "jacket_color", "jacket_color_hex"].contains(&k.as_str())
        })
        .all(
            |(k, x)| match (x.as_f64(), pb.get(k).and_then(Value::as_f64)) {
                (Some(x), Some(y)) => (x - y).abs() <= 1e-3 * x.abs().max(1.0),
                _ => pb.get(k) == Some(x),
            },
        )
}

/// The panel's table rows: one per cable, as (path, value) under `/cables/<i>/`.
pub fn rows(doc: &Document) -> Vec<(String, Value)> {
    rows_with(doc, &BTreeMap::new())
}

/// The rows, with each cable's length as it is now where measured (a route dragged by hand
/// changes it).
fn rows_with(doc: &Document, lengths: &BTreeMap<String, f64>) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for (i, c) in doc.cables.iter().enumerate() {
        let s = &c.strip.lengths;
        let ends: Vec<String> = ["a", "b"]
            .iter()
            .map(|e| {
                let how = match (
                    c.strip.styles.get(*e).map(String::as_str),
                    c.strip.breakouts.contains_key(*e),
                ) {
                    (Some("spade"), _) => "spade",
                    (Some("crimp"), _) => "ferrule",
                    (Some("solder" | "through"), _) => "solder",
                    (Some("against"), _) => "against",
                    (_, true) => "breakout",
                    _ => "-",
                };
                format!("{}: {how}", e.to_uppercase())
            })
            .collect();
        let cells = [
            ("id", json!(c.tag)),
            ("name", json!(c.tag)),
            ("type", json!(c.spec.describe())),
            ("gauge", json!(format!("{} AWG", c.spec.awg))),
            (
                "length",
                json!(round3(lengths.get(&c.tag).copied().unwrap_or(c.length))),
            ),
            (
                "stripped",
                json!(format!(
                    "{:.1}/{:.1} | {:.1}/{:.1}",
                    s.a_jacket, s.a_insulation, s.b_jacket, s.b_insulation
                )),
            ),
            ("ends", json!(ends.join(", "))),
        ];
        for (k, v) in cells {
            out.push((format!("/{}/{i}/{k}", crate::panel::BIND), v));
        }
    }
    out
}

/// The choices a panel field offers, (value, as shown), for the fields that are choices.
pub fn choices(key: &str) -> Option<Vec<(String, String)>> {
    use crate::catalog::CableType;
    use crate::colors::Scheme;
    let pairs = |v: &[(&str, &str)]| {
        v.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    };
    Some(match key {
        "cable_type" => CableType::all()
            .into_iter()
            .map(|t| (t.id(), t.title()))
            .collect(),
        "layout" => pairs(&[("round", "Round"), ("flat", "Flat")]),
        "conductor" => pairs(&[("solid", "Solid"), ("stranded", "Stranded")]),
        "sizes" => pairs(&[("gauge", "From the gauge"), ("custom", "Custom")]),
        "awg" => crate::catalog::awg_sizes()
            .into_iter()
            .map(|a| (a.clone(), format!("{a} AWG")))
            .collect(),
        "colors" => [Scheme::Tia568, Scheme::Nec, Scheme::Iec, Scheme::Dc]
            .iter()
            .map(|s| (s.id().to_string(), s.title().to_string()))
            .collect(),
        "end_a" | "end_b" => pairs(&[
            ("none", "Not terminated"),
            ("solder", "Solder"),
            ("crimp", "Crimp ferrule"),
            ("spade", "Spade lug"),
        ]),
        "jacket_color" => std::iter::once(("scheme".to_string(), "Scheme's color".to_string()))
            .chain(
                crate::catalog::COLORS
                    .iter()
                    .map(|c| (c.0.to_string(), c.1.to_string())),
            )
            .chain(std::iter::once((
                "custom".to_string(),
                "Custom (#rrggbb below)".to_string(),
            )))
            .collect(),
        _ => return None,
    })
}

/// A cable's values in the panel's form, under `/edit/`, with `staged` over them: a number
/// that doesn't apply to it says "not used".
fn form_with(rec: &CableRecord, staged: &BTreeMap<String, Value>) -> Vec<(String, Value)> {
    let mut params = dialog_params(rec);
    for (k, v) in staged {
        params[k.as_str()] = v.clone();
    }
    let mut out = vec![(format!("{}/cable", crate::panel::FORM), json!(rec.tag))];
    out.extend(toggles_data(&params));
    for (k, v) in params.as_object().into_iter().flatten() {
        if k == "cable" || k == "editing" {
            continue;
        }
        let value = match not_used(k, &params) {
            Some(why) if NUMBER_FIELDS.contains(&k.as_str()) || k == "jacket_color_hex" => {
                json!(format!("not used ({why})"))
            }
            _ if k == "jacket_color" && v == "custom" => params
                .get("jacket_color_hex")
                .cloned()
                .unwrap_or(json!("custom")),
            _ => shown(k, v),
        };
        out.push((format!("{}/{k}", crate::panel::FORM), value));
    }
    out
}

/// A value as the panel's field for `key` shows it: a choice by its title, a number as text.
fn shown(key: &str, v: &Value) -> Value {
    match (choices(key), v) {
        // A dropdown holds its choice's title (SolidCraft 0.51's choice field shows the first
        // choice and sends nothing for an index).
        (Some(c), Value::String(id)) => c
            .iter()
            .find(|(a, _)| a == id)
            .map_or(v.clone(), |(_, t)| json!(t)),
        (None, Value::Number(n)) if NUMBER_FIELDS.contains(&key) => {
            json!(number_text(n.as_f64().unwrap_or(0.0)))
        }
        _ => v.clone(),
    }
}

/// The panel's line saying what is noted and not yet applied.
fn pending_line(state: &PanelState) -> (String, Value) {
    let n = state.staged.len();
    let bad: Vec<String> = state
        .staged
        .iter()
        .filter(|(k, v)| NUMBER_FIELDS.contains(&k.as_str()) && v.is_string())
        .map(|(k, v)| format!("{k} `{}` isn't a number", v.as_str().unwrap_or_default()))
        .collect();
    let text = if n == 0 {
        "none".to_string()
    } else if !bad.is_empty() {
        format!("{n} not applied: {}", bad.join(", "))
    } else {
        format!(
            "{n} not applied ({}): press Apply",
            state.staged.keys().cloned().collect::<Vec<_>>().join(", ")
        )
    };
    (format!("{}/pending", crate::panel::FORM), json!(text))
}

/// Each inserted cable's length now, from its route sketch as drawn (dragging it changes it):
/// lines, arcs and its curve are known exactly, so nothing is measured.
fn live_lengths(h: &mut dyn Host, doc: &Document) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    for c in doc
        .cables
        .iter()
        .filter(|c| c.kind == "insert" && c.strip.breakouts.is_empty())
    {
        let Ok(picks) = crate::cable::route_as_drawn(h, &c.path) else {
            continue;
        };
        if let Ok(path) = crate::path::Path::resolve(h, &picks, false)
            && !path.has_estimates()
        {
            out.insert(c.tag.clone(), path.length());
        }
    }
    out
}

/// Show the cables, and the panel's cable's values (its edits not yet applied over them).
fn publish(h: &mut dyn Host, doc: &Document, state: &PanelState, show: bool) {
    publish_with(h, doc, state, show, &BTreeMap::new());
}

/// The cables whose bodies are in the design now (a cable undone, or deleted by hand, keeps
/// its record until the next edit): None when that can't be told.
fn live_cables(h: &mut dyn Host, doc: &Document) -> Option<BTreeSet<String>> {
    let names = crate::cable::body_names(h).ok()?;
    Some(
        doc.cables
            .iter()
            .filter(|c| {
                let mut all = c.bodies.all();
                all.extend(c.strip.renamed.values().cloned());
                all.iter()
                    .any(|b| names.contains(b) || names.contains(&c.current(b)))
            })
            .map(|c| c.tag.clone())
            .collect(),
    )
}

/// The form for the panel's cable: its values with the noted changes over them, its length,
/// what's noted.
fn edit_data(
    rec: Option<&CableRecord>,
    state: &PanelState,
    lengths: &BTreeMap<String, f64>,
) -> Vec<(String, Value)> {
    let path = |k: &str| format!("{}/{k}", crate::panel::FORM);
    let Some(rec) = rec else {
        return vec![
            (path("cable"), json!("(pick one in the list below)")),
            (path("pending"), json!("none")),
        ];
    };
    let mut data = form_with(rec, &state.staged);
    // A number typed that isn't one yet: as typed.
    for (k, v) in &state.staged {
        if v.is_string() && NUMBER_FIELDS.contains(&k.as_str()) {
            data.retain(|(p, _)| p != &path(k));
            data.push((path(k), v.clone()));
        }
    }
    if let Some(l) = lengths.get(&rec.tag) {
        data.retain(|(p, _)| p != &path("length"));
        data.push((path("length"), json!(round3(*l))));
    }
    data.push(pending_line(state));
    data
}

fn publish_with(
    h: &mut dyn Host,
    doc: &Document,
    state: &PanelState,
    show: bool,
    lengths: &BTreeMap<String, f64>,
) {
    let live = live_cables(h, doc);
    let shown = Document {
        cables: doc
            .cables
            .iter()
            .filter(|c| live.as_ref().is_none_or(|l| l.contains(&c.tag)))
            .cloned()
            .collect(),
        ..Default::default()
    };
    let mut data = rows_with(&shown, lengths);
    let rec = state
        .cable
        .as_ref()
        .and_then(|t| shown.cables.iter().find(|c| &c.tag == t));
    data.extend(edit_data(rec, state, lengths));
    h.set_panel(&data, show);
}

/// A body of the cable that is there now, for other entries.
pub fn any_live_body(h: &mut dyn Host, rec: &CableRecord) -> Result<Option<String>> {
    live_body(h, rec)
}

/// A body of the cable that is there now (strips and hand edits can rename the pieces).
fn live_body(h: &mut dyn Host, rec: &CableRecord) -> Result<Option<String>> {
    let names = crate::cable::body_names(h)?;
    let mut candidates: Vec<String> = Vec::new();
    for b in rec.bodies.jacket.iter().chain(rec.bodies.insulation.iter()) {
        candidates.push(rec.current(b));
        candidates.push(b.clone());
    }
    candidates.extend(rec.strip.renamed.values().cloned());
    candidates.extend(rec.bodies.conductors.iter().flatten().cloned());
    Ok(candidates.into_iter().find(|c| names.contains(c)))
}

/// Select a cable's body in the design (so Cable on the ribbon opens it), if one is there.
fn select(h: &mut dyn Host, rec: &CableRecord) -> Result<()> {
    if let Some(name) = live_body(h, rec)? {
        h.run(
            "select.set",
            &json!({"items": [{"type": "body", "name": name}]}),
        )?;
    }
    Ok(())
}

/// The panel's check boxes that stand for a choice: (setting, value) for one checked or
/// unchecked.
fn toggle_choice(field: &str, v: &Value) -> Option<(&'static str, &'static str)> {
    let on = v.as_bool()?;
    Some(match field {
        "end_a_solder" => ("end_a", if on { "solder" } else { "none" }),
        "end_a_crimp" => ("end_a", if on { "crimp" } else { "none" }),
        "end_b_solder" => ("end_b", if on { "solder" } else { "none" }),
        "end_b_crimp" => ("end_b", if on { "crimp" } else { "none" }),
        "flat" => ("layout", if on { "flat" } else { "round" }),
        "custom_sizes" => ("sizes", if on { "custom" } else { "gauge" }),
        _ => return None,
    })
}

/// The check boxes' values for a cable's settings.
fn toggles_data(params: &Value) -> Vec<(String, Value)> {
    let is = |k: &str, v: &str| json!(params.get(k).and_then(Value::as_str) == Some(v));
    let path = |k: &str| format!("{}/{k}", crate::panel::FORM);
    vec![
        (path("end_a_solder"), is("end_a", "solder")),
        (path("end_a_crimp"), is("end_a", "crimp")),
        (path("end_b_solder"), is("end_b", "solder")),
        (path("end_b_crimp"), is("end_b", "crimp")),
        (path("flat"), is("layout", "flat")),
        (path("custom_sizes"), is("sizes", "custom")),
    ]
}

/// A choice as typed into the panel: its id or title (any case), or a usual short form.
pub fn typed_choice(key: &str, text: &str) -> Option<String> {
    let c = choices(key)?;
    let t = text.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    if let Some((id, _)) = c
        .iter()
        .find(|(id, title)| id.to_lowercase() == t || title.to_lowercase() == t)
    {
        return Some(id.clone());
    }
    let squash = |x: &str| {
        x.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
    };
    let ts = squash(&t);
    match key {
        "cable_type" => {
            let digits: String = ts.chars().take_while(|c| c.is_ascii_digit()).collect();
            let n: usize = digits.parse().ok()?;
            let rest = &ts[digits.len()..];
            let id = if rest.starts_with('p') {
                format!("p{n}")
            } else if rest.is_empty() || rest.starts_with('c') || rest.starts_with("w") {
                format!("c{n}")
            } else {
                return None;
            };
            c.iter().find(|(i, _)| *i == id).map(|(i, _)| i.clone())
        }
        "awg" => {
            let n = ts.trim_end_matches("awg");
            c.iter().find(|(i, _)| i == n).map(|(i, _)| i.clone())
        }
        "colors" => Some(
            match ts.as_str() {
                x if x.starts_with("tia") || x.starts_with("data") || x.starts_with("568") => {
                    "tia568"
                }
                x if x.starts_with("nec") || x.starts_with("us") || x.starts_with("ac") => "nec",
                x if x.starts_with("iec") || x.starts_with("eu") => "iec",
                x if x.starts_with("dc") || x.starts_with("low") => "dc",
                _ => return None,
            }
            .to_string(),
        ),
        _ => c
            .iter()
            .find(|(id, title)| {
                squash(&title.to_lowercase()).starts_with(&ts) || id.starts_with(&ts)
            })
            .map(|(i, _)| i.clone()),
    }
}

/// What a typed choice can be, for a message.
fn choice_hint(key: &str) -> String {
    match key {
        "cable_type" => "1-5 (conductors) or 1p-4p (pairs)".into(),
        "awg" => format!("a gauge {}", crate::catalog::awg_sizes().join(", ")),
        "colors" => "tia, nec, iec or dc".into(),
        "jacket_color" => "scheme, a color name or #rrggbb".into(),
        _ => choices(key)
            .map(|c| c.into_iter().map(|(_, t)| t).collect::<Vec<_>>().join(", "))
            .unwrap_or_default(),
    }
}

/// A panel value as plain JSON: `{"number": 3}` → 3, `{"text": "a"}` → "a".
fn plain(v: &Value) -> Value {
    match v {
        Value::Object(o) if o.len() == 1 => {
            let (k, x) = o.iter().next().expect("one");
            match k.as_str() {
                "number" | "integer" | "flag" | "text" | "geometry-ref" => x.clone(),
                _ => v.clone(),
            }
        }
        Value::String(s) if s == "none" => Value::Null,
        other => other.clone(),
    }
}

/// Show (and refresh) the Cables panel: also after every entry.
pub fn show(h: &mut dyn Host) {
    if let Ok(doc) = Document::load(h) {
        let state = PanelState::load(h);
        publish(h, &doc, &state, false);
    }
}

/// The `panel` entry: the Cables panel's actions, and its ribbon button. None of them changes
/// the design (the panel's state is the user's own, not the design's): only Apply does.
/// - a row clicked: that cable is the panel's, its values fill the form (and it's selected in
///   the design, for Cable on the ribbon);
/// - a form field changed: noted against the panel's cable, not yet applied; only that field
///   (and the line saying what's noted) is shown again, so typing stays quick;
/// - Refresh, or the ribbon button: the list and the form again, and the panel shown.
/// A panel click or edit as the entry handles it, `{event, path, row, value}`, however it came:
/// as those keys, nested as `ui_event` or `event: {...}`, or only a field's path and value (a
/// form change) or a row (a click in the list), which say which it was.
fn panel_event(p: &Value) -> Value {
    let mut e = match (p.get("ui_event"), p.get("event")) {
        (Some(u), _) if u.is_object() => u.clone(),
        (_, Some(ev)) if ev.is_object() => ev.clone(),
        _ => p.clone(),
    };
    if e.get("event").and_then(Value::as_str).is_none() {
        let path = e
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let kind = if path.starts_with(&format!("{}/", crate::panel::FORM)) {
            Some("change")
        } else if e.get("row").is_some_and(|r| !r.is_null()) {
            Some("select")
        } else {
            None
        };
        if let (Some(k), Some(o)) = (kind, e.as_object_mut()) {
            o.insert("event".into(), json!(k));
        }
    }
    e
}

pub fn panel_entry(h: &mut dyn Host, p: &Value) -> Result<Value> {
    // A field change or a click that can't be taken says why on the panel's Changes line (a
    // failed run would show nothing and drop its log).
    let event = p.get("event").and_then(Value::as_str);
    if matches!(event, Some("change" | "select" | "edit")) {
        return match panel_event_entry(h, p) {
            Ok(v) => Ok(v),
            Err(e) => {
                h.log(&format!("panel: refused: {e}"));
                h.update_panel(&[(
                    format!("{}/pending", crate::panel::FORM),
                    json!(format!("Not taken: {e}")),
                )]);
                Ok(json!({"refused": e.to_string()}))
            }
        };
    }
    panel_event_entry(h, p)
}

fn panel_event_entry(h: &mut dyn Host, p: &Value) -> Result<Value> {
    // What arrived (the log says how this SolidCraft sends a click or an edit).
    let seen = p.to_string();
    h.log(&format!(
        "panel: {}",
        &seen[..seen.floor_char_boundary(300)]
    ));
    let p = &panel_event(p);
    let doc = Document::load(h)?;
    let mut state = PanelState::load(h);
    match p.get("event").and_then(Value::as_str) {
        Some("select") | Some("edit") => {
            let tag = p.get("row").and_then(Value::as_str).unwrap_or_default();
            let rec = doc
                .cables
                .iter()
                .find(|c| c.tag == tag)
                .cloned()
                .ok_or_else(|| Error::invalid("row", format!("no cable {tag}: press Refresh")))?;
            if state.cable.as_deref() != Some(tag) {
                state.cable = Some(tag.to_string());
                state.staged.clear();
                state.save(h)?;
            }
            // Only the form: the list is as it was (quicker, and the row stays as clicked).
            h.update_panel(&edit_data(Some(&rec), &state, &BTreeMap::new()));
            select(h, &rec)?;
            Ok(json!({"cable": rec.tag}))
        }
        Some("change") => {
            let path = p
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let field = path.rsplit('/').next().unwrap_or_default().to_string();
            let typed = plain(p.get("value").unwrap_or(&Value::Null));
            // A check box standing for one of a setting's choices (SolidCraft's panel dropdowns
            // send nothing): the setting it is for, and the value it sets.
            let (key, as_choice) = match toggle_choice(&field, &typed) {
                Some((k, v)) => (k.to_string(), Some(json!(v))),
                None => (field.clone(), None),
            };
            let rec = state
                .cable
                .as_ref()
                .and_then(|t| doc.cables.iter().find(|c| &c.tag == t))
                .cloned()
                .ok_or_else(|| {
                    Error::invalid(&key, "click a cable in the Cables panel's list first")
                })?;
            let params = dialog_params(&rec);
            if params.get(&key).is_none() || ["cable", "editing", "length"].contains(&key.as_str())
            {
                return Err(Error::invalid(&key, "not a field the panel edits"));
            }
            // A color typed as #rrggbb: a custom jacket color.
            let hex = (key == "jacket_color")
                .then(|| {
                    typed
                        .as_str()
                        .filter(|t| t.trim().starts_with('#'))
                        .and_then(crate::catalog::parse_color)
                })
                .flatten();
            if let Some(hex) = &hex {
                state.staged.insert("jacket_color_hex".into(), json!(hex));
            }
            let value =
                match (choices(&key), typed.as_str()) {
                    _ if as_choice.is_some() => as_choice.clone().unwrap_or_default(),
                    _ if hex.is_some() => json!("custom"),
                    // A choice typed: its title, its id, or the usual short forms ("18", "2 pair", "nec").
                    (Some(_), Some(text)) => typed_choice(&key, text)
                        .map(|id| json!(id))
                        .ok_or_else(|| {
                            Error::invalid(
                                &key,
                                format!("`{text}` isn't one of: {}", choice_hint(&key)),
                            )
                        })?,
                    // A number typed in: kept as typed until it is one (Apply says so).
                    (None, Some(text)) if NUMBER_FIELDS.contains(&key.as_str()) => {
                        parse_number(text).map_or(json!(text), |x| json!(x))
                    }
                    _ => typed.clone(),
                };
            let value_id = value.as_str().map(String::from);
            // Back to what the cable has: nothing to apply for it.
            let same = match (params.get(&key), &value) {
                (Some(Value::Number(a)), Value::Number(b)) => {
                    (a.as_f64().unwrap_or(0.0) - b.as_f64().unwrap_or(0.0)).abs() < 1e-6
                }
                (Some(a), b) => a == b,
                _ => false,
            };
            // A setting this cable doesn't use (twist on one conductor, a jacket color with no
            // jacket): not noted, and shown back as it is.
            let mut others = dialog_params(&rec);
            for (k, v) in state.staged.iter().filter(|(k, _)| **k != key) {
                others[k.as_str()] = v.clone();
            }
            if let Some(why) = not_used(&key, &others) {
                state.staged.remove(&key);
                state.save(h)?;
                let mut data = edit_data(Some(&rec), &state, &BTreeMap::new());
                data.retain(|(p, _)| !p.ends_with("/pending"));
                data.push((
                    format!("{}/pending", crate::panel::FORM),
                    json!(format!(
                        "{key} isn't used by this cable ({why}); {}",
                        pending_line(&state).1.as_str().unwrap_or("")
                    )),
                ));
                h.update_panel(&data);
                return Ok(json!({"cable": rec.tag, "not_used": key, "why": why}));
            }
            let before = state.staged.get(&key).cloned();
            // Pairs and plain conductors have their own usual colors (TIA-568, NEC): a cable
            // still in its type's usual scheme takes the new type's, as the dialog does.
            // A diameter typed means sizes of its own: Sizes becomes Custom with it.
            if [
                "conductor_diameter",
                "insulation_diameter",
                "jacket_diameter",
            ]
            .contains(&key.as_str())
                && !same
                && state
                    .staged
                    .get("sizes")
                    .or(params.get("sizes"))
                    .and_then(Value::as_str)
                    != Some("custom")
            {
                state.staged.insert("sizes".into(), json!("custom"));
            }
            // A gauge picked means its sizes: Custom sizes (and diameters typed) go.
            if key == "awg" && !same {
                for k in [
                    "conductor_diameter",
                    "insulation_diameter",
                    "jacket_diameter",
                ] {
                    state.staged.remove(k);
                }
                if params.get("sizes").and_then(Value::as_str) == Some("custom") {
                    state.staged.insert("sizes".into(), json!("gauge"));
                } else {
                    state.staged.remove("sizes");
                }
            }
            if key == "cable_type" && !state.staged.contains_key("colors") {
                let usual = |t: &str| if t.starts_with('p') { "tia568" } else { "nec" };
                let old_type = params
                    .get("cable_type")
                    .and_then(Value::as_str)
                    .unwrap_or("p1");
                let new_type = value.as_str().unwrap_or(old_type);
                if params.get("colors").and_then(Value::as_str) == Some(usual(old_type))
                    && usual(old_type) != usual(new_type)
                {
                    state.staged.insert("colors".into(), json!(usual(new_type)));
                }
            }
            if same {
                state.staged.remove(&key);
            } else {
                state.staged.insert(key.clone(), value);
            }
            if state.staged.get(&key) != before.as_ref() {
                state.save(h)?;
            }
            // The field as typed (SolidCraft keeps what's being typed until it comes back), and
            // what's noted.
            // Fields that now apply, or no longer do, change with it.
            let mut data = edit_data(Some(&rec), &state, &BTreeMap::new());
            data.retain(|(p, _)| p != &path);
            // A typed choice comes back by its title (the field keeps what's typed until it
            // loses focus).
            let echo = match (
                choices(&key),
                value_id.as_deref(),
                as_choice.is_some() || hex.is_some(),
            ) {
                (Some(_), Some(id), false) => shown(&key, &json!(id)),
                _ => typed,
            };
            data.push((path, echo));
            h.update_panel(&data);
            Ok(json!({"cable": rec.tag, "pending": state.staged}))
        }
        _ => {
            // Refresh: a cable selected in the model is the panel's cable (a row only takes a
            // click beside its text); lengths as they are now (a route dragged by hand changes
            // them).
            if let Some(tag) = selected_cable(h, &doc)
                && state.cable.as_deref() != Some(tag.as_str())
            {
                state.cable = Some(tag);
                state.staged.clear();
                state.save(h)?;
            }
            let lengths = live_lengths(h, &doc);
            publish_with(h, &doc, &state, true, &lengths);
            Ok(json!({"cables": doc.cables.len()}))
        }
    }
}

/// The panel's Edit... button: the Cable dialog on the panel's cable (else the one selected in
/// the model), filled in with its settings. SolidCraft's dropdowns work there, not in panels.
pub fn edit_button(h: &mut dyn Host, p: &Value) -> Result<Value> {
    let doc = Document::load(h)?;
    let mut state = PanelState::load(h);
    // A row double-clicked, else a cable selected in the model, else the panel's.
    let row = p
        .get("row")
        .and_then(Value::as_str)
        .filter(|r| doc.cables.iter().any(|c| c.tag == *r))
        .map(String::from);
    if let Some(tag) = row.or_else(|| selected_cable(h, &doc)) {
        if state.cable.as_deref() != Some(tag.as_str()) {
            state.cable = Some(tag);
            state.staged.clear();
            state.save(h)?;
        }
    }
    let Some(rec) = state
        .cable
        .as_ref()
        .and_then(|t| doc.cables.iter().find(|c| &c.tag == t))
        .cloned()
    else {
        h.update_panel(&[(format!("{}/pending", crate::panel::FORM), json!("Not taken: pick a cable first (select it in the model, or click its row beside the text)"))]);
        return Ok(json!({"refused": "no cable"}));
    };
    let mut params = dialog_params(&rec);
    // Changes noted in the panel go in too.
    for (k, v) in &state.staged {
        params[k.as_str()] = v.clone();
    }
    let fields: Vec<String> =
        serde_json::from_str(include_str!("../data/cable_fields.json")).unwrap_or_default();
    if let Some(o) = params.as_object_mut() {
        o.retain(|k, _| fields.contains(k));
    }
    if let Some(b) = live_body(h, &rec)? {
        params["cable"] = json!([{"type": "body", "name": b}]);
    }
    let opened = h.open_form("cable", &params);
    if !opened {
        h.update_panel(&[(
            format!("{}/pending", crate::panel::FORM),
            json!("The Cable dialog opens only in the SolidCraft window"),
        )]);
    }
    Ok(json!({"cable": rec.tag, "opened": opened}))
}

/// The cable a body selected in the model belongs to, if one is.
fn selected_cable(h: &mut dyn Host, doc: &Document) -> Option<String> {
    let r = h
        .run(
            "document.inspect",
            &json!({"bodies": false, "timeline": false}),
        )
        .ok()?;
    r.get("selection")
        .and_then(Value::as_array)?
        .iter()
        .find_map(|item| {
            let body = item
                .get("body")
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)?;
            doc.cables
                .iter()
                .find(|c| c.owns(body))
                .map(|c| c.tag.clone())
        })
}

/// The `apply` entry (the panel's Apply): the panel's cable gets its noted changes, all at once
/// (colors and strips alone redone, anything else built again).
pub fn apply(h: &mut dyn Host, p: &Value) -> Result<Value> {
    {
        let st = crate::store::PanelState::load(h);
        let sent = p.to_string();
        h.log(&format!(
            "panel: apply {:?} {} sent {}",
            st.cable,
            serde_json::to_string(&st.staged).unwrap_or_default(),
            &sent[..sent.floor_char_boundary(600)]
        ));
    }
    let doc = Document::load(h)?;
    let mut state = PanelState::load(h);
    // The panel's cable; else the row selected in its list (SolidCraft 0.50 sends it with a press).
    let row = p
        .get("row")
        .and_then(Value::as_str)
        .filter(|r| doc.cables.iter().any(|c| c.tag == *r))
        .map(String::from);
    let Some(tag) = state
        .cable
        .clone()
        .filter(|t| doc.cables.iter().any(|c| &c.tag == t))
        .or(row)
    else {
        return Err(Error::invalid(
            "cable",
            "click a cable in the Cables panel's list first",
        ));
    };
    let rec = doc
        .cables
        .iter()
        .find(|c| c.tag == tag)
        .cloned()
        .ok_or_else(|| Error::invalid("cable", format!("no cable {tag}")))?;
    if state.cable.as_deref() != Some(tag.as_str()) {
        state.cable = Some(tag.clone());
        state.staged.clear();
    }
    if let Some((k, v)) = state
        .staged
        .iter()
        .find(|(k, v)| NUMBER_FIELDS.contains(&k.as_str()) && v.is_string())
    {
        return Err(Error::invalid(
            k,
            format!("`{}` isn't a number (mm)", v.as_str().unwrap_or_default()),
        ));
    }
    let out = if state.staged.is_empty() && !route_changed(h, &rec)? {
        // Nothing noted, and its route is as it was built: nothing to redo.
        json!({"cable": tag, "changed": [], "note": "nothing noted, and its route is as built: nothing to do"})
    } else if state.staged.is_empty() {
        // Nothing noted: build it again along its route as it is now (after hand edits).
        let mut doc = doc;
        let saved = StripState {
            lengths: rec.strip.lengths,
            breakouts: rec.strip.breakouts.clone(),
            styles: rec.strip.styles.clone(),
            solder: rec.strip.solder,
            in_place: rec.strip.in_place.clone(),
            ..Default::default()
        };
        let spec = rec.spec.clone();
        let mut out = rebuild(h, &mut doc, rec, &spec, &RouteChange::default(), saved)?;
        out["changed"] = json!("rebuilt");
        out
    } else {
        let mut params = dialog_params(&rec);
        for (k, v) in &state.staged {
            if k == "jacket_color_hex" && !state.staged.contains_key("jacket_color") {
                // A color typed in: that's a custom one.
                params["jacket_color"] = json!("custom");
            }
            params[k.as_str()] = v.clone();
            // Typing a size makes the sizes custom.
            if [
                "conductor_diameter",
                "insulation_diameter",
                "jacket_diameter",
            ]
            .contains(&k.as_str())
                && !state.staged.contains_key("sizes")
            {
                params["sizes"] = json!("custom");
            }
        }
        let out = cable_entry(h, &params)?;
        // The next cable starts from this one's settings, its ends' finishes too.
        let mut next = params.clone();
        for e in ["a", "b"] {
            let finish = params
                .get(format!("end_{e}").as_str())
                .and_then(Value::as_str)
                .unwrap_or("none");
            let on = finish == "solder" || finish == "crimp";
            next[format!("{e}_terminate").as_str()] = json!(on);
            if on {
                next[format!("{e}_style").as_str()] = json!(finish);
            }
        }
        remember(h, &next)?;
        out
    };
    state.staged.clear();
    state.save(h)?;
    let doc = Document::load(h)?;
    if let Some(now) = doc.cables.iter().find(|c| c.tag == tag).cloned() {
        select(h, &now)?;
    }
    publish(h, &doc, &state, false);
    Ok(out)
}

/// Whether a cable's route was changed by hand since it was built: its length is different, or
/// lines drawn into it meet at sharp corners. (Its bodies follow a dragged route by themselves;
/// its strips, breakouts and terminations need building again.)
fn route_changed(h: &mut dyn Host, rec: &CableRecord) -> Result<bool> {
    let picks = if rec.kind == "insert" {
        crate::cable::route_as_drawn(h, &rec.path)?
    } else {
        rec.path.clone()
    };
    let path = crate::path::Path::resolve(h, &picks, false)?;
    if path.has_estimates() || (path.length() - rec.length).abs() > 0.01 {
        return Ok(true);
    }
    Ok(rec.kind == "insert" && crate::cable::drawn_plan(h, &picks, &rec.spec, false)?.is_some())
}

/// The `discard` entry (the panel's Discard): forget the panel's noted changes.
pub fn discard(h: &mut dyn Host, _p: &Value) -> Result<Value> {
    h.log("panel: discard");
    let doc = Document::load(h)?;
    let mut state = PanelState::load(h);
    let n = state.staged.len();
    if n > 0 {
        state.staged.clear();
        state.save(h)?;
    }
    publish(h, &doc, &state, false);
    Ok(json!({"discarded": n}))
}

// ---- Dialog hooks ---------------------------------------------------------------------------

/// Why a cable field doesn't apply to a cable with these values (None: it does).
fn not_used(field: &str, v: &Value) -> Option<&'static str> {
    if field_shows(field, v) {
        return None;
    }
    Some(match field {
        "layout" => "only 2-5 conductor and 2-4 pair cables can be flat",
        "strip_a_jacket" | "strip_a_insulation" | "lead_a"
            if v.get("end_a")
                .and_then(Value::as_str)
                .is_some_and(|f| f != "none") =>
        {
            "end A is terminated: its strips are set"
        }
        "strip_b_jacket" | "strip_b_insulation" | "lead_b"
            if v.get("end_b")
                .and_then(Value::as_str)
                .is_some_and(|f| f != "none") =>
        {
            "end B is terminated: its strips are set"
        }
        "jacket_color" | "jacket_diameter" | "strip_a_jacket" | "strip_b_jacket" => "no jacket",
        "jacket_color_hex" => "pick Custom as the color first",
        "twist" => "only round cables of more than one conductor twist",
        "lay_length" => "no twist",
        "roll" => "only a flat cable rolls",
        "draw_strands" => "solid conductors",
        _ => "not used",
    })
}

/// Whether a cable field shows, by the dialog's own rules (manifest), for these values.
fn field_shows(field: &str, v: &Value) -> bool {
    let s = |k: &str, d: &str| v.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
    let t = s("cable_type", "p1");
    let flat_ok = ["c2", "c3", "c4", "c5", "p2", "p3", "p4"].contains(&t.as_str());
    let layout = if flat_ok {
        s("layout", "round")
    } else {
        String::new()
    };
    let jacket = v
        .get("jacket")
        .and_then(Value::as_bool)
        .unwrap_or(t != "c1");
    let twistable = t == "p1" || (layout == "round" && t != "c1");
    let twist = twistable && v.get("twist").and_then(Value::as_bool).unwrap_or(false);
    // A terminated end's strips and lead are its termination's own.
    let free_end = |e: &str| {
        v.get(format!("end_{e}").as_str())
            .and_then(Value::as_str)
            .is_none_or(|f| f == "none")
    };
    match field {
        "strip_a_jacket" if !free_end("a") => false,
        "strip_b_jacket" if !free_end("b") => false,
        "strip_a_insulation" | "lead_a" => free_end("a"),
        "strip_b_insulation" | "lead_b" => free_end("b"),
        "layout" => flat_ok,
        "jacket_color" | "jacket_diameter" | "strip_a_jacket" | "strip_b_jacket" => jacket,
        "jacket_color_hex" => {
            jacket && v.get("jacket_color").and_then(Value::as_str) == Some("custom")
        }
        "twist" => twistable,
        "lay_length" => twist,
        "roll" => layout == "flat",
        "draw_strands" => s("conductor", "solid") == "stranded",
        _ => true,
    }
}

/// Each layer's size from the gauge (shown, not editable) unless Sizes is Custom; the lay
/// length from the gauge.
fn size_patches(values: &Value, out: &mut Map<String, Value>) {
    let mut v = values.clone();
    let custom = values.get("sizes").and_then(Value::as_str) == Some("custom");
    if let Some(o) = v.as_object_mut() {
        o.insert("sizes".into(), json!("gauge"));
    }
    let Ok(spec) = CableSpec::from_params(&v) else {
        return;
    };
    let (c, i, j) = spec.diameters();
    for (k, d) in [
        ("conductor_diameter", Some(c)),
        ("insulation_diameter", Some(i)),
        ("jacket_diameter", j),
    ] {
        let mut patch = json!({"enabled": custom});
        if let (false, Some(d)) = (custom, d) {
            patch["value"] = json!(round3(d));
        }
        out.insert(k.into(), patch);
    }
    if let Some(size) = crate::catalog::awg_size(&spec.awg) {
        out.insert("lay_length".into(), json!({"default": size.lay}));
    }
}

/// Whether the panel's form edits `key` (a cable setting the Cable dialog has).
pub fn panel_edits(key: &str) -> bool {
    SPEC_FIELDS.contains(&key)
        || key.starts_with("strip_")
        || ["end_a", "end_b"].contains(&key)
        || toggle_choice(key, &json!(true)).is_some()
}

/// The settings a new cable takes from the last one made (all but where it goes: its ends,
/// places, length).
const REMEMBERED: [&str; 27] = [
    "a_terminate",
    "a_style",
    "b_terminate",
    "b_style",
    "draw_strands",
    "cable_type",
    "layout",
    "name",
    "colors",
    "sizes",
    "conductor",
    "awg",
    "conductor_diameter",
    "insulation_diameter",
    "strip_a_insulation",
    "strip_b_insulation",
    "jacket",
    "jacket_diameter",
    "jacket_color",
    "jacket_color_hex",
    "strip_a_jacket",
    "strip_b_jacket",
    "min_bend",
    "twist",
    "lay_length",
    "roll",
    "component",
];
const LAST_CABLE: &str = "last-cable";

/// After Insert Wire or Route Cable made a cable: its settings, for the next one's dialog (in
/// the user's own storage, so they carry over to other designs too).
pub fn remember(h: &mut dyn Host, params: &Value) -> Result<()> {
    let mut last = h
        .user_get(LAST_CABLE)
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    for k in REMEMBERED {
        if let Some(v) = params.get(k).filter(|v| !v.is_null()) {
            last.insert(k.to_string(), v.clone());
        }
    }
    h.user_set(LAST_CABLE, &Value::Object(last))
}

/// A new cable's dialog: the last cable's settings in every field the user hasn't changed.
/// SolidCraft sends a field the user hasn't changed as its default, keeps a field they have
/// changed whatever the hook says, and puts a field back to its default when a reply leaves
/// its value out: so the values go out with every reply. A setting that follows the cable's
/// type or gauge (colors, jacket, twist, lay length) is the last cable's only while the type
/// and gauge are too; otherwise the dialog's own default for the new type stands.
/// Returns the values as the dialog shows them (for the sizes that follow from them).
fn last_cable_patches(h: &mut dyn Host, values: &Value, out: &mut Map<String, Value>) -> Value {
    let mut now = values.clone();
    let Some(mut last) = h.user_get(LAST_CABLE).and_then(|v| v.as_object().cloned()) else {
        return now;
    };
    // (Saved before the color names were American: the dialog no longer has these.)
    if let Some(Value::String(c)) = last.get("jacket_color") {
        let renamed = match c.as_str() {
            "grey" => Some("gray"),
            "violet" => Some("purple"),
            _ => None,
        };
        if let Some(n) = renamed {
            last.insert("jacket_color".into(), json!(n));
        }
    }
    let defaults = new_cable_defaults();
    let at_default = |k: &str, v: Option<&Value>| {
        defaults
            .get(k)
            .and_then(Value::as_array)
            .is_some_and(|d| d.iter().any(|x| same_value(v, Some(x))))
    };
    let Some(n) = now.as_object_mut() else {
        return now;
    };
    // The type and gauge first: what the dialog shows for them.
    for k in ["cable_type", "awg"] {
        if let Some(v) = last.get(k)
            && n.contains_key(k)
            && at_default(k, n.get(k))
        {
            n.insert(k.into(), v.clone());
        }
    }
    let same = |k: &str, n: &Map<String, Value>| same_value(n.get(k), last.get(k));
    for (k, v) in &last {
        // (A field hidden until another is set, like an end's termination until Terminate is
        // ticked, isn't among the values: it takes the last cable's too.)
        let hidden = k.ends_with("_style");
        if !REMEMBERED.contains(&k.as_str()) || !(n.contains_key(k) || hidden) {
            continue;
        }
        let follows = match k.as_str() {
            "colors" | "jacket" | "jacket_color" | "jacket_color_hex" | "twist" => Some("cable_type"),
            "lay_length" => Some("awg"),
            _ => None,
        };
        if follows.is_some_and(|f| !same(f, n)) {
            continue;
        }
        out.insert(k.clone(), json!({"value": v}));
        if at_default(k, n.get(k)) {
            n.insert(k.clone(), v.clone());
        }
    }
    now
}

/// A new cable's fields' defaults as its dialog has them (plugin.json): each one's own, then
/// those it takes under conditions.
fn new_cable_defaults() -> Map<String, Value> {
    serde_json::from_str(include_str!("../data/new_cable_defaults.json")).unwrap_or_default()
}

/// Two field values alike (numbers within 1e-6).
fn same_value(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(Value::Number(x)), Some(Value::Number(y))) => {
            (x.as_f64().unwrap_or(0.0) - y.as_f64().unwrap_or(0.0)).abs() < 1e-6
        }
        (a, b) => a == b,
    }
}

/// Add field patches to what's already patched (a value from the last cable, its size from the
/// gauge).
fn merge_patches(out: &mut Map<String, Value>, more: Map<String, Value>) {
    for (k, v) in more {
        match out.get_mut(&k).and_then(Value::as_object_mut) {
            Some(o) => o.extend(v.as_object().cloned().unwrap_or_default()),
            None => {
                out.insert(k, v);
            }
        }
    }
}

/// What a dialog shows, as its fields change.
pub fn update_fields(h: &mut dyn Host, entry: &str, values: &Value) -> Value {
    let mut out = Map::new();
    match entry {
        "insert" | "route" => {
            let now = last_cable_patches(h, values, &mut out);
            if entry == "insert" {
                let picked = values
                    .get("ends")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty());
                out.insert("length".into(), json!({"visible": !picked}));
            }
            let mut sizes = Map::new();
            size_patches(&now, &mut sizes);
            merge_patches(&mut out, sizes);
        }
        "cable" => {
            if let Ok(o) = cable_fields(h, values) {
                out = o;
            }
        }
        _ => {}
    }
    Value::Object(out)
}

/// The Cable dialog: on picking a cable, every field from it; then sizes as the fields change.
fn cable_fields(h: &mut dyn Host, values: &Value) -> Result<Map<String, Value>> {
    let mut out = Map::new();
    let name = values
        .get("cable")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str);
    let Some(name) = name else { return Ok(out) };
    let doc = Document::load(h)?;
    let Some(rec) = doc.cables.iter().find(|c| c.owns(name)) else {
        return Ok(out);
    };
    let loaded = values.get("editing").and_then(Value::as_str) == Some(rec.tag.as_str());
    let mut now = values.clone();
    if !loaded {
        let fill = dialog_params(rec);
        if let (Some(n), Some(f)) = (now.as_object_mut(), fill.as_object()) {
            for (k, v) in f {
                if k != "cable" {
                    n.insert(k.clone(), v.clone());
                }
            }
        }
        for (k, v) in fill.as_object().into_iter().flatten() {
            if k != "cable"
                && (SPEC_FIELDS.contains(&k.as_str())
                    || k.starts_with("strip_")
                    || k == "editing"
                    || k == "length")
                && field_shows(k, &now)
            {
                out.insert(k.clone(), json!({"value": v}));
            }
        }
    }
    out.insert("length".into(), json!({"enabled": false}));
    // Sizes follow the gauge (when not custom) as the fields change.
    let mut sizes = Map::new();
    size_patches(&now, &mut sizes);
    merge_patches(&mut out, sizes);
    // A cable along a path of its own keeps it: no ends or places to pick.
    let own_path = rec.kind != "insert";
    for k in ["waypoints", "clear_waypoints", "replan"] {
        out.insert(k.into(), json!({"visible": !own_path}));
    }
    Ok(out)
}

#[cfg(test)]
mod panel_choice_tests {
    use super::*;

    /// Choices typed into the panel (its dropdowns send nothing): ids, titles, short forms.
    #[test]
    fn typed_choices() {
        let t = |k: &str, x: &str| typed_choice(k, x);
        assert_eq!(t("cable_type", "3").as_deref(), Some("c3"));
        assert_eq!(t("cable_type", "2p").as_deref(), Some("p2"));
        assert_eq!(t("cable_type", "2 pair").as_deref(), Some("p2"));
        assert_eq!(t("cable_type", "4 conductor").as_deref(), Some("c4"));
        assert_eq!(t("cable_type", "9"), None);
        assert_eq!(t("awg", "18").as_deref(), Some("18"));
        assert_eq!(t("awg", "18 AWG").as_deref(), Some("18"));
        assert_eq!(t("awg", "17"), None);
        assert_eq!(t("colors", "NEC").as_deref(), Some("nec"));
        assert_eq!(t("colors", "eu").as_deref(), Some("iec"));
        assert_eq!(t("colors", "TIA-568 data").as_deref(), Some("tia568"));
        assert_eq!(t("jacket_color", "red").as_deref(), Some("red"));
        assert_eq!(
            t("jacket_color", "Scheme's color").as_deref(),
            Some("scheme")
        );
        assert_eq!(
            toggle_choice("end_a_crimp", &json!(true)),
            Some(("end_a", "crimp"))
        );
        assert_eq!(
            toggle_choice("end_b_solder", &json!(false)),
            Some(("end_b", "none"))
        );
    }

    /// Every value the panel writes into a choice field is one of the choices the panel declares
    /// for it (a dropdown whose value isn't one of its own choices can't be changed).
    #[test]
    fn choice_values_are_the_declared_choices() {
        let spec = crate::panel::spec();
        let mut declared: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for n in spec["panels"][0]["layout"]["nodes"].as_array().unwrap() {
            if let Some(f) = n["widget"].get("form") {
                for field in f["fields"].as_array().unwrap() {
                    if field["kind"] == "choice" {
                        declared.insert(
                            field["key"].as_str().unwrap().into(),
                            field["choices"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .map(|c| c.as_str().unwrap().to_string())
                                .collect(),
                        );
                    }
                }
            }
        }
        let mut bad = Vec::new();
        for (key, list) in &declared {
            for (id, _) in choices(key).unwrap_or_default() {
                let v = shown(key, &json!(id));
                if !v.as_str().is_some_and(|t| list.iter().any(|c| c == t)) {
                    bad.push(format!("{key}: {id} shows {v}, declared {list:?}"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
