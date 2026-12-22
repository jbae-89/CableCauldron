//! CableCauldron for SolidCraft: jacketed cables as objects (each layer's size, color and
//! strips), laid on planned, hand-editable routes, terminated or broken out at their ends.
//!
//! Entries (see `cablecauldron/plugin.json`):
//! - `insert`: a cable between up to two picked ends, every property set up front.
//! - `cable`: one cable's dialog: its properties, strips, colors and route.
//! - `terminate`, `breakout`: each conductor to its contact at one end.
//! - `route`: a cable along existing sketch curves or a body's edges.
//! - `samples`: every type side by side, to see them.
//! - `open`, `refresh`: the docked Cables panel (open a row's dialog; list the cables).

wit_bindgen::generate!({ path: "wit", world: "panel-dialog-plugin" });

pub mod cable;
pub mod catalog;
pub mod colors;
pub mod dress;
pub mod entries;
pub mod floor;
pub mod geom;
pub mod grid;
pub mod host;
pub mod layout;
pub mod mesh;
pub mod object;
pub mod panel;
pub mod path;
pub mod pathways;
pub mod route;
pub mod store;

#[cfg(test)]
pub(crate) mod fake;

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn length_shows_only_without_ends() {
        let mut f = crate::fake::Fake::new();
        assert_eq!(
            super::update_fields(&mut f, "insert", &json!({"ends": []}))["length"],
            json!({"visible": true})
        );
        assert_eq!(
            super::update_fields(&mut f, "insert", &json!({}))["length"],
            json!({"visible": true})
        );
        assert_eq!(
            super::update_fields(
                &mut f,
                "insert",
                &json!({"ends": [{"type": "face", "body": "B", "index": 1}]})
            )["length"],
            json!({"visible": false})
        );
    }

    #[test]
    fn sizes_follow_the_gauge_until_custom() {
        let mut f = crate::fake::Fake::new();
        let p = super::update_fields(&mut f, "insert", &json!({"cable_type": "c2", "awg": "14"}));
        assert_eq!(p["conductor_diameter"]["enabled"], false);
        assert!(
            (p["conductor_diameter"]["value"].as_f64().unwrap() - 1.628).abs() < 0.01,
            "{p}"
        );
        let ins = p["insulation_diameter"]["value"].as_f64().unwrap();
        let jac = p["jacket_diameter"]["value"].as_f64().unwrap();
        assert!(ins > 1.628 && jac > 2.0 * ins, "{p}");
        let p = super::update_fields(
            &mut f,
            "insert",
            &json!({"cable_type": "c2", "awg": "14", "sizes": "custom"}),
        );
        assert_eq!(p["jacket_diameter"], json!({"enabled": true}));
    }

    #[test]
    fn the_cable_dialog_fills_in_from_the_cable() {
        let mut f = crate::fake::Fake::new();
        let r = crate::dispatch(&mut f, "insert", &json!({"cable_type": "c3", "awg": "14", "colors": "iec", "layout": "flat", "strip_b_jacket": 10, "strip_b_insulation": 4})).unwrap();
        let body = r["bodies"]["insulation"][0].as_str().unwrap();
        // As the dialog opens (its defaults: a pair), with a cable body picked.
        let patch = super::update_fields(
            &mut f,
            "cable",
            &json!({"cable": [{"type": "body", "name": body}]}),
        );
        assert_eq!(patch["cable_type"]["value"], "c3");
        assert_eq!(patch["awg"]["value"], "14");
        assert_eq!(patch["colors"]["value"], "iec");
        assert_eq!(patch["layout"]["value"], "flat");
        assert_eq!(patch["strip_b_jacket"]["value"], 10.0);
        assert_eq!(patch["editing"]["value"], "Cable 1");
        assert_eq!(patch["length"]["enabled"], false);
        assert!(patch.get("name").is_none());
        // Once loaded, fields are left to the person (only sizes keep following the gauge).
        let patch = super::update_fields(
            &mut f,
            "cable",
            &json!({"cable": [{"type": "body", "name": body}], "editing": "Cable 1", "awg": "12"}),
        );
        assert!(patch.get("cable_type").is_none());
        assert!(patch["conductor_diameter"]["value"].as_f64().unwrap() > 2.0);
        // Nothing picked, or not a cable: nothing to fill.
        assert_eq!(super::update_fields(&mut f, "cable", &json!({})), json!({}));
        assert_eq!(
            super::update_fields(
                &mut f,
                "cable",
                &json!({"cable": [{"type": "body", "name": "Nope"}]})
            ),
            json!({})
        );
    }
}

use craft::plugin::types::{CommandFailure, FieldFailure, PluginError};
use craft::plugin::{clock, commands, control, design_state, forms, log, ui, user_storage};
use exports::craft::plugin::entry::Guest;
#[cfg_attr(feature = "trace", allow(unused_imports))]
use host::{Error, Host, HostError};
use serde_json::Value;
use std::cell::RefCell;

thread_local! {
    /// The host's error from the command that failed, returned to it as it was.
    static LAST_HOST_ERROR: RefCell<Option<PluginError>> = const { RefCell::new(None) };
    /// Development builds: the last commands sent.
    #[cfg(feature = "trace")]
    static TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The real host: SolidCraft, through the WIT imports.
struct Wasm;

impl Host for Wasm {
    fn run(&mut self, command: &str, args: &Value) -> host::Result<Value> {
        // Development builds (`--features trace`) log every command the plugin sends, and a
        // failed command's error carries the last ones sent (a failed run keeps no log).
        #[cfg(feature = "trace")]
        let line = {
            let a = args.to_string();
            let line = format!("run {command} {}", &a[..a.floor_char_boundary(600)]);
            log::log(log::Level::Info, &line[..line.floor_char_boundary(100)]);
            TRACE.with(|t| {
                let mut t = t.borrow_mut();
                t.push(line.clone());
                let n = t.len();
                if n > 60 {
                    t.drain(..n - 60);
                }
                // SolidCraft ends a run at its first failed command, log and all: keep the
                // trail outside the design, where a failed run leaves it (user storage).
                let _ = user_storage::set("trace", &serde_json::to_string(&*t).unwrap_or_default());
            });
            line
        };
        // (A failed command's own error is kept for the run's report only while it's the last
        // one sent: one the plugin handled, a mesh too big to send say, isn't the reason a later
        // refusal fails the run.)
        LAST_HOST_ERROR.with(|l| *l.borrow_mut() = None);
        let t0 = clock::now();
        let reply = commands::run(command, &args.to_string());
        let ms = clock::now().saturating_sub(t0);
        PROFILE.with(|p| {
            let mut p = p.borrow_mut();
            let e = p.entry(command.to_string()).or_insert((0u32, 0u64));
            e.0 += 1;
            e.1 += ms;
        });
        match reply {
            Ok(reply) => serde_json::from_str(&reply)
                .map_err(|e| Error::reply(command, format!("unreadable reply: {e}"))),
            #[cfg(feature = "trace")]
            Err(e) => {
                let _ = line;
                let sent = TRACE.with(|t| t.borrow().join(" || "));
                Err(Error::Command {
                    command: command.into(),
                    reason: format!("{} ### commands sent: {sent}", describe(&e)),
                    host: None,
                })
            }
            #[cfg(not(feature = "trace"))]
            Err(e) => {
                let reason = describe(&e);
                LAST_HOST_ERROR.with(|l| *l.borrow_mut() = Some(e));
                Err(Error::Command {
                    command: command.into(),
                    reason: reason.clone(),
                    host: Some(HostError(reason)),
                })
            }
        }
    }
    fn log(&mut self, message: &str) {
        // SolidCraft ends the run on a log line over 1 KiB (and on 64 KiB in all).
        log::log(
            log::Level::Info,
            &message[..message.floor_char_boundary(1000)],
        );
    }
    fn progress(&mut self, fraction: f32, message: &str) {
        control::progress(fraction, message);
    }
    fn open_form(&mut self, entry: &str, params: &Value) -> bool {
        forms::open(entry, &params.to_string()).is_ok()
    }
    fn set_panel(&mut self, data: &[(String, Value)], show: bool) {
        let _ = ui::clear_data(panel::ID);
        let _ = ui::set_data(panel::ID, &cells(data));
        if show {
            let _ = ui::show_panel(panel::ID, true);
        }
    }
    fn update_panel(&mut self, data: &[(String, Value)]) {
        let _ = ui::set_data(panel::ID, &cells(data));
    }
    fn user_get(&mut self, key: &str) -> Option<Value> {
        user_storage::get(key)
            .ok()
            .flatten()
            .and_then(|t| serde_json::from_str(&t).ok())
    }
    fn user_set(&mut self, key: &str, value: &Value) -> host::Result<()> {
        user_storage::set(key, &value.to_string())
            .map_err(|e| Error::reply("user-storage.set", describe(&e)))
    }
    fn design_id(&mut self) -> Option<String> {
        let token: Value = serde_json::from_str(&design_state::get_token().ok()?).ok()?;
        token
            .get("document_id")
            .and_then(Value::as_str)
            .map(String::from)
    }
}

/// A panel event as the panel entry takes it: {panel, event, path, row, value} with the value as
/// `{"text": ...}`, `{"number": ...}`, `{"flag": ...}` (or null).
fn event_params(e: &ui::UiEvent) -> Value {
    use craft::plugin::types::Value as Cell;
    use ui::EventKind;
    let event = match e.event {
        EventKind::Press => "press",
        EventKind::Select => "select",
        EventKind::Edit => "edit",
        EventKind::Change => "change",
        EventKind::Enter => "enter",
        EventKind::Exit => "exit",
    };
    let value = match &e.value {
        None | Some(Cell::None) => Value::Null,
        Some(Cell::Flag(b)) => serde_json::json!({"flag": b}),
        Some(Cell::Integer(i)) => serde_json::json!({"integer": i}),
        Some(Cell::Number(x)) => serde_json::json!({"number": x}),
        Some(Cell::Text(t)) => serde_json::json!({"text": t}),
        Some(Cell::GeometryRef(g)) => serde_json::json!({"geometry-ref": g}),
    };
    serde_json::json!({"panel": e.panel, "event": event, "path": e.path, "row": e.row, "value": value})
}

/// Panel data as the host takes it.
fn cells(data: &[(String, Value)]) -> Vec<craft::plugin::types::Datum> {
    use craft::plugin::types::{Datum, Value as Cell};
    data.iter()
        .map(|(path, v)| {
            let value = match v {
                Value::Number(n) => Cell::Number(n.as_f64().unwrap_or(0.0)),
                Value::Bool(b) => Cell::Flag(*b),
                Value::String(t) => Cell::Text(t.clone()),
                Value::Null => Cell::None,
                Value::Object(o)
                    if o.len() == 1 && o.get("integer").and_then(Value::as_i64).is_some() =>
                {
                    Cell::Integer(o["integer"].as_i64().unwrap_or(0))
                }
                other => Cell::Text(other.to_string()),
            };
            Datum {
                path: path.clone(),
                value,
            }
        })
        .collect()
}

fn describe(e: &PluginError) -> String {
    match e {
        PluginError::PermissionDenied(s)
        | PluginError::LimitExceeded(s)
        | PluginError::Trap(s)
        | PluginError::Unsupported(s) => s.clone(),
        PluginError::CommandFailed(f) => format!("{}: {}", f.command, f.reason),
        PluginError::InvalidManifest(f) | PluginError::InvalidInput(f) => {
            format!("{}: {}", f.field, f.reason)
        }
        PluginError::Cancelled => "cancelled".into(),
    }
}

/// A failed command the plugin handled (a mesh too big to send, tried coarser): not the reason
/// for a later failure.
pub fn forget_host_error() {
    #[cfg(not(test))]
    LAST_HOST_ERROR.with(|l| *l.borrow_mut() = None);
}

fn to_plugin_error(e: Error) -> PluginError {
    // Development builds: the host keeps a failed command's own reason; this one carries the
    // commands sent before it.
    #[cfg(feature = "trace")]
    if let Error::Command {
        command,
        reason,
        host: None,
    } = &e
        && reason.contains("### commands sent")
    {
        return PluginError::Unsupported(format!("{command}: {reason}"));
    }
    match e {
        Error::Invalid { field, reason } => {
            PluginError::InvalidInput(FieldFailure { field, reason })
        }
        Error::Unsupported(r) => PluginError::Unsupported(r),
        Error::Command {
            host: Some(_),
            command,
            reason,
        } => LAST_HOST_ERROR
            .with(|l| l.borrow_mut().take())
            .unwrap_or(PluginError::CommandFailed(CommandFailure {
                command,
                reason,
            })),
        Error::Command {
            command,
            reason,
            host: None,
        } => PluginError::CommandFailed(CommandFailure { command, reason }),
    }
}

/// Run an entry against any host: the component's own dispatch, also used by the tests.
pub fn dispatch(h: &mut dyn Host, entry: &str, params: &Value) -> host::Result<Value> {
    // Route preferences last only for the run that sets them.
    grid::set_prefs(Default::default());
    let out = match entry {
        "bunch" => entries::bunch(h, params),
        "dress" => dress::dress(h, params),
        // (Scripts from before Dress: Assemble made a jacket.)
        "assemble" => {
            let mut p = params.clone();
            p["style"] = serde_json::json!("jacket");
            dress::dress(h, &p)
        }
        "insert" => entries::insert(h, params),
        // (Tests: Insert's route planned and reported, nothing built.)
        "plan" => {
            let mut p = params.clone();
            p["plan_only"] = serde_json::json!(true);
            // (Tests: planned as a bunch's trunk, this wide.)
            if let Some(w) = p.get("bundle").and_then(serde_json::Value::as_f64) {
                grid::set_prefs(grid::Prefs {
                    bundle: Some(w),
                    ..Default::default()
                });
            }
            // (Tests: as a Bunch follower: these cables ignored, laid beside those.)
            let names = |k: &str| -> Vec<String> {
                p.get(k)
                    .and_then(serde_json::Value::as_str)
                    .map(|a| {
                        a.split(',')
                            .map(|x| x.trim().to_string())
                            .filter(|x| !x.is_empty())
                            .collect()
                    })
                    .unwrap_or_default()
            };
            if p.get("attract").is_some() || p.get("ignore").is_some() {
                grid::set_prefs(grid::Prefs {
                    ignore: names("ignore"),
                    attract: names("attract"),
                    attract_cost: p
                        .get("attract_cost")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(0.02),
                    ..grid::prefs()
                });
            }
            entries::REPORT.with(|r| r.set(true));
            let at: Vec<f64> = p
                .get("map_at")
                .and_then(serde_json::Value::as_str)
                .map(|a| a.split(',').filter_map(|x| x.trim().parse().ok()).collect())
                .unwrap_or_default();
            grid::MAP_AT.with(|m| m.set((at.len() == 3).then(|| [at[0], at[1], at[2]])));
            if let Some(t) = p.get("tune").and_then(serde_json::Value::as_str) {
                grid::tune(t);
            }
            let out = entries::insert(h, &p);
            grid::MAP_AT.with(|m| m.set(None));
            entries::REPORT.with(|r| r.set(false));
            out
        }
        "cable" => object::cable_entry(h, params),
        "terminate" => cable::terminate_entry(h, params),
        "breakout" => cable::breakout(h, params),
        "route" => cable::route(h, params),
        "samples" => entries::samples(h, params),
        "panel" => return object::panel_entry(h, params),
        "edit-cable" => return object::edit_button(h, params),
        "apply" => return object::apply(h, params),
        "discard" => return object::discard(h, params),
        // Scripts may still call these; the dialog folds them into `cable`.
        "edit" => entries::edit(h, params),
        "strip" => cable::strip(h, params),
        "recolor" => cable::recolor(h, params),
        other => return Err(Error::invalid("entry", format!("no entry `{other}`"))),
    }?;
    // Nothing it made to build with is left showing: its routes' and profiles' sketches, rails,
    // and the planes its cuts follow.
    if [
        "insert", "route", "bunch", "dress", "assemble", "cable", "apply", "edit", "strip",
    ]
    .contains(&entry)
    {
        cable::hide_generated(h)?;
    }
    // The next cable starts from this one's settings.
    if ["insert", "route"].contains(&entry) {
        object::remember(h, params)?;
    }
    // The Cables panel shows what changed.
    object::show(h);
    Ok(out)
}

/// What a dialog shows, as its fields change.
pub fn update_fields(h: &mut dyn Host, entry: &str, values: &Value) -> Value {
    object::update_fields(h, entry, values)
}

struct Plugin;

thread_local! {
    /// Time spent in each SolidCraft command this run: (calls, clock units).
    static PROFILE: RefCell<std::collections::BTreeMap<String, (u32, u64)>> = RefCell::new(Default::default());
    /// The panel event `on_event` was just given, for the entry SolidCraft runs next.
    static PANEL_EVENT: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
}

impl exports::craft::plugin::dialog_provider::Guest for Plugin {
    fn update_fields(entry: String, values: String) -> Result<String, PluginError> {
        let values: Value = serde_json::from_str(&values).unwrap_or(Value::Null);
        let mut h = Wasm;
        Ok(update_fields(&mut h, &entry, &values).to_string())
    }
}

impl Guest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let params: Value = serde_json::from_str(&params).map_err(|e| {
            PluginError::InvalidInput(FieldFailure {
                field: "params".into(),
                reason: e.to_string(),
            })
        })?;
        // A panel event: SolidCraft hands it to `on_event` just before this, and (the app, not
        // always a script) with the parameters too.
        let event = PANEL_EVENT.with(|e| e.borrow_mut().take());
        let params = match event {
            Some(ev) if params.get("event").is_none() => ev,
            _ => params,
        };
        let mut h = Wasm;
        // Development builds: a refusal comes back as a result, with the commands sent before it
        // (a failed run keeps nothing). Only refusals: a failed SolidCraft command ends the run
        // before the plugin hears of it.
        let started = clock::now();
        PROFILE.with(|p| p.borrow_mut().clear());
        cable::INSIDE.with(|m| m.borrow_mut().clear());
        cable::CLASSIFIED.with(|m| m.borrow_mut().clear());
        // (Parts can change between runs: their meshes are fetched again.)
        mesh::MESHES.with(|m| m.borrow_mut().clear());
        let out = dispatch(&mut h, &entry, &params);
        // Where the time went (the slowest commands), for the log.
        let total = clock::now().saturating_sub(started);
        let mut rows: Vec<(String, u32, u64)> = PROFILE.with(|p| {
            p.borrow()
                .iter()
                .map(|(k, v)| (k.clone(), v.0, v.1))
                .collect()
        });
        rows.sort_by_key(|r| std::cmp::Reverse(r.2));
        let top: Vec<String> = rows
            .iter()
            .take(8)
            .map(|(k, n, t)| format!("{k} {n}x {t}"))
            .collect();
        h.log(&format!("time: {entry} {total} total; {}", top.join(", ")));
        #[cfg(feature = "trace")]
        if let Err(e) = &out {
            let sent = TRACE.with(|t| t.borrow().clone());
            return Ok(
                serde_json::json!({"refused": e.to_string(), "commands_sent": sent}).to_string(),
            );
        }
        out.map(|v| v.to_string()).map_err(to_plugin_error)
    }
}

impl exports::craft::plugin::ui_provider::Guest for Plugin {
    fn describe() -> ui::Declarations {
        panel::declarations()
    }
    fn on_event(event: ui::UiEvent) -> Result<(), PluginError> {
        PANEL_EVENT.with(|e| *e.borrow_mut() = Some(event_params(&event)));
        // SolidCraft runs the field's or button's entry right after this, in this same instance:
        // the entry handles it (handling it here too ran every click and change twice).
        Ok(())
    }
    fn on_enter(_workspace: String) -> Result<(), PluginError> {
        Ok(())
    }
    fn on_exit(_workspace: String) -> Result<(), PluginError> {
        Ok(())
    }
}

// The component's export; native builds (the unit tests) have no host to export to.
#[cfg(target_arch = "wasm32")]
export!(Plugin);
