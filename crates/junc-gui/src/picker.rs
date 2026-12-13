// SPDX-License-Identifier: GPL-3.0-or-later

//! The Add Input picker (design board 7, F2): what a Junction can take
//! audio from, from juncd's candidates and Junctions, in the board's
//! groups; and the Add Listen output picker (board 17, F6): the outputs it
//! can be heard on. Plain data, so it is tested without a window; the
//! window words the groups, the monitors and the default output in the UI
//! language.

use crate::main_view::{Icon, match_icon};
use junc_core::launcher::{self, Index};
use junc_core::model::Match;
use junc_ipc::view::{Candidate, Describe};
use std::collections::BTreeSet;

/// The picker's groups, in Loopback's order (owner, 2026-12-12): the way
/// to every app, running apps, then what the system plays, the devices
/// and the virtual ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// "Select application…": opens the launcher's apps.
    Browse,
    /// Running apps: playing ones, and the launcher's that run silent.
    Apps,
    /// System audio: what an output plays.
    System,
    /// Hardware inputs.
    Hardware,
    /// Other Junctions and Cables.
    Junctions,
    /// The launcher's apps that do not run now: an Input on one takes it
    /// when it plays (owner, 2026-12-12, as Loopback offers every
    /// installed app). Shown behind "Select application…" and in a search.
    Installed,
    /// Output devices (Add Listen output).
    Outputs,
}

/// What picking a row adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// An Input taking this.
    Input(Match),
    /// A Listen output to this target (`default` or an output node.name).
    Listen(String),
    /// A Cable's app to take audio from (board 12, "Change app…").
    CableFrom(Match),
    /// A Cable's app to deliver to.
    CableTo(Match),
    /// Shows the launcher's apps instead ("Select application…").
    Browse,
}

/// One row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub group: Group,
    /// The app, device or Junction name; for system audio the output's
    /// name (the window says "Monitor of …").
    pub label: String,
    pub icon: Icon,
    /// A Cable among the Junctions.
    pub cable: bool,
    /// The Junction already has an Input or Listen output taking this.
    pub added: bool,
    pub pick: Pick,
    /// What the row says when the cursor is on it (boards 35, 40).
    pub offer: Offer,
    /// A launcher app's row: listed behind "Select application…".
    pub launcher: bool,
}

/// More about a hardware input, shown under its row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Offer {
    #[default]
    None,
    /// The card gives more inputs in Pro Audio (F15, board 35): `now` of
    /// `all` channels; the alternative pick takes them all.
    ProAudio {
        now: u32,
        all: Option<u32>,
        matcher: Box<Match>,
    },
    /// A Bluetooth headset mic that switches the headset to its call
    /// profile (F18, board 40); adding it needs Shift+Enter.
    Bluetooth { profile: String },
    /// An app that records from this Junction: taking it would feed its
    /// sound back to it (V13, B30); adding it needs Shift+Enter.
    Feedback,
}

impl Entry {
    /// What the new Input matches, for an Input row.
    pub fn matcher(&self) -> Option<&Match> {
        match &self.pick {
            Pick::Input(m) => Some(m),
            Pick::Listen(_) | Pick::CableFrom(_) | Pick::CableTo(_) | Pick::Browse => None,
        }
    }
}

/// Whether two matches take the same thing; an app by any name of its
/// launcher entry (`google-chrome-stable` and "Google Chrome").
fn same(a: &Match, b: &Match, index: &Index) -> bool {
    let app = |m: &Match| m.binary.clone().or_else(|| m.app.clone());
    let key = |m: &Match| (m.device.clone(), m.monitor.clone(), m.junction.clone());
    let apps = match (app(a), app(b)) {
        (Some(x), Some(y)) => index.same_app(&x, &y),
        (x, y) => x == y,
    };
    apps && key(a) == key(b)
}

/// The launcher's apps not among `shown` (names of the apps listed
/// already), by name: what an Input or Cable can take before it plays.
fn installed(index: &Index, shown: &[&str]) -> Vec<(String, Match, String)> {
    let mut out: Vec<(String, Match, String)> = index
        .apps()
        .iter()
        .filter(|a| !a.no_display && a.id != "junc")
        .filter(|a| {
            !shown
                .iter()
                .any(|s| index.same_app(s, a.key()) || s.eq_ignore_ascii_case(&a.name))
        })
        .map(|a| {
            (
                a.name.clone(),
                Match {
                    binary: Some(a.key().to_owned()),
                    ..Match::default()
                },
                a.id.clone(),
            )
        })
        .collect();
    out.sort_by_key(|(n, _, _)| n.to_lowercase());
    out.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    out
}

/// Junctions that take audio from `id`, directly or through others: adding
/// one of them as an Input of `id` would make a loop.
fn fed_by(d: &Describe, id: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut todo = vec![id.to_owned()];
    while let Some(next) = todo.pop() {
        for j in &d.junctions {
            let takes = j
                .inputs
                .iter()
                .any(|i| i.matcher.junction.as_deref() == Some(next.as_str()));
            if takes && found.insert(j.id.clone()) {
                todo.push(j.id.clone());
            }
        }
    }
    found
}

/// The Pro Audio offer of the sound card capture node `node` belongs to:
/// ALSA names the node `alsa_input.<card>.<profile>` and the card
/// `alsa_card.<card>` (board 35).
fn pro_audio(d: &Describe, node: &str) -> Offer {
    let Some(card) = node
        .strip_prefix("alsa_input.")
        .and_then(|rest| rest.rsplit_once('.').map(|(card, _)| card))
    else {
        return Offer::None;
    };
    d.devices
        .iter()
        .find(|dev| dev.name.strip_prefix("alsa_card.") == Some(card))
        .and_then(|dev| {
            let o = dev.pro_audio?;
            Some(Offer::ProAudio {
                now: o.now,
                all: o.all,
                matcher: Box::new(Match {
                    device: Some(dev.name.clone()),
                    profile: Some(junc_core::proaudio::PRO_AUDIO.to_owned()),
                    ..Match::default()
                }),
            })
        })
        .unwrap_or_default()
}

thread_local! {
    /// The launcher's apps a scenario gives this thread's window.
    static SCENARIO: std::cell::RefCell<Option<std::sync::Arc<Index>>> =
        const { std::cell::RefCell::new(None) };
}

/// This thread's pickers offer `index`'s apps, never the machine's
/// (scenarios; tests run their windows on threads of one process).
pub fn use_launcher(index: Index) {
    SCENARIO.with(|s| *s.borrow_mut() = Some(std::sync::Arc::new(index)));
}

fn index() -> std::sync::Arc<Index> {
    SCENARIO
        .with(|s| s.borrow().clone())
        .unwrap_or_else(launcher::current)
}

/// The rows for Junction `junction`, grouped and sorted by name; the
/// launcher's apps from the index in use, running or not as now.
pub fn entries(d: &Describe, junction: &str) -> Vec<Entry> {
    let index = index();
    entries_in(d, junction, &index, &crate::running::current(&index))
}

/// [`entries`] with the launcher's apps from `index`, those `running` (by
/// id) among the running apps.
pub fn entries_in(
    d: &Describe,
    junction: &str,
    index: &Index,
    running: &BTreeSet<String>,
) -> Vec<Entry> {
    let Some(me) = d.junctions.iter().find(|j| j.id == junction) else {
        return Vec::new();
    };
    // A playing app's row is added also when an Input names it by the name
    // its stream shows (an Input picked from the launcher: Chrome's
    // `google-chrome-stable` is the stream "Google Chrome").
    let added = |m: &Match, shown: Option<&str>| {
        me.inputs.iter().any(|i| {
            same(&i.matcher, m, index)
                || shown.is_some_and(|name| {
                    let by_name = Match {
                        binary: Some(name.to_owned()),
                        ..Match::default()
                    };
                    same(&i.matcher, &by_name, index)
                })
        })
    };
    // The apps recording from this Junction, by binary (else app name), as
    // juncd compares them.
    let recording: BTreeSet<&str> = me
        .recorded_by
        .iter()
        .map(|r| r.binary.as_deref().unwrap_or(&r.app))
        .collect();
    // The playing apps by every name they go by, so the launcher's entry of
    // one is not listed again.
    let playing: Vec<String> = d
        .candidates
        .iter()
        .filter(|c| c.kind == "app_playback")
        .flat_map(|c| {
            [
                crate::app_name::display(c.app.as_deref(), c.binary.as_deref()),
                c.binary.clone(),
                c.app.clone(),
            ]
        })
        .flatten()
        .collect();
    let playing: Vec<&str> = playing.iter().map(String::as_str).collect();
    let mut out: Vec<Entry> = Vec::new();
    let mut push = |group: Group,
                    label: String,
                    matcher: Match,
                    cable: bool,
                    offer: Offer,
                    shown: Option<&str>,
                    launcher: bool| {
        if out
            .iter()
            .any(|e| e.group == group && e.matcher().is_some_and(|m| same(m, &matcher, index)))
        {
            return;
        }
        out.push(Entry {
            group,
            label,
            icon: if group == Group::Junctions {
                if cable { Icon::Cable } else { Icon::Junction }
            } else {
                match_icon(&matcher)
            },
            cable,
            added: added(&matcher, shown),
            pick: Pick::Input(matcher),
            offer,
            launcher,
        });
    };
    for c in &d.candidates {
        match c.kind.as_str() {
            "app_playback" => {
                let Some(name) = crate::app_name::display(c.app.as_deref(), c.binary.as_deref())
                else {
                    continue;
                };
                // The match keeps what PipeWire calls the app ("PipeWire
                // ALSA [cliamp]" when the stream has no binary); the
                // friendlier name is only shown.
                let matcher = Match {
                    binary: c.binary.clone(),
                    app: c.binary.is_none().then(|| c.app.clone()).flatten(),
                    ..Match::default()
                };
                let records = c
                    .binary
                    .as_deref()
                    .or(c.app.as_deref())
                    .is_some_and(|app| recording.contains(app));
                let offer = if records {
                    Offer::Feedback
                } else {
                    Offer::None
                };
                let launcher = [c.binary.as_deref(), c.app.as_deref(), Some(name.as_str())]
                    .into_iter()
                    .flatten()
                    .any(|n| index.find(n).next().is_some());
                push(
                    Group::Apps,
                    name,
                    matcher,
                    false,
                    offer,
                    c.app.as_deref(),
                    launcher,
                );
            }
            "source" => {
                let matcher = Match {
                    device: Some(c.node.clone()),
                    ..Match::default()
                };
                let offer = match &c.bluetooth {
                    Some(b) if b.switches_to_call => Offer::Bluetooth {
                        profile: b.profile.clone().unwrap_or_default(),
                    },
                    _ => pro_audio(d, &c.node),
                };
                push(
                    Group::Hardware,
                    c.description.clone(),
                    matcher,
                    false,
                    offer,
                    None,
                    false,
                );
            }
            "sink" => {
                let matcher = Match {
                    monitor: Some(c.node.clone()),
                    ..Match::default()
                };
                push(
                    Group::System,
                    c.description.clone(),
                    matcher,
                    false,
                    Offer::None,
                    None,
                    false,
                );
            }
            _ => {}
        }
    }
    for (name, matcher, id) in installed(index, &playing) {
        let group = if running.contains(&id) {
            Group::Apps
        } else {
            Group::Installed
        };
        push(group, name, matcher, false, Offer::None, None, true);
    }
    let loops = fed_by(d, junction);
    for j in &d.junctions {
        if j.id == junction || loops.contains(&j.id) {
            continue;
        }
        let matcher = Match {
            junction: Some(j.id.clone()),
            ..Match::default()
        };
        push(
            Group::Junctions,
            j.name.clone(),
            matcher,
            j.kind == junc_core::model::Kind::Cable,
            Offer::None,
            None,
            false,
        );
    }
    browse_row(&mut out);
    out.sort_by_key(|a| (a.group, a.label.to_lowercase()));
    out
}

/// "Select application…" first when there are launcher apps to show (the
/// window words it).
fn browse_row(out: &mut Vec<Entry>) {
    if out.iter().any(|e| e.launcher) {
        out.push(Entry {
            group: Group::Browse,
            label: String::new(),
            icon: Icon::Folder,
            cable: false,
            added: false,
            pick: Pick::Browse,
            offer: Offer::None,
            launcher: false,
        });
    }
}

/// The outputs Junction `junction` can be heard on: the default output
/// (label empty: the window words it), then the output devices by name. A
/// row is added when a Listen output goes there already, by name or, for
/// one that follows the default, to the device it follows.
pub fn outputs(d: &Describe, junction: &str) -> Vec<Entry> {
    let Some(me) = d.junctions.iter().find(|j| j.id == junction) else {
        return Vec::new();
    };
    let default = d.defaults.output.as_deref();
    let goes_to = |node: &str| {
        me.listens
            .iter()
            .any(|l| l.target == node || (l.target == "default" && default == Some(node)))
    };
    let mut out = vec![Entry {
        group: Group::Outputs,
        label: String::new(),
        icon: Icon::Speaker,
        cable: false,
        added: me.listens.iter().any(|l| l.target == "default"),
        pick: Pick::Listen("default".into()),
        offer: Offer::None,
        launcher: false,
    }];
    let mut devices: Vec<Entry> = d
        .candidates
        .iter()
        .filter(|c| c.kind == "sink")
        .map(|c| Entry {
            group: Group::Outputs,
            label: if c.description.is_empty() {
                c.node.clone()
            } else {
                c.description.clone()
            },
            icon: if ["hdmi", "displayport"].iter().any(|s| c.node.contains(s)) {
                Icon::Screen
            } else {
                Icon::Speaker
            },
            cable: false,
            added: goes_to(&c.node),
            pick: Pick::Listen(c.node.clone()),
            offer: Offer::None,
            launcher: false,
        })
        .collect();
    devices.sort_by_key(|e| e.label.to_lowercase());
    out.extend(devices);
    out
}

/// The apps Cable `junction` can take audio from (`to` false: playing
/// apps) or deliver to (`to` true: recording apps), by name; the one it
/// has now is added.
pub fn cable_apps(d: &Describe, junction: &str, to: bool) -> Vec<Entry> {
    let index = index();
    cable_apps_in(d, junction, to, &index, &crate::running::current(&index))
}

/// [`cable_apps`] with the launcher's apps from `index`, those `running`
/// (by id) among the running apps.
pub fn cable_apps_in(
    d: &Describe,
    junction: &str,
    to: bool,
    index: &Index,
    running: &BTreeSet<String>,
) -> Vec<Entry> {
    let Some(me) = d.junctions.iter().find(|j| j.id == junction) else {
        return Vec::new();
    };
    let current = if to {
        me.cable_to.as_ref()
    } else {
        me.inputs.first().map(|i| &i.matcher)
    };
    let kind = if to { "app_capture" } else { "app_playback" };
    // A JACK app (a DAW) is not offered: it picks a Junction's JACK input
    // itself, as on a Mac. A Cable to one from the CLI (`inputs`) still
    // shows as the current target.
    let jack = |c: &Candidate| to && !c.inputs.is_empty();
    let mut out: Vec<Entry> = Vec::new();
    for c in d.candidates.iter().filter(|c| c.kind == kind && !jack(c)) {
        let Some(name) = c.app.clone().or_else(|| c.binary.clone()) else {
            continue;
        };
        let matcher = Match {
            binary: c.binary.clone(),
            app: c.binary.is_none().then(|| name.clone()),
            inputs: if jack(c) {
                crate::main_view::free_inputs(c, me.channels)
            } else {
                None
            },
            ..Match::default()
        };
        let taken = |e: &Entry| match &e.pick {
            Pick::CableFrom(m) | Pick::CableTo(m) => same(m, &matcher, index),
            _ => false,
        };
        if out.iter().any(taken) {
            continue;
        }
        let launcher = [c.binary.as_deref(), Some(name.as_str())]
            .into_iter()
            .flatten()
            .any(|n| index.find(n).next().is_some());
        out.push(Entry {
            group: Group::Apps,
            label: name,
            icon: match_icon(&matcher),
            cable: false,
            added: current.is_some_and(|m| same(m, &matcher, index)),
            pick: if to {
                Pick::CableTo(matcher)
            } else {
                Pick::CableFrom(matcher)
            },
            offer: Offer::None,
            launcher,
        });
    }
    let listed: Vec<String> = out
        .iter()
        .flat_map(|e| {
            let m = match &e.pick {
                Pick::CableFrom(m) | Pick::CableTo(m) => Some(m),
                _ => None,
            };
            [Some(e.label.clone()), m.and_then(|m| m.binary.clone())]
        })
        .flatten()
        .collect();
    let listed: Vec<&str> = listed.iter().map(String::as_str).collect();
    for (name, matcher, id) in installed(index, &listed) {
        out.push(Entry {
            group: if running.contains(&id) {
                Group::Apps
            } else {
                Group::Installed
            },
            label: name,
            icon: match_icon(&matcher),
            cable: false,
            added: current.is_some_and(|m| same(m, &matcher, index)),
            pick: if to {
                Pick::CableTo(matcher)
            } else {
                Pick::CableFrom(matcher)
            },
            offer: Offer::None,
            launcher: true,
        });
    }
    browse_row(&mut out);
    out.sort_by_key(|e| (e.group, e.label.to_lowercase()));
    out
}

/// The rows shown, as indexes: with `browsing` ("Select application…")
/// the launcher's apps by name; else every group but the launcher's apps
/// that do not run, which a search finds too. A search keeps the rows
/// whose name contains `query` (any case); the rows without a label (the
/// default output, "Select application…") show only without one.
pub fn filter(entries: &[Entry], query: &str, browsing: bool) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            if browsing {
                e.launcher
            } else {
                e.group != Group::Installed || !q.is_empty()
            }
        })
        .filter(|(_, e)| {
            q.is_empty() || (!e.label.is_empty() && e.label.to_lowercase().contains(&q))
        })
        .map(|(i, _)| i)
        .collect();
    if browsing {
        out.sort_by_key(|&i| entries[i].label.to_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use junc_ipc::view::Candidate;

    fn describe() -> Describe {
        let golden = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/golden/describe/full.json"
        ))
        .expect("golden");
        let v: serde_json::Value = serde_json::from_str(&golden).expect("json");
        let mut d: Describe = serde_json::from_value(v["data"].clone()).expect("describe");
        let c = |node: &str, kind: &str, app: Option<&str>| Candidate {
            node: node.to_owned(),
            description: node.to_owned(),
            kind: kind.to_owned(),
            app: app.map(str::to_owned),
            binary: app.map(str::to_lowercase),
            bluetooth: None,
            inputs: Vec::new(),
        };
        d.candidates = vec![
            c("spotify", "app_playback", Some("Spotify")),
            c("spotify.2", "app_playback", Some("Spotify")),
            c("discord", "app_playback", Some("Discord")),
            c("obs", "app_capture", Some("OBS")),
            c("USB Microphone", "source", None),
            c("HDMI Output", "sink", None),
            c("junc.firefox_to_obs", "junction", None),
        ];
        d.junctions[0].inputs[2].matcher.device = Some("USB Microphone".into());
        d
    }

    #[test]
    fn rows_are_grouped_and_say_what_is_added() {
        let d = describe();
        let e = entries(&d, "virtual-mic-for-zoom");
        let groups: Vec<Group> = e.iter().map(|e| e.group).collect();
        let mut sorted = groups.clone();
        sorted.sort();
        assert_eq!(groups, sorted, "in the board's group order");
        let spotify = e
            .iter()
            .find(|e| {
                e.matcher()
                    .is_some_and(|m| m.binary.as_deref() == Some("spotify"))
            })
            .expect("spotify");
        assert!(spotify.added && spotify.group == Group::Apps);
        assert_eq!(spotify.icon, Icon::Music);
        let labels: Vec<(Group, &str, bool)> = e
            .iter()
            .map(|e| (e.group, e.label.as_str(), e.added))
            .collect();
        assert_eq!(
            labels,
            [
                (Group::Apps, "Discord", false),
                (Group::Apps, "Spotify", true),
                (Group::System, "HDMI Output", false),
                (Group::Hardware, "USB Microphone", true),
                (Group::Junctions, "Firefox → OBS", false),
            ],
            "one row per app; recording apps and Junction nodes are not sources here"
        );
        let cable = e
            .iter()
            .find(|e| e.group == Group::Junctions)
            .expect("the Cable");
        assert!(cable.cable && !cable.added);
        assert_eq!(
            cable.matcher().and_then(|m| m.junction.as_deref()),
            Some("firefox-to-obs")
        );
        assert!(
            e.iter()
                .all(|e| e.matcher().and_then(|m| m.junction.as_deref())
                    != Some("virtual-mic-for-zoom")),
            "never itself"
        );
        assert!(entries(&d, "gone").is_empty());
    }

    #[test]
    fn the_launchers_apps_follow_and_a_playing_one_is_not_listed_twice() {
        use junc_core::launcher::App;
        let app = |id: &str, name: &str, exec: &str| App {
            id: id.into(),
            name: name.into(),
            exec: Some(exec.into()),
            wm_class: None,
            no_display: false,
        };
        let mut hidden = app("handler", "Handler", "handler");
        hidden.no_display = true;
        let index = Index::new(vec![
            app("google-chrome", "Google Chrome", "google-chrome-stable"),
            app("spotify", "Spotify", "spotify"),
            app("mpv", "mpv Media Player", "mpv"),
            app("junc", "JUNC", "junc-gui"),
            hidden,
        ]);
        let mut d = describe();
        let none = BTreeSet::new();
        let e = entries_in(&d, "virtual-mic-for-zoom", &index, &none);
        assert_eq!(e[0].pick, Pick::Browse, "Select application… first");
        let installed: Vec<(&str, Option<&str>, bool)> = e
            .iter()
            .filter(|e| e.group == Group::Installed)
            .map(|e| {
                (
                    e.label.as_str(),
                    e.matcher().and_then(|m| m.binary.as_deref()),
                    e.added,
                )
            })
            .collect();
        assert_eq!(
            installed,
            [
                ("Google Chrome", Some("google-chrome-stable"), false),
                ("mpv Media Player", Some("mpv"), false),
            ],
            "Spotify plays, so it is a running app; JUNC and hidden entries are left out"
        );
        assert_eq!(e.last().map(|e| e.group), Some(Group::Installed));
        // An Input taken from the launcher says "added" on Chrome's row
        // when Chrome plays, by its stream's name.
        d.junctions[0].inputs[0].matcher = Match {
            binary: Some("google-chrome-stable".into()),
            ..Match::default()
        };
        d.candidates.push(Candidate {
            node: "chrome".into(),
            description: "chrome".into(),
            kind: "app_playback".into(),
            app: Some("Google Chrome".into()),
            binary: Some("chrome".into()),
            bluetooth: None,
            inputs: Vec::new(),
        });
        let e = entries_in(&d, "virtual-mic-for-zoom", &index, &none);
        let chrome: Vec<&Entry> = e.iter().filter(|e| e.label == "Google Chrome").collect();
        assert_eq!(chrome.len(), 1, "once, as the running app");
        assert!(chrome[0].group == Group::Apps && chrome[0].added);
        // The Cable pickers offer them too.
        let to = cable_apps_in(&d, "firefox-to-obs", true, &index, &none);
        assert!(
            to.iter()
                .any(|e| e.group == Group::Installed && e.label == "mpv Media Player")
        );
        assert_eq!(to[0].pick, Pick::Browse);
    }

    #[test]
    fn a_running_app_is_a_running_app_though_silent_and_the_rest_wait_behind_browse() {
        use junc_core::launcher::App;
        let app = |id: &str, name: &str, exec: &str| App {
            id: id.into(),
            name: name.into(),
            exec: Some(exec.into()),
            wm_class: None,
            no_display: false,
        };
        let index = Index::new(vec![
            app("google-chrome", "Google Chrome", "google-chrome-stable"),
            app("spotify", "Spotify", "spotify"),
            app("mpv", "mpv Media Player", "mpv"),
        ]);
        let d = describe();
        let running = BTreeSet::from(["mpv".to_owned()]);
        let e = entries_in(&d, "virtual-mic-for-zoom", &index, &running);
        let apps: Vec<&str> = e
            .iter()
            .filter(|e| e.group == Group::Apps)
            .map(|e| e.label.as_str())
            .collect();
        assert_eq!(apps, ["Discord", "mpv Media Player", "Spotify"]);
        // The groups: Chrome waits behind "Select application…".
        let shown: Vec<&str> = filter(&e, "", false)
            .into_iter()
            .map(|i| e[i].label.as_str())
            .collect();
        assert!(!shown.contains(&"Google Chrome"));
        assert_eq!(e[filter(&e, "", false)[0]].pick, Pick::Browse);
        // A search finds it, and drops the Browse row.
        let hits: Vec<&str> = filter(&e, "chrome", false)
            .into_iter()
            .map(|i| e[i].label.as_str())
            .collect();
        assert_eq!(hits, ["Google Chrome"]);
        // Behind it: every launcher app by name, the playing Spotify too;
        // no devices, no Discord (no launcher entry).
        let apps: Vec<&str> = filter(&e, "", true)
            .into_iter()
            .map(|i| e[i].label.as_str())
            .collect();
        assert_eq!(apps, ["Google Chrome", "mpv Media Player", "Spotify"]);
        let hits: Vec<&str> = filter(&e, "MPV", true)
            .into_iter()
            .map(|i| e[i].label.as_str())
            .collect();
        assert_eq!(hits, ["mpv Media Player"]);
        // No launcher apps, no Browse row.
        let bare = entries_in(
            &d,
            "virtual-mic-for-zoom",
            &Index::new(Vec::new()),
            &running,
        );
        assert!(bare.iter().all(|e| e.pick != Pick::Browse));
    }

    #[test]
    fn an_app_without_a_binary_is_matched_by_the_name_pipewire_gives_it() {
        // An app through PipeWire's ALSA plugin: the stream node carries
        // no binary, only "PipeWire ALSA [cliamp]". The row says "cliamp";
        // the Input must still match the stream (owner's r650 report).
        let mut d = describe();
        d.candidates = vec![Candidate {
            node: "alsa_playback.cliamp".into(),
            description: "ALSA Playback [cliamp]".into(),
            kind: "app_playback".into(),
            app: Some("PipeWire ALSA [cliamp]".into()),
            binary: None,
            bluetooth: None,
            inputs: Vec::new(),
        }];
        let e = entries(&d, "virtual-mic-for-zoom");
        let row = e.iter().find(|e| e.group == Group::Apps).expect("cliamp");
        assert_eq!(row.label, "cliamp");
        let m = row.matcher().expect("an app match");
        assert_eq!(m.app.as_deref(), Some("PipeWire ALSA [cliamp]"));
        assert_eq!(m.binary, None);
    }

    #[test]
    fn junctions_that_would_loop_are_left_out() {
        let mut d = describe();
        // The Cable takes the Zoom mic: the mic may not take the Cable.
        let zoom = d.junctions[0].inputs[0].clone();
        let mut feed = zoom;
        feed.matcher = Match {
            junction: Some("virtual-mic-for-zoom".into()),
            ..Match::default()
        };
        d.junctions[1].inputs.push(feed);
        let e = entries(&d, "virtual-mic-for-zoom");
        assert!(e.iter().all(|e| e.group != Group::Junctions));
        // The other way round is fine.
        let e = entries(&d, "firefox-to-obs");
        assert!(e.iter().any(
            |e| e.matcher().and_then(|m| m.junction.as_deref()) == Some("virtual-mic-for-zoom")
        ));
    }

    #[test]
    fn the_search_matches_names_in_any_case() {
        let e = entries(&describe(), "virtual-mic-for-zoom");
        let hits = filter(&e, "SPOT", false);
        assert!(!hits.is_empty());
        assert!(
            hits.iter()
                .all(|&i| e[i].label.to_lowercase().contains("spot"))
        );
        assert_eq!(filter(&e, "  ", false).len(), e.len());
        assert!(filter(&e, "no such thing", false).is_empty());
    }

    #[test]
    fn outputs_start_with_the_default_and_say_where_it_is_heard() {
        let mut d = describe();
        d.candidates.push(Candidate {
            node: "alsa_output.builtin".into(),
            description: "Built-in Audio".into(),
            kind: "sink".into(),
            app: None,
            binary: None,
            bluetooth: None,
            inputs: Vec::new(),
        });
        d.candidates[5].node = "alsa_output.hdmi-stereo".into();
        d.defaults.output = Some("alsa_output.builtin".into());
        let j = &mut d.junctions[0];
        j.listens.truncate(1);
        j.listens[0].target = "default".into();
        let e = outputs(&d, "virtual-mic-for-zoom");
        let rows: Vec<(&str, Icon, bool)> = e
            .iter()
            .map(|e| (e.label.as_str(), e.icon, e.added))
            .collect();
        assert_eq!(
            rows,
            [
                ("", Icon::Speaker, true),
                ("Built-in Audio", Icon::Speaker, true),
                ("HDMI Output", Icon::Screen, false),
            ],
            "the default first; the device it follows is taken too"
        );
        assert_eq!(e[2].pick, Pick::Listen("alsa_output.hdmi-stereo".into()));
        assert!(e.iter().all(|e| e.matcher().is_none()));
        assert_eq!(
            filter(&e, "hdmi", false),
            [2],
            "the search skips the default row"
        );
        assert_eq!(filter(&e, "", false).len(), 3);
        assert!(outputs(&d, "gone").is_empty());
    }

    #[test]
    fn a_cable_picks_playing_apps_to_take_from_and_recording_apps_to_feed() {
        let mut d = describe();
        d.junctions[1].cable_to = Some(Match {
            binary: Some("obs".into()),
            ..Match::default()
        });
        d.junctions[1].inputs[0].matcher = Match {
            binary: Some("discord".into()),
            ..Match::default()
        };
        let from = cable_apps(&d, "firefox-to-obs", false);
        let rows: Vec<(&str, bool)> = from.iter().map(|e| (e.label.as_str(), e.added)).collect();
        assert_eq!(rows, [("Discord", true), ("Spotify", false)]);
        assert!(matches!(from[1].pick, Pick::CableFrom(_)));
        let to = cable_apps(&d, "firefox-to-obs", true);
        let rows: Vec<(&str, bool)> = to.iter().map(|e| (e.label.as_str(), e.added)).collect();
        assert_eq!(rows, [("OBS", true)]);
        assert!(matches!(to[0].pick, Pick::CableTo(_)));
        assert!(cable_apps(&d, "gone", true).is_empty());
        // A DAW under JACK is not offered as a target (owner, 2026-12-13):
        // it picks a Junction's JACK input itself, as on a Mac.
        d.candidates.push(Candidate {
            node: "REAPER".into(),
            description: "REAPER".into(),
            kind: "app_playback".into(),
            app: Some("REAPER".into()),
            binary: None,
            bluetooth: None,
            inputs: vec![junc_ipc::view::JackInput {
                number: 1,
                name: "in1".into(),
                used: false,
            }],
        });
        let to = cable_apps(&d, "firefox-to-obs", true);
        assert!(to.iter().all(|e| e.label != "REAPER"));
    }
}
