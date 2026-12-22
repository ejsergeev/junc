// SPDX-License-Identifier: GPL-3.0-or-later

//! The reconcile planner (docs/architecture.md §3.4): a pure function from
//! the desired config and the observed graph to the actions that bring the
//! graph closer to the config. The daemon runs it after every graph or config
//! change; `junc apply --dry-run` prints its output.
//!
//! Object layout per Junction (§3.2, spike S1): a source `junc.<id>` (the Bus
//! apps record from), a sink `junc.<id>.sink` whose monitor feeds the source,
//! one gain node per Input and per Listen output, turned off or not. Gain nodes
//! are as wide as the Bus: Input channels link straight into the Bus channel
//! they feed, and the gain node feeds the Bus one to one.
//!
//! Safety (F17): only objects tagged `junc.managed` are ever changed or
//! destroyed, and links of the GUI meters (`junc.role = meter`) are left alone.

use crate::backend::{Action, JackPortSpec, LinkSpec, NodeSpec, Role};
use crate::edit::{LinkRef, Part};
use crate::graph::{Direction, Graph, Node};
use crate::matcher::{Use, junction_node_name, resolve, resolve_output};
use crate::model::{Config, Input, Junction, Kind, Listen, Match};
use std::collections::{BTreeMap, HashSet};

/// Links the daemon must not (re)create right now, e.g. a link another tool
/// removed while the user has not chosen Restore or Leave as is (§3.5).
/// Entries are `(junction id, junc.ref)`.
pub type Held = HashSet<(String, String)>;

/// State of one config entry after planning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Routed.
    Active,
    /// Configured but its app or device is not there.
    Waiting,
    /// Turned off.
    Disabled,
}

/// Which config entry a status is about.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Entity {
    /// A Junction or Cable.
    Junction,
    /// An Input, by id.
    Input(String),
    /// A Listen output, by id.
    Listen(String),
    /// The app a Cable delivers to.
    CableTarget,
    /// An app this Junction is the microphone of, by its place in `mic_for`.
    MicFor(usize),
}

/// Status of an entry, with the nodes it resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityStatus {
    /// Junction id.
    pub junction: String,
    /// The entry.
    pub entity: Entity,
    /// Its state.
    pub status: Status,
    /// Live nodes it matched (apps can match several streams).
    pub nodes: Vec<u32>,
}

/// Result of planning.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Actions in a safe order: unlink, destroy, create nodes, link.
    pub actions: Vec<Action>,
    /// Status of every config entry.
    pub status: Vec<EntityStatus>,
    /// Nodes whose new name waits until no app uses them (spike S10).
    pub deferred: Vec<String>,
    /// Nodes JUNC is about to destroy that are still linked: their links
    /// go first and the node in a later round (see [`drains`]).
    pub draining: Vec<u32>,
}

impl Plan {
    /// Nothing to do.
    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
    }
}

/// `node.name` of the Junction sink.
pub fn sink_node_name(junction: &str) -> String {
    format!("{}.sink", junction_node_name(junction))
}

/// `node.name` of an Input's gain node.
pub fn gain_node_name(junction: &str, input: &str) -> String {
    format!(
        "{}.in.{}",
        junction_node_name(junction),
        input.replace('-', "_")
    )
}

/// `node.name` of a Listen output's gain node.
pub fn listen_node_name(junction: &str, listen: &str) -> String {
    format!(
        "{}.listen.{}",
        junction_node_name(junction),
        listen.replace('-', "_")
    )
}

/// Default channel mapping (F4): mono feeds the first two channels, otherwise
/// channel k feeds channel k as far as both sides go.
pub fn default_map(from_channels: usize, to_channels: usize) -> Vec<[u8; 2]> {
    let clamp = |n: usize| u8::try_from(n.min(64)).unwrap_or(64);
    match (from_channels, to_channels) {
        (0, _) | (_, 0) => Vec::new(),
        (1, t) => (1..=clamp(t.min(2))).map(|c| [1, c]).collect(),
        (f, t) => (1..=clamp(f.min(t))).map(|c| [c, c]).collect(),
    }
}

/// Plans the changes that bring `graph` towards `config`.
pub fn plan(config: &Config, graph: &Graph, held: &Held) -> Plan {
    let mut out = Plan::default();
    // One node per name; extra copies (a create that raced its own
    // snapshot) are destroyed, keeping the oldest (lowest object.serial).
    let mut existing: BTreeMap<&str, &Node> = BTreeMap::new();
    let mut duplicates: Vec<&Node> = Vec::new();
    let mut ours: Vec<&Node> = graph
        .nodes
        .values()
        .filter(|n| n.is_junc() && !matches!(n.props.get("junc.role"), Some("meter" | "jack-port")))
        .collect();
    ours.sort_by_key(|n| (n.props.number("object.serial").unwrap_or(u32::MAX), n.id));
    for n in ours {
        if existing.contains_key(n.name()) {
            duplicates.push(n);
        } else {
            existing.insert(n.name(), n);
        }
    }

    // --- nodes ------------------------------------------------------------
    let mut wanted: Vec<NodeSpec> = Vec::new();
    for j in &config.junction {
        wanted.extend(junction_nodes(j));
    }
    let wanted_names: HashSet<&str> = wanted.iter().map(|s| s.name.as_str()).collect();
    let mut destroy_nodes = Vec::new();
    let mut create_nodes = Vec::new();
    // Nodes that exist with the right shape this round; links only go to them.
    let mut ready: BTreeMap<String, u32> = BTreeMap::new();
    for spec in &wanted {
        match existing.get(spec.name.as_str()) {
            Some(n)
                if channel_count(n) == Some(spec.channels)
                    && n.media_class() == spec.media_class =>
            {
                // node.description is fixed at creation (spike S10), so a
                // rename recreates the node. While apps use it, that would
                // move them to the default device for a moment (a recording
                // app would hear the real mic), so the rename waits. A node
                // made before Junctions had a link group is renewed the same
                // way.
                if n.description() != spec.description
                    || n.props.get("node.link-group") != Some(spec.link_group().as_str())
                {
                    // Renewing the source drops its JACK port too, and a
                    // JACK app never reconnects by itself.
                    let jack_busy = spec.role == Role::Junction
                        && graph
                            .node_by_name(&jack_port_name(&spec.junction))
                            .is_some_and(|p| p.is_junc() && is_busy(p.id, graph));
                    if is_busy(n.id, graph) || jack_busy {
                        out.deferred.push(spec.name.clone());
                    } else {
                        if drains(n, graph) {
                            out.draining.push(n.id);
                        } else {
                            destroy_nodes.push(Action::DestroyNode { node: n.id });
                            create_nodes.push(Action::CreateNode(spec.clone()));
                        }
                        continue;
                    }
                }
                ready.insert(spec.name.clone(), n.id);
            }
            Some(n) if drains(n, graph) => out.draining.push(n.id),
            Some(n) => {
                destroy_nodes.push(Action::DestroyNode { node: n.id });
                create_nodes.push(Action::CreateNode(spec.clone()));
            }
            None => create_nodes.push(Action::CreateNode(spec.clone())),
        }
    }
    let unwanted = existing
        .iter()
        .filter(|(name, _)| !wanted_names.contains(*name))
        .map(|(_, n)| *n);
    for n in unwanted.chain(duplicates) {
        if drains(n, graph) {
            out.draining.push(n.id);
        } else {
            destroy_nodes.push(Action::DestroyNode { node: n.id });
        }
    }
    // JACK ports go last, once the routing is in place: pipewire-pulse
    // loads each as a module, and ten at once in the same round slowed
    // every Junction's restore (CI, 2026-12-13).
    let mut jack = Vec::new();
    let mut jack_create = Vec::new();
    jack_ports(
        config,
        graph,
        &ready,
        &mut jack,
        &mut jack_create,
        &mut out.deferred,
    );

    // --- links ------------------------------------------------------------
    let mut want_links: BTreeMap<(u32, u32), LinkSpec> = BTreeMap::new();
    for j in &config.junction {
        junction_links(j, graph, &ready, held, &mut want_links, &mut out.status);
    }
    if config.jack_ports {
        jack_port_links(config, graph, &ready, held, &mut want_links);
    }
    let set_targets: Vec<Action> = stream_targets(config, graph)
        .into_iter()
        .filter(|t| {
            graph.targets.get(&t.stream) != Some(&t.target)
                && !held.contains(&(t.junction.clone(), t.reference.clone()))
        })
        .map(|t| Action::SetTarget {
            node: t.stream,
            target: Some(t.target),
            junction: t.junction,
            reference: t.reference,
        })
        .collect();
    let destroyed: HashSet<u32> = destroy_nodes
        .iter()
        .filter_map(|a| {
            if let Action::DestroyNode { node } = a {
                Some(*node)
            } else {
                None
            }
        })
        .collect();
    let mut destroy_links = Vec::new();
    for l in graph
        .links
        .values()
        .filter(|l| l.is_junc() && l.props.get("junc.role") != Some("meter"))
    {
        let gone_with_node =
            destroyed.contains(&l.output_node) || destroyed.contains(&l.input_node);
        if want_links.remove(&(l.output_port, l.input_port)).is_none() && !gone_with_node {
            destroy_links.push(Action::DestroyLink { link: l.id });
        }
    }
    // A foreign link on the same ports already carries the audio; adding a
    // JUNC link next to it would double the signal.
    want_links.retain(|(o, i), _| {
        !graph
            .links
            .values()
            .any(|l| l.output_port == *o && l.input_port == *i)
    });

    // Nodes made last round get their ports a moment later: with none yet
    // there is nothing to link, which is not the routing being done.
    let ports_pending = ready
        .values()
        .any(|&id| !graph.ports.values().any(|p| p.node == id));
    let routed = destroy_links.is_empty()
        && destroy_nodes.is_empty()
        && create_nodes.is_empty()
        && want_links.is_empty()
        && set_targets.is_empty()
        && out.draining.is_empty()
        && !ports_pending;
    out.actions.extend(destroy_links);
    out.actions.extend(destroy_nodes);
    out.actions.extend(create_nodes);
    out.actions
        .extend(want_links.into_values().map(Action::CreateLink));
    out.actions.extend(set_targets);
    if routed {
        out.actions.extend(jack);
        out.actions.extend(jack_create);
    }
    out
}

/// The Junction into its JACK port's capture node, channel by channel
/// (`jack/<n>`): juncd links it, not WirePlumber (see
/// [`JackPortSpec::capture_props`]).
fn jack_port_links(
    config: &Config,
    graph: &Graph,
    ready: &BTreeMap<String, u32>,
    held: &Held,
    want: &mut BTreeMap<(u32, u32), LinkSpec>,
) {
    for j in config.junction.iter().filter(|j| j.kind == Kind::Junction) {
        let Some(&source) = ready.get(&junction_node_name(&j.id)) else {
            continue;
        };
        let capture = format!("{}.in", jack_port_name(&j.id));
        let Some(cap) = graph
            .node_by_name(&capture)
            .filter(|n| n.is_junc())
            .map(|n| n.id)
        else {
            continue;
        };
        for ch in 1..=j.bus.channels {
            let reference = format!("jack/{ch}");
            if held.contains(&(j.id.clone(), reference.clone())) {
                continue;
            }
            let (Some(o), Some(i)) = (
                graph.channel_port(source, Direction::Out, ch),
                graph.channel_port(cap, Direction::In, ch),
            ) else {
                continue;
            };
            want.insert(
                (o.id, i.id),
                LinkSpec {
                    output_node: source,
                    output_port: o.id,
                    input_node: cap,
                    input_port: i.id,
                    junction: j.id.clone(),
                    reference,
                },
            );
        }
    }
}

/// `node.name` of Junction `id`'s JACK port.
pub fn jack_port_name(junction: &str) -> String {
    format!("{}.jack", junction_node_name(junction))
}

/// The JACK port of every Junction (not Cable) whose source is there,
/// with `jack_ports` on; none with it off. A port is known by its playback
/// node; destroying that unloads its loopback, capture node and all. A
/// rename (its JACK client name) waits while a JACK app uses it, as a
/// Junction's does.
fn jack_ports(
    config: &Config,
    graph: &Graph,
    ready: &BTreeMap<String, u32>,
    destroy: &mut Vec<Action>,
    create: &mut Vec<Action>,
    deferred: &mut Vec<String>,
) {
    let mut existing: BTreeMap<&str, &Node> = BTreeMap::new();
    let mut ports: Vec<&Node> = graph
        .nodes
        .values()
        .filter(|n| {
            n.is_junc()
                && n.props.get("junc.role") == Some(Role::JackPort.as_str())
                && n.media_class() == "Stream/Output/Audio"
        })
        .collect();
    ports.sort_by_key(|n| (n.props.number("object.serial").unwrap_or(u32::MAX), n.id));
    for n in ports {
        if existing.contains_key(n.name()) {
            destroy.push(Action::DestroyNode { node: n.id });
        } else {
            existing.insert(n.name(), n);
        }
    }
    let wanted: Vec<JackPortSpec> = if config.jack_ports {
        config
            .junction
            .iter()
            .filter(|j| j.kind == Kind::Junction)
            .filter(|j| ready.contains_key(&junction_node_name(&j.id)))
            .map(|j| JackPortSpec {
                name: jack_port_name(&j.id),
                source: junction_node_name(&j.id),
                description: format!("JUNC {}", j.name),
                channels: j.bus.channels,
                junction: j.id.clone(),
            })
            .collect()
    } else {
        Vec::new()
    };
    // Its ports, not `audio.channels`: pipewire-pulse may leave that out.
    let outputs = |node: u32| {
        graph
            .ports
            .values()
            .filter(|p| p.node == node && p.direction == Direction::Out)
            .count()
    };
    for spec in &wanted {
        match existing.remove(spec.name.as_str()) {
            // Its ports come a moment after the node: none yet is no change.
            Some(n)
                if matches!(outputs(n.id), 0) || outputs(n.id) == usize::from(spec.channels) =>
            {
                if n.description() != spec.description {
                    if is_busy(n.id, graph) {
                        deferred.push(spec.name.clone());
                    } else {
                        destroy.push(Action::DestroyNode { node: n.id });
                        create.push(Action::CreateJackPort(spec.clone()));
                    }
                }
            }
            Some(n) => {
                destroy.push(Action::DestroyNode { node: n.id });
                create.push(Action::CreateJackPort(spec.clone()));
            }
            None => create.push(Action::CreateJackPort(spec.clone())),
        }
    }
    for n in existing.values() {
        destroy.push(Action::DestroyNode { node: n.id });
    }
}

/// A stream JUNC sends to one of its own nodes with `target.object`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamTarget {
    /// The app stream's node id.
    pub stream: u32,
    /// `node.name` it is sent to.
    pub target: String,
    /// Junction (or Cable) id that wants it.
    pub junction: String,
    /// Hold reference, see [`stream_target_ref`].
    pub reference: String,
}

/// The streams JUNC wants moved with `target.object`, which WirePlumber then
/// links (spikes S5, S11):
///
/// - a Cable's target app capture streams, to the Cable;
/// - the app streams of an Exclusive Input (F11), to the Input's gain node:
///   WirePlumber drops its link to the speakers and keeps JUNC's.
///
/// A stream has one target: if two Junctions want the same stream, the
/// first one in the config gets it.
pub fn stream_targets(config: &Config, graph: &Graph) -> Vec<StreamTarget> {
    let mut out = Vec::new();
    let mut taken = HashSet::new();
    let mut want = |stream: u32, target: &str, j: &Junction, kind: &str| {
        if taken.insert(stream) {
            out.push(StreamTarget {
                stream,
                target: target.to_owned(),
                junction: j.id.clone(),
                reference: stream_target_ref(kind, graph, stream),
            });
        }
    };
    for j in config.junction.iter().filter(|j| j.enabled) {
        if j.kind == Kind::Cable
            && let Some(cable) = &j.cable
        {
            let name = junction_node_name(&j.id);
            for s in resolve(&cable.to, Use::CableTarget, graph) {
                if !is_jack(graph, s) {
                    want(s, &name, j, "cable");
                }
            }
        }
        let name = junction_node_name(&j.id);
        // Only once the Junction exists, as for Exclusive below.
        if j.kind == Kind::Junction && graph.node_by_name(&name).is_some_and(Node::is_junc) {
            for app in &j.mic_for {
                for s in resolve(app, Use::MicFor, graph) {
                    if !is_jack(graph, s) {
                        want(s, &name, j, "mic");
                    }
                }
            }
        }
        for i in j.input.iter().filter(|i| i.enabled && i.exclusive) {
            // Only once the gain node exists: a target that names no node
            // sends the app back to the default output.
            let gain = gain_node_name(&j.id, &i.id);
            if !graph.node_by_name(&gain).is_some_and(Node::is_junc) {
                continue;
            }
            for s in resolve(&i.matcher, Use::Input, graph) {
                if graph.nodes.get(&s).is_some_and(Node::is_app_stream) {
                    want(s, &gain, j, "exclusive");
                }
            }
        }
    }
    out
}

/// Hold reference for a stream target: by `object.serial`, so an override
/// of one stream does not hold back the app's next one. `kind` is `cable`,
/// `exclusive` or `mic`.
pub fn stream_target_ref(kind: &str, graph: &Graph, stream: u32) -> String {
    let serial = graph
        .nodes
        .get(&stream)
        .and_then(|n| n.props.number("object.serial"))
        .unwrap_or(stream);
    format!("{kind}/target/{serial}")
}

/// Hold reference for a Cable's target stream.
pub fn cable_target_ref(graph: &Graph, stream: u32) -> String {
    stream_target_ref("cable", graph, stream)
}

/// The stream's `object.serial` if `reference` names a stream target.
pub fn stream_target_serial(reference: &str) -> Option<&str> {
    reference
        .strip_prefix("cable/target/")
        .or_else(|| reference.strip_prefix("exclusive/target/"))
        .or_else(|| reference.strip_prefix("mic/target/"))
}

/// An app (or another tool) uses the node: any link touching it that JUNC
/// did not make.
/// A JACK app: WirePlumber does not move it, so JUNC links its inputs
/// itself instead of setting its `target.object`.
fn is_jack(graph: &Graph, node: u32) -> bool {
    graph.nodes.get(&node).is_some_and(Node::is_jack_client)
}

/// `[bus channel, input]` links from a Junction's source into JACK app
/// `node`: Bus channels to the inputs `app.inputs` names (its inputs from
/// the first one if it names none), mapped as an Input's default (F4).
/// None for any other node.
fn jack_pairs(app: &Match, graph: &Graph, node: u32, bus: u8) -> Vec<[u8; 2]> {
    if !is_jack(graph, node) {
        return Vec::new();
    }
    let inputs: Vec<u8> = app.inputs.clone().unwrap_or_else(|| {
        let n = graph.ports_of(node, Direction::In).count().min(64);
        (1..=u8::try_from(n).unwrap_or(64)).collect()
    });
    default_map(usize::from(bus), inputs.len())
        .into_iter()
        .filter_map(|[from, k]| Some([from, *inputs.get(usize::from(k) - 1)?]))
        .collect()
}

/// Another program links to `node`: an app, a JACK app, a tool. The links
/// of JUNC's own nodes (a JACK port reading the Junction) do not count.
/// Whether destroying JUNC node `n` must wait for its links to go first.
///
/// WirePlumber (0.5.9 and later, `linking.pause-playback`) pauses every
/// media player whose sound reached a sink-like node when that node goes
/// away, following links upstream, as if headphones were pulled out. A
/// gain node is such a node: removing an Input while its app played (or a
/// Listen output while any app played into the Junction) paused the video
/// in the browser (owner, 2026-12-13). So JUNC's own links of a node go
/// first; the node follows in a later round, which juncd holds back a
/// moment longer, until WirePlumber has seen the links go. An Exclusive
/// Input's gain node also waits for WirePlumber's link from the app, gone
/// once the app's `target.object` is cleared.
///
/// GUI meter links do not count: they come and go with the window.
pub fn drains(n: &Node, graph: &Graph) -> bool {
    let gain = n.props.get("junc.role") == Some(Role::InputGain.as_str());
    let ours = |id: u32| graph.nodes.get(&id).is_some_and(Node::is_junc);
    graph.links.values().any(|l| {
        (l.output_node == n.id || l.input_node == n.id)
            && if l.is_junc() {
                l.props.get("junc.role") != Some("meter")
            } else {
                gain && l.input_node == n.id && !ours(l.output_node)
            }
    })
}

fn is_busy(node: u32, graph: &Graph) -> bool {
    let ours = |id: u32| graph.nodes.get(&id).is_some_and(Node::is_junc);
    graph.links.values().any(|l| {
        !l.is_junc()
            && ((l.output_node == node && !ours(l.input_node))
                || (l.input_node == node && !ours(l.output_node)))
    })
}

fn channel_count(n: &Node) -> Option<u8> {
    n.props
        .number("audio.channels")
        .and_then(|c| u8::try_from(c).ok())
}

fn junction_nodes(j: &Junction) -> Vec<NodeSpec> {
    let base =
        |name: String, class: &'static str, role: Role, reference: String, description: String| {
            NodeSpec {
                name,
                description,
                media_class: class,
                channels: j.bus.channels,
                junction: j.id.clone(),
                role,
                reference,
            }
        };
    let mut v = vec![
        base(
            junction_node_name(&j.id),
            "Audio/Source/Virtual",
            Role::Junction,
            j.id.clone(),
            j.name.clone(),
        ),
        base(
            sink_node_name(&j.id),
            "Audio/Sink",
            Role::JunctionSink,
            format!("{}/sink", j.id),
            j.name.clone(),
        ),
    ];
    // Turned off, an Input or Listen output keeps its node: removing it would
    // make WirePlumber pause the apps that played through it (see
    // [`drains`]). Every Input and Listen output has one.
    for i in &j.input {
        v.push(base(
            gain_node_name(&j.id, &i.id),
            "Audio/Duplex/Internal",
            Role::InputGain,
            format!("in/{}", i.id),
            format!("JUNC {} · input {}", j.id, i.id),
        ));
    }
    for l in &j.listen {
        v.push(base(
            listen_node_name(&j.id, &l.id),
            "Audio/Duplex/Internal",
            Role::ListenGain,
            format!("listen/{}", l.id),
            format!("JUNC {} · listen {}", j.id, l.id),
        ));
    }
    v
}

/// Enabled entries are Active when what they name is there, else Waiting.
fn presence(enabled: bool, found: bool) -> Status {
    match (enabled, found) {
        (false, _) => Status::Disabled,
        (true, false) => Status::Waiting,
        (true, true) => Status::Active,
    }
}

/// The links and statuses of one Junction, as they are planned.
struct Wiring<'a> {
    j: &'a Junction,
    graph: &'a Graph,
    held: &'a Held,
    want: &'a mut BTreeMap<(u32, u32), LinkSpec>,
    status: &'a mut Vec<EntityStatus>,
}

impl Wiring<'_> {
    /// Wants the link from `out_ch` of `out_node` to `in_ch` of `in_node`,
    /// unless it is held or a port is missing.
    fn add(&mut self, out_node: u32, out_ch: u8, in_node: u32, in_ch: u8, reference: String) {
        if self.held.contains(&(self.j.id.clone(), reference.clone())) {
            return;
        }
        let (Some(o), Some(i)) = (
            self.graph.channel_port(out_node, Direction::Out, out_ch),
            self.graph.channel_port(in_node, Direction::In, in_ch),
        ) else {
            return;
        };
        self.want.insert(
            (o.id, i.id),
            LinkSpec {
                output_node: out_node,
                output_port: o.id,
                input_node: in_node,
                input_port: i.id,
                junction: self.j.id.clone(),
                reference,
            },
        );
    }

    fn report(&mut self, entity: Entity, status: Status, nodes: Vec<u32>) {
        self.status.push(EntityStatus {
            junction: self.j.id.clone(),
            entity,
            status,
            nodes,
        });
    }

    /// The Junction's nodes are being created; links follow on the next
    /// round. An entry whose source or output is already there reports it:
    /// "waiting" means the app or device is missing, not that JUNC is busy.
    fn pending(&mut self) {
        let (j, graph) = (self.j, self.graph);
        for i in &j.input {
            let on = j.enabled && i.enabled;
            let matched = if on {
                resolve(&i.matcher, Use::Input, graph)
            } else {
                Vec::new()
            };
            self.report(
                Entity::Input(i.id.clone()),
                presence(on, !matched.is_empty()),
                matched,
            );
        }
        for l in &j.listen {
            let on = j.enabled && l.enabled;
            let output = on.then(|| resolve_output(&l.target, graph)).flatten();
            self.report(
                Entity::Listen(l.id.clone()),
                presence(on, output.is_some()),
                output.into_iter().collect(),
            );
        }
    }

    /// An Input's apps or device into its gain node, and the gain node into
    /// the Bus.
    fn input(&mut self, input: &Input, source: u32, gain: Option<u32>) {
        let (j, graph, bus) = (self.j, self.graph, self.j.bus.channels);
        let entity = Entity::Input(input.id.clone());
        if !j.enabled {
            self.report(entity, Status::Disabled, vec![]);
            return;
        }
        // An Input turned off keeps its links and is silenced instead (its
        // gain node at 0 %, see `Reconciler::track_volumes`): nothing in the
        // graph changes, so the app plays on, and on the speakers it also
        // plays without a click. Asahi's speaker DSP clicked whenever the
        // app's links into the Junction came or went (owner, 2026-12-13).
        let matched = resolve(&input.matcher, Use::Input, graph);
        if let Some(gain) = gain {
            for ch in 1..=bus {
                self.add(gain, ch, source, ch, format!("gain/{}/{ch}", input.id));
            }
            for &src in &matched {
                let n_src = graph.ports_of(src, Direction::Out).count();
                let pairs = input
                    .links
                    .clone()
                    .unwrap_or_else(|| default_map(n_src, usize::from(bus)));
                for pair in pairs {
                    if !input.suppressed.contains(&pair) {
                        let reference = LinkRef {
                            part: Part::Input(input.id.clone()),
                            pair,
                        };
                        self.add(src, pair[0], gain, pair[1], reference.to_string());
                    }
                }
            }
        }
        let s = presence(input.enabled, !matched.is_empty());
        let nodes = if input.enabled { matched } else { vec![] };
        self.report(entity, s, nodes);
    }

    /// The Bus into a Listen output's node, and that node into the output.
    fn listen(&mut self, listen: &Listen, source: u32, node: Option<u32>) {
        let (j, graph, bus) = (self.j, self.graph, self.j.bus.channels);
        let entity = Entity::Listen(listen.id.clone());
        if !j.enabled || !listen.enabled {
            self.report(entity, Status::Disabled, vec![]);
            return;
        }
        let output = resolve_output(&listen.target, graph);
        if let (Some(lg), Some(out)) = (node, output) {
            for ch in 1..=bus {
                self.add(source, ch, lg, ch, format!("listen/{}/bus/{ch}", listen.id));
            }
            let n_out = graph.ports_of(out, Direction::In).count();
            let pairs = listen
                .links
                .clone()
                .unwrap_or_else(|| default_map(usize::from(bus), n_out));
            for pair in pairs {
                if !listen.suppressed.contains(&pair) {
                    let reference = LinkRef {
                        part: Part::Listen(listen.id.clone()),
                        pair,
                    };
                    self.add(lg, pair[0], out, pair[1], reference.to_string());
                }
            }
        }
        self.report(
            entity,
            presence(true, output.is_some()),
            output.into_iter().collect(),
        );
    }

    /// A JACK app that `target` names, linked from the Bus by JUNC; other
    /// apps WirePlumber links once `stream_targets` points them here (spike
    /// S11), as JUNC links of its own would mix with its default routing.
    fn targets(
        &mut self,
        target: &Match,
        using: Use,
        source: u32,
        name: impl Fn(u8, u8) -> String,
    ) -> Vec<u32> {
        let (j, graph, bus) = (self.j, self.graph, self.j.bus.channels);
        let found = if j.enabled {
            resolve(target, using, graph)
        } else {
            Vec::new()
        };
        for &t in &found {
            for [from, to] in jack_pairs(target, graph, t, bus) {
                self.add(source, from, t, to, name(from, to));
            }
        }
        found
    }
}

fn junction_links(
    j: &Junction,
    graph: &Graph,
    ready: &BTreeMap<String, u32>,
    held: &Held,
    want: &mut BTreeMap<(u32, u32), LinkSpec>,
    status: &mut Vec<EntityStatus>,
) {
    let mut w = Wiring {
        j,
        graph,
        held,
        want,
        status,
    };
    let source = ready.get(&junction_node_name(&j.id)).copied();
    let sink = ready.get(&sink_node_name(&j.id)).copied();
    w.report(
        Entity::Junction,
        if j.enabled {
            Status::Active
        } else {
            Status::Disabled
        },
        source.into_iter().chain(sink).collect(),
    );
    let (Some(source), Some(sink)) = (source, sink) else {
        w.pending();
        return;
    };
    // Whatever is played into the Junction sink reaches the Bus.
    for ch in 1..=j.bus.channels {
        w.add(sink, ch, source, ch, format!("sink/{ch}"));
    }
    for input in &j.input {
        let gain = ready.get(&gain_node_name(&j.id, &input.id)).copied();
        w.input(input, source, gain);
    }
    for listen in &j.listen {
        let node = ready.get(&listen_node_name(&j.id, &listen.id)).copied();
        w.listen(listen, source, node);
    }
    if j.kind == Kind::Cable
        && let Some(cable) = &j.cable
    {
        let targets = w.targets(&cable.to, Use::CableTarget, source, |from, to| {
            format!("cable/{from}->{to}")
        });
        let s = presence(j.enabled, !targets.is_empty());
        w.report(Entity::CableTarget, s, targets);
    }
    // Like a Cable's app: an app's capture streams come here once
    // `stream_targets` names this Junction as their target.
    if j.kind == Kind::Junction {
        for (n, app) in j.mic_for.iter().enumerate() {
            let streams = w.targets(app, Use::MicFor, source, |from, to| {
                format!("mic/{n}/{from}->{to}")
            });
            let s = presence(j.enabled, !streams.is_empty());
            w.report(Entity::MicFor(n), s, streams);
        }
    }
}
