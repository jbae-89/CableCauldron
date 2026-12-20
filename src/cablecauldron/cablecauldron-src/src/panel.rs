//! The docked Cables panel: one row per cable; its row action opens that cable's dialog.
//! The same declarations are in `plugin.json` (`tools/gen_manifest.py` writes both from
//! `data/panel.json`), as SolidCraft requires.

use crate::craft::plugin::ui::{
    ButtonSpec, Column, Declarations, DockZone, Field, FieldKind, FormSpec, Layout, Node,
    PanelSpec, SelectionMode, Tab, TableSpec, Widget,
};
use serde_json::Value;

pub const ID: &str = "cables";
pub const BIND: &str = "cables";
/// The form's data path: the selected cable's values.
pub const FORM: &str = "/edit";

/// The panel as `data/panel.json` declares it.
pub fn spec() -> Value {
    serde_json::from_str(include_str!("../data/panel.json")).expect("data/panel.json")
}

fn s(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn opt(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(String::from)
}

/// The WIT form of `data/panel.json` (its widgets: groups, toolbars, tables, texts).
pub fn declarations() -> Declarations {
    let d = spec();
    let panels = d["panels"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| PanelSpec {
            id: s(p, "id"),
            title: s(p, "title"),
            zones: p["zones"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|z| match z.as_str() {
                    Some("left") => Some(DockZone::Left),
                    Some("right") => Some(DockZone::Right),
                    Some("bottom") => Some(DockZone::Bottom),
                    _ => None,
                })
                .collect(),
            layout: Layout {
                root: p["layout"]["root"].as_u64().unwrap_or(0) as u32,
                nodes: p["layout"]["nodes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|n| Node {
                        widget: widget(&n["widget"]),
                    })
                    .collect(),
            },
        })
        .collect();
    Declarations {
        ui_version: d["ui_version"].as_u64().unwrap_or(1) as u32,
        panels,
        workspaces: Vec::new(),
    }
}

fn button(b: &Value) -> ButtonSpec {
    ButtonSpec {
        label: s(b, "label"),
        icon: opt(b, "icon"),
        entry: s(b, "entry"),
    }
}

fn widget(w: &Value) -> Widget {
    if let Some(g) = w.get("group").and_then(Value::as_array) {
        return Widget::Group(
            g.iter()
                .filter_map(|x| x.as_u64().map(|x| x as u32))
                .collect(),
        );
    }
    if let Some(t) = w.get("tabs").and_then(Value::as_array) {
        return Widget::Tabs(
            t.iter()
                .map(|x| Tab {
                    label: s(x, "label"),
                    child: x["child"].as_u64().unwrap_or(0) as u32,
                })
                .collect(),
        );
    }
    if let Some(t) = w.get("toolbar").and_then(Value::as_array) {
        return Widget::Toolbar(t.iter().map(button).collect());
    }
    if let Some(t) = w.get("table") {
        return Widget::Table(TableSpec {
            bind: s(t, "bind"),
            row_id: s(t, "row_id"),
            columns: t["columns"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| Column {
                    key: s(c, "key"),
                    label: s(c, "label"),
                    unit: opt(c, "unit"),
                })
                .collect(),
            select: match t["select"].as_str() {
                Some("single") => SelectionMode::Single,
                Some("multi") => SelectionMode::Multi,
                _ => SelectionMode::None,
            },
            on_select: opt(t, "on_select"),
            on_edit: opt(t, "on_edit"),
        });
    }
    if let Some(f) = w.get("form") {
        return Widget::Form(FormSpec {
            bind: s(f, "bind"),
            fields: f["fields"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| Field {
                    key: s(x, "key"),
                    label: s(x, "label"),
                    kind: match x["kind"].as_str() {
                        Some("length") => FieldKind::Length,
                        Some("angle") => FieldKind::Angle,
                        Some("text") => FieldKind::Text,
                        Some("toggle") => FieldKind::Toggle,
                        Some("choice") => FieldKind::Choice,
                        Some("selection") => FieldKind::Selection,
                        _ => FieldKind::Number,
                    },
                    choices: x["choices"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|c| c.as_str().map(String::from))
                        .collect(),
                    on_change: opt(x, "on_change"),
                })
                .collect(),
        });
    }
    if let Some(t) = w.get("empty_state").and_then(Value::as_str) {
        return Widget::EmptyState(t.into());
    }
    Widget::Text(
        w.get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .into(),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn declares_the_cables_table() {
        let d = super::declarations();
        assert_eq!(d.panels.len(), 1);
        let p = &d.panels[0];
        assert_eq!(p.id, super::ID);
        let table = p.layout.nodes.iter().find_map(|n| match &n.widget {
            super::Widget::Table(t) => Some(t.clone()),
            _ => None,
        });
        let t = table.expect("a table");
        assert_eq!(t.bind, format!("/{}", super::BIND));
        assert_eq!(t.row_id, "id");
        assert_eq!(t.on_edit.as_deref(), Some("edit-cable"));
        assert_eq!(t.on_select.as_deref(), Some("panel"));
    }

    /// The form's choices are what the plugin reads back (tools/gen_manifest.py writes them).
    #[test]
    fn the_forms_choices_match_the_plugins() {
        let d = super::spec();
        // (The Check tab's fields aren't the cable's.)
        let fields: Vec<serde_json::Value> = d["panels"][0]["layout"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["widget"]["form"]["bind"] == "/edit")
            .filter_map(|n| n["widget"]["form"]["fields"].as_array().cloned())
            .flatten()
            .collect();
        assert!(!fields.is_empty(), "a form");
        for f in &fields {
            let want: Option<Vec<String>> = crate::object::choices(f["key"].as_str().unwrap())
                .map(|c| c.into_iter().map(|(_, t)| t).collect());
            if f["kind"] == "choice" {
                let have: Vec<String> = f["choices"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c.as_str().unwrap().to_string())
                    .collect();
                assert_eq!(Some(have), want, "{}", f["key"]);
            } else if f["kind"] != "text" {
                // (A choice may be typed: SolidCraft's panel dropdowns send nothing.)
                assert!(want.is_none(), "{} should be a choice or typed", f["key"]);
            }
        }
        // Every field the panel edits is one the plugin reads.
        for f in fields.iter().filter(|f| !f["on_change"].is_null()) {
            let k = f["key"].as_str().unwrap();
            assert!(super::super::object::panel_edits(k), "{k}");
        }
    }

    /// The tabs point at real nodes, and every node but the root is used once.
    #[test]
    fn the_tabs_and_groups_hold_every_node_once() {
        let d = super::declarations();
        let nodes = &d.panels[0].layout.nodes;
        let mut seen = vec![0usize; nodes.len()];
        for n in nodes {
            let children: Vec<u32> = match &n.widget {
                super::Widget::Group(c) => c.clone(),
                super::Widget::Tabs(t) => t.iter().map(|t| t.child).collect(),
                _ => Vec::new(),
            };
            for c in children {
                seen[c as usize] += 1;
            }
        }
        assert_eq!(seen[0], 0);
        assert!(seen[1..].iter().all(|n| *n == 1), "{seen:?}");
    }
}
