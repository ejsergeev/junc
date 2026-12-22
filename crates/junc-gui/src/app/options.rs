// SPDX-License-Identifier: GPL-3.0-or-later

//! The options popover of an Input card.

use super::*;

impl App {
    /// Opens Input card `i`'s Options panel, or closes it when open.
    pub fn toggle_options(&mut self, i: i32) {
        let i = usize::try_from(i).ok();
        if i.is_none() || i == self.options {
            self.close_options();
            return;
        }
        self.options = i;
        self.show_options();
        self.relayout();
    }

    pub(super) fn close_options(&mut self) {
        self.options = None;
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_options_open(false);
        }
    }

    /// Fills the Options panel from the Main model; closes it when its
    /// Input is gone.
    pub(super) fn show_options(&mut self) {
        let (Some(i), Some(m), Some(w)) = (self.options, &self.main, self.window.upgrade()) else {
            return;
        };
        let Some(card) = m.inputs.get(i) else {
            self.close_options();
            return;
        };
        let view = w.global::<View>();
        let words = w.global::<Words>();
        let bus: u8 = m
            .bus
            .iter()
            .map(|g| u8::try_from(g.channels.len()).unwrap_or(0))
            .sum();
        let mut options = vec![words.invoke_no_bus()];
        options.extend((1..=bus).map(|ch| words.invoke_bus_channel(i32::from(ch))));
        update(&view.get_bus_options(), options, |m| {
            view.set_bus_options(m);
        });
        view.set_options_title(card.title.as_str().into());
        view.set_options_app(card.icon.is_app());
        view.set_options_exclusive(card.exclusive);
        view.set_options_feedback(card.feedback);
        update(
            &view.get_options_channels(),
            ui::option_channels(card),
            |m| {
                view.set_options_channels(m);
            },
        );
        update(&view.get_options_feeds(), main_view::feeds(m, i), |m| {
            view.set_options_feeds(m);
        });
        view.set_options_index(i32::try_from(i).unwrap_or(-1));
        view.set_options_open(true);
    }

    /// The Input whose panel is open and its links in use.
    pub(super) fn options_input(&self) -> Option<(String, String, Vec<[u8; 2]>)> {
        let (i, m, d) = (self.options?, self.main.as_ref()?, self.describe.as_ref()?);
        let id = m.inputs.get(i)?.id.clone();
        let j = d.junctions.iter().find(|j| j.id == m.id)?;
        let v = j.inputs.iter().find(|v| v.id == id)?;
        Some((m.id.clone(), id, main_view::input_links(j, v)))
    }

    pub(super) fn options_exclusive(&mut self, on: bool) {
        if let Some((junction, input, _)) = self.options_input() {
            self.actions.send(Command::Edit {
                junction,
                edit: Edit::Exclusive { input, on },
            });
        }
    }

    /// Channel `ch` feeds Bus channel `bus` (0: nothing).
    pub(super) fn options_feed(&mut self, ch: i32, bus: i32) {
        let (Some((junction, input, in_use)), Ok(ch)) = (self.options_input(), u8::try_from(ch))
        else {
            return;
        };
        self.actions.send(Command::Edit {
            junction,
            edit: Edit::Feed {
                input,
                ch,
                bus: u8::try_from(bus).ok().filter(|b| *b > 0),
                in_use,
            },
        });
    }

    /// Removes Input (column 0), Bus channel group (column 1: its pair or
    /// mono channel, later channels move down) or Listen output (column 2)
    /// `i` of the Junction shown (a card's right-click menu).
    pub fn card_remove(&mut self, column: i32, i: i32) {
        let (Some(m), Ok(i)) = (&self.main, usize::try_from(i)) else {
            return;
        };
        let edit = match column {
            0 => m.inputs.get(i).map(|c| Edit::RemoveInput(c.id.clone())),
            1 => m.bus.get(i).map(|g| Edit::RemoveBus {
                first: g.first,
                count: u8::try_from(g.channels.len()).unwrap_or(u8::MAX),
            }),
            2 => m.listens.get(i).map(|c| Edit::RemoveListen(c.id.clone())),
            _ => None,
        };
        if let Some(edit) = edit {
            self.actions.send(Command::Edit {
                junction: m.id.clone(),
                edit,
            });
        }
        self.close_options();
    }

    pub(super) fn options_remove(&mut self) {
        if let Some((junction, input, _)) = self.options_input() {
            self.actions.send(Command::Edit {
                junction,
                edit: Edit::RemoveInput(input),
            });
        }
        self.close_options();
    }
}
