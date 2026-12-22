// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window asks juncd (and the desktop) to do (architecture §7.1:
//! every config change is a D-Bus call). Calls run on their own thread so
//! the window never waits for juncd; their effect comes back as the next
//! `Describe`, or for the system check through [`crate::app::checks_current`].

use crate::edits::{self, Edit};
use junc_core::store::{CONFLICT, Store};
use junc_ipc::{DaemonProxy, JunctionProxy, error_body};
use std::sync::mpsc;

/// One request.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Junction on or off (`Junction.SetEnabled`).
    Enabled { path: String, on: bool },
    /// Master volume (`Junction.SetVolume`).
    Volume { path: String, percent: u16 },
    /// Remove it (`Junction.Delete(true)`, after the window confirmed).
    Delete { path: String },
    /// Board 39: answer a `link_overridden` notice (`restore` or `leave`,
    /// `Daemon.ResolveLink`).
    ResolveLink {
        junction: String,
        reference: String,
        action: String,
    },
    /// A new display name (`Junction.Rename`; the id stays).
    Rename { path: String, name: String },
    /// The system default it is (`Junction.SetDefault`: `none`, `input`,
    /// `output`; board 37).
    SetDefault { path: String, role: String },
    /// A config change to one Junction (`GetConfig` → `Apply`).
    Edit { junction: String, edit: Edit },
    /// A new empty Junction (`Daemon.CreateJunction`).
    Create { name: String },
    /// Run the onboarding system check (`junc doctor --json`).
    Check,
    /// Put text on the clipboard (`wl-copy`).
    Copy(String),
    /// juncd's journal in a terminal (board 20).
    OpenLogs,
    /// Start at login (F9): `junc service status`, or `enable`/`disable`.
    Service(Option<bool>),
    /// A web page in the browser (`xdg-open`).
    Open(String),
    /// Board 42: every check of `junc doctor`.
    Doctor,
    /// Board 41: `junc doctor --bug-report`'s text.
    BugReport,
    /// Board 41: write the bug report into a file.
    Save { path: String, text: String },
    /// Board 46: write Junction `junction` as a preset file at `path`
    /// (`junc preset export`'s result, from `GetConfig`).
    ExportPreset { junction: String, path: String },
    /// Board 24: the setups juncd could import (`ScanImportable`).
    ImportScan,
    /// Board 24: import these setups, each as a Cable or not
    /// (`junc import ID… --as …`).
    Import(Vec<(String, bool)>),
    /// Junctions shown to JACK apps as inputs, or not (`jack_ports`,
    /// `GetConfig` → `Apply`).
    JackPorts(bool),
}

/// Where the window sends requests: juncd, or a scenario's mock.
pub trait Actions {
    fn send(&self, command: Command);
}

/// juncd over D-Bus, from a worker thread.
#[derive(Debug)]
pub struct Dbus {
    tx: mpsc::Sender<Command>,
}

impl Dbus {
    /// Starts the worker; `address` is a bus address (tests), `None` the
    /// session bus.
    pub fn spawn(address: Option<String>) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Command>();
        std::thread::Builder::new()
            .name("junc-actions".into())
            .spawn(move || {
                let conn = zbus::block_on(async {
                    match &address {
                        Some(a) => zbus::connection::Builder::address(a.as_str()).build().await,
                        None => zbus::Connection::session().await,
                    }
                });
                let Ok(conn) = conn else { return };
                for command in rx {
                    if local(&command) {
                        continue;
                    }
                    if let Err(e) = zbus::block_on(run(&conn, &command)) {
                        eprintln!("junc-gui: {command:?} failed: {e}");
                    }
                }
            })?;
        Ok(Self { tx })
    }
}

impl Actions for Dbus {
    fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }
}

/// Runs what needs no D-Bus; returns whether it did.
fn local(command: &Command) -> bool {
    match command {
        Command::Check => {
            // Doctor asks pacman and PipeWire: never hold up D-Bus calls.
            let _ = std::thread::Builder::new()
                .name("junc-doctor".into())
                .spawn(|| {
                    let rows = crate::checks::run().unwrap_or_else(|e| {
                        eprintln!("junc-gui: {e}");
                        Vec::new()
                    });
                    let _ = slint::invoke_from_event_loop(move || {
                        crate::app::checks_current(rows);
                    });
                });
            true
        }
        Command::Copy(text) => {
            let copied = std::process::Command::new("wl-copy")
                .arg("--")
                .arg(text)
                .status()
                .is_ok_and(|s| s.success());
            if !copied {
                eprintln!("junc-gui: wl-copy is not available to copy {text:?}");
            }
            true
        }
        Command::Service(on) => {
            let on = *on;
            let _ = std::thread::Builder::new()
                .name("junc-service".into())
                .spawn(move || {
                    let enabled = crate::checks::service(on).unwrap_or_else(|e| {
                        eprintln!("junc-gui: {e}");
                        None
                    });
                    let _ = slint::invoke_from_event_loop(move || {
                        crate::app::service_current(enabled);
                    });
                });
            true
        }
        Command::Open(url) => {
            if std::process::Command::new("xdg-open")
                .arg(url)
                .spawn()
                .is_err()
            {
                eprintln!("junc-gui: xdg-open is not available to open {url}");
            }
            true
        }
        Command::Doctor => {
            let _ = std::thread::Builder::new()
                .name("junc-doctor".into())
                .spawn(|| {
                    let rows = crate::checks::run_all().unwrap_or_else(|e| {
                        eprintln!("junc-gui: {e}");
                        Vec::new()
                    });
                    let _ = slint::invoke_from_event_loop(move || {
                        crate::app::findings_current(rows);
                    });
                });
            true
        }
        Command::BugReport => {
            let _ = std::thread::Builder::new()
                .name("junc-report".into())
                .spawn(|| {
                    let text = crate::checks::bug_report().unwrap_or_else(|e| e);
                    let _ = slint::invoke_from_event_loop(move || {
                        crate::app::report_current(text);
                    });
                });
            true
        }
        Command::Save { path, text } => {
            let result = std::fs::write(path, text)
                .map(|()| path.clone())
                .map_err(|e| format!("{path}: {e}"));
            let _ = slint::invoke_from_event_loop(move || {
                crate::app::exported_current(result);
            });
            true
        }
        Command::Import(items) => {
            let items = items.clone();
            let _ = std::thread::Builder::new()
                .name("junc-import".into())
                .spawn(move || {
                    if let Err(e) = crate::checks::import(&items) {
                        eprintln!("junc-gui: {e}");
                    }
                });
            true
        }
        Command::OpenLogs => {
            // The desktop's terminal (xdg-terminal-exec, as Omarchy's
            // own menus use); it is not waited for.
            let opened = std::process::Command::new("xdg-terminal-exec")
                .args(["journalctl", "--user", "-u", "juncd", "-e"])
                .spawn()
                .is_ok();
            if !opened {
                eprintln!("junc-gui: xdg-terminal-exec is not available to show juncd's journal");
            }
            true
        }
        _ => false,
    }
}

async fn junction<'a>(
    conn: &'a zbus::Connection,
    path: &'a str,
) -> zbus::Result<JunctionProxy<'a>> {
    JunctionProxy::builder(conn)
        .path(path)
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
}

async fn run(conn: &zbus::Connection, command: &Command) -> Result<(), String> {
    let text = |e: zbus::Error| error_body(&e).message;
    match command {
        Command::Enabled { path, on } => {
            junction(conn, path)
                .await
                .map_err(text)?
                .set_enabled(*on)
                .await
                .map_err(text)?;
        }
        Command::Volume { path, percent } => {
            junction(conn, path)
                .await
                .map_err(text)?
                .set_volume(u32::from(*percent))
                .await
                .map_err(text)?;
        }
        Command::Delete { path } => {
            junction(conn, path)
                .await
                .map_err(text)?
                .delete(true)
                .await
                .map_err(text)?;
        }
        Command::ResolveLink {
            junction,
            reference,
            action,
        } => {
            DaemonProxy::builder(conn)
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build()
                .await
                .map_err(text)?
                .resolve_link(junction, reference, action)
                .await
                .map_err(text)?;
        }
        Command::SetDefault { path, role } => {
            junction(conn, path)
                .await
                .map_err(text)?
                .set_default(role)
                .await
                .map_err(text)?;
        }
        Command::Rename { path, name } => {
            junction(conn, path)
                .await
                .map_err(text)?
                .rename(name)
                .await
                .map_err(text)?;
        }
        Command::Create { name } => {
            DaemonProxy::builder(conn)
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build()
                .await
                .map_err(text)?
                .create_junction(name)
                .await
                .map_err(text)?;
        }
        Command::Check
        | Command::Copy(_)
        | Command::OpenLogs
        | Command::Service(_)
        | Command::Open(_)
        | Command::Import(_)
        | Command::Doctor
        | Command::BugReport
        | Command::Save { .. } => {}
        Command::ExportPreset { junction: id, path } => {
            let daemon = DaemonProxy::builder(conn)
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build()
                .await
                .map_err(text)?;
            let (current, _) = daemon.get_config().await.map_err(text)?;
            let result = export(&current, id, path);
            let _ = slint::invoke_from_event_loop(move || {
                crate::app::exported_current(result);
            });
        }
        Command::ImportScan => {
            let found = DaemonProxy::builder(conn)
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build()
                .await
                .map_err(text)?
                .scan_importable()
                .await
                .map_err(text)?;
            let found: Vec<junc_core::import::Importable> =
                serde_json::from_str(&found).map_err(|e| e.to_string())?;
            let _ = slint::invoke_from_event_loop(move || {
                crate::app::importables_current(found);
            });
        }
        Command::Edit { junction: id, edit } => {
            let daemon = DaemonProxy::builder(conn)
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build()
                .await
                .map_err(text)?;
            // Someone else may change the config between reading and
            // writing it: read again and retry, as the CLI does.
            for _ in 0..3 {
                let (current, revision) = daemon.get_config().await.map_err(text)?;
                let mut store = Store::open(&current, "junctions.toml")
                    .map_err(|d| format!("{} diagnostics", d.len()))?;
                let mut config = store.config().clone();
                if let Err(e) = edits::try_apply(&mut config, id, edit) {
                    return Err(format!("{id} changed meanwhile: {e}"));
                }
                let (next, _) = store
                    .update(None, config)
                    .map_err(|d| format!("{} diagnostics", d.len()))?;
                match daemon.apply(&next, revision).await {
                    Ok(_) => return Ok(()),
                    Err(e) if error_body(&e).code == CONFLICT => {}
                    Err(e) => return Err(text(e)),
                }
            }
            return Err("the config kept changing".to_owned());
        }
        Command::JackPorts(on) => {
            let daemon = DaemonProxy::builder(conn)
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build()
                .await
                .map_err(text)?;
            for _ in 0..3 {
                let (current, revision) = daemon.get_config().await.map_err(text)?;
                let mut store = Store::open(&current, "junctions.toml")
                    .map_err(|d| format!("{} diagnostics", d.len()))?;
                let mut config = store.config().clone();
                config.jack_ports = *on;
                let (next, _) = store
                    .update(None, config)
                    .map_err(|d| format!("{} diagnostics", d.len()))?;
                match daemon.apply(&next, revision).await {
                    Ok(_) => return Ok(()),
                    Err(e) if error_body(&e).code == CONFLICT => {}
                    Err(e) => return Err(text(e)),
                }
            }
            return Err("the config kept changing".to_owned());
        }
    }
    Ok(())
}

/// Writes Junction `id` of config text `config` as a preset at `path`;
/// returns the path written, or why not.
pub fn export(config: &str, id: &str, path: &str) -> Result<String, String> {
    let store =
        Store::open(config, "junctions.toml").map_err(|d| format!("{} diagnostics", d.len()))?;
    let j = store
        .config()
        .junction
        .iter()
        .find(|j| j.id == id)
        .ok_or_else(|| format!("no Junction {id}"))?;
    let text = junc_core::preset::Preset::from_junction(j).to_toml();
    let file = std::path::Path::new(path);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(file, text).map_err(|e| format!("{path}: {e}"))?;
    Ok(path.to_owned())
}
