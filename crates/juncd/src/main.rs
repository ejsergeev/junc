// SPDX-License-Identifier: GPL-3.0-or-later

//! JUNC daemon: keeps Junctions alive as PipeWire nodes and links.
//!
//! The daemon reconciles the PipeWire graph with `junctions.toml` on every
//! graph snapshot and every config change. Hand edits are picked up live
//! (inotify on the config directory); an invalid edit is reported with file,
//! line and column and the last good config stays in use. Two threads block
//! on file descriptors (PipeWire, inotify) and the main thread on a channel,
//! so an idle daemon costs no wakeups. Logs go to stderr (the journal under
//! systemd), one line per event, English only.
//!
//! State that is not user intent lives in `$XDG_STATE_HOME/junc/`:
//! `state.toml` (saved default devices) and `last-good.toml`.
//!
//! The D-Bus API (docs/dbus.md) is served on the session bus; its calls
//! arrive here as [`Msg::Request`] and run on the main thread like any other
//! event. Owning the bus name also keeps a second daemon from starting.

#![forbid(unsafe_code)]

mod daemon;
mod dbus;
mod notify;
mod upgrade;
mod watch;

use daemon::{Daemon, Paths, load_state, shared_of, write_atomic};
use dbus::{Req, Responder, Server};
use junc_core::store::Store;
use junc_pw::{Event, PwBackend};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

fn usage() -> ExitCode {
    eprintln!(
        "usage: juncd [--config FILE] [--state-dir DIR] [--no-dbus] [--teardown] [--version]"
    );
    ExitCode::from(2)
}

pub(crate) fn log(msg: &str) {
    eprintln!("juncd: {msg}");
}

/// What wakes the main loop.
enum Msg {
    Backend(Event),
    ConfigFile,
    Request(Req, Responder),
    /// The executable on disk was replaced by an upgrade (F20).
    Upgraded,
}

/// How long `--teardown` waits for every JUNC object to go.
const TEARDOWN_LIMIT: Duration = Duration::from_secs(10);

/// `--teardown` ran out of time: success only if PipeWire is not there.
fn teardown_timed_out(d: &Daemon) -> ExitCode {
    match d.junc_objects() {
        None => {
            log("teardown: PipeWire is not running; nothing to remove");
            ExitCode::SUCCESS
        }
        Some(n) => {
            log(&format!(
                "teardown: JUNC objects still there after {} s: {n}",
                TEARDOWN_LIMIT.as_secs()
            ));
            ExitCode::FAILURE
        }
    }
}

fn xdg(var: &str, fallback: &str, rest: &str) -> Option<PathBuf> {
    let base = std::env::var_os(var)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback)))?;
    Some(base.join(rest))
}

/// Opens the store from the config file, falling back to the last good
/// config when the file is invalid. Never reconciles against nothing: an
/// empty plan would remove every Junction.
fn open_store(config: &Path, last_good: &Path) -> Result<Store, ExitCode> {
    let name = config.display().to_string();
    let text = match std::fs::read_to_string(config) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            log(&format!("no config at {name}; starting with no Junctions"));
            return Ok(Store::empty(&name));
        }
        Err(e) => {
            log(&format!("cannot read {name}: {e}"));
            return Err(ExitCode::from(3));
        }
    };
    match Store::open(&text, &name) {
        Ok(s) => Ok(s),
        Err(diags) => {
            diags
                .iter()
                .for_each(|d| log(&format!("config error: {d}")));
            let good = std::fs::read_to_string(last_good)
                .ok()
                .and_then(|t| Store::open(&t, &name).ok());
            match good {
                Some(mut s) => {
                    log(&format!(
                        "using the last good config from {}",
                        last_good.display()
                    ));
                    s.reload(&text); // remembers the error for status and notices
                    Ok(s)
                }
                None => {
                    log("no last good config to fall back to; fix the file and start again");
                    Err(ExitCode::from(3))
                }
            }
        }
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (mut config_path, mut state_dir, mut use_dbus) = (None, None, true);
    let mut teardown = false;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--version" => {
                println!("juncd {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--config" => match args.next() {
                Some(p) => config_path = Some(PathBuf::from(p)),
                None => return usage(),
            },
            "--state-dir" => match args.next() {
                Some(p) => state_dir = Some(PathBuf::from(p)),
                None => return usage(),
            },
            "--no-dbus" => use_dbus = false,
            "--teardown" => teardown = true,
            _ => return usage(),
        }
    }
    let Some(config_path) =
        config_path.or_else(|| xdg("XDG_CONFIG_HOME", ".config", "junc/junctions.toml"))
    else {
        log("no HOME or XDG_CONFIG_HOME; pass --config");
        return ExitCode::from(2);
    };
    let state_dir = state_dir.or_else(|| xdg("XDG_STATE_HOME", ".local/state", "junc"));
    let state_path = state_dir.as_ref().map(|d| d.join("state.toml"));
    let last_good = state_dir.as_ref().map_or_else(
        || PathBuf::from("/nonexistent"),
        |d| d.join("last-good.toml"),
    );

    if std::env::var_os("JUNC_REEXEC").is_some() {
        log("re-executed after an upgrade; adopting the running Junctions");
    }
    // Teardown (F20, uninstall): an empty config removes every JUNC object
    // and gives the system defaults back; nothing is written to the config.
    if teardown {
        use_dbus = false;
    }
    // An Input on an app picked from the launcher before it played finds
    // its stream by any name of the app's launcher entry.
    if !teardown {
        junc_core::launcher::use_system();
    }
    let store = if teardown {
        Store::empty(&config_path.display().to_string())
    } else {
        match open_store(&config_path, &last_good) {
            Ok(s) => s,
            Err(code) => return code,
        }
    };
    if !teardown
        && store.error().is_none()
        && let Err(e) = write_atomic(&last_good, store.good_text(), false)
    {
        log(&format!("cannot save {}: {e}", last_good.display()));
    }
    log(&format!(
        "{} Junction(s) from {}",
        store.config().junction.len(),
        config_path.display()
    ));
    let state = state_path.as_deref().map(load_state).unwrap_or_default();

    let (tx, rx) = mpsc::channel();
    // The bus name first: a second daemon stops here, before it touches
    // the graph.
    let server = if use_dbus {
        let tx = tx.clone();
        let dispatch: dbus::Dispatch = Arc::new(move |req, reply| {
            // If the main loop is gone, dropping `reply` fails the call.
            let _ = tx.send(Msg::Request(req, reply));
        });
        let initial = shared_of("starting", &store, &[], None);
        match Server::start(dispatch, initial) {
            Ok(s) => Some(s),
            Err(e) => {
                log(&format!(
                    "cannot serve {} on the session bus: {e}",
                    junc_ipc::BUS_NAME
                ));
                return ExitCode::from(4);
            }
        }
    } else {
        None
    };
    let backend = {
        let tx = tx.clone();
        match PwBackend::spawn(move |e| {
            let _ = tx.send(Msg::Backend(e));
        }) {
            Ok(b) => b,
            Err(e) => {
                log(&format!("cannot start the PipeWire thread: {e}"));
                return ExitCode::FAILURE;
            }
        }
    };
    let exe = std::env::current_exe().ok();
    if !teardown {
        if let Some(exe) = &exe {
            let tx = tx.clone();
            if let Err(e) = upgrade::spawn(exe, move || {
                let _ = tx.send(Msg::Upgraded);
            }) {
                log(&format!(
                    "cannot watch {}: {e}; restart juncd after upgrades",
                    exe.display()
                ));
            }
        }
        let tx = tx.clone();
        if let Err(e) = watch::spawn(&config_path, move || {
            let _ = tx.send(Msg::ConfigFile);
        }) {
            log(&format!(
                "cannot watch {}: {e}; hand edits need a restart",
                config_path.display()
            ));
        }
    }
    drop(tx);

    let paths = Paths {
        config: config_path,
        last_good,
        state: state_path,
    };
    let mut d = Daemon::new(store, state, paths, server);
    d.ready();
    // One deadline instead of a sleeping thread per timer: the loop blocks
    // on the channel, up to the daemon's next wake-up or teardown's limit.
    let give_up = teardown.then(|| Instant::now() + TEARDOWN_LIMIT);
    loop {
        // Deadlines first, whatever arrived: a steady stream of events must
        // neither hold off a wake-up nor keep --teardown running forever.
        let now = Instant::now();
        if give_up.is_some_and(|t| now >= t) {
            return teardown_timed_out(&d);
        }
        if d.wake_at().is_some_and(|t| now >= t) {
            d.wake(&backend);
            continue;
        }
        let deadline = [d.wake_at(), give_up].into_iter().flatten().min();
        let msg = match deadline {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => rx.recv_timeout(at.saturating_duration_since(now)),
        };
        let msg = match msg {
            Ok(m) => m,
            Err(RecvTimeoutError::Disconnected) => return ExitCode::SUCCESS,
            Err(RecvTimeoutError::Timeout) => continue,
        };
        match msg {
            Msg::Request(req, reply) => reply.send(d.handle(req, &backend)),
            Msg::ConfigFile => d.config_file_changed(&backend),
            Msg::Backend(Event::Connected) => d.connected(),
            Msg::Backend(Event::Disconnected) => d.disconnected(),
            Msg::Backend(Event::ActionFailed { action, error }) => {
                log(&format!("action failed: {action}: {error}"));
            }
            Msg::Backend(Event::Graph(g)) => {
                d.on_graph(*g, &backend);
                if teardown && d.torn_down() {
                    log("teardown: no JUNC objects left");
                    return ExitCode::SUCCESS;
                }
            }
            Msg::Upgraded => {
                let Some(exe) = &exe else { continue };
                log("the juncd executable was upgraded; re-executing, audio keeps running");
                d.save();
                use std::os::unix::process::CommandExt;
                let e = std::process::Command::new(exe)
                    .args(std::env::args_os().skip(1))
                    .env("JUNC_REEXEC", "1")
                    .exec();
                log(&format!(
                    "cannot re-execute {}: {e}; keeping the old daemon",
                    exe.display()
                ));
            }
        }
    }
}
