//! What the plugin needs from SolidCraft, as a trait, so the cable logic runs against the real
//! host in the WebAssembly component and against a scripted fake in native unit tests.

use serde_json::Value;
use std::fmt;

/// Why a run stops. Every failed SolidCraft command ends the run (the host undoes everything the
/// run did), so the plugin checks what it can before it calls anything that edits.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// A parameter is wrong: the field and why.
    Invalid { field: String, reason: String },
    /// Valid input this plugin does not handle.
    Unsupported(String),
    /// A SolidCraft command failed or refused. `host` keeps the host's own error, when there is
    /// one, so it reaches the user unchanged.
    Command {
        command: String,
        reason: String,
        host: Option<HostError>,
    },
}

/// The host's own error value, kept opaque so this module does not depend on the bindings.
#[derive(Debug, Clone, PartialEq)]
pub struct HostError(pub String);

impl Error {
    pub fn invalid(field: &str, reason: impl Into<String>) -> Self {
        Error::Invalid {
            field: field.to_string(),
            reason: reason.into(),
        }
    }
    pub fn unsupported(reason: impl Into<String>) -> Self {
        Error::Unsupported(reason.into())
    }
    pub fn reply(command: &str, reason: impl Into<String>) -> Self {
        Error::Command {
            command: command.to_string(),
            reason: reason.into(),
            host: None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Invalid { field, reason } => write!(f, "{field}: {reason}"),
            Error::Unsupported(r) => write!(f, "{r}"),
            Error::Command {
                command, reason, ..
            } => write!(f, "{command}: {reason}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The host calls the cable code makes.
pub trait Host {
    /// Run a SolidCraft command (the same ids and JSON as `solidcraft-cli exec`).
    fn run(&mut self, command: &str, args: &Value) -> Result<Value>;
    /// A line for the plugin log.
    fn log(&mut self, _message: &str) {}
    /// Progress for a long run, 0..1.
    fn progress(&mut self, _fraction: f32, _message: &str) {}
    /// Ask the app to open one of this plugin's entry forms, filled with `params`, after the run.
    /// Programs (CLI, MCP) have no window: the host refuses, and the caller carries on.
    fn open_form(&mut self, _entry: &str, _params: &Value) -> bool {
        false
    }
    /// Replace the docked Cables panel's data: (slash path, text, number or flag) pairs.
    /// `show`: also open the panel. Best effort: no panel (a program, an old host) is not an
    /// error.
    fn set_panel(&mut self, _data: &[(String, Value)], _show: bool) {}
    /// Change some of the panel's data, leaving the rest as it is (one field's echo).
    fn update_panel(&mut self, _data: &[(String, Value)]) {}
    /// This user's own settings, kept outside designs (SolidCraft's user storage): no undo
    /// step, the design isn't changed. None when there is none (or no such storage).
    fn user_get(&mut self, _key: &str) -> Option<Value> {
        None
    }
    fn user_set(&mut self, _key: &str, _value: &Value) -> Result<()> {
        Ok(())
    }
    /// Which design is open (its id), to keep per-design settings apart.
    fn design_id(&mut self) -> Option<String> {
        None
    }
}
