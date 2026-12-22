// SPDX-License-Identifier: GPL-3.0-or-later

//! Language, tray, import, the service and theme switches.

use super::*;

impl App {
    /// Board 36: opens or closes the group of Input card `card` that
    /// starts at channel `first`.
    pub fn toggle_group(&mut self, card: i32, first: i32) {
        let Some(c) = self
            .main
            .as_ref()
            .and_then(|m| m.inputs.get(usize::try_from(card).ok()?))
        else {
            return;
        };
        let Ok(first) = u8::try_from(first) else {
            return;
        };
        let Some(g) = c.groups.iter().find(|g| g.first == first) else {
            return;
        };
        self.groups_open.insert((c.id.clone(), first), !g.expanded);
        self.refresh();
        self.relayout();
    }

    /// Board 31: the language picker, the language in use first.
    pub fn open_language_picker(&mut self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let view = w.global::<View>();
        view.set_lang_search("".into());
        view.set_lang_count(count(crate::language::count()));
        self.show_languages("");
        // The cursor starts past the language in use (design: it has no box).
        let first = self.languages.iter().position(|r| !r.current).unwrap_or(0);
        view.set_lang_cursor(count(first));
        view.set_lang_open(true);
    }

    pub(super) fn show_languages(&mut self, search: &str) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        self.languages = crate::language::rows(&ui::language(), search);
        let words = w.global::<Words>();
        let items: Vec<ui::PickerItem> = self
            .languages
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let first_other = !r.current && (i == 0 || self.languages[i - 1].current);
                ui::PickerItem {
                    // Captions as written, as the other pickers'.
                    group: if r.current {
                        words.invoke_current_language()
                    } else if first_other {
                        words.invoke_all_languages()
                    } else {
                        SharedString::new()
                    },
                    text: r.name.as_str().into(),
                    detail: if r.current {
                        words.invoke_current_word()
                    } else {
                        SharedString::new()
                    },
                    added: false,
                    icon: SharedString::new(),
                    ..ui::PickerItem::default()
                }
            })
            .collect();
        w.global::<View>()
            .set_lang_items(ModelRc::new(VecModel::from(items)));
    }

    /// Board 31: the UI in `explicit`, or Omarchy's language (`None`);
    /// kept in the GUI's state file.
    pub fn choose_language(&mut self, explicit: Option<&str>) {
        if let Some(file) = &self.state_file
            && let Err(e) = onboarding::set_text(file, "language", explicit)
        {
            eprintln!("junc-gui: {}: {e}", file.display());
        }
        let hooked = LANGUAGE.with(|l| {
            l.borrow()
                .as_ref()
                .map(|f| f(explicit.map(str::to_owned)))
                .is_some()
        });
        if !hooked {
            ui::set_language(explicit.unwrap_or("en"));
        }
        if let Some(w) = self.window.upgrade() {
            let view = w.global::<View>();
            view.set_follow_language(explicit.is_none());
            view.set_lang_open(false);
        }
        self.refresh();
    }

    /// Board 19: the tray this window's menu goes to.
    pub fn set_tray(&mut self, tray: crate::tray::Tray) {
        self.tray = Some(tray);
        self.refresh();
    }

    /// Whether JUNC has an icon in the tray now: closing the window then
    /// hides it, otherwise closing quits.
    pub fn has_tray(&self) -> bool {
        self.tray.is_some()
    }

    /// Settings › Show icon in tray (owner, 2026-12-01), kept in the GUI's
    /// state file: on starts the tray (when the shell has one), off takes
    /// the icon away at once.
    pub(super) fn show_tray(&mut self, on: bool) {
        self.keep_flag("show_tray", on);
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_show_tray(on);
        }
        if !on {
            self.tray = None;
        } else if self.tray.is_none()
            && let Some(t) = TRAY.with(|t| t.borrow().as_ref().and_then(|start| start()))
        {
            self.set_tray(t);
        }
    }

    /// The tray's menu for juncd's snapshot (board 19).
    pub(super) fn tray_menu(&self, words: &Words) -> Vec<crate::tray::Entry> {
        use crate::tray::Entry;
        let mut out = Vec::new();
        let capturing = self
            .describe
            .as_ref()
            .map(|d| d.capture_apps.clone())
            .unwrap_or_default();
        if !capturing.is_empty() {
            out.push(Entry::Label(
                words
                    .invoke_capturing(capturing.join(", ").into())
                    .to_string(),
            ));
            out.push(Entry::Separator);
        }
        out.extend(
            self.sidebar
                .junctions
                .iter()
                .filter(|r| !r.draft)
                .map(|r| Entry::Junction {
                    id: r.id.clone(),
                    label: r.name.clone(),
                    on: r.enabled,
                }),
        );
        out.push(Entry::Separator);
        out.push(Entry::Open(words.invoke_open_junc().to_string()));
        out.push(Entry::Quit(words.invoke_quit().to_string()));
        out
    }

    /// The apps juncd reports captured (`CaptureApps`), as the tray shows them.
    pub fn capture_apps(&self) -> Vec<String> {
        self.describe
            .as_ref()
            .map(|d| d.capture_apps.clone())
            .unwrap_or_default()
    }

    /// The tray's menu as it would be served now, in the window's words.
    pub fn tray_entries(&self) -> Vec<crate::tray::Entry> {
        self.window
            .upgrade()
            .map(|w| self.tray_menu(&w.global::<Words>()))
            .unwrap_or_default()
    }

    /// A click in the tray's menu.
    pub fn tray_event(&mut self, e: &crate::tray::Event) {
        use crate::tray::Event;
        match e {
            Event::Toggle(id, on) => {
                if let Some(path) = self.path(id) {
                    self.actions.send(Command::Enabled { path, on: *on });
                }
            }
            Event::Open => {
                // The meters resume only for a window that did come back.
                if let Some(w) = self.window.upgrade()
                    && w.show().is_ok()
                {
                    bring_forward(w.window());
                    if let Some(m) = &self.meters {
                        m.set_hidden(false);
                    }
                }
            }
            Event::Quit => {
                let _ = slint::quit_event_loop();
            }
        }
    }

    /// Board 24: Import existing setups; juncd is asked what there is.
    pub fn open_import(&mut self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let view = w.global::<View>();
        view.set_import_items(ModelRc::new(VecModel::<ui::ImportItem>::default()));
        view.set_import_count(0);
        view.set_import_scanning(true);
        view.set_import_open(true);
        self.actions.send(Command::ImportScan);
    }

    /// What juncd found to import: a setup something is connected to
    /// starts checked, one app into another as a Cable.
    pub fn set_importables(&mut self, found: &[junc_core::import::Importable]) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let view = w.global::<View>();
        let items: Vec<ui::ImportItem> = found.iter().map(ui::import_item).collect();
        view.set_import_count(count(items.iter().filter(|i| i.checked).count()));
        view.set_import_items(ModelRc::new(VecModel::from(items)));
        view.set_import_scanning(false);
    }

    /// A row checked or not, or imported as a Cable or not.
    pub(super) fn import_change(&self, i: i32, change: impl Fn(&mut ui::ImportItem)) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let view = w.global::<View>();
        let items = view.get_import_items();
        let Some(i) = usize::try_from(i).ok() else {
            return;
        };
        if let Some(mut item) = items.row_data(i) {
            change(&mut item);
            items.set_row_data(i, item);
        }
        view.set_import_count(count(items.iter().filter(|i| i.checked).count()));
    }

    /// Imports the checked rows (`junc import`); juncd shows them.
    pub(super) fn import_run(&mut self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let view = w.global::<View>();
        let chosen: Vec<(String, bool)> = view
            .get_import_items()
            .iter()
            .filter(|i| i.checked)
            .map(|i| (i.id.to_string(), i.as_cable))
            .collect();
        view.set_import_open(false);
        if !chosen.is_empty() {
            self.actions.send(Command::Import(chosen));
        }
    }

    /// What systemd says of Start at login (`None`: it could not say).
    pub fn set_service(&mut self, enabled: Option<bool>) {
        if let Some(w) = self.window.upgrade() {
            let view = w.global::<View>();
            view.set_service_known(enabled.is_some());
            view.set_start_at_login(enabled.unwrap_or(false));
        }
    }

    /// A yes/no kept in the GUI's state file for the next start.
    pub(super) fn keep_flag(&mut self, key: &str, on: bool) {
        if let Some(file) = &self.state_file
            && onboarding::flag(file, key) != Some(on)
            && let Err(e) = onboarding::set_flag(file, key, on)
        {
            eprintln!("junc-gui: {}: {e}", file.display());
        }
    }

    /// Board 25: follow the Omarchy theme or use the built-in one; kept
    /// in the GUI's state file.
    /// Junctions shown to JACK apps as inputs, or not: juncd's config.
    pub fn jack_ports(&mut self, on: bool) {
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_jack_ports(on);
        }
        self.actions.send(Command::JackPorts(on));
    }

    pub(super) fn follow_theme(&mut self, on: bool) {
        if let Some(file) = &self.state_file
            && let Err(e) = onboarding::set_flag(file, "follow_theme", on)
        {
            eprintln!("junc-gui: {}: {e}", file.display());
        }
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_follow_theme(on);
        }
        THEME.with(|t| {
            if let Some(f) = t.borrow().as_ref() {
                f(on);
            }
        });
    }

    /// Shows the draft's change at once (nothing goes to juncd).
    pub(super) fn redraw(&mut self) {
        let d = self.received.clone();
        self.update(d);
    }
}
