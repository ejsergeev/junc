// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the routing canvas puts its cards, ports and links (architecture
//! §7.3), in logical pixels from the canvas origin (the top of the first
//! card). Computed here rather than with Slint bindings: link curves need
//! port positions from three columns, and the same function will mirror
//! the geometry for right-to-left languages later.
//!
//! Sizes follow the design: a 1 px border round each card, header 33 px,
//! channel rows 28 px with 4 px between them, 10 px body padding, a 29 px
//! footer (Inputs and Listen), 14 px between cards, 120 px link gutters
//! (72 at least). Listen is a ninth wider than Inputs and Bus (300 and
//! 270 on the design's 1080 px canvas). Below 780 px of canvas the Listen
//! column moves under the Bus (design Narrow), keeps a strip at the right
//! for the scroll bar, and shows where each channel comes from instead of
//! links.

use crate::main_view::{End, Main};

pub const BORDER: f32 = 1.0;
pub const HEADER: f32 = 33.0;
pub const ROW: f32 = 28.0;
pub const ROW_GAP: f32 = 4.0;
pub const PAD: f32 = 10.0;
pub const FOOTER: f32 = 29.0;
/// The icon tile beside an Input card's channels.
pub const TILE: f32 = 40.0;
pub const CARD_GAP: f32 = 14.0;
pub const GUTTER: f32 = 120.0;
pub const GUTTER_MIN: f32 = 72.0;
/// Narrowest card before the gutters shrink.
pub const CARD_MIN: f32 = 200.0;
/// Widest Inputs or Bus card (design Large screen: 500 at 2560×1440); past
/// it the gutters grow to `GUTTER_MAX`, then the columns stop growing and
/// the rest of the canvas stays empty (owner, 2026-12-01).
pub const CARD_MAX: f32 = 500.0;
/// Widest gutter (design Large screen: 300).
pub const GUTTER_MAX: f32 = 300.0;
/// Listen's width over the other columns' (design: 300 to 270).
pub const LISTEN_WIDER: f32 = 10.0 / 9.0;
/// Below this canvas width Listen stacks under the Bus.
pub const STACK_BELOW: f32 = 780.0;
/// What a stacked canvas keeps free at its right edge for the scroll bar
/// (design Narrow: 580 px of columns on a 600 px canvas).
pub const SCROLL_ROOM: f32 = 20.0;
/// Height of a column heading (title and count) inside the canvas, used
/// for the stacked Listen heading.
pub const HEADING: f32 = 56.0;
/// A link within this distance of the pointer is under it.
pub const HIT: f32 = 5.0;

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// A link from port to port.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Curve {
    pub from: Point,
    pub to: Point,
}

impl Curve {
    /// The point at `t` (0–1) of the cubic both of whose control points
    /// sit at half the horizontal span (Spec "Link").
    pub fn at(&self, t: f32) -> Point {
        let mid = f32::midpoint(self.from.x, self.to.x);
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        Point {
            x: a * self.from.x + b * mid + c * mid + d * self.to.x,
            y: a * self.from.y + b * self.from.y + c * self.to.y + d * self.to.y,
        }
    }

    /// Distance from `p` to the curve (as 32 straight pieces).
    pub fn distance(&self, p: Point) -> f32 {
        const PIECES: u16 = 32;
        let mut best = f32::INFINITY;
        let mut a = self.from;
        for i in 1..=PIECES {
            let b = self.at(f32::from(i) / f32::from(PIECES));
            best = best.min(segment_distance(p, a, b));
            a = b;
        }
        best
    }
}

fn segment_distance(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = dx * dx + dy * dy;
    let t = if len == 0.0 {
        0.0
    } else {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len).clamp(0.0, 1.0)
    };
    let (x, y) = (a.x + t * dx, a.y + t * dy);
    ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt()
}

/// The whole canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub stacked: bool,
    /// Left edge and width of the Inputs, Bus and Listen columns.
    pub columns: [(f32, f32); 3],
    pub inputs: Vec<Rect>,
    pub bus: Vec<Rect>,
    pub listens: Vec<Rect>,
    /// Top of the Listen heading when stacked.
    pub listen_heading: Option<f32>,
    /// The empty states of a column without cards (design board 11): as
    /// tall as the first Bus card, so the columns share their edges.
    pub empty_inputs: Option<Rect>,
    pub empty_listens: Option<Rect>,
    /// One per link of the model, in its order; `None` when it is not
    /// drawn (Listen links while stacked).
    pub curves: Vec<Option<Curve>>,
    pub height: f32,
}

/// Height of a card with `rows` channels.
pub fn card_height(rows: usize, footer: bool) -> f32 {
    // At most 64 channels: exact in f32.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a card has far fewer than 2^24 rows"
    )]
    let n = rows.max(1) as f32;
    2.0 * BORDER
        + HEADER
        + PAD
        + n * ROW
        + (n - 1.0) * ROW_GAP
        + PAD
        + if footer { FOOTER } else { 0.0 }
}

/// A grouped card (board 36): its info line, a group's row, an open
/// group's channel row.
pub const INFO: f32 = 20.0;
pub const GROUP_ROW: f32 = 24.0;
pub const CHANNEL_ROW: f32 = 20.0;

/// Height of Input card `c`: as [`height_of`], and never shorter than its
/// icon tile (a mono app has one row, lower than the tile).
pub fn input_height(c: &crate::main_view::Card) -> f32 {
    let h = height_of(c);
    if c.groups.is_empty() {
        h.max(card_height(1, true) - ROW + TILE)
    } else {
        h
    }
}

/// Height of Input or Listen card `c`: one row per channel, or its
/// groups of eight (board 36).
pub fn height_of(c: &crate::main_view::Card) -> f32 {
    if c.groups.is_empty() {
        return card_height(c.channels.len(), true);
    }
    let rows: f32 = c
        .groups
        .iter()
        .map(|g| {
            GROUP_ROW
                + if g.expanded {
                    group_rows(*g) * CHANNEL_ROW
                } else {
                    0.0
                }
        })
        .sum();
    2.0 * BORDER + HEADER + PAD + INFO + rows + PAD + FOOTER
}

fn group_rows(g: crate::main_view::ChannelGroup) -> f32 {
    f32::from(g.last - g.first + 1)
}

/// Centre of channel `ch` (1-based) of card `c` from its top: its row, or
/// its group's row while the group is closed.
pub fn channel_centre(c: &crate::main_view::Card, ch: u8) -> f32 {
    if c.groups.is_empty() {
        return row_centre(usize::from(ch).saturating_sub(1));
    }
    let mut y = BORDER + HEADER + PAD + INFO;
    for g in &c.groups {
        if (g.first..=g.last).contains(&ch) {
            return if g.expanded {
                y + GROUP_ROW + f32::from(ch - g.first) * CHANNEL_ROW + CHANNEL_ROW / 2.0
            } else {
                y + GROUP_ROW / 2.0
            };
        }
        y += GROUP_ROW
            + if g.expanded {
                group_rows(*g) * CHANNEL_ROW
            } else {
                0.0
            };
    }
    row_centre(usize::from(ch).saturating_sub(1))
}

/// Centre of row `i` (0-based) from the card's top.
pub fn row_centre(i: usize) -> f32 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a card has far fewer than 2^24 rows"
    )]
    let i = i as f32;
    BORDER + HEADER + PAD + ROW / 2.0 + i * (ROW + ROW_GAP)
}

fn stack(x: f32, w: f32, top: f32, heights: impl Iterator<Item = f32>) -> (Vec<Rect>, f32) {
    let mut y = top;
    let mut out = Vec::new();
    for h in heights {
        out.push(Rect { x, y, w, h });
        y += h + CARD_GAP;
    }
    let bottom = if out.is_empty() { top } else { y - CARD_GAP };
    (out, bottom)
}

/// Lays out `m` on a canvas `width` wide; without `listen` (Show Listen
/// off) the Listen column is left out and Inputs and Bus share the width.
pub fn layout(m: &Main, width: f32, listen: bool) -> Layout {
    let stacked = listen && width < STACK_BELOW;
    let three = listen && !stacked;
    let width = if stacked { width - SCROLL_ROOM } else { width };
    // Columns in units of an Inputs column: Listen counts a ninth more.
    let units = if three { 2.0 + LISTEN_WIDER } else { 2.0 };
    let gaps = if three { 2.0 } else { 1.0 };
    let gutter = ((width - units * CARD_MIN) / gaps).clamp(GUTTER_MIN, GUTTER);
    let w = ((width - gaps * gutter) / units).clamp(0.0, CARD_MAX);
    // Cards at their widest: the gutters take what is left, up to theirs.
    let gutter = if w < CARD_MAX {
        gutter
    } else {
        ((width - units * w) / gaps).clamp(gutter, GUTTER_MAX)
    };
    let x = |i: f32| i * (w + gutter);
    let columns = if three {
        [(x(0.0), w), (x(1.0), w), (x(2.0), w * LISTEN_WIDER)]
    } else {
        [(x(0.0), w), (x(1.0), w), (x(1.0), w)]
    };
    let (inputs, in_bottom) = stack(columns[0].0, w, 0.0, m.inputs.iter().map(input_height));
    let (bus, bus_bottom) = stack(
        columns[1].0,
        w,
        0.0,
        m.bus.iter().map(|g| card_height(g.channels.len(), false)),
    );
    let listen_top = if stacked {
        bus_bottom + CARD_GAP + HEADING
    } else {
        0.0
    };
    let (listens, listen_bottom) = stack(
        columns[2].0,
        columns[2].1,
        listen_top,
        m.listens.iter().filter(|_| listen).map(height_of),
    );
    let empty_h = bus.first().map_or_else(|| card_height(2, false), |r| r.h);
    let empty_inputs = inputs.is_empty().then_some(Rect {
        x: columns[0].0,
        y: 0.0,
        w,
        h: empty_h,
    });
    let empty_listens = (listen && listens.is_empty()).then_some(Rect {
        x: columns[2].0,
        y: listen_top,
        w: columns[2].1,
        h: empty_h,
    });
    let in_bottom = empty_inputs.map_or(in_bottom, |r| r.y + r.h);
    let listen_bottom = empty_listens.map_or(listen_bottom, |r| r.y + r.h);

    let row_of =
        |rects: &[Rect], cards: &[crate::main_view::Card], card: usize, ch: u8| -> Option<f32> {
            Some(rects.get(card)?.y + channel_centre(cards.get(card)?, ch))
        };
    let bus_row = |ch: u8| -> Option<(Rect, f32)> {
        m.bus.iter().zip(&bus).find_map(|(g, r)| {
            let i = g.channels.iter().position(|c| c.number == ch)?;
            Some((*r, r.y + row_centre(i)))
        })
    };
    let point = |end: End| -> Option<Point> {
        match end {
            End::Input { card, ch } => {
                let r = inputs.get(card)?;
                Some(Point {
                    x: r.x + r.w,
                    y: row_of(&inputs, &m.inputs, card, ch)?,
                })
            }
            End::BusIn { ch } => bus_row(ch).map(|(r, y)| Point { x: r.x, y }),
            End::BusOut { ch } => bus_row(ch).map(|(r, y)| Point { x: r.x + r.w, y }),
            End::Listen { card, ch } => {
                let r = listens.get(card)?;
                Some(Point {
                    x: r.x,
                    y: row_of(&listens, &m.listens, card, ch)?,
                })
            }
        }
    };
    let curves = m
        .links
        .iter()
        .map(|l| {
            if (stacked || !listen) && matches!(l.to, End::Listen { .. }) {
                return None;
            }
            Some(Curve {
                from: point(l.from)?,
                to: point(l.to)?,
            })
        })
        .collect();
    Layout {
        stacked,
        columns,
        inputs,
        bus,
        listens,
        listen_heading: stacked.then_some(bus_bottom + CARD_GAP),
        empty_inputs,
        empty_listens,
        curves,
        height: in_bottom.max(bus_bottom).max(listen_bottom),
    }
}

impl Layout {
    /// The Bus cards have ports on their right edge too: the Listen column
    /// stands beside them, with its cards or empty (design board 11).
    pub fn bus_outs(&self) -> bool {
        !self.stacked && (!self.listens.is_empty() || self.empty_listens.is_some())
    }

    /// The link under the pointer at `p`, if any: the nearest within
    /// [`HIT`].
    pub fn hit(&self, p: Point) -> Option<usize> {
        self.curves
            .iter()
            .enumerate()
            .filter_map(|(i, c)| Some((i, c.as_ref()?.distance(p))))
            .filter(|(_, d)| *d <= HIT)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::main_view::main;

    fn board() -> Main {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/golden/describe/full.json"
        ))
        .expect("golden");
        let v: serde_json::Value = serde_json::from_str(&text).expect("json");
        let d = serde_json::from_value(v["data"].clone()).expect("describe");
        main(&d, "virtual-mic-for-zoom").expect("junction")
    }

    #[test]
    fn cards_and_ports_sit_where_the_design_puts_them() {
        // Design board 1: a 1080 px canvas (1440 window − 300 sidebar − 2 ×
        // 30 padding): Inputs and Bus 270 px, Listen 300, 120 px gutters.
        let l = layout(&board(), 1080.0, true);
        assert!(!l.stacked);
        assert_eq!(l.columns[0], (0.0, 270.0));
        assert_eq!(l.columns[1], (390.0, 270.0));
        assert_eq!(l.columns[2], (780.0, 300.0));
        assert!(l.listens.iter().all(|r| (r.w - 300.0).abs() < 0.01));
        let spotify = l.inputs[0];
        assert!(
            (spotify.h - 144.0).abs() < 0.01,
            "two rows and a footer: {}",
            spotify.h
        );
        assert!((l.inputs[1].y - 158.0).abs() < 0.01, "14 px apart");
        assert!((row_centre(0) - 58.0).abs() < 0.01 && (row_centre(1) - 90.0).abs() < 0.01);
        let first = l.curves[0].expect("Spotify 1 → Ch 1");
        assert_eq!(first.from, Point { x: 270.0, y: 58.0 });
        assert_eq!(first.to, Point { x: 390.0, y: 58.0 });
        assert!((l.bus[1].h - 115.0).abs() < 0.01, "no footer");
        // Inputs: 144 + 14 + 144 + 14 + 124 (the mono mic, as tall as its
        // icon tile) is the tallest.
        assert!((l.inputs[2].h - 124.0).abs() < 0.01, "{}", l.inputs[2].h);
        assert!((l.height - 440.0).abs() < 0.01, "{}", l.height);
    }

    #[test]
    fn listen_stays_a_ninth_wider_on_narrower_canvases() {
        let l = layout(&board(), 900.0, true);
        assert!(!l.stacked);
        let (w, listen) = (l.columns[0].1, l.columns[2].1);
        assert!((listen - w * LISTEN_WIDER).abs() < 0.01, "{:?}", l.columns);
        assert!(w >= CARD_MIN - 0.01, "{w}");
        assert!(
            (l.columns[2].0 + listen - 900.0).abs() < 0.01,
            "fills the canvas"
        );
        let gutter = l.columns[1].0 - l.columns[0].1;
        assert!((GUTTER_MIN..=GUTTER).contains(&gutter), "{gutter}");
    }

    #[test]
    fn narrow_canvases_stack_listen_without_links() {
        // Design Narrow: a 600 px canvas, 230 px columns 120 apart and the
        // scroll bar's strip at the right.
        let l = layout(&board(), 600.0, true);
        assert!(l.stacked);
        assert_eq!(l.columns[0], (0.0, 230.0));
        assert_eq!(l.columns[1], (350.0, 230.0));
        assert_eq!(l.columns[1], l.columns[2], "Listen under the Bus");
        let heading = l.listen_heading.expect("heading");
        assert!(l.listens[0].y > heading);
        let m = board();
        for (link, c) in m.links.iter().zip(&l.curves) {
            assert_eq!(c.is_none(), matches!(link.to, End::Listen { .. }));
        }
        let gutter = l.columns[1].0 - l.columns[0].1;
        assert!((GUTTER_MIN..=GUTTER).contains(&gutter), "{gutter}");
    }

    #[test]
    fn large_canvases_stop_growing_the_columns() {
        // Design Large screen: 500 px cards 300 apart on a 2160 px canvas;
        // wider, the columns stay so and the rest is empty.
        for width in [2160.0, 3000.0, 5000.0] {
            let l = layout(&board(), width, true);
            assert_eq!(l.columns[0], (0.0, CARD_MAX), "{width}");
            assert_eq!(l.columns[1], (CARD_MAX + GUTTER_MAX, CARD_MAX));
            assert!((l.columns[2].1 - CARD_MAX * LISTEN_WIDER).abs() < 0.01);
            assert!(l.columns[2].0 + l.columns[2].1 <= 2160.0);
        }
        // Between, the cards reach their widest before the gutters grow.
        let l = layout(&board(), 1600.0, true);
        assert!(l.columns[0].1 < CARD_MAX);
        assert!((l.columns[1].0 - l.columns[0].1 - GUTTER).abs() < 0.01);
        let l = layout(&board(), 1900.0, true);
        assert!((l.columns[0].1 - CARD_MAX).abs() < 0.01);
        let gutter = l.columns[1].0 - l.columns[0].1;
        assert!(gutter > GUTTER && gutter < GUTTER_MAX, "{gutter}");
        // Without Listen the two columns stop at the same widths.
        let l = layout(&board(), 3000.0, false);
        assert_eq!(l.columns[1], (CARD_MAX + GUTTER_MAX, CARD_MAX));
    }

    #[test]
    fn without_listen_two_columns_share_the_width() {
        let l = layout(&board(), 1080.0, false);
        assert!(!l.stacked && l.listens.is_empty());
        assert!(l.columns[0].1 > 400.0, "{:?}", l.columns);
        let m = board();
        for (link, c) in m.links.iter().zip(&l.curves) {
            assert_eq!(c.is_none(), matches!(link.to, End::Listen { .. }));
        }
    }

    #[test]
    fn empty_columns_get_a_box_as_tall_as_the_first_bus_card() {
        let full = layout(&board(), 1080.0, true);
        assert!(full.empty_inputs.is_none() && full.empty_listens.is_none());
        let mut m = board();
        m.inputs.clear();
        m.listens.clear();
        m.links.clear();
        let l = layout(&m, 1080.0, true);
        let (i, o) = (
            l.empty_inputs.expect("inputs"),
            l.empty_listens.expect("listens"),
        );
        assert_eq!((i.y, i.h, o.h), (0.0, l.bus[0].h, l.bus[0].h));
        assert_eq!(o.x, l.columns[2].0);
        assert!(layout(&m, 1080.0, false).empty_listens.is_none());
        let stacked = layout(&m, 600.0, true);
        let heading = stacked.listen_heading.expect("heading");
        assert!(stacked.empty_listens.expect("listens").y > heading);
        assert!(stacked.height >= stacked.empty_listens.expect("listens").y);
    }

    #[test]
    fn the_pointer_finds_the_nearest_link() {
        let l = layout(&board(), 1080.0, true);
        let c = l.curves[0].expect("curve");
        let mid = c.at(0.5);
        assert_eq!(l.hit(mid), Some(0));
        assert_eq!(
            l.hit(Point {
                x: mid.x,
                y: mid.y + 40.0
            }),
            None
        );
        assert!(c.distance(c.from) < 0.01);
    }
}
