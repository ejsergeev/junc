// SPDX-License-Identifier: GPL-3.0-or-later

//! Templates and presets: the gallery, their slots, and the Junction made from them.

use super::*;

impl App {
    /// A starting point from onboarding. "Start empty" is a New Junction;
    /// templates with slots ask for them first (board 49, B22). Juncd
    /// starts at login from then on (F9, on by default after onboarding).
    pub fn template(&mut self, id: &str) {
        if id == "start-empty" {
            self.new_junction();
            self.finish_onboarding();
            self.actions.send(Command::Service(Some(true)));
            return;
        }
        if id == "cable" {
            // A Cable is two apps: the New Cable draft asks for them.
            self.finish_onboarding();
            self.actions.send(Command::Service(Some(true)));
            self.new_cable();
            return;
        }
        let Some(preset) = junc_core::preset::builtin(id) else {
            return;
        };
        self.open_form(id, preset);
    }

    /// Board 49's form for `preset`, titled by template id or name.
    pub(super) fn open_form(&mut self, title: &str, preset: junc_core::preset::Preset) {
        let from_picker = self.onboarding.is_none().then_some(self.tpl_presets_only);
        self.form = Some(SlotForm {
            from_picker,
            template: title.to_owned(),
            filled: vec![None; preset.header.slot.len()],
            preset,
            picking: None,
            rows: Vec::new(),
        });
        self.set_step(Some(Step::Slots));
        self.show_slots();
    }

    /// Board 48: the built-in templates and the presets in the presets
    /// folder (`presets_only`: those alone, for Import preset…).
    pub fn open_templates(&mut self, presets_only: bool) {
        let mut rows: Vec<TplRow> = Vec::new();
        if !presets_only {
            rows.extend(
                TEMPLATES
                    .iter()
                    .map(|(id, glyph)| TplRow::Builtin((*id).to_owned(), glyph)),
            );
        }
        let mut presets: Vec<PathBuf> = std::fs::read_dir(self.presets_dir())
            .map(|d| {
                d.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "toml"))
                    .collect()
            })
            .unwrap_or_default();
        presets.sort();
        rows.extend(presets.into_iter().map(TplRow::Preset));
        self.tpl_rows = rows;
        self.tpl_presets_only = presets_only;
        if let Some(w) = self.window.upgrade() {
            let view = w.global::<View>();
            view.set_tpl_search("".into());
            view.set_tpl_cursor(0);
            view.set_tpl_open(true);
        }
        self.show_templates("");
    }

    pub(super) fn show_templates(&mut self, search: &str) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let words = w.global::<Words>();
        let search = search.to_lowercase();
        self.tpl_shown = (0..self.tpl_rows.len())
            .filter(|&i| {
                self.tpl_rows[i]
                    .name(&words)
                    .to_lowercase()
                    .contains(&search)
            })
            .collect();
        let mut last = None;
        let items: Vec<ui::PickerItem> = self
            .tpl_shown
            .iter()
            .map(|&i| {
                let r = &self.tpl_rows[i];
                let group = matches!(r, TplRow::Preset(_));
                let caption = if last == Some(group) {
                    SharedString::new()
                } else {
                    last = Some(group);
                    if group {
                        words.invoke_your_presets()
                    } else {
                        words.invoke_built_in()
                    }
                };
                ui::PickerItem {
                    group: caption,
                    text: r.name(&words).into(),
                    detail: if group {
                        words.invoke_preset_word()
                    } else {
                        SharedString::new()
                    },
                    icon: match r {
                        TplRow::Builtin(_, glyph) => (*glyph).into(),
                        TplRow::Preset(_) => ui::paths::IMP.into(),
                    },
                    ..ui::PickerItem::default()
                }
            })
            .collect();
        w.global::<View>()
            .set_tpl_items(ModelRc::new(VecModel::from(items)));
    }

    /// Board 48: a template starts as onboarding's would; a preset with
    /// slots asks for them, else it is added as it is.
    pub(super) fn tpl_picked(&mut self, i: i32) {
        let Some(row) = usize::try_from(i)
            .ok()
            .and_then(|i| self.tpl_shown.get(i))
            .and_then(|&i| self.tpl_rows.get(i))
            .cloned()
        else {
            return;
        };
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_tpl_open(false);
        }
        match row {
            TplRow::Builtin(id, _) => self.template(&id),
            TplRow::Preset(path) => {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let file = path
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let Ok(loaded) = junc_core::preset::load(&text, &file) else {
                    return;
                };
                let preset = loaded.preset;
                if preset.header.slot.is_empty() {
                    self.creating = Some(
                        self.sidebar
                            .junctions
                            .iter()
                            .map(|r| r.id.clone())
                            .collect(),
                    );
                    self.actions.send(Command::Edit {
                        junction: String::new(),
                        edit: Edit::AddJunction(Box::new(preset.junction)),
                    });
                } else {
                    let name = preset.header.name.clone();
                    self.open_form(&name, preset);
                }
            }
        }
    }

    /// Board 49's Back: to where the form was opened from, the template
    /// picker or onboarding's starting points.
    pub fn slots_back(&mut self) {
        let from = self.form.take().and_then(|f| f.from_picker);
        match from {
            Some(presets_only) => {
                self.set_step(None);
                self.open_templates(presets_only);
            }
            None => self.set_step(Some(Step::Templates)),
        }
    }

    /// Board 49: the slots and what fills them.
    pub(super) fn show_slots(&mut self) {
        let (Some(f), Some(w)) = (&self.form, self.window.upgrade()) else {
            return;
        };
        let words = w.global::<Words>();
        let items: Vec<ui::SlotItem> = f
            .preset
            .header
            .slot
            .iter()
            .zip(&f.filled)
            .map(|(s, fill)| ui::SlotItem {
                label: slot_label(&s.id).into(),
                detail: words.invoke_slot_kind(s.kind.as_str().into()),
                value: fill
                    .as_ref()
                    .map(|(_, label)| label.as_str())
                    .unwrap_or_default()
                    .into(),
                app: s.kind == junc_core::preset::SlotKind::App,
                icon: ui::glyph(slot_icon(
                    s.kind,
                    fill.as_ref().map(|(value, _)| value.as_str()),
                    fill.as_ref().map_or("", |(_, label)| label.as_str()),
                ))
                .into(),
            })
            .collect();
        let view = w.global::<View>();
        view.set_slot_template(f.template.as_str().into());
        view.set_slot_ready(f.filled.iter().all(Option::is_some));
        view.set_slot_items(ModelRc::new(VecModel::from(items)));
    }

    /// Board 49: the picker of what can fill slot `i`.
    pub fn pick_slot(&mut self, i: i32) {
        let Some(d) = self.describe.clone() else {
            return;
        };
        let Some(f) = self.form.as_mut() else { return };
        let Some(slot) = usize::try_from(i)
            .ok()
            .and_then(|i| f.preset.header.slot.get(i))
        else {
            return;
        };
        f.rows = slot_choices(&d, slot.kind);
        f.picking = usize::try_from(i).ok();
        if let Some(w) = self.window.upgrade() {
            let words = w.global::<Words>();
            let items: Vec<ui::PickerItem> = f
                .rows
                .iter()
                .enumerate()
                .map(|(k, (value, label, icon))| ui::PickerItem {
                    group: if k == 0 {
                        words.invoke_slot_group(slot.kind.as_str().into())
                    } else {
                        SharedString::new()
                    },
                    text: if value == "default" {
                        words.invoke_default_output()
                    } else {
                        label.as_str().into()
                    },
                    icon: ui::glyph(*icon).into(),
                    ..ui::PickerItem::default()
                })
                .collect();
            let view = w.global::<View>();
            view.set_slot_picker_items(ModelRc::new(VecModel::from(items)));
            view.set_slot_picker_cursor(0);
            view.set_slot_picking(i);
            view.set_slot_picker_open(true);
        }
    }

    /// A choice for the slot being picked.
    pub fn slot_chosen(&mut self, i: i32) {
        let Some(f) = self.form.as_mut() else { return };
        if let (Some(slot), Some((value, label, _))) = (
            f.picking.take(),
            usize::try_from(i).ok().and_then(|i| f.rows.get(i)).cloned(),
        ) && let Some(cell) = f.filled.get_mut(slot)
        {
            let label = match (label.is_empty(), self.window.upgrade()) {
                (true, Some(w)) => w.global::<Words>().invoke_default_output().to_string(),
                _ => label,
            };
            *cell = Some((value, label));
        }
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_slot_picker_open(false);
        }
        self.show_slots();
    }

    /// Board 49's Create: the template filled in becomes a Junction,
    /// selected when juncd shows it.
    pub(super) fn create_from_slots(&mut self) {
        let Some(f) = self.form.take() else { return };
        let fills: BTreeMap<String, junc_core::preset::Fill> = f
            .preset
            .header
            .slot
            .iter()
            .zip(f.filled)
            .filter_map(|(s, fill)| {
                let (value, label) = fill?;
                Some((
                    s.id.clone(),
                    junc_core::preset::Fill {
                        value,
                        label: Some(label),
                    },
                ))
            })
            .collect();
        let Ok(j) = f.preset.fill(&fills) else {
            self.form = None;
            return;
        };
        self.creating = Some(
            self.sidebar
                .junctions
                .iter()
                .map(|r| r.id.clone())
                .collect(),
        );
        self.actions.send(Command::Edit {
            junction: String::new(),
            edit: Edit::AddJunction(Box::new(j)),
        });
        self.finish_onboarding();
        self.actions.send(Command::Service(Some(true)));
    }
}
