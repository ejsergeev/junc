// SPDX-License-Identifier: GPL-3.0-or-later

//! Config edits behind the CLI commands. Pure functions on [`Config`]: the
//! caller reads the config, applies one of these, and sends the result back
//! with the revision it read, so concurrent changes are detected.

use junc_core::edit::{self as core, EditError, Kept, Part};
use junc_core::model::{Config, DefaultRole, Junction, MAX_BUS_CHANNELS, Match};
use junc_ipc::ErrorBody;
use junc_ipc::view::JunctionView;
use junc_l10n::{tr, trf};

/// Result of a step that can fail with a user-facing error.
pub type Result<T> = std::result::Result<T, ErrorBody>;

pub fn usage(message: String, hint: &str) -> ErrorBody {
    ErrorBody::new("E_USAGE", message, Some(hint))
}

fn not_found(message: String, hint: &str) -> ErrorBody {
    ErrorBody::new(junc_ipc::codes::NOT_FOUND, message, Some(hint))
}

/// Edit distance, for "did you mean".
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != *cb)).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

/// The closest candidate to `wanted`, if it is close enough to suggest.
fn suggest<'a>(wanted: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let w = wanted.to_lowercase();
    // A candidate the user typed the start of counts as close (`zoom` for
    // `zoom-mic`).
    candidates
        .into_iter()
        .map(|c| {
            let lc = c.to_lowercase();
            let d = if lc.starts_with(&w) {
                1
            } else {
                distance(&w, &lc)
            };
            (d, c)
        })
        .filter(|(d, _)| *d <= (w.chars().count() / 3).max(2))
        .min_by_key(|(d, _)| *d)
        .map(|(_, c)| c)
}

pub fn did_you_mean<'a>(
    wanted: &str,
    candidates: impl IntoIterator<Item = &'a str>,
    list: &str,
) -> String {
    match suggest(wanted, candidates) {
        Some(s) => trf("Did you mean '{s}'?", &[("s", &s)]),
        None => list.to_owned(),
    }
}

/// Index of the Junction called `name`: its id, or its name ignoring case.
pub fn find(config: &Config, name: &str) -> Result<usize> {
    let js = &config.junction;
    if let Some(i) = js.iter().position(|j| j.id == name) {
        return Ok(i);
    }
    let by_name: Vec<usize> = js
        .iter()
        .enumerate()
        .filter(|(_, j)| j.name.to_lowercase() == name.to_lowercase())
        .map(|(i, _)| i)
        .collect();
    match by_name.as_slice() {
        [i] => Ok(*i),
        [] => Err(not_found(
            trf("No Junction called '{name}'.", &[("name", &name)]),
            &did_you_mean(
                name,
                js.iter().flat_map(|j| [j.id.as_str(), j.name.as_str()]),
                "See them with `junc list`.",
            ),
        )),
        _ => Err(usage(
            trf("Several Junctions are called '{name}'.", &[("name", &name)]),
            "Use the id shown by `junc list`.",
        )),
    }
}

/// The CLI's words for a refused edit of Junction `j`.
fn refused(j: &Junction, e: EditError) -> ErrorBody {
    match e {
        EditError::NoInput(id) => not_found(
            trf("'{j}' has no Input '{id}'.", &[("j", &j.name), ("id", &id)]),
            &did_you_mean(
                &id,
                j.input.iter().map(|i| i.id.as_str()),
                "See the Inputs with `junc status`.",
            ),
        ),
        EditError::NoListen(id) => not_found(
            trf(
                "'{j}' has no Listen output '{id}'.",
                &[("j", &j.name), ("id", &id)],
            ),
            &did_you_mean(
                &id,
                j.listen.iter().map(|l| l.id.as_str()),
                "See the Listen outputs with `junc status`.",
            ),
        ),
        EditError::InputExists(id) => usage(
            trf(
                "'{j}' already has an Input '{id}'.",
                &[("j", &j.name), ("id", &id)],
            ),
            "Pick another --id.",
        ),
        EditError::ListenExists(id) => usage(
            trf(
                "'{j}' already has a Listen output '{id}'.",
                &[("j", &j.name), ("id", &id)],
            ),
            "Pick another --id.",
        ),
        EditError::NoBusChannel { ch, channels } => usage(
            trf(
                "'{j}' has Bus channels 1 to {n}; there is no channel {b}.",
                &[("j", &j.name), ("n", &channels), ("b", &ch)],
            ),
            "Add channels with `junc bus add`.",
        ),
        EditError::LastBusChannel => usage(
            trf("'{j}' needs at least one Bus channel.", &[("j", &j.name)]),
            "Delete the Junction instead: `junc delete`.",
        ),
        // A value out of range, as juncd's validation answered it before
        // the edits were shared (exit code 3).
        EditError::BusFull { channels } => ErrorBody::new(
            junc_core::diag::codes::RANGE,
            trf(
                "'{j}' can have at most {max} Bus channels, not {n}.",
                &[("j", &j.name), ("max", &MAX_BUS_CHANNELS), ("n", &channels)],
            ),
            Some("See the Bus with `junc status`."),
        ),
        EditError::LinkDirection => usage(
            "A link goes from an Input to the Bus, or from the Bus to a Listen output.".into(),
            LINK_HINT,
        ),
        EditError::NoLink([a, b]) => not_found(
            trf("There is no link {a} → {b}.", &[("a", &a), ("b", &b)]),
            "See the links with `junc status --json`.",
        ),
        EditError::IsACable => usage(
            trf(
                "{name} is a Cable; it already delivers to its app.",
                &[("name", &j.name)],
            ),
            "Make a Junction the microphone of an app instead.",
        ),
        // No command edits a Cable's apps or imports through here.
        e @ (EditError::NotACable | EditError::NotOneAppIntoAnother) => {
            ErrorBody::new("E_USAGE", e.to_string(), None)
        }
    }
}

/// Runs `f` on Junction `index`, wording a refusal for the CLI.
fn on<T>(
    config: &mut Config,
    index: usize,
    f: impl FnOnce(&mut Junction) -> core::Result<T>,
) -> Result<T> {
    // An edit that fails changes nothing, so the Junction words it as is.
    let j = &mut config.junction[index];
    f(j).map_err(|e| refused(j, e))
}

fn app(binary: &str) -> Match {
    Match {
        binary: Some(binary.to_owned()),
        ..Match::default()
    }
}

/// Adds a Cable from one app to another; returns its id.
pub fn create_cable(config: &mut Config, from: &str, to: &str, name: Option<&str>) -> String {
    let name = name.map_or_else(
        || trf("{from} to {to}", &[("from", &from), ("to", &to)]),
        str::to_owned,
    );
    core::add_cable(config, &name, app(from), from, app(to))
}

/// Copies a Junction under a new name; the copy is not a default device.
pub fn duplicate(config: &mut Config, index: usize, name: Option<&str>) -> String {
    let name = name.map_or_else(
        || trf("{name} copy", &[("name", &config.junction[index].name)]),
        str::to_owned,
    );
    core::duplicate(config, index, &name)
}

/// What an Input takes audio from.
#[derive(Debug, Clone)]
pub enum Source {
    App(String),
    Device(String),
    Monitor(String),
    Junction(String),
}

impl Source {
    fn matcher(&self) -> Match {
        let mut m = Match::default();
        match self {
            Self::App(b) => m.binary = Some(b.clone()),
            Self::Device(d) => m.device = Some(d.clone()),
            Self::Monitor(s) => m.monitor = Some(s.clone()),
            Self::Junction(j) => m.junction = Some(j.clone()),
        }
        m
    }

    fn label(&self) -> &str {
        match self {
            Self::App(s) | Self::Device(s) | Self::Monitor(s) | Self::Junction(s) => s,
        }
    }
}

/// How an Input is added: `junc input add`'s options.
#[derive(Debug, Clone, Default)]
pub struct InputOptions<'a> {
    /// Take the app off the default output while it is captured (F11).
    pub exclusive: bool,
    /// Wait for the device's Pro Audio profile (F15).
    pub pro_audio: bool,
    /// The Input's id; made from the source when not given.
    pub id: Option<&'a str>,
    /// The name to show for it, e.g. a device's description.
    pub name: Option<&'a str>,
}

/// Adds an Input; returns its id. A nested Junction may be named by id or
/// name; the config always stores its id.
pub fn input_add(
    config: &mut Config,
    index: usize,
    source: &Source,
    options: &InputOptions<'_>,
) -> Result<String> {
    let source = match source {
        Source::Junction(name) => Source::Junction(config.junction[find(config, name)?].id.clone()),
        other => other.clone(),
    };
    let mut matcher = source.matcher();
    if options.pro_audio {
        matcher.profile = Some(junc_core::proaudio::PRO_AUDIO.to_owned());
    }
    on(config, index, |j| {
        let id = core::add_input(j, matcher, source.label(), options.id, options.name)?;
        core::set_exclusive(j, &id, options.exclusive)?;
        Ok(id)
    })
}

/// Removes an Input.
pub fn input_remove(config: &mut Config, index: usize, id: &str) -> Result<()> {
    on(config, index, |j| {
        core::remove(j, &Part::Input(id.to_owned()))
    })
}

/// Turns an Input on or off.
pub fn input_enable(config: &mut Config, index: usize, id: &str, enabled: bool) -> Result<()> {
    on(config, index, |j| {
        core::set_enabled(j, &Part::Input(id.to_owned()), enabled)
    })
}

/// Sets whether an Input takes its app away from the default output.
pub fn input_exclusive(config: &mut Config, index: usize, id: &str, exclusive: bool) -> Result<()> {
    on(config, index, |j| core::set_exclusive(j, id, exclusive))
}

/// Makes Junction `index` the microphone of app `binary` (for a JACK
/// app, on its `inputs`); returns the index of the Junction that had the
/// app before, if another had it.
pub fn mic_for_add(
    config: &mut Config,
    index: usize,
    binary: &str,
    inputs: Option<Vec<u8>>,
) -> Result<Option<usize>> {
    let app = Match {
        inputs,
        ..app(binary)
    };
    core::set_mic_for(config, index, app).map_err(|e| refused(&config.junction[index], e))
}

/// The app records from its own microphone choice again.
pub fn mic_for_remove(config: &mut Config, index: usize, binary: &str) -> Result<()> {
    let j = &mut config.junction[index];
    if core::remove_mic_for(j, |m| m.binary.as_deref() == Some(binary)) > 0 {
        return Ok(());
    }
    let listed: Vec<&str> = j
        .mic_for
        .iter()
        .filter_map(|m| m.binary.as_deref())
        .collect();
    let hint = if listed.is_empty() {
        tr("It is not the microphone of any app.").to_string()
    } else {
        trf(
            "It is the microphone of: {apps}.",
            &[("apps", &listed.join(", "))],
        )
    };
    Err(not_found(
        trf(
            "{name} is not the microphone of {app}.",
            &[("name", &j.name), ("app", &binary)],
        ),
        &hint,
    ))
}

/// Sets an Input's volume.
pub fn input_volume(config: &mut Config, index: usize, id: &str, percent: u16) -> Result<()> {
    on(config, index, |j| {
        core::set_volume(j, &Part::Input(id.to_owned()), percent)
    })
}

/// Sets a Listen output's volume.
pub fn listen_volume(config: &mut Config, index: usize, id: &str, percent: u16) -> Result<()> {
    on(config, index, |j| {
        core::set_volume(j, &Part::Listen(id.to_owned()), percent)
    })
}

/// Adds a Listen output to `target` (`default` or an output node name);
/// returns its id.
pub fn listen_add(
    config: &mut Config,
    index: usize,
    target: &str,
    id: Option<&str>,
) -> Result<String> {
    on(config, index, |j| core::add_listen(j, target, target, id))
}

/// Removes a Listen output.
pub fn listen_remove(config: &mut Config, index: usize, id: &str) -> Result<()> {
    on(config, index, |j| {
        core::remove(j, &Part::Listen(id.to_owned()))
    })
}

/// Adds `count` channels to the Bus.
pub fn bus_add(config: &mut Config, index: usize, count: u16) -> Result<()> {
    on(config, index, |j| core::add_bus(j, count))
}

/// Removes Bus channel `ch` (1-based). Links to later channels move down
/// one so they keep pointing at the same audio.
pub fn bus_remove(config: &mut Config, index: usize, ch: u8) -> Result<()> {
    let j = &mut config.junction[index];
    match core::remove_bus(j, ch, 1) {
        Ok(()) => Ok(()),
        // Naming a channel to remove is not asking for more of them.
        Err(EditError::NoBusChannel { channels, .. }) => Err(usage(
            trf(
                "'{j}' has channels 1 to {n}; there is no channel {ch}.",
                &[("j", &j.name), ("n", &channels), ("ch", &ch)],
            ),
            "See the Bus with `junc status`.",
        )),
        Err(e) => Err(refused(j, e)),
    }
}

/// One end of a link: a Bus channel, or a channel of an Input or Listen
/// output (`mic:1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Bus(u8),
    Entry(String, u8),
}

fn channel(text: &str, hint: &str) -> Result<u8> {
    text.parse::<u8>()
        .ok()
        .filter(|c| *c >= 1)
        .ok_or_else(|| usage(trf("'{t}' is not a channel number.", &[("t", &text)]), hint))
}

impl std::str::FromStr for End {
    type Err = ErrorBody;
    fn from_str(s: &str) -> Result<Self> {
        match s.rsplit_once(':') {
            Some((id, ch)) => Ok(Self::Entry(
                id.to_owned(),
                channel(ch, "Channels count from 1.")?,
            )),
            None => Ok(Self::Bus(channel(s, LINK_HINT)?)),
        }
    }
}

const LINK_HINT: &str = "Link an Input channel to a Bus channel (`junc link NAME mic:1 2`) \
or a Bus channel to a Listen output channel (`junc link NAME 1 speakers:2`).";

/// The part a link from `from` to `to` belongs to, the pair in its list,
/// and the pairs in use now (from the daemon's view) for a part on the
/// default mapping.
fn target(
    j: &Junction,
    view: Option<&JunctionView>,
    from: &End,
    to: &End,
) -> core::Result<(Part, [u8; 2], Vec<[u8; 2]>)> {
    let in_use = |links: Option<&Vec<[u8; 2]>>| links.cloned().unwrap_or_default();
    match (from, to) {
        (End::Entry(id, c), End::Bus(b)) => {
            let i = j.input.iter().position(|x| &x.id == id);
            let i = i.ok_or_else(|| EditError::NoInput(id.clone()))?;
            let used = in_use(view.and_then(|v| v.inputs.get(i)).map(|v| &v.links));
            Ok((Part::Input(id.clone()), [*c, *b], used))
        }
        (End::Bus(b), End::Entry(id, c)) => {
            let i = j.listen.iter().position(|x| &x.id == id);
            let i = i.ok_or_else(|| EditError::NoListen(id.clone()))?;
            let used = in_use(view.and_then(|v| v.listens.get(i)).map(|v| &v.links));
            Ok((Part::Listen(id.clone()), [*b, *c], used))
        }
        _ => Err(EditError::LinkDirection),
    }
}

/// Adds a link. Returns false if it was already there.
pub fn link(
    config: &mut Config,
    index: usize,
    view: Option<&JunctionView>,
    from: &End,
    to: &End,
) -> Result<bool> {
    on(config, index, |j| {
        // A Bus channel out of range is reported before the Input or
        // Listen output named, as it always was (exit code 2, not 4).
        for end in [from, to] {
            if let End::Bus(b) = end
                && *b > j.bus.channels
            {
                return Err(EditError::NoBusChannel {
                    ch: *b,
                    channels: j.bus.channels,
                });
            }
        }
        let (part, pair, in_use) = target(j, view, from, to)?;
        core::link(j, &part, pair, &in_use)
    })
}

/// Removes a link.
pub fn unlink(
    config: &mut Config,
    index: usize,
    view: Option<&JunctionView>,
    from: &End,
    to: &End,
) -> Result<()> {
    on(config, index, |j| {
        let (part, pair, in_use) = target(j, view, from, to)?;
        match core::unlink(j, &part, &[pair], &in_use)? {
            0 => Err(EditError::NoLink(pair)),
            _ => Ok(()),
        }
    })
}

/// Adds a Junction made from a preset or template (F22, F24), named `name`
/// or as the preset says, with an id made unique from the name. Returns
/// its id and notes for the user: a default role or an app another
/// Junction already has stays with it.
pub fn add_junction(
    config: &mut Config,
    mut j: Junction,
    name: Option<&str>,
) -> (String, Vec<String>) {
    if let Some(n) = name {
        n.clone_into(&mut j.name);
    }
    let (id, kept) = core::add_junction(config, j);
    let notes = kept
        .into_iter()
        .map(|k| match k {
            Kept::Default { other, role } => {
                let role = match role {
                    DefaultRole::Output => "output",
                    _ => "input",
                };
                trf(
                    "{other} stays the default {role}; make this one the default with: junc switch {id}",
                    &[
                        ("other", &config.junction[other].name),
                        ("role", &role),
                        ("id", &id),
                    ],
                )
            }
            Kept::Mic { app, other } => {
                let shown = app
                    .app
                    .as_deref()
                    .or(app.binary.as_deref())
                    .unwrap_or_default();
                trf(
                    "{app} keeps recording from {other}; move it with: junc mic-for add {id} {app}",
                    &[
                        ("app", &shown),
                        ("other", &config.junction[other].name),
                        ("id", &id),
                    ],
                )
            }
        })
        .collect();
    (id, notes)
}

/// Adds a Junction or Cable made from an existing setup (F13); returns its
/// id. The setup's apps, devices and monitors become Inputs and the
/// outputs it plays to become Listen outputs; a Cable needs one app into
/// another.
pub fn import(
    config: &mut Config,
    item: &junc_core::import::Importable,
    as_cable: bool,
) -> Result<String> {
    core::import(config, item, as_cable).map_err(|e| match e {
        EditError::NotOneAppIntoAnother => usage(
            trf(
                "'{id}' is not one app into another, so it cannot be a Cable.",
                &[("id", &item.id)],
            ),
            "Import it as a Junction: --as junction",
        ),
        other => ErrorBody::new(junc_ipc::codes::INTERNAL, other.to_string(), None),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use junc_core::config;

    const CONFIG: &str = r#"schema = 1
[[junction]]
id = "zoom"
name = "Zoom Mic"
bus = { channels = 4 }
[[junction.input]]
id = "mic"
match = { device = "alsa_input.usb-mic" }
links = [[1, 1], [1, 2], [1, 3]]
[[junction.listen]]
id = "hp"
target = "default"
links = [[1, 1], [4, 2]]
[[junction]]
id = "obs"
name = "OBS Mix"
"#;

    fn cfg() -> Config {
        config::load(CONFIG, "junctions.toml")
            .expect("config")
            .config
    }

    fn valid(c: &Config) {
        let text = config::to_toml(c);
        if let Err(d) = config::load(&text, "out.toml") {
            panic!("{d:?}\n{text}");
        }
    }

    #[test]
    fn names_resolve_by_id_or_name_with_suggestions() {
        let c = cfg();
        assert_eq!(find(&c, "obs").ok(), Some(1));
        assert_eq!(find(&c, "zoom mic").ok(), Some(0));
        let e = find(&c, "zom").expect_err("unknown");
        assert_eq!(e.code, "E_NOT_FOUND");
        assert_eq!(e.hint.as_deref(), Some("Did you mean 'zoom'?"));
        let e = find(&c, "zoom m").expect_err("prefix");
        assert_eq!(e.hint.as_deref(), Some("Did you mean 'Zoom Mic'?"));
        let e = find(&c, "something else").expect_err("unknown");
        assert_eq!(e.hint.as_deref(), Some("See them with `junc list`."));
    }

    #[test]
    fn cables_and_duplicates_validate() {
        let mut c = cfg();
        let id = create_cable(&mut c, "spotify", "obs", None);
        assert_eq!(id, "spotify-to-obs");
        let copy = duplicate(&mut c, 0, None);
        assert_eq!(copy, "zoom-mic-copy");
        assert_eq!(c.junction[1].name, "Zoom Mic copy");
        valid(&c);
    }

    #[test]
    fn inputs_and_listens_are_added_and_removed() {
        let mut c = cfg();
        assert_eq!(
            input_add(
                &mut c,
                1,
                &Source::App("firefox".into()),
                &InputOptions {
                    exclusive: true,
                    ..InputOptions::default()
                }
            )
            .ok()
            .as_deref(),
            Some("firefox")
        );
        assert!(c.junction[1].input[0].exclusive);
        let plain = InputOptions::default();
        assert_eq!(
            input_add(&mut c, 1, &Source::Junction("Zoom Mic".into()), &plain)
                .ok()
                .as_deref(),
            Some("zoom")
        );
        assert_eq!(
            c.junction[1].input[1].matcher.junction.as_deref(),
            Some("zoom")
        );
        let taken = InputOptions {
            id: Some("firefox"),
            ..InputOptions::default()
        };
        let e = input_add(&mut c, 1, &Source::App("x".into()), &taken).expect_err("taken");
        assert_eq!(e.message, "'OBS Mix' already has an Input 'firefox'.");
        let device = InputOptions {
            name: Some("Blue Yeti"),
            pro_audio: true,
            ..InputOptions::default()
        };
        let id = input_add(
            &mut c,
            1,
            &Source::Device("alsa_input.usb-yeti".into()),
            &device,
        )
        .expect("device");
        let added = c.junction[1]
            .input
            .iter()
            .find(|i| i.id == id)
            .expect("added");
        assert_eq!(added.name.as_deref(), Some("Blue Yeti"));
        assert_eq!(
            added.matcher.profile.as_deref(),
            Some(junc_core::proaudio::PRO_AUDIO)
        );
        assert_eq!(
            listen_add(&mut c, 1, "default", None).ok().as_deref(),
            Some("default")
        );
        valid(&c);
        input_enable(&mut c, 1, "firefox", false).expect("disable");
        assert!(!c.junction[1].input[0].enabled);
        input_remove(&mut c, 1, "firefox").expect("remove");
        listen_remove(&mut c, 1, "default").expect("remove");
        assert_eq!(
            input_remove(&mut c, 1, "nope").expect_err("missing").code,
            "E_NOT_FOUND"
        );
        valid(&c);
    }

    #[test]
    fn mic_for_moves_an_app_and_never_lands_on_a_cable() {
        let mut c = cfg();
        assert_eq!(mic_for_add(&mut c, 0, "discord", None).ok(), Some(None));
        assert_eq!(
            mic_for_add(&mut c, 1, "discord", Some(vec![1])).ok(),
            Some(Some(0))
        );
        let cable = create_cable(&mut c, "spotify", "obs", None);
        let i = find(&c, &cable).expect("cable");
        let e = mic_for_add(&mut c, i, "zoom", None).expect_err("a Cable");
        assert_eq!(
            e.message,
            "spotify to obs is a Cable; it already delivers to its app."
        );
        let e = mic_for_remove(&mut c, 0, "discord").expect_err("moved away");
        assert_eq!(
            e.hint.as_deref(),
            Some("It is not the microphone of any app.")
        );
        mic_for_remove(&mut c, 1, "discord").expect("remove");
        valid(&c);
    }

    #[test]
    fn a_preset_leaves_taken_roles_and_apps_with_a_note() {
        let mut c = cfg();
        c.junction[0].default = DefaultRole::Output;
        mic_for_add(&mut c, 0, "discord", None).expect("mic");
        let mut j = c.junction[0].clone();
        j.mic_for = vec![app("discord")];
        let (id, notes) = add_junction(&mut c, j, Some("Podcast"));
        assert_eq!(id, "podcast");
        assert_eq!(
            notes,
            [
                "Zoom Mic stays the default output; make this one the default with: junc switch podcast",
                "discord keeps recording from Zoom Mic; move it with: junc mic-for add podcast discord",
            ]
        );
        valid(&c);
    }

    #[test]
    fn removing_a_bus_channel_shifts_later_links() {
        let mut c = cfg();
        bus_remove(&mut c, 0, 2).expect("remove");
        let j = &c.junction[0];
        assert_eq!(j.bus.channels, 3);
        assert_eq!(j.input[0].links.as_deref(), Some(&[[1, 1], [1, 2]][..]));
        assert_eq!(j.listen[0].links.as_deref(), Some(&[[1, 1], [3, 2]][..]));
        let e = bus_remove(&mut c, 0, 9).expect_err("no channel 9");
        assert_eq!(
            e.message,
            "'Zoom Mic' has channels 1 to 3; there is no channel 9."
        );
        assert_eq!(e.hint.as_deref(), Some("See the Bus with `junc status`."));
        bus_add(&mut c, 0, 2).expect("add");
        assert_eq!(c.junction[0].bus.channels, 5);
        let e = bus_add(&mut c, 0, 60).expect_err("past 64");
        assert_eq!(
            e.message,
            "'Zoom Mic' can have at most 64 Bus channels, not 65."
        );
        assert_eq!(e.code, "E_CONFIG_RANGE", "exit code 3, as juncd answered");
        let e = bus_add(&mut c, 0, 256).expect_err("far past 64");
        assert_eq!(
            e.message,
            "'Zoom Mic' can have at most 64 Bus channels, not 261."
        );
        assert_eq!(c.junction[0].bus.channels, 5, "unchanged");
        c.junction[1].bus.channels = 1;
        let e = bus_remove(&mut c, 1, 1).expect_err("last channel");
        assert_eq!(e.message, "'OBS Mix' needs at least one Bus channel.");
        valid(&c);
    }

    #[test]
    fn links_are_added_and_removed_from_the_mapping_in_use() {
        let mut c = cfg();
        let from: End = "mic:1".parse().expect("end");
        let to: End = "4".parse().expect("end");
        assert!(link(&mut c, 0, None, &from, &to).expect("link"));
        assert!(
            !link(&mut c, 0, None, &from, &to).expect("again"),
            "already there"
        );
        unlink(&mut c, 0, None, &from, &"1".parse().expect("end")).expect("unlink");
        assert_eq!(
            c.junction[0].input[0].links.as_deref(),
            Some(&[[1, 2], [1, 3], [1, 4]][..])
        );
        let e = link(&mut c, 0, None, &from, &"9".parse().expect("end")).expect_err("no bus ch 9");
        assert_eq!(
            e.message,
            "'Zoom Mic' has Bus channels 1 to 4; there is no channel 9."
        );
        let bus = |s: &str| s.parse::<End>().expect("end");
        // The Bus channel is checked first, as before the shared edits.
        let e = link(&mut c, 0, None, &"nope:1".parse().expect("end"), &bus("9"))
            .expect_err("bus range first");
        assert_eq!(e.code, "E_USAGE");
        let e = link(&mut c, 0, None, &bus("1"), &bus("9")).expect_err("bus range first");
        assert_eq!(
            e.message,
            "'Zoom Mic' has Bus channels 1 to 4; there is no channel 9."
        );
        let e = link(&mut c, 0, None, &bus("1"), &bus("2")).expect_err("bus to bus");
        assert_eq!(e.code, "E_USAGE");
        let e = unlink(&mut c, 0, None, &from, &bus("1")).expect_err("gone");
        assert_eq!(
            (e.code.as_str(), e.message.as_str()),
            ("E_NOT_FOUND", "There is no link 1 → 1.")
        );
        let e = link(&mut c, 0, None, &bus("1"), &"hq:1".parse().expect("end")).expect_err("no hq");
        assert_eq!(e.message, "'Zoom Mic' has no Listen output 'hq'.");
        assert_eq!(e.hint.as_deref(), Some("Did you mean 'hp'?"));
        assert_eq!("mic:0".parse::<End>().expect_err("ch 0").code, "E_USAGE");

        // An Input on the default mapping: the mapping in use becomes explicit.
        let mut c = cfg();
        c.junction[0].input[0].links = None;
        let mut view = junc_ipc::view::junction(&c.junction[0], &[], None);
        view.inputs[0].links = vec![[1, 1], [1, 2]];
        link(&mut c, 0, Some(&view), &from, &"3".parse().expect("end")).expect("link");
        assert_eq!(
            c.junction[0].input[0].links.as_deref(),
            Some(&[[1, 1], [1, 2], [1, 3]][..])
        );
        valid(&c);
    }
}
