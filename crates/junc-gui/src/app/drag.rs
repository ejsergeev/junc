// SPDX-License-Identifier: GPL-3.0-or-later

//! Making links by dragging or with the keys.

use super::*;

impl App {
    /// A link starts at a port: by the pointer (`keys` false) or Enter.
    pub fn link_start(&mut self, from: End, keys: bool) {
        let (Some(m), Some(l)) = (&self.main, &self.layout) else {
            return;
        };
        let pointer = linking::at(m, l, from).unwrap_or(Point { x: 0.0, y: 0.0 });
        let target = if keys {
            linking::targets(m, l, from).first().copied()
        } else {
            None
        };
        self.linking = Some(Linking {
            from,
            target,
            keys,
            pointer,
        });
        self.show_linking();
    }

    /// The pointer moved while dragging a link, to `p` on the canvas.
    /// A link drag across the canvas for the frame-time measure (B26):
    /// the first Input port drawn, where it starts, and where its first
    /// free target is.
    pub fn drag_path(&self) -> Option<(End, Point, Point)> {
        let (m, l) = (self.main.as_ref()?, self.layout.as_ref()?);
        let (from, a) = linking::ports(m, l)
            .into_iter()
            .find(|(e, _)| matches!(e, End::Input { .. }))?;
        let to = linking::targets(m, l, from).first().copied()?;
        Some((from, a, linking::at(m, l, to)?))
    }

    /// Asks the window for a frame even when nothing changed (B26).
    pub fn request_frame(&self) {
        if let Some(w) = self.window.upgrade() {
            w.window().request_redraw();
        }
    }

    pub fn link_drag(&mut self, p: Point) {
        let (Some(m), Some(l), Some(k)) = (&self.main, &self.layout, self.linking.as_mut()) else {
            return;
        };
        k.pointer = p;
        k.target = linking::snap(m, l, k.from, p);
        self.show_linking();
    }

    /// Chooses `to` as the target of the link made with the keys.
    pub fn link_target(&mut self, to: End) {
        if let Some(k) = self.linking.as_mut() {
            k.target = Some(to);
        }
        self.show_linking();
    }

    /// The next (`d` 1) or previous (-1) target, with the keys.
    pub(super) fn link_step(&mut self, d: i32) {
        let (Some(m), Some(l), Some(k)) = (&self.main, &self.layout, self.linking.as_mut()) else {
            return;
        };
        let t = linking::targets(m, l, k.from);
        if t.is_empty() {
            return;
        }
        let now = k
            .target
            .and_then(|e| t.iter().position(|x| *x == e))
            .unwrap_or(0);
        let next = if d < 0 {
            now.saturating_sub(1)
        } else {
            (now + 1).min(t.len() - 1)
        };
        k.target = Some(t[next]);
        self.show_linking();
    }

    /// Release or Enter: links to the target, if any; either way the link
    /// being made is gone.
    pub fn link_finish(&mut self) {
        let k = self.linking.take();
        if let (Some(k), Some(m), Some(d)) = (k, &self.main, &self.describe)
            && let Some(to) = k.target
            && let Some((part, pair)) = linking::pair(m, k.from, to)
            && let Some(j) = d.junctions.iter().find(|j| j.id == m.id)
        {
            let in_use = match &part {
                Part::Input(id) => j
                    .inputs
                    .iter()
                    .find(|v| &v.id == id)
                    .map(|v| main_view::input_links(j, v)),
                Part::Listen(id) => j
                    .listens
                    .iter()
                    .find(|v| &v.id == id)
                    .map(|v| v.links.clone()),
            };
            if let Some(in_use) = in_use {
                self.actions.send(Command::Edit {
                    junction: m.id.clone(),
                    edit: Edit::Link { part, pair, in_use },
                });
            }
        }
        self.show_linking();
    }

    /// Drops the link being made.
    pub fn link_cancel(&mut self) {
        self.linking = None;
        self.show_linking();
    }

    /// Enter on a port: starts a link, or ends the one made with the keys.
    pub(super) fn link_key(&mut self, from: End) {
        if self.linking.is_some_and(|k| k.keys) {
            self.link_finish();
        } else {
            self.link_start(from, true);
        }
    }

    /// Shows the link being made, its target and what it would be.
    pub(super) fn show_linking(&mut self) {
        self.relayout();
        let (Some(w), Some(m), Some(l)) = (self.window.upgrade(), &self.main, &self.layout) else {
            return;
        };
        let view = w.global::<View>();
        let Some(k) = self.linking else {
            view.set_tip_visible(false);
            return;
        };
        let Some(to) = k.target else {
            view.set_tip_visible(false);
            return;
        };
        let (card, ch, bus, listen) = match (k.from, to) {
            (End::Input { card, ch }, End::BusIn { ch: bus })
            | (End::BusIn { ch: bus }, End::Input { card, ch }) => {
                (m.inputs.get(card), ch, bus, false)
            }
            (End::BusOut { ch: bus }, End::Listen { card, ch })
            | (End::Listen { card, ch }, End::BusOut { ch: bus }) => {
                (m.listens.get(card), ch, bus, true)
            }
            _ => return,
        };
        let Some(card) = card else { return };
        let pos = card
            .channels
            .iter()
            .find(|c| c.number == ch)
            .map_or("", |c| c.position);
        let mut at = linking::at(m, l, to).unwrap_or(k.pointer);
        // Board 14: with the keys, the tip sits 12 px under the Bus
        // column (stacked, where Listen's heading is, beside the target).
        if k.keys {
            let bottom = l.bus.iter().map(|r| r.y + r.h).fold(0.0, f32::max);
            at = if l.stacked {
                Point {
                    x: at.x + 12.0,
                    y: at.y + 16.0,
                }
            } else {
                Point {
                    x: l.columns[1].0,
                    y: bottom + 12.0,
                }
            };
        }
        view.set_tip_owner(card.title.as_str().into());
        view.set_tip_ch(i32::from(ch));
        view.set_tip_pos(pos.into());
        view.set_tip_bus(i32::from(bus));
        view.set_tip_listen(listen);
        // Board 14: which of the targets the keys are on.
        let t = linking::targets(m, l, k.from);
        let n = t.iter().position(|x| *x == to).map_or(0, |i| i + 1);
        view.set_tip_target(i32::try_from(n).unwrap_or(0));
        view.set_tip_targets(i32::try_from(t.len()).unwrap_or(0));
        view.set_tip_x(at.x);
        view.set_tip_y(at.y);
        view.set_tip_visible(true);
    }
}
