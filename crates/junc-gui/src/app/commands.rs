// SPDX-License-Identifier: GPL-3.0-or-later

//! The command palette.

use super::*;

impl App {
    /// Board 51: the command palette, or with `sheet` every shortcut.
    pub fn open_palette(&mut self, sheet: bool) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let view = w.global::<View>();
        let c = palette::Context {
            selected: self.selected.is_some(),
            cable: view.get_cable(),
            on: view.get_junction_on(),
            listen: view.get_listen_count() > 0,
            listen_shown: view.get_show_listen(),
        };
        self.palette = Some((palette::rows(c, sheet), Vec::new(), sheet));
        view.set_palette_search("".into());
        view.set_palette_cursor(0);
        self.load_palette();
        view.set_palette_open(true);
    }

    /// The palette's rows that match its search.
    pub(super) fn load_palette(&mut self) {
        let (Some((rows, shown, _)), Some(w)) = (self.palette.as_mut(), self.window.upgrade())
        else {
            return;
        };
        let view = w.global::<View>();
        let words = w.global::<Words>();
        let labels: Vec<String> = rows
            .iter()
            .map(|r| words.invoke_palette_label(r.label.into()).to_string())
            .collect();
        *shown = palette::filter(rows, &labels, view.get_palette_search().as_str());
        let mut last = None;
        let items: Vec<ui::PickerItem> = shown
            .iter()
            .map(|&i| {
                let r = &rows[i];
                let group = if last == Some(r.group) {
                    String::new()
                } else {
                    last = Some(r.group);
                    match r.group {
                        palette::Group::This if view.get_cable() => {
                            words.invoke_palette_label("this-cable".into()).to_string()
                        }
                        palette::Group::This => words
                            .invoke_palette_label("this-junction".into())
                            .to_string(),
                        palette::Group::Junc => "JUNC".to_owned(),
                        palette::Group::Keyboard => {
                            words.invoke_palette_label("keyboard".into()).to_string()
                        }
                    }
                };
                ui::PickerItem {
                    group: group.into(),
                    text: labels[i].as_str().into(),
                    detail: r.key.into(),
                    icon: r.icon.into(),
                    ..ui::PickerItem::default()
                }
            })
            .collect();
        let cursor = view.get_palette_cursor();
        view.set_palette_cursor(
            cursor.clamp(0, i32::try_from(items.len().max(1) - 1).unwrap_or(0)),
        );
        view.set_palette_items(ModelRc::new(VecModel::from(items)));
    }

    /// Runs the palette's row `i` (of those shown) and closes it.
    pub(super) fn palette_pick(&mut self, i: i32) {
        let cmd = self.palette.as_ref().and_then(|(rows, shown, _)| {
            let i = usize::try_from(i).ok()?;
            Some(rows.get(*shown.get(i)?)?.cmd)
        });
        let Some(cmd) = cmd else { return };
        if cmd == palette::Cmd::Key {
            return;
        }
        self.close_palette();
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let view = w.global::<View>();
        let selected = self.selected.clone();
        match cmd {
            palette::Cmd::AddInput => self.open_picker(),
            palette::Cmd::AddBus => self.open_add_bus(),
            palette::Cmd::AddListen => self.open_listen_picker(),
            palette::Cmd::Rename => self.start_rename(),
            palette::Cmd::Toggle => {
                if let Some(path) = selected.as_deref().and_then(|id| self.path(id)) {
                    let on = !view.get_junction_on();
                    self.actions.send(Command::Enabled { path, on });
                }
            }
            palette::Cmd::Delete => self.start_delete(),
            palette::Cmd::Duplicate => {
                if let Some(id) = selected {
                    self.duplicate(&id);
                }
            }
            palette::Cmd::Export => self.open_export(),
            palette::Cmd::NewJunction => self.new_junction(),
            palette::Cmd::NewCable => self.new_cable(),
            palette::Cmd::Import => self.open_templates(true),
            palette::Cmd::FromTemplate => self.open_templates(false),
            palette::Cmd::DefaultInput | palette::Cmd::DefaultOutput => {
                // As the Default menu does: again on the same role stops it.
                let want = if cmd == palette::Cmd::DefaultInput {
                    "input"
                } else {
                    "output"
                };
                let role = if view.get_default_role() == want {
                    "none"
                } else {
                    want
                };
                if let Some(path) = selected.clone().and_then(|id| self.path(&id)) {
                    self.actions.send(Command::SetDefault {
                        path,
                        role: role.to_owned(),
                    });
                }
            }
            palette::Cmd::Checks => self.open_doctor(),
            palette::Cmd::Report => self.open_report(),
            palette::Cmd::Listen => view.set_show_listen(!view.get_show_listen()),
            palette::Cmd::Settings => self.open_settings(),
            palette::Cmd::Key => {}
        }
    }

    pub(super) fn close_palette(&mut self) {
        self.palette = None;
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_palette_open(false);
        }
    }
}
