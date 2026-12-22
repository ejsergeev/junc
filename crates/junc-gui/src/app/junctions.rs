// SPDX-License-Identifier: GPL-3.0-or-later

//! New Junctions and Cables, renaming, menus and the Add Input picker.

use super::*;

impl App {
    /// Board 27: a new Cable, held by the window until both apps are
    /// chosen; the picker of the app it takes from opens.
    pub fn new_cable(&mut self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        if self.draft.is_none() {
            self.draft = Some(Draft {
                name: w.global::<Words>().invoke_new_cable().to_string(),
                from: None,
                to: None,
            });
        }
        self.select(DRAFT);
        self.redraw();
        self.open_cable_picker(false);
    }

    /// Board 27: the draft takes the picked app; with both it is written
    /// as a Cable and selected once juncd shows it.
    pub(super) fn pick_for_draft(&mut self, pick: &Pick, label: &str) {
        let Some(d) = self.draft.as_mut() else { return };
        match pick {
            Pick::CableFrom(m) => d.from = Some((m.clone(), label.to_owned())),
            Pick::CableTo(m) => d.to = Some((m.clone(), label.to_owned())),
            Pick::Input(_) | Pick::Listen(_) | Pick::Browse => return,
        }
        self.close_picker();
        if let Some(Draft {
            name,
            from: Some((from, label)),
            to: Some((to, _)),
        }) = self.draft.clone()
        {
            self.creating = Some(
                self.sidebar
                    .junctions
                    .iter()
                    .filter(|r| r.id != DRAFT)
                    .map(|r| r.id.clone())
                    .collect(),
            );
            self.draft = None;
            self.actions.send(Command::Edit {
                junction: String::new(),
                edit: Edit::NewCable {
                    name,
                    from: Box::new(from),
                    label,
                    to: Box::new(to),
                },
            });
            self.redraw();
            return;
        }
        self.redraw();
        if self.draft.as_ref().is_some_and(|d| d.to.is_none()) {
            self.open_cable_picker(true);
        } else if self.draft.as_ref().is_some_and(|d| d.from.is_none()) {
            self.open_cable_picker(false);
        }
    }

    pub(super) fn new_junction(&mut self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let name = w.global::<Words>().invoke_new_junction().to_string();
        self.creating = Some(
            self.sidebar
                .junctions
                .iter()
                .map(|r| r.id.clone())
                .collect(),
        );
        self.actions.send(Command::Create { name });
    }

    /// Opens the Add Input picker on the selected Junction.
    pub fn open_picker(&mut self) {
        self.open(Picking::Input);
    }

    /// Opens the picker of the app a Cable takes from (`to` false) or
    /// delivers to.
    pub fn open_cable_picker(&mut self, to: bool) {
        self.open(if to {
            Picking::CableTo
        } else {
            Picking::CableFrom
        });
    }

    /// Opens the Add Bus channels popover on the selected Junction.
    /// Board 26: gives the selected Junction a new name. A blank name or
    /// the same one changes nothing.
    pub fn rename(&mut self, name: &str) {
        let name = name.trim();
        let Some(id) = self.selected.clone() else {
            return;
        };
        if id == DRAFT {
            if let Some(d) = self.draft.as_mut().filter(|_| !name.is_empty()) {
                d.name = name.to_owned();
            }
            self.redraw();
            return;
        }
        let same = self
            .sidebar
            .junctions
            .iter()
            .any(|r| r.id == id && r.name == name);
        if name.is_empty() || same {
            return;
        }
        if let Some(path) = self.path(&id) {
            self.actions.send(Command::Rename {
                path,
                name: name.to_owned(),
            });
        }
    }

    /// V12: app `k` of the Default menu records from the selected Junction
    /// (taken from the one it used), or no longer does.
    pub fn toggle_mic(&self, k: i32) {
        let (Some(id), Some(app)) = (
            self.selected.clone(),
            usize::try_from(k).ok().and_then(|k| self.mic_apps.get(k)),
        ) else {
            return;
        };
        self.actions.send(Command::Edit {
            junction: id,
            edit: Edit::MicFor {
                app: Box::new(app.matcher.clone()),
                on: !app.on,
            },
        });
    }

    /// Board 21: a copy of Junction `id` after it, named "<name> copy".
    pub fn duplicate(&self, id: &str) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let Some(row) = self.sidebar.junctions.iter().find(|r| r.id == id) else {
            return;
        };
        let name = w.global::<Words>().invoke_copy_of(row.name.as_str().into());
        self.actions.send(Command::Edit {
            junction: id.to_owned(),
            edit: Edit::Duplicate(name.into()),
        });
    }

    /// Board 21: the selected row's context menu with the cursor on item
    /// `cursor`, as the Menu key opens it.
    pub fn open_menu(&self, cursor: i32) {
        let (Some(id), Some(w)) = (&self.selected, self.window.upgrade()) else {
            return;
        };
        if let Some(i) = self.sidebar.junctions.iter().position(|r| &r.id == id) {
            let view = w.global::<View>();
            view.set_menu_cursor(cursor);
            view.set_menu_index(i32::try_from(i).unwrap_or(-1));
        }
    }

    /// Board 26: the name field in the header, as F2 opens it.
    pub fn start_rename(&self) {
        if let (Some(_), Some(w)) = (&self.selected, self.window.upgrade()) {
            w.global::<View>().set_renaming(true);
        }
    }

    /// Board 22: asks before deleting the selected Junction, as
    /// Ctrl+Delete does.
    pub fn start_delete(&self) {
        if let (Some(_), Some(w)) = (&self.selected, self.window.upgrade()) {
            w.global::<View>().set_confirming(true);
        }
    }

    pub fn open_add_bus(&self) {
        if let (Some(_), Some(w)) = (&self.main, self.window.upgrade()) {
            w.global::<View>().set_adding_bus(true);
        }
    }

    /// Opens the Add Listen output picker on the selected Junction.
    pub fn open_listen_picker(&mut self) {
        self.open(Picking::Listen);
    }

    pub(super) fn open(&mut self, picking: Picking) {
        if self.main.is_none() {
            return;
        }
        self.picker = Some((Vec::new(), Vec::new()));
        self.picking = picking;
        if let Some(w) = self.window.upgrade() {
            let view = w.global::<View>();
            view.set_picker_search("".into());
            view.set_picker_cursor(0);
            view.set_picker_browsing(false);
            view.set_picker_listen(picking == Picking::Listen);
            view.set_picker_cable(match picking {
                Picking::CableFrom => 1,
                Picking::CableTo => 2,
                Picking::Input | Picking::Listen => 0,
            });
        }
        self.load_picker();
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_picker_open(true);
        }
    }

    /// The picker's rows from the latest snapshot, filtered by the search.
    pub(super) fn load_picker(&mut self) {
        let (Some(d), Some(id), Some(w)) = (&self.describe, &self.selected, self.window.upgrade())
        else {
            return;
        };
        let view = w.global::<View>();
        let entries = match self.picking {
            Picking::Input => picker::entries(d, id),
            Picking::Listen => picker::outputs(d, id),
            Picking::CableFrom => picker::cable_apps(d, id, false),
            Picking::CableTo => picker::cable_apps(d, id, true),
        };
        let browsing = view.get_picker_browsing();
        let shown = picker::filter(&entries, view.get_picker_search().as_str(), browsing);
        let items = ui::picker(&w.global::<Words>(), &entries, &shown, browsing);
        view.set_picker_items(ModelRc::new(VecModel::from(items)));
        self.picker = Some((entries, shown));
    }

    pub(super) fn search(&mut self, _text: &str) {
        self.load_picker();
    }

    /// Shows the launcher's apps ("Select application…") or, `on` false,
    /// the picker's groups again.
    pub fn browse(&mut self, on: bool) {
        if let Some(w) = self.window.upgrade() {
            let view = w.global::<View>();
            view.set_picker_browsing(on);
            view.set_picker_search("".into());
            view.set_picker_cursor(0);
        }
        self.load_picker();
    }

    pub(super) fn pick(&mut self, i: i32) {
        let (Some((entries, shown)), Some(m)) = (&self.picker, &self.main) else {
            return;
        };
        let Some(e) = usize::try_from(i)
            .ok()
            .and_then(|i| shown.get(i))
            .and_then(|&i| entries.get(i))
        else {
            return;
        };
        if e.added {
            return;
        }
        if e.pick == Pick::Browse {
            self.browse(true);
            return;
        }
        if m.id == DRAFT {
            let (pick, label) = (e.pick.clone(), e.label.clone());
            self.pick_for_draft(&pick, &label);
            return;
        }
        let edit = match &e.pick {
            Pick::Input(matcher) => Edit::AddInput {
                matcher: Box::new(matcher.clone()),
                label: e.label.clone(),
            },
            Pick::CableFrom(matcher) => Edit::CableFrom(Box::new(matcher.clone())),
            Pick::CableTo(matcher) => Edit::CableTo(Box::new(matcher.clone())),
            Pick::Browse => return,
            Pick::Listen(target) => Edit::AddListen {
                target: target.clone(),
                label: if e.label.is_empty() {
                    target.clone()
                } else {
                    e.label.clone()
                },
            },
        };
        self.actions.send(Command::Edit {
            junction: m.id.clone(),
            edit,
        });
        self.close_picker();
    }

    /// A row's alternative (Shift+Enter): all of a card's channels in Pro
    /// Audio (board 35), or a Bluetooth headset mic despite the call
    /// profile (board 40), or an app despite its feedback (V13).
    pub(super) fn pick_alt(&mut self, i: i32) {
        let (Some((entries, shown)), Some(m)) = (&self.picker, &self.main) else {
            return;
        };
        let Some(e) = usize::try_from(i)
            .ok()
            .and_then(|i| shown.get(i))
            .and_then(|&i| entries.get(i))
        else {
            return;
        };
        let matcher = match (&e.offer, &e.pick) {
            (picker::Offer::ProAudio { matcher, .. }, _) => (**matcher).clone(),
            (picker::Offer::Bluetooth { .. } | picker::Offer::Feedback, Pick::Input(m)) => {
                m.clone()
            }
            _ => return,
        };
        self.actions.send(Command::Edit {
            junction: m.id.clone(),
            edit: Edit::AddInput {
                matcher: Box::new(matcher),
                label: e.label.clone(),
            },
        });
        self.close_picker();
    }
}
