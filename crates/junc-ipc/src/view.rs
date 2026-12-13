// SPDX-License-Identifier: GPL-3.0-or-later

//! JSON views shared by `Describe`, the Junction `View` property and
//! `junc … --json`. They combine user intent (the config) with what the
//! daemon sees (plan statuses, the graph). Field names are part of API v1:
//! add fields freely, never rename or remove them.

use junc_core::config;
use junc_core::diag::{Diagnostic, Location, Severity};
use junc_core::graph::{Direction, Graph, Node, NodeKind};
use junc_core::matcher::resolve_output;
use junc_core::model::{Config, DefaultRole, Junction, Kind, Match};
use junc_core::plan::{Entity, EntityStatus, Status, default_map};
use serde::{Deserialize, Serialize};

/// A diagnostic as JSON (owned, so clients can read it back).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diag {
    /// Stable code.
    pub code: String,
    /// `error` or `warning`.
    pub severity: String,
    /// What is wrong.
    pub message: String,
    /// File position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Loc>,
    /// How to fix it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// A file position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loc {
    /// File.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// 1-based column.
    pub column: usize,
}

impl From<&Diagnostic> for Diag {
    fn from(d: &Diagnostic) -> Self {
        Self {
            code: d.code.to_owned(),
            severity: match d.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
            }
            .to_owned(),
            message: d.message.clone(),
            location: d.location.as_ref().map(|l: &Location| Loc {
                file: l.file.clone(),
                line: l.line,
                column: l.column,
            }),
            hint: d.hint.clone(),
        }
    }
}

/// Diagnostics of a config text: empty when it is valid. Warnings of a
/// valid config are included.
pub fn validate_text(text: &str, file: &str) -> Vec<Diag> {
    match config::load(text, file) {
        Ok(l) => l.warnings.iter().map(Diag::from).collect(),
        Err(d) => d.iter().map(Diag::from).collect(),
    }
}

/// State of a config entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Routed.
    Active,
    /// Its app or device is not there.
    Waiting,
    /// Turned off.
    Disabled,
    /// The daemon has not planned it yet (no PipeWire).
    Unknown,
}

impl From<Status> for State {
    fn from(s: Status) -> Self {
        match s {
            Status::Active => Self::Active,
            Status::Waiting => Self::Waiting,
            Status::Disabled => Self::Disabled,
        }
    }
}

/// One Input with its state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputView {
    /// Id.
    pub id: String,
    /// What it takes audio from.
    #[serde(rename = "match")]
    pub matcher: Match,
    /// Name from the config, if it gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// On or off.
    pub enabled: bool,
    /// Percent.
    pub volume: u16,
    /// Takes the source away from other apps.
    pub exclusive: bool,
    /// State.
    pub status: State,
    /// Names of the nodes it matched now.
    pub matched: Vec<String>,
    /// `[input channel, bus channel]` pairs in use: the config's own list,
    /// or the default mapping for the matched source (empty while waiting).
    pub links: Vec<[u8; 2]>,
    /// The links are set in the config rather than the default mapping.
    pub custom_links: bool,
    /// Links the user chose to leave removed.
    pub suppressed: Vec<[u8; 2]>,
    /// Channels of the matched source now (0 while waiting): the card
    /// shows them all, linked or not.
    #[serde(default)]
    pub channels: u8,
    /// The app it takes also records from this Junction (`recorded_by`):
    /// what the app plays comes back to it, so a call hears itself (V13).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub feedback: bool,
}

/// One Listen output with its state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListenView {
    /// Id.
    pub id: String,
    /// Output device (`default` follows the default output).
    pub target: String,
    /// On or off.
    pub enabled: bool,
    /// Percent.
    pub volume: u16,
    /// State.
    pub status: State,
    /// `[bus channel, output channel]` pairs in use: the config's own list,
    /// or the default mapping for the output (empty while it is missing).
    pub links: Vec<[u8; 2]>,
    /// The links are set in the config rather than the default mapping.
    pub custom_links: bool,
    /// Links the user chose to leave removed.
    pub suppressed: Vec<[u8; 2]>,
    /// Channels of the output now (0 while it is missing).
    #[serde(default)]
    pub channels: u8,
}

/// An app a Junction is the microphone of (`mic_for`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MicForView {
    /// The app.
    #[serde(rename = "match")]
    pub matcher: Match,
    /// `active` while the app records (its capture streams are sent to the
    /// Junction), `waiting` while it does not, `disabled` with the Junction.
    pub status: State,
    /// Names of the capture streams it matched now.
    pub matched: Vec<String>,
}

/// An app recording from a Junction now: one of its capture streams is
/// linked from the Junction's source (or its sink's monitor).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecorderView {
    /// `application.name` (or the node name).
    pub app: String,
    /// `application.process.binary`, when the stream has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary: Option<String>,
    /// `node.name` of the capture stream.
    pub node: String,
}

/// A Junction or Cable with its state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JunctionView {
    /// Id (stable; used in paths and references).
    pub id: String,
    /// Name shown to people.
    pub name: String,
    /// `junction` or `cable`.
    pub kind: Kind,
    /// On or off.
    pub enabled: bool,
    /// Master volume in percent.
    pub volume: u16,
    /// Default role.
    pub default: DefaultRole,
    /// Bus width.
    pub channels: u8,
    /// PipeWire `node.name` of its source (what apps record from).
    pub node: String,
    /// D-Bus object path.
    pub path: String,
    /// State of the Junction itself.
    pub status: State,
    /// Inputs.
    pub inputs: Vec<InputView>,
    /// Listen outputs.
    pub listens: Vec<ListenView>,
    /// Apps this Junction is the microphone of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mic_for: Vec<MicForView>,
    /// Apps recording from it now (V13), by app name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recorded_by: Vec<RecorderView>,
    /// For a Cable: state of the app it delivers to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cable_target: Option<State>,
    /// For a Cable: the app it delivers to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cable_to: Option<Match>,
}

/// A node a user could pick as an Input or Listen target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    /// `node.name` (use as `match.node`, `match.device` or Listen target).
    pub node: String,
    /// Human name.
    pub description: String,
    /// `app_playback`, `app_capture`, `source`, `sink` or `junction`.
    pub kind: String,
    /// `application.name` for apps (use as `match.app`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// `application.process.binary` for apps (use as `match.binary`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary: Option<String>,
    /// A Bluetooth headset's microphone (F18, API 1.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth: Option<BluetoothView>,
    /// A JACK app's input ports, the numbers `inputs` in `mic_for` or
    /// `cable.to` names (API 1.3). Empty for any other node.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<JackInput>,
}

/// An input port of a JACK app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JackInput {
    /// Its number from 1, as `inputs` names it.
    pub number: u8,
    /// Port name, e.g. `in5`.
    pub name: String,
    /// Something other than JUNC links into it (the app's own connection
    /// to a sound card).
    pub used: bool,
}

/// A Bluetooth headset's state (F18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothView {
    /// Active profile, e.g. `a2dp-sink`, `headset-head-unit`.
    pub profile: Option<String>,
    /// `playback` (A2DP), `call` (HFP/HSP) or `other`.
    pub mode: String,
    /// Codec of the call profile (`cvsd`, `msbc`, `lc3-swb`), when known.
    pub call_codec: Option<String>,
    /// `narrowband`, `wideband` or `super-wideband`, when known.
    pub call_quality: Option<String>,
    /// Recording from this microphone switches the headset to its call
    /// profile: playback drops to call quality while it is used. Tell the
    /// user before adding it.
    pub switches_to_call: bool,
}

impl BluetoothView {
    fn new(h: &junc_core::bluetooth::Headset, mic: bool) -> Self {
        Self {
            profile: h.profile.clone(),
            mode: h.mode.as_str().to_owned(),
            call_codec: h.call_codec.clone(),
            call_quality: h.call_quality.map(|q| q.as_str().to_owned()),
            switches_to_call: mic && h.mode == junc_core::bluetooth::Mode::Playback,
        }
    }
}

/// Current default devices.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultsView {
    /// Default input `node.name`.
    pub input: Option<String>,
    /// Default output `node.name`.
    pub output: Option<String>,
}

/// Everything an agent needs in one call (`junc describe --json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Describe {
    /// (major, minor).
    pub api_version: (u32, u32),
    /// Daemon package version.
    pub daemon_version: String,
    /// `starting`, `connected` or `waiting_for_pipewire`.
    pub state: String,
    /// Config revision (pass it to Apply).
    pub revision: u64,
    /// Path of the config file.
    pub config_file: String,
    /// Diagnostics of the file on disk when it is invalid (the last good
    /// config stays in use).
    pub config_error: Vec<Diag>,
    /// Junctions and Cables in config order.
    pub junctions: Vec<JunctionView>,
    /// Apps whose audio goes into an enabled Junction now.
    pub capture_apps: Vec<String>,
    /// Default devices now.
    pub defaults: DefaultsView,
    /// Nodes available to route.
    pub candidates: Vec<Candidate>,
    /// Sound cards and their profiles (API 1.1).
    #[serde(default)]
    pub devices: Vec<DeviceView>,
    /// Junctions show to JACK apps as inputs (`jack_ports`, API 1.4).
    #[serde(default = "yes")]
    pub jack_ports: bool,
}

/// A sound card (PipeWire device) and what it offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceView {
    /// `device.name` (also accepted as `match.device` with a `profile`).
    pub name: String,
    /// Human name.
    pub description: String,
    /// `alsa`, `bluez5`, …
    pub api: String,
    /// Active profile.
    pub profile: Option<String>,
    /// Profiles that can be used now.
    pub profiles: Vec<String>,
    /// Input channels in the active profile (widest capture node).
    pub input_channels: u32,
    /// Input channels in groups of eight, as the GUI shows them.
    pub channel_groups: Vec<[u32; 2]>,
    /// Present when Pro Audio would give more inputs (F15): add the device
    /// Input with `profile = "pro-audio"` (`junc input add … --pro-audio`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pro_audio: Option<ProAudioView>,
    /// A Bluetooth headset (F18).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth: Option<BluetoothView>,
}

/// What switching a card to Pro Audio would give.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProAudioView {
    /// Input channels now.
    pub now: u32,
    /// Input channels in Pro Audio; `None` when only "available" is known.
    pub all: Option<u32>,
}

/// Sound cards in the graph, by name.
pub fn devices(graph: &Graph) -> Vec<DeviceView> {
    let mut out: Vec<DeviceView> = graph
        .devices
        .values()
        .filter(|d| !d.name().is_empty())
        .map(|d| {
            let input_channels = junc_core::proaudio::capture_channels(graph, d);
            DeviceView {
                name: d.name().to_owned(),
                description: d.props.get("device.description").unwrap_or("").to_owned(),
                api: d.props.get("device.api").unwrap_or("").to_owned(),
                profile: d.active_profile.clone(),
                profiles: d
                    .profiles
                    .iter()
                    .filter(|p| p.available)
                    .map(|p| p.name.clone())
                    .collect(),
                input_channels,
                channel_groups: junc_core::proaudio::channel_groups(input_channels),
                pro_audio: junc_core::proaudio::offer(graph, d).map(|o| ProAudioView {
                    now: o.now,
                    all: o.all,
                }),
                bluetooth: junc_core::bluetooth::headset(graph, d)
                    .map(|h| BluetoothView::new(&h, false)),
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn status_of(statuses: &[EntityStatus], junction: &str, entity: &Entity) -> (State, Vec<u32>) {
    statuses
        .iter()
        .find(|s| s.junction == junction && &s.entity == entity)
        .map_or((State::Unknown, Vec::new()), |s| {
            (s.status.into(), s.nodes.clone())
        })
}

fn names(graph: Option<&Graph>, ids: &[u32]) -> Vec<String> {
    let Some(g) = graph else { return Vec::new() };
    ids.iter()
        .filter_map(|id| g.nodes.get(id))
        .map(|n| n.name().to_owned())
        .collect()
}

/// The view of one Junction.
pub fn junction(j: &Junction, statuses: &[EntityStatus], graph: Option<&Graph>) -> JunctionView {
    let (status, _) = status_of(statuses, &j.id, &Entity::Junction);
    let node = junc_core::matcher::junction_node_name(&j.id);
    let recorders = graph.map(|g| recorders(g, &node)).unwrap_or_default();
    // Apps that record from here, by what names them across their streams
    // (as `Node::app_identity`).
    let recording: Vec<&str> = recorders
        .iter()
        .map(|r| r.binary.as_deref().unwrap_or(&r.app))
        .collect();
    JunctionView {
        id: j.id.clone(),
        name: j.name.clone(),
        kind: j.kind,
        enabled: j.enabled,
        volume: j.volume,
        default: j.default,
        channels: j.bus.channels,
        node,
        path: crate::junction_path(&j.id),
        status,
        inputs: j
            .input
            .iter()
            .map(|i| {
                let (status, nodes) = status_of(statuses, &j.id, &Entity::Input(i.id.clone()));
                let source = graph
                    .zip(nodes.first())
                    .map(|(g, &n)| g.ports_of(n, Direction::Out).count());
                let links = i.links.clone().unwrap_or_else(|| {
                    source
                        .map(|n| default_map(n, usize::from(j.bus.channels)))
                        .unwrap_or_default()
                });
                InputView {
                    id: i.id.clone(),
                    matcher: i.matcher.clone(),
                    name: i.name.clone(),
                    enabled: i.enabled,
                    volume: i.volume,
                    exclusive: i.exclusive,
                    status,
                    matched: names(graph, &nodes),
                    links,
                    custom_links: i.links.is_some(),
                    suppressed: i.suppressed.clone(),
                    channels: source.map_or(0, |n| u8::try_from(n).unwrap_or(u8::MAX)),
                    feedback: feeds_back(graph, &nodes, &recording),
                }
            })
            .collect(),
        listens: j
            .listen
            .iter()
            .map(|l| {
                let output = graph.and_then(|g| {
                    let out = resolve_output(&l.target, g)?;
                    Some(g.ports_of(out, Direction::In).count())
                });
                ListenView {
                    id: l.id.clone(),
                    target: l.target.clone(),
                    enabled: l.enabled,
                    volume: l.volume,
                    status: status_of(statuses, &j.id, &Entity::Listen(l.id.clone())).0,
                    links: l.links.clone().unwrap_or_else(|| {
                        output
                            .map(|n| default_map(usize::from(j.bus.channels), n))
                            .unwrap_or_default()
                    }),
                    custom_links: l.links.is_some(),
                    suppressed: l.suppressed.clone(),
                    channels: output.map_or(0, |n| u8::try_from(n).unwrap_or(u8::MAX)),
                }
            })
            .collect(),
        mic_for: j
            .mic_for
            .iter()
            .enumerate()
            .map(|(n, m)| {
                let (status, nodes) = status_of(statuses, &j.id, &Entity::MicFor(n));
                MicForView {
                    matcher: m.clone(),
                    status,
                    matched: names(graph, &nodes),
                }
            })
            .collect(),
        recorded_by: recorders,
        cable_target: (j.kind == Kind::Cable)
            .then(|| status_of(statuses, &j.id, &Entity::CableTarget).0),
        cable_to: j.cable.as_ref().map(|c| c.to.clone()),
    }
}

/// The ids of a Junction's own nodes: its source `node` and its sink.
fn own_nodes(g: &Graph, node: &str) -> Vec<u32> {
    [node.to_owned(), format!("{node}.sink")]
        .iter()
        .filter_map(|n| g.node_by_name(n))
        .map(|n| n.id)
        .collect()
}

/// The apps recording from the Junction whose source is `node`, by app
/// name, each stream once.
fn recorders(g: &Graph, node: &str) -> Vec<RecorderView> {
    let mut out: Vec<RecorderView> = g
        .recorders(&own_nodes(g, node))
        .into_iter()
        .map(|n| RecorderView {
            app: n.app_name().unwrap_or(n.name()).to_owned(),
            binary: n.props.get("application.process.binary").map(str::to_owned),
            node: n.name().to_owned(),
        })
        .collect();
    out.sort_by(|a, b| (&a.app, &a.node).cmp(&(&b.app, &b.node)));
    // One app often opens several capture streams with the same name (a
    // browser per tab): list it once.
    out.dedup_by(|a, b| (&a.app, &a.binary, &a.node) == (&b.app, &b.binary, &b.node));
    out
}

/// Whether an Input that matched `nodes` takes an app that also records
/// from its Junction (`recording`: the recorders' app identities).
fn feeds_back(graph: Option<&Graph>, nodes: &[u32], recording: &[&str]) -> bool {
    let Some(g) = graph else { return false };
    nodes
        .iter()
        .filter_map(|id| g.nodes.get(id))
        .filter(|n| n.is_app_stream())
        .filter_map(Node::app_identity)
        .any(|app| recording.contains(&app))
}

/// Apps captured into an enabled Junction: the `application.name` (or node
/// name) of every app stream an active Input matched.
pub fn capture_apps(statuses: &[EntityStatus], graph: Option<&Graph>) -> Vec<String> {
    let Some(g) = graph else { return Vec::new() };
    let mut out: Vec<String> = statuses
        .iter()
        .filter(|s| matches!(s.entity, Entity::Input(_)) && s.status == Status::Active)
        .flat_map(|s| s.nodes.iter())
        .filter_map(|id| g.nodes.get(id))
        .filter(|n| n.is_app_stream())
        .map(|n| {
            n.props
                .get("application.name")
                .unwrap_or(n.name())
                .to_owned()
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Nodes a user could route. Of a loopback or filter chain (the Asahi
/// DSP, Omarchy's mic, a Bluetooth headset mic) only the device side is
/// listed; its stream side is plumbing.
pub fn candidates(graph: &Graph) -> Vec<Candidate> {
    graph
        .nodes
        .values()
        .filter(|n| !n.name().is_empty())
        .filter_map(|n| {
            let kind = match n.kind() {
                NodeKind::Source if n.is_junc() => "junction",
                _ if n.is_junc() => return None,
                NodeKind::AppPlayback | NodeKind::AppCapture if n.is_plumbing() => return None,
                NodeKind::AppPlayback => "app_playback",
                NodeKind::AppCapture => "app_capture",
                NodeKind::Source => "source",
                NodeKind::Sink => "sink",
                _ => return None,
            };
            let app = matches!(kind, "app_playback" | "app_capture");
            let prop = |k: &str| app.then(|| n.props.get(k).map(str::to_owned)).flatten();
            Some(Candidate {
                node: n.name().to_owned(),
                description: n.description().to_owned(),
                kind: kind.to_owned(),
                app: app.then(|| n.app_name().map(str::to_owned)).flatten(),
                binary: prop("application.process.binary"),
                bluetooth: junc_core::bluetooth::mic(graph, n)
                    .map(|h| BluetoothView::new(&h, true)),
                inputs: jack_inputs(graph, n),
            })
        })
        .collect()
}

/// A JACK app's input ports with whether another tool links into each.
fn jack_inputs(graph: &Graph, n: &Node) -> Vec<JackInput> {
    if !n.is_jack_client() || n.is_junc() {
        return Vec::new();
    }
    graph
        .ports_of(n.id, Direction::In)
        .take(64)
        .zip(1..)
        .map(|(p, number)| JackInput {
            number,
            name: p.name.clone(),
            used: graph
                .links
                .values()
                .any(|l| l.input_port == p.id && !l.is_junc()),
        })
        .collect()
}

/// Inputs to [`describe`] that come from the daemon rather than the config.
#[derive(Debug, Clone, Copy)]
pub struct DaemonInfo<'a> {
    /// Daemon state string.
    pub state: &'a str,
    /// Config revision.
    pub revision: u64,
    /// Config file path.
    pub config_file: &'a str,
    /// Diagnostics of an invalid file on disk.
    pub config_error: Option<&'a [Diagnostic]>,
}

/// The full description.
pub fn describe(
    info: DaemonInfo<'_>,
    config: &Config,
    statuses: &[EntityStatus],
    graph: Option<&Graph>,
) -> Describe {
    Describe {
        api_version: crate::API_VERSION,
        daemon_version: env!("CARGO_PKG_VERSION").to_owned(),
        state: info.state.to_owned(),
        revision: info.revision,
        config_file: info.config_file.to_owned(),
        config_error: info
            .config_error
            .map(|d| d.iter().map(Diag::from).collect())
            .unwrap_or_default(),
        junctions: config
            .junction
            .iter()
            .map(|j| junction(j, statuses, graph))
            .collect(),
        capture_apps: capture_apps(statuses, graph),
        defaults: graph.map_or_else(DefaultsView::default, |g| DefaultsView {
            input: g.defaults.source.clone(),
            output: g.defaults.sink.clone(),
        }),
        candidates: graph.map(candidates).unwrap_or_default(),
        devices: graph.map(devices).unwrap_or_default(),
        jack_ports: config.jack_ports,
    }
}

/// `jack_ports`' default, as the config's.
fn yes() -> bool {
    true
}
