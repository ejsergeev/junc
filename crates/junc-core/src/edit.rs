// SPDX-License-Identifier: GPL-3.0-or-later

//! Config edits shared by every front end (CLI, GUI and the GUI's mock
//! daemon): pure functions on [`Config`] and [`Junction`]. The caller reads
//! the config, applies one of these and sends the result back with the
//! revision it read (`GetConfig` → `Apply`), so the file keeps its comments
//! and a concurrent change is caught.
//!
//! Errors are typed and carry no text: each front end words them in its
//! own way (the CLI as localized messages with hints, the GUI as a refused
//! change). A function that fails leaves the config as it was.

use crate::config::slugify;
use crate::import::Importable;
use crate::model::{
    Cable, Config, DefaultRole, Input, Junction, Kind, Listen, MAX_BUS_CHANNELS, Match,
};

/// Why an edit was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// The Junction has no Input with this id.
    NoInput(String),
    /// The Junction has no Listen output with this id.
    NoListen(String),
    /// An Input with this id exists already.
    InputExists(String),
    /// A Listen output with this id exists already.
    ListenExists(String),
    /// There is no Bus channel `ch`: the Bus has channels 1 to `channels`.
    NoBusChannel { ch: u8, channels: u8 },
    /// Removing these channels would leave the Bus with none.
    LastBusChannel,
    /// The Bus would have more than [`MAX_BUS_CHANNELS`] channels.
    BusFull { channels: u16 },
    /// A link goes from an Input to the Bus or from the Bus to a Listen
    /// output; this one does neither.
    LinkDirection,
    /// There is no such link to remove.
    NoLink([u8; 2]),
    /// The edit is for a Cable and this Junction is not one.
    NotACable,
    /// The edit is for a Junction and this one is a Cable.
    IsACable,
    /// The setup to import is not one app into another, so it cannot be a
    /// Cable.
    NotOneAppIntoAnother,
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoInput(id) => write!(f, "no Input '{id}'"),
            Self::NoListen(id) => write!(f, "no Listen output '{id}'"),
            Self::InputExists(id) => write!(f, "Input '{id}' exists already"),
            Self::ListenExists(id) => write!(f, "Listen output '{id}' exists already"),
            Self::NoBusChannel { ch, channels } => {
                write!(f, "no Bus channel {ch} (the Bus has 1 to {channels})")
            }
            Self::LastBusChannel => f.write_str("a Bus keeps at least one channel"),
            Self::BusFull { channels } => {
                write!(f, "{channels} Bus channels is more than {MAX_BUS_CHANNELS}")
            }
            Self::LinkDirection => f.write_str(
                "a link goes from an Input to the Bus or from the Bus to a Listen output",
            ),
            Self::NoLink([a, b]) => write!(f, "no link {a} → {b}"),
            Self::NotACable => f.write_str("not a Cable"),
            Self::IsACable => f.write_str("a Cable"),
            Self::NotOneAppIntoAnother => f.write_str("not one app into another"),
        }
    }
}

impl std::error::Error for EditError {}

/// The result of an edit.
pub type Result<T> = std::result::Result<T, EditError>;

/// An Input or a Listen output of a Junction, by id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Input(String),
    Listen(String),
}

/// A link the user routes, as its `junc.ref` names it: an Input channel
/// into a Bus channel (`in/<input>/<from>-><to>`) or a Bus channel to a
/// Listen output's (`listen/<listen>/<from>-><to>`). JUNC's internal
/// wiring (`gain/…`, `listen/<id>/bus/<ch>`, `jack/…`) is not one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRef {
    pub part: Part,
    /// `[from, to]`, 1-based.
    pub pair: [u8; 2],
}

impl std::fmt::Display for LinkRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [from, to] = self.pair;
        match &self.part {
            Part::Input(id) => write!(f, "in/{id}/{from}->{to}"),
            Part::Listen(id) => write!(f, "listen/{id}/{from}->{to}"),
        }
    }
}

impl std::str::FromStr for LinkRef {
    type Err = ();

    fn from_str(s: &str) -> std::result::Result<Self, ()> {
        let (kind, rest) = s.split_once('/').ok_or(())?;
        let (id, pair) = rest.split_once('/').ok_or(())?;
        let (from, to) = pair.split_once("->").ok_or(())?;
        let pair = [from.parse().map_err(drop)?, to.parse().map_err(drop)?];
        let part = match kind {
            "in" => Part::Input(id.to_owned()),
            "listen" => Part::Listen(id.to_owned()),
            _ => return Err(()),
        };
        Ok(Self { part, pair })
    }
}

/// The fields Inputs and Listen outputs share, borrowed from one of them.
struct Routed<'a> {
    enabled: &'a mut bool,
    volume: &'a mut u16,
    links: &'a mut Option<Vec<[u8; 2]>>,
    suppressed: &'a mut Vec<[u8; 2]>,
}

fn routed<'a>(j: &'a mut Junction, part: &Part) -> Result<Routed<'a>> {
    match part {
        Part::Input(id) => {
            let i = input_mut(j, id)?;
            Ok(Routed {
                enabled: &mut i.enabled,
                volume: &mut i.volume,
                links: &mut i.links,
                suppressed: &mut i.suppressed,
            })
        }
        Part::Listen(id) => {
            let l = j
                .listen
                .iter_mut()
                .find(|l| &l.id == id)
                .ok_or_else(|| EditError::NoListen(id.clone()))?;
            Ok(Routed {
                enabled: &mut l.enabled,
                volume: &mut l.volume,
                links: &mut l.links,
                suppressed: &mut l.suppressed,
            })
        }
    }
}

fn input_mut<'a>(j: &'a mut Junction, id: &str) -> Result<&'a mut Input> {
    j.input
        .iter_mut()
        .find(|i| i.id == id)
        .ok_or_else(|| EditError::NoInput(id.to_owned()))
}

/// An id made from `text` that is not in `taken`: [`slugify`], at most 63
/// characters, then `-2`, `-3`, … as needed.
pub fn unique_id<'a>(text: &str, taken: impl IntoIterator<Item = &'a str> + Clone) -> String {
    let mut base = slugify(text);
    // The slug is ASCII, so any byte index is a character boundary. 56
    // leaves room for a `-NNNNNN` suffix within the 63 an id may have.
    base.truncate(56);
    free_id(base.trim_end_matches('-').to_owned(), taken)
}

/// `base`, or `base-2`, `base-3`, … whichever is not taken.
#[expect(
    clippy::needless_pass_by_value,
    reason = "a cheap iterator over borrowed ids, cloned per candidate"
)]
fn free_id<'a>(base: String, taken: impl IntoIterator<Item = &'a str> + Clone) -> String {
    let free = |id: &str| taken.clone().into_iter().all(|t| t != id);
    if free(&base) {
        return base;
    }
    (2u32..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| free(id))
        .unwrap_or(base)
}

fn junction_ids(config: &Config) -> impl Iterator<Item = &str> + Clone {
    config.junction.iter().map(|j| j.id.as_str())
}

/// Adds a Cable named `name` from app `from` (its Input's id made from
/// `from_label`) to app `to`, after the others; returns its id.
pub fn add_cable(
    config: &mut Config,
    name: &str,
    from: Match,
    from_label: &str,
    to: Match,
) -> String {
    let id = unique_id(name, junction_ids(config));
    let mut j = Junction::new(id.clone(), name.to_owned());
    j.kind = Kind::Cable;
    j.input.push(Input::new(unique_id(from_label, []), from));
    j.cable = Some(Cable { to });
    config.junction.push(j);
    id
}

/// Adds an empty Junction named `name` after the others (`CreateJunction`);
/// returns its id, made unique from the name.
pub fn add_named(config: &mut Config, name: &str) -> String {
    // The whole slug, not cut as [`unique_id`] cuts it: D-Bus
    // CreateJunction's ids (and its refusal of a name too long for one)
    // stay as they were.
    let id = free_id(slugify(name), junction_ids(config));
    config
        .junction
        .push(Junction::new(id.clone(), name.to_owned()));
    id
}

/// Makes Junction `index` the system default `role`, or no default
/// (`SetDefault`). The Junction that had the role lets it go: there is one
/// default input and one default output.
pub fn set_default(config: &mut Config, index: usize, role: DefaultRole) {
    if role != DefaultRole::None {
        for j in config.junction.iter_mut().filter(|j| j.default == role) {
            j.default = DefaultRole::None;
        }
    }
    config.junction[index].default = role;
}

/// Puts a copy of Junction `index`, named `name`, right after it; returns
/// its id. The copy is no system default and records for no app: an app
/// records from one Junction, and the original keeps its apps.
pub fn duplicate(config: &mut Config, index: usize, name: &str) -> String {
    let mut copy = config.junction[index].clone();
    name.clone_into(&mut copy.name);
    copy.id = unique_id(name, junction_ids(config));
    copy.default = DefaultRole::None;
    copy.mic_for.clear();
    let id = copy.id.clone();
    config.junction.insert(index + 1, copy);
    id
}

/// Something [`add_junction`] left out of the new Junction because another
/// one has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    /// Junction `other` stays the default input or output.
    Default { other: usize, role: DefaultRole },
    /// `app` keeps recording from Junction `other`.
    Mic { app: Box<Match>, other: usize },
}

/// Adds Junction `j` (from a preset or a template) after the others, its
/// id made unique from its name. A default role or an app another Junction
/// already has stays with that Junction, so the config stays valid; what
/// was left out is returned for the user. Returns the new id.
pub fn add_junction(config: &mut Config, mut j: Junction) -> (String, Vec<Kept>) {
    j.id = unique_id(&j.name, junction_ids(config));
    let mut kept = Vec::new();
    if j.default != DefaultRole::None
        && let Some(other) = config.junction.iter().position(|o| o.default == j.default)
    {
        kept.push(Kept::Default {
            other,
            role: j.default,
        });
        j.default = DefaultRole::None;
    }
    j.mic_for.retain(|app| match config.mic_of(app) {
        Some(other) => {
            kept.push(Kept::Mic {
                app: Box::new(app.clone()),
                other,
            });
            false
        }
        None => true,
    });
    let id = j.id.clone();
    config.junction.push(j);
    (id, kept)
}

/// Adds a Junction or Cable made from an existing setup (F13) after the
/// others; returns its id. The setup's apps, devices and monitors become
/// Inputs and the outputs it plays to become Listen outputs; a Cable needs
/// one app into another.
pub fn import(config: &mut Config, item: &Importable, as_cable: bool) -> Result<String> {
    let id = unique_id(&item.name, junction_ids(config));
    let mut j = Junction::new(id.clone(), item.name.clone());
    if as_cable {
        let c = item.cable.as_ref().ok_or(EditError::NotOneAppIntoAnother)?;
        j.kind = Kind::Cable;
        let label = c
            .from
            .binary
            .as_deref()
            .or(c.from.app.as_deref())
            .unwrap_or("app");
        j.input
            .push(Input::new(unique_id(label, []), c.from.clone()));
        j.cable = Some(Cable { to: c.to.clone() });
    } else {
        j.bus.channels = item.channels.clamp(1, MAX_BUS_CHANNELS);
        for m in &item.inputs {
            let label = m
                .binary
                .as_deref()
                .or(m.app.as_deref())
                .or(m.device.as_deref())
                .or(m.monitor.as_deref())
                .unwrap_or("input");
            let iid = unique_id(label, j.input.iter().map(|i| i.id.as_str()));
            j.input.push(Input::new(iid, m.clone()));
        }
        for target in &item.listens {
            add_listen(&mut j, target, target, None)?;
        }
    }
    config.junction.push(j);
    Ok(id)
}

/// Adds an Input taking `matcher`; returns its id: `id` if given, else one
/// made from `label`. `name` is what to show for it (a device keeps the
/// name the user picked it by while unplugged).
pub fn add_input(
    j: &mut Junction,
    matcher: Match,
    label: &str,
    id: Option<&str>,
    name: Option<&str>,
) -> Result<String> {
    let id = match id {
        Some(id) if j.input.iter().any(|i| i.id == id) => {
            return Err(EditError::InputExists(id.to_owned()));
        }
        Some(id) => id.to_owned(),
        None => unique_id(label, j.input.iter().map(|i| i.id.as_str())),
    };
    let mut input = Input::new(id.clone(), matcher);
    input.name = name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    j.input.push(input);
    Ok(id)
}

/// Adds a Listen output to `target` (`default` or an output `node.name`);
/// returns its id: `id` if given, else one made from `label`.
pub fn add_listen(j: &mut Junction, target: &str, label: &str, id: Option<&str>) -> Result<String> {
    let id = match id {
        Some(id) if j.listen.iter().any(|l| l.id == id) => {
            return Err(EditError::ListenExists(id.to_owned()));
        }
        Some(id) => id.to_owned(),
        None => unique_id(label, j.listen.iter().map(|l| l.id.as_str())),
    };
    j.listen.push(Listen::new(id.clone(), target.to_owned()));
    Ok(id)
}

/// Removes an Input or a Listen output.
pub fn remove(j: &mut Junction, part: &Part) -> Result<()> {
    match part {
        Part::Input(id) => {
            let i = j.input.iter().position(|i| &i.id == id);
            j.input
                .remove(i.ok_or_else(|| EditError::NoInput(id.clone()))?);
        }
        Part::Listen(id) => {
            let i = j.listen.iter().position(|l| &l.id == id);
            j.listen
                .remove(i.ok_or_else(|| EditError::NoListen(id.clone()))?);
        }
    }
    Ok(())
}

/// Turns an Input or a Listen output on or off.
pub fn set_enabled(j: &mut Junction, part: &Part, on: bool) -> Result<()> {
    *routed(j, part)?.enabled = on;
    Ok(())
}

/// Sets the volume of an Input or a Listen output, in percent.
pub fn set_volume(j: &mut Junction, part: &Part, percent: u16) -> Result<()> {
    *routed(j, part)?.volume = percent;
    Ok(())
}

/// Sets whether an Input takes its app away from the default output (F11).
pub fn set_exclusive(j: &mut Junction, input: &str, on: bool) -> Result<()> {
    input_mut(j, input)?.exclusive = on;
    Ok(())
}

/// Adds `count` channels to the Bus.
pub fn add_bus(j: &mut Junction, count: u16) -> Result<()> {
    let channels = u16::from(j.bus.channels).saturating_add(count);
    match u8::try_from(channels) {
        Ok(c) if c <= MAX_BUS_CHANNELS => {
            j.bus.channels = c;
            Ok(())
        }
        _ => Err(EditError::BusFull { channels }),
    }
}

/// Removes `count` Bus channels from `first` (1-based) on; links to later
/// channels move down so they keep pointing at the same audio.
pub fn remove_bus(j: &mut Junction, first: u8, count: u8) -> Result<()> {
    let channels = j.bus.channels;
    let last = u16::from(first) + u16::from(count.max(1)) - 1;
    // No channels named (an empty group) is no channel to remove, not an
    // edit that changes nothing.
    if first == 0 || count == 0 || last > u16::from(channels) {
        let ch = if first == 0 {
            0
        } else {
            u8::try_from(last).unwrap_or(u8::MAX)
        };
        return Err(EditError::NoBusChannel { ch, channels });
    }
    if count >= channels {
        return Err(EditError::LastBusChannel);
    }
    for _ in 0..count {
        j.remove_bus_channel(first);
    }
    Ok(())
}

/// Checks that Bus channel `ch` exists.
fn bus_channel(j: &Junction, ch: u8) -> Result<()> {
    if ch == 0 || ch > j.bus.channels {
        return Err(EditError::NoBusChannel {
            ch,
            channels: j.bus.channels,
        });
    }
    Ok(())
}

/// Adds link `pair` (`[input ch, bus ch]` for an Input, `[bus ch, output
/// ch]` for a Listen output), given the pairs in use now: a part on the
/// default mapping gets those as its own list first. The pair is no longer
/// one another tool removed (F17). Returns false if it was there already.
pub fn link(j: &mut Junction, part: &Part, pair: [u8; 2], in_use: &[[u8; 2]]) -> Result<bool> {
    bus_channel(j, bus_side(part, pair))?;
    let r = routed(j, part)?;
    r.suppressed.retain(|p| *p != pair);
    let list = r.links.get_or_insert_with(|| in_use.to_vec());
    if list.contains(&pair) {
        return Ok(false);
    }
    list.push(pair);
    list.sort_unstable();
    Ok(true)
}

fn bus_side(part: &Part, pair: [u8; 2]) -> u8 {
    match part {
        Part::Input(_) => pair[1],
        Part::Listen(_) => pair[0],
    }
}

/// Removes the links in `pairs` that are there, given the pairs in use now
/// (as for [`link`]); returns how many it removed.
pub fn unlink(
    j: &mut Junction,
    part: &Part,
    pairs: &[[u8; 2]],
    in_use: &[[u8; 2]],
) -> Result<usize> {
    let r = routed(j, part)?;
    let list = r.links.get_or_insert_with(|| in_use.to_vec());
    let before = list.len();
    list.retain(|p| !pairs.contains(p));
    Ok(before - list.len())
}

/// Input channel `ch` feeds Bus channel `bus` alone, or nothing (`None`),
/// given the pairs in use now (Input Options).
pub fn feed(
    j: &mut Junction,
    input: &str,
    ch: u8,
    bus: Option<u8>,
    in_use: &[[u8; 2]],
) -> Result<()> {
    if let Some(b) = bus {
        bus_channel(j, b)?;
    }
    let i = input_mut(j, input)?;
    let mut links: Vec<[u8; 2]> = i
        .links
        .as_deref()
        .unwrap_or(in_use)
        .iter()
        .filter(|p| p[0] != ch)
        .copied()
        .collect();
    links.extend(bus.map(|b| [ch, b]));
    links.sort_unstable();
    i.links = Some(links);
    Ok(())
}

/// A Cable takes audio from another app: its one Input matches `app`.
pub fn set_cable_from(j: &mut Junction, app: Match) -> Result<()> {
    match (&j.cable, j.input.as_mut_slice()) {
        (Some(_), [input]) => {
            input.matcher = app;
            Ok(())
        }
        _ => Err(EditError::NotACable),
    }
}

/// A Cable delivers to another app.
pub fn set_cable_to(j: &mut Junction, app: Match) -> Result<()> {
    j.cable.as_mut().ok_or(EditError::NotACable)?.to = app;
    Ok(())
}

/// A Listen output goes to another target; its links go back to the
/// default mapping, since the new output may have other channels.
pub fn set_listen_target(j: &mut Junction, listen: &str, target: &str) -> Result<()> {
    let l = j
        .listen
        .iter_mut()
        .find(|l| l.id == listen)
        .ok_or_else(|| EditError::NoListen(listen.to_owned()))?;
    target.clone_into(&mut l.target);
    l.links = None;
    Ok(())
}

/// Makes Junction `index` the microphone of `app`, taking the app from the
/// Junction that had it (an app records from one Junction); returns that
/// Junction's index, if another had it. A Cable already delivers to its
/// own app and has no `mic_for`.
pub fn set_mic_for(config: &mut Config, index: usize, app: Match) -> Result<Option<usize>> {
    if config.junction[index].kind == Kind::Cable {
        return Err(EditError::IsACable);
    }
    Ok(config.set_mic_for(index, app))
}

/// The apps matching `which` record from their own microphone choice again;
/// returns how many there were.
pub fn remove_mic_for(j: &mut Junction, which: impl Fn(&Match) -> bool) -> usize {
    let before = j.mic_for.len();
    j.mic_for.retain(|m| !which(m));
    before - j.mic_for.len()
}

#[cfg(test)]
mod tests {
    #[test]
    fn link_references_read_back_as_written() {
        use super::{LinkRef, Part};
        for text in ["in/spotify/1->2", "listen/hp/12->1", "in/a-b-2/64->64"] {
            let r: LinkRef = text.parse().expect(text);
            assert_eq!(r.to_string(), text);
        }
        let r: LinkRef = "in/mic/1->2".parse().expect("parse");
        assert_eq!(
            r,
            LinkRef {
                part: Part::Input("mic".into()),
                pair: [1, 2]
            }
        );
        for internal in [
            "gain/mic/1",
            "listen/hp/bus/1",
            "jack/1",
            "out/x/1->2",
            "in/mic/1-2",
            "in/mic/a->2",
            "in/mic/1->300",
        ] {
            assert!(internal.parse::<LinkRef>().is_err(), "{internal}");
        }
    }

    use super::*;
    use crate::config;

    const CONFIG: &str = r#"schema = 1
[[junction]]
id = "zoom"
name = "Zoom"
bus = { channels = 4 }
default = "output"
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
links = [[1, 1], [4, 2]]
[[junction]]
id = "ff"
name = "Firefox → OBS"
kind = "cable"
[[junction.input]]
id = "firefox"
match = { binary = "firefox" }
[junction.cable]
to = { binary = "obs" }
"#;

    fn cfg() -> Config {
        config::load(CONFIG, "junctions.toml")
            .expect("config")
            .config
    }

    /// The config still loads: every edit keeps it valid.
    fn valid(c: &Config) {
        let text = config::to_toml(c);
        if let Err(d) = config::load(&text, "out.toml") {
            panic!("{d:?}\n{text}");
        }
    }

    fn app(b: &str) -> Match {
        Match {
            binary: Some(b.into()),
            ..Match::default()
        }
    }

    fn zoom(c: &mut Config) -> &mut Junction {
        &mut c.junction[0]
    }

    /// D-Bus CreateJunction keeps the whole slug of the name, as it always
    /// did (the config refuses one too long for an id).
    #[test]
    fn a_junction_created_by_name_keeps_its_whole_slug() {
        let mut c = Config::default();
        let long = "a".repeat(60);
        assert_eq!(add_named(&mut c, &long), long);
        assert_eq!(add_named(&mut c, &long), format!("{long}-2"));
    }

    #[test]
    fn ids_are_unique_slugs_of_at_most_63_characters() {
        assert_eq!(unique_id("Zoom Mic", ["zoom-mic"]), "zoom-mic-2");
        assert_eq!(
            unique_id("Zoom Mic", ["zoom-mic", "zoom-mic-2"]),
            "zoom-mic-3"
        );
        assert_eq!(
            unique_id("alsa_input.usb-Blue_Yeti", []),
            "alsa-input-usb-blue-yeti"
        );
        assert!(unique_id(&"x".repeat(100), []).len() <= 63);
        // A text with no ASCII letter or digit still makes an id.
        assert_eq!(unique_id("音楽", []), "junction");
        // Cutting at 56 never leaves a trailing dash.
        let id = unique_id(&format!("{}-b", "a".repeat(55)), []);
        assert!(!id.ends_with('-'), "{id}");
    }

    #[test]
    fn the_minimal_parts_are_the_ones_a_minimal_toml_gives() {
        let parsed: Input =
            toml::from_str("id = \"a\"\nmatch = { binary = \"x\" }").expect("input");
        assert_eq!(Input::new("a".into(), app("x")), parsed);
        let parsed: Listen = toml::from_str("id = \"l\"\ntarget = \"default\"").expect("listen");
        assert_eq!(Listen::new("l".into(), "default".into()), parsed);
        let parsed: Junction = toml::from_str("id = \"j\"\nname = \"J\"").expect("junction");
        assert_eq!(Junction::new("j".into(), "J".into()), parsed);
    }

    #[test]
    fn cables_and_duplicates_get_unique_ids_and_validate() {
        let mut c = cfg();
        assert_eq!(
            add_cable(
                &mut c,
                "Spotify to OBS",
                app("spotify"),
                "Spotify",
                app("obs")
            ),
            "spotify-to-obs"
        );
        let j = c.junction.last().expect("cable");
        assert_eq!((j.kind, j.input[0].id.as_str()), (Kind::Cable, "spotify"));
        c.junction[0].mic_for.push(app("zoom"));
        assert_eq!(duplicate(&mut c, 0, "Zoom copy"), "zoom-copy");
        assert_eq!(duplicate(&mut c, 0, "Zoom copy"), "zoom-copy-2");
        let ids: Vec<&str> = junction_ids(&c).collect();
        assert_eq!(&ids[..3], ["zoom", "zoom-copy-2", "zoom-copy"]);
        assert_eq!(
            c.junction[1].default,
            DefaultRole::None,
            "no second default"
        );
        assert!(
            c.junction[1].mic_for.is_empty(),
            "the original keeps its apps"
        );
        assert_eq!(c.junction[1].input, c.junction[0].input);
        valid(&c);
    }

    #[test]
    fn a_default_role_moves_to_the_junction_that_takes_it() {
        let mut c = cfg();
        assert_eq!(add_named(&mut c, "Zoom"), "zoom-2");
        set_default(&mut c, 2, DefaultRole::Output);
        let roles: Vec<DefaultRole> = c.junction.iter().map(|j| j.default).collect();
        assert_eq!(
            roles,
            [DefaultRole::None, DefaultRole::None, DefaultRole::Output]
        );
        valid(&c);
        set_default(&mut c, 0, DefaultRole::Input);
        assert_eq!(
            c.junction[2].default,
            DefaultRole::Output,
            "the other role stays"
        );
        set_default(&mut c, 0, DefaultRole::None);
        assert_eq!(c.junction[0].default, DefaultRole::None);
        assert_eq!(
            c.junction[2].default,
            DefaultRole::Output,
            "none takes nothing away"
        );
        valid(&c);
    }

    #[test]
    fn an_added_junction_leaves_taken_roles_and_apps_to_their_junction() {
        let mut c = cfg();
        c.junction[0].mic_for.push(app("discord"));
        let mut j = Junction::new("x".into(), "Zoom".into());
        j.default = DefaultRole::Output;
        j.mic_for = vec![app("discord"), app("obs-studio")];
        let (id, kept) = add_junction(&mut c, j.clone());
        assert_eq!(id, "zoom-2");
        assert_eq!(
            kept,
            [
                Kept::Default {
                    other: 0,
                    role: DefaultRole::Output
                },
                Kept::Mic {
                    app: Box::new(app("discord")),
                    other: 0
                },
            ]
        );
        let added = c.junction.last().expect("added");
        assert_eq!(added.default, DefaultRole::None);
        assert_eq!(added.mic_for, [app("obs-studio")]);
        valid(&c);
        // With nothing taken, everything stays.
        let mut c = Config::default();
        let (_, kept) = add_junction(&mut c, j);
        assert!(kept.is_empty());
        assert_eq!(c.junction[0].default, DefaultRole::Output);
    }

    #[test]
    fn inputs_and_listens_are_added_with_their_own_ids_and_removed() {
        let mut c = cfg();
        let j = zoom(&mut c);
        assert_eq!(
            add_input(j, app("firefox"), "Firefox", None, None).as_deref(),
            Ok("firefox")
        );
        // "music" is taken.
        assert_eq!(
            add_input(j, app("x"), "Music", None, None).as_deref(),
            Ok("music-2")
        );
        assert_eq!(
            add_input(j, app("x"), "x", Some("firefox"), None),
            Err(EditError::InputExists("firefox".into()))
        );
        let device = Match {
            device: Some("alsa_card.usb-Native_Instruments_Komplete_Audio_2".into()),
            ..Match::default()
        };
        add_input(
            j,
            device,
            "Komplete Audio 2",
            None,
            Some(" Komplete Audio 2 "),
        )
        .expect("device");
        assert_eq!(
            j.input.last().and_then(|i| i.name.as_deref()),
            Some("Komplete Audio 2")
        );
        assert_eq!(
            add_input(j, app("y"), "y", None, Some("  "))
                .map(|_| j.input.last().map(|i| i.name.clone())),
            Ok(Some(None))
        );
        assert_eq!(
            add_listen(j, "alsa_output.hdmi", "HDMI Output", None).as_deref(),
            Ok("hdmi-output")
        );
        assert_eq!(
            add_listen(j, "default", "default", None).as_deref(),
            Ok("default")
        );
        assert_eq!(
            add_listen(j, "default", "x", Some("hp")),
            Err(EditError::ListenExists("hp".into()))
        );
        let added = j.input.iter().find(|i| i.id == "firefox").expect("added");
        assert!(added.enabled && added.volume == 100 && added.links.is_none());
        valid(&c);
        let j = zoom(&mut c);
        remove(j, &Part::Input("firefox".into())).expect("input");
        remove(j, &Part::Listen("default".into())).expect("listen");
        assert_eq!(
            remove(j, &Part::Input("firefox".into())),
            Err(EditError::NoInput("firefox".into()))
        );
        assert_eq!(
            remove(j, &Part::Listen("nope".into())),
            Err(EditError::NoListen("nope".into()))
        );
        valid(&c);
    }

    #[test]
    fn toggles_volumes_and_exclusive_reach_the_right_part() {
        let mut c = cfg();
        let j = zoom(&mut c);
        set_enabled(j, &Part::Input("mic".into()), false).expect("off");
        set_volume(j, &Part::Listen("hp".into()), 80).expect("volume");
        set_exclusive(j, "music", true).expect("exclusive");
        assert!(!j.input[0].enabled && j.input[1].enabled);
        assert_eq!(j.listen[0].volume, 80);
        assert!(j.input[1].exclusive && !j.input[0].exclusive);
        assert_eq!(
            set_enabled(j, &Part::Input("gone".into()), true),
            Err(EditError::NoInput("gone".into()))
        );
        assert_eq!(
            set_exclusive(j, "gone", true),
            Err(EditError::NoInput("gone".into()))
        );
        valid(&c);
    }

    #[test]
    fn the_bus_grows_up_to_its_limit_and_keeps_one_channel() {
        let mut c = cfg();
        let j = zoom(&mut c);
        add_bus(j, 2).expect("pair");
        add_bus(j, 1).expect("one");
        assert_eq!(j.bus.channels, 7);
        j.bus.channels = MAX_BUS_CHANNELS - 1;
        assert_eq!(add_bus(j, 2), Err(EditError::BusFull { channels: 65 }));
        assert_eq!(add_bus(j, 256), Err(EditError::BusFull { channels: 319 }));
        assert_eq!(j.bus.channels, MAX_BUS_CHANNELS - 1, "unchanged");
        add_bus(j, 1).expect("to the limit");
        valid(&c);

        let mut c = cfg();
        let j = zoom(&mut c);
        j.input[0].links = Some(vec![[1, 1], [2, 2], [1, 3], [2, 4]]);
        remove_bus(j, 1, 2).expect("a pair");
        assert_eq!(j.bus.channels, 2);
        assert_eq!(
            j.input[0].links,
            Some(vec![[1, 1], [2, 2]]),
            "3–4 became 1–2"
        );
        assert_eq!(j.listen[0].links, Some(vec![[2, 2]]), "4 became 2; 1 went");
        assert_eq!(remove_bus(j, 1, 2), Err(EditError::LastBusChannel));
        assert_eq!(
            remove_bus(j, 3, 1),
            Err(EditError::NoBusChannel { ch: 3, channels: 2 })
        );
        assert_eq!(
            remove_bus(j, 2, 2),
            Err(EditError::NoBusChannel { ch: 3, channels: 2 })
        );
        assert_eq!(
            remove_bus(j, 0, 1),
            Err(EditError::NoBusChannel { ch: 0, channels: 2 })
        );
        assert!(remove_bus(j, 1, 0).is_err(), "no channels named");
        assert_eq!(j.bus.channels, 2, "unchanged");
        remove_bus(j, 2, 1).expect("one");
        assert_eq!(remove_bus(j, 1, 1), Err(EditError::LastBusChannel));
        valid(&c);
    }

    #[test]
    fn links_start_from_the_pairs_in_use_and_clear_suppressed_ones() {
        let mut c = cfg();
        let j = zoom(&mut c);
        let music = Part::Input("music".into());
        // An own list is edited as it is.
        assert_eq!(link(j, &music, [1, 1], &[]), Ok(true));
        assert_eq!(j.input[1].links, Some(vec![[1, 1], [1, 3], [2, 4]]));
        assert_eq!(link(j, &music, [1, 1], &[]), Ok(false), "already there");
        // On the default mapping, the pairs in use become the own list.
        let mic = Part::Input("mic".into());
        j.input[0].suppressed = vec![[2, 2]];
        assert_eq!(link(j, &mic, [2, 2], &[[1, 1]]), Ok(true));
        assert_eq!(j.input[0].links, Some(vec![[1, 1], [2, 2]]));
        assert!(j.input[0].suppressed.is_empty(), "not removed any more");
        // The Bus side is checked; for a Listen output it comes first.
        assert_eq!(
            link(j, &mic, [1, 5], &[]),
            Err(EditError::NoBusChannel { ch: 5, channels: 4 })
        );
        let hp = Part::Listen("hp".into());
        assert_eq!(
            link(j, &hp, [5, 1], &[]),
            Err(EditError::NoBusChannel { ch: 5, channels: 4 })
        );
        assert_eq!(link(j, &hp, [3, 1], &[]), Ok(true));
        assert_eq!(j.listen[0].links, Some(vec![[1, 1], [3, 1], [4, 2]]));
        valid(&c);

        let j = zoom(&mut c);
        assert_eq!(unlink(j, &music, &[[2, 4], [9, 9]], &[]), Ok(1));
        assert_eq!(j.input[1].links, Some(vec![[1, 1], [1, 3]]));
        assert_eq!(unlink(j, &music, &[[2, 4]], &[]), Ok(0));
        j.input[0].links = None;
        assert_eq!(unlink(j, &mic, &[[1, 1]], &[[1, 1], [2, 2]]), Ok(1));
        assert_eq!(j.input[0].links, Some(vec![[2, 2]]));
        assert_eq!(
            unlink(j, &Part::Listen("x".into()), &[], &[]),
            Err(EditError::NoListen("x".into()))
        );
        valid(&c);
    }

    #[test]
    fn a_feed_routes_one_input_channel_to_one_bus_channel_or_none() {
        let mut c = cfg();
        let j = zoom(&mut c);
        let in_use = [[1, 3], [2, 4]];
        feed(j, "music", 1, Some(1), &in_use).expect("1 → 1");
        assert_eq!(j.input[1].links, Some(vec![[1, 1], [2, 4]]));
        feed(j, "music", 2, None, &in_use).expect("2 → nothing");
        assert_eq!(j.input[1].links, Some(vec![[1, 1]]));
        assert_eq!(
            feed(j, "music", 1, Some(5), &in_use),
            Err(EditError::NoBusChannel { ch: 5, channels: 4 })
        );
        feed(j, "mic", 2, Some(1), &[[1, 1], [2, 2]]).expect("mic");
        assert_eq!(j.input[0].links, Some(vec![[1, 1], [2, 1]]));
        assert_eq!(
            feed(j, "gone", 1, None, &[]),
            Err(EditError::NoInput("gone".into()))
        );
        valid(&c);
    }

    #[test]
    fn a_cable_changes_its_apps_and_a_listen_its_target() {
        let mut c = cfg();
        set_cable_from(&mut c.junction[1], app("chromium")).expect("from");
        set_cable_to(&mut c.junction[1], app("discord")).expect("to");
        assert_eq!(c.junction[1].input[0].matcher, app("chromium"));
        assert_eq!(
            c.junction[1].cable.as_ref().map(|c| &c.to),
            Some(&app("discord"))
        );
        assert_eq!(
            set_cable_from(zoom(&mut c), app("x")),
            Err(EditError::NotACable)
        );
        assert_eq!(
            set_cable_to(zoom(&mut c), app("x")),
            Err(EditError::NotACable)
        );
        set_listen_target(zoom(&mut c), "hp", "alsa_output.hdmi").expect("target");
        assert_eq!(c.junction[0].listen[0].target, "alsa_output.hdmi");
        assert_eq!(
            c.junction[0].listen[0].links, None,
            "back to the default mapping"
        );
        assert_eq!(
            set_listen_target(zoom(&mut c), "x", "default"),
            Err(EditError::NoListen("x".into()))
        );
        valid(&c);
    }

    #[test]
    fn an_app_records_from_one_junction_and_never_from_a_cable() {
        let mut c = cfg();
        c.junction.push(Junction::new("obs".into(), "OBS".into()));
        assert_eq!(set_mic_for(&mut c, 0, app("discord")), Ok(None));
        assert_eq!(set_mic_for(&mut c, 2, app("discord")), Ok(Some(0)), "moved");
        assert!(c.junction[0].mic_for.is_empty());
        assert_eq!(
            set_mic_for(&mut c, 1, app("discord")),
            Err(EditError::IsACable)
        );
        valid(&c);
        assert_eq!(
            remove_mic_for(&mut c.junction[2], |m| m.binary.as_deref()
                == Some("discord")),
            1
        );
        assert_eq!(remove_mic_for(&mut c.junction[2], |_| true), 0);
        valid(&c);
    }

    #[test]
    fn imports_become_junctions_or_cables() {
        let item = |cable| Importable {
            id: "x".into(),
            kind: "null_sink".into(),
            origin: "config".into(),
            name: "Zoom".into(),
            channels: 99,
            inputs: vec![
                app("spotify"),
                Match {
                    device: Some("usb-mic".into()),
                    ..Match::default()
                },
            ],
            listens: vec!["default".into(), "default".into()],
            recorded_by: vec![],
            cable,
            suggested: "junction".into(),
        };
        let mut c = cfg();
        assert_eq!(import(&mut c, &item(None), false).as_deref(), Ok("zoom-2"));
        let j = c.junction.last().expect("junction");
        assert_eq!(j.bus.channels, MAX_BUS_CHANNELS, "clamped");
        let ids: Vec<&str> = j.input.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["spotify", "usb-mic"]);
        let ids: Vec<&str> = j.listen.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, ["default", "default-2"]);
        assert_eq!(
            import(&mut c, &item(None), true),
            Err(EditError::NotOneAppIntoAnother)
        );
        let cable = crate::import::CableProposal {
            from: app("firefox"),
            to: app("obs"),
        };
        assert_eq!(
            import(&mut c, &item(Some(cable)), true).as_deref(),
            Ok("zoom-3")
        );
        let j = c.junction.last().expect("cable");
        assert_eq!((j.kind, j.input[0].id.as_str()), (Kind::Cable, "firefox"));
        valid(&c);
    }
}
