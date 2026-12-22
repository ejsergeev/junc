// SPDX-License-Identifier: GPL-3.0-or-later

//! The Slint side: the generated window and assigning [`theme::Tokens`]
//! to its `Tokens` global in one pass (architecture §7.7 step 4).

use crate::layout::{Layout, Point, Rect, channel_centre, row_centre};
use crate::main_view::{self, Card, CardState, End, Icon, Main};
use crate::meter_service::Slot;
use crate::picker::{Entry, Group, Offer, Pick};
use crate::state::Row;
use crate::theme::{self, Color};
use slint::{ModelRc, SharedString, VecModel};

/// The code Slint generates from `ui/app.slint`; the workspace lints do
/// not apply to it.
#[expect(
    clippy::allow_attributes,
    reason = "which lints generated code trips depends on the UI, so expect would break"
)]
#[allow(
    unsafe_code,
    unused_qualifications,
    missing_debug_implementations,
    clippy::all,
    clippy::unwrap_used,
    clippy::todo,
    clippy::dbg_macro,
    reason = "generated code"
)]
mod generated {
    slint::include_modules!();
}
pub use generated::*;

fn color(c: Color) -> slint::Color {
    slint::Color::from_argb_u8(c.a, c.r, c.g, c.b)
}

/// Retints the window: every token, in one pass; bindings re-render in
/// place.
pub fn apply(window: &AppWindow, t: &theme::Tokens) {
    apply_to(&window.global::<Tokens>(), t);
}

/// [`apply`] for any window's `Tokens` global (the app, the gallery).
pub fn apply_to(g: &Tokens<'_>, t: &theme::Tokens) {
    g.set_dark(t.dark);
    g.set_surface_desktop(color(t.surface_desktop));
    g.set_surface_window(color(t.surface_window));
    g.set_surface_sidebar(color(t.surface_sidebar));
    g.set_surface_card(color(t.surface_card));
    g.set_surface_card_header(color(t.surface_card_header));
    g.set_text_default(color(t.text_default));
    g.set_text_strong(color(t.text_strong));
    g.set_text_subtle(color(t.text_subtle));
    g.set_mark_dim(color(t.mark_dim));
    g.set_line_divider(color(t.line_divider));
    g.set_accent(color(t.accent));
    g.set_selection(color(t.selection));
    g.set_meter_safe(color(t.meter_safe));
    g.set_meter_hot(color(t.meter_hot));
    g.set_meter_clip(color(t.meter_clip));
    g.set_status_urgent(color(t.status_urgent));
    g.set_status_ok(color(t.status_ok));
    g.set_status_warn(color(t.status_warn));
    g.set_control_normal_fill(color(t.control_normal_fill));
    g.set_control_normal_border(color(t.control_normal_border));
    g.set_control_hover_fill(color(t.control_hover_fill));
    g.set_control_hover_border(color(t.control_hover_border));
    g.set_control_focus_fill(color(t.control_focus_fill));
    g.set_control_focus_border(color(t.control_focus_border));
    g.set_control_selected_fill(color(t.control_selected_fill));
    g.set_control_pressed_fill(color(t.control_pressed_fill));
    g.set_text_selection_fill(color(t.text_selection_fill));
    g.set_track(color(t.track));
    g.set_halo(color(t.halo));
    g.set_font_family(t.font_family.as_str().into());
    // Slint lengths are f32; theme values are small (1.0, 12.0).
    #[expect(
        clippy::cast_possible_truncation,
        reason = "theme scale and font size are small"
    )]
    {
        g.set_scale(t.scale as f32);
        g.set_font_base(t.font_size as f32);
    }
}

thread_local! {
    static LANGUAGE: std::cell::RefCell<String> = std::cell::RefCell::new("en".to_owned());
    /// The language asked for, which may have no catalog of its own yet
    /// (its messages show in English).
    static ASKED: std::cell::RefCell<String> = std::cell::RefCell::new("en".to_owned());
}

/// The language the UI was last asked to show (a junc-l10n code).
pub fn language() -> String {
    ASKED.with(|l| l.borrow().clone())
}

/// Shows the UI in `code` (a junc-l10n language code): Slint switches every
/// `@tr` in place; lists joined here follow. Unknown codes show English.
///
/// Call it after creating the first window, always: before that Slint has
/// no translations to select, and at that moment it picks one from the
/// system locale by language alone, so `en_US` would get the `en_XA`
/// pseudo-locale. JUNC's language comes from Omarchy (junc-l10n) instead.
pub fn set_language(code: &str) {
    ASKED.with(|l| code.clone_into(&mut l.borrow_mut()));
    let lang = if slint::select_bundled_translation(code).is_ok() {
        code
    } else {
        let _ = slint::select_bundled_translation("en");
        "en"
    };
    LANGUAGE.with(|l| lang.clone_into(&mut l.borrow_mut()));
    prefer_han(code);
}

/// The Noto CJK family whose Han shapes `code` reads, if it has its own.
pub fn han_family(code: &str) -> Option<&'static str> {
    match code {
        "ja" => Some("Noto Sans CJK JP"),
        "ko" => Some("Noto Sans CJK KR"),
        "zh_CN" => Some("Noto Sans CJK SC"),
        "zh_TW" => Some("Noto Sans CJK TC"),
        _ => None,
    }
}

use slint::fontique_012::fontique::{FallbackKey as Fallback, FamilyId, Script};

/// A fallback key and its families, in order.
type Fallbacks = Vec<(Fallback, Vec<FamilyId>)>;

thread_local! {
    /// Han and common-script fallbacks as they were before the first
    /// language switch: what any other language keeps.
    static FALLBACKS: std::cell::RefCell<Option<Fallbacks>> =
        const { std::cell::RefCell::new(None) };
}

/// Draws Han characters (and CJK punctuation) in the shapes of the UI
/// language: Slint gives font fallback no language, so whatever CJK
/// family fontconfig lists first (often Japanese) would draw Chinese and
/// Korean too. The language's Noto CJK family, when installed, goes first;
/// other languages get the original order back.
fn prefer_han(code: &str) {
    let mut fonts = slint::fontique_012::shared_collection();
    let original = FALLBACKS.with(|f| {
        f.borrow_mut()
            .get_or_insert_with(|| {
                [*b"Hani", *b"Zyyy"]
                    .into_iter()
                    .map(|s| {
                        let key = Fallback::new(Script::from_bytes(s), None);
                        let families = fonts.fallback_families(key).collect();
                        (key, families)
                    })
                    .collect()
            })
            .clone()
    });
    let first = han_family(code).and_then(|name| fonts.family_id(name));
    for (key, families) in original {
        let mut order = families;
        if let Some(id) = first {
            order.retain(|f| *f != id);
            order.insert(0, id);
        }
        fonts.set_fallbacks(key, order.into_iter());
    }
}

/// The family Han characters fall back to first (tests).
pub fn han_fallback() -> Option<String> {
    let mut fonts = slint::fontique_012::shared_collection();
    // fontique caches the last key's answer without looking for changes
    // made through another clone: ask for another script first.
    let _ = fonts
        .fallback_families(Fallback::new(Script::from_bytes(*b"Latn"), None))
        .next();
    let key = Fallback::new(Script::from_bytes(*b"Hani"), None);
    let id = fonts.fallback_families(key).next()?;
    fonts.family(id).map(|f| f.name().to_owned())
}

/// How names are listed in the UI language: "a, b" or "a、b".
fn list(names: &[String]) -> String {
    let cjk = LANGUAGE.with(|l| {
        let l = l.borrow();
        l.starts_with("ja") || l.starts_with("zh")
    });
    names.join(if cjk { "、" } else { ", " })
}

/// The design's icon paths (24 × 24, outline), the same as `Icons` in
/// ui/components/icon.slint, for icons chosen here.
pub mod paths {
    pub const MUSIC: &str =
        "M9 18V5l12-2v13 M9 18a3 3 0 1 1-6 0a3 3 0 1 1 6 0z M21 16a3 3 0 1 1-6 0a3 3 0 1 1 6 0z";
    pub const PAD: &str = "M4 4h6v6H4z M14 4h6v6h-6z M4 14h6v6H4z M14 14h6v6h-6z";
    pub const MIC: &str =
        "M9 6a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0z M5 11a7 7 0 0 0 14 0 M12 18v3 M8 21h8";
    pub const TV: &str = "M3 5h18v12H3z M8 21h8 M12 17v4";
    pub const SPEAKER: &str = "M11 5L6 9H2v6h4l5 4z M15.5 8.5a5 5 0 0 1 0 7 M19 5a10 10 0 0 1 0 14";
    pub const PLUS: &str = "M12 5v14 M5 12h14";
    pub const GLOBE: &str = "M21 12a9 9 0 1 1-18 0a9 9 0 1 1 18 0z M3 12h18 M12 3c3 3.5 3 14.5 0 18 M12 3c-3 3.5-3 14.5 0 18";
    pub const CHAT: &str = "M4 5h16v11H9l-5 4z";
    pub const REC: &str =
        "M21 12a9 9 0 1 1-18 0a9 9 0 1 1 18 0z M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0z";
    pub const THRU: &str = "M3 12h16 M13 6l6 6-6 6";
    pub const PENCIL: &str = "M4 20h4L19 9l-4-4L4 16z M13.5 6.5l4 4";
    pub const TRASH: &str = "M4 7h16 M10 11v6 M14 11v6 M6 7l1 13h10l1-13 M9 7V4h6v3";
    pub const EYE: &str =
        "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0z";
    pub const DASH: &str = "M6 12h12";
    pub const GEAR: &str = "M19.08 9.84 L21.88 10.44 L21.88 13.56 L19.08 14.16 L18.53 15.47 L20.09 17.88 L17.88 20.09 L15.47 18.53 L14.16 19.08 L13.56 21.88 L10.44 21.88 L9.84 19.08 L8.53 18.53 L6.12 20.09 L3.91 17.88 L5.47 15.47 L4.92 14.16 L2.12 13.56 L2.12 10.44 L4.92 9.84 L5.47 8.53 L3.91 6.12 L6.12 3.91 L8.53 5.47 L9.84 4.92 L10.44 2.12 L13.56 2.12 L14.16 4.92 L15.47 5.47 L17.88 3.91 L20.09 6.12 L18.53 8.53z M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0z";
    pub const COPY: &str = "M8 8h12v12H8z M4 16V4h12";
    pub const TEMPLATE: &str = "M4 4h16v6H4z M4 14h7v6H4z M15 14h5v6h-5z";
    pub const CHECK: &str = "M5 12l5 5 9-11";
    pub const LOG: &str = "M5 3h14v18H5z M8 8h8 M8 12h8 M8 16h5";
    pub const IMP: &str = "M12 3v12 M7 10l5 5 5-5 M4 21h16";
    pub const COMBINE: &str = "M4 6h6l4 6h6 M4 18h6l4-6";
    pub const TRACKS: &str = "M4 8h16 M4 16h16 M8 5v6 M15 13v6";
    pub const WAVE: &str = "M3 12h4l3-7 4 14 3-7h4";
    pub const HEAD: &str = "M4 15v-3a8 8 0 0 1 16 0v3 M4 14h4v7H4z M16 14h4v7h-4z";
    pub const FOLDER: &str =
        "M3 6a1 1 0 0 1 1-1h5l2 2h9a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1z";
}

/// The icon path of a card, sidebar or picker icon.
pub fn glyph(icon: Icon) -> &'static str {
    match icon {
        Icon::Music => paths::MUSIC,
        Icon::Browser => paths::GLOBE,
        Icon::Chat => paths::CHAT,
        Icon::Recorder => paths::REC,
        Icon::App => paths::PAD,
        Icon::Mic => paths::MIC,
        Icon::Headset => paths::HEAD,
        Icon::Monitor | Icon::Screen => paths::TV,
        Icon::Junction => paths::COMBINE,
        Icon::Cable => paths::THRU,
        Icon::Speaker => paths::SPEAKER,
        Icon::Folder => paths::FOLDER,
    }
}

/// An Input card's channel rows for its Options panel (no meters).
pub fn option_channels(card: &Card) -> Vec<ChannelItem> {
    card.channels
        .iter()
        .map(|c| ChannelItem {
            number: i32::from(c.number),
            position: c.position.into(),
            meter: -1,
            source: 0,
        })
        .collect()
}

/// The onboarding check rows.
pub fn checks(rows: &[crate::checks::Row]) -> Vec<CheckItem> {
    rows.iter()
        .map(|r| CheckItem {
            id: r.id.as_str().into(),
            state: r.state.into(),
            fix: r.fix.as_str().into(),
        })
        .collect()
}

/// The picker rows `shown` (indexes into `entries`) in the UI language:
/// each group's caption on its first row, monitors as "Monitor of …";
/// `browsing` ("Select application…"), one caption over the apps.
pub fn picker(
    words: &Words<'_>,
    entries: &[Entry],
    shown: &[usize],
    browsing: bool,
) -> Vec<PickerItem> {
    let mut last = None;
    shown
        .iter()
        .filter_map(|&i| entries.get(i))
        .map(|e| {
            let group = if browsing {
                if last.is_none() {
                    last = Some(e.group);
                    words.invoke_installed_apps()
                } else {
                    SharedString::new()
                }
            } else if last == Some(e.group) {
                SharedString::new()
            } else {
                last = Some(e.group);
                match e.group {
                    Group::Browse => SharedString::new(),
                    Group::Apps => words.invoke_running_apps(),
                    Group::Hardware => words.invoke_hardware_inputs(),
                    Group::System => words.invoke_system_audio(),
                    Group::Junctions => words.invoke_junctions(),
                    Group::Installed => words.invoke_installed_apps(),
                    Group::Outputs => words.invoke_output_devices(),
                }
            };
            let text = if e.pick == Pick::Browse {
                words.invoke_select_application()
            } else if e.group == Group::System {
                words.invoke_monitor_of(e.label.as_str().into())
            } else if e.group == Group::Outputs && e.label.is_empty() {
                words.invoke_default_output()
            } else {
                e.label.as_str().into()
            };
            let (detail, note, warn, alt, back) = match &e.offer {
                Offer::ProAudio { now, all, .. } => (
                    match all {
                        Some(all) => words.invoke_of_channels(
                            i32::try_from(*now).unwrap_or(0),
                            i32::try_from(*all).unwrap_or(0),
                        ),
                        None => words.invoke_more_in_pro_audio(),
                    },
                    words.invoke_pro_audio_note(),
                    false,
                    words.invoke_use_all_channels(),
                    SharedString::new(),
                ),
                Offer::Bluetooth { .. } => (
                    words.invoke_bluetooth_playback(),
                    words.invoke_bluetooth_note(),
                    true,
                    words.invoke_add_anyway(),
                    words.invoke_choose_another_mic(),
                ),
                Offer::Feedback => (
                    words.invoke_records_from_here(),
                    words.invoke_feedback_note(),
                    true,
                    words.invoke_add_anyway(),
                    words.invoke_choose_another_input(),
                ),
                Offer::None => (
                    if e.cable {
                        words.invoke_cable()
                    } else {
                        SharedString::new()
                    },
                    SharedString::new(),
                    false,
                    SharedString::new(),
                    SharedString::new(),
                ),
            };
            PickerItem {
                group,
                text,
                detail,
                added: e.added,
                icon: glyph(e.icon).into(),
                note,
                warn,
                alt,
                back,
                // Board 35: Enter adds the channels the profile has now.
                channels: match &e.offer {
                    Offer::ProAudio { now, .. } => i32::try_from(*now).unwrap_or(0),
                    _ => 0,
                },
            }
        })
        .collect()
}

/// The sidebar rows; row `i`'s meter is level `i`.
pub fn sidebar(rows: &[Row], selected: Option<&str>) -> Vec<JunctionItem> {
    rows.iter()
        .zip(0..)
        .map(|(r, i)| JunctionItem {
            id: r.id.as_str().into(),
            name: r.name.as_str().into(),
            enabled: r.enabled,
            status: r.status.as_str().into(),
            node: r.node.as_str().into(),
            cable: r.cable,
            icons: ModelRc::new(VecModel::from(
                r.icons
                    .iter()
                    .map(|i| SharedString::from(glyph(*i)))
                    .collect::<Vec<_>>(),
            )),
            inputs: list(&r.inputs).into(),
            offline: i32::try_from(r.offline).unwrap_or(i32::MAX),
            waiting: i32::try_from(r.waiting).unwrap_or(i32::MAX),
            draft: r.draft,
            default_role: r.default.as_str().into(),
            volume: i32::from(r.volume),
            selected: selected == Some(r.id.as_str()),
            meter: i,
        })
        .collect()
}

/// The Slint models of the canvas.
#[derive(Debug, Default)]
pub struct Canvas {
    pub cards: Vec<CardItem>,
    pub ports: Vec<PortItem>,
    pub links: Vec<LinkItem>,
}

fn px(v: f32) -> f32 {
    v
}

fn int(v: impl TryInto<i32>) -> i32 {
    v.try_into().unwrap_or(i32::MAX)
}

/// The canvas of `m` laid out as `l`, the link `hovered` drawn as such.
/// Channel meters take levels from `meter_base` on, in card order (Inputs,
/// Bus, Listen), as [`slots`] lists them.
pub fn canvas(m: &Main, l: &Layout, hovered: Option<usize>, meter_base: usize) -> Canvas {
    let mut out = Canvas::default();
    let mut meter = meter_base;
    let mut channels =
        |chs: &[main_view::Channel], sources: &dyn Fn(u8) -> u8| -> Vec<ChannelItem> {
            chs.iter()
                .map(|c| {
                    let item = ChannelItem {
                        number: i32::from(c.number),
                        position: c.position.into(),
                        meter: int(meter),
                        source: i32::from(sources(c.number)),
                    };
                    meter += 1;
                    item
                })
                .collect()
        };
    let none = |_: u8| 0u8;
    for (i, (c, r)) in m.inputs.iter().zip(&l.inputs).enumerate() {
        let items = channels(&c.channels, &none);
        let mut item = card(0, i, c, r, items.clone());
        if !c.groups.is_empty() {
            let linked = |ch: u8| m.links.iter().any(|k| k.from == End::Input { card: i, ch });
            item.rows = ModelRc::new(VecModel::from(group_rows(c, &items, &linked)));
            item.total = int(c.channels.len());
            item.linked = int(c.channels.iter().filter(|ch| linked(ch.number)).count());
            item.pro_audio = c.pro_audio;
        }
        out.cards.push(item);
    }
    for (i, (g, r)) in m.bus.iter().zip(&l.bus).enumerate() {
        out.cards.push(CardItem {
            column: 1,
            index: int(i),
            on: true,
            state: "ok".into(),
            first: i32::from(g.first),
            stereo: g.channels.len() == 2,
            x: px(r.x),
            y: px(r.y),
            w: px(r.w),
            h: px(r.h),
            channels: ModelRc::new(VecModel::from(channels(&g.channels, &none))),
            ..CardItem::default()
        });
    }
    for (i, (c, r)) in m.listens.iter().zip(&l.listens).enumerate() {
        // Stacked, a Listen row says which Bus channel feeds it.
        let source = |ch: u8| {
            m.links
                .iter()
                .find(|k| k.to == End::Listen { card: i, ch })
                .and_then(|k| match k.from {
                    End::BusOut { ch } => Some(ch),
                    _ => None,
                })
                .unwrap_or(0)
        };
        out.cards
            .push(card(2, i, c, r, channels(&c.channels, &source)));
    }

    let linked = |end: End| m.links.iter().any(|k| k.from == end || k.to == end);
    let mut port =
        |x: f32, y: f32, state: &str, column: i32, card: usize, ch: u8, side: i32, owner: &str| {
            out.ports.push(PortItem {
                x: px(x),
                y: px(y),
                state: state.into(),
                column,
                card: int(card),
                ch: i32::from(ch),
                side,
                owner: owner.into(),
                ..PortItem::default()
            });
        };
    for (i, (c, r)) in m.inputs.iter().zip(&l.inputs).enumerate() {
        // A closed group of channels (board 36) has one port, its first
        // channel's, linked when any of them is.
        let closed = |ch: u8| {
            c.groups
                .iter()
                .find(|g| !g.expanded && (g.first..=g.last).contains(&ch))
        };
        for ch in &c.channels {
            let mut members = match closed(ch.number) {
                Some(g) if g.first != ch.number => continue,
                Some(g) => g.first..=g.last,
                None => ch.number..=ch.number,
            };
            // Board 23: an app that is not running waits as a device
            // offline does, its ports hollow.
            let state = if c.state == CardState::Offline {
                "offline"
            } else if c.state == CardState::NotRunning {
                "waiting"
            } else if c.enabled && members.any(|n| linked(End::Input { card: i, ch: n })) {
                "linked"
            } else {
                "free"
            };
            port(
                r.x + r.w,
                r.y + channel_centre(c, ch.number),
                state,
                0,
                i,
                ch.number,
                1,
                &c.title,
            );
        }
    }
    for (g, r) in m.bus.iter().zip(&l.bus) {
        for (k, ch) in g.channels.iter().enumerate() {
            let y = r.y + row_centre(k);
            let state = |end| if linked(end) { "linked" } else { "free" };
            port(
                r.x,
                y,
                state(End::BusIn { ch: ch.number }),
                1,
                0,
                ch.number,
                0,
                "",
            );
            if l.bus_outs() {
                port(
                    r.x + r.w,
                    y,
                    state(End::BusOut { ch: ch.number }),
                    1,
                    0,
                    ch.number,
                    1,
                    "",
                );
            }
        }
    }
    if !l.stacked {
        for (i, (c, r)) in m.listens.iter().zip(&l.listens).enumerate() {
            for ch in &c.channels {
                let state = if c.state == CardState::Offline {
                    "offline"
                } else if linked(End::Listen {
                    card: i,
                    ch: ch.number,
                }) {
                    "linked"
                } else {
                    "free"
                };
                port(
                    r.x,
                    r.y + channel_centre(c, ch.number),
                    state,
                    2,
                    i,
                    ch.number,
                    0,
                    &c.title,
                );
            }
        }
    }

    // Board 6: the hovered link's two ports, enlarged.
    if let Some(link) = hovered.and_then(|i| m.links.get(i)) {
        for p in &mut out.ports {
            let end = port_end(p.column, p.card, p.ch, p.side);
            if end == Some(link.from) || end == Some(link.to) {
                p.state = "hot".into();
            }
        }
    }
    for (i, (link, curve)) in m.links.iter().zip(&l.curves).enumerate() {
        let Some(c) = curve else { continue };
        out.links
            .push(link_item(c.from, c.to, link.offline, hovered == Some(i)));
    }
    out
}

/// A link drawn from `from` to `to`, in a box spanning both.
pub fn link_item(from: Point, to: Point, offline: bool, hovered: bool) -> LinkItem {
    let (x, y) = (from.x.min(to.x), from.y.min(to.y) - 8.0);
    LinkItem {
        x: px(x),
        y: px(y),
        w: px((to.x - from.x).abs().max(1.0)),
        h: px((to.y - from.y).abs() + 16.0),
        x1: px(from.x - x),
        y1: px(from.y - y),
        x2: px(to.x - x),
        y2: px(to.y - y),
        offline,
        hovered,
    }
}

/// Where the arrow keys move the focus from card `i` (of `cards`, as the
/// canvas lists them): ↑ ↓ (`dy`) to the card above or below in its
/// column, ← → (`dx`) to the card of the next column whose middle is
/// nearest; `None` at an edge.
pub fn arrow_target(cards: &[CardItem], i: usize, dx: i32, dy: i32) -> Option<usize> {
    let here = cards.get(i)?;
    let mid = |c: &CardItem| c.y + c.h / 2.0;
    if dx == 0 {
        let column: Vec<usize> = (0..cards.len())
            .filter(|&k| cards[k].column == here.column)
            .collect();
        let at = column.iter().position(|&k| k == i)?;
        let next = if dy < 0 { at.checked_sub(1)? } else { at + 1 };
        return column.get(next).copied();
    }
    let mut column = here.column + dx;
    while (0..=2).contains(&column) {
        let best = (0..cards.len())
            .filter(|&k| cards[k].column == column)
            .min_by(|&a, &b| {
                (mid(&cards[a]) - mid(here))
                    .abs()
                    .total_cmp(&(mid(&cards[b]) - mid(here)).abs())
            });
        if best.is_some() {
            return best;
        }
        column += dx;
    }
    None
}

/// The end a port of the canvas stands for.
pub fn port_end(column: i32, card: i32, ch: i32, side: i32) -> Option<End> {
    let card = usize::try_from(card).ok()?;
    let ch = u8::try_from(ch).ok()?;
    Some(match (column, side) {
        (0, _) => End::Input { card, ch },
        (1, 0) => End::BusIn { ch },
        (1, _) => End::BusOut { ch },
        _ => End::Listen { card, ch },
    })
}

/// A grouped card's rows (board 36): each group's row, then its channels
/// while it is open.
fn group_rows(c: &Card, items: &[ChannelItem], linked: &dyn Fn(u8) -> bool) -> Vec<CardRow> {
    let mut out = Vec::new();
    for g in &c.groups {
        let members: Vec<&ChannelItem> = items
            .iter()
            .filter(|ch| (i32::from(g.first)..=i32::from(g.last)).contains(&ch.number))
            .collect();
        out.push(CardRow {
            group: true,
            first: i32::from(g.first),
            last: i32::from(g.last),
            expanded: g.expanded,
            linked: int((g.first..=g.last).filter(|&n| linked(n)).count()),
            meters: ModelRc::new(VecModel::from(
                members.iter().map(|ch| ch.meter).collect::<Vec<_>>(),
            )),
            ..CardRow::default()
        });
        if g.expanded {
            out.extend(members.iter().map(|ch| CardRow {
                group: false,
                first: ch.number,
                meter: ch.meter,
                ..CardRow::default()
            }));
        }
    }
    out
}

fn card(column: i32, i: usize, c: &Card, r: &Rect, channels: Vec<ChannelItem>) -> CardItem {
    CardItem {
        column,
        index: int(i),
        id: c.id.as_str().into(),
        title: c.title.as_str().into(),
        icon: glyph(c.icon).into(),
        on: c.enabled,
        state: c.state.as_str().into(),
        exclusive: c.exclusive,
        feedback: c.feedback,
        volume: i32::from(c.volume),
        x: px(r.x),
        y: px(r.y),
        w: px(r.w),
        h: px(r.h),
        channels: ModelRc::new(VecModel::from(channels)),
        ..CardItem::default()
    }
}

/// The meters in the order [`sidebar`] and [`canvas`] number them: one per
/// sidebar row (its loudest channel), then one per channel row.
pub fn slots(rows: &[Row], m: Option<&Main>) -> Vec<Slot> {
    let mut out: Vec<Slot> = rows
        .iter()
        .map(|r| Slot {
            node: r.node.clone(),
            channel: None,
        })
        .collect();
    if let Some(m) = m {
        let channels = m
            .inputs
            .iter()
            .flat_map(|c| &c.channels)
            .chain(m.bus.iter().flat_map(|g| &g.channels))
            .chain(m.listens.iter().flat_map(|c| &c.channels));
        for ch in channels {
            // Bus channels sit on the Junction's own node, numbered from 1.
            out.push(Slot {
                node: ch.meter_node.clone(),
                channel: Some(usize::from(ch.number) - 1),
            });
        }
    }
    out
}

/// A setup to import (board 24): checked when something is connected to
/// it or it is one app into another, which starts as a Cable.
pub fn import_item(i: &junc_core::import::Importable) -> ImportItem {
    let name = |m: &junc_core::model::Match| {
        m.app
            .clone()
            .or_else(|| m.binary.as_deref().map(main_view::app_word))
            .unwrap_or_default()
    };
    let connected = i.inputs.len() + i.recorded_by.len();
    ImportItem {
        id: i.id.as_str().into(),
        name: i.name.as_str().into(),
        kind: i.kind.as_str().into(),
        origin: i.origin.as_str().into(),
        from: i
            .cable
            .as_ref()
            .map(|c| name(&c.from))
            .unwrap_or_default()
            .into(),
        to: i
            .cable
            .as_ref()
            .map(|c| name(&c.to))
            .unwrap_or_default()
            .into(),
        connected: i32::try_from(connected).unwrap_or(i32::MAX),
        cable_ok: i.cable.is_some(),
        checked: connected > 0 || i.cable.is_some(),
        as_cable: i.cable.is_some() && i.suggested == "cable",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_keys_go_through_the_cards_and_columns() {
        let card = |column: i32, y: f32, h: f32| CardItem {
            column,
            y,
            h,
            ..CardItem::default()
        };
        // Inputs at 0, 150, 300; Bus at 0, 130; Listen at 0.
        let cards = [
            card(0, 0.0, 130.0),
            card(0, 150.0, 130.0),
            card(0, 300.0, 130.0),
            card(1, 0.0, 110.0),
            card(1, 130.0, 110.0),
            card(2, 0.0, 130.0),
        ];
        assert_eq!(arrow_target(&cards, 0, 0, 1), Some(1));
        assert_eq!(arrow_target(&cards, 2, 0, 1), None, "the column's last");
        assert_eq!(arrow_target(&cards, 0, 0, -1), None);
        assert_eq!(arrow_target(&cards, 4, 0, -1), Some(3));
        assert_eq!(arrow_target(&cards, 2, 1, 0), Some(4), "nearest middle");
        assert_eq!(arrow_target(&cards, 4, 1, 0), Some(5));
        assert_eq!(arrow_target(&cards, 5, 1, 0), None);
        assert_eq!(arrow_target(&cards, 3, -1, 0), Some(0));
        // No Bus cards: → from Inputs goes on to Listen.
        let two = [card(0, 0.0, 130.0), card(2, 0.0, 130.0)];
        assert_eq!(arrow_target(&two, 0, 1, 0), Some(1));
        assert_eq!(arrow_target(&cards, 9, 1, 0), None);
    }
}
