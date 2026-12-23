// SPDX-License-Identifier: GPL-3.0-or-later

//! The window's controller (architecture §7.1): keeps juncd's latest
//! `Describe`, the selected Junction, its Main model and layout, the link
//! under the pointer, onboarding and the Add Input picker, and turns the
//! window's callbacks into [`Command`]s. Everything runs on the GUI thread.

use crate::actions::{Actions, Command};
use crate::checks;
use crate::edits::{Edit, Part};
use crate::layout::{self, Layout, Point};
use crate::linking;
use crate::main_view::{self, End, Icon, Main};
use crate::meter_service::{Levels, MeterService};
use crate::onboarding::{self, Step};
use crate::palette;
use crate::picker::{self, Entry, Pick};
use crate::state::{self, Snapshot};
use crate::ui::{self, AppWindow, View, Words};
use junc_core::model::{DefaultRole, Kind, Match};
use junc_ipc::view::{Describe, InputView, JunctionView, State};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

mod cards;
mod commands;
mod drag;
mod install;
mod junctions;
mod options;
mod panels;
mod present;
mod settings;
mod templates;

pub use install::install;

/// Volume sliders send their value once it rests this long.
const SETTLE: Duration = Duration::from_millis(250);

/// The controller.
pub struct App {
    window: slint::Weak<AppWindow>,
    actions: Rc<dyn Actions>,
    meters: Option<Rc<MeterService>>,
    levels: Levels,
    describe: Option<Describe>,
    sidebar: Snapshot,
    selected: Option<String>,
    main: Option<Main>,
    /// V12: the apps the selected Junction's Default menu lists.
    mic_apps: Vec<main_view::MicApp>,
    layout: Option<Layout>,
    /// The canvas width, set by the window (also while the controller is
    /// busy, so it lives outside the RefCell).
    width: Rc<Cell<f32>>,
    hovered: Option<usize>,
    /// Volumes waiting for their slider to rest, by what they change.
    pending: Rc<RefCell<BTreeMap<String, Command>>>,
    timer: slint::Timer,
    /// Onboarding's step on screen, if any.
    onboarding: Option<Step>,
    /// Where onboarding is remembered as done; `None` never onboards
    /// (scenarios set the step themselves).
    state_file: Option<PathBuf>,
    /// The system check's last answer.
    checks: Vec<checks::Row>,
    /// The Junction ids before a New Junction, to select the new one.
    creating: Option<Vec<String>>,
    /// The picker's rows and those the search shows, when it is open.
    picker: Option<(Vec<Entry>, Vec<usize>)>,
    /// What the open picker picks.
    picking: Picking,
    /// The command palette's rows and those the search shows, when open
    /// (board 51); `true` for the full shortcut sheet.
    palette: Option<(Vec<palette::Row>, Vec<usize>, bool)>,
    /// The Input card whose Options panel is open (boards 15, 30).
    options: Option<usize>,
    /// A link being made (boards 13, 14).
    linking: Option<Linking>,
    /// juncd's last snapshot as it came, before the draft is added.
    received: Option<Describe>,
    /// A new Cable held until both its apps are chosen (board 27).
    draft: Option<Draft>,
    /// The tray, when the shell shows one (board 19).
    tray: Option<crate::tray::Tray>,
    /// A template's slots being filled in (board 49).
    form: Option<SlotForm>,
    /// Board 48's rows and those the search shows.
    tpl_rows: Vec<TplRow>,
    tpl_shown: Vec<usize>,
    /// The picker lists presets alone (Import preset…).
    tpl_presets_only: bool,
    /// Where presets are, when not the user's (scenarios).
    presets: Option<PathBuf>,
    /// The language picker's rows (board 31).
    languages: Vec<crate::language::Row>,
    /// Links another tool removed, waiting for Restore or Leave as is:
    /// (Junction id, juncd's reference); board 39.
    overridden: Vec<(String, String)>,
    /// The last Junction seen holding each default role (board 38's
    /// Undo).
    holders: BTreeMap<String, String>,
    /// What the toast's Undo makes the default again: (Junction id, role).
    undo: Option<(String, String)>,
    /// Groups of channels opened or closed by hand: (Input id, first
    /// channel) → open (board 36).
    groups_open: BTreeMap<(String, u8), bool>,
    /// The config error the banner was dismissed for (board 47); a new
    /// one shows again.
    dismissed_error: Option<String>,
}

/// The built-in templates in board 48's order, with their icons.
const TEMPLATES: [(&str, &str); 6] = [
    ("cable", ui::paths::THRU),
    ("mic-plus-app", ui::paths::MIC),
    ("combine-inputs", ui::paths::COMBINE),
    ("separate-tracks", ui::paths::TRACKS),
    ("stream-mix", ui::paths::WAVE),
    ("start-empty", ui::paths::PLUS),
];

/// A row of board 48's picker.
#[derive(Debug, Clone)]
enum TplRow {
    Builtin(String, &'static str),
    /// A preset file in the presets folder.
    Preset(PathBuf),
}

impl TplRow {
    fn name(&self, words: &Words) -> String {
        match self {
            Self::Builtin(id, _) => words.invoke_template_title(id.as_str().into()).to_string(),
            Self::Preset(path) => path
                .file_name()
                .map(|f| {
                    f.to_string_lossy()
                        .trim_end_matches(".toml")
                        .trim_end_matches(".junc")
                        .to_owned()
                })
                .unwrap_or_default(),
        }
    }
}

/// A template with slots being filled in (board 49).
#[derive(Debug, Clone)]
struct SlotForm {
    template: String,
    preset: junc_core::preset::Preset,
    /// Per slot: the value and its name, once picked.
    filled: Vec<Option<(String, String)>>,
    /// The slot whose picker is open, and its rows (value, name, icon).
    picking: Option<usize>,
    rows: Vec<(String, String, Icon)>,
    /// Opened from the template picker (board 48), not onboarding: Back
    /// returns there, with presets alone when it listed only those.
    from_picker: Option<bool>,
}

/// A slot's name as the form shows it: its id, capitalized ("Mic").
fn slot_label(id: &str) -> String {
    let mut c = id.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// The icon of a slot of `kind` filled with `value` (a binary or a node
/// name; `label` an app's name), or of the empty slot.
fn slot_icon(kind: junc_core::preset::SlotKind, value: Option<&str>, label: &str) -> Icon {
    use junc_core::preset::SlotKind;
    match (kind, value) {
        (SlotKind::App, Some(b)) => main_view::app_icon(b, label),
        (SlotKind::App, None) => Icon::Browser,
        (SlotKind::HardwareInput, v) => main_view::device_icon(v.unwrap_or("")),
        (SlotKind::Monitor, _) => Icon::Monitor,
        (SlotKind::Output, Some(n)) if ["hdmi", "displayport"].iter().any(|s| n.contains(s)) => {
            Icon::Screen
        }
        (SlotKind::Output, _) => Icon::Speaker,
    }
}

/// What can fill a slot of `kind`, from juncd's candidates: (value, name,
/// icon). Apps by binary, devices and outputs by node name.
fn slot_choices(d: &Describe, kind: junc_core::preset::SlotKind) -> Vec<(String, String, Icon)> {
    use junc_core::preset::SlotKind;
    let mut out: Vec<(String, String, Icon)> = Vec::new();
    if kind == SlotKind::Output {
        out.push(("default".to_owned(), String::new(), Icon::Speaker));
    }
    for c in &d.candidates {
        let row = match (kind, c.kind.as_str()) {
            (SlotKind::App, "app_playback") => c.binary.clone().map(|b| {
                let name = crate::app_name::display(c.app.as_deref(), Some(&b))
                    .unwrap_or_else(|| b.clone());
                let icon = main_view::app_icon(&b, &name);
                (b, name, icon)
            }),
            (SlotKind::HardwareInput, "source") => Some((
                c.node.clone(),
                c.description.clone(),
                main_view::device_icon(&c.node),
            )),
            (SlotKind::Output | SlotKind::Monitor, "sink") => Some((
                c.node.clone(),
                c.description.clone(),
                slot_icon(kind, Some(&c.node), ""),
            )),
            _ => None,
        };
        if let Some(r) = row
            && !out.iter().any(|o| o.0 == r.0)
        {
            out.push(r);
        }
    }
    out.sort_by_key(|r| (r.0 != "default", r.1.to_lowercase()));
    out
}

/// The sidebar id of the draft Cable (a config id has no `+`).
pub const DRAFT: &str = "+new-cable";

/// A new Cable the window holds: the config needs both apps (board 27).
#[derive(Debug, Clone)]
struct Draft {
    name: String,
    /// The app it takes from, and its name.
    from: Option<(Match, String)>,
    to: Option<(Match, String)>,
}

/// The draft as juncd would show it, not routed yet.
fn draft_view(d: &Draft) -> JunctionView {
    JunctionView {
        id: DRAFT.to_owned(),
        name: d.name.clone(),
        kind: Kind::Cable,
        enabled: true,
        volume: 100,
        default: DefaultRole::None,
        channels: 2,
        node: format!(
            "junc.{}",
            junc_core::config::slugify(&d.name).replace('-', "_")
        ),
        path: String::new(),
        status: State::Unknown,
        inputs: d
            .from
            .iter()
            .map(|(m, label)| InputView {
                id: junc_core::config::slugify(label),
                matcher: m.clone(),
                name: Some(label.clone()),
                enabled: true,
                volume: 100,
                exclusive: false,
                status: State::Active,
                matched: Vec::new(),
                links: Vec::new(),
                custom_links: false,
                suppressed: Vec::new(),
                channels: 0,
                feedback: false,
            })
            .collect(),
        listens: Vec::new(),
        mic_for: Vec::new(),
        recorded_by: Vec::new(),
        cable_target: d.to.as_ref().map(|_| State::Active),
        cable_to: d.to.as_ref().map(|(m, _)| m.clone()),
    }
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("selected", &self.selected)
            .field("hovered", &self.hovered)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

/// A link being made: from a port, to the target it would end at; by the
/// pointer (at `pointer`) or the keys.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Linking {
    from: End,
    target: Option<End>,
    keys: bool,
    pointer: Point,
}

/// What the picker picks: Inputs (board 7), Listen outputs (board 17), a
/// Cable's apps (board 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Picking {
    Input,
    Listen,
    CableFrom,
    CableTo,
}

/// Puts `rows` into `current` in place when the counts match, so the
/// window keeps the elements (and the focus) it made for them; else sets a
/// new model.
fn update<T: Clone + PartialEq + 'static>(
    current: &ModelRc<T>,
    rows: Vec<T>,
    set: impl FnOnce(ModelRc<T>),
) {
    if current.row_count() != rows.len() {
        set(ModelRc::new(VecModel::from(rows)));
        return;
    }
    for (i, row) in rows.into_iter().enumerate() {
        if current.row_data(i).as_ref() != Some(&row) {
            current.set_row_data(i, row);
        }
    }
}

impl App {
    /// juncd's latest snapshot, `None` while it is away.
    pub fn received(&self) -> Option<&Describe> {
        self.received.as_ref()
    }

    /// juncd's new snapshot, or `None` while it is away.
    pub fn update(&mut self, describe: Option<Describe>) {
        // Board 20: PipeWire went away; doctor says what is wrong.
        let waiting = |d: &Option<Describe>| {
            d.as_ref()
                .is_some_and(|d| d.state == "waiting_for_pipewire")
        };
        if waiting(&describe) && !waiting(&self.received) {
            self.recheck();
        }
        self.received.clone_from(&describe);
        if let Some(d) = &describe {
            self.check_updated(&d.daemon_version);
        }
        for j in describe.iter().flat_map(|d| &d.junctions) {
            let role = match j.default {
                DefaultRole::Input => "input",
                DefaultRole::Output => "output",
                DefaultRole::None => continue,
            };
            self.holders.insert(role.to_owned(), j.id.clone());
        }
        let describe = describe.map(|mut d| {
            d.junctions.extend(self.draft.iter().map(draft_view));
            d
        });
        // The row order before, so a deleted row's neighbour takes its place.
        let before: Vec<String> = self
            .sidebar
            .junctions
            .iter()
            .map(|r| r.id.clone())
            .collect();
        self.sidebar = state::snapshot(describe.as_ref());
        self.describe = describe;
        let ids: Vec<&str> = self
            .sidebar
            .junctions
            .iter()
            .map(|r| r.id.as_str())
            .collect();
        // A New Junction selects itself once juncd shows it.
        if let Some(before) = &self.creating
            && let Some(new) = ids.iter().find(|id| !before.iter().any(|b| b == *id))
        {
            self.selected = Some((*new).to_owned());
            self.creating = None;
            if let Some(w) = self.window.upgrade() {
                let view = w.global::<View>();
                view.set_created(view.get_created().wrapping_add(1));
            }
        }
        if self.selected.as_deref().is_none_or(|s| !ids.contains(&s)) {
            self.selected = neighbour(&before, self.selected.as_deref(), &ids)
                .or_else(|| ids.first().copied())
                .map(str::to_owned);
        }
        if let Some(file) = &self.state_file {
            let done = onboarding::done(file);
            let needed = onboarding::needed(done, self.describe.as_ref());
            if self.onboarding.is_none() && needed {
                self.set_step(Some(Step::Check));
            } else if self.onboarding.is_some() && !needed {
                // Set up meanwhile (the CLI, an agent): nothing to onboard.
                self.finish_onboarding();
            }
        }
        self.refresh();
    }

    /// Onboards on a first launch, remembering it in `file`
    /// ([`onboarding::state_file`]); decided with juncd's next snapshot.
    pub fn onboard_with(&mut self, file: PathBuf) {
        self.state_file = Some(file);
    }

    /// Shows onboarding at `step` (scenarios), or no onboarding.
    pub fn set_step(&mut self, step: Option<Step>) {
        let first = self.onboarding.is_none() && step == Some(Step::Check);
        self.onboarding = step;
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_onboarding(match step {
                None => 0,
                Some(Step::Check) => 1,
                Some(Step::Templates) => 2,
                Some(Step::Slots) => 3,
            });
        }
        if first {
            self.recheck();
        }
    }

    /// The onboarding step on screen.
    pub fn step(&self) -> Option<Step> {
        self.onboarding
    }

    fn finish_onboarding(&mut self) {
        if let Some(file) = &self.state_file
            && let Err(e) = onboarding::mark_done(file)
        {
            eprintln!("junc-gui: {}: {e}", file.display());
        }
        self.set_step(None);
    }

    fn recheck(&mut self) {
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_checking(true);
        }
        self.actions.send(Command::Check);
    }

    /// The system check's answer.
    pub fn set_checks(&mut self, rows: Vec<checks::Row>) {
        if let Some(w) = self.window.upgrade() {
            let view = w.global::<View>();
            view.set_checking(false);
            view.set_checks_passed(checks::passed(&rows));
            view.set_checks(ModelRc::new(VecModel::from(ui::checks(&rows))));
            // Board 20 shows the audio server and its session manager.
            let service: Vec<checks::Row> = rows
                .iter()
                .filter(|r| r.id == "pipewire" || r.id == "wireplumber")
                .cloned()
                .collect();
            view.set_service_checks(ModelRc::new(VecModel::from(ui::checks(&service))));
        }
        self.checks = rows;
    }
}

/// Asks the compositor to bring an open window forward (Open JUNC from
/// the tray or the launcher while the window is already shown):
/// `show()` alone does nothing then on Wayland. winit asks with an
/// xdg-activation token; on X11 it raises the window. Hyprland 0.57 lets
/// a token activate only when it carries a serial of the app's own recent
/// input, and a click in the tray is the shell's (Quickshell passes no
/// token on), so there the window was only marked urgent and the user
/// stayed on their workspace (owner, 2026-12-12). Under Hyprland JUNC
/// also asks Hyprland itself to focus its window, which switches to the
/// window's workspace. No-op without winit (testing backend).
fn bring_forward(w: &slint::Window) {
    use slint::winit_030::WinitWindowAccessor;
    use slint::winit_030::winit::window::UserAttentionType;
    w.with_winit_window(|ww| {
        ww.request_user_attention(Some(UserAttentionType::Informational));
        ww.focus_window();
        if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
            let _ = std::thread::Builder::new()
                .name("junc-focus".into())
                .spawn(|| hyprland_focus(std::process::id()));
        }
    });
}

/// `hyprctl dispatch` lines that focus the window of process `pid`:
/// Hyprland 0.57's Lua dispatcher, then the older `focuswindow`.
fn hyprland_focus_commands(pid: u32) -> [String; 2] {
    [
        format!("hl.dsp.focus({{ window = \"pid:{pid}\" }})"),
        format!("focuswindow pid:{pid}"),
    ]
}

/// Asks Hyprland to focus `pid`'s window; the older syntax only when the
/// newer one is not understood. Failures are ignored.
fn hyprland_focus(pid: u32) {
    for cmd in hyprland_focus_commands(pid) {
        let Ok(out) = std::process::Command::new("hyprctl")
            .args(["dispatch", &cmd])
            .stdin(std::process::Stdio::null())
            .output()
        else {
            return;
        };
        let text = String::from_utf8_lossy(&out.stdout);
        if out.status.success() && !text.starts_with("error") {
            return;
        }
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<RefCell<App>>>> = const { RefCell::new(None) };
}

/// Makes `app` the one [`update_current`] reaches (GUI thread).
pub fn set_current(app: &Rc<RefCell<App>>) {
    CURRENT.with(|c| *c.borrow_mut() = Some(app.clone()));
}

/// The controller [`set_current`] made current (GUI thread).
pub fn current() -> Option<Rc<RefCell<App>>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Gives the current controller juncd's new snapshot; call it on the GUI
/// thread (`slint::invoke_from_event_loop` from others).
pub fn update_current(describe: Option<Describe>) {
    let app = CURRENT.with(|c| c.borrow().clone());
    if let Some(a) = app {
        a.borrow_mut().update(describe);
    }
}

/// What switches the window between the Omarchy and the built-in theme.
type ThemeSwitch = Box<dyn Fn(bool)>;

thread_local! {
    /// Set by `main`; scenarios have none.
    static THEME: RefCell<Option<ThemeSwitch>> = const { RefCell::new(None) };
}

/// Sets what Follow Omarchy theme calls (GUI thread).
pub fn set_theme_switch(f: ThemeSwitch) {
    THEME.with(|t| *t.borrow_mut() = Some(f));
}

/// A count for the window.
fn count(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// What applies a language choice (set by `main`: it also follows
/// Omarchy's file); without it the choice is applied as it is.
type LanguageSwitch = Box<dyn Fn(Option<String>)>;

thread_local! {
    static LANGUAGE: RefCell<Option<LanguageSwitch>> = const { RefCell::new(None) };
}

/// Sets what a language choice in Settings calls (GUI thread).
pub fn set_language_switch(f: LanguageSwitch) {
    LANGUAGE.with(|l| *l.borrow_mut() = Some(f));
}

/// What starts the tray; `None` when the shell shows none.
type TrayStart = Box<dyn Fn() -> Option<crate::tray::Tray>>;

thread_local! {
    /// Set by `main`; scenarios and tests have none.
    static TRAY: RefCell<Option<TrayStart>> = const { RefCell::new(None) };
}

/// Sets what Show icon in tray calls to start the tray (GUI thread).
pub fn set_tray_start(f: TrayStart) {
    TRAY.with(|t| *t.borrow_mut() = Some(f));
}

/// Whether the current controller has an icon in the tray (GUI thread).
pub fn has_tray_current() -> bool {
    CURRENT.with(|c| {
        c.borrow()
            .as_ref()
            .is_some_and(|a| a.try_borrow().is_ok_and(|a| a.has_tray()))
    })
}

/// Gives the current controller a click in the tray's menu.
pub fn tray_current(e: &crate::tray::Event) {
    let app = CURRENT.with(|c| c.borrow().clone());
    if let Some(a) = app {
        a.borrow_mut().tray_event(e);
    }
}

/// Gives the current controller doctor's findings (board 42).
pub fn findings_current(rows: Vec<checks::Finding>) {
    let app = CURRENT.with(|c| c.borrow().clone());
    if let Some(a) = app {
        a.borrow_mut().set_findings(rows);
    }
}

/// Gives the current controller the bug report's text (board 41).
pub fn report_current(text: String) {
    let app = CURRENT.with(|c| c.borrow().clone());
    if let Some(a) = app {
        a.borrow_mut().set_report(text);
    }
}

/// Gives the current controller what exporting a preset came to.
pub fn exported_current(result: Result<String, String>) {
    let app = CURRENT.with(|c| c.borrow().clone());
    if let Some(a) = app {
        a.borrow_mut().exported(result);
    }
}

/// Gives the current controller what juncd found to import.
pub fn importables_current(found: &[junc_core::import::Importable]) {
    let app = CURRENT.with(|c| c.borrow().clone());
    if let Some(a) = app {
        a.borrow_mut().set_importables(found);
    }
}

/// Gives the current controller what systemd says of Start at login.
pub fn service_current(enabled: Option<bool>) {
    let app = CURRENT.with(|c| c.borrow().clone());
    if let Some(a) = app {
        a.borrow_mut().set_service(enabled);
    }
}

/// Gives the current controller the system check's answer (GUI thread).
pub fn checks_current(rows: Vec<checks::Row>) {
    let app = CURRENT.with(|c| c.borrow().clone());
    if let Some(a) = app {
        a.borrow_mut().set_checks(rows);
    }
}

/// Shows the current controller again, after a language change.
pub fn refresh_current() {
    let app = CURRENT.with(|c| c.borrow().clone());
    if let Some(a) = app
        && let Ok(mut a) = a.try_borrow_mut()
    {
        a.refresh();
    }
}

/// Board 22's list of what goes with a Junction, and what stays, in the
/// UI language.
fn removal_words(words: &Words, r: &main_view::Removal) -> (Vec<SharedString>, SharedString) {
    let count = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
    let bus = r
        .bus
        .iter()
        .map(|&(first, stereo)| {
            if stereo {
                words.invoke_bus_pair(i32::from(first))
            } else {
                words.invoke_bus_channel(i32::from(first))
            }
        })
        .reduce(|a, b| words.invoke_list_comma(a, b))
        .unwrap_or_default();
    let lines = vec![
        words.invoke_inputs_links(count(r.inputs), count(r.links)),
        words.invoke_bus_listens(bus, count(r.listens)),
    ];
    let names: Vec<SharedString> = r.names.iter().map(|n| n.as_str().into()).collect();
    let note = if names.is_empty() {
        SharedString::new()
    } else {
        words.invoke_keep_playing(join(words, &names), count(names.len()))
    };
    (lines, note)
}

/// "a, b and c" in the UI language.
fn join(words: &Words, items: &[SharedString]) -> SharedString {
    match items {
        [] => SharedString::new(),
        [one] => one.clone(),
        [rest @ .., before, last] => {
            let head = rest.iter().fold(None::<SharedString>, |acc, x| {
                Some(acc.map_or_else(|| x.clone(), |a| words.invoke_list_comma(a, x.clone())))
            });
            let before = head.map_or_else(
                || before.clone(),
                |h| words.invoke_list_comma(h, before.clone()),
            );
            words.invoke_list_and(before, last.clone())
        }
    }
}

/// Gives the current controller a notice from juncd (GUI thread).
pub fn notice_current(kind: &str, body: &str) {
    let app = CURRENT.with(|c| c.borrow().clone());
    if let Some(a) = app {
        a.borrow_mut().notice(kind, body);
    }
}

/// The row that takes a gone row's place: the next one still shown, else
/// the one before it (owner, 2026-12-01: Del, Enter, Del … down the list).
fn neighbour<'a>(before: &[String], gone: Option<&str>, now: &[&'a str]) -> Option<&'a str> {
    let at = before.iter().position(|b| Some(b.as_str()) == gone)?;
    let still = |b: &String| now.iter().copied().find(|n| *n == b.as_str());
    before[at + 1..]
        .iter()
        .find_map(still)
        .or_else(|| before[..at].iter().rev().find_map(still))
}

/// "Inputs 5–6" or "Input 5": the JACK app's inputs that hear a Junction.
fn jack_inputs_word(words: &Words<'_>, inputs: &[u8]) -> SharedString {
    let text = main_view::inputs_text(inputs);
    if inputs.len() == 1 {
        words.invoke_jack_input(text.into())
    } else {
        words.invoke_jack_inputs(text.into())
    }
}

#[cfg(test)]
mod focus_tests {
    #[test]
    fn hyprland_is_asked_in_both_syntaxes() {
        let [lua, old] = super::hyprland_focus_commands(42);
        assert_eq!(lua, r#"hl.dsp.focus({ window = "pid:42" })"#);
        assert_eq!(old, "focuswindow pid:42");
    }
}
