// SPDX-License-Identifier: GPL-3.0-or-later

//! What the planner asks a backend to do, the backend trait, and an
//! in-memory backend for tests (hardware layer 1).

use crate::graph::{Direction, Graph, Link, Node, Port, Props};
use std::fmt;

/// Role of an object JUNC creates (`junc.role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// The Junction source (the Bus apps record from).
    Junction,
    /// The Junction sink (apps play into it).
    JunctionSink,
    /// Per-Input gain node.
    InputGain,
    /// Per-Listen gain node.
    ListenGain,
    /// A link.
    Link,
    /// A Junction's JACK port (`jack_ports`): a loopback whose output
    /// JACK apps take for a sound card's capture port.
    JackPort,
}

impl Role {
    /// Value of `junc.role`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Junction => "junction",
            Self::JunctionSink => "junction-sink",
            Self::InputGain => "input-gain",
            Self::ListenGain => "listen-gain",
            Self::Link => "link",
            Self::JackPort => "jack-port",
        }
    }
}

/// A node to create through the adapter factory (`support.null-audio-sink`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeSpec {
    /// `node.name`.
    pub name: String,
    /// `node.description`.
    pub description: String,
    /// `media.class`.
    pub media_class: &'static str,
    /// Channel count.
    pub channels: u8,
    /// Junction id it belongs to (`junc.junction`).
    pub junction: String,
    /// `junc.role`.
    pub role: Role,
    /// `junc.ref`.
    pub reference: String,
}

impl NodeSpec {
    /// `node.link-group` shared by every node of one Junction. WirePlumber
    /// follows a link group from an app's capture stream to what feeds it,
    /// as it does through a filter chain, so an app recording a Junction
    /// that takes a Bluetooth headset mic switches the headset to its call
    /// profile, and back when it stops (F18; owner, 2026-12-02).
    pub fn link_group(&self) -> String {
        format!("junc-{}", self.junction)
    }

    /// Full property set, including the ownership tags and `object.linger`.
    pub fn props(&self) -> Props {
        let positions = channel_positions(self.channels).join(" ");
        [
            ("factory.name", "support.null-audio-sink".to_owned()),
            ("node.name", self.name.clone()),
            ("node.description", self.description.clone()),
            ("media.class", self.media_class.to_owned()),
            ("audio.channels", self.channels.to_string()),
            ("audio.position", format!("[ {positions} ]")),
            ("monitor.channel-volumes", "true".to_owned()),
            ("node.link-group", self.link_group()),
            ("node.autoconnect", "false".to_owned()),
            ("node.dont-reconnect", "true".to_owned()),
            // Never the graph's driver: a null sink drives by default, and a
            // driver hands on what it was given in the cycle before, so a
            // Junction with no device in its group (an exclusive app, read
            // by another app, no Listen) added a whole quantum. As a
            // follower it runs in graph order; without a device PipeWire's
            // dummy driver drives the group (owner walkthrough 2026-11-29).
            ("node.driver", "false".to_owned()),
            // The config owns every volume; WirePlumber would otherwise
            // restore its own saved one over it when the node appears.
            ("state.restore-props", "false".to_owned()),
            ("object.linger", "true".to_owned()),
            ("junc.managed", "true".to_owned()),
            ("junc.schema", "1".to_owned()),
            ("junc.junction", self.junction.clone()),
            ("junc.role", self.role.as_str().to_owned()),
            ("junc.ref", self.reference.clone()),
        ]
        .into_iter()
        .collect()
    }
}

/// Channel positions for a node of `n` channels: FL FR for 2, MONO for 1,
/// AUX0… otherwise.
pub fn channel_positions(n: u8) -> Vec<String> {
    match n {
        1 => vec!["MONO".into()],
        2 => vec!["FL".into(), "FR".into()],
        n => (0..n).map(|i| format!("AUX{i}")).collect(),
    }
}

/// A Junction's JACK port (`jack_ports`, owner 2026-12-12, "as Loopback").
///
/// JACK apps such as REAPER connect only ports marked physical, and
/// PipeWire marks a node's ports physical (`node.physical`) only when they
/// are not monitor ports; a Junction's capture ports are its null sink's
/// monitor. So a loopback reads the Junction and plays it out of plain
/// output ports marked physical: JACK lists them after the cards (they
/// carry no `priority.session`) as `JUNC <name>:output_FL`.
///
/// PipeWire has no loopback factory, so pipewire-pulse hosts it
/// (`module-loopback`): it outlives juncd's restarts and upgrades, as the
/// Junction's own nodes do, and JACK apps keep their connections. Its
/// playback node carries `pulse.module.id`; destroying it unloads the
/// module and its capture node with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JackPortSpec {
    /// `node.name` of the playback node JACK apps see (`junc.<id>.jack`).
    pub name: String,
    /// `node.name` of the Junction source it reads.
    pub source: String,
    /// `node.description`: the JACK client name (`JUNC <name>`).
    pub description: String,
    /// Channel count, the Bus's.
    pub channels: u8,
    /// Junction id (`junc.junction`).
    pub junction: String,
}

impl JackPortSpec {
    /// `node.name` of the capture node reading the Junction.
    pub fn capture_name(&self) -> String {
        format!("{}.in", self.name)
    }

    /// Tags shared by both nodes.
    fn tags(&self) -> Vec<(&'static str, String)> {
        vec![
            ("junc.managed", "true".to_owned()),
            ("junc.schema", "1".to_owned()),
            ("junc.junction", self.junction.clone()),
            ("junc.role", Role::JackPort.as_str().to_owned()),
            ("junc.ref", "jack".to_owned()),
        ]
    }

    /// The playback node's properties.
    pub fn playback_props(&self) -> Props {
        let mut p = vec![
            ("node.name", self.name.clone()),
            ("node.description", self.description.clone()),
            // Plain output ports, marked physical: what JACK apps connect.
            ("node.physical", "true".to_owned()),
            // Never to the speakers: only JACK apps take it.
            ("node.autoconnect", "false".to_owned()),
            ("node.dont-reconnect", "true".to_owned()),
        ];
        p.extend(self.tags());
        p.into_iter().collect()
    }

    /// The capture node's properties.
    pub fn capture_props(&self) -> Props {
        let mut p = vec![
            ("node.name", self.capture_name()),
            ("node.description", self.description.clone()),
            // It never keeps the Junction running by itself.
            ("node.passive", "true".to_owned()),
            ("node.dont-reconnect", "true".to_owned()),
        ];
        p.extend(self.tags());
        p.into_iter().collect()
    }

    /// `pactl load-module` arguments.
    pub fn pulse_args(&self) -> Vec<String> {
        let proplist = |p: &Props| {
            let items: Vec<String> = p
                .iter()
                .map(|(k, v)| format!("{k}=\"{}\"", v.replace(['"', '\\'], "")))
                .collect();
            items.join(" ")
        };
        let map: Vec<String> = channel_positions(self.channels)
            .iter()
            .map(|p| pulse_position(p))
            .collect();
        vec![
            "load-module".to_owned(),
            "module-loopback".to_owned(),
            format!("source={}", self.source),
            "source_dont_move=true".to_owned(),
            "sink_dont_move=true".to_owned(),
            format!("channels={}", self.channels),
            format!("channel_map={}", map.join(",")),
            format!(
                "source_output_properties='{}'",
                proplist(&self.capture_props())
            ),
            format!(
                "sink_input_properties='{}'",
                proplist(&self.playback_props())
            ),
        ]
    }
}

/// PulseAudio's name of a PipeWire channel position.
fn pulse_position(p: &str) -> String {
    match p {
        "MONO" => "mono".to_owned(),
        "FL" => "front-left".to_owned(),
        "FR" => "front-right".to_owned(),
        aux => aux
            .strip_prefix("AUX")
            .map_or_else(|| aux.to_lowercase(), |n| format!("aux{n}")),
    }
}

/// A link to create through the link factory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkSpec {
    /// Output node.
    pub output_node: u32,
    /// Output port.
    pub output_port: u32,
    /// Input node.
    pub input_node: u32,
    /// Input port.
    pub input_port: u32,
    /// Junction id (`junc.junction`).
    pub junction: String,
    /// `junc.ref`, e.g. `in/spotify/1->2`.
    pub reference: String,
}

impl LinkSpec {
    /// Full property set, including the ownership tags and `object.linger`.
    pub fn props(&self) -> Props {
        [
            ("link.output.node", self.output_node.to_string()),
            ("link.output.port", self.output_port.to_string()),
            ("link.input.node", self.input_node.to_string()),
            ("link.input.port", self.input_port.to_string()),
            ("object.linger", "true".to_owned()),
            ("junc.managed", "true".to_owned()),
            ("junc.schema", "1".to_owned()),
            ("junc.junction", self.junction.clone()),
            ("junc.role", Role::Link.as_str().to_owned()),
            ("junc.ref", self.reference.clone()),
        ]
        .into_iter()
        .collect()
    }
}

/// Which system default a [`Action::SetDefault`] changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DefaultKind {
    /// Default input (`default.configured.audio.source`).
    Source,
    /// Default output (`default.configured.audio.sink`).
    Sink,
}

impl DefaultKind {
    /// Key in the `default` metadata.
    pub fn metadata_key(self) -> &'static str {
        match self {
            Self::Source => "default.configured.audio.source",
            Self::Sink => "default.configured.audio.sink",
        }
    }
}

/// One change to the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Create a node.
    CreateNode(NodeSpec),
    /// Destroy a JUNC node.
    DestroyNode {
        /// Node id.
        node: u32,
    },
    /// Create a link.
    CreateLink(LinkSpec),
    /// Destroy a JUNC link.
    DestroyLink {
        /// Link id.
        link: u32,
    },
    /// Set (or, with `None`, clear) the configured system default, the way
    /// `wpctl set-default` does; WirePlumber persists it.
    SetDefault {
        /// Input or output.
        kind: DefaultKind,
        /// `node.name` to make default; `None` lets WirePlumber choose.
        name: Option<String>,
    },
    /// Set a JUNC node's volume (`Props` `channelVolumes`, every channel).
    /// On the gain nodes this scales what they pass on (they are created
    /// with `monitor.channel-volumes`); on a Junction's source, what apps
    /// record and every Listen output hear.
    SetVolume {
        /// Node id.
        node: u32,
        /// Its channel count.
        channels: u8,
        /// Volume in percent; the backend sets [`crate::model::gain`] of it.
        percent: u16,
    },
    /// Set (or clear) a stream's `target.object` in the `default` metadata,
    /// as moving it in pavucontrol does; WirePlumber then links it to the
    /// target and drops its default routing (spikes S5, S11).
    SetTarget {
        /// Stream node id.
        node: u32,
        /// `node.name` to send it to; `None` returns it to the default.
        target: Option<String>,
        /// Junction id the change is for.
        junction: String,
        /// Reference used for holds, e.g. `cable/target/412`.
        reference: String,
    },
    /// Switch a card to another profile (F15), as `wpctl set-profile`
    /// does; WirePlumber remembers it for the card.
    SetDeviceProfile {
        /// Device (card) id.
        device: u32,
        /// Profile index from `EnumProfile`.
        index: u32,
        /// Profile name, for logs and plans.
        profile: String,
    },
    /// Create a Junction's JACK port (`jack_ports`); [`Action::DestroyNode`]
    /// on its playback node removes it.
    CreateJackPort(JackPortSpec),
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CreateNode(n) => write!(
                f,
                "create {} node {} ({} ch)",
                n.media_class, n.name, n.channels
            ),
            Self::DestroyNode { node } => write!(f, "destroy node {node}"),
            Self::CreateLink(l) => write!(
                f,
                "link {}:{} -> {}:{} ({})",
                l.output_node, l.output_port, l.input_node, l.input_port, l.reference
            ),
            Self::DestroyLink { link } => write!(f, "unlink {link}"),
            Self::SetDefault { kind, name } => match name {
                Some(n) => write!(f, "set {} to {n}", kind.metadata_key()),
                None => write!(f, "clear {}", kind.metadata_key()),
            },
            Self::SetVolume { node, percent, .. } => {
                write!(f, "set the volume of node {node} to {percent}%")
            }
            Self::SetTarget { node, target, .. } => match target {
                Some(t) => write!(f, "send stream {node} to {t}"),
                None => write!(f, "return stream {node} to the default"),
            },
            Self::SetDeviceProfile {
                device, profile, ..
            } => write!(f, "switch device {device} to the {profile} profile"),
            Self::CreateJackPort(p) => write!(
                f,
                "create JACK port {} for {} ({} ch)",
                p.description, p.source, p.channels
            ),
        }
    }
}

/// A backend error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendError(pub String);

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BackendError {}

/// What JUNC needs from an audio system.
pub trait Backend {
    /// The current visible graph.
    fn graph(&self) -> &Graph;
    /// Applies one action. Created objects appear in [`Backend::graph`] once
    /// the backend has seen them (immediately for the mock).
    fn apply(&mut self, action: &Action) -> Result<(), BackendError>;
}

/// In-memory backend over a [`Graph`]. Refuses to touch objects without the
/// JUNC tag, so tests catch any attempt (F17).
#[derive(Debug, Clone)]
pub struct MockBackend {
    graph: Graph,
    next_id: u32,
    volumes: std::collections::BTreeMap<u32, f32>,
}

impl MockBackend {
    /// A backend starting from `graph`.
    pub fn new(graph: Graph) -> Self {
        let max = [
            graph.nodes.keys().max(),
            graph.ports.keys().max(),
            graph.links.keys().max(),
            graph.devices.keys().max(),
        ]
        .into_iter()
        .flatten()
        .max()
        .copied()
        .unwrap_or(0);
        Self {
            graph,
            next_id: max + 1000,
            volumes: std::collections::BTreeMap::new(),
        }
    }

    /// The volume last set on a node (1.0 if never set).
    pub fn volume(&self, node: u32) -> f32 {
        self.volumes.get(&node).copied().unwrap_or(1.0)
    }

    /// Mutable access, to simulate apps and devices coming and going.
    pub fn graph_mut(&mut self) -> &mut Graph {
        &mut self.graph
    }

    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// Removes a node with its ports and links, as PipeWire does when a
    /// client goes away or a device is unplugged.
    pub fn remove_node(&mut self, node: u32) {
        self.graph.nodes.remove(&node);
        self.graph.targets.remove(&node);
        self.graph.ports.retain(|_, p| p.node != node);
        self.graph
            .links
            .retain(|_, l| l.output_node != node && l.input_node != node);
    }

    /// Adds a node with `channels` ports in each listed direction, the way
    /// PipeWire names them for `class`. Returns the node id.
    pub fn add_node(&mut self, props: Props, channels: u8) -> u32 {
        let id = self.id();
        let class = props.get("media.class").unwrap_or("").to_owned();
        let positions = channel_positions(channels);
        let (inputs, outputs, monitor): (Option<&str>, Option<&str>, bool) = match class.as_str() {
            "Stream/Output/Audio" => (None, Some("output"), false),
            "Stream/Input/Audio" => (Some("input"), None, false),
            "Audio/Sink" => (Some("playback"), Some("monitor"), true),
            "Audio/Source" => (None, Some("capture"), false),
            "Audio/Source/Virtual" => (Some("input"), Some("capture"), false),
            _ => (Some("playback"), Some("capture"), false),
        };
        self.graph.nodes.insert(id, Node { id, props });
        for (dir, prefix) in [(Direction::In, inputs), (Direction::Out, outputs)] {
            let Some(prefix) = prefix else { continue };
            for (i, pos) in positions.iter().enumerate() {
                let pid = self.id();
                self.graph.ports.insert(
                    pid,
                    Port {
                        id: pid,
                        node: id,
                        direction: dir,
                        index: u32::try_from(i).unwrap_or(0),
                        channel: Some(pos.clone()),
                        monitor: monitor && dir == Direction::Out,
                        name: format!("{prefix}_{pos}"),
                    },
                );
            }
        }
        id
    }

    /// Removes a link as another tool would.
    pub fn remove_link(&mut self, link: u32) {
        self.graph.links.remove(&link);
    }

    /// Adds a link as another tool would (no JUNC tag).
    pub fn add_foreign_link(&mut self, output_port: u32, input_port: u32) -> Option<u32> {
        let (o, i) = (
            self.graph.ports.get(&output_port)?,
            self.graph.ports.get(&input_port)?,
        );
        let (on, inn) = (o.node, i.node);
        let id = self.id();
        self.graph.links.insert(
            id,
            Link {
                id,
                output_node: on,
                output_port,
                input_node: inn,
                input_port,
                props: Props::default(),
            },
        );
        Some(id)
    }
}

impl Backend for MockBackend {
    fn graph(&self) -> &Graph {
        &self.graph
    }

    fn apply(&mut self, action: &Action) -> Result<(), BackendError> {
        match action {
            Action::CreateNode(spec) => {
                self.add_node(spec.props(), spec.channels);
            }
            Action::DestroyNode { node } => {
                let n = self
                    .graph
                    .nodes
                    .get(node)
                    .ok_or_else(|| BackendError(format!("no node {node}")))?;
                if !n.is_junc() {
                    return Err(BackendError(format!(
                        "refusing to destroy foreign node {node}"
                    )));
                }
                // A JACK port's module goes as a whole, both its nodes.
                let module = n.props.get("pulse.module.id").map(str::to_owned);
                self.remove_node(*node);
                if let Some(m) = module {
                    let with: Vec<u32> = self
                        .graph
                        .nodes
                        .values()
                        .filter(|o| o.props.get("pulse.module.id") == Some(m.as_str()))
                        .map(|o| o.id)
                        .collect();
                    for o in with {
                        self.remove_node(o);
                    }
                }
            }
            Action::CreateJackPort(spec) => {
                let module = self.id().to_string();
                let mut play = spec.playback_props();
                play.set("media.class", "Stream/Output/Audio");
                play.set("pulse.module.id", module.clone());
                let mut cap = spec.capture_props();
                cap.set("media.class", "Stream/Input/Audio");
                cap.set("pulse.module.id", module.clone());
                self.add_node(play, spec.channels);
                let cap = self.add_node(cap, spec.channels);
                // pipewire-pulse links the capture node to the Junction
                // (links not tagged ours).
                let source = self
                    .graph
                    .nodes
                    .values()
                    .find(|n| n.name() == spec.source)
                    .map(|n| n.id);
                if let Some(source) = source {
                    let ports = |node: u32, dir: Direction| -> Vec<u32> {
                        let mut v: Vec<&Port> = self
                            .graph
                            .ports
                            .values()
                            .filter(|p| p.node == node && p.direction == dir)
                            .collect();
                        v.sort_by_key(|p| p.index);
                        v.into_iter().map(|p| p.id).collect()
                    };
                    let pairs: Vec<(u32, u32)> = ports(source, Direction::Out)
                        .into_iter()
                        .zip(ports(cap, Direction::In))
                        .collect();
                    for (o, i) in pairs {
                        self.add_foreign_link(o, i);
                    }
                }
            }
            Action::CreateLink(spec) => {
                for (port, dir) in [
                    (spec.output_port, Direction::Out),
                    (spec.input_port, Direction::In),
                ] {
                    match self.graph.ports.get(&port) {
                        Some(p) if p.direction == dir => {}
                        _ => return Err(BackendError(format!("no {dir:?} port {port}"))),
                    }
                }
                let id = self.id();
                self.graph.links.insert(
                    id,
                    Link {
                        id,
                        output_node: spec.output_node,
                        output_port: spec.output_port,
                        input_node: spec.input_node,
                        input_port: spec.input_port,
                        props: spec.props(),
                    },
                );
            }
            Action::DestroyLink { link } => {
                let l = self
                    .graph
                    .links
                    .get(link)
                    .ok_or_else(|| BackendError(format!("no link {link}")))?;
                if !l.is_junc() {
                    return Err(BackendError(format!(
                        "refusing to destroy foreign link {link}"
                    )));
                }
                self.graph.links.remove(link);
            }
            Action::SetDefault { kind, name } => {
                // WirePlumber follows the configured default when it exists.
                let d = &mut self.graph.defaults;
                let exists = name
                    .as_ref()
                    .is_some_and(|n| self.graph.nodes.values().any(|x| x.name() == n));
                match kind {
                    DefaultKind::Source => {
                        d.configured_source.clone_from(name);
                        if exists {
                            d.source.clone_from(name);
                        }
                    }
                    DefaultKind::Sink => {
                        d.configured_sink.clone_from(name);
                        if exists {
                            d.sink.clone_from(name);
                        }
                    }
                }
            }
            Action::SetVolume { node, percent, .. } => {
                if !self.graph.nodes.get(node).is_some_and(Node::is_junc) {
                    return Err(BackendError(format!(
                        "refusing to set the volume of foreign node {node}"
                    )));
                }
                self.volumes.insert(*node, crate::model::gain(*percent));
            }
            Action::SetTarget { node, target, .. } => match target {
                Some(t) => {
                    self.graph.targets.insert(*node, t.clone());
                }
                None => {
                    self.graph.targets.remove(node);
                }
            },
            Action::SetDeviceProfile { device, index, .. } => {
                let d = self
                    .graph
                    .devices
                    .get_mut(device)
                    .ok_or_else(|| BackendError(format!("no device {device}")))?;
                let p = d
                    .profiles
                    .iter()
                    .find(|p| p.index == *index)
                    .ok_or_else(|| {
                        BackendError(format!("device {device} has no profile {index}"))
                    })?;
                // The mock only flips the name; tests swap in the nodes of
                // the new profile themselves.
                d.active_profile = Some(p.name.clone());
            }
        }
        Ok(())
    }
}
