// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings, notices, Doctor, the report, export and config errors.

use super::*;

impl App {
    /// Board 25: Settings in the main area; Start at login is asked
    /// of systemd.
    pub fn open_settings(&mut self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        self.close_picker();
        let view = w.global::<View>();
        view.set_service_known(false);
        view.set_settings_open(true);
        self.actions.send(Command::Service(None));
    }

    /// A `Notice` from juncd: a link another tool removed (board 39), a
    /// default put back (board 38); others are not shown.
    pub fn notice(&mut self, kind: &str, body: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
            return;
        };
        let text = |k: &str| {
            v.get(k)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        match kind {
            "link_overridden" => {
                if let (Some(j), Some(r)) = (text("junction"), text("ref"))
                    && !self.overridden.contains(&(j.clone(), r.clone()))
                {
                    self.overridden.push((j, r));
                }
                self.refresh();
            }
            "default_restored" => {
                let Some(w) = self.window.upgrade() else {
                    return;
                };
                let role = text("kind").unwrap_or_default();
                let device = text("to").map(|node| {
                    self.describe
                        .as_ref()
                        .and_then(|d| d.candidates.iter().find(|c| c.node == node))
                        .map_or(node.clone(), |c| c.description.clone())
                });
                let words = w.global::<Words>();
                let device = device.unwrap_or_default();
                let message = if role == "output" {
                    words.invoke_default_output_restored(device.into())
                } else {
                    words.invoke_default_input_restored(device.into())
                };
                // Undo when the Junction that held it is still there.
                self.undo = self
                    .holders
                    .get(&role)
                    .filter(|id| self.sidebar.junctions.iter().any(|r| &&r.id == id))
                    .map(|id| (id.clone(), role.clone()));
                let view = w.global::<View>();
                view.set_toast_undo(self.undo.is_some());
                view.set_toast_news("".into());
                view.set_toast(message);
            }
            _ => {}
        }
    }

    /// Board 38's Undo: the Junction on again and the default again.
    pub(super) fn undo_default(&mut self) {
        let Some((id, role)) = self.undo.take() else {
            return;
        };
        if let Some(row) = self.sidebar.junctions.iter().find(|r| r.id == id) {
            if !row.enabled {
                self.actions.send(Command::Enabled {
                    path: row.path.clone(),
                    on: true,
                });
            }
            self.actions.send(Command::SetDefault {
                path: row.path.clone(),
                role,
            });
        }
        if let Some(w) = self.window.upgrade() {
            w.global::<View>().set_toast("".into());
        }
    }

    /// Board 39: put the selected Junction's removed link back, or leave
    /// it removed (also after restarts).
    pub(super) fn resolve_link(&mut self, action: &str) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let Some(i) = self.overridden.iter().position(|(j, _)| *j == id) else {
            return;
        };
        let (junction, reference) = self.overridden.remove(i);
        self.actions.send(Command::ResolveLink {
            junction,
            reference,
            action: action.to_owned(),
        });
        self.refresh();
    }

    /// Board 43: juncd's version changed since the window last saw it
    /// (kept in the GUI's state file): a toast says so, with the release
    /// notes. The first version seen is only remembered.
    pub(super) fn check_updated(&mut self, version: &str) {
        let Some(file) = self.state_file.clone() else {
            return;
        };
        let seen = onboarding::text(&file, "daemon_version");
        if seen.as_deref() == Some(version) {
            return;
        }
        if let Err(e) = onboarding::set_text(&file, "daemon_version", Some(version)) {
            eprintln!("junc-gui: {}: {e}", file.display());
        }
        if seen.is_some() {
            self.show_updated(version);
        }
    }

    /// Board 43's toast for `version`.
    pub fn show_updated(&mut self, version: &str) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        self.undo = None;
        let view = w.global::<View>();
        view.set_toast_undo(false);
        view.set_toast_news(
            format!("{}/releases/tag/v{version}", env!("CARGO_PKG_REPOSITORY")).into(),
        );
        view.set_toast(w.global::<Words>().invoke_updated(version.into()));
    }

    /// Presets from `dir` rather than the user's folder (scenarios).
    pub fn set_presets_dir(&mut self, dir: PathBuf) {
        self.presets = Some(dir);
    }

    /// Board 42: Settings › Run checks, every check of `junc doctor`.
    pub fn open_doctor(&mut self) {
        if let Some(w) = self.window.upgrade() {
            let view = w.global::<View>();
            view.set_doctor_checking(true);
            view.set_doctor_open(true);
        }
        self.actions.send(Command::Doctor);
    }

    /// What doctor found (board 42).
    pub fn set_findings(&mut self, rows: Vec<checks::Finding>) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let issues = rows.iter().filter(|r| r.state != "ok").count();
        let resampled = issues == 1
            && rows
                .iter()
                .any(|r| r.id == "rates" && r.state == "mismatch");
        let items: Vec<ui::FindingItem> = rows
            .into_iter()
            .map(|r| {
                let clock = (r.id == "clock" && r.state == "ok")
                    .then(|| checks::clock(&r.detail))
                    .flatten();
                ui::FindingItem {
                    id: r.id.into(),
                    state: r.state.into(),
                    quantum: clock.map_or(0, |c| i32::try_from(c.1).unwrap_or(0)),
                    khz: clock.map(|c| checks::khz(c.0)).unwrap_or_default().into(),
                    ms: clock.map_or(0, |(rate, q)| {
                        let ms = (u64::from(q) * 1000 + u64::from(rate) / 2) / u64::from(rate);
                        i32::try_from(ms).unwrap_or(0)
                    }),
                    detail: r.detail.into(),
                    fix: r.fix.into(),
                }
            })
            .collect();
        let view = w.global::<View>();
        view.set_doctor_resampled(resampled);
        view.set_doctor_issues(count(issues));
        view.set_doctor_items(ModelRc::new(VecModel::from(items)));
        view.set_doctor_checking(false);
    }

    /// Board 41: the bug report, from `junc doctor --bug-report`.
    pub fn open_report(&mut self) {
        if let Some(w) = self.window.upgrade() {
            let view = w.global::<View>();
            view.set_report_text("".into());
            view.set_report_open(true);
        }
        self.actions.send(Command::BugReport);
    }

    /// The report's text; the dialog previews its first lines.
    pub fn set_report(&mut self, text: String) {
        if let Some(w) = self.window.upgrade() {
            let preview: Vec<&str> = text
                .lines()
                .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
                .take(4)
                .collect();
            let view = w.global::<View>();
            view.set_report_preview(preview.join("\n").into());
            view.set_report_text(text.into());
        }
    }

    /// Board 41's Copy: the report on the clipboard.
    pub(super) fn report_copy(&mut self) {
        if let Some(w) = self.window.upgrade() {
            let view = w.global::<View>();
            self.actions
                .send(Command::Copy(view.get_report_text().to_string()));
            view.set_report_open(false);
        }
    }

    /// Board 41's Save to file…: `~/junc-bug-report.md`.
    pub(super) fn report_save(&mut self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let view = w.global::<View>();
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        self.actions.send(Command::Save {
            path: home.join("junc-bug-report.md").display().to_string(),
            text: view.get_report_text().to_string(),
        });
        view.set_report_open(false);
    }

    /// Where presets go: `$XDG_CONFIG_HOME/junc/presets`, else
    /// `~/.config/junc/presets`.
    pub(super) fn presets_dir(&self) -> PathBuf {
        if let Some(dir) = &self.presets {
            return dir.clone();
        }
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_default()
            .join("junc/presets")
    }

    /// Board 46: the selected Junction as a preset: what goes in, which
    /// parts are tied to this machine's devices, the file name.
    pub fn open_export(&mut self) {
        let (Some(w), Some(m), Some(d)) = (self.window.upgrade(), &self.main, &self.describe)
        else {
            return;
        };
        let Some(j) = d.junctions.iter().find(|j| j.id == m.id) else {
            return;
        };
        let words = w.global::<Words>();
        let names = |cards: &[main_view::Card]| -> String {
            cards
                .iter()
                .map(|c| c.title.clone())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let bus = m
            .bus
            .iter()
            .map(|g| {
                if g.channels.len() == 2 {
                    words.invoke_bus_pair(i32::from(g.first))
                } else {
                    words.invoke_bus_channel(i32::from(g.first))
                }
            })
            .reduce(|a, b| words.invoke_list_comma(a, b))
            .unwrap_or_default();
        let rows = vec![
            ui::ExportRow {
                title: words.invoke_export_inputs(),
                detail: names(&m.inputs).into(),
                device: j
                    .inputs
                    .iter()
                    .any(|i| i.matcher.device.is_some() || i.matcher.monitor.is_some()),
            },
            ui::ExportRow {
                title: words.invoke_export_bus(),
                detail: bus,
                device: false,
            },
            ui::ExportRow {
                title: words.invoke_export_links(),
                detail: words.invoke_export_links_detail(count(m.links.len())),
                device: false,
            },
            ui::ExportRow {
                title: words.invoke_export_listen(),
                detail: names(&m.listens).into(),
                device: j.listens.iter().any(|l| l.target != "default"),
            },
        ];
        let view = w.global::<View>();
        view.set_export_title(m.name.as_str().into());
        view.set_export_file(format!("{}.junc.toml", m.id).into());
        let dir = self.presets_dir();
        // Scenarios read presets from the fixtures but show the usual place.
        let shown = if self.presets.is_some() {
            "~/.config/junc/presets".to_owned()
        } else {
            std::env::var_os("HOME")
                .and_then(|h| {
                    dir.strip_prefix(&h)
                        .ok()
                        .map(|r| format!("~/{}", r.display()))
                })
                .unwrap_or_else(|| dir.display().to_string())
        };
        view.set_export_dir(shown.into());
        view.set_export_rows(ModelRc::new(VecModel::from(rows)));
        view.set_export_open(true);
    }

    /// Board 46's Export.
    pub(super) fn export_run(&mut self) {
        let (Some(w), Some(id)) = (self.window.upgrade(), self.selected.clone()) else {
            return;
        };
        let view = w.global::<View>();
        let file = view.get_export_file().trim().to_owned();
        view.set_export_open(false);
        if file.is_empty() || file.contains('/') {
            return;
        }
        let path = self.presets_dir().join(file).display().to_string();
        self.actions
            .send(Command::ExportPreset { junction: id, path });
    }

    /// What exporting a preset came to: a toast either way.
    pub fn exported(&mut self, result: Result<String, String>) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let words = w.global::<Words>();
        let view = w.global::<View>();
        self.undo = None;
        view.set_toast_undo(false);
        view.set_toast_news("".into());
        view.set_toast(match result {
            Ok(path) => {
                let shown = std::env::var_os("HOME")
                    .and_then(|h| {
                        std::path::Path::new(&path)
                            .strip_prefix(&h)
                            .ok()
                            .map(|r| format!("~/{}", r.display()))
                    })
                    .unwrap_or(path);
                words.invoke_exported_to(shown.into())
            }
            Err(e) => words.invoke_export_failed(e.into()),
        });
    }

    /// Board 47's banner: the config file's first error, unless dismissed.
    pub(super) fn config_error_text(&self, words: &Words) -> SharedString {
        let Some(e) = self.describe.as_ref().and_then(|d| d.config_error.first()) else {
            return SharedString::new();
        };
        let text = match &e.location {
            Some(l) => words.invoke_config_error_at(
                l.file.as_str().into(),
                i32::try_from(l.line).unwrap_or(0),
                e.message.as_str().into(),
            ),
            None => words.invoke_config_error(e.message.as_str().into()),
        };
        if self.dismissed_error.as_deref() == Some(text.as_str()) {
            return SharedString::new();
        }
        text
    }

    /// Board 47: hides the banner until another error comes.
    pub(super) fn dismiss_config_error(&mut self) {
        if let Some(w) = self.window.upgrade() {
            let view = w.global::<View>();
            self.dismissed_error = Some(view.get_config_error().to_string());
            view.set_config_error("".into());
        }
    }

    /// Board 47: the config file in the desktop's editor (`xdg-open`).
    pub(super) fn open_config(&self) {
        let Some(file) = self.describe.as_ref().map(|d| d.config_file.clone()) else {
            return;
        };
        let file = match (file.strip_prefix("~/"), std::env::var_os("HOME")) {
            (Some(rest), Some(home)) => {
                std::path::Path::new(&home).join(rest).display().to_string()
            }
            _ => file,
        };
        self.actions.send(Command::Open(file));
    }

    /// Board 39's banner text for the selected Junction, if a link of it
    /// waits for an answer.
    pub(super) fn overridden_text(&self, words: &Words) -> SharedString {
        let (Some(m), Some(id)) = (&self.main, &self.selected) else {
            return SharedString::new();
        };
        let Some((_, reference)) = self.overridden.iter().find(|(j, _)| j == id) else {
            return SharedString::new();
        };
        let Some((card, a, b)) = main_view::link_ends(m, reference) else {
            return SharedString::new();
        };
        let channel = |card: &str, ch: u8, cards: &[main_view::Card]| {
            let pos = cards
                .iter()
                .find(|c| c.title == card)
                .and_then(|c| c.channels.iter().find(|x| x.number == ch))
                .map(|x| x.position.to_string())
                .unwrap_or_default();
            words.invoke_input_channel(card.into(), i32::from(ch), pos.into())
        };
        if main_view::link_is_input(reference) {
            words.invoke_link_removed(
                channel(&card, a, &m.inputs),
                words.invoke_bus_channel(i32::from(b)),
            )
        } else {
            words.invoke_link_removed(
                words.invoke_bus_channel(i32::from(a)),
                channel(&card, b, &m.listens),
            )
        }
    }
}
