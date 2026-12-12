// SPDX-License-Identifier: GPL-3.0-or-later

//! Scenarios (architecture §7.5, feature `scenarios`): a fixture in
//! `tests/fixtures/scenarios/<name>.toml` holds a config, a mocked graph
//! (`tests/fixtures/graphs/`), the theme and window size of its design
//! board. The mock IPC runs the config against the graph until it settles,
//! as juncd would, and builds the `Describe` snapshot juncd would send.

use crate::actions::{Actions, Command};
use crate::app::App;
use crate::checks;
use crate::edits;
use crate::main_view::End;
use crate::onboarding::Step;
use junc_core::backend::{Backend, MockBackend};
use junc_core::graph::{Graph, Props};
use junc_core::model::Config;
use junc_core::model::DefaultRole;
use junc_core::reconcile::Reconciler;
use junc_ipc::view::{self, DefaultsView, Describe};
use serde::Deserialize;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    #[allow(dead_code)] // documents the design board
    board: u32,
    title: String,
    /// Another scenario this one starts from (bases nest): its config,
    /// default output and so on unless given here, and its nodes before
    /// these.
    #[serde(default)]
    base: Option<String>,
    /// Junctions (`"<junction>"`) and Inputs (`"<junction>/<input>"`) to
    /// turn off.
    #[serde(default)]
    off: Vec<String>,
    /// Nodes to leave out of the graph (an unplugged device).
    #[serde(default)]
    unplug: Vec<String>,
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    size: Option<[u32; 2]>,
    /// juncd's state; `down` means juncd is not running.
    #[serde(default)]
    daemon: Option<String>,
    #[serde(default)]
    graph: Option<String>,
    #[serde(default)]
    config: Option<String>,
    /// Nodes added to the graph (apps, devices, outputs).
    #[serde(default)]
    node: Vec<NodeFixture>,
    /// The app launcher's entries, never the machine's: `[id, Name,
    /// program]`.
    #[serde(default)]
    launcher: Vec<[String; 3]>,
    /// Ids of the launcher's apps that run, playing or not.
    #[serde(default)]
    running: Vec<String>,
    /// `node.name` of the default output.
    #[serde(default)]
    default_output: Option<String>,
    /// The link under the pointer: `"<Input or Listen id> <a>-><b>"`.
    #[serde(default)]
    hover: Option<String>,
    /// Show Listen off.
    #[serde(default)]
    hide_listen: bool,
    /// The Junction to select (else the first).
    #[serde(default)]
    select: Option<String>,
    /// Onboarding's step: `check` or `templates`.
    #[serde(default)]
    onboarding: Option<String>,
    /// What `junc doctor --json` answers: its checks.
    #[serde(default)]
    check: Vec<CheckFixture>,
    /// The Add Input picker open on the selected Junction.
    #[serde(default)]
    picker: bool,
    /// The picker showing the launcher's apps ("Select application…").
    #[serde(default)]
    browse: bool,
    /// The Add Listen output picker open on it.
    #[serde(default)]
    listen_picker: bool,
    /// The Add Bus channels popover open on it.
    #[serde(default)]
    add_bus: bool,
    /// The header's name field open (board 26).
    #[serde(default)]
    rename: bool,
    /// Board 51: the command palette is open.
    #[serde(default)]
    palette: bool,
    /// The delete confirmation open (board 22).
    #[serde(default)]
    delete: bool,
    /// The selected row's context menu open, its cursor on this item
    /// (board 21).
    menu: Option<i32>,
    /// A New Cable, its From picker open (board 27).
    #[serde(default)]
    new_cable: bool,
    /// Settings open (board 25).
    #[serde(default)]
    settings: bool,
    /// Whether juncd starts at login, as the mock's systemd says.
    #[serde(default)]
    start_at_login: bool,
    /// Setups juncd finds to import (board 24).
    #[serde(default)]
    importable: Vec<junc_core::import::Importable>,
    /// Import existing setups open.
    #[serde(default)]
    import: bool,
    /// Settings' language picker open, Follow Omarchy off (board 31).
    #[serde(default)]
    lang_picker: bool,
    /// The first Junction made this default (`input`, `output`), as its
    /// menu would (boards 37, 38).
    #[serde(default)]
    default_role: Option<String>,
    /// Its Default menu open.
    #[serde(default)]
    defaults: bool,
    /// Notices juncd sends once the window is up (boards 38, 39).
    #[serde(default)]
    notice: Vec<NoticeFixture>,
    /// The config file on disk does not validate (board 47).
    #[serde(default)]
    config_error: Option<ConfigErrorFixture>,
    /// juncd was updated to this version since the window last ran
    /// (board 43).
    #[serde(default)]
    updated: Option<String>,
    /// Onboarding's template with slots chosen (board 49), slots filled
    /// as `[slot id, choice's name]`, and the picker of this slot open.
    #[serde(default)]
    template: Option<String>,
    #[serde(default)]
    slot_fill: Vec<[String; 2]>,
    #[serde(default)]
    slot_picker: Option<i32>,
    /// Export preset open on the selected Junction (board 46).
    #[serde(default)]
    export: bool,
    /// The template and preset picker open on its own (Ctrl+I).
    #[serde(default)]
    templates: bool,
    /// The New menu open on From template…, the templates beside it, the
    /// cursor on the second (board 48).
    #[serde(default)]
    new_menu: bool,
    /// Settings › Run checks (board 42).
    #[serde(default)]
    doctor: bool,
    /// Copy bug report open (board 41).
    #[serde(default)]
    report: bool,
    /// Input channels ALSA reports for the graph's USB cards whatever the
    /// profile (board 35: "2 of 18 channels").
    #[serde(default)]
    usb_capture: Option<u32>,
    /// The picker's cursor on the row with this text (boards 31, 35, 40).
    #[serde(default)]
    cursor_on: Option<String>,
    /// The Options panel of this Input card (0-based) open.
    options: Option<i32>,
    /// A link being made, as `"<input> <channel> -> <bus channel>"`, by the
    /// pointer, or with `link_keys` by the keys (boards 13, 14).
    link: Option<String>,
    #[serde(default)]
    link_keys: bool,
}

/// What `junc doctor --bug-report` answers in a scenario (board 41).
const BUG_REPORT: &str = "## JUNC bug report

junc 0.1.0 · juncd 0.1.0 · PipeWire 1.6.9 · WirePlumber 0.5.18 · kernel 7.2 (aarch64)
graph: 1 Junction, 1 Cable · 12 links · 48000 Hz · quantum 1024
config: ~/.config/junc/junctions.toml (valid)
… 200 log lines
";

/// A config error: where and what.
#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct ConfigErrorFixture {
    line: usize,
    message: String,
}

/// A `Notice` signal: its kind and JSON body.
#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct NoticeFixture {
    pub kind: String,
    pub body: String,
}

/// One doctor check (`junc doctor --json`).
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct CheckFixture {
    id: String,
    status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fix: Option<String>,
}

/// A node of the mocked graph.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeFixture {
    name: String,
    /// `media.class`, e.g. `Stream/Output/Audio`, `Audio/Source`; none
    /// for a JACK app.
    #[serde(default)]
    class: String,
    #[serde(default = "two")]
    channels: u8,
    #[serde(default)]
    description: Option<String>,
    /// `application.name` and `application.process.binary` (apps).
    #[serde(default)]
    app: Option<String>,
    #[serde(default)]
    binary: Option<String>,
    /// A JACK app (a DAW on pipewire-jack) by its client name.
    #[serde(default)]
    jack: Option<String>,
    /// Its first inputs the app links to the first sound card itself.
    #[serde(default)]
    used: u8,
}

fn two() -> u8 {
    2
}

impl NodeFixture {
    fn props(&self) -> Props {
        let mut p: Vec<(&str, String)> = vec![("node.name", self.name.clone())];
        if !self.class.is_empty() {
            p.push(("media.class", self.class.clone()));
        }
        if let Some(j) = &self.jack {
            p.push(("client.api", "jack".into()));
            p.push(("client.name", j.clone()));
            p.push(("media.type", "Audio".into()));
        }
        if let Some(d) = &self.description {
            p.push(("node.description", d.clone()));
        }
        if let Some(a) = &self.app {
            p.push(("application.name", a.clone()));
        }
        if let Some(b) = &self.binary {
            p.push(("application.process.binary", b.clone()));
        }
        p.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
    }
}

/// A loaded scenario.
#[derive(Debug, Clone)]
pub struct Scenario {
    pub name: String,
    pub title: String,
    /// `dark` (Tokyo Night) or `light` (Flexoki Light).
    pub theme: String,
    pub size: (u32, u32),
    /// What juncd would answer; `None` when juncd is down.
    pub describe: Option<Describe>,
    /// The link under the pointer (see the fixture's `hover`).
    pub hover: Option<String>,
    pub hide_listen: bool,
    pub select: Option<String>,
    pub onboarding: Option<Step>,
    pub picker: bool,
    pub browse: bool,
    /// The app launcher's entries.
    pub launcher: Vec<junc_core::launcher::App>,
    /// Ids of the launcher's apps that run.
    pub running: Vec<String>,
    pub listen_picker: bool,
    pub add_bus: bool,
    pub rename: bool,
    pub palette: bool,
    pub delete: bool,
    pub menu: Option<i32>,
    pub new_cable: bool,
    pub settings: bool,
    start_at_login: bool,
    importables: Vec<junc_core::import::Importable>,
    pub import: bool,
    pub lang_picker: bool,
    pub default_role: Option<String>,
    pub defaults: bool,
    pub notices: Vec<NoticeFixture>,
    pub cursor_on: Option<String>,
    pub updated: Option<String>,
    pub template: Option<String>,
    pub slot_fill: Vec<[String; 2]>,
    pub slot_picker: Option<i32>,
    pub export: bool,
    pub templates: bool,
    pub new_menu: bool,
    pub doctor: bool,
    pub report: bool,
    pub options: Option<i32>,
    pub link: Option<String>,
    pub link_keys: bool,
    /// What the mock answers to the system check.
    checks: Vec<checks::Row>,
    /// Every check, for Settings' System check (board 42).
    findings: Vec<checks::Finding>,
    /// What the mock IPC settles again after each change.
    config: Option<Config>,
    graph: Graph,
    state: String,
}

/// The repository's test fixtures (`$JUNC_FIXTURES` overrides it).
pub fn fixtures() -> PathBuf {
    std::env::var_os("JUNC_FIXTURES")
        .filter(|v| !v.is_empty())
        .map_or_else(
            || PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures")),
            PathBuf::from,
        )
}

/// Reads fixture `name`, with what its `base` (and the base's base) gives.
fn read(dir: &std::path::Path, name: &str, depth: u8) -> Result<Fixture, String> {
    let path = dir.join("scenarios").join(format!("{name}.toml"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut f: Fixture = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some(base) = f.base.take() {
        if depth > 4 {
            return Err(format!("{name}: bases nest too deep"));
        }
        let b = read(dir, &base, depth + 1)?;
        f.config = f.config.or(b.config);
        f.graph = f.graph.or(b.graph);
        f.default_output = f.default_output.or(b.default_output);
        f.theme = f.theme.or(b.theme);
        f.size = f.size.or(b.size);
        f.daemon = f.daemon.or(b.daemon);
        f.select = f.select.or(b.select);
        f.onboarding = f.onboarding.or(b.onboarding);
        if f.check.is_empty() {
            f.check = b.check;
        }
        // The base's nodes, then this one's.
        f.node = b.node.into_iter().chain(f.node).collect();
        f.launcher = b.launcher.into_iter().chain(f.launcher).collect();
        f.running = b.running.into_iter().chain(f.running).collect();
    }
    Ok(f)
}

/// Loads `tests/fixtures/scenarios/<name>.toml`.
pub fn load(name: &str) -> Result<Scenario, String> {
    let dir = fixtures();
    let mut f = read(&dir, name, 0)?;
    f.node.retain(|n| !f.unplug.contains(&n.name));
    let state = f.daemon.unwrap_or_else(|| "connected".to_owned());
    let mut graph = match &f.graph {
        Some(g) => {
            let p = dir.join("graphs").join(g);
            let json = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            Graph::from_pw_dump(&json)?
        }
        None => Graph::default(),
    };
    if !f.node.is_empty() {
        let mut b = MockBackend::new(graph);
        for n in &f.node {
            let id = b.add_node(n.props(), n.channels);
            used_inputs(&mut b, id, n.used);
        }
        graph = b.graph().clone();
    }
    if let Some(out) = &f.default_output {
        graph.defaults.sink = Some(out.clone());
    }
    if let Some(n) = f.usb_capture {
        for d in graph
            .devices
            .values_mut()
            .filter(|d| d.props.get("device.api") == Some("alsa"))
        {
            d.usb_channels = Some(junc_core::proaudio::UsbChannels {
                playback: n,
                capture: n,
            });
        }
    }
    let config = if state == "down" {
        None
    } else {
        let config_text = f.config.unwrap_or_else(|| "schema = 1\n".to_owned());
        Some(
            junc_core::config::load(&config_text, &format!("{name}.toml"))
                .map_err(|d| {
                    format!(
                        "{name}: {}",
                        d.iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join("; ")
                    )
                })?
                .config,
        )
    };
    let mut config = config;
    if let Some(c) = config.as_mut() {
        for spec in &f.off {
            let (j, i) = spec.split_once('/').unwrap_or((spec, ""));
            let junction = c
                .junction
                .iter_mut()
                .find(|x| x.id == j)
                .ok_or_else(|| format!("{name}: off {spec:?}: no such Junction"))?;
            if i.is_empty() {
                junction.enabled = false;
                continue;
            }
            let input = junction
                .input
                .iter_mut()
                .find(|x| x.id == i)
                .ok_or_else(|| format!("{name}: off {spec:?}: no such Input"))?;
            input.enabled = false;
        }
    }
    let onboarding = match f.onboarding.as_deref() {
        None => None,
        Some("check") => Some(Step::Check),
        Some("templates") => Some(Step::Templates),
        Some("slots") => Some(Step::Slots),
        Some(o) => {
            return Err(format!(
                "{name}: onboarding {o:?} is not check or templates"
            ));
        }
    };
    let doctor = serde_json::to_string(&f.check).map_err(|e| e.to_string())?;
    let checks = checks::parse(&doctor)?;
    let findings = checks::findings(&doctor)?;
    Ok(Scenario {
        name: name.to_owned(),
        title: f.title,
        theme: f.theme.unwrap_or_else(|| "dark".to_owned()),
        size: f.size.map_or((1440, 900), |[w, h]| (w, h)),
        describe: config.as_ref().map(|c| {
            let mut d = settle(c, graph.clone(), &state);
            // Board 47: a hand edit that does not validate.
            if let Some(e) = &f.config_error {
                d.config_error.push(view::Diag {
                    code: junc_core::diag::codes::UNKNOWN_KEY.to_owned(),
                    severity: "error".to_owned(),
                    message: e.message.clone(),
                    location: Some(view::Loc {
                        file: "junctions.toml".to_owned(),
                        line: e.line,
                        column: 1,
                    }),
                    hint: None,
                });
            }
            d
        }),
        hover: f.hover,
        hide_listen: f.hide_listen,
        select: f.select,
        onboarding,
        picker: f.picker,
        browse: f.browse,
        launcher: f
            .launcher
            .iter()
            .map(|[id, name, exec]| junc_core::launcher::App {
                id: id.clone(),
                name: name.clone(),
                exec: Some(exec.clone()),
                wm_class: None,
                no_display: false,
            })
            .collect(),
        running: f.running.clone(),
        listen_picker: f.listen_picker,
        add_bus: f.add_bus,
        rename: f.rename,
        palette: f.palette,
        delete: f.delete,
        menu: f.menu,
        new_cable: f.new_cable,
        settings: f.settings,
        start_at_login: f.start_at_login,
        importables: f.importable,
        import: f.import,
        lang_picker: f.lang_picker,
        default_role: f.default_role,
        defaults: f.defaults,
        notices: f.notice,
        cursor_on: f.cursor_on,
        updated: f.updated,
        template: f.template,
        slot_fill: f.slot_fill,
        slot_picker: f.slot_picker,
        export: f.export,
        templates: f.templates,
        new_menu: f.new_menu,
        doctor: f.doctor,
        report: f.report,
        options: f.options,
        link: f.link,
        link_keys: f.link_keys,
        checks,
        findings,
        config,
        graph,
        state,
    })
}

/// The scenario's mock IPC: applies the window's requests to the fixture's
/// config and settles it again, as juncd would.
#[derive(Clone)]
pub struct Mock {
    inner: Rc<RefCell<MockState>>,
}

struct MockState {
    config: Option<Config>,
    graph: Graph,
    state: String,
    app: Weak<RefCell<App>>,
    /// The answer to the last request, until [`Mock::flush`] shows it.
    pending: Option<Describe>,
    checks: Vec<checks::Row>,
    findings: Vec<checks::Finding>,
    /// The system check was asked for and not answered yet.
    checking: bool,
    /// What the window last put on the clipboard.
    copied: Option<String>,
    /// The window asked for juncd's journal.
    logs_opened: bool,
    /// Start at login as the mock's systemd has it, and whether it was
    /// asked.
    start_at_login: bool,
    service_asked: bool,
    importables: Vec<junc_core::import::Importable>,
    import_asked: bool,
    /// How the window answered a link_overridden notice.
    resolved: Option<String>,
    /// What the window last opened with xdg-open.
    opened: Option<String>,
    /// Where the window asked to export a preset (board 46); answered at
    /// the next flush.
    exported: Option<String>,
    export_asked: bool,
    doctor_asked: bool,
    report_asked: bool,
    /// Where the window saved the bug report.
    saved: Option<String>,
    /// How many Rename requests came.
    renames: usize,
}

impl std::fmt::Debug for Mock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mock").finish_non_exhaustive()
    }
}

impl Mock {
    pub fn new(s: &Scenario) -> Self {
        Self {
            inner: Rc::new(RefCell::new(MockState {
                config: s.config.clone(),
                graph: s.graph.clone(),
                state: s.state.clone(),
                app: Weak::new(),
                pending: None,
                checks: s.checks.clone(),
                findings: s.findings.clone(),
                checking: false,
                copied: None,
                logs_opened: false,
                start_at_login: s.start_at_login,
                service_asked: false,
                importables: s.importables.clone(),
                import_asked: false,
                resolved: None,
                opened: None,
                exported: None,
                export_asked: false,
                doctor_asked: false,
                report_asked: false,
                saved: None,
                renames: 0,
            })),
        }
    }

    /// The controller to answer.
    pub fn attach(&self, app: &Rc<RefCell<App>>) {
        self.inner.borrow_mut().app = Rc::downgrade(app);
    }

    /// Shows the answer to the last request (requests come while the
    /// controller is busy, so answers wait for this or a zero timer).
    pub fn flush(&self) {
        let (app, d, checks) = {
            let mut s = self.inner.borrow_mut();
            let checks = std::mem::take(&mut s.checking).then(|| s.checks.clone());
            (s.app.upgrade(), s.pending.take(), checks)
        };
        if let (Some(a), Some(d)) = (&app, d) {
            a.borrow_mut().update(Some(d));
        }
        if let (Some(a), Some(rows)) = (&app, checks) {
            a.borrow_mut().set_checks(rows);
        }
        let service = {
            let mut s = self.inner.borrow_mut();
            std::mem::take(&mut s.service_asked).then_some(s.start_at_login)
        };
        if let (Some(a), Some(on)) = (&app, service) {
            a.borrow_mut().set_service(Some(on));
        }
        let (doctor, report) = {
            let mut s = self.inner.borrow_mut();
            (
                std::mem::take(&mut s.doctor_asked),
                std::mem::take(&mut s.report_asked),
            )
        };
        if let (Some(a), true) = (&app, doctor) {
            // The fixture's checks, in doctor's words.
            let rows = self.inner.borrow().findings.clone();
            a.borrow_mut().set_findings(rows);
        }
        if let (Some(a), true) = (&app, report) {
            a.borrow_mut().set_report(BUG_REPORT.to_owned());
        }
        let exported = {
            let mut s = self.inner.borrow_mut();
            std::mem::take(&mut s.export_asked)
                .then(|| s.exported.clone())
                .flatten()
        };
        if let (Some(a), Some(path)) = (&app, exported) {
            a.borrow_mut().exported(Ok(path));
        }
        let found = {
            let mut s = self.inner.borrow_mut();
            std::mem::take(&mut s.import_asked).then(|| s.importables.clone())
        };
        if let (Some(a), Some(found)) = (&app, found) {
            a.borrow_mut().set_importables(found);
        }
    }

    /// What the window last copied.
    pub fn copied(&self) -> Option<String> {
        self.inner.borrow().copied.clone()
    }

    /// Where the window saved the bug report (board 41).
    pub fn saved(&self) -> Option<String> {
        self.inner.borrow().saved.clone()
    }

    /// Where the window last exported a preset (board 46).
    pub fn exported(&self) -> Option<String> {
        self.inner.borrow().exported.clone()
    }

    /// What the window last opened with xdg-open (board 47).
    pub fn opened(&self) -> Option<String> {
        self.inner.borrow().opened.clone()
    }

    /// How the window answered a link_overridden notice (board 39).
    pub fn resolved(&self) -> Option<String> {
        self.inner.borrow().resolved.clone()
    }

    /// Start at login as the mock's systemd has it (F9).
    pub fn start_at_login(&self) -> bool {
        self.inner.borrow().start_at_login
    }

    /// The window asked for juncd's journal (board 20).
    pub fn logs_opened(&self) -> bool {
        self.inner.borrow().logs_opened
    }

    /// Changes what the system check answers (a fixed system re-checked).
    pub fn set_checks(&self, rows: Vec<checks::Row>) {
        self.inner.borrow_mut().checks = rows;
    }

    /// The config as the mock holds it now.
    /// How many Rename requests the window sent (each one recreates the
    /// Junction's nodes in juncd).
    pub fn renames(&self) -> usize {
        self.inner.borrow().renames
    }

    pub fn config(&self) -> Option<Config> {
        self.inner.borrow().config.clone()
    }
}

impl Actions for Mock {
    fn send(&self, command: Command) {
        {
            let mut guard = self.inner.borrow_mut();
            let s = &mut *guard;
            match &command {
                Command::Check => s.checking = true,
                Command::Rename { .. } => s.renames += 1,
                Command::Copy(text) => s.copied = Some(text.clone()),
                Command::OpenLogs => s.logs_opened = true,
                Command::Open(what) => s.opened = Some(what.clone()),
                Command::ResolveLink { action, .. } => s.resolved = Some(action.clone()),
                Command::ImportScan => s.import_asked = true,
                Command::Doctor => s.doctor_asked = true,
                Command::BugReport => s.report_asked = true,
                Command::Save { path, .. } => s.saved = Some(path.clone()),
                Command::ExportPreset { path, .. } => {
                    s.exported = Some(path.clone());
                    s.export_asked = true;
                }
                Command::Import(items) => {
                    if let Some(c) = s.config.as_mut() {
                        Self::import(c, &s.importables, items);
                    }
                }
                Command::Service(on) => {
                    if let Some(on) = on {
                        s.start_at_login = *on;
                    }
                    s.service_asked = true;
                }
                _ => {}
            }
            if let Some(c) = s.config.as_mut() {
                Self::change(c, &command);
                s.pending = Some(settle(c, s.graph.clone(), &s.state));
            }
        }
        let m = self.clone();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || m.flush());
    }
}

impl Mock {
    /// Imports setups as `junc import` would, roughly: a Junction by its
    /// name, or a Cable of its two apps.
    fn import(c: &mut Config, found: &[junc_core::import::Importable], items: &[(String, bool)]) {
        for (id, cable) in items {
            let Some(item) = found.iter().find(|i| &i.id == id) else {
                continue;
            };
            match (&item.cable, cable) {
                (Some(p), true) => {
                    edits::apply(
                        c,
                        "",
                        &edits::Edit::NewCable {
                            name: item.name.clone(),
                            from: Box::new(p.from.clone()),
                            label: p.from.binary.clone().unwrap_or_default(),
                            to: Box::new(p.to.clone()),
                        },
                    );
                }
                _ => {
                    let mut t = toml::Table::new();
                    t.insert("id".into(), junc_core::config::slugify(&item.name).into());
                    t.insert("name".into(), item.name.clone().into());
                    if let Ok(j) = toml::Value::Table(t).try_into() {
                        c.junction.push(j);
                    }
                }
            }
        }
    }

    /// Applies a request to the mock's config, as juncd would.
    fn change(c: &mut Config, command: &Command) {
        let find = |c: &mut Config, path: &str| {
            let id = junc_ipc::junction_id(path)?;
            c.junction.iter().position(|j| j.id == id)
        };
        match command {
            Command::Enabled { path, on } => {
                if let Some(i) = find(c, path) {
                    c.junction[i].enabled = *on;
                }
            }
            Command::Volume { path, percent } => {
                if let Some(i) = find(c, path) {
                    c.junction[i].volume = *percent;
                }
            }
            Command::Delete { path } => {
                if let Some(i) = find(c, path) {
                    c.junction.remove(i);
                }
            }
            // juncd keeps a left link out (the config's suppressed
            // pairs); a restored one comes back by itself.
            Command::ResolveLink { .. } => {}
            Command::SetDefault { path, role } => {
                // As juncd: one Junction per role; the old one lets go.
                let role = match role.as_str() {
                    "input" => DefaultRole::Input,
                    "output" => DefaultRole::Output,
                    _ => DefaultRole::None,
                };
                if let Some(i) = find(c, path) {
                    for (k, j) in c.junction.iter_mut().enumerate() {
                        if k == i {
                            j.default = role;
                        } else if role != DefaultRole::None && j.default == role {
                            j.default = DefaultRole::None;
                        }
                    }
                }
            }
            Command::Rename { path, name } => {
                if let Some(i) = find(c, path) {
                    c.junction[i].name.clone_from(name);
                }
            }
            Command::Edit { junction, edit } => {
                edits::apply(c, junction, edit);
            }
            Command::JackPorts(on) => c.jack_ports = *on,
            Command::Create { name } => {
                // As juncd's CreateJunction: an id from the name, unique.
                let base = junc_core::config::slugify(name);
                let id = (1..)
                    .map(|n| {
                        if n == 1 {
                            base.clone()
                        } else {
                            format!("{base}-{n}")
                        }
                    })
                    .find(|id| c.junction.iter().all(|j| &j.id != id))
                    .unwrap_or(base);
                let mut t = toml::Table::new();
                t.insert("id".into(), id.into());
                t.insert("name".into(), name.clone().into());
                if let Ok(j) = toml::Value::Table(t).try_into() {
                    c.junction.push(j);
                }
            }
            Command::Check
            | Command::Copy(_)
            | Command::OpenLogs
            | Command::Service(_)
            | Command::Open(_)
            | Command::ImportScan
            | Command::ExportPreset { .. }
            | Command::Doctor
            | Command::BugReport
            | Command::Save { .. }
            | Command::Import(_) => {}
        }
    }
}

/// Runs the reconciler against a mock backend until nothing is left to
/// do (a few steps: nodes first, then their links), then describes it.
fn settle(config: &Config, graph: Graph, state: &str) -> Describe {
    let mut backend = MockBackend::new(graph);
    let mut r = Reconciler::new();
    let mut statuses = Vec::new();
    for _ in 0..8 {
        let step = r.on_graph(config, backend.graph());
        statuses = step.plan.status;
        if step.actions.is_empty() {
            break;
        }
        for a in &step.actions {
            let _ = backend.apply(a);
        }
    }
    follow_targets(&mut backend);
    let g = backend.graph();
    Describe {
        api_version: junc_ipc::API_VERSION,
        daemon_version: env!("CARGO_PKG_VERSION").to_owned(),
        state: state.to_owned(),
        revision: 1,
        config_file: "~/.config/junc/junctions.toml".to_owned(),
        config_error: Vec::new(),
        junctions: config
            .junction
            .iter()
            .map(|j| view::junction(j, &statuses, Some(g)))
            .collect(),
        capture_apps: view::capture_apps(&statuses, Some(g)),
        defaults: DefaultsView {
            input: g.defaults.source.clone(),
            output: g.defaults.sink.clone(),
        },
        candidates: view::candidates(g),
        devices: view::devices(g),
        jack_ports: config.jack_ports,
    }
}

/// Links the first sound card into the first `used` inputs of node `app`,
/// as a JACK app links its inputs to the card itself.
fn used_inputs(backend: &mut MockBackend, app: u32, used: u8) {
    use junc_core::graph::{Direction, NodeKind};
    let g = backend.graph();
    let Some(card) = g
        .nodes
        .values()
        .find(|n| n.kind() == NodeKind::Source && !n.is_junc())
    else {
        return;
    };
    let outs: Vec<u32> = g.ports_of(card.id, Direction::Out).map(|p| p.id).collect();
    let ins: Vec<u32> = g
        .ports_of(app, Direction::In)
        .take(usize::from(used))
        .map(|p| p.id)
        .collect();
    if outs.is_empty() {
        return;
    }
    for (k, i) in ins.into_iter().enumerate() {
        backend.add_foreign_link(outs[k % outs.len()], i);
    }
}

/// Links each stream to its `target.object` as WirePlumber would, once
/// routing settled: a capture stream sent to a Junction (`mic_for`, a
/// Cable) then records from it, so the Junction lists it (V13).
fn follow_targets(backend: &mut MockBackend) {
    use junc_core::graph::Direction;
    let g = backend.graph();
    let mut pairs = Vec::new();
    for (&stream, target) in &g.targets {
        let Some(t) = g.node_by_name(g.target_name(target)) else {
            continue;
        };
        let (from, into) = match g.nodes.get(&stream).map(junc_core::graph::Node::kind) {
            Some(junc_core::graph::NodeKind::AppCapture) => (t.id, stream),
            Some(junc_core::graph::NodeKind::AppPlayback) => (stream, t.id),
            _ => continue,
        };
        let outs: Vec<u32> = g.ports_of(from, Direction::Out).map(|p| p.id).collect();
        let ins: Vec<u32> = g.ports_of(into, Direction::In).map(|p| p.id).collect();
        let linked = |o: u32, i: u32| {
            g.links
                .values()
                .any(|l| l.output_port == o && l.input_port == i)
        };
        pairs.extend(
            outs.iter()
                .zip(&ins)
                .filter(|&(&o, &i)| !linked(o, i))
                .map(|(&o, &i)| (o, i)),
        );
    }
    for (o, i) in pairs {
        backend.add_foreign_link(o, i);
    }
}

/// Opens scenario `s` in `window`: the controller with the mock IPC, the
/// scenario's snapshot, Show Listen and the hovered link.
pub fn open(
    s: &Scenario,
    window: &crate::ui::AppWindow,
    meters: Option<Rc<crate::meter_service::MeterService>>,
    levels: crate::meter_service::Levels,
) -> (Rc<RefCell<App>>, Mock) {
    use slint::{ComponentHandle, Model};
    // Names from the scenario, never from the machine's launcher entries.
    crate::app_name::use_entries(std::collections::HashMap::new());
    crate::picker::use_launcher(junc_core::launcher::Index::new(s.launcher.clone()));
    crate::running::use_running(s.running.iter().cloned().collect());
    let mock = Mock::new(s);
    let app = crate::app::install(window, Rc::new(mock.clone()), meters, levels);
    mock.attach(&app);
    // Never the user's presets folder: the fixtures' (boards 46, 48).
    app.borrow_mut().set_presets_dir(fixtures().join("presets"));
    window
        .global::<crate::ui::View>()
        .set_show_listen(!s.hide_listen);
    app.borrow_mut().update(s.describe.clone());
    // The first Junction, selected now, made a default (board 37, 38).
    if let Some(role) = &s.default_role {
        window
            .global::<crate::ui::View>()
            .invoke_set_default(role.as_str().into());
        mock.flush();
    }
    if let Some(id) = &s.select {
        app.borrow_mut().select(id);
    }
    // Board 20: the check juncd's waiting state starts answers at once.
    if s.describe
        .as_ref()
        .is_some_and(|d| d.state == "waiting_for_pipewire")
    {
        mock.flush();
    }
    if s.onboarding.is_some() {
        app.borrow_mut().set_step(s.onboarding);
        // The check answers at once in a fixture.
        mock.flush();
    }
    if s.picker {
        app.borrow_mut().open_picker();
        if s.browse {
            app.borrow_mut().browse(true);
        }
    }
    if let Some(text) = &s.cursor_on {
        let view = window.global::<crate::ui::View>();
        let items = view.get_picker_items();
        if let Some(i) = (0..items.row_count())
            .find(|&i| items.row_data(i).is_some_and(|r| r.text == text.as_str()))
        {
            view.set_picker_cursor(i32::try_from(i).unwrap_or(0));
        }
    }
    if s.listen_picker {
        app.borrow_mut().open_listen_picker();
    }
    if s.add_bus {
        app.borrow().open_add_bus();
    }
    if s.rename {
        app.borrow().start_rename();
    }
    if s.palette {
        app.borrow_mut().open_palette(false);
    }
    if s.delete {
        app.borrow().start_delete();
    }
    if let Some(cursor) = s.menu {
        app.borrow().open_menu(cursor);
    }
    if s.new_cable {
        app.borrow_mut().new_cable();
    }
    if s.settings {
        app.borrow_mut().open_settings();
        // systemd answers at once in a fixture.
        mock.flush();
    }
    if s.import {
        app.borrow_mut().open_import();
        mock.flush();
    }
    if s.defaults {
        window.global::<crate::ui::View>().set_defaults_open(true);
    }
    if let Some(t) = &s.template {
        app.borrow_mut().template(t);
        let view = window.global::<crate::ui::View>();
        for [slot, name] in &s.slot_fill {
            let items = view.get_slot_items();
            let Some(i) = (0..items.row_count()).find(|&i| {
                items
                    .row_data(i)
                    .is_some_and(|r| r.label.to_lowercase() == *slot)
            }) else {
                continue;
            };
            app.borrow_mut().pick_slot(i32::try_from(i).unwrap_or(0));
            let rows = view.get_slot_picker_items();
            if let Some(k) = (0..rows.row_count())
                .find(|&k| rows.row_data(k).is_some_and(|r| r.text == name.as_str()))
            {
                app.borrow_mut().slot_chosen(i32::try_from(k).unwrap_or(0));
            }
        }
        if let Some(i) = s.slot_picker {
            app.borrow_mut().pick_slot(i);
        }
    }
    if s.export {
        app.borrow_mut().open_export();
    }
    if s.templates {
        app.borrow_mut().open_templates(false);
    }
    if s.new_menu {
        let view = window.global::<crate::ui::View>();
        view.set_new_menu(true);
        view.set_new_cursor(2);
        app.borrow_mut().open_templates(false);
        view.set_tpl_cursor(1);
    }
    if s.doctor {
        app.borrow_mut().open_doctor();
        mock.flush();
    }
    if s.report {
        app.borrow_mut().open_report();
        mock.flush();
    }
    if let Some(v) = &s.updated {
        app.borrow_mut().show_updated(v);
    }
    for n in &s.notices {
        app.borrow_mut().notice(&n.kind, &n.body);
    }
    if s.lang_picker {
        let lang = crate::ui::language();
        app.borrow_mut().choose_language(Some(lang));
        app.borrow_mut().open_language_picker();
        // Board 31: the cursor on the language `cursor_on` names.
        let view = window.global::<crate::ui::View>();
        let items = view.get_lang_items();
        if let Some(i) = s.cursor_on.as_ref().and_then(|text| {
            (0..items.row_count())
                .find(|&i| items.row_data(i).is_some_and(|r| r.text == text.as_str()))
        }) {
            view.set_lang_cursor(i32::try_from(i).unwrap_or(0));
        }
    }
    if let Some(i) = s.options {
        app.borrow_mut().toggle_options(i);
    }
    (app, mock)
}

/// Puts the pointer on the scenario's hovered link, or starts the link it
/// makes, once the canvas is laid out. Returns whether it found it.
pub fn hover(s: &Scenario, app: &Rc<RefCell<App>>) -> bool {
    if let Some(spec) = &s.link {
        return link(spec, s.link_keys, app);
    }
    let Some(spec) = &s.hover else { return true };
    let Some((owner, pair)) = spec.split_once(' ') else {
        return false;
    };
    let Some((a, b)) = pair.split_once("->") else {
        return false;
    };
    let (Ok(a), Ok(b)) = (a.trim().parse::<u8>(), b.trim().parse::<u8>()) else {
        return false;
    };
    let point = {
        let a_ref = app.borrow();
        let (Some(m), Some(l)) = (a_ref.main(), a_ref.layout()) else {
            return false;
        };
        let Some(i) = m
            .links
            .iter()
            .position(|k| k.owner == owner && k.pair == [a, b])
        else {
            return false;
        };
        let Some(c) = l.curves.get(i).copied().flatten() else {
            return false;
        };
        c.at(0.55)
    };
    app.borrow_mut().hover_at(point);
    true
}

/// A link from an Input's channel to a Bus channel, being made: the
/// pointer on the target, or the target chosen with the keys.
fn link(spec: &str, keys: bool, app: &Rc<RefCell<App>>) -> bool {
    let parse = || -> Option<(End, End)> {
        let (from, bus) = spec.split_once("->")?;
        let (input, ch) = from.trim().split_once(' ')?;
        let a = app.borrow();
        let card = a.main()?.inputs.iter().position(|c| c.id == input)?;
        Some((
            End::Input {
                card,
                ch: ch.trim().parse().ok()?,
            },
            End::BusIn {
                ch: bus.trim().parse().ok()?,
            },
        ))
    };
    let Some((from, to)) = parse() else {
        return false;
    };
    let at = {
        let a = app.borrow();
        let (Some(m), Some(l)) = (a.main(), a.layout()) else {
            return false;
        };
        crate::linking::at(m, l, to)
    };
    let Some(at) = at else { return false };
    let mut a = app.borrow_mut();
    a.link_start(from, keys);
    if keys {
        a.link_target(to);
    } else {
        a.link_drag(at);
    }
    true
}

/// Every text of the window that does not fit (plan V2): JText's
/// `overflows`, with its string and the room it needs and has, in logical
/// pixels. Debug builds only (Slint keeps the testable properties there).
pub fn overflowing(w: &crate::ui::AppWindow) -> Vec<String> {
    use i_slint_backend_testing::ElementQuery;
    let mut out = Vec::new();
    let over = ElementQuery::from_root(w)
        .match_descendants()
        .match_predicate(|e| e.testable_property_value("overflows").as_deref() == Some("true"))
        .find_all();
    // A text inside nested components is found once per level: keep one.
    let mut seen = std::collections::BTreeSet::new();
    for e in over {
        let value = |p: &str| e.testable_property_value(p).unwrap_or_default();
        let line = format!(
            "{:?} needs {} px, has {} px ({})",
            value("shown").as_str(),
            value("needs"),
            value("has"),
            e.id().unwrap_or_default()
        );
        if seen.insert(line.clone()) {
            out.push(line);
        }
    }
    out.extend(spilling(w));
    out
}

/// Texts that fit their own box but stick out of an element around them:
/// a row whose texts together are wider than the dialog holding it (a
/// layout cannot shrink a text that does not wrap or elide).
fn spilling(w: &crate::ui::AppWindow) -> Vec<String> {
    use i_slint_backend_testing::ElementQuery;
    let is_text = |e: &i_slint_backend_testing::ElementHandle| {
        e.testable_property_value("shown")
            .is_some_and(|s| !s.is_empty())
    };
    // Per text (its string and place), the innermost box it leaves.
    let mut out = std::collections::BTreeMap::<(String, i64, i64), (f32, String)>::new();
    let boxes = ElementQuery::from_root(w)
        .match_descendants()
        .match_predicate(|e| e.layout_kind().is_none() && e.size().width > 0.0)
        .find_all();
    for b in boxes {
        if b.type_name().is_some_and(|t| t.contains("Flickable")) {
            continue;
        }
        let (bx, bw) = (b.absolute_position().x, b.size().width);
        for t in b.query_descendants().match_predicate(is_text).find_all() {
            let (p, tw) = (t.absolute_position(), t.size().width);
            let past = (p.x + tw) - (bx + bw);
            if past <= 0.5 {
                continue;
            }
            let shown = t
                .testable_property_value("shown")
                .unwrap_or_default()
                .to_string();
            let line = format!(
                "{shown:?} runs {past} px past its {} ({})",
                b.type_name().unwrap_or_default(),
                b.id().unwrap_or_default()
            );
            let key = (shown, p.x as i64, p.y as i64);
            if out.get(&key).is_none_or(|(w, _)| bw < *w) {
                out.insert(key, (bw, line));
            }
        }
    }
    out.into_values().map(|(_, line)| line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_scenario_settles_like_juncd() {
        let s = load("default").expect("scenario");
        assert_eq!((s.theme.as_str(), s.size), ("dark", (1440, 900)));
        let d = s.describe.expect("juncd up");
        let names: Vec<&str> = d.junctions.iter().map(|j| j.name.as_str()).collect();
        assert_eq!(names, ["Virtual Mic for Zoom", "Firefox → OBS"]);
        let status = |i: usize| serde_json::to_value(d.junctions[i].status).expect("json");
        assert_eq!(status(0), "active", "settled, not still being built");
        assert!(
            d.capture_apps.iter().any(|a| a == "Spotify"),
            "{:?}",
            d.capture_apps
        );
        assert!(load("no-such-scenario").is_err());
    }
}
