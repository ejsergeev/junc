// SPDX-License-Identifier: GPL-3.0-or-later

//! The daemon's state and what it does with each event: reconcile the
//! graph, answer D-Bus requests, follow the config file. Free of PipeWire
//! and of threads: [`Routing`] is the graph it drives and the main loop
//! calls [`Daemon::wake`] at [`Daemon::wake_at`], so the whole of it runs
//! in tests against `junc_core::backend::MockBackend`.

use crate::dbus::{Edit, Reply, Req, Resp, Server, Shared};
use crate::{log, notify};
use junc_core::backend::{Action, DefaultKind};
use junc_core::config;
use junc_core::defaults::DefaultsState;
use junc_core::diag::{Diagnostic, codes};
use junc_core::graph::Graph;
use junc_core::model::{Config, DefaultRole};
use junc_core::plan::{EntityStatus, Plan};
use junc_core::reconcile::{Notice, Reconciler, Resolution};
use junc_core::store::{Reload, Store};
use junc_ipc::view::JunctionView;
use junc_ipc::{ErrorBody, codes as ipc_codes, view};
use serde_json::json;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What the daemon asks of the audio graph: PipeWire in juncd, the mock
/// backend in tests.
pub(crate) trait Routing {
    /// Carries out the actions, in order; what they make shows in a later
    /// graph snapshot.
    fn apply(&self, actions: Vec<Action>);
    /// Asks for a fresh snapshot even if nothing changed.
    fn refresh(&self);
}

impl Routing for junc_pw::PwBackend {
    fn apply(&self, actions: Vec<Action>) {
        Self::apply(self, actions);
    }

    fn refresh(&self) {
        Self::refresh(self);
    }
}

/// How long after the routing is in place juncd makes the Junctions' JACK
/// ports: pipewire-pulse loading ten modules at once slowed the restore it
/// followed (CI bench, 2026-12-13), and a DAW is restarted for them anyway.
const JACK_DELAY: Duration = Duration::from_millis(250);

/// How long a node whose links JUNC removed first stays before juncd
/// destroys it: WirePlumber must have seen the links go, or it pauses the
/// apps that played through the node (`junc_core::plan::drains`). It
/// updates its view of the links one round trip after they go.
const DRAIN_DELAY: Duration = Duration::from_millis(200);

/// Daemon state that is not user intent.
#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct State {
    #[serde(default)]
    defaults: DefaultsState,
    /// The last channel count seen for each Input, by "junction/input":
    /// a device away (AirPods in their case) keeps its width on screen.
    #[serde(default)]
    widths: std::collections::BTreeMap<String, u8>,
}

fn width_key(junction: &str, input: &str) -> String {
    format!("{junction}/{input}")
}

/// Gives each Input whose source is away the width it last had, so
/// `Describe` and each Junction's `View` show the same channels.
fn fill_widths(widths: &std::collections::BTreeMap<String, u8>, junctions: &mut [JunctionView]) {
    for j in junctions {
        for i in &mut j.inputs {
            if i.channels == 0
                && let Some(&n) = widths.get(&width_key(&j.id, &i.id))
            {
                i.channels = n;
            }
        }
    }
}

/// Where a write to `path` lands: the file a symlink points to, followed
/// even when it is not there yet (a config kept in a dotfiles repository),
/// else `path` itself.
fn write_target(path: &Path) -> PathBuf {
    let mut p = path.to_path_buf();
    // A loop of links ends here instead of running forever.
    for _ in 0..40 {
        let Ok(to) = std::fs::read_link(&p) else {
            break;
        };
        p = match p.parent() {
            Some(dir) if to.is_relative() => dir.join(to),
            _ => to,
        };
    }
    p
}

/// Writes to a temporary file and renames it over `path`, so a crash
/// leaves either the old text or the new, never half a file. `durable`
/// also flushes it to disk first, for what a power cut must not empty
/// (the user's config); state that is rebuilt anyway skips the cost on
/// the daemon's one thread.
pub(crate) fn write_atomic(path: &Path, text: &str, durable: bool) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    // Written where a symlink points, or the rename would put a plain
    // file in place of the link.
    let path = &write_target(path);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
    if let Some(dir) = dir {
        std::fs::create_dir_all(dir)?;
    }
    // The file keeps its mode from the first byte (a config the user made
    // private is never readable by others, not even as the temporary).
    let mode = std::fs::metadata(path)
        .ok()
        .map(|m| m.permissions().mode() & 0o7777);
    let write = || -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        if let Some(m) = mode {
            options.mode(m);
        }
        let mut file = options.open(&tmp)?;
        if let Some(m) = mode {
            // A temporary left by an earlier failure kept its own mode.
            file.set_permissions(std::fs::Permissions::from_mode(m))?;
        }
        file.write_all(text.as_bytes())?;
        if durable {
            file.sync_all()?;
        }
        std::fs::rename(&tmp, path)
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // The rename itself is durable once the directory is: best effort, as
    // the new text is in place either way.
    if durable
        && let Some(d) = dir.and_then(|d| std::fs::File::open(d).ok())
        && let Err(e) = d.sync_all()
    {
        log(&format!("cannot flush {}: {e}", path.display()));
    }
    Ok(())
}

pub(crate) fn load_state(path: &Path) -> State {
    match std::fs::read_to_string(path) {
        Ok(t) => toml::from_str(&t).unwrap_or_else(|e| {
            log(&format!(
                "ignoring unreadable state {}: {e}",
                path.display()
            ));
            State::default()
        }),
        Err(_) => State::default(),
    }
}

pub(crate) fn save_state(path: &Path, state: &State) {
    match toml::to_string_pretty(state) {
        Ok(t) => {
            if let Err(e) = write_atomic(path, &t, false) {
                log(&format!("cannot save {}: {e}", path.display()));
            }
        }
        Err(e) => log(&format!("cannot serialize state: {e}")),
    }
}

fn kind_name(k: DefaultKind) -> &'static str {
    match k {
        DefaultKind::Source => "input",
        DefaultKind::Sink => "output",
    }
}

/// Kind and JSON body of a notice, as sent in the `Notice` signal.
fn notice_json(n: &Notice) -> (&'static str, serde_json::Value) {
    match n {
        Notice::LinkOverridden {
            junction,
            reference,
        } => (
            "link_overridden",
            json!({ "junction": junction, "ref": reference }),
        ),
        Notice::DefaultRestored { kind, to } => (
            "default_restored",
            json!({ "kind": kind_name(*kind), "to": to }),
        ),
        Notice::DefaultTakenOver { kind, junction } => (
            "default_taken_over",
            json!({ "kind": kind_name(*kind), "junction": junction }),
        ),
        Notice::ProfileChanged {
            junction,
            input,
            profile,
        } => (
            "profile_changed",
            json!({ "junction": junction, "input": input, "profile": profile }),
        ),
    }
}

fn log_notice(n: &Notice) {
    match n {
        Notice::LinkOverridden {
            junction,
            reference,
        } => {
            log(&format!(
                "notice link_overridden junction={junction} ref={reference}"
            ));
        }
        Notice::DefaultRestored { kind, to } => log(&format!(
            "notice default_restored key={} to={}",
            kind.metadata_key(),
            to.as_deref().unwrap_or("(WirePlumber's choice)")
        )),
        Notice::DefaultTakenOver { kind, junction } => log(&format!(
            "notice default_taken_over key={} junction={junction}",
            kind.metadata_key()
        )),
        Notice::ProfileChanged {
            junction,
            input,
            profile,
        } => log(&format!(
            "notice profile_changed junction={junction} input={input} profile={}",
            profile.as_deref().unwrap_or("(card off, config kept)")
        )),
    }
}

pub(crate) struct Daemon {
    store: Store,
    reconciler: Reconciler,
    state: State,
    state_path: Option<PathBuf>,
    config_path: PathBuf,
    last_good: PathBuf,
    graph: Option<Graph>,
    /// Status of every config entry from the last plan.
    statuses: Vec<EntityStatus>,
    /// What `Describe` last showed of the graph itself (devices, the
    /// candidates for Inputs and Listen outputs, the defaults), as JSON.
    shown: String,
    /// `starting`, `connected` or `waiting_for_pipewire`.
    phase: &'static str,
    server: Option<Server>,
    notifier: notify::Notifier,
    started: Instant,
    converged: bool,
    /// When the pending JACK ports may be made ([`JACK_DELAY`] after the
    /// routing converged); `None` with none pending.
    jack_due: Option<Instant>,
    /// "JACK ports in place" was logged for this convergence.
    jack_logged: bool,
    /// When a plan last had nodes draining ([`DRAIN_DELAY`]).
    drained: Option<Instant>,
    /// When the main loop is to call [`Daemon::wake`]: for the JACK ports
    /// or the node changes held while nodes drain. One wake-up at a time:
    /// each plans against the last snapshot, so a second one before the
    /// graph shows the first's changes would make the same nodes again.
    wake_at: Option<Instant>,
}

/// Where the daemon keeps its files.
#[derive(Debug, Clone)]
pub(crate) struct Paths {
    /// `junctions.toml`.
    pub config: PathBuf,
    /// The last config that loaded, to start from when the file does not.
    pub last_good: PathBuf,
    /// `state.toml`; `None` keeps the state in memory only.
    pub state: Option<PathBuf>,
}

/// Any node or link JUNC made, meters included.
fn has_junc_objects(g: &Graph) -> bool {
    g.nodes.values().any(|n| n.is_junc()) || g.links.values().any(|l| l.is_junc())
}

fn json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn not_found(what: String) -> ErrorBody {
    ErrorBody::new(
        ipc_codes::NOT_FOUND,
        what,
        Some("List what exists with `junc describe`."),
    )
}

fn diags(d: &[Diagnostic]) -> ErrorBody {
    ErrorBody::from_diagnostics(d)
}

/// The plan from `old` to `new` as JSON (`junc_ipc::plan::PlanView`).
fn plan_json(old: &Config, new: &Config, p: &Plan, graph: Option<&Graph>) -> String {
    json(&junc_ipc::plan::view(old, new, p, graph))
}

/// What D-Bus clients see: properties and Junction views.
pub(crate) fn shared_of(
    phase: &str,
    store: &Store,
    statuses: &[EntityStatus],
    graph: Option<&Graph>,
) -> Shared {
    Shared {
        state: phase.to_owned(),
        revision: store.revision(),
        config_error: store.error().map_or_else(String::new, |d| {
            json(&d.iter().map(view::Diag::from).collect::<Vec<_>>())
        }),
        junctions: store
            .config()
            .junction
            .iter()
            .map(|j| view::junction(j, statuses, graph))
            .collect(),
        capture_apps: view::capture_apps(statuses, graph),
    }
}

/// The part of `Describe` that comes from the graph alone, with the apps
/// recording from each of JUNC's nodes: an app that starts recording from a
/// Junction moves no status, yet the feedback warning (V13) must show.
fn graph_shown(graph: &Graph) -> String {
    let recording: Vec<(&str, &str)> = graph
        .nodes
        .values()
        .filter(|n| n.is_junc())
        .flat_map(|j| {
            graph
                .recorders(&[j.id])
                .into_iter()
                .map(move |r| (j.name(), r.name()))
        })
        .collect();
    json(&(
        view::devices(graph),
        view::candidates(graph),
        &graph.defaults.source,
        &graph.defaults.sink,
        recording,
    ))
}

impl Daemon {
    /// A daemon over `store`, not yet connected to PipeWire. `server` is
    /// `None` without D-Bus (`--no-dbus`, `--teardown`, tests).
    pub(crate) fn new(store: Store, state: State, paths: Paths, server: Option<Server>) -> Self {
        Self {
            reconciler: Reconciler::with_defaults(state.defaults.clone()),
            store,
            state,
            state_path: paths.state,
            config_path: paths.config,
            last_good: paths.last_good,
            graph: None,
            statuses: Vec::new(),
            shown: String::new(),
            phase: "starting",
            server,
            notifier: notify::Notifier::from_env(),
            started: Instant::now(),
            converged: false,
            jack_due: None,
            jack_logged: false,
            drained: None,
            wake_at: None,
        }
    }

    /// Ready once D-Bus is served and the config is loaded: callers can
    /// talk to the daemon; PipeWire may come later.
    pub(crate) fn ready(&mut self) {
        self.publish();
        self.notifier.ready(&format!(
            "{} Junction(s), waiting for PipeWire",
            self.store.config().junction.len()
        ));
    }

    /// PipeWire answered: the rebuild is timed from here, not from the
    /// daemon's start.
    pub(crate) fn connected(&mut self) {
        log("connected to PipeWire");
        self.started = Instant::now();
    }

    /// PipeWire went away. Objects die with it; only the saved defaults
    /// carry over.
    pub(crate) fn disconnected(&mut self) {
        log("lost PipeWire; waiting for it to come back");
        self.reconciler = Reconciler::with_defaults(self.reconciler.defaults().clone());
        self.graph = None;
        self.statuses.clear();
        self.shown.clear();
        self.phase = "waiting_for_pipewire";
        self.converged = false;
        // Every wait belonged to the server that went: a new one starts
        // with none.
        self.wake_at = None;
        self.drained = None;
        self.jack_due = None;
        self.jack_logged = false;
        self.notifier.status("waiting for PipeWire");
        self.publish();
        self.signal(Server::graph_changed);
    }

    /// A new snapshot of the graph: reconcile against it.
    pub(crate) fn on_graph(&mut self, graph: Graph, backend: &impl Routing) {
        self.graph = Some(graph);
        self.phase = "connected";
        self.reconcile(backend);
    }

    /// The routing is in place and no JUNC object is left: what
    /// `--teardown` waits for.
    pub(crate) fn torn_down(&self) -> bool {
        self.converged && self.graph.as_ref().is_some_and(|g| !has_junc_objects(g))
    }

    /// JUNC objects still in the graph, for `--teardown` running out of
    /// time; `None` without PipeWire.
    pub(crate) fn junc_objects(&self) -> Option<usize> {
        self.graph.as_ref().map(|g| {
            g.nodes.values().filter(|n| n.is_junc()).count()
                + g.links.values().filter(|l| l.is_junc()).count()
        })
    }

    /// Saves the state before the daemon is replaced (upgrade, F20).
    pub(crate) fn save(&self) {
        if let Some(p) = &self.state_path {
            save_state(p, &self.state);
        }
    }

    /// Reconciles and publishes; returns the plan that ran, if any.
    pub(crate) fn reconcile(&mut self, backend: &impl Routing) -> Option<Plan> {
        let graph = self.graph.as_ref()?;
        // This plan is the wake-up any earlier one asked for; it asks again
        // below if it still holds something back.
        self.wake_at = None;
        let mut step = self.reconciler.on_graph(self.store.config(), graph);
        let shown = graph_shown(graph);
        for n in &step.notices {
            log_notice(n);
            let (kind, body) = notice_json(n);
            self.signal(|s| s.notice(kind, &body));
        }
        if self.reconciler.defaults() != &self.state.defaults {
            self.state.defaults = self.reconciler.defaults().clone();
            if let Some(p) = &self.state_path {
                save_state(p, &self.state);
            }
        }
        if step.refresh {
            backend.refresh();
        }
        self.hold_drained(&step.plan, &mut step.actions);
        let new_config = step.config.take();
        let status_changed = step.plan.status != self.statuses;
        self.statuses.clone_from(&step.plan.status);
        if self.remember_widths()
            && let Some(p) = &self.state_path
        {
            save_state(p, &self.state);
        }
        // Clients re-read Describe on GraphChanged: a device or an app that
        // comes or goes changes what they offer even when no Junction's
        // status moves (with no Junctions at all, nothing else would tell
        // them that PipeWire's devices are there).
        let shown_changed = shown != self.shown;
        self.shown = shown;
        self.publish();
        if status_changed || shown_changed {
            self.signal(Server::graph_changed);
        }
        // JACK ports are not routing: "graph complete" (restore time) is
        // the routing, and the ports follow it after JACK_DELAY. Without
        // pipewire-pulse they never come; the session says so once.
        let jack_only = !step.actions.is_empty()
            && step
                .actions
                .iter()
                .all(|a| matches!(a, Action::CreateJackPort(_)));
        if step.actions.is_empty() || jack_only {
            if !self.converged {
                self.converged = true;
                self.jack_due = None;
                self.jack_logged = false;
                log(&format!(
                    "graph complete after {} ms",
                    self.started.elapsed().as_millis()
                ));
                self.notifier.status(&format!(
                    "{} Junction(s) routed",
                    self.store.config().junction.len()
                ));
            }
            if jack_only {
                match self.jack_due {
                    Some(due) if Instant::now() >= due => {
                        backend.apply(std::mem::take(&mut step.actions));
                    }
                    Some(due) => self.wake_by(due),
                    None => {
                        let due = Instant::now() + JACK_DELAY;
                        self.jack_due = Some(due);
                        self.wake_by(due);
                    }
                }
            } else if self.jack_due.is_some() && !self.jack_logged {
                self.jack_logged = true;
                log(&format!(
                    "JACK ports in place after {} ms",
                    self.started.elapsed().as_millis()
                ));
            }
        } else {
            log(&format!("applying {} action(s)", step.actions.len()));
            for a in &step.actions {
                if matches!(
                    a,
                    Action::SetDefault { .. }
                        | Action::SetVolume { .. }
                        | Action::SetDeviceProfile { .. }
                ) {
                    log(&a.to_string());
                }
            }
            backend.apply(std::mem::take(&mut step.actions));
        }
        if let Some(config) = new_config {
            // The user picked another device profile elsewhere (F15): saved
            // without planning this snapshot again (its actions went out
            // above; a second plan would send them twice and confirm links
            // still on their way out as overridden). The next snapshot
            // routes the new config.
            if let Err(e) = self.save_only(&config, backend) {
                log(&format!("cannot save the profile the user picked: {e:?}"));
                // Not saved: the next snapshot sees the pick again and
                // tries again, instead of the config never learning it.
                self.reconciler.profiles_unsaved();
            }
        }
        Some(step.plan)
    }

    /// Holds back destroying (and making) nodes until [`DRAIN_DELAY`] after
    /// the last plan that unlinked nodes first, and wakes the loop then.
    fn hold_drained(&mut self, plan: &Plan, actions: &mut Vec<Action>) {
        if !plan.draining.is_empty() {
            self.drained = Some(Instant::now());
        }
        let Some(at) = self.drained else {
            return;
        };
        let left = DRAIN_DELAY.saturating_sub(at.elapsed());
        if left.is_zero() {
            self.drained = None;
            return;
        }
        // Creates wait too: a node renewed under its own name is destroyed
        // and made again in one plan, and making it alone put a second node
        // of that name next to the first, every round, as fast as PipeWire
        // answered (62 Junction sinks in 30 ms; owner, 2026-12-13).
        let before = actions.len();
        actions.retain(|a| !matches!(a, Action::DestroyNode { .. } | Action::CreateNode(_)));
        // Draining itself needs no wake-up: its links going is a graph
        // change, which plans again.
        if actions.len() != before {
            self.wake_by(Instant::now() + left);
        }
    }

    /// Asks the main loop for a [`Daemon::wake`] at `at` at the latest.
    fn wake_by(&mut self, at: Instant) {
        self.wake_at = Some(self.wake_at.map_or(at, |w| w.min(at)));
    }

    /// When the main loop is to call [`Daemon::wake`], if at all.
    pub(crate) fn wake_at(&self) -> Option<Instant> {
        self.wake_at
    }

    /// The time asked for by [`Daemon::wake_at`] came: plans again, for the
    /// JACK ports or the node changes held back.
    pub(crate) fn wake(&mut self, backend: &impl Routing) {
        self.wake_at = None;
        self.reconcile(backend);
    }

    /// Runs `f` on the D-Bus server, logging failures (a client going away
    /// must never stop the daemon).
    pub(crate) fn signal(&mut self, f: impl FnOnce(&mut Server) -> zbus::Result<()>) {
        if let Some(server) = &mut self.server
            && let Err(e) = f(server)
        {
            log(&format!("D-Bus: {e}"));
        }
    }

    fn shared(&self) -> Shared {
        let mut shared = shared_of(self.phase, &self.store, &self.statuses, self.graph.as_ref());
        fill_widths(&self.state.widths, &mut shared.junctions);
        shared
    }

    pub(crate) fn publish(&mut self) {
        let shared = self.shared();
        self.signal(|s| s.publish(shared));
    }

    pub(crate) fn config_file_changed(&mut self, backend: &impl Routing) {
        let path = &self.config_path;
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // Removing the file is not an instruction to remove every
                // Junction; deleting them goes through `junc delete`.
                return log("config file removed; keeping the current Junctions");
            }
            Err(e) => return log(&format!("cannot read {}: {e}", path.display())),
        };
        match self.store.reload(&text) {
            Reload::Unchanged => {}
            Reload::Invalid(d) => {
                for x in &d {
                    log(&format!("notice config_error {x}"));
                }
                log("keeping the last good config");
                self.notifier
                    .status("the config file has errors; using the last good config");
                let body =
                    json!({ "diagnostics": d.iter().map(view::Diag::from).collect::<Vec<_>>() });
                self.signal(|s| s.notice("config_error", &body));
                self.publish();
            }
            Reload::Changed(rev) => {
                log(&format!(
                    "config revision {rev}: {} Junction(s)",
                    self.store.config().junction.len()
                ));
                self.save_last_good();
                self.converged = false;
                self.started = Instant::now();
                self.reconcile(backend);
                self.publish();
            }
        }
    }

    fn save_last_good(&self) {
        if let Err(e) = write_atomic(&self.last_good, self.store.good_text(), false) {
            log(&format!("cannot save {}: {e}", self.last_good.display()));
        }
    }

    /// After the store accepted a change: write the file, then route. If
    /// the file cannot be written the store goes back to `before`, so
    /// memory, disk and graph never disagree: the change did not happen.
    fn commit(&mut self, before: Store, backend: &impl Routing) -> Result<Option<Plan>, ErrorBody> {
        self.persist(before)?;
        self.converged = false;
        self.started = Instant::now();
        let plan = self.reconcile(backend);
        self.publish();
        Ok(plan)
    }

    /// Makes `config` the config on disk, as [`Daemon::write`] does, without
    /// planning the current snapshot again: for a change a plan itself
    /// found. Asks for a new snapshot, which routes it.
    fn save_only(&mut self, config: &Config, backend: &impl Routing) -> Result<(), ErrorBody> {
        let before = self.store.clone();
        self.store.update(None, config).map_err(|d| diags(&d))?;
        self.persist(before)?;
        self.publish();
        backend.refresh();
        Ok(())
    }

    /// Writes the store's text; on failure puts `before` back, so memory
    /// never runs ahead of the disk.
    fn persist(&mut self, before: Store) -> Result<(), ErrorBody> {
        if let Err(e) = write_atomic(&self.config_path, self.store.good_text(), true) {
            self.store = before;
            return Err(ErrorBody::new(
                ipc_codes::WRITE_FAILED,
                format!("cannot write {}: {e}", self.config_path.display()),
                Some("Check that the config directory is writable."),
            ));
        }
        log(&format!(
            "config revision {} via D-Bus: {} Junction(s)",
            self.store.revision(),
            self.store.config().junction.len()
        ));
        self.save_last_good();
        Ok(())
    }

    /// Makes `config` the config (merged into the file, comments kept), on
    /// disk and in the graph; returns the new revision.
    fn write(&mut self, config: &Config, backend: &impl Routing) -> Result<u64, ErrorBody> {
        let before = self.store.clone();
        self.store.update(None, config).map_err(|d| diags(&d))?;
        self.commit(before, backend)?;
        Ok(self.store.revision())
    }

    /// Records the width of every Input matched now and forgets Inputs
    /// that are gone; true if anything changed.
    fn remember_widths(&mut self) -> bool {
        let Some(graph) = self.graph.as_ref() else {
            return false;
        };
        let mut widths = std::collections::BTreeMap::new();
        for j in &self.store.config().junction {
            let view = view::junction(j, &self.statuses, Some(graph));
            for i in &view.inputs {
                let key = width_key(&j.id, &i.id);
                let n = match i.channels {
                    0 => self.state.widths.get(&key).copied().unwrap_or(0),
                    n => n,
                };
                if n > 0 {
                    widths.insert(key, n);
                }
            }
        }
        let changed = widths != self.state.widths;
        self.state.widths = widths;
        changed
    }

    fn describe(&self) -> String {
        let file = self.config_path.display().to_string();
        let info = view::DaemonInfo {
            state: self.phase,
            revision: self.store.revision(),
            config_file: &file,
            config_error: self.store.error(),
        };
        let mut d = view::describe(
            info,
            self.store.config(),
            &self.statuses,
            self.graph.as_ref(),
        );
        fill_widths(&self.state.widths, &mut d.junctions);
        json(&d)
    }

    pub(crate) fn handle(&mut self, req: Req, backend: &impl Routing) -> Reply {
        let file = self.config_path.display().to_string();
        match req {
            Req::Describe => Ok(Resp::Text(self.describe())),
            Req::GetConfig => Ok(Resp::Config(
                self.store.good_text().to_owned(),
                self.store.revision(),
            )),
            Req::Validate(text) => Ok(Resp::Text(json(&view::validate_text(&text, &file)))),
            Req::ScanImportable => {
                let Some(graph) = &self.graph else {
                    return Err(ErrorBody::new(
                        ipc_codes::PIPEWIRE_UNAVAILABLE,
                        "PipeWire is not running, so there is nothing to scan",
                        Some("Start PipeWire: systemctl --user start pipewire wireplumber"),
                    ));
                };
                Ok(Resp::Text(json(&junc_core::import::scan(graph))))
            }
            Req::Plan(text) => {
                let loaded = config::load(&text, &file).map_err(|d| diags(&d))?;
                let Some(graph) = &self.graph else {
                    return Err(ErrorBody::new(
                        ipc_codes::PIPEWIRE_UNAVAILABLE,
                        "PipeWire is not running, so there is no graph to plan against",
                        Some("Start PipeWire: systemctl --user start pipewire wireplumber"),
                    ));
                };
                let p = junc_core::plan::plan(&loaded.config, graph, &self.reconciler.held());
                Ok(Resp::Text(plan_json(
                    self.store.config(),
                    &loaded.config,
                    &p,
                    Some(graph),
                )))
            }
            Req::Apply { text, expected } => {
                let expected = (expected != 0).then_some(expected);
                let before = self.store.clone();
                let old = before.config().clone();
                self.store.replace(expected, &text).map_err(|d| diags(&d))?;
                let plan = self.commit(before, backend)?.unwrap_or_default();
                Ok(Resp::Applied(
                    self.store.revision(),
                    plan_json(&old, self.store.config(), &plan, self.graph.as_ref()),
                ))
            }
            Req::Create { name } => {
                let mut config = self.store.config().clone();
                let id = junc_core::edit::add_named(&mut config, &name);
                let rev = self.write(&config, backend)?;
                Ok(Resp::Created(junc_ipc::junction_path(&id), rev))
            }
            Req::ResolveLink {
                junction,
                reference,
                action,
            } => {
                let how = match action.as_str() {
                    "restore" => Resolution::Restore,
                    "leave" => Resolution::LeaveAsIs,
                    other => {
                        return Err(ErrorBody::new(
                            codes::INVALID_VALUE,
                            format!("unknown action '{other}'"),
                            Some("Use \"restore\" or \"leave\"."),
                        ));
                    }
                };
                if how == Resolution::LeaveAsIs && !self.reconciler.is_held(&junction, &reference) {
                    return Err(not_found(format!(
                        "no overridden link '{reference}' on '{junction}'"
                    )));
                }
                let config = self.store.config().clone();
                match self.reconciler.resolve(&config, &junction, &reference, how) {
                    Some(new) => self
                        .write(&new, backend)
                        .map(Resp::Revision)
                        .inspect_err(|_| {
                            // Not saved: the link is not linked again either.
                            self.reconciler.hold(&junction, &reference);
                        }),
                    // Restore, or a stream target, which is held in memory.
                    None => {
                        self.reconcile(backend);
                        Ok(Resp::Revision(self.store.revision()))
                    }
                }
            }
            Req::Edit { id, edit } => {
                let mut config = self.store.config().clone();
                let Some(pos) = config.junction.iter().position(|j| j.id == id) else {
                    return Err(not_found(format!("no Junction with id '{id}'")));
                };
                let j = &mut config.junction[pos];
                match edit {
                    Edit::Rename(name) => j.name = name,
                    Edit::Enabled(on) => j.enabled = on,
                    Edit::Volume(v) => j.volume = u16::try_from(v).unwrap_or(u16::MAX),
                    Edit::Default(role) => {
                        let role = match role.as_str() {
                            "none" => DefaultRole::None,
                            "input" => DefaultRole::Input,
                            "output" => DefaultRole::Output,
                            other => {
                                return Err(ErrorBody::new(
                                    codes::INVALID_VALUE,
                                    format!("unknown default role '{other}'"),
                                    Some("Use \"none\", \"input\" or \"output\"."),
                                ));
                            }
                        };
                        // The Junction that had the role lets it go.
                        junc_core::edit::set_default(&mut config, pos, role);
                    }
                    Edit::Delete(confirm) => {
                        if !confirm {
                            return Err(ErrorBody::new(
                                ipc_codes::NEEDS_CONFIRMATION,
                                format!("deleting '{id}' removes it and its routing"),
                                Some("Call Delete(true) to confirm."),
                            ));
                        }
                        config.junction.remove(pos);
                    }
                }
                self.write(&config, backend).map(Resp::Revision)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use junc_core::backend::{Backend, MockBackend};
    use std::cell::{Cell, RefCell};

    const ZOOM: &str = r#"schema = 1

[[junction]]
id = "zoom"
name = "Zoom Mic"

[[junction.input]]
id = "firefox"
match = { binary = "firefox" }

[[junction.listen]]
id = "hp"
target = "default"
"#;

    fn fixture_graph(name: &str) -> Graph {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/graphs")
            .join(name);
        let text = std::fs::read_to_string(p).expect("fixture");
        Graph::from_pw_dump(&text).expect("graph")
    }

    /// One Input on a USB card that wants its Pro Audio profile.
    const MIX: &str = r#"schema = 1

[[junction]]
id = "mix"
name = "Mix"

[[junction.input]]
id = "desk"
match = { device = "alsa_input.usb-JUNC_Test_18in-00.analog-stereo", profile = "pro-audio" }
"#;

    const STEREO: &str = "output:analog-stereo+input:analog-stereo";

    /// The user switches the card in Pro Audio to `profile` in another
    /// mixer.
    fn pick(f: &Fixture, profile: &str) {
        let mut b = f.pw.backend.borrow_mut();
        let card = b
            .graph_mut()
            .devices
            .values_mut()
            .find(|d| d.active_profile.as_deref() == Some("pro-audio"))
            .expect("card");
        card.active_profile = Some(profile.into());
    }

    /// The mock backend behind the daemon's [`Routing`]: what the daemon
    /// asks for happens at once, and the test hands the new graph back.
    struct Mock {
        backend: RefCell<MockBackend>,
        refreshes: Cell<usize>,
    }

    impl Mock {
        fn new() -> Self {
            Self::with(fixture_graph("apps-browser-two-streams.json"))
        }

        fn with(graph: Graph) -> Self {
            Self {
                backend: RefCell::new(MockBackend::new(graph)),
                refreshes: Cell::new(0),
            }
        }

        fn graph(&self) -> Graph {
            self.backend.borrow().graph().clone()
        }
    }

    impl Routing for Mock {
        fn apply(&self, actions: Vec<Action>) {
            let mut b = self.backend.borrow_mut();
            for a in &actions {
                b.apply(a).unwrap_or_else(|e| panic!("{a}: {e}"));
            }
        }

        fn refresh(&self) {
            self.refreshes.set(self.refreshes.get() + 1);
        }
    }

    struct Fixture {
        _dir: tempdir::Dir,
        d: Daemon,
        pw: Mock,
    }

    /// Plain temporary directories, removed on drop.
    mod tempdir {
        use std::path::{Path, PathBuf};

        pub struct Dir(PathBuf);

        impl Dir {
            pub fn new() -> Self {
                use std::sync::atomic::{AtomicU32, Ordering};
                static N: AtomicU32 = AtomicU32::new(0);
                let p = std::env::temp_dir().join(format!(
                    "juncd-test-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, Ordering::Relaxed)
                ));
                std::fs::create_dir_all(&p).expect("temp dir");
                Self(p)
            }

            pub fn path(&self) -> &Path {
                &self.0
            }
        }

        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    fn daemon(text: &str) -> Fixture {
        let dir = tempdir::Dir::new();
        let config = dir.path().join("junctions.toml");
        std::fs::write(&config, text).expect("config");
        let store = Store::open(text, &config.display().to_string()).expect("store");
        let paths = Paths {
            config,
            last_good: dir.path().join("last-good.toml"),
            state: Some(dir.path().join("state.toml")),
        };
        let d = Daemon::new(store, State::default(), paths, None);
        Fixture {
            _dir: dir,
            d,
            pw: Mock::new(),
        }
    }

    impl Fixture {
        /// Hands the daemon the graph until it has nothing left to do.
        fn settle(&mut self) {
            for _ in 0..8 {
                self.d.on_graph(self.pw.graph(), &self.pw);
                if self.d.converged {
                    return;
                }
            }
            panic!("no convergence in 8 rounds");
        }

        fn junc_nodes(&self) -> Vec<String> {
            let g = self.pw.graph();
            let mut v: Vec<_> = g
                .nodes
                .values()
                .filter(|n| n.is_junc())
                .filter_map(|n| n.props.get("node.name").map(str::to_owned))
                .collect();
            v.sort();
            v
        }

        fn apply(&mut self, text: &str) -> Reply {
            let expected = self.d.store.revision();
            self.d.handle(
                Req::Apply {
                    text: text.to_owned(),
                    expected,
                },
                &self.pw,
            )
        }
    }

    #[test]
    fn the_daemon_routes_a_config_on_the_mock_backend() {
        let mut f = daemon(ZOOM);
        f.d.ready();
        assert_eq!(f.d.phase, "starting");
        f.settle();
        assert_eq!(f.d.phase, "connected");
        assert!(!f.junc_nodes().is_empty(), "the Junction's nodes were made");
        assert!(!f.d.torn_down());
        assert_eq!(
            f.d.junc_objects(),
            Some(
                f.pw.graph().nodes.values().filter(|n| n.is_junc()).count()
                    + f.pw.graph().links.values().filter(|l| l.is_junc()).count()
            )
        );
    }

    #[test]
    fn an_empty_config_tears_everything_down() {
        let mut f = daemon(ZOOM);
        f.settle();
        let empty = "schema = 1\n";
        let Ok(Resp::Applied(rev, _)) = f.apply(empty) else {
            panic!("apply refused");
        };
        assert_eq!(rev, f.d.store.revision());
        for _ in 0..8 {
            if f.d.torn_down() {
                break;
            }
            // Destroying waits for the drained links: the daemon asks for a
            // wake-up instead of a thread that sleeps.
            if let Some(at) = f.d.wake_at() {
                std::thread::sleep(at.saturating_duration_since(Instant::now()));
                f.d.wake(&f.pw);
            }
            f.d.on_graph(f.pw.graph(), &f.pw);
        }
        assert!(f.d.torn_down(), "left: {:?}", f.junc_nodes());
        assert_eq!(f.d.junc_objects(), Some(0));
    }

    #[test]
    fn a_config_that_cannot_be_written_changes_nothing() {
        let mut f = daemon(ZOOM);
        f.settle();
        let before = (f.d.store.revision(), f.d.store.good_text().to_owned());
        let nodes = f.junc_nodes();
        // A directory where the file should be: the rename fails.
        let path = f.d.config_path.clone();
        std::fs::remove_file(&path).expect("remove");
        std::fs::create_dir(&path).expect("dir");
        // A new id: every node of the Junction would be renamed, so the
        // graph shows which config it follows.
        let renamed = ZOOM.replace("id = \"zoom\"", "id = \"meeting\"");
        assert_ne!(renamed, ZOOM);
        let Err(e) = f.apply(&renamed) else {
            panic!("the write cannot have succeeded");
        };
        assert_eq!(e.code, ipc_codes::WRITE_FAILED);
        assert_eq!(
            (f.d.store.revision(), f.d.store.good_text().to_owned()),
            before,
            "the store went back to what is on disk"
        );
        f.d.on_graph(f.pw.graph(), &f.pw);
        assert_eq!(f.junc_nodes(), nodes, "the graph follows the old config");
        // The same edit goes through once the file can be written again,
        // with the revision the client read before.
        std::fs::remove_dir(&path).expect("rmdir");
        assert!(matches!(f.apply(&renamed), Ok(Resp::Applied(..))));
        assert_eq!(std::fs::read_to_string(&path).expect("read"), renamed);
    }

    /// "Leave" answered while the config cannot be written: refused, and
    /// the link stays held instead of being linked again.
    #[test]
    fn leave_not_saved_keeps_the_link_held() {
        let mut f = daemon(ZOOM);
        f.settle();
        let reference = "listen/hp/2->2";
        let link =
            f.pw.graph()
                .links
                .values()
                .find(|l| l.props.get("junc.ref") == Some(reference))
                .map(|l| l.id)
                .expect("link");
        f.pw.backend.borrow_mut().remove_link(link);
        f.d.on_graph(f.pw.graph(), &f.pw);
        f.d.on_graph(f.pw.graph(), &f.pw);
        assert!(f.d.reconciler.is_held("zoom", reference));
        let path = f.d.config_path.clone();
        std::fs::remove_file(&path).expect("remove");
        std::fs::create_dir(&path).expect("dir");
        let Err(e) = f.d.handle(
            Req::ResolveLink {
                junction: "zoom".into(),
                reference: reference.into(),
                action: "leave".into(),
            },
            &f.pw,
        ) else {
            panic!("the write cannot have succeeded");
        };
        assert_eq!(e.code, ipc_codes::WRITE_FAILED);
        assert!(f.d.reconciler.is_held("zoom", reference), "still held");
        f.d.on_graph(f.pw.graph(), &f.pw);
        assert!(
            f.pw.graph()
                .links
                .values()
                .all(|l| l.props.get("junc.ref") != Some(reference)),
            "not linked again"
        );
    }

    /// A profile pick whose save failed is saved from a later snapshot,
    /// once the file can be written.
    #[test]
    fn a_profile_pick_not_saved_is_saved_later() {
        let mut f = daemon(MIX);
        f.pw = Mock::with(fixture_graph("usb-18in-stereo.json"));
        f.d.on_graph(f.pw.graph(), &f.pw);
        *f.pw.backend.borrow_mut().graph_mut() = fixture_graph("usb-18in-proaudio.json");
        f.settle();
        let path = f.d.config_path.clone();
        std::fs::remove_file(&path).expect("remove");
        std::fs::create_dir(&path).expect("dir");
        pick(&f, STEREO);
        f.d.on_graph(f.pw.graph(), &f.pw);
        assert!(!f.d.store.good_text().contains(STEREO), "not saved");
        std::fs::remove_dir(&path).expect("rmdir");
        f.d.on_graph(f.pw.graph(), &f.pw);
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(text.contains(STEREO), "saved later: {text}");
    }

    /// A plan made for any reason is the wake-up an earlier one asked
    /// for: a deadline left behind would plan the same snapshot again.
    #[test]
    fn a_plan_clears_a_wake_up_it_has_no_use_for() {
        let mut f = daemon(ZOOM);
        f.settle();
        let stale = Instant::now();
        f.d.wake_at = Some(stale);
        f.d.on_graph(f.pw.graph(), &f.pw);
        // What this plan holds back may ask again (JACK's delay), but for
        // a time after the plan, not the passed one.
        assert!(
            f.d.wake_at().is_none_or(|at| at > stale),
            "{:?}",
            f.d.wake_at()
        );
    }

    /// A profile the user picked elsewhere is saved to the file, and the
    /// new config is routed from the next snapshot, not by planning the
    /// one that showed the pick a second time.
    #[test]
    fn a_profile_pick_is_saved_without_planning_the_snapshot_again() {
        let mut f = daemon(MIX);
        f.pw = Mock::with(fixture_graph("usb-18in-stereo.json"));
        f.d.on_graph(f.pw.graph(), &f.pw);
        // The card comes up in Pro Audio, as JUNC asked.
        *f.pw.backend.borrow_mut().graph_mut() = fixture_graph("usb-18in-proaudio.json");
        f.settle();
        // The user picks the stereo profile in another mixer.
        let stereo = STEREO;
        pick(&f, stereo);
        let refreshes = f.pw.refreshes.get();
        f.d.on_graph(f.pw.graph(), &f.pw);
        let text = std::fs::read_to_string(&f.d.config_path).expect("read");
        assert!(text.contains(stereo), "saved: {text}");
        assert_eq!(
            f.pw.refreshes.get(),
            refreshes + 1,
            "routed from the next snapshot"
        );
    }

    #[test]
    fn a_default_role_moves_with_set_default() {
        let two = format!("{ZOOM}\n[[junction]]\nid = \"b\"\nname = \"B\"\n").replace(
            "name = \"Zoom Mic\"",
            "name = \"Zoom Mic\"\ndefault = \"input\"",
        );
        let mut f = daemon(&two);
        let r = f.d.handle(
            Req::Edit {
                id: "b".into(),
                edit: Edit::Default("input".into()),
            },
            &f.pw,
        );
        assert!(matches!(r, Ok(Resp::Revision(2))), "{r:?}");
        let roles: Vec<_> =
            f.d.store
                .config()
                .junction
                .iter()
                .map(|j| j.default)
                .collect();
        assert_eq!(roles, [DefaultRole::None, DefaultRole::Input]);
    }

    #[test]
    fn describe_and_view_show_the_same_remembered_width() {
        let mut f = daemon(ZOOM);
        f.d.state.widths.insert(width_key("zoom", "firefox"), 6);
        let shared = f.d.shared();
        let described: view::Describe = serde_json::from_str(&f.d.describe()).expect("describe");
        assert_eq!(shared.junctions[0].inputs[0].channels, 6);
        assert_eq!(described.junctions[0].inputs[0].channels, 6);
    }

    #[test]
    fn wake_ups_keep_the_earliest_time() {
        let mut f = daemon(ZOOM);
        assert_eq!(f.d.wake_at(), None);
        let now = Instant::now();
        f.d.wake_by(now + Duration::from_millis(250));
        f.d.wake_by(now + Duration::from_millis(200));
        f.d.wake_by(now + Duration::from_millis(300));
        assert_eq!(f.d.wake_at(), Some(now + Duration::from_millis(200)));
        f.d.wake(&f.pw);
        assert_eq!(f.d.wake_at(), None);
        f.d.wake_by(now);
        f.d.disconnected();
        assert_eq!(f.d.wake_at(), None, "nothing to wake for without PipeWire");
        assert_eq!(f.d.phase, "waiting_for_pipewire");
    }

    #[test]
    fn write_atomic_replaces_the_file_and_leaves_no_temporary() {
        let dir = tempdir::Dir::new();
        let p = dir.path().join("sub/junctions.toml");
        write_atomic(&p, "a", true).expect("first");
        write_atomic(&p, "b", true).expect("second");
        assert_eq!(std::fs::read_to_string(&p).expect("read"), "b");
        let names: Vec<_> = std::fs::read_dir(p.parent().expect("dir"))
            .expect("list")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert_eq!(names, ["junctions.toml"]);
    }

    #[test]
    fn write_atomic_writes_through_a_symlink_and_keeps_the_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir::Dir::new();
        let real = dir.path().join("dotfiles/junctions.toml");
        std::fs::create_dir_all(real.parent().expect("dir")).expect("mkdir");
        std::fs::write(&real, "a").expect("write");
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        let link = dir.path().join("junctions.toml");
        std::os::unix::fs::symlink(&real, &link).expect("symlink");
        write_atomic(&link, "b", true).expect("write");
        assert!(
            std::fs::symlink_metadata(&link)
                .expect("meta")
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read_to_string(&real).expect("read"), "b");
        let mode = std::fs::metadata(&real).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn write_atomic_follows_a_link_to_a_file_not_there_yet() {
        let dir = tempdir::Dir::new();
        std::fs::create_dir(dir.path().join("dotfiles")).expect("mkdir");
        let link = dir.path().join("junctions.toml");
        // Relative, as dotfile managers make them.
        std::os::unix::fs::symlink("dotfiles/junctions.toml", &link).expect("symlink");
        write_atomic(&link, "a", true).expect("write");
        assert!(
            std::fs::symlink_metadata(&link)
                .expect("meta")
                .file_type()
                .is_symlink()
        );
        let real = dir.path().join("dotfiles/junctions.toml");
        assert_eq!(std::fs::read_to_string(real).expect("read"), "a");
    }

    #[test]
    fn a_failed_write_leaves_no_temporary() {
        let dir = tempdir::Dir::new();
        // A directory where the file should be: the rename fails.
        let p = dir.path().join("junctions.toml");
        std::fs::create_dir(&p).expect("dir");
        assert!(write_atomic(&p, "a", true).is_err());
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .expect("dir")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert_eq!(names, ["junctions.toml"]);
    }
}
