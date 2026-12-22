// SPDX-License-Identifier: GPL-3.0-or-later

//! Presenting the model in the window: refresh, hover and unlinking.

use super::*;

impl App {
    /// Shows the sidebar and the selected Junction.
    pub(super) fn refresh(&mut self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        if let Some(t) = &self.tray {
            t.set_menu(self.tray_menu(&w.global::<Words>()));
        }
        let view = w.global::<View>();
        view.set_language_name(crate::language::native_name(&ui::language()).into());
        view.set_jack_ports_known(self.describe.is_some());
        if let Some(d) = &self.describe {
            view.set_jack_ports(d.jack_ports);
        }
        let selected = self.selected.clone();
        self.main = self
            .describe
            .as_ref()
            .zip(selected.as_deref())
            .and_then(|(d, id)| main_view::main(d, id));
        // Groups of channels opened or closed by hand (board 36).
        if let Some(m) = self.main.as_mut() {
            for c in &mut m.inputs {
                for g in &mut c.groups {
                    if let Some(&open) = self.groups_open.get(&(c.id.clone(), g.first)) {
                        g.expanded = open;
                    }
                }
            }
        }
        let rows = &self.sidebar.junctions;
        view.set_daemon_state(self.sidebar.daemon.as_str().into());
        // In place: a new model remade every row, and the focus of a
        // switch just turned went back to the window (V4, Orca).
        update(
            &view.get_junctions(),
            ui::sidebar(rows, selected.as_deref()),
            |m| view.set_junctions(m),
        );
        let row = rows
            .iter()
            .position(|r| Some(r.id.as_str()) == selected.as_deref());
        view.set_selected_row(row.and_then(|i| i32::try_from(i).ok()).unwrap_or(0));
        let slots = ui::slots(rows, self.main.as_ref());
        // Only for other meters: resetting every refresh blanked them all
        // for a tick whenever juncd sent a snapshot.
        let changed = self.meters.as_ref().is_some_and(|m| m.set_slots(&slots));
        if changed || self.levels.len() != slots.len() {
            self.levels.reset(slots.len());
        }
        match &self.main {
            Some(m) => {
                view.set_title(m.name.as_str().into());
                view.set_junction_on(m.enabled);
                view.set_node(m.node.as_str().into());
                view.set_bus_channels(
                    i32::try_from(m.bus.iter().map(|g| g.channels.len()).sum::<usize>())
                        .unwrap_or(0),
                );
                view.set_apps(i32::try_from(m.apps).unwrap_or(0));
                view.set_devices(i32::try_from(m.devices).unwrap_or(0));
                view.set_off(i32::try_from(m.off).unwrap_or(0));
                view.set_offline(i32::try_from(m.offline).unwrap_or(0));
                view.set_waiting(i32::try_from(m.waiting).unwrap_or(0));
                view.set_listen_count(i32::try_from(m.listens.len()).unwrap_or(0));
                view.set_default_role(
                    match m.default {
                        DefaultRole::Input => "input",
                        DefaultRole::Output => "output",
                        DefaultRole::None => "none",
                    }
                    .into(),
                );
                self.mic_apps = self
                    .describe
                    .as_ref()
                    .map(|d| main_view::mic_apps(d, &m.id))
                    .unwrap_or_default();
                let words = w.global::<Words>();
                let items: Vec<ui::MicItem> = self
                    .mic_apps
                    .iter()
                    .map(|a| ui::MicItem {
                        name: a.name.as_str().into(),
                        on: a.on,
                        note: match (&a.elsewhere, a.recording) {
                            (Some(o), _) => words.invoke_mic_elsewhere(o.as_str().into()),
                            // A JACK app: which of its inputs to pick in it.
                            (None, _) if !a.inputs.is_empty() => {
                                jack_inputs_word(&words, &a.inputs)
                            }
                            (None, true) => words.invoke_mic_recording(),
                            (None, false) => SharedString::new(),
                        },
                    })
                    .collect();
                view.set_mic_on(
                    i32::try_from(self.mic_apps.iter().filter(|a| a.on).count()).unwrap_or(0),
                );
                view.set_mic_apps(ModelRc::new(VecModel::from(items)));
                let jack = self
                    .describe
                    .as_ref()
                    .map(|d| main_view::jack_apps(d, &m.id))
                    .unwrap_or_default();
                let hint = match (jack.is_empty(), self.describe.as_ref()) {
                    (false, Some(d)) if d.jack_ports => words.invoke_jack_pick(
                        jack.join(", ").into(),
                        format!("JUNC {}", m.name).into(),
                    ),
                    (false, Some(_)) => words.invoke_jack_off(jack.join(", ").into()),
                    _ => SharedString::new(),
                };
                view.set_jack_hint(hint);
                let (lines, note) = removal_words(&w.global::<Words>(), &main_view::removal(m));
                view.set_delete_lines(ModelRc::new(VecModel::from(lines)));
                view.set_delete_note(note);
                view.set_selected(m.id.as_str().into());
                self.show_cable();
                view.set_overridden(self.overridden_text(&w.global::<Words>()));
                view.set_config_error(self.config_error_text(&w.global::<Words>()));
            }
            None => {
                view.set_selected("".into());
                if self.picker.is_some() {
                    self.picker = None;
                    view.set_picker_open(false);
                }
            }
        }
        if self.picker.is_some() && self.main.is_some() {
            self.load_picker();
        }
        if self.options.is_some() {
            self.show_options();
        }
        if self
            .hovered
            .is_some_and(|i| self.main.as_ref().is_none_or(|m| i >= m.links.len()))
        {
            self.hovered = None;
            view.set_tip_visible(false);
        }
        self.relayout();
    }

    pub(super) fn hover(&mut self, p: Option<Point>) {
        if self.linking.is_some() {
            return;
        }
        let hit = p.and_then(|p| self.layout.as_ref()?.hit(p));
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let view = w.global::<View>();
        if let (Some(i), Some(p), Some(m)) = (hit, p, &self.main) {
            let link = &m.links[i];
            let (card, ch, bus, listen) = match (link.from, link.to) {
                (End::Input { card, ch }, End::BusIn { ch: bus }) => {
                    (&m.inputs[card], ch, bus, false)
                }
                (End::BusOut { ch: bus }, End::Listen { card, ch }) => {
                    (&m.listens[card], ch, bus, true)
                }
                _ => return,
            };
            let pos = card
                .channels
                .iter()
                .find(|c| c.number == ch)
                .map_or("", |c| c.position);
            view.set_tip_owner(card.title.as_str().into());
            view.set_tip_ch(i32::from(ch));
            view.set_tip_pos(pos.into());
            view.set_tip_bus(i32::from(bus));
            view.set_tip_listen(listen);
            view.set_tip_x(p.x);
            view.set_tip_y(p.y);
        }
        view.set_tip_visible(hit.is_some());
        if hit != self.hovered {
            self.hovered = hit;
            self.relayout();
        }
    }

    /// Sets the link under the pointer (scenarios).
    pub fn hover_at(&mut self, p: Point) {
        self.hover(Some(p));
    }

    /// The layout on screen.
    pub fn layout(&self) -> Option<&Layout> {
        self.layout.as_ref()
    }

    /// The Main model on screen.
    pub fn main(&self) -> Option<&Main> {
        self.main.as_ref()
    }

    /// Removes links `links` (indexes into the Main model's links).
    pub(super) fn unlink(&mut self, links: &[usize]) {
        let (Some(m), Some(d)) = (&self.main, &self.describe) else {
            return;
        };
        let Some(j) = d.junctions.iter().find(|j| j.id == m.id) else {
            return;
        };
        let mut by_owner: BTreeMap<(bool, String), Vec<[u8; 2]>> = BTreeMap::new();
        for &i in links {
            let Some(l) = m.links.get(i) else { continue };
            let listen = matches!(l.to, End::Listen { .. });
            by_owner
                .entry((listen, l.owner.clone()))
                .or_default()
                .push(l.pair);
        }
        for ((listen, owner), remove) in by_owner {
            let (part, in_use) = if listen {
                let Some(v) = j.listens.iter().find(|v| v.id == owner) else {
                    continue;
                };
                (Part::Listen(owner), v.links.clone())
            } else {
                let Some(v) = j.inputs.iter().find(|v| v.id == owner) else {
                    continue;
                };
                (Part::Input(owner), main_view::input_links(j, v))
            };
            self.actions.send(Command::Edit {
                junction: m.id.clone(),
                edit: Edit::Unlink {
                    part,
                    remove,
                    in_use,
                },
            });
        }
    }

    /// Del on a port: removes every link at it.
    pub(super) fn remove_port(&mut self, column: i32, card: i32, ch: i32, side: i32) {
        let Some(m) = &self.main else { return };
        let (Ok(card), Ok(ch)) = (usize::try_from(card), u8::try_from(ch)) else {
            return;
        };
        let end = match (column, side) {
            (0, _) => End::Input { card, ch },
            (1, 0) => End::BusIn { ch },
            (1, _) => End::BusOut { ch },
            _ => End::Listen { card, ch },
        };
        let links: Vec<usize> = m
            .links
            .iter()
            .enumerate()
            .filter(|(_, l)| l.from == end || l.to == end)
            .map(|(i, _)| i)
            .collect();
        self.unlink(&links);
    }
}
