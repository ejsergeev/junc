// SPDX-License-Identifier: GPL-3.0-or-later

//! Planner against the mock backend on recorded graphs (hardware layer 1).

use junc_core::backend::{Action, Backend, MockBackend};
use junc_core::config;
use junc_core::graph::{Direction, Graph, Props};
use junc_core::matcher::{Use, resolve};
use junc_core::model::{Config, Match};
use junc_core::plan::{Entity, Held, Status, default_map, plan, sink_node_name};
use proptest::prelude::*;
use std::path::Path;

fn graph(name: &str) -> Graph {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/graphs")
        .join(name);
    Graph::from_pw_dump(&std::fs::read_to_string(p).expect("fixture")).expect("pw-dump")
}

fn cfg(toml: &str) -> Config {
    match config::load(toml, "test.toml") {
        Ok(l) => l.config,
        Err(d) => panic!(
            "{}",
            d.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        ),
    }
}

/// Plans and applies until nothing is left to do. Returns the rounds taken.
fn converge(b: &mut MockBackend, c: &Config, held: &Held) -> usize {
    for round in 1..=8 {
        let p = plan(c, b.graph(), held);
        if p.is_empty() {
            return round - 1;
        }
        for a in &p.actions {
            b.apply(a)
                .unwrap_or_else(|e| panic!("round {round}: {a}: {e}"));
        }
    }
    panic!("did not converge in 8 rounds");
}

fn node_id(b: &MockBackend, name: &str) -> u32 {
    b.graph()
        .node_by_name(name)
        .unwrap_or_else(|| panic!("no node {name}"))
        .id
}

/// (output node name, out channel) -> (input node name, in channel) for JUNC links.
fn junc_links(b: &MockBackend) -> Vec<(String, u32, String, u32)> {
    let g = b.graph();
    let mut v: Vec<_> = g
        .links
        .values()
        .filter(|l| l.is_junc())
        .map(|l| {
            let o = &g.ports[&l.output_port];
            let i = &g.ports[&l.input_port];
            (
                g.nodes[&l.output_node].name().to_owned(),
                o.index + 1,
                g.nodes[&l.input_node].name().to_owned(),
                i.index + 1,
            )
        })
        .collect();
    v.sort();
    v
}

const ZOOM: &str = r#"
schema = 1
[[junction]]
id = "zoom"
name = "Zoom Mic"
[[junction.input]]
id = "firefox"
match = { binary = "firefox" }
[[junction.input]]
id = "mic"
match = { device = "fake.hwin" }
[[junction.listen]]
id = "hp"
target = "default"
"#;

#[test]
fn builds_a_junction_and_is_idempotent() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let c = cfg(ZOOM);
    let rounds = converge(&mut b, &c, &Held::new());
    assert_eq!(
        rounds, 4,
        "nodes first, links once their ports exist, then the JACK port and \
         its links"
    );
    for n in [
        "junc.zoom",
        "junc.zoom.sink",
        "junc.zoom.in.firefox",
        "junc.zoom.in.mic",
        "junc.zoom.listen.hp",
    ] {
        node_id(&b, n);
    }
    let links = junc_links(&b);
    let from = |src: &str, dst: &str| {
        links
            .iter()
            .filter(|l| l.0 == src && l.2 == dst)
            .map(|l| (l.1, l.3))
            .collect::<Vec<_>>()
    };
    // Both Firefox streams (same node.name) feed the gain node 1:1.
    assert_eq!(
        from("Firefox", "junc.zoom.in.firefox"),
        [(1, 1), (1, 1), (2, 2), (2, 2)]
    );
    // Mono mic feeds both Bus channels.
    assert_eq!(from("fake.hwin", "junc.zoom.in.mic"), [(1, 1), (1, 2)]);
    assert_eq!(from("junc.zoom.in.firefox", "junc.zoom"), [(1, 1), (2, 2)]);
    assert_eq!(from("junc.zoom.sink", "junc.zoom"), [(1, 1), (2, 2)]);
    assert_eq!(from("junc.zoom", "junc.zoom.listen.hp"), [(1, 1), (2, 2)]);
    assert_eq!(
        from("junc.zoom.listen.hp", "fake.hp"),
        [(1, 1), (2, 2)],
        "default sink is fake.hp"
    );
    // Spotify and Discord are untouched.
    assert!(links.iter().all(|l| l.0 != "spotify" && l.2 != "Discord"));
    assert!(plan(&c, b.graph(), &Held::new()).is_empty());
}

#[test]
fn app_restart_relinks_and_missing_apps_wait() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let c = cfg(ZOOM);
    converge(&mut b, &c, &Held::new());
    let firefox: Vec<u32> = b
        .graph()
        .nodes
        .values()
        .filter(|n| n.name() == "Firefox")
        .map(|n| n.id)
        .collect();
    for id in &firefox {
        b.remove_node(*id);
    }
    let p = plan(&c, b.graph(), &Held::new());
    assert!(
        p.is_empty(),
        "links went away with the app: {:?}",
        p.actions
    );
    let st = p
        .status
        .iter()
        .find(|s| s.entity == Entity::Input("firefox".into()))
        .expect("status");
    assert_eq!(st.status, Status::Waiting);
    // Firefox comes back with a new node id.
    let props: Props = [
        ("media.class", "Stream/Output/Audio"),
        ("node.name", "Firefox"),
        ("application.name", "Firefox"),
        ("application.process.binary", "firefox"),
    ]
    .into_iter()
    .collect();
    b.add_node(props, 2);
    assert_eq!(converge(&mut b, &c, &Held::new()), 1, "one round re-links");
    assert_eq!(
        junc_links(&b).iter().filter(|l| l.0 == "Firefox").count(),
        2
    );
}

#[test]
fn disabling_keeps_nodes_and_drops_routing() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    converge(&mut b, &cfg(ZOOM), &Held::new());
    let off = cfg(&ZOOM.replace(
        "name = \"Zoom Mic\"",
        "name = \"Zoom Mic\"\nenabled = false",
    ));
    converge(&mut b, &off, &Held::new());
    node_id(&b, "junc.zoom");
    node_id(&b, "junc.zoom.sink");
    let links = junc_links(&b);
    assert!(
        links
            .iter()
            .filter(|l| l.2 == "junc.zoom")
            .all(|l| l.0 == "junc.zoom.sink"),
        "only the sink feeds the Bus: {links:?}"
    );
    let st = plan(&off, b.graph(), &Held::new()).status;
    assert!(
        st.iter()
            .filter(|s| s.entity != Entity::Junction)
            .all(|s| s.status == Status::Disabled)
    );
}

#[test]
fn an_input_turned_off_keeps_its_node_and_links() {
    // Removing the gain node would make WirePlumber pause the browser, and
    // relinking clicked on Asahi's speakers: an Input turned off is silenced
    // (its volume, by the reconciler) and nothing in the graph changes.
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    converge(&mut b, &cfg(ZOOM), &Held::new());
    let gain = node_id(&b, "junc.zoom.in.firefox");
    let links = junc_links(&b);
    let off = cfg(&ZOOM.replace(
        "match = { binary = \"firefox\" }",
        "match = { binary = \"firefox\" }\nenabled = false",
    ));
    let p = plan(&off, b.graph(), &Held::new());
    assert!(p.is_empty(), "{:?}", p.actions);
    assert_eq!(node_id(&b, "junc.zoom.in.firefox"), gain);
    assert_eq!(junc_links(&b), links);
    let st = p
        .status
        .iter()
        .find(|s| s.entity == Entity::Input("firefox".into()))
        .expect("status");
    assert_eq!(st.status, Status::Disabled);
}

#[test]
fn removing_an_input_unlinks_it_before_destroying_its_node() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    converge(&mut b, &cfg(ZOOM), &Held::new());
    let gain = node_id(&b, "junc.zoom.in.firefox");
    let without = cfg(&ZOOM.replace(
        "[[junction.input]]\nid = \"firefox\"\nmatch = { binary = \"firefox\" }\n",
        "",
    ));
    // First round: only links go, the node drains.
    let p = plan(&without, b.graph(), &Held::new());
    assert_eq!(p.draining, [gain]);
    assert!(
        !p.actions
            .iter()
            .any(|a| matches!(a, Action::DestroyNode { .. })),
        "{:?}",
        p.actions
    );
    assert!(
        p.actions
            .iter()
            .any(|a| matches!(a, Action::DestroyLink { .. }))
    );
    for a in &p.actions {
        b.apply(a).expect("apply");
    }
    assert!(junc_links(&b).iter().all(|l| l.0 != "Firefox"));
    // Then, with nothing linked to it, the node itself.
    let p = plan(&without, b.graph(), &Held::new());
    assert!(p.draining.is_empty());
    assert!(p.actions.contains(&Action::DestroyNode { node: gain }));
    converge(&mut b, &without, &Held::new());
    assert!(b.graph().node_by_name("junc.zoom.in.firefox").is_none());
}

#[test]
fn an_exclusive_input_waits_for_wireplumber_to_let_go() {
    // WirePlumber's own link from the app (made for `target.object`) also
    // keeps the gain node until it goes.
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    converge(&mut b, &cfg(ZOOM), &Held::new());
    let gain = node_id(&b, "junc.zoom.in.firefox");
    // Two Firefox streams share the name: the first will do.
    let firefox = b
        .graph()
        .nodes
        .values()
        .filter(|n| n.name() == "Firefox")
        .map(|n| n.id)
        .min()
        .expect("Firefox");
    let out = b
        .graph()
        .ports_of(firefox, Direction::Out)
        .next()
        .expect("port")
        .id;
    let inp = b
        .graph()
        .ports_of(gain, Direction::In)
        .next()
        .expect("port")
        .id;
    let wp = b.add_foreign_link(out, inp).expect("link");
    let without = cfg(&ZOOM.replace(
        "[[junction.input]]\nid = \"firefox\"\nmatch = { binary = \"firefox\" }\n",
        "",
    ));
    for _ in 0..3 {
        let p = plan(&without, b.graph(), &Held::new());
        assert!(!p.actions.contains(&Action::DestroyNode { node: gain }));
        for a in &p.actions {
            b.apply(a).expect("apply");
        }
    }
    b.remove_link(wp);
    converge(&mut b, &without, &Held::new());
    assert!(b.graph().node_by_name("junc.zoom.in.firefox").is_none());
}

#[test]
fn removing_from_config_cleans_up_only_junc_objects() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let before_nodes = b.graph().nodes.len();
    let before_links = b.graph().links.clone();
    converge(&mut b, &cfg(ZOOM), &Held::new());
    converge(&mut b, &cfg("schema = 1\n"), &Held::new());
    assert_eq!(b.graph().nodes.len(), before_nodes);
    assert_eq!(
        b.graph().links,
        before_links,
        "foreign links survive untouched"
    );
}

#[test]
fn rename_recreates_when_idle_and_waits_while_in_use() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    converge(&mut b, &cfg(ZOOM), &Held::new());
    // Discord starts recording from the Junction.
    let src = node_id(&b, "junc.zoom");
    let discord = node_id(&b, "Discord");
    let out = b
        .graph()
        .ports_of(src, Direction::Out)
        .next()
        .expect("port")
        .id;
    let inp = b
        .graph()
        .ports_of(discord, Direction::In)
        .next()
        .expect("port")
        .id;
    let rec = b.add_foreign_link(out, inp).expect("link");
    let renamed = cfg(&ZOOM.replace("Zoom Mic", "Meeting Mic"));
    let p = plan(&renamed, b.graph(), &Held::new());
    // The source Discord records from waits; the idle sink is recreated,
    // its links first (it drains), the idle JACK port once that is done;
    // gain nodes are not renamed at all.
    assert!(
        !p.actions.contains(&Action::DestroyNode { node: src }),
        "{:?}",
        p.actions
    );
    assert_eq!(p.deferred, ["junc.zoom"]);
    let sink = node_id(&b, "junc.zoom.sink");
    let jack = node_id(&b, "junc.zoom.jack");
    assert_eq!(p.draining, [sink]);
    assert!(!p.actions.contains(&Action::DestroyNode { node: jack }));
    assert!(
        !p.actions
            .iter()
            .any(|a| matches!(a, Action::DestroyNode { .. })),
        "{:?}",
        p.actions
    );
    // Discord stops; the rename goes through and routing is rebuilt.
    b.remove_link(rec);
    converge(&mut b, &renamed, &Held::new());
    let desc = b
        .graph()
        .node_by_name("junc.zoom")
        .map(|n| n.description().to_owned());
    assert_eq!(desc.as_deref(), Some("Meeting Mic"));
    assert!(plan(&renamed, b.graph(), &Held::new()).deferred.is_empty());
    assert_eq!(
        junc_links(&b).iter().filter(|l| l.0 == "Firefox").count(),
        4
    );
}

#[test]
fn nodes_from_before_link_groups_are_renewed_when_idle() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let zoom = cfg(ZOOM);
    converge(&mut b, &zoom, &Held::new());
    // Every node of a Junction shares one link group (WirePlumber follows
    // it to switch a Bluetooth headset mic to its call profile); its JACK
    // port is pipewire-pulse's loopback, with the module's own.
    for n in b
        .graph()
        .nodes
        .values()
        .filter(|n| n.is_junc() && n.props.get("junc.role") != Some("jack-port"))
    {
        assert_eq!(
            n.props.get("node.link-group"),
            Some("junc-zoom"),
            "{}",
            n.name()
        );
    }
    // Nodes made by an older juncd have none: renewed, but the source an app
    // records from waits.
    let src = node_id(&b, "junc.zoom");
    let sink = node_id(&b, "junc.zoom.sink");
    for id in [src, sink] {
        b.graph_mut()
            .nodes
            .get_mut(&id)
            .expect("node")
            .props
            .remove("node.link-group");
    }
    let discord = node_id(&b, "Discord");
    let out = b
        .graph()
        .ports_of(src, Direction::Out)
        .next()
        .expect("port")
        .id;
    let inp = b
        .graph()
        .ports_of(discord, Direction::In)
        .next()
        .expect("port")
        .id;
    let rec = b.add_foreign_link(out, inp).expect("link");
    let p = plan(&zoom, b.graph(), &Held::new());
    assert_eq!(p.deferred, ["junc.zoom"]);
    assert_eq!(p.draining, [sink]);
    assert!(!p.actions.contains(&Action::DestroyNode { node: src }));
    b.remove_link(rec);
    converge(&mut b, &zoom, &Held::new());
    assert_eq!(
        b.graph()
            .node_by_name("junc.zoom")
            .and_then(|n| n.props.get("node.link-group")),
        Some("junc-zoom")
    );
    assert!(plan(&zoom, b.graph(), &Held::new()).actions.is_empty());
}

#[test]
fn bus_resize_recreates_the_nodes() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    converge(&mut b, &cfg(ZOOM), &Held::new());
    let wide = cfg(&ZOOM.replace(
        "name = \"Zoom Mic\"",
        "name = \"Zoom Mic\"\nbus = { channels = 4 }",
    ));
    converge(&mut b, &wide, &Held::new());
    let src = node_id(&b, "junc.zoom");
    assert_eq!(b.graph().ports_of(src, Direction::In).count(), 4);
}

#[test]
fn held_links_are_not_recreated() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let c = cfg(ZOOM);
    converge(&mut b, &c, &Held::new());
    let victim = b
        .graph()
        .links
        .values()
        .find(|l| l.props.get("junc.ref") == Some("in/mic/1->2"))
        .expect("link")
        .id;
    b.remove_link(victim); // another tool removed it
    let held: Held = [("zoom".to_owned(), "in/mic/1->2".to_owned())]
        .into_iter()
        .collect();
    assert!(
        plan(&c, b.graph(), &held).is_empty(),
        "held: wait for Restore / Leave as is"
    );
    assert_eq!(
        converge(&mut b, &c, &Held::new()),
        1,
        "Restore recreates it"
    );
}

#[test]
fn foreign_link_on_the_same_ports_is_respected() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let c = cfg(ZOOM);
    converge(&mut b, &c, &Held::new());
    let l = b
        .graph()
        .links
        .values()
        .find(|l| l.props.get("junc.ref") == Some("in/mic/1->1"))
        .cloned()
        .expect("link");
    b.remove_link(l.id);
    b.add_foreign_link(l.output_port, l.input_port);
    assert!(
        plan(&c, b.graph(), &Held::new()).is_empty(),
        "no duplicate link next to a foreign one"
    );
}

#[test]
fn cable_delivers_to_the_recording_app() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let c = cfg(r#"
schema = 1
[[junction]]
id = "ff-discord"
name = "Firefox → Discord"
kind = "cable"
[[junction.input]]
id = "firefox"
match = { binary = "firefox" }
[junction.cable]
to = { binary = "Discord" }
"#);
    converge(&mut b, &c, &Held::new());
    // WirePlumber links Discord to the Cable once its stream targets it
    // (spike S11); JUNC sets the target and makes no link into Discord.
    let discord = resolve(
        &Match {
            binary: Some("Discord".into()),
            ..Match::default()
        },
        Use::CableTarget,
        b.graph(),
    );
    assert!(!discord.is_empty());
    for d in &discord {
        assert_eq!(
            b.graph().targets.get(d).map(String::as_str),
            Some("junc.ff_discord")
        );
    }
    let links = junc_links(&b);
    assert!(!links.iter().any(|l| l.2 == "Discord"), "{links:?}");
    assert!(
        links
            .iter()
            .any(|l| l.0 == "firefox" || l.2 == "junc.ff_discord.in.firefox"),
        "{links:?}"
    );
    assert!(
        b.graph()
            .node_by_name(&sink_node_name("ff-discord"))
            .is_some()
    );
}

/// REAPER on pipewire-jack with six inputs and six outputs: no media class,
/// only the JACK client's keys (owner, 2026-12-12).
fn add_reaper(b: &mut MockBackend) -> u32 {
    let props: Props = [
        ("node.name", "REAPER"),
        ("client.api", "jack"),
        ("client.name", "REAPER"),
        ("media.type", "Audio"),
        ("media.category", "Duplex"),
    ]
    .into_iter()
    .collect();
    b.add_node(props, 6)
}

fn grabber(mic: &str) -> Config {
    cfg(&format!(
        r#"
schema = 1
[[junction]]
id = "grabber"
name = "Grabber"
mic_for = [{mic}]
"#
    ))
}

#[test]
fn a_jack_apps_midi_ports_are_not_its_inputs() {
    // Owner, 2026-12-22: REAPER lists `MIDI Input 2` first (port.id 0),
    // then in1, in2…; `inputs = [1, 2]` meant in1 and in2, yet the
    // Junction's left channel went into the MIDI port.
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let reaper = add_reaper(&mut b);
    let g = b.graph_mut();
    for p in g.ports.values_mut().filter(|p| p.node == reaper) {
        p.index += 1;
    }
    let midi = 9_000;
    g.ports.insert(
        midi,
        junc_core::graph::Port {
            id: midi,
            node: reaper,
            direction: Direction::In,
            index: 0,
            channel: None,
            monitor: false,
            name: "MIDI Input 2".into(),
            serial: Some(midi),
            midi: true,
        },
    );
    let c = grabber(r#"{ app = "REAPER", inputs = [1, 2] }"#);
    converge(&mut b, &c, &Held::new());
    let g = b.graph();
    let mut into: Vec<(u32, &str)> = g
        .links
        .values()
        .filter(|l| l.is_junc() && l.input_node == reaper)
        .map(|l| {
            (
                g.ports[&l.output_port].index,
                g.ports[&l.input_port].name.as_str(),
            )
        })
        .collect();
    into.sort_unstable();
    assert_eq!(into, [(0, "playback_AUX0"), (1, "playback_AUX1")]);
}

#[test]
fn a_jack_app_hears_its_junction_on_the_inputs_it_names() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let reaper = add_reaper(&mut b);
    // REAPER takes the sound card on its first inputs itself.
    let card = b
        .graph()
        .nodes
        .values()
        .find(|n| n.kind() == junc_core::graph::NodeKind::Source && !n.is_junc())
        .map(|n| n.id)
        .expect("a source");
    let (o, i) = (
        b.graph()
            .channel_port(card, Direction::Out, 1)
            .expect("out")
            .id,
        b.graph()
            .channel_port(reaper, Direction::In, 1)
            .expect("in")
            .id,
    );
    b.add_foreign_link(o, i);
    let c = grabber(r#"{ app = "REAPER", inputs = [5, 6] }"#);
    converge(&mut b, &c, &Held::new());
    let into_reaper: Vec<_> = junc_links(&b)
        .into_iter()
        .filter(|l| l.2 == "REAPER")
        .collect();
    assert_eq!(
        into_reaper,
        [
            ("junc.grabber".into(), 1, "REAPER".into(), 5),
            ("junc.grabber".into(), 2, "REAPER".into(), 6),
        ]
    );
    // WirePlumber does not move a JACK app: no target for it.
    assert_eq!(b.graph().targets.get(&reaper), None);
    let st = plan(&c, b.graph(), &Held::new()).status;
    let mic = st
        .iter()
        .find(|s| s.entity == Entity::MicFor(0))
        .expect("mic_for status");
    assert_eq!(
        (mic.status, mic.nodes.as_slice()),
        (Status::Active, &[reaper][..])
    );
    // The card's own link stays.
    assert!(b.graph().links.values().any(|l| l.input_port == i));

    // REAPER restarts: its new node is linked again.
    b.remove_node(reaper);
    assert!(junc_links(&b).iter().all(|l| l.2 != "REAPER"));
    add_reaper(&mut b);
    converge(&mut b, &c, &Held::new());
    assert_eq!(junc_links(&b).iter().filter(|l| l.2 == "REAPER").count(), 2);
}

#[test]
fn a_jack_app_without_inputs_named_hears_its_first_ones() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    add_reaper(&mut b);
    converge(&mut b, &grabber(r#"{ app = "REAPER" }"#), &Held::new());
    let ins: Vec<u32> = junc_links(&b)
        .into_iter()
        .filter(|l| l.2 == "REAPER")
        .map(|l| l.3)
        .collect();
    assert_eq!(ins, [1, 2]);
}

#[test]
fn a_cable_delivers_to_a_jack_app_by_links() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let reaper = add_reaper(&mut b);
    let c = cfg(r#"
schema = 1
[[junction]]
id = "ff-reaper"
name = "Firefox → REAPER"
kind = "cable"
[[junction.input]]
id = "firefox"
match = { binary = "firefox" }
[junction.cable]
to = { app = "REAPER", inputs = [3, 4] }
"#);
    converge(&mut b, &c, &Held::new());
    let ins: Vec<_> = junc_links(&b)
        .into_iter()
        .filter(|l| l.2 == "REAPER")
        .map(|l| (l.0, l.1, l.3))
        .collect();
    assert_eq!(
        ins,
        [
            ("junc.ff_reaper".into(), 1, 3),
            ("junc.ff_reaper".into(), 2, 4)
        ]
    );
    assert_eq!(b.graph().targets.get(&reaper), None);
}

#[test]
fn inputs_belong_to_a_jack_target_only() {
    for (toml, what) in [
        (
            r#"
schema = 1
[[junction]]
id = "a"
name = "A"
[[junction.input]]
id = "x"
match = { binary = "firefox", inputs = [1] }
"#,
            "an Input",
        ),
        (
            r#"
schema = 1
[[junction]]
id = "a"
name = "A"
mic_for = [{ app = "REAPER", inputs = [0, 2] }]
"#,
            "input 0",
        ),
        (
            r#"
schema = 1
[[junction]]
id = "a"
name = "A"
mic_for = [{ app = "REAPER", inputs = [] }]
"#,
            "no inputs",
        ),
    ] {
        assert!(
            config::load(toml, "t.toml").is_err(),
            "{what} must be refused"
        );
    }
}

const JACK: &str = r#"
schema = 1
jack_ports = true
[[junction]]
id = "grabber"
name = "Grabber"
[[junction]]
id = "ff-discord"
name = "Firefox → Discord"
kind = "cable"
[[junction.input]]
id = "firefox"
match = { binary = "firefox" }
[junction.cable]
to = { binary = "Discord" }
"#;

/// The JACK port of Junction `grabber`: its playback node.
fn jack_port(b: &MockBackend) -> Option<(u32, String, bool)> {
    b.graph().node_by_name("junc.grabber.jack").map(|n| {
        (
            n.id,
            n.description().to_owned(),
            n.props.flag("node.physical"),
        )
    })
}

/// Owner, 2026-12-12, on by default since 2026-12-13:
/// with `jack_ports`, each Junction
/// (not a Cable) gets a loopback JACK apps take for a sound card; off,
/// it goes, capture node and all. A rename waits while REAPER uses it.
#[test]
fn jack_ports_show_junctions_to_jack_apps() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let on = cfg(JACK);
    converge(&mut b, &on, &Held::new());
    let (port, name, physical) = jack_port(&b).expect("Grabber's JACK port");
    assert_eq!(name, "JUNC Grabber");
    assert!(physical);
    assert!(
        b.graph().node_by_name("junc.ff_discord.jack").is_none(),
        "a Cable has none"
    );
    // It reads the Junction, which is not busy for that (a rename of the
    // idle Junction goes through).
    let renamed = cfg(&JACK.replace("name = \"Grabber\"", "name = \"Grab\""));
    let p = plan(&renamed, b.graph(), &Held::new());
    assert!(p.deferred.is_empty(), "{:?}", p.deferred);
    // REAPER takes the JACK port: now a rename of the port waits.
    let reaper = add_reaper(&mut b);
    let out = b
        .graph()
        .ports_of(port, Direction::Out)
        .next()
        .expect("port")
        .id;
    let inp = b
        .graph()
        .ports_of(reaper, Direction::In)
        .nth(3)
        .expect("in4")
        .id;
    let take = b.add_foreign_link(out, inp).expect("link");
    // The Junction waits too: renewing it would drop the port, and REAPER
    // never reconnects by itself.
    let p = plan(&renamed, b.graph(), &Held::new());
    assert_eq!(
        p.deferred,
        ["junc.grabber", "junc.grabber.jack"],
        "{:?}",
        p.actions
    );
    assert!(!p.actions.contains(&Action::DestroyNode { node: port }));
    // REAPER lets go: both follow the name.
    b.remove_link(take);
    converge(&mut b, &renamed, &Held::new());
    assert_eq!(jack_port(&b).map(|p| p.1).as_deref(), Some("JUNC Grab"));
    assert_eq!(
        b.graph()
            .node_by_name("junc.grabber")
            .map(|n| n.description().to_owned())
            .as_deref(),
        Some("Grab")
    );
    // Off: the port goes, its capture node with it.
    converge(
        &mut b,
        &cfg(&JACK.replace("jack_ports = true", "jack_ports = false")),
        &Held::new(),
    );
    assert!(jack_port(&b).is_none());
    assert!(b.graph().node_by_name("junc.grabber.jack.in").is_none());
    assert!(b.graph().node_by_name("junc.grabber").is_some());
}

#[test]
fn duplicate_junc_nodes_are_removed() {
    let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
    let c = cfg(ZOOM);
    converge(&mut b, &c, &Held::new());
    // A second junc.zoom, as if a create had raced a snapshot. Real nodes all
    // carry object.serial; the mock's do not, so give the original one.
    let orig = node_id(&b, "junc.zoom");
    if let Some(n) = b.graph_mut().nodes.get_mut(&orig) {
        n.props.set("object.serial", "100");
    }
    let props = b
        .graph()
        .node_by_name("junc.zoom")
        .expect("node")
        .props
        .clone();
    let mut later = props.clone();
    later.set("object.serial", "999999");
    let dup = b.add_node(later, 2);
    let p = plan(&c, b.graph(), &Held::new());
    assert!(
        p.actions.contains(&Action::DestroyNode { node: dup }),
        "{:?}",
        p.actions
    );
    converge(&mut b, &c, &Held::new());
    assert_eq!(
        b.graph()
            .nodes
            .values()
            .filter(|n| n.name() == "junc.zoom")
            .count(),
        1
    );
}

#[test]
fn default_mapping() {
    assert_eq!(default_map(1, 2), [[1, 1], [1, 2]]);
    assert_eq!(default_map(1, 1), [[1, 1]]);
    assert_eq!(default_map(2, 4), [[1, 1], [2, 2]]);
    assert_eq!(default_map(6, 2), [[1, 1], [2, 2]]);
    assert!(default_map(0, 2).is_empty());
}

// --- invariant: never touch what is not ours, always converge ------------

const FIXTURES: [&str; 6] = [
    "apps-browser-two-streams.json",
    "asahi-m1-j293.json",
    "snd-aloop-proaudio.json",
    "komplete-audio-2-stereo.json",
    "bt-airpods-a2dp.json",
    "bt-pixel-buds-2a-hfp.json",
];

fn arb_config(names: Vec<String>) -> impl Strategy<Value = String> {
    let target = proptest::sample::select(names);
    let input = (
        target.clone(),
        any::<bool>(),
        proptest::option::of((1u8..4, 1u8..8)),
    )
        .prop_map(|(t, enabled, link)| {
            let links = link
                .map(|(a, b)| format!("\nlinks = [[{a}, {b}]]"))
                .unwrap_or_default();
            format!("match = {{ device = \"{t}\" }}\nenabled = {enabled}{links}")
        });
    let junction = (
        1u8..9,
        any::<bool>(),
        proptest::collection::vec(input, 0..4),
        any::<bool>(),
    );
    proptest::collection::vec(junction, 1..4).prop_map(|js| {
        let mut s = String::from("schema = 1\n");
        for (n, (ch, enabled, inputs, listen)) in js.into_iter().enumerate() {
            s += &format!("[[junction]]\nid = \"j{n}\"\nname = \"J {n}\"\nenabled = {enabled}\nbus = {{ channels = {ch} }}\n");
            for (k, body) in inputs.into_iter().enumerate() {
                s += &format!("[[junction.input]]\nid = \"i{k}\"\n{body}\n");
            }
            if listen {
                s += "[[junction.listen]]\nid = \"out\"\ntarget = \"default\"\n";
            }
        }
        s
    })
}

fn fixture_and_config() -> impl Strategy<Value = (&'static str, String)> {
    proptest::sample::select(FIXTURES.to_vec()).prop_flat_map(|f| {
        let mut names: Vec<String> = graph(f)
            .nodes
            .values()
            .map(|n| n.name().to_owned())
            .collect();
        names.push("not-plugged-in".into());
        (Just(f), arb_config(names))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn never_touches_foreign_objects_and_converges((fixture, text) in fixture_and_config()) {
        let g = graph(fixture);
        let foreign_nodes: Vec<u32> = g.nodes.keys().copied().collect();
        let foreign_links = g.links.clone();
        let Ok(loaded) = config::load(&text, "gen.toml") else { return Ok(()) };
        let mut b = MockBackend::new(g);
        // MockBackend refuses foreign changes, so converge() would panic on any.
        converge(&mut b, &loaded.config, &Held::new());
        prop_assert!(plan(&loaded.config, b.graph(), &Held::new()).is_empty());
        for id in &foreign_nodes {
            prop_assert!(b.graph().nodes.contains_key(id), "foreign node {} removed", id);
        }
        for (id, l) in &foreign_links {
            prop_assert_eq!(b.graph().links.get(id), Some(l));
        }
        // Removing everything from the config restores the original graph.
        converge(&mut b, &Config::default(), &Held::new());
        prop_assert_eq!(&b.graph().links, &foreign_links);
        prop_assert_eq!(b.graph().nodes.keys().copied().collect::<Vec<_>>(), foreign_nodes);
    }
}

/// F2: a chain of Junctions, each an Input of the next, `depth` levels of
/// nesting above `j0`, which captures Firefox.
fn chain(depth: usize) -> Config {
    let mut text = String::from(
        "schema = 1\n[[junction]]\nid = \"j0\"\nname = \"J0\"\n\
         [[junction.input]]\nid = \"firefox\"\nmatch = { binary = \"firefox\" }\n",
    );
    for k in 1..=depth {
        text.push_str(&format!(
            "[[junction]]\nid = \"j{k}\"\nname = \"J{k}\"\n\
             [[junction.input]]\nid = \"below\"\nmatch = {{ junction = \"j{}\" }}\n",
            k - 1
        ));
    }
    cfg(&text)
}

#[test]
fn nesting_one_to_four_deep_converges_and_routes_every_level() {
    for depth in 1..=4 {
        let mut b = MockBackend::new(graph("apps-browser-two-streams.json"));
        let c = chain(depth);
        let rounds = converge(&mut b, &c, &Held::new());
        // Nodes, links, then the JACK ports and their links.
        assert!(rounds <= 4, "depth {depth}: {rounds} rounds");
        let links = junc_links(&b);
        for k in 1..=depth {
            // Both Bus channels of the level below feed this level's gain node.
            for ch in 1..=2 {
                let want = (
                    format!("junc.j{}", k - 1),
                    ch,
                    format!("junc.j{k}.in.below"),
                    ch,
                );
                assert!(links.contains(&want), "depth {depth}: missing {want:?}");
            }
        }
        let p = plan(&c, b.graph(), &Held::new());
        for k in 1..=depth {
            let s = p
                .status
                .iter()
                .find(|s| {
                    s.junction == format!("j{k}") && s.entity == Entity::Input("below".into())
                })
                .expect("status");
            assert_eq!(s.status, Status::Active, "depth {depth}, level {k}");
        }
    }
}
