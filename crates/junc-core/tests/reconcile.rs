// SPDX-License-Identifier: GPL-3.0-or-later

//! Reconcile state machine (§3.5) on the mock backend.

use junc_core::backend::{Action, Backend, MockBackend};
use junc_core::config;
use junc_core::graph::Graph;
use junc_core::model::Config;
use junc_core::reconcile::{Notice, Reconciler, Resolution, Step};
use std::path::Path;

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

fn setup() -> (MockBackend, Config, Reconciler) {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/graphs/apps-browser-two-streams.json");
    let g = Graph::from_pw_dump(&std::fs::read_to_string(p).expect("fixture")).expect("graph");
    let cfg = config::load(ZOOM, "t.toml").expect("config").config;
    let mut b = MockBackend::new(g);
    let mut r = Reconciler::new();
    for _ in 0..4 {
        step(&mut b, &cfg, &mut r);
    }
    assert!(r.on_graph(&cfg, b.graph()).actions.is_empty(), "converged");
    (b, cfg, r)
}

fn step(b: &mut MockBackend, cfg: &Config, r: &mut Reconciler) -> Step {
    let s = r.on_graph(cfg, b.graph());
    for a in &s.actions {
        b.apply(a).unwrap_or_else(|e| panic!("{a}: {e}"));
    }
    s
}

fn link_by_ref(b: &MockBackend, reference: &str) -> Option<u32> {
    b.graph()
        .links
        .values()
        .find(|l| l.props.get("junc.ref") == Some(reference))
        .map(|l| l.id)
}

fn overridden(junction: &str, reference: &str) -> Notice {
    Notice::LinkOverridden {
        junction: junction.into(),
        reference: reference.into(),
    }
}

#[test]
fn another_tool_removing_a_link_is_not_fought() {
    let (mut b, cfg, mut r) = setup();
    b.remove_link(link_by_ref(&b, "in/mic/1->2").expect("link"));
    let s1 = step(&mut b, &cfg, &mut r);
    assert!(
        s1.actions.is_empty() && s1.notices.is_empty(),
        "held at once, confirmed next round: {s1:?}"
    );
    let s2 = step(&mut b, &cfg, &mut r);
    assert_eq!(s2.notices, [overridden("zoom", "in/mic/1->2")]);
    assert!(s2.actions.is_empty());
    for _ in 0..3 {
        let s = step(&mut b, &cfg, &mut r);
        assert!(
            s.actions.is_empty() && s.notices.is_empty(),
            "one notice, no fighting"
        );
    }
    assert!(
        r.resolve(&cfg, "zoom", "in/mic/1->2", Resolution::Restore)
            .is_none()
    );
    step(&mut b, &cfg, &mut r);
    assert!(link_by_ref(&b, "in/mic/1->2").is_some(), "restored");
}

#[test]
fn leave_as_is_writes_suppressed_and_survives_restarts() {
    let (mut b, cfg, mut r) = setup();
    b.remove_link(link_by_ref(&b, "listen/hp/2->2").expect("link"));
    step(&mut b, &cfg, &mut r);
    step(&mut b, &cfg, &mut r);
    let new_cfg = r
        .resolve(&cfg, "zoom", "listen/hp/2->2", Resolution::LeaveAsIs)
        .expect("config change");
    assert_eq!(new_cfg.junction[0].listen[0].suppressed, [[2, 2]]);
    // A fresh reconciler (daemon restart) with the saved config leaves it out.
    let mut fresh = Reconciler::new();
    let s = fresh.on_graph(&new_cfg, b.graph());
    // Only the volumes a new daemon sets on first sight; no link comes back.
    assert!(
        s.actions
            .iter()
            .all(|a| matches!(a, Action::SetVolume { .. }))
            && s.notices.is_empty(),
        "{s:?}"
    );
}

/// The answer could not be saved (juncd failed to write the config): the
/// link stays as the user left it, and the question stays open.
#[test]
fn an_answer_not_saved_keeps_the_link_held() {
    let (mut b, cfg, mut r) = setup();
    b.remove_link(link_by_ref(&b, "listen/hp/2->2").expect("link"));
    step(&mut b, &cfg, &mut r);
    step(&mut b, &cfg, &mut r);
    assert!(r.is_held("zoom", "listen/hp/2->2"));
    r.resolve(&cfg, "zoom", "listen/hp/2->2", Resolution::LeaveAsIs)
        .expect("config change");
    r.hold("zoom", "listen/hp/2->2");
    let s = step(&mut b, &cfg, &mut r);
    assert!(
        !s.actions.iter().any(|a| matches!(a, Action::CreateLink(_))),
        "not linked again: {s:?}"
    );
    assert!(r.is_held("zoom", "listen/hp/2->2"));
}

/// "Leave" on a link no entry of the config names (here its Listen output
/// was removed meanwhile) keeps it held instead of linking it again.
#[test]
fn leave_without_a_config_entry_keeps_the_link_held() {
    let (mut b, cfg, mut r) = setup();
    b.remove_link(link_by_ref(&b, "listen/hp/2->2").expect("link"));
    step(&mut b, &cfg, &mut r);
    step(&mut b, &cfg, &mut r);
    let mut gone = cfg.clone();
    gone.junction[0].listen.clear();
    assert_eq!(
        r.resolve(&gone, "zoom", "listen/hp/2->2", Resolution::LeaveAsIs),
        None
    );
    assert!(r.is_held("zoom", "listen/hp/2->2"));
    // The Listen output's removal reaches the reconciler: the hold goes
    // with it, so a new output under the same id is linked.
    step(&mut b, &gone, &mut r);
    assert!(!r.is_held("zoom", "listen/hp/2->2"));
}

#[test]
fn an_app_quitting_is_not_an_override() {
    let (mut b, cfg, mut r) = setup();
    // PipeWire removes an app's links first, then its node, sometimes in
    // separate batches.
    let firefox: Vec<u32> = b
        .graph()
        .nodes
        .values()
        .filter(|n| n.name() == "Firefox")
        .map(|n| n.id)
        .collect();
    let links: Vec<u32> = b
        .graph()
        .links
        .values()
        .filter(|l| firefox.contains(&l.output_node))
        .map(|l| l.id)
        .collect();
    for l in links {
        b.remove_link(l);
    }
    let s1 = step(&mut b, &cfg, &mut r);
    assert!(s1.notices.is_empty());
    for id in firefox {
        b.remove_node(id);
    }
    let s2 = step(&mut b, &cfg, &mut r);
    assert!(s2.notices.is_empty(), "nodes gone: not an override");
    assert!(r.held().is_empty());
}

#[test]
fn an_app_taking_its_ports_away_one_by_one_is_not_an_override() {
    // A JACK client (REAPER) quits port by port: a port's links, the port,
    // a snapshot, the next port, and its node only at the end. Each link went
    // with its port: the app leaving, not another tool. The links must come
    // back when it starts again, not stay held.
    let (mut b, cfg, mut r) = setup();
    let firefox: Vec<u32> = b
        .graph()
        .nodes
        .values()
        .filter(|n| n.name() == "Firefox")
        .map(|n| n.id)
        .collect();
    let ports: Vec<u32> = b
        .graph()
        .ports
        .values()
        .filter(|p| firefox.contains(&p.node))
        .map(|p| p.id)
        .collect();
    assert!(ports.len() >= 2, "a stereo stream");
    for port in ports {
        let links: Vec<u32> = b
            .graph()
            .links
            .values()
            .filter(|l| l.output_port == port || l.input_port == port)
            .map(|l| l.id)
            .collect();
        for l in links {
            b.remove_link(l);
        }
        // Sometimes a snapshot falls between the link and its port.
        let s = step(&mut b, &cfg, &mut r);
        assert!(s.notices.is_empty(), "{s:?}");
        b.graph_mut().ports.remove(&port);
        let s = step(&mut b, &cfg, &mut r);
        assert!(s.notices.is_empty(), "port gone with its link: {s:?}");
    }
    assert!(r.held().is_empty(), "nothing held: {:?}", r.held());
    for id in firefox {
        b.remove_node(id);
    }
    let s = step(&mut b, &cfg, &mut r);
    assert!(s.notices.is_empty());
    assert!(r.held().is_empty());
}

#[test]
fn an_app_restarting_under_a_reused_id_is_relinked() {
    let (mut b, cfg, mut r) = setup();
    // The app quits and starts again between two snapshots, and PipeWire
    // hands the new stream the id the old one had: only `object.serial`
    // tells them apart. Its links vanished with the old stream; that is not
    // the user removing them (F10).
    let firefox: Vec<u32> = b
        .graph()
        .nodes
        .values()
        .filter(|n| n.name() == "Firefox")
        .map(|n| n.id)
        .collect();
    let junc_links = |b: &MockBackend| b.graph().links.values().filter(|l| l.is_junc()).count();
    let before = junc_links(&b);
    b.graph_mut()
        .links
        .retain(|_, l| !firefox.contains(&l.output_node));
    assert!(junc_links(&b) < before, "firefox was linked");
    for id in &firefox {
        let n = b.graph_mut().nodes.get_mut(id).expect("node");
        let serial = n.props.number("object.serial").expect("serial");
        n.props.set("object.serial", (serial + 10_000).to_string());
    }
    for _ in 0..3 {
        let s = step(&mut b, &cfg, &mut r);
        assert!(s.notices.is_empty(), "not an override: {s:?}");
    }
    assert!(r.held().is_empty());
    assert_eq!(junc_links(&b), before, "re-linked");
}

#[test]
fn own_destroys_and_internal_links() {
    let (mut b, _, mut r) = setup();
    // Remapping the mic to channel 1 only makes JUNC destroy in/mic/1->2
    // itself while both nodes stay: no notice, no hold.
    let off = config::load(
        &ZOOM.replace(
            "match = { device = \"fake.hwin\" }",
            "match = { device = \"fake.hwin\" }\nlinks = [[1, 1]]",
        ),
        "t.toml",
    )
    .expect("cfg")
    .config;
    for _ in 0..3 {
        let s = step(&mut b, &off, &mut r);
        assert!(s.notices.is_empty(), "{s:?}");
    }
    assert!(link_by_ref(&b, "in/mic/1->2").is_none());
    assert!(r.held().is_empty());
    // Internal wiring removed by someone else is restored at once.
    b.remove_link(link_by_ref(&b, "sink/1").expect("link"));
    step(&mut b, &off, &mut r);
    assert!(link_by_ref(&b, "sink/1").is_some());
}

#[test]
fn holds_end_with_their_junction() {
    let (mut b, cfg, mut r) = setup();
    b.remove_link(link_by_ref(&b, "in/mic/1->1").expect("link"));
    step(&mut b, &cfg, &mut r);
    step(&mut b, &cfg, &mut r);
    assert_eq!(r.overridden().len(), 1);
    let empty = Config::default();
    step(&mut b, &empty, &mut r);
    assert!(r.overridden().is_empty());
}

const CABLE: &str = r#"
schema = 1
[[junction]]
id = "ff-discord"
name = "Firefox to Discord"
kind = "cable"
[[junction.input]]
id = "firefox"
match = { binary = "firefox" }
[junction.cable]
to = { binary = "Discord" }
"#;

/// Discord's capture streams in the fixture.
fn discord(b: &MockBackend) -> Vec<u32> {
    let m = junc_core::model::Match {
        binary: Some("Discord".into()),
        ..Default::default()
    };
    junc_core::matcher::resolve(&m, junc_core::matcher::Use::CableTarget, b.graph())
}

#[test]
fn cable_targets_are_set_respected_and_returned() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/graphs/apps-browser-two-streams.json");
    let g = Graph::from_pw_dump(&std::fs::read_to_string(p).expect("fixture")).expect("graph");
    let cfg = config::load(CABLE, "t.toml").expect("config").config;
    let mut b = MockBackend::new(g);
    let mut r = Reconciler::new();
    for _ in 0..4 {
        step(&mut b, &cfg, &mut r);
    }
    let streams = discord(&b);
    let d = streams[0];
    assert_eq!(
        b.graph().targets.get(&d).map(String::as_str),
        Some("junc.ff_discord")
    );
    assert!(r.on_graph(&cfg, b.graph()).actions.is_empty(), "converged");

    // The user moves Discord to the real mic: held and reported, not fought.
    b.graph_mut().targets.insert(d, "fake.hwin".into());
    let s = step(&mut b, &cfg, &mut r);
    let reference = junc_core::plan::cable_target_ref(b.graph(), d);
    assert_eq!(s.notices, [overridden("ff-discord", &reference)]);
    assert!(s.actions.is_empty(), "{:?}", s.actions);
    assert!(step(&mut b, &cfg, &mut r).actions.is_empty());
    assert_eq!(
        b.graph().targets.get(&d).map(String::as_str),
        Some("fake.hwin")
    );

    // Leave as is keeps holding; Restore sends it back to the Cable.
    assert_eq!(
        r.resolve(&cfg, "ff-discord", &reference, Resolution::LeaveAsIs),
        None
    );
    assert!(r.is_held("ff-discord", &reference));
    assert!(step(&mut b, &cfg, &mut r).actions.is_empty());
    r.resolve(&cfg, "ff-discord", &reference, Resolution::Restore);
    step(&mut b, &cfg, &mut r);
    assert_eq!(
        b.graph().targets.get(&d).map(String::as_str),
        Some("junc.ff_discord")
    );

    // A stream the user sent to a Junction themselves is not JUNC's to undo.
    let other = *b
        .graph()
        .nodes
        .keys()
        .find(|n| !streams.contains(n))
        .expect("node");
    b.graph_mut()
        .targets
        .insert(other, "junc.ff_discord".into());

    // Deleting the Cable returns JUNC's streams to the default, only those.
    let empty = config::load("schema = 1\n", "t.toml")
        .expect("config")
        .config;
    for _ in 0..3 {
        step(&mut b, &empty, &mut r);
    }
    for s in &streams {
        assert_eq!(b.graph().targets.get(s), None, "stream {s} still targeted");
    }
    assert_eq!(
        b.graph().targets.get(&other).map(String::as_str),
        Some("junc.ff_discord")
    );
}

#[test]
fn a_cable_target_restarting_under_a_reused_id_is_sent_again() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/graphs/apps-browser-two-streams.json");
    let g = Graph::from_pw_dump(&std::fs::read_to_string(p).expect("fixture")).expect("graph");
    let cfg = config::load(CABLE, "t.toml").expect("config").config;
    let mut b = MockBackend::new(g);
    let mut r = Reconciler::new();
    for _ in 0..4 {
        step(&mut b, &cfg, &mut r);
    }
    let d = discord(&b)[0];
    // Discord restarts between two snapshots and gets its old id back; the
    // new stream has no target yet. Nobody moved it: no notice, and JUNC
    // sends the new stream to the Cable.
    b.graph_mut().targets.remove(&d);
    let n = b.graph_mut().nodes.get_mut(&d).expect("node");
    let serial = n.props.number("object.serial").expect("serial");
    n.props.set("object.serial", (serial + 10_000).to_string());
    for _ in 0..3 {
        let s = step(&mut b, &cfg, &mut r);
        assert!(s.notices.is_empty(), "not an override: {s:?}");
    }
    assert!(r.held().is_empty());
    assert_eq!(
        b.graph().targets.get(&d).map(String::as_str),
        Some("junc.ff_discord")
    );
}

/// F7: volumes go to the Junction source (master), the Input gain nodes and
/// the Listen gain nodes; each is set once, again only when it changes or
/// the node is recreated.
#[test]
fn volumes_are_set_where_they_belong_and_only_when_needed() {
    let (mut b, cfg, mut r) = setup();
    let node = |b: &MockBackend, name: &str| b.graph().node_by_name(name).expect(name).id;
    // First sight sets every JUNC node, at 100 % here.
    for name in [
        "junc.zoom",
        "junc.zoom.in.firefox",
        "junc.zoom.in.mic",
        "junc.zoom.listen.hp",
    ] {
        assert_eq!(b.volume(node(&b, name)), 1.0, "{name}");
    }
    assert!(
        r.on_graph(&cfg, b.graph()).actions.is_empty(),
        "nothing more to set"
    );

    let mut c = cfg.clone();
    c.junction[0].volume = 50;
    c.junction[0].input[0].volume = 70;
    c.junction[0].listen[0].volume = 150;
    let s = step(&mut b, &c, &mut r);
    let set: Vec<String> = s.actions.iter().map(ToString::to_string).collect();
    assert_eq!(set.len(), 3, "{set:?}");
    assert_eq!(b.volume(node(&b, "junc.zoom")), 0.125);
    assert!((b.volume(node(&b, "junc.zoom.in.firefox")) - 0.343).abs() < 1e-6);
    assert_eq!(b.volume(node(&b, "junc.zoom.in.mic")), 1.0, "untouched");
    assert!((b.volume(node(&b, "junc.zoom.listen.hp")) - 3.375).abs() < 1e-6);
    assert!(step(&mut b, &c, &mut r).actions.is_empty());

    // A recreated node (new serial) gets its volume again.
    let id = node(&b, "junc.zoom.in.firefox");
    b.remove_node(id);
    for _ in 0..3 {
        step(&mut b, &c, &mut r);
    }
    assert!((b.volume(node(&b, "junc.zoom.in.firefox")) - 0.343).abs() < 1e-6);

    // Turned off, an Input is silenced on its node, which stays; turned on
    // again, it gets its volume back.
    let mut off = c.clone();
    off.junction[0].input[0].enabled = false;
    let id = node(&b, "junc.zoom.in.firefox");
    step(&mut b, &off, &mut r);
    assert_eq!(node(&b, "junc.zoom.in.firefox"), id);
    assert_eq!(b.volume(id), 0.0);
    step(&mut b, &c, &mut r);
    assert!((b.volume(id) - 0.343).abs() < 1e-6);
}

/// F11 (B2): an Exclusive Input sends the app's streams to its gain node,
/// sends one back that an output switch moved to the system output, holds
/// a move to another output, and returns them when turned off.
#[test]
fn exclusive_moves_streams_to_the_gain_node_and_back() {
    let (mut b, cfg, mut r) = setup();
    let mut on = cfg.clone();
    on.junction[0].input[0].exclusive = true;
    for _ in 0..3 {
        step(&mut b, &on, &mut r);
    }
    let firefox: Vec<u32> = junc_core::matcher::resolve(
        &on.junction[0].input[0].matcher,
        junc_core::matcher::Use::Input,
        b.graph(),
    );
    assert!(!firefox.is_empty());
    for s in &firefox {
        assert_eq!(
            b.graph().targets.get(s).map(String::as_str),
            Some("junc.zoom.in.firefox"),
            "stream {s}"
        );
    }
    assert!(r.on_graph(&on, b.graph()).actions.is_empty(), "converged");

    // An output switch moves every app stream to the new system output
    // (Omarchy's does; owner, 2026-12-01): Exclusive keeps it off that
    // output, so JUNC sends the stream back, without a notice.
    let s0 = firefox[0];
    b.graph_mut().targets.insert(s0, "fake.hp".into());
    for _ in 0..3 {
        let s = step(&mut b, &on, &mut r);
        assert!(s.notices.is_empty(), "{:?}", s.notices);
    }
    assert_eq!(
        b.graph().targets.get(&s0).map(String::as_str),
        Some("junc.zoom.in.firefox"),
        "back on the gain node"
    );

    // pipewire-pulse writes the output's serial, not its name: the same.
    let hp = b
        .graph()
        .nodes
        .values()
        .find(|n| n.name() == "fake.hp")
        .map(|n| n.props.number("object.serial").unwrap_or(n.id))
        .expect("fake.hp");
    b.graph_mut().targets.insert(s0, hp.to_string());
    for _ in 0..3 {
        let s = step(&mut b, &on, &mut r);
        assert!(s.notices.is_empty(), "{:?}", s.notices);
    }
    assert_eq!(
        b.graph().targets.get(&s0).map(String::as_str),
        Some("junc.zoom.in.firefox"),
        "back on the gain node after a move by serial"
    );

    // Omarchy's tray clears the target instead (`-1`: follow the default).
    b.graph_mut().targets.insert(s0, "-1".into());
    for _ in 0..3 {
        let s = step(&mut b, &on, &mut r);
        assert!(s.notices.is_empty(), "{:?}", s.notices);
    }
    assert_eq!(
        b.graph().targets.get(&s0).map(String::as_str),
        Some("junc.zoom.in.firefox"),
        "back on the gain node after a cleared target"
    );

    // The user sends one stream to another output: held, reported, not
    // fought.
    b.graph_mut().targets.insert(s0, "fake.obs".into());
    let s = step(&mut b, &on, &mut r);
    let reference = junc_core::plan::stream_target_ref("exclusive", b.graph(), s0);
    assert_eq!(s.notices, [overridden("zoom", &reference)]);
    assert!(s.actions.is_empty(), "{:?}", s.actions);
    assert!(step(&mut b, &on, &mut r).actions.is_empty());

    // Exclusive off: JUNC's other streams go back to the default; the one
    // the user moved stays where they put it. The capture links stay.
    for _ in 0..3 {
        step(&mut b, &cfg, &mut r);
    }
    for s in &firefox[1..] {
        assert_eq!(b.graph().targets.get(s), None, "stream {s}");
    }
    assert_eq!(
        b.graph().targets.get(&s0).map(String::as_str),
        Some("fake.obs")
    );
    assert!(link_by_ref(&b, "in/firefox/1->1").is_some());
}

#[test]
fn exclusive_is_for_app_inputs_only() {
    let text = ZOOM.replace(
        "match = { device = \"fake.hwin\" }",
        "match = { device = \"fake.hwin\" }\nexclusive = true",
    );
    let err = config::load(&text, "t.toml").expect_err("device Input with exclusive");
    assert!(format!("{err:?}").contains("exclusive"), "{err:?}");
}

/// A daemon that restarts does not remember the streams it moved; turning
/// Exclusive off afterwards must still give them back.
#[test]
fn exclusive_off_after_a_restart_returns_the_streams() {
    let (mut b, cfg, mut r) = setup();
    let mut on = cfg.clone();
    on.junction[0].input[0].exclusive = true;
    for _ in 0..3 {
        step(&mut b, &on, &mut r);
    }
    let moved: Vec<u32> = b
        .graph()
        .targets
        .iter()
        .filter(|(_, v)| *v == "junc.zoom.in.firefox")
        .map(|(s, _)| *s)
        .collect();
    assert!(!moved.is_empty());
    let mut fresh = Reconciler::new();
    for _ in 0..3 {
        step(&mut b, &cfg, &mut fresh);
    }
    for s in &moved {
        assert_eq!(b.graph().targets.get(s), None, "stream {s}");
    }
}

const MIC_FOR: &str = r#"
schema = 1
[[junction]]
id = "call"
name = "Call Mic"
mic_for = [{ binary = "Discord" }]
[[junction.input]]
id = "firefox"
match = { binary = "firefox" }
"#;

#[test]
fn mic_for_sends_the_apps_capture_to_the_junction_and_back() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/graphs/apps-browser-two-streams.json");
    let g = Graph::from_pw_dump(&std::fs::read_to_string(p).expect("fixture")).expect("graph");
    let cfg = config::load(MIC_FOR, "t.toml").expect("config").config;
    let mut b = MockBackend::new(g);
    let mut r = Reconciler::new();
    // Discord also records a tab's sound: a monitor capture keeps its source.
    let first = discord(&b)[0];
    let monitor = 9_000;
    let mut tab = b.graph().nodes[&first].clone();
    tab.id = monitor;
    tab.props.set("object.serial", "9000");
    tab.props.set("stream.capture.sink", "true");
    b.graph_mut().nodes.insert(monitor, tab);
    assert!(discord(&b).contains(&monitor));
    let app = junc_core::model::Match {
        binary: Some("Discord".into()),
        ..Default::default()
    };
    let streams = junc_core::matcher::resolve(&app, junc_core::matcher::Use::MicFor, b.graph());
    assert_eq!(streams, [first]);
    for _ in 0..4 {
        step(&mut b, &cfg, &mut r);
    }
    assert!(r.on_graph(&cfg, b.graph()).actions.is_empty(), "converged");
    assert_eq!(b.graph().targets.get(&monitor), None);
    let mics = streams;
    for s in &mics {
        assert_eq!(
            b.graph().targets.get(s).map(String::as_str),
            Some("junc.call"),
            "stream {s}"
        );
    }
    let statuses = junc_core::plan::plan(&cfg, b.graph(), &Default::default()).status;
    let st = statuses
        .iter()
        .find(|s| s.entity == junc_core::plan::Entity::MicFor(0))
        .expect("mic_for status");
    assert_eq!(st.status, junc_core::plan::Status::Active);

    // Picking another mic by hand is the user's choice: held and reported.
    if let Some(&d) = mics.first() {
        b.graph_mut().targets.insert(d, "fake.hwin".into());
        let s = step(&mut b, &cfg, &mut r);
        let reference = junc_core::plan::stream_target_ref("mic", b.graph(), d);
        assert!(reference.starts_with("mic/target/"));
        assert_eq!(s.notices, [overridden("call", &reference)]);
        assert!(s.actions.is_empty(), "{:?}", s.actions);
        r.resolve(&cfg, "call", &reference, Resolution::Restore);
        step(&mut b, &cfg, &mut r);
        assert_eq!(
            b.graph().targets.get(&d).map(String::as_str),
            Some("junc.call")
        );
    }

    // Turning the Junction off gives the app its own microphone back.
    let off = config::load(
        &MIC_FOR.replace(
            "name = \"Call Mic\"",
            "name = \"Call Mic\"\nenabled = false",
        ),
        "t.toml",
    )
    .expect("config")
    .config;
    for _ in 0..3 {
        step(&mut b, &off, &mut r);
    }
    for s in &mics {
        assert_eq!(b.graph().targets.get(s), None, "stream {s} still targeted");
    }
}

/// A link asked to go is not asked again while it is still there: removing
/// an Input drains its node link by link, and every snapshot in between
/// used to repeat all the destroys left (thousands for one Junction).
#[test]
fn a_link_asked_to_go_is_not_asked_again() {
    let (mut b, cfg, mut r) = setup();
    let mut without = cfg;
    without.junction[0].input.retain(|i| i.id != "firefox");
    let destroys = |s: &Step| {
        s.actions
            .iter()
            .filter(|a| matches!(a, Action::DestroyLink { .. }))
            .count()
    };
    let first = r.on_graph(&without, b.graph());
    assert!(destroys(&first) > 0, "{:?}", first.actions);
    // The backend has not removed them yet: nothing to repeat.
    let again = r.on_graph(&without, b.graph());
    assert_eq!(destroys(&again), 0, "{:?}", again.actions);
    for a in &first.actions {
        b.apply(a).expect("apply");
    }
    for _ in 0..4 {
        step(&mut b, &without, &mut r);
    }
    assert!(b.graph().node_by_name("junc.zoom.in.firefox").is_none());
    assert!(r.on_graph(&without, b.graph()).actions.is_empty());
}

/// WirePlumber reconfigures every stream's ports when it starts: the ports
/// come back under the same ids with new serials, and their links are gone.
/// That is not another tool's choice; JUNC links them again, without a
/// notice (owner, 2026-12-13: restarting WirePlumber held every link).
#[test]
fn ports_made_again_are_relinked_without_a_notice() {
    let (mut b, cfg, mut r) = setup();
    let firefox: Vec<u32> = junc_core::matcher::resolve(
        &cfg.junction[0].input[0].matcher,
        junc_core::matcher::Use::Input,
        b.graph(),
    );
    assert!(!firefox.is_empty());
    let before = b.graph().links.values().filter(|l| l.is_junc()).count();
    for &s in &firefox {
        b.remake_ports(s);
    }
    for _ in 0..3 {
        let s = step(&mut b, &cfg, &mut r);
        assert!(s.notices.is_empty(), "{:?}", s.notices);
    }
    assert!(r.held().is_empty(), "{:?}", r.held());
    assert_eq!(
        b.graph().links.values().filter(|l| l.is_junc()).count(),
        before
    );
}
