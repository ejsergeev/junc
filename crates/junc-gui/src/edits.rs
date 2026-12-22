// SPDX-License-Identifier: GPL-3.0-or-later

//! What the Main screen changes in the config (F4, F7, F8): pure functions
//! on [`Config`]. The caller reads the config, applies one, and sends it
//! back with the revision it read (`GetConfig` → `Apply`), as the CLI
//! does, so the file keeps its comments and concurrent edits are caught.
//! Junction-level changes (on/off, master volume, delete) have their own
//! D-Bus methods and do not come through here.

pub use junc_core::edit::Part;
use junc_core::edit::{self, EditError};
use junc_core::model::{Config, Match};

/// One change.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// Turn it on or off.
    Enabled(Part, bool),
    /// Its volume in percent.
    Volume(Part, u16),
    /// Remove these channel pairs, given the pairs in use now (the default
    /// mapping when the config lists none): the rest become the config's
    /// own list.
    Unlink {
        part: Part,
        remove: Vec<[u8; 2]>,
        in_use: Vec<[u8; 2]>,
    },
    /// Add a channel pair (boards 13, 14), given the pairs in use now; it
    /// is no longer one another tool removed.
    Link {
        part: Part,
        pair: [u8; 2],
        in_use: Vec<[u8; 2]>,
    },
    /// Add an Input taking `matcher`; its id comes from `label`.
    AddInput { matcher: Box<Match>, label: String },
    /// Add a Listen output to `target` (`default` or an output node.name);
    /// its id comes from `label`.
    AddListen { target: String, label: String },
    /// Add this many channels to the Bus (board 16: a pair or one).
    AddBus(u8),
    /// Remove `count` Bus channels from `first` on (a Bus card's menu: a
    /// pair or one); later channels and their links move down.
    RemoveBus { first: u8, count: u8 },
    /// Input Options (board 15): mute the app elsewhere while captured.
    Exclusive { input: String, on: bool },
    /// Input Options: Input channel `ch` feeds Bus channel `bus` alone
    /// (`None`: nothing), given the pairs in use now.
    Feed {
        input: String,
        ch: u8,
        bus: Option<u8>,
        in_use: Vec<[u8; 2]>,
    },
    /// Input Options: remove the Input.
    RemoveInput(String),
    /// Removes the Listen output with this id.
    RemoveListen(String),
    /// A Cable (board 12) takes audio from another app: its one Input
    /// matches `0`.
    CableFrom(Box<Match>),
    /// A Cable delivers to another app.
    CableTo(Box<Match>),
    /// A Listen output goes to another target.
    ListenTarget { listen: String, target: String },
    /// A copy of the Junction named `0` after it (board 21), its id from
    /// the name; it is no system default.
    Duplicate(String),
    /// A Junction a template made (board 49), after the others; its id is
    /// made unique.
    AddJunction(Box<junc_core::model::Junction>),
    /// V12: the Junction is the microphone of app `app` (taking it from
    /// the Junction that had it), or no longer is.
    MicFor { app: Box<Match>, on: bool },
    /// A new Cable (board 27) named `name` from app `from` (its Input's id
    /// from `label`) to app `to`, after the others.
    NewCable {
        name: String,
        from: Box<Match>,
        label: String,
        to: Box<Match>,
    },
}

/// Why an edit was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The Junction is gone: someone else changed the config meanwhile.
    Gone,
    /// The edit does not fit the config as it is now.
    Edit(EditError),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gone => f.write_str("the Junction is gone"),
            Self::Edit(e) => e.fmt(f),
        }
    }
}

impl From<EditError> for Refused {
    fn from(e: EditError) -> Self {
        Self::Edit(e)
    }
}

/// Applies `edit` to Junction `junction`. False when it or the part is
/// gone or the edit no longer fits (someone else changed the config
/// meanwhile); the config is then as it was.
pub fn apply(config: &mut Config, junction: &str, edit: &Edit) -> bool {
    try_apply(config, junction, edit).is_ok()
}

/// [`apply`], saying why an edit was not made.
pub fn try_apply(config: &mut Config, junction: &str, edit: &Edit) -> Result<(), Refused> {
    // Edits that add a Junction rather than change one.
    match edit {
        Edit::AddJunction(j) => {
            // A role or an app another Junction has stays with it, as the
            // CLI does, so the config the daemon gets stays valid.
            edit::add_junction(config, (**j).clone());
            return Ok(());
        }
        Edit::NewCable {
            name,
            from,
            label,
            to,
        } => {
            edit::add_cable(config, name, (**from).clone(), label, (**to).clone());
            return Ok(());
        }
        _ => {}
    }
    let i = config
        .junction
        .iter()
        .position(|j| j.id == junction)
        .ok_or(Refused::Gone)?;
    match edit {
        Edit::Duplicate(name) => {
            edit::duplicate(config, i, name);
            return Ok(());
        }
        Edit::MicFor { app, on: true } => {
            edit::set_mic_for(config, i, (**app).clone())?;
            return Ok(());
        }
        _ => {}
    }
    let j = &mut config.junction[i];
    match edit {
        Edit::Enabled(part, on) => edit::set_enabled(j, part, *on)?,
        Edit::Volume(part, v) => edit::set_volume(j, part, *v)?,
        Edit::Unlink {
            part,
            remove,
            in_use,
        } => {
            edit::unlink(j, part, remove, in_use)?;
        }
        Edit::Link { part, pair, in_use } => {
            edit::link(j, part, *pair, in_use)?;
        }
        Edit::AddInput { matcher, label } => {
            // A device or an output keeps the name the picker showed, so it
            // still reads "Komplete Audio 2" while unplugged (owner,
            // 2026-12-01: it read "alsa_card.usb-Native_Instruments_…").
            let name =
                (matcher.device.is_some() || matcher.monitor.is_some()).then_some(label.as_str());
            edit::add_input(j, (**matcher).clone(), label, None, name)?;
        }
        Edit::AddListen { target, label } => {
            edit::add_listen(j, target, label, None)?;
        }
        Edit::AddBus(n) => edit::add_bus(j, u16::from(*n))?,
        Edit::RemoveBus { first, count } => edit::remove_bus(j, *first, *count)?,
        Edit::CableFrom(m) => edit::set_cable_from(j, (**m).clone())?,
        Edit::CableTo(m) => edit::set_cable_to(j, (**m).clone())?,
        Edit::ListenTarget { listen, target } => edit::set_listen_target(j, listen, target)?,
        Edit::RemoveInput(id) => edit::remove(j, &Part::Input(id.clone()))?,
        Edit::RemoveListen(id) => edit::remove(j, &Part::Listen(id.clone()))?,
        Edit::Exclusive { input, on } => edit::set_exclusive(j, input, *on)?,
        Edit::Feed {
            input,
            ch,
            bus,
            in_use,
        } => edit::feed(j, input, *ch, *bus, in_use)?,
        Edit::MicFor { app, on: false } => {
            edit::remove_mic_for(j, |m| m.same_app(app));
        }
        // Done above.
        Edit::AddJunction(_)
        | Edit::NewCable { .. }
        | Edit::Duplicate(_)
        | Edit::MicFor { on: true, .. } => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use junc_core::model::{DefaultRole, MAX_BUS_CHANNELS};

    const CONFIG: &str = r#"schema = 1
[[junction]]
id = "zoom"
name = "Zoom"
bus = { channels = 4 }
[[junction.input]]
id = "mic"
match = { device = "usb-mic" }
[[junction.input]]
id = "music"
match = { binary = "spotify" }
links = [[1, 3], [2, 4]]
[[junction.listen]]
id = "hp"
target = "default"
"#;

    fn config() -> Config {
        junc_core::config::load(CONFIG, "junctions.toml")
            .expect("config")
            .config
    }

    #[test]
    fn toggles_and_volumes_reach_the_right_part() {
        let mut c = config();
        assert!(apply(
            &mut c,
            "zoom",
            &Edit::Enabled(Part::Input("mic".into()), false)
        ));
        assert!(apply(
            &mut c,
            "zoom",
            &Edit::Volume(Part::Listen("hp".into()), 80)
        ));
        assert!(!c.junction[0].input[0].enabled);
        assert!(c.junction[0].input[1].enabled);
        assert_eq!(c.junction[0].listen[0].volume, 80);
        assert!(!apply(
            &mut c,
            "zoom",
            &Edit::Enabled(Part::Input("gone".into()), true)
        ));
        assert!(!apply(
            &mut c,
            "other",
            &Edit::Volume(Part::Listen("hp".into()), 1)
        ));
    }

    #[test]
    fn unlinking_keeps_the_other_pairs() {
        let mut c = config();
        // Default mapping in use: it becomes the Input's own list, less one.
        let mic = Part::Input("mic".into());
        assert!(apply(
            &mut c,
            "zoom",
            &Edit::Unlink {
                part: mic,
                remove: vec![[1, 1]],
                in_use: vec![[1, 1], [2, 2]],
            }
        ));
        assert_eq!(c.junction[0].input[0].links, Some(vec![[2, 2]]));
        // An own list is edited as it is.
        let music = Part::Input("music".into());
        assert!(apply(
            &mut c,
            "zoom",
            &Edit::Unlink {
                part: music,
                remove: vec![[2, 4]],
                in_use: vec![],
            }
        ));
        assert_eq!(c.junction[0].input[1].links, Some(vec![[1, 3]]));
    }

    #[test]
    fn a_template_filled_in_adds_a_valid_junction() {
        let mut c = config();
        let t = junc_core::preset::builtin("mic-plus-app").expect("template");
        let fills: std::collections::BTreeMap<String, junc_core::preset::Fill> = [
            (
                "mic".to_owned(),
                junc_core::preset::Fill::value("alsa_input.usb-mic"),
            ),
            ("app".to_owned(), junc_core::preset::Fill::value("spotify")),
        ]
        .into();
        let j = t.fill(&fills).expect("filled");
        assert!(apply(&mut c, "", &Edit::AddJunction(Box::new(j.clone()))));
        assert!(apply(&mut c, "", &Edit::AddJunction(Box::new(j))));
        let ids: Vec<&str> = c.junction.iter().skip(1).map(|j| j.id.as_str()).collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1], "ids made unique");
        let text = toml::to_string(&c).expect("toml");
        junc_core::config::load(&text, "junctions.toml").expect("still valid");
    }

    #[test]
    fn a_preset_with_a_taken_default_still_makes_a_valid_junction() {
        // Before, the copy kept `default = "output"` beside the Junction
        // that had it, and the daemon refused the whole config.
        let mut c = config();
        c.junction[0].default = DefaultRole::Output;
        let mut j = c.junction[0].clone();
        j.name = "Podcast".into();
        assert!(apply(&mut c, "", &Edit::AddJunction(Box::new(j))));
        let added = c.junction.last().expect("added");
        assert_eq!(
            (added.id.as_str(), added.default),
            ("podcast", DefaultRole::None)
        );
        let text = toml::to_string(&c).expect("toml");
        junc_core::config::load(&text, "junctions.toml").expect("still valid");
    }

    #[test]
    fn an_app_stops_recording_from_the_junction_whatever_inputs_it_named() {
        let mut c = config();
        let reaper = |inputs| Match {
            binary: Some("reaper".into()),
            inputs,
            ..Match::default()
        };
        c.junction[0].mic_for.push(reaper(Some(vec![1, 2])));
        let off = Edit::MicFor {
            app: Box::new(reaper(None)),
            on: false,
        };
        assert!(apply(&mut c, "zoom", &off));
        assert!(c.junction[0].mic_for.is_empty());
    }

    #[test]
    fn edits_that_no_longer_fit_say_why() {
        let mut c = config();
        assert_eq!(
            try_apply(&mut c, "gone", &Edit::AddBus(1)),
            Err(Refused::Gone)
        );
        assert_eq!(
            try_apply(&mut c, "zoom", &Edit::RemoveInput("x".into())),
            Err(Refused::Edit(EditError::NoInput("x".into())))
        );
        assert_eq!(
            try_apply(&mut c, "zoom", &Edit::CableTo(Box::default())).map_err(|e| e.to_string()),
            Err("not a Cable".to_owned())
        );
    }

    #[test]
    fn a_duplicate_follows_its_original_and_is_no_default() {
        let mut c = config();
        c.junction[0].default = DefaultRole::Input;
        assert!(apply(&mut c, "zoom", &Edit::Duplicate("Zoom copy".into())));
        assert!(apply(&mut c, "zoom", &Edit::Duplicate("Zoom copy".into())));
        let ids: Vec<&str> = c.junction.iter().map(|j| j.id.as_str()).collect();
        assert_eq!(&ids[..3], ["zoom", "zoom-copy-2", "zoom-copy"]);
        assert_eq!(c.junction[1].name, "Zoom copy");
        assert_eq!(c.junction[1].input, c.junction[0].input);
        assert_eq!(c.junction[1].default, DefaultRole::None);
        let text = toml::to_string(&c).expect("toml");
        junc_core::config::load(&text, "junctions.toml").expect("still valid");
        assert!(!apply(&mut c, "gone", &Edit::Duplicate("x".into())));
    }

    #[test]
    fn a_new_cable_has_one_app_input_and_validates() {
        let mut c = config();
        let app = |b: &str| {
            Box::new(Match {
                binary: Some(b.into()),
                ..Match::default()
            })
        };
        let cable = Edit::NewCable {
            name: "New Cable".into(),
            from: app("firefox"),
            label: "Firefox".into(),
            to: app("obs"),
        };
        assert!(apply(&mut c, "", &cable));
        let j = c.junction.last().expect("cable");
        assert_eq!((j.id.as_str(), j.name.as_str()), ("new-cable", "New Cable"));
        assert_eq!(j.input.len(), 1);
        assert_eq!(j.input[0].id, "firefox");
        assert_eq!(
            j.cable.as_ref().map(|c| c.to.binary.clone()),
            Some(Some("obs".into()))
        );
        let text = toml::to_string(&c).expect("toml");
        junc_core::config::load(&text, "junctions.toml").expect("still valid");
    }

    #[test]
    fn added_inputs_get_their_own_id_and_validate() {
        let mut c = config();
        let firefox = Match {
            binary: Some("firefox".into()),
            ..Match::default()
        };
        let mic = Match {
            device: Some("alsa_input.other".into()),
            ..Match::default()
        };
        assert!(apply(
            &mut c,
            "zoom",
            &Edit::AddInput {
                matcher: Box::new(firefox),
                label: "Firefox".into()
            }
        ));
        // "Music" is taken by an Input already… as "music".
        assert!(apply(
            &mut c,
            "zoom",
            &Edit::AddInput {
                matcher: Box::new(mic),
                label: "Music".into()
            }
        ));
        let ids: Vec<&str> = c.junction[0].input.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["mic", "music", "firefox", "music-2"]);
        assert!(c.junction[0].input[2].enabled);
        assert_eq!(c.junction[0].input[2].volume, 100);
        let text = toml::to_string(&c).expect("toml");
        junc_core::config::load(&text, "junctions.toml").expect("still valid");
        assert!(!apply(
            &mut c,
            "gone",
            &Edit::AddInput {
                matcher: Box::default(),
                label: "x".into()
            }
        ));
    }

    #[test]
    fn added_listen_outputs_get_their_own_id_and_validate() {
        let mut c = config();
        let add = |c: &mut Config, target: &str, label: &str| {
            apply(
                c,
                "zoom",
                &Edit::AddListen {
                    target: target.into(),
                    label: label.into(),
                },
            )
        };
        assert!(add(&mut c, "alsa_output.hdmi", "HDMI Output"));
        assert!(add(&mut c, "default", "default"));
        assert!(add(&mut c, "alsa_output.hdmi-2", "HDMI Output"));
        let l = &c.junction[0].listen;
        let got: Vec<(&str, &str)> = l
            .iter()
            .map(|l| (l.id.as_str(), l.target.as_str()))
            .collect();
        assert_eq!(
            &got[got.len() - 3..],
            [
                ("hdmi-output", "alsa_output.hdmi"),
                ("default", "default"),
                ("hdmi-output-2", "alsa_output.hdmi-2"),
            ]
        );
        assert!(l.iter().all(|l| l.enabled && l.links.is_none()));
        let text = toml::to_string(&c).expect("toml");
        junc_core::config::load(&text, "junctions.toml").expect("still valid");
        assert!(!apply(
            &mut c,
            "gone",
            &Edit::AddListen {
                target: "default".into(),
                label: "default".into()
            }
        ));
    }

    #[test]
    fn a_device_keeps_the_name_the_picker_showed() {
        let mut c = config();
        let device = |node: &str| Match {
            device: Some(node.into()),
            ..Match::default()
        };
        assert!(apply(
            &mut c,
            "zoom",
            &Edit::AddInput {
                matcher: Box::new(device(
                    "alsa_card.usb-Native_Instruments_Komplete_Audio_2_FFFFFFFF-00"
                )),
                label: "Komplete Audio 2 Pro".into(),
            }
        ));
        let added = c.junction[0].input.last().expect("added");
        assert_eq!(added.name.as_deref(), Some("Komplete Audio 2 Pro"));
        // An app keeps no name: it shows as it plays.
        assert!(apply(
            &mut c,
            "zoom",
            &Edit::AddInput {
                matcher: Box::new(Match {
                    app: Some("cliamp".into()),
                    ..Match::default()
                }),
                label: "cliamp".into(),
            }
        ));
        assert_eq!(c.junction[0].input.last().expect("app").name, None);
    }

    #[test]
    fn the_bus_grows_by_a_pair_or_one_up_to_its_limit() {
        let mut c = config();
        assert!(apply(&mut c, "zoom", &Edit::AddBus(2)));
        assert!(apply(&mut c, "zoom", &Edit::AddBus(1)));
        assert_eq!(c.junction[0].bus.channels, 7);
        c.junction[0].bus.channels = MAX_BUS_CHANNELS - 1;
        assert!(!apply(&mut c, "zoom", &Edit::AddBus(2)), "never past 64");
        assert_eq!(c.junction[0].bus.channels, MAX_BUS_CHANNELS - 1);
        assert!(apply(&mut c, "zoom", &Edit::AddBus(1)));
        let text = toml::to_string(&c).expect("toml");
        junc_core::config::load(&text, "junctions.toml").expect("still valid");
        assert!(!apply(&mut c, "gone", &Edit::AddBus(1)));
    }

    #[test]
    fn a_bus_pair_goes_and_later_links_move_down() {
        let mut c = config();
        let j = &mut c.junction[0];
        j.bus.channels = 4;
        j.input[0].links = Some(vec![[1, 1], [2, 2], [1, 3], [2, 4]]);
        let pair = Edit::RemoveBus { first: 1, count: 2 };
        assert!(apply(&mut c, "zoom", &pair));
        let j = &c.junction[0];
        assert_eq!(j.bus.channels, 2);
        assert_eq!(
            j.input[0].links,
            Some(vec![[1, 1], [2, 2]]),
            "3–4 became 1–2"
        );
        // The last channels stay: a Bus has at least one.
        assert!(!apply(&mut c, "zoom", &pair));
        assert_eq!(c.junction[0].bus.channels, 2);
        assert!(apply(
            &mut c,
            "zoom",
            &Edit::RemoveBus { first: 2, count: 1 }
        ));
        assert_eq!(c.junction[0].bus.channels, 1);
        let text = toml::to_string(&c).expect("toml");
        junc_core::config::load(&text, "junctions.toml").expect("still valid");
    }

    #[test]
    fn input_options_change_exclusive_feeds_and_remove_it() {
        let mut c = config();
        let ex = |on| Edit::Exclusive {
            input: "music".into(),
            on,
        };
        assert!(apply(&mut c, "zoom", &ex(true)));
        assert!(c.junction[0].input[1].exclusive);
        // music: 1 → 3, 2 → 4. Channel 1 to Bus 1 instead; 2 to nothing.
        let feed = |ch, bus| Edit::Feed {
            input: "music".into(),
            ch,
            bus,
            in_use: vec![[1, 3], [2, 4]],
        };
        assert!(apply(&mut c, "zoom", &feed(1, Some(1))));
        assert_eq!(c.junction[0].input[1].links, Some(vec![[1, 1], [2, 4]]));
        assert!(apply(&mut c, "zoom", &feed(2, None)));
        assert_eq!(c.junction[0].input[1].links, Some(vec![[1, 1]]));
        assert!(
            !apply(&mut c, "zoom", &feed(1, Some(5))),
            "no Bus channel 5"
        );
        // mic has no list of its own: the pairs in use become it.
        assert!(apply(
            &mut c,
            "zoom",
            &Edit::Feed {
                input: "mic".into(),
                ch: 2,
                bus: Some(1),
                in_use: vec![[1, 1], [2, 2]],
            }
        ));
        assert_eq!(c.junction[0].input[0].links, Some(vec![[1, 1], [2, 1]]));
        let text = toml::to_string(&c).expect("toml");
        junc_core::config::load(&text, "junctions.toml").expect("still valid");
        assert!(apply(&mut c, "zoom", &Edit::RemoveInput("mic".into())));
        assert!(!apply(&mut c, "zoom", &Edit::RemoveInput("mic".into())));
        let ids: Vec<&str> = c.junction[0].input.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["music"]);
        assert!(!apply(
            &mut c,
            "zoom",
            &Edit::Exclusive {
                input: "mic".into(),
                on: true
            }
        ));
    }

    #[test]
    fn a_cable_changes_its_apps_and_a_listen_its_target() {
        let text = format!(
            "{CONFIG}\n[[junction]]\nid = \"ff\"\nname = \"Firefox → OBS\"\nkind = \"cable\"\n\
             [[junction.input]]\nid = \"firefox\"\nmatch = {{ binary = \"firefox\" }}\n\
             [junction.cable]\nto = {{ binary = \"obs\" }}\n"
        );
        let mut c = junc_core::config::load(&text, "junctions.toml")
            .expect("config")
            .config;
        let app = |b: &str| {
            Box::new(Match {
                binary: Some(b.into()),
                ..Match::default()
            })
        };
        assert!(apply(&mut c, "ff", &Edit::CableFrom(app("chromium"))));
        assert!(apply(&mut c, "ff", &Edit::CableTo(app("discord"))));
        assert_eq!(
            c.junction[1].input[0].matcher.binary.as_deref(),
            Some("chromium")
        );
        assert_eq!(
            c.junction[1].cable.as_ref().map(|c| c.to.binary.as_deref()),
            Some(Some("discord"))
        );
        assert!(
            !apply(&mut c, "zoom", &Edit::CableTo(app("x"))),
            "not a Cable"
        );
        assert!(
            !apply(&mut c, "zoom", &Edit::CableFrom(app("x"))),
            "not a Cable"
        );
        assert!(apply(
            &mut c,
            "zoom",
            &Edit::ListenTarget {
                listen: "hp".into(),
                target: "alsa_output.hdmi".into()
            }
        ));
        assert_eq!(c.junction[0].listen[0].target, "alsa_output.hdmi");
        let text = toml::to_string(&c).expect("toml");
        junc_core::config::load(&text, "junctions.toml").expect("still valid");
    }

    #[test]
    fn linking_adds_the_pair_to_the_ones_in_use() {
        let mut c = config();
        let link = |part: Part, pair, in_use: Vec<[u8; 2]>| Edit::Link { part, pair, in_use };
        // music has its own list: 1 → 3, 2 → 4.
        assert!(apply(
            &mut c,
            "zoom",
            &link(Part::Input("music".into()), [1, 1], vec![])
        ));
        assert_eq!(
            c.junction[0].input[1].links,
            Some(vec![[1, 1], [1, 3], [2, 4]])
        );
        // mic follows the default mapping: it becomes its own list.
        c.junction[0].input[0].suppressed = vec![[2, 2]];
        assert!(apply(
            &mut c,
            "zoom",
            &link(Part::Input("mic".into()), [2, 2], vec![[1, 1]])
        ));
        assert_eq!(c.junction[0].input[0].links, Some(vec![[1, 1], [2, 2]]));
        assert!(
            c.junction[0].input[0].suppressed.is_empty(),
            "not removed any more"
        );
        assert!(apply(
            &mut c,
            "zoom",
            &link(Part::Listen("hp".into()), [3, 1], vec![[1, 1], [2, 2]])
        ));
        assert_eq!(
            c.junction[0].listen[0].links,
            Some(vec![[1, 1], [2, 2], [3, 1]])
        );
        let text = toml::to_string(&c).expect("toml");
        junc_core::config::load(&text, "junctions.toml").expect("still valid");
    }
}
