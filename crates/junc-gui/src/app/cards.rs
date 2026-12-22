// SPDX-License-Identifier: GPL-3.0-or-later

//! Selection, layout and Cable cards.

use super::*;

impl App {
    /// Esc or ←: back from the launcher's apps, else closes the picker.
    pub(super) fn picker_closed(&mut self) {
        let browsing = self
            .window
            .upgrade()
            .is_some_and(|w| w.global::<View>().get_picker_browsing());
        if browsing && self.picker.is_some() {
            self.browse(false);
        } else {
            self.close_picker();
        }
    }

    pub(super) fn close_picker(&mut self) {
        self.picker = None;
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_picker_open(false);
        }
    }

    /// The selected Junction.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Selects Junction `id`.
    pub fn select(&mut self, id: &str) {
        // A row leaves Settings (board 25) and its System check (42).
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_settings_open(false);
            w.global::<View>().set_doctor_open(false);
        }
        if self.selected.as_deref() != Some(id) {
            self.selected = Some(id.to_owned());
            self.hovered = None;
            self.linking = None;
            self.close_options();
            if let Some(w) = self.window.upgrade() {
                w.global::<View>().set_renaming(false);
                w.global::<View>().set_confirming(false);
            }
            self.refresh();
        }
    }

    pub(super) fn path(&self, id: &str) -> Option<String> {
        self.sidebar
            .junctions
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.path.clone())
            // The draft Cable is not in juncd.
            .filter(|p| !p.is_empty())
    }

    /// The Input or Listen output of card `i` in `column`.
    pub(super) fn part(&self, column: i32, i: i32) -> Option<(String, Part)> {
        let m = self.main.as_ref()?;
        let i = usize::try_from(i).ok()?;
        let part = match column {
            0 => Part::Input(m.inputs.get(i)?.id.clone()),
            2 => Part::Listen(m.listens.get(i)?.id.clone()),
            _ => return None,
        };
        Some((m.id.clone(), part))
    }

    /// Sends `command` once its slider has rested; the newest value per
    /// key wins, and each change postpones the send.
    pub(super) fn later(&mut self, key: String, command: Command) {
        self.pending.borrow_mut().insert(key, command);
        let (actions, pending) = (self.actions.clone(), self.pending.clone());
        self.timer
            .start(slint::TimerMode::SingleShot, SETTLE, move || {
                for (_, c) in std::mem::take(&mut *pending.borrow_mut()) {
                    actions.send(c);
                }
            });
    }

    pub(super) fn relayout(&mut self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let view = w.global::<View>();
        let Some(m) = &self.main else { return };
        let l = layout::layout(m, self.width.get(), view.get_show_listen());
        let rows = &self.sidebar.junctions;
        let mut c = ui::canvas(m, &l, self.hovered, rows.len());
        if let Some(k) = self.linking {
            // Boards 13, 14: the source enlarged, the targets marked, the
            // one under the pointer filled (with the keys: ringed, as the
            // source), the other ports dimmed.
            let targets = linking::targets(m, &l, k.from);
            for p in &mut c.ports {
                let Some(end) = ui::port_end(p.column, p.card, p.ch, p.side) else {
                    continue;
                };
                if end == k.from {
                    p.state = "source".into();
                    p.ring = k.keys;
                } else if Some(end) == k.target && !k.keys {
                    p.state = "snap".into();
                } else if targets.contains(&end) {
                    p.state = "valid".into();
                    p.ring = Some(end) == k.target;
                } else {
                    p.dim = true;
                }
            }
            if k.keys {
                let (column, index, bus) = match k.from {
                    End::Input { card, .. } => (0, card, None),
                    End::Listen { card, .. } => (2, card, None),
                    End::BusIn { ch } | End::BusOut { ch } => (1, 0, Some(ch)),
                };
                for card in &mut c.cards {
                    card.source = card.column == column
                        && match bus {
                            Some(ch) => card.channels.iter().any(|x| x.number == i32::from(ch)),
                            None => usize::try_from(card.index) == Ok(index),
                        };
                }
            }
            if let Some(from) = linking::at(m, &l, k.from) {
                let to = k
                    .target
                    .and_then(|t| linking::at(m, &l, t))
                    .unwrap_or(k.pointer);
                view.set_pending(ui::link_item(from, to, k.keys, false));
            }
        }
        view.set_linking(match self.linking {
            None => 0,
            Some(k) if k.keys => 2,
            Some(_) => 1,
        });
        view.set_stacked(l.stacked);
        view.set_col_x0(l.columns[0].0);
        view.set_col_x1(l.columns[1].0);
        view.set_col_x2(l.columns[2].0);
        view.set_col_w(l.columns[0].1);
        view.set_col_w2(l.columns[2].1);
        view.set_canvas_height(l.height);
        view.set_listen_heading_y(l.listen_heading.unwrap_or(0.0));
        view.set_empty_inputs(l.empty_inputs.is_some());
        view.set_empty_listens(l.empty_listens.is_some());
        view.set_empty_listens_y(l.empty_listens.map_or(0.0, |r| r.y));
        view.set_empty_h(l.empty_inputs.or(l.empty_listens).map_or(0.0, |r| r.h));
        // In place: a port keeps its element, so a drag that started on it
        // keeps the pointer while the canvas changes under it.
        update(&view.get_cards(), c.cards, |m| view.set_cards(m));
        update(&view.get_ports(), c.ports, |m| view.set_ports(m));
        update(&view.get_links(), c.links, |m| view.set_links(m));
        if let Some(r) = self.options.and_then(|i| l.inputs.get(i)) {
            view.set_options_x(r.x);
            view.set_options_y(r.y);
            view.set_options_w(r.w);
            view.set_options_h(r.h);
        }
        self.layout = Some(l);
    }

    /// The outputs a Cable's Listen select offers (board 12), as the Add
    /// Listen picker lists them.
    pub(super) fn cable_outputs(&self) -> Vec<Entry> {
        match (&self.describe, &self.selected) {
            (Some(d), Some(id)) => picker::outputs(d, id),
            _ => Vec::new(),
        }
    }

    /// Fills the Cable screen (board 12) when the selected Junction is a
    /// Cable.
    pub(super) fn show_cable(&self) {
        let (Some(m), Some(d), Some(w)) = (&self.main, &self.describe, self.window.upgrade())
        else {
            return;
        };
        let view = w.global::<View>();
        let Some(to) = main_view::cable_to(d, &m.id) else {
            view.set_cable(false);
            return;
        };
        let words = w.global::<Words>();
        let outputs = self.cable_outputs();
        let listen = m.listens.first();
        let target = d
            .junctions
            .iter()
            .find(|j| j.id == m.id)
            .and_then(|j| j.listens.first())
            .map_or("default", |l| l.target.as_str());
        let index = outputs
            .iter()
            .position(|e| e.pick == Pick::Listen(target.to_owned()))
            .unwrap_or(0);
        let names: Vec<SharedString> = outputs
            .iter()
            .map(|e| {
                if e.label.is_empty() {
                    words.invoke_default_output()
                } else {
                    e.label.as_str().into()
                }
            })
            .collect();
        update(&view.get_cable_outputs(), names, |m| {
            view.set_cable_outputs(m);
        });
        let from = m.inputs.first();
        view.set_cable_from(from.map_or_else(String::new, |c| c.title.clone()).into());
        view.set_cable_from_running(from.is_some_and(|c| c.state == main_view::CardState::Ok));
        view.set_cable_exclusive(from.is_some_and(|c| c.exclusive));
        view.set_cable_to(if to.inputs.is_empty() {
            to.name.as_str().into()
        } else {
            format!("{} · {}", to.name, jack_inputs_word(&words, &to.inputs)).into()
        });
        view.set_cable_to_running(to.running);
        view.set_cable_to_icon(ui::glyph(to.icon).into());
        view.set_cable_volume(i32::from(to.volume));
        view.set_cable_listen(listen.is_some_and(|l| l.enabled));
        view.set_cable_listen_index(i32::try_from(index).unwrap_or(0));
        view.set_cable_draft(m.id == DRAFT);
        view.set_cable(true);
    }

    pub(super) fn cable_exclusive(&mut self, on: bool) {
        let Some(m) = &self.main else { return };
        if let Some(c) = m.inputs.first() {
            self.actions.send(Command::Edit {
                junction: m.id.clone(),
                edit: Edit::Exclusive {
                    input: c.id.clone(),
                    on,
                },
            });
        }
    }

    /// The Cable's Listen switch: its Listen output on or off, made on the
    /// output its select shows when it has none.
    pub(super) fn cable_listen(&mut self, on: bool, index: i32) {
        let Some(m) = &self.main else { return };
        let edit = match m.listens.first() {
            Some(l) => Edit::Enabled(Part::Listen(l.id.clone()), on),
            None if on => {
                let outputs = self.cable_outputs();
                let Some(Pick::Listen(target)) = usize::try_from(index)
                    .ok()
                    .and_then(|i| outputs.get(i))
                    .map(|e| e.pick.clone())
                else {
                    return;
                };
                Edit::AddListen {
                    label: target.clone(),
                    target,
                }
            }
            None => return,
        };
        self.actions.send(Command::Edit {
            junction: m.id.clone(),
            edit,
        });
    }

    /// The Cable's Listen select: its Listen output to output `index`.
    pub(super) fn cable_listen_target(&mut self, index: i32) {
        let Some(m) = &self.main else { return };
        let Some(l) = m.listens.first() else { return };
        let outputs = self.cable_outputs();
        let Some(Pick::Listen(target)) = usize::try_from(index)
            .ok()
            .and_then(|i| outputs.get(i))
            .map(|e| e.pick.clone())
        else {
            return;
        };
        self.actions.send(Command::Edit {
            junction: m.id.clone(),
            edit: Edit::ListenTarget {
                listen: l.id.clone(),
                target,
            },
        });
    }
}
