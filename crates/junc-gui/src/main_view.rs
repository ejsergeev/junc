// SPDX-License-Identifier: GPL-3.0-or-later

//! The Main screen's model (architecture §7.2, §7.3; design boards 1–6):
//! the selected Junction as cards in three columns and the links between
//! their ports, computed from juncd's `Describe`. Plain data without UI
//! text: the window formats counts and channel labels through its own
//! translations, so this is tested without a window and in any language.

use junc_core::edit::{LinkRef, Part};
use junc_core::model::{DefaultRole, Kind, Match};
use junc_core::plan::{default_map, gain_node_name, listen_node_name};
use junc_ipc::view::{Describe, InputView, JunctionView, ListenView, State};

/// What a card shows next to its title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// A music or media player.
    Music,
    /// A web browser.
    Browser,
    /// A chat or call app.
    Chat,
    /// A recorder or streaming app (OBS).
    Recorder,
    /// Any other app.
    App,
    /// A hardware input.
    Mic,
    /// A Bluetooth headset's mic.
    Headset,
    /// What a sink plays.
    Monitor,
    /// Another Junction.
    Junction,
    /// Another Junction that is a Cable.
    Cable,
    /// An output device.
    Speaker,
    /// A screen's output (HDMI, DisplayPort).
    Screen,
    /// "Select application…": the launcher's apps.
    Folder,
}

impl Icon {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Music => "music",
            Self::Browser => "browser",
            Self::Chat => "chat",
            Self::Recorder => "recorder",
            Self::App => "app",
            Self::Mic => "mic",
            Self::Headset => "headset",
            Self::Monitor => "monitor",
            Self::Junction => "junction",
            Self::Cable => "cable",
            Self::Speaker => "speaker",
            Self::Screen => "screen",
            Self::Folder => "folder",
        }
    }

    /// An app's icon: its card has app Options (board 15).
    pub fn is_app(self) -> bool {
        matches!(
            self,
            Self::Music | Self::Browser | Self::Chat | Self::Recorder | Self::App
        )
    }
}

/// A card's state beyond on and off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardState {
    Ok,
    /// A device Input or a Listen output whose device is away.
    Offline,
    /// An app Input whose app is not running.
    NotRunning,
}

impl CardState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Offline => "offline",
            Self::NotRunning => "not-running",
        }
    }
}

/// One channel row: its number (1-based) and position letter, and what its
/// meter listens to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    pub number: u8,
    /// `L`, `R` or empty.
    pub position: &'static str,
    /// `node.name` whose output port `number - 1` the meter reads.
    pub meter_node: String,
}

/// An Input or Listen card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub id: String,
    pub title: String,
    pub icon: Icon,
    pub enabled: bool,
    pub state: CardState,
    pub exclusive: bool,
    pub volume: u16,
    pub channels: Vec<Channel>,
    /// More than eight channels show in groups of eight (board 36); empty
    /// otherwise.
    pub groups: Vec<ChannelGroup>,
    /// The Input takes its card in Pro Audio (F15).
    pub pro_audio: bool,
    /// Its app also records from this Junction: what it plays comes back
    /// to it (V13).
    pub feedback: bool,
}

/// Channels `first`..=`last` of a card, shown open or as one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelGroup {
    pub first: u8,
    pub last: u8,
    pub expanded: bool,
}

/// Cards wider than this show their channels in groups (board 36).
pub const GROUP_ABOVE: usize = 8;

/// Groups of eight for `n` channels, the first open.
pub fn groups(n: usize) -> Vec<ChannelGroup> {
    if n <= GROUP_ABOVE {
        return Vec::new();
    }
    let n = u8::try_from(n).unwrap_or(u8::MAX);
    (1..=n)
        .step_by(GROUP_ABOVE)
        .enumerate()
        .map(|(i, first)| ChannelGroup {
            first,
            last: first.saturating_add(7).min(n),
            expanded: i == 0,
        })
        .collect()
}

/// A group of Bus channels: a stereo pair or a single channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusGroup {
    pub first: u8,
    pub channels: Vec<Channel>,
}

/// One end of a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Input card `card`, channel `ch` (1-based), its output port.
    Input {
        card: usize,
        ch: u8,
    },
    /// Bus channel `ch`, its input port (left) or output port (right).
    BusIn {
        ch: u8,
    },
    BusOut {
        ch: u8,
    },
    /// Listen card `card`, channel `ch`, its input port.
    Listen {
        card: usize,
        ch: u8,
    },
}

/// A link between two ports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub from: End,
    pub to: End,
    /// Drawn dashed: its Input is waiting for its device or app.
    pub offline: bool,
    /// The Input or Listen id and the pair as the config writes it, to
    /// unlink it.
    pub owner: String,
    pub pair: [u8; 2],
}

/// The Main screen of one Junction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Main {
    pub id: String,
    pub name: String,
    pub node: String,
    pub enabled: bool,
    pub default: DefaultRole,
    pub inputs: Vec<Card>,
    pub bus: Vec<BusGroup>,
    pub listens: Vec<Card>,
    pub links: Vec<Link>,
    /// Inputs that are apps, devices (anything else), off, offline,
    /// waiting for their app.
    pub apps: usize,
    pub devices: usize,
    pub off: usize,
    pub offline: usize,
    /// App Inputs that are on and wait for their app (board 23).
    pub waiting: usize,
}

/// Position letters for a node of `n` channels (stereo pairs read L, R).
fn position(n: u8, ch: u8) -> &'static str {
    match (n, ch) {
        (2, 1) => "L",
        (2, 2) => "R",
        _ => "",
    }
}

/// Music and media players: a note.
const MEDIA: &[&str] = &[
    "spotify",
    "rhythmbox",
    "lollypop",
    "elisa",
    "amberol",
    "clementine",
    "strawberry",
    "audacious",
    "mpv",
    "vlc",
    "cmus",
    "ncspot",
    "tidal-hifi",
    "deadbeef",
    "quodlibet",
    "cider",
    "youtube-music",
];

/// Web browsers: a globe.
const BROWSERS: &[&str] = &[
    "firefox",
    "chromium",
    "chrome",
    "google-chrome",
    "google chrome",
    "brave",
    "brave-browser",
    "zen",
    "zen-browser",
    "librewolf",
    "vivaldi",
    "epiphany",
    "web",
];

/// Chat and call apps: a speech bubble.
const CHAT: &[&str] = &[
    "discord",
    "vesktop",
    "webcord",
    "zoom",
    "slack",
    "telegram",
    "telegram-desktop",
    "signal",
    "signal-desktop",
    "teams",
    "teams-for-linux",
    "element",
    "element-desktop",
    "skype",
    "mumble",
];

/// Recorders and streaming apps: a record button.
const RECORDERS: &[&str] = &[
    "obs",
    "obs-studio",
    "audacity",
    "kooha",
    "gpu-screen-recorder",
    "simplescreenrecorder",
];

fn input_icon(i: &InputView) -> Icon {
    match_icon(&i.matcher)
}

/// The icon of an app by its binary or name, either may be empty; case
/// does not matter, and a suffix after "-", "_", "." or " " is ignored
/// ("firefox-bin", "obs-studio").
pub fn app_icon(binary: &str, app: &str) -> Icon {
    let names = [binary.to_lowercase(), app.to_lowercase()];
    let is = |list: &[&str]| {
        names.iter().filter(|n| !n.is_empty()).any(|n| {
            list.iter().any(|x| {
                n == x
                    || n.strip_prefix(x)
                        .is_some_and(|rest| rest.starts_with(['-', '_', '.', ' ']))
            })
        })
    };
    if is(MEDIA) {
        Icon::Music
    } else if is(BROWSERS) {
        Icon::Browser
    } else if is(CHAT) {
        Icon::Chat
    } else if is(RECORDERS) {
        Icon::Recorder
    } else {
        Icon::App
    }
}

/// The icon of a hardware input by its node name: a Bluetooth headset's
/// mic is a headset.
pub fn device_icon(node: &str) -> Icon {
    if node.starts_with("bluez_") {
        Icon::Headset
    } else {
        Icon::Mic
    }
}

/// The icon of what `m` takes audio from.
pub fn match_icon(m: &Match) -> Icon {
    if let Some(node) = &m.device {
        device_icon(node)
    } else if m.monitor.is_some() {
        Icon::Monitor
    } else if m.junction.is_some() {
        Icon::Junction
    } else {
        app_icon(
            m.binary.as_deref().unwrap_or(""),
            m.app.as_deref().unwrap_or(""),
        )
    }
}

/// The name people see: the config's, else what the matched node calls
/// itself, else the match.
fn input_title(d: &Describe, i: &InputView) -> String {
    if let Some(n) = i.name.as_ref().filter(|n| !n.is_empty()) {
        return n.clone();
    }
    let m = &i.matcher;
    if let Some(j) = &m.junction
        && let Some(v) = d.junctions.iter().find(|v| &v.id == j)
    {
        return v.name.clone();
    }
    // The node it matched, else one it would match (an Input that is off
    // matches nothing, but its app may well be there).
    let would = |c: &&junc_ipc::view::Candidate| {
        m.binary.is_some() && c.binary == m.binary
            || m.app.is_some() && c.app == m.app
            || m.device.as_ref() == Some(&c.node)
            || m.node.as_ref() == Some(&c.node)
    };
    if let Some(c) = i
        .matched
        .first()
        .and_then(|n| d.candidates.iter().find(|c| &c.node == n))
        .or_else(|| d.candidates.iter().find(would))
    {
        if let Some(app) = crate::app_name::display(c.app.as_deref(), c.binary.as_deref()) {
            return app;
        }
        if !c.description.is_empty() {
            return c.description.clone();
        }
    }
    if let Some(sink) = &m.monitor
        && let Some(c) = d.candidates.iter().find(|c| &c.node == sink)
    {
        return c.description.clone();
    }
    // Shown as it is while its app runs: "PipeWire ALSA [cliamp]" is
    // cliamp, a binary is its launcher name (owner, 2026-12-01).
    crate::app_name::display(m.app.as_deref(), m.binary.as_deref())
        .or_else(|| m.binary.as_deref().map(app_word))
        .or_else(|| m.device.as_deref().map(device_word))
        .or_else(|| m.monitor.clone())
        .or_else(|| m.node.clone())
        .or_else(|| m.role.clone())
        .unwrap_or_else(|| i.id.clone())
}

/// A device's node or card name as words, for an Input whose device is
/// away and that has no name of its own: "alsa_card.usb-Native_Instruments_
/// Komplete_Audio_2_FFFFFFFF-00" → "Native Instruments Komplete Audio 2".
fn device_word(node: &str) -> String {
    let mut s = node;
    for prefix in [
        "alsa_card.",
        "alsa_input.",
        "alsa_output.",
        "bluez_card.",
        "bluez_input.",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
    }
    for bus in ["usb-", "pci-", "platform-"] {
        if let Some(rest) = s.strip_prefix(bus) {
            s = rest;
            break;
        }
    }
    // The profile or port after the device: ".analog-stereo", ".pro-input-0".
    if let Some((device, _)) = s.split_once('.') {
        s = device;
    }
    // The USB interface number and the serial: "_FFFFFFFF-00".
    if let Some((device, n)) = s.rsplit_once('-')
        && n.chars().all(|c| c.is_ascii_digit())
    {
        s = device;
    }
    if let Some((device, serial)) = s.rsplit_once('_')
        && (serial.len() >= 4
            && serial
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
            || serial.len() >= 6
                && serial
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                && serial.chars().any(|c| c.is_ascii_digit()))
    {
        s = device;
    }
    let words = s.replace('_', " ");
    if words.trim().is_empty() {
        node.to_owned()
    } else {
        words.trim().to_owned()
    }
}

fn listen_title(d: &Describe, l: &ListenView) -> String {
    let node = if l.target == "default" {
        d.defaults.output.as_deref()
    } else {
        Some(l.target.as_str())
    };
    node.and_then(|n| d.candidates.iter().find(|c| c.node == n))
        .map(|c| c.description.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| l.target.clone())
}

/// Channels of a card from the links in use; two while unknown.
/// The highest channel on `side` of `links` and `suppressed`, 0 for none.
fn width(links: &[[u8; 2]], suppressed: &[[u8; 2]], side: usize) -> u8 {
    links
        .iter()
        .chain(suppressed)
        .map(|p| p[side])
        .max()
        .unwrap_or(0)
}

fn channels(n: u8, node: &str) -> Vec<Channel> {
    (1..=n)
        .map(|ch| Channel {
            number: ch,
            position: position(n, ch),
            meter_node: node.to_owned(),
        })
        .collect()
}

fn bus(j: &JunctionView) -> Vec<BusGroup> {
    let mut out = Vec::new();
    let mut first = 1u8;
    while first <= j.channels {
        let n = if first < j.channels { 2 } else { 1 };
        out.push(BusGroup {
            first,
            channels: (first..first + n)
                .map(|ch| Channel {
                    number: ch,
                    position: if n == 2 {
                        position(2, ch - first + 1)
                    } else {
                        ""
                    },
                    meter_node: j.node.clone(),
                })
                .collect(),
        });
        first = first.saturating_add(n);
        if first == 0 {
            break;
        }
    }
    out
}

fn is_app(i: &InputView) -> bool {
    i.matcher.device.is_none() && i.matcher.monitor.is_none() && i.matcher.junction.is_none()
}

/// Channels of an Input's source: as matched now, or stereo for an app
/// that is not running.
fn source_channels(i: &InputView) -> u8 {
    match i.channels {
        0 if is_app(i) => 2,
        n => n,
    }
}

/// The links an Input card shows, and that an edit starts from: the ones
/// in use, or while nothing is matched (an app not running) the default
/// mapping of a stereo source, as drawn. Linking one channel then keeps
/// the other's link.
pub fn input_links(j: &JunctionView, i: &InputView) -> Vec<[u8; 2]> {
    if i.links.is_empty() && !i.custom_links {
        default_map(
            usize::from(source_channels(i).max(2)),
            usize::from(j.channels),
        )
    } else {
        i.links.clone()
    }
}

fn input_card(d: &Describe, j: &JunctionView, i: &InputView) -> Card {
    let is_app = is_app(i);
    let state = match i.status {
        State::Waiting if is_app => CardState::NotRunning,
        State::Waiting => CardState::Offline,
        _ => CardState::Ok,
    };
    let links = input_links(j, i);
    // A card the Input takes whole (Pro Audio) has as many channels as
    // its capture side, linked or not (board 36).
    let card_width = i
        .matcher
        .device
        .as_ref()
        .and_then(|name| d.devices.iter().find(|dev| &dev.name == name))
        .map_or(0, |dev| u8::try_from(dev.input_channels).unwrap_or(u8::MAX));
    // Every channel of the source, linked or not: linking one channel of a
    // stereo app must not hide the other.
    // Nothing known at all (a device away, its links removed): stereo, so
    // the card still has channels to link.
    let n = match width(&links, &i.suppressed, 0)
        .max(card_width)
        .max(source_channels(i))
    {
        0 => 2,
        n => n,
    };
    Card {
        id: i.id.clone(),
        title: input_title(d, i),
        icon: input_icon(i),
        enabled: i.enabled,
        state,
        exclusive: i.exclusive,
        volume: i.volume,
        channels: channels(n, &gain_node_name(&j.id, &i.id)),
        groups: groups(usize::from(n)),
        pro_audio: i.matcher.profile.as_deref() == Some(junc_core::proaudio::PRO_AUDIO),
        feedback: i.feedback,
    }
}

fn listen_card(d: &Describe, j: &JunctionView, l: &ListenView) -> Card {
    Card {
        id: l.id.clone(),
        title: listen_title(d, l),
        icon: Icon::Speaker,
        enabled: l.enabled,
        state: if l.status == State::Waiting {
            CardState::Offline
        } else {
            CardState::Ok
        },
        exclusive: false,
        volume: l.volume,
        channels: channels(
            // An output not known yet draws as stereo.
            match width(&l.links, &l.suppressed, 1).max(l.channels) {
                0 => 2,
                n => n,
            },
            &listen_node_name(&j.id, &l.id),
        ),
        groups: Vec::new(),
        pro_audio: false,
        feedback: false,
    }
}

/// The Main screen of Junction `id`, or `None` if it is not in `d`.
pub fn main(d: &Describe, id: &str) -> Option<Main> {
    let j = d.junctions.iter().find(|j| j.id == id)?;
    let inputs: Vec<Card> = j.inputs.iter().map(|i| input_card(d, j, i)).collect();
    let listens: Vec<Card> = j.listens.iter().map(|l| listen_card(d, j, l)).collect();
    let mut links = Vec::new();
    // Off, the Junction carries nothing: no links (board 18).
    for (card, i) in j.inputs.iter().enumerate().filter(|_| j.enabled) {
        if !i.enabled {
            continue;
        }
        let waiting = i.status == State::Waiting;
        let pairs = if i.links.is_empty() && waiting && !i.custom_links {
            default_map(2, usize::from(j.channels))
        } else {
            i.links.clone()
        };
        for p in pairs.iter().filter(|p| !i.suppressed.contains(p)) {
            links.push(Link {
                from: End::Input { card, ch: p[0] },
                to: End::BusIn { ch: p[1] },
                offline: waiting,
                owner: i.id.clone(),
                pair: *p,
            });
        }
    }
    for (card, l) in j.listens.iter().enumerate().filter(|_| j.enabled) {
        if !l.enabled {
            continue;
        }
        for p in l.links.iter().filter(|p| !l.suppressed.contains(p)) {
            links.push(Link {
                from: End::BusOut { ch: p[0] },
                to: End::Listen { card, ch: p[1] },
                offline: l.status == State::Waiting,
                owner: l.id.clone(),
                pair: *p,
            });
        }
    }
    let apps = inputs.iter().filter(|c| c.icon.is_app()).count();
    Some(Main {
        id: j.id.clone(),
        name: j.name.clone(),
        node: j.node.clone(),
        enabled: j.enabled,
        default: j.default,
        apps,
        devices: inputs.len() - apps,
        off: inputs.iter().filter(|c| !c.enabled).count(),
        offline: inputs
            .iter()
            .filter(|c| c.enabled && c.state == CardState::Offline)
            .count(),
        waiting: inputs
            .iter()
            .filter(|c| c.enabled && c.state == CardState::NotRunning)
            .count(),
        inputs,
        bus: bus(j),
        listens,
        links,
    })
}

/// What a Cable's screen (board 12) shows beyond its Main model: the app
/// it delivers to, and its own master volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CableTo {
    /// The app's name, else what the config matches.
    pub name: String,
    /// The app is running and hears the Cable.
    pub running: bool,
    /// A JACK app: the inputs that hear the Cable.
    pub inputs: Vec<u8>,
    pub volume: u16,
    /// The app's kind.
    pub icon: Icon,
}

/// An app's name from its binary while it is not running (board 23:
/// "spotify" reads "Spotify").
pub(crate) fn app_word(binary: &str) -> String {
    let mut c = binary.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// The app Junction `id` delivers to, when it is a Cable.
pub fn cable_to(d: &Describe, id: &str) -> Option<CableTo> {
    let j = d.junctions.iter().find(|j| j.id == id)?;
    if j.kind != Kind::Cable {
        return None;
    }
    // A draft Cable (board 27) may have no app yet: no name.
    let live = |to: &Match| {
        d.candidates
            .iter()
            .filter(|c| c.kind == "app_capture" || !c.inputs.is_empty())
            .find(|c| same_app(to, c))
    };
    let name = j
        .cable_to
        .as_ref()
        .and_then(|to| {
            live(to)
                .and_then(|c| crate::app_name::display(c.app.as_deref(), c.binary.as_deref()))
                .or_else(|| to.app.clone())
                .or_else(|| to.binary.as_deref().map(app_word))
        })
        .unwrap_or_default();
    let inputs = j
        .cable_to
        .as_ref()
        .map(|to| named_inputs(to, live(to), j.channels))
        .unwrap_or_default();
    let icon = j.cable_to.as_ref().map_or(Icon::App, match_icon);
    Some(CableTo {
        name,
        inputs,
        running: j.cable_target == Some(State::Active),
        volume: j.volume,
        icon,
    })
}

/// V12: an app the Default menu offers to record from a Junction whatever
/// microphone it picked (`mic_for`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicApp {
    /// What the config stores for it.
    pub matcher: Match,
    /// The app's name.
    pub name: String,
    /// This Junction is its microphone.
    pub on: bool,
    /// It records now.
    pub recording: bool,
    /// The other Junction it records from, by name.
    pub elsewhere: Option<String>,
    /// A JACK app: the inputs that hear the Junction.
    pub inputs: Vec<u8>,
}

fn same_app(m: &Match, c: &junc_ipc::view::Candidate) -> bool {
    // A JACK app has no binary: `junc mic-for add reaper` finds it by name.
    let named = |w: &str| c.app.as_ref().is_some_and(|a| a.eq_ignore_ascii_case(w));
    match (&m.binary, &m.app) {
        (Some(b), _) => c.binary.as_ref() == Some(b) || (c.binary.is_none() && named(b)),
        (None, Some(a)) => named(a),
        _ => false,
    }
}

/// The inputs of JACK app `c` a `width`-channel Junction takes when
/// picked: the first `width` in a row that nothing else links into (the
/// app links its first ones to the sound card itself); short of that, the
/// free ones from the first free one, up to `width`; with none free, its
/// first ones. `None` for an app that is not a JACK app.
pub fn free_inputs(c: &junc_ipc::view::Candidate, width: u8) -> Option<Vec<u8>> {
    if c.inputs.is_empty() {
        return None;
    }
    let width = usize::from(width.max(1)).min(c.inputs.len());
    let numbers = |i: &[junc_ipc::view::JackInput]| i.iter().map(|i| i.number).collect();
    if let Some(run) = c.inputs.windows(width).find(|w| w.iter().all(|i| !i.used)) {
        return Some(numbers(run));
    }
    let free: Vec<u8> = c
        .inputs
        .iter()
        .skip_while(|i| i.used)
        .take_while(|i| !i.used)
        .take(width)
        .map(|i| i.number)
        .collect();
    Some(if free.is_empty() {
        numbers(&c.inputs[..width])
    } else {
        free
    })
}

/// The inputs a JACK app's `mic_for` entry or Cable target names, or by
/// default its first ones as juncd links them. Empty for other apps.
pub fn named_inputs(m: &Match, c: Option<&junc_ipc::view::Candidate>, width: u8) -> Vec<u8> {
    match (&m.inputs, c) {
        (Some(i), _) => i.clone(),
        (None, Some(c)) if !c.inputs.is_empty() => c
            .inputs
            .iter()
            .take(usize::from(width.max(1)))
            .map(|i| i.number)
            .collect(),
        _ => Vec::new(),
    }
}

/// "5–6", "5, 7" or "5": input numbers as the window shows them.
pub fn inputs_text(inputs: &[u8]) -> String {
    let run = inputs.windows(2).all(|w| w[1] == w[0] + 1);
    match inputs {
        [] => String::new(),
        [one] => one.to_string(),
        [first, .., last] if run => format!("{first}–{last}"),
        _ => inputs
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// The apps Junction `id`'s Default menu lists: its own `mic_for` apps,
/// then every other app recording now (by binary, once each), in name
/// order. A Cable has none.
pub fn mic_apps(d: &Describe, id: &str) -> Vec<MicApp> {
    let Some(j) = d.junctions.iter().find(|j| j.id == id) else {
        return Vec::new();
    };
    if j.kind == Kind::Cable {
        return Vec::new();
    }
    let recording: Vec<&junc_ipc::view::Candidate> = d
        .candidates
        .iter()
        .filter(|c| {
            (c.kind == "app_capture" || !c.inputs.is_empty())
                && c.binary.as_deref() != Some("junc-gui")
        })
        .collect();
    let width = j.channels;
    let name_of = |m: &Match| {
        recording
            .iter()
            .find(|c| same_app(m, c))
            .and_then(|c| crate::app_name::display(c.app.as_deref(), c.binary.as_deref()))
            .or_else(|| crate::app_name::display(m.app.as_deref(), m.binary.as_deref()))
            .or_else(|| m.binary.as_deref().map(app_word))
            .unwrap_or_default()
    };
    let owner = |m: &Match| {
        d.junctions
            .iter()
            .find(|o| o.id != j.id && o.mic_for.iter().any(|v| v.matcher.same_app(m)))
            .map(|o| o.name.clone())
    };
    let mut out: Vec<MicApp> = j
        .mic_for
        .iter()
        .map(|m| {
            let live = recording.iter().find(|c| same_app(&m.matcher, c));
            MicApp {
                matcher: m.matcher.clone(),
                name: name_of(&m.matcher),
                on: true,
                recording: live.is_some(),
                elsewhere: None,
                inputs: named_inputs(&m.matcher, live.copied(), width),
            }
        })
        .collect();
    let mut others: Vec<MicApp> = Vec::new();
    for c in &recording {
        // A JACK app (a DAW) picks its inputs itself, as on a Mac: the menu
        // names the Junction's JACK input instead ([`jack_apps`]). One
        // already in `mic_for` (by the CLI) stays above, to uncheck.
        let m = match (&c.binary, &c.app) {
            (Some(binary), _) if c.inputs.is_empty() => Match {
                binary: Some(binary.clone()),
                ..Match::default()
            },
            _ => continue,
        };
        if out.iter().chain(&others).any(|a| same_app(&a.matcher, c)) {
            continue;
        }
        others.push(MicApp {
            name: name_of(&m),
            elsewhere: owner(&m),
            inputs: m.inputs.clone().unwrap_or_default(),
            matcher: m,
            on: false,
            recording: true,
        });
    }
    others.sort_by_key(|a| a.name.to_lowercase());
    out.extend(others);
    out
}

/// The JACK apps (DAWs such as REAPER) running now, by name, for the
/// Default menu's hint of Junction `id`: they pick "JUNC <name>" as an
/// input themselves. None for a Cable or one already in its `mic_for`.
pub fn jack_apps(d: &Describe, id: &str) -> Vec<String> {
    let Some(j) = d.junctions.iter().find(|j| j.id == id) else {
        return Vec::new();
    };
    if j.kind == Kind::Cable {
        return Vec::new();
    }
    let mut out: Vec<String> = d
        .candidates
        .iter()
        .filter(|c| !c.inputs.is_empty())
        .filter(|c| !j.mic_for.iter().any(|m| same_app(&m.matcher, c)))
        .filter_map(|c| c.app.clone().or_else(|| c.binary.clone()))
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    out.dedup();
    out
}

/// Per channel of Input card `card`: the Bus channel it feeds (the first,
/// when several), 0 for none (Input Options, board 15).
pub fn feeds(m: &Main, card: usize) -> Vec<i32> {
    let Some(c) = m.inputs.get(card) else {
        return Vec::new();
    };
    c.channels
        .iter()
        .map(|ch| {
            m.links
                .iter()
                .find_map(|l| match (l.from, l.to) {
                    (End::Input { card: k, ch: n }, End::BusIn { ch: b })
                        if k == card && n == ch.number =>
                    {
                        Some(i32::from(b))
                    }
                    _ => None,
                })
                .unwrap_or(0)
        })
        .collect()
}

impl Main {
    /// Nodes the column meters read, without repeats.
    pub fn metered(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let all = self
            .inputs
            .iter()
            .chain(&self.listens)
            .flat_map(|c| &c.channels)
            .chain(self.bus.iter().flat_map(|g| &g.channels));
        for ch in all {
            if !out.contains(&ch.meter_node) {
                out.push(ch.meter_node.clone());
            }
        }
        out
    }
}

/// What deleting a Junction removes with it (board 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal {
    pub inputs: usize,
    pub links: usize,
    /// Bus groups: first channel, stereo.
    pub bus: Vec<(u8, bool)>,
    pub listens: usize,
    /// Its Inputs' names: they keep playing as before.
    pub names: Vec<String>,
}

/// What deleting `m` removes.
pub fn removal(m: &Main) -> Removal {
    Removal {
        inputs: m.inputs.len(),
        links: m.links.len(),
        bus: m
            .bus
            .iter()
            .map(|g| (g.first, g.channels.len() == 2))
            .collect(),
        listens: m.listens.len(),
        names: m.inputs.iter().map(|c| c.title.clone()).collect(),
    }
}

/// The two ends of a link juncd reported as removed by another tool
/// (board 39), from its reference: `in/<input>/<a>-><b>` (an Input
/// channel into a Bus channel) or `listen/<id>/<a>-><b>` (a Bus channel
/// to a Listen output's). Names come from the cards; `None` for a
/// reference it cannot read.
pub fn link_ends(m: &Main, reference: &str) -> Option<(String, u8, u8)> {
    let LinkRef { part, pair: [a, b] } = reference.parse().ok()?;
    let (cards, id) = match &part {
        Part::Input(id) => (&m.inputs, id),
        Part::Listen(id) => (&m.listens, id),
    };
    let card = cards.iter().find(|c| &c.id == id)?;
    Some((card.title.clone(), a, b))
}

/// Whether reference `reference` is an Input's (else a Listen output's).
pub fn link_is_input(reference: &str) -> bool {
    matches!(
        reference.parse(),
        Ok(LinkRef {
            part: Part::Input(_),
            ..
        })
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden() -> Describe {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/golden/describe/full.json"
        ))
        .expect("golden");
        let v: serde_json::Value = serde_json::from_str(&text).expect("json");
        serde_json::from_value(v["data"].clone()).expect("describe")
    }

    #[test]
    fn cards_follow_the_config_and_the_links_in_use() {
        let m = main(&golden(), "virtual-mic-for-zoom").expect("junction");
        let titles: Vec<&str> = m.inputs.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Spotify", "Soundux", "Generic USB Microphone"],
            "app name, binary, then the device in words as a last resort"
        );
        let icons: Vec<Icon> = m.inputs.iter().map(|c| c.icon).collect();
        assert_eq!(icons, [Icon::Music, Icon::App, Icon::Mic]);
        assert_eq!((m.apps, m.devices, m.off, m.offline), (2, 1, 0, 0));
        assert_eq!(
            m.inputs[2].channels.len(),
            1,
            "a mono mic linked to both sides"
        );
        assert_eq!(m.inputs[0].channels[1].position, "R");
        assert_eq!(
            m.inputs[0].channels[0].meter_node,
            "junc.virtual_mic_for_zoom.in.spotify"
        );
        let groups: Vec<(u8, usize)> = m.bus.iter().map(|g| (g.first, g.channels.len())).collect();
        assert_eq!(groups, [(1, 2), (3, 2)]);
        assert_eq!(m.bus[1].channels[0].position, "L");
        let to_bus: Vec<(End, End)> = m
            .links
            .iter()
            .filter(|l| l.owner == "usb-mic")
            .map(|l| (l.from, l.to))
            .collect();
        assert_eq!(
            to_bus,
            [(End::Input { card: 2, ch: 1 }, End::BusIn { ch: 1 })],
            "1 → 2 was removed by another tool and left so (suppressed)"
        );
        assert!(
            m.links
                .iter()
                .any(|l| l.from == End::BusOut { ch: 2 } && l.to == End::Listen { card: 0, ch: 2 })
        );
        assert_eq!(
            m.metered(),
            [
                "junc.virtual_mic_for_zoom.in.spotify",
                "junc.virtual_mic_for_zoom.in.soundux",
                "junc.virtual_mic_for_zoom.in.usb_mic",
                "junc.virtual_mic_for_zoom.listen.builtin",
                "junc.virtual_mic_for_zoom"
            ]
        );
        assert!(main(&golden(), "nope").is_none());
    }

    #[test]
    fn deleting_removes_its_inputs_links_bus_and_listens() {
        let m = main(&golden(), "virtual-mic-for-zoom").expect("junction");
        let r = removal(&m);
        assert_eq!((r.inputs, r.links, r.listens), (3, m.links.len(), 1));
        assert_eq!(r.bus, [(1, true), (3, true)]);
        assert_eq!(r.names[0], "Spotify");
    }

    #[test]
    fn off_and_waiting_inputs_show_as_such() {
        let mut d = golden();
        let j = &mut d.junctions[0];
        j.inputs[1].enabled = false;
        j.inputs[2].status = State::Waiting;
        j.inputs[2].links.clear();
        j.inputs[2].custom_links = false;
        j.inputs[2].name = Some("USB Microphone".into());
        j.inputs[0].status = State::Waiting;
        let m = main(&d, "virtual-mic-for-zoom").expect("junction");
        assert_eq!(m.inputs[2].title, "USB Microphone");
        assert_eq!(m.inputs[2].state, CardState::Offline);
        assert_eq!(m.inputs[0].state, CardState::NotRunning);
        assert_eq!((m.off, m.offline), (1, 1));
        assert!(
            m.links.iter().all(|l| l.owner != "soundux"),
            "an Input that is off draws no links"
        );
        let mic: Vec<&Link> = m.links.iter().filter(|l| l.owner == "usb-mic").collect();
        assert_eq!(mic.len(), 2, "waiting: the default stereo mapping, dashed");
        assert!(mic.iter().all(|l| l.offline));
    }

    #[test]
    fn an_unplugged_device_reads_as_words() {
        for (node, want) in [
            (
                "alsa_card.usb-Native_Instruments_Komplete_Audio_2_FFFFFFFF-00",
                "Native Instruments Komplete Audio 2",
            ),
            (
                "alsa_input.usb-Native_Instruments_Komplete_Audio_2_FFFFFFFF-00.analog-stereo",
                "Native Instruments Komplete Audio 2",
            ),
            (
                "alsa_input.usb-Focusrite_Scarlett_2i2_USB_Y8ABCDEF123456-00.pro-input-0",
                "Focusrite Scarlett 2i2 USB",
            ),
            ("omarchy_asahi_mic", "omarchy asahi mic"),
        ] {
            assert_eq!(device_word(node), want, "{node}");
        }
    }

    #[test]
    fn a_closed_alsa_plugin_app_keeps_its_own_name() {
        // cliamp's Input was stored as PipeWire's ALSA plugin names its
        // stream; with cliamp closed the card says "cliamp", as it did
        // while it played (owner, 2026-12-01).
        let mut d = golden();
        let i = &mut d.junctions[0].inputs[0];
        i.name = None;
        i.matched.clear();
        i.matcher = Match {
            app: Some("PipeWire ALSA [cliamp]".into()),
            ..Default::default()
        };
        let m = main(&d, "virtual-mic-for-zoom").expect("junction");
        assert_eq!(m.inputs[0].title, "cliamp");
    }

    fn reaper(used: &[u8]) -> junc_ipc::view::Candidate {
        junc_ipc::view::Candidate {
            node: "REAPER".into(),
            description: "REAPER".into(),
            kind: "app_playback".into(),
            app: Some("REAPER".into()),
            binary: None,
            bluetooth: None,
            inputs: (1..=6)
                .map(|number| junc_ipc::view::JackInput {
                    number,
                    name: format!("in{number}"),
                    used: used.contains(&number),
                })
                .collect(),
        }
    }

    /// Owner, 2026-12-13 ("as on a Mac"): a JACK app picks the Junction's
    /// JACK input itself; the menu names it instead of offering the app.
    /// One the CLI pinned (`inputs`) stays listed, to uncheck.
    #[test]
    fn a_jack_app_is_named_not_offered() {
        let mut d = golden();
        d.candidates.push(reaper(&[1, 2, 3, 4]));
        let id = "virtual-mic-for-zoom";
        let apps = mic_apps(&d, id);
        assert!(apps.iter().all(|a| a.name != "REAPER"), "{apps:?}");
        assert_eq!(jack_apps(&d, id), ["REAPER"]);
        assert_eq!(
            free_inputs(d.candidates.last().expect("REAPER"), 2),
            Some(vec![5, 6])
        );

        // Pinned by the CLI, the entry keeps the inputs it names.
        let j = d.junctions.iter_mut().find(|j| j.id == id).expect("j");
        j.mic_for.push(junc_ipc::view::MicForView {
            matcher: Match {
                app: Some("REAPER".into()),
                inputs: Some(vec![6]),
                ..Match::default()
            },
            status: State::Active,
            matched: vec!["REAPER".into()],
        });
        let apps = mic_apps(&d, id);
        let r: Vec<_> = apps.iter().filter(|a| a.name == "REAPER").collect();
        assert_eq!(r.len(), 1, "listed once");
        assert!(r[0].on && r[0].recording);
        assert_eq!(r[0].inputs, [6]);
        assert!(jack_apps(&d, id).is_empty(), "pinned: no hint");
    }

    #[test]
    fn inputs_read_as_a_run_or_a_list() {
        assert_eq!(inputs_text(&[5, 6]), "5–6");
        assert_eq!(inputs_text(&[3, 4, 5]), "3–5");
        assert_eq!(inputs_text(&[5, 7]), "5, 7");
        assert_eq!(inputs_text(&[5]), "5");
        // Every input taken: the first ones, as juncd links by default.
        assert_eq!(
            free_inputs(&reaper(&[1, 2, 3, 4, 5, 6]), 2),
            Some(vec![1, 2])
        );
        assert_eq!(free_inputs(&reaper(&[1, 3]), 2), Some(vec![4, 5]));
        assert_eq!(free_inputs(&reaper(&[1, 2, 3, 4]), 4), Some(vec![5, 6]));
        assert_eq!(free_inputs(&reaper(&[]), 8), Some((1..=6).collect()));
    }

    #[test]
    fn a_mono_mic_with_every_link_removed_stays_mono() {
        // Owner, 2026-12-02: a Bluetooth mic with both links deleted drew
        // as stereo, and as mono again once linked.
        let mut d = golden();
        let mic = &mut d.junctions[0].inputs[2];
        mic.channels = 1;
        mic.links.clear();
        mic.suppressed.clear();
        mic.custom_links = true;
        let m = main(&d, "virtual-mic-for-zoom").expect("junction");
        assert_eq!(m.inputs[2].channels.len(), 1);
        assert!(m.links.iter().all(|l| l.owner != "usb-mic"));
    }

    #[test]
    fn an_offline_device_with_every_link_removed_draws_no_wires() {
        // Owner, 2026-12-02: AirPods with no wires got dashed wires as
        // soon as they went back in the case.
        let mut d = golden();
        let mic = &mut d.junctions[0].inputs[2];
        mic.status = State::Waiting;
        mic.links.clear();
        mic.suppressed.clear();
        mic.custom_links = true;
        let m = main(&d, "virtual-mic-for-zoom").expect("junction");
        assert!(m.links.iter().all(|l| l.owner != "usb-mic"));
    }

    #[test]
    fn a_device_of_unknown_width_without_links_still_has_channels() {
        // Owner, 2026-12-02 (r718): AirPods with every link removed and
        // no source yet drew no channels, so nothing could be linked.
        let mut d = golden();
        let mic = &mut d.junctions[0].inputs[2];
        mic.channels = 0;
        mic.links.clear();
        mic.suppressed.clear();
        mic.custom_links = true;
        let m = main(&d, "virtual-mic-for-zoom").expect("junction");
        assert_eq!(m.inputs[2].channels.len(), 2);
    }

    #[test]
    fn an_off_junction_keeps_its_cards_but_draws_no_links() {
        let mut d = golden();
        d.junctions[0].enabled = false;
        let m = main(&d, "virtual-mic-for-zoom").expect("junction");
        assert!(!m.enabled);
        assert_eq!((m.inputs.len(), m.listens.len()), (3, 1));
        assert!(
            m.inputs.iter().all(|c| c.enabled),
            "its Inputs keep their switches"
        );
        assert!(m.links.is_empty(), "apps see silence: nothing is linked");
    }

    #[test]
    fn apps_get_the_icon_of_their_kind() {
        let cases = [
            ("firefox", "", Icon::Browser),
            ("firefox-bin", "Firefox", Icon::Browser),
            ("", "Google Chrome", Icon::Browser),
            ("zen-bin", "", Icon::Browser),
            ("Discord", "", Icon::Chat),
            ("", "Vesktop", Icon::Chat),
            ("telegram-desktop", "", Icon::Chat),
            ("obs", "OBS", Icon::Recorder),
            ("obs-studio", "", Icon::Recorder),
            ("spotify", "Spotify", Icon::Music),
            ("MPV", "", Icon::Music),
            ("soundux", "", Icon::App),
            ("zenity", "", Icon::App),
            ("obsidian", "", Icon::App),
            ("", "", Icon::App),
        ];
        for (binary, app, icon) in cases {
            assert_eq!(app_icon(binary, app), icon, "{binary:?} / {app:?}");
        }
        assert_eq!(device_icon("bluez_input.AA_BB.0"), Icon::Headset);
        assert_eq!(device_icon("alsa_input.usb-mic"), Icon::Mic);
    }
}
