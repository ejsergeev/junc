// SPDX-License-Identifier: GPL-3.0-or-later

//! The command palette (design board 51, Spec "Command palette"): Ctrl+K
//! lists every command that can be run now, each row with its shortcut
//! (owner, 2026-12-01: all of them, not only the common ones), typing
//! filters, Enter runs. It is the one place every shortcut is listed, so the
//! rest of the window shows none; `?` opens it as the full sheet, which adds
//! the navigation keys.

use crate::ui::paths;

/// What a row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    AddInput,
    AddBus,
    AddListen,
    Rename,
    /// Turn the selected Junction or Cable off (or back on).
    Toggle,
    Delete,
    Duplicate,
    Export,
    NewJunction,
    NewCable,
    /// New › From template….
    FromTemplate,
    Import,
    /// Make the selected Junction the default input, or stop that.
    DefaultInput,
    /// Make the selected Junction the default output, or stop that.
    DefaultOutput,
    /// Settings › System check.
    Checks,
    /// Settings › Copy bug report.
    Report,
    /// Show or hide the Listen column.
    Listen,
    Settings,
    /// A row of the sheet that only names a key (Tab, arrows…).
    Key,
}

/// The palette's groups, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// The selected Junction or Cable.
    This,
    /// JUNC itself.
    Junc,
    /// The sheet's navigation keys.
    Keyboard,
}

/// One row: what it runs, its words' id (see `Words.palette-label`), its
/// key and its icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub cmd: Cmd,
    pub group: Group,
    pub label: &'static str,
    pub key: &'static str,
    pub icon: &'static str,
}

/// What is selected and shown, which decides the rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Context {
    /// A Junction or Cable is selected.
    pub selected: bool,
    /// It is a Cable (no Inputs, Bus or Listen).
    pub cable: bool,
    /// It is on.
    pub on: bool,
    /// It has Listen outputs, so the column can be shown or hidden.
    pub listen: bool,
    /// The Listen column is shown.
    pub listen_shown: bool,
}

const fn row(
    cmd: Cmd,
    group: Group,
    label: &'static str,
    key: &'static str,
    icon: &'static str,
) -> Row {
    Row {
        cmd,
        group,
        label,
        key,
        icon,
    }
}

/// The rows for `c`; `sheet` adds the navigation keys.
pub fn rows(c: Context, sheet: bool) -> Vec<Row> {
    use Cmd::*;
    use Group::*;
    let mut r = Vec::new();
    if c.selected {
        if !c.cable {
            r.push(row(AddInput, This, "add-input", "Ctrl+N", paths::PLUS));
            r.push(row(AddBus, This, "add-bus", "Ctrl+Shift+N", paths::PLUS));
            r.push(row(AddListen, This, "add-listen", "Ctrl+M", paths::SPEAKER));
        }
        r.push(row(Rename, This, "rename", "F2", paths::PENCIL));
        r.push(row(
            Toggle,
            This,
            if c.on { "turn-off" } else { "turn-on" },
            "Space",
            paths::DASH,
        ));
        r.push(row(Duplicate, This, "duplicate", "Ctrl+D", paths::COPY));
        if !c.cable {
            r.push(row(Export, This, "export", "Ctrl+E", paths::LOG));
            r.push(row(DefaultInput, This, "default-input", "", paths::MIC));
            r.push(row(
                DefaultOutput,
                This,
                "default-output",
                "",
                paths::SPEAKER,
            ));
        }
        r.push(row(Delete, This, "delete", "Ctrl+Delete", paths::TRASH));
    }
    r.push(row(
        NewJunction,
        Junc,
        "new-junction",
        "Ctrl+Shift+J",
        paths::PLUS,
    ));
    r.push(row(
        NewCable,
        Junc,
        "new-cable",
        "Ctrl+Shift+K",
        paths::THRU,
    ));
    r.push(row(
        FromTemplate,
        Junc,
        "from-template",
        "",
        paths::TEMPLATE,
    ));
    r.push(row(Import, Junc, "import", "Ctrl+I", paths::IMP));
    if c.selected && !c.cable && c.listen {
        let label = if c.listen_shown {
            "hide-listen"
        } else {
            "show-listen"
        };
        r.push(row(Listen, Junc, label, "Ctrl+Shift+M", paths::EYE));
    }
    r.push(row(Settings, Junc, "settings", "Ctrl+,", paths::GEAR));
    r.push(row(Checks, Junc, "checks", "", paths::CHECK));
    r.push(row(Report, Junc, "report", "", paths::LOG));
    if sheet {
        for (label, key) in [
            ("commands", "Ctrl+K"),
            ("move-columns", "Tab"),
            ("move-around", "↑ ↓ ← →"),
            ("toggle", "Space"),
            ("start-link", "Enter"),
            ("unlink", "Del"),
            ("switch", "Ctrl+1…9"),
            ("undo", "Ctrl+Z"),
            ("every-shortcut", "?"),
        ] {
            r.push(row(Key, Keyboard, label, key, ""));
        }
    }
    r
}

/// The indices of `labels` (the rows' words, translated) that match
/// `query`: every word of it is in the row's words or its key, ignoring
/// case. An empty query keeps all.
pub fn filter(rows: &[Row], labels: &[String], query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    rows.iter()
        .zip(labels)
        .enumerate()
        .filter(|(_, (r, l))| {
            let hay = format!("{} {}", l.to_lowercase(), r.key.to_lowercase());
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .map(|(i, _)| i)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(r: &[Row]) -> Vec<&'static str> {
        r.iter().map(|r| r.label).collect()
    }

    #[test]
    fn a_junction_gets_the_design_rows_in_order() {
        let c = Context {
            selected: true,
            on: true,
            ..Context::default()
        };
        assert_eq!(
            labels(&rows(c, false)),
            [
                "add-input",
                "add-bus",
                "add-listen",
                "rename",
                "turn-off",
                "duplicate",
                "export",
                "default-input",
                "default-output",
                "delete",
                "new-junction",
                "new-cable",
                "from-template",
                "import",
                "settings",
                "checks",
                "report"
            ]
        );
        let shown = Context {
            listen: true,
            listen_shown: true,
            ..c
        };
        assert!(labels(&rows(shown, false)).contains(&"hide-listen"));
    }

    #[test]
    fn a_cable_and_nothing_selected_drop_what_does_not_apply() {
        let cable = Context {
            selected: true,
            cable: true,
            on: false,
            listen: true,
            ..Context::default()
        };
        assert_eq!(
            labels(&rows(cable, false)),
            [
                "rename",
                "turn-on",
                "duplicate",
                "delete",
                "new-junction",
                "new-cable",
                "from-template",
                "import",
                "settings",
                "checks",
                "report"
            ]
        );
        assert_eq!(
            labels(&rows(Context::default(), false)),
            [
                "new-junction",
                "new-cable",
                "from-template",
                "import",
                "settings",
                "checks",
                "report"
            ]
        );
    }

    #[test]
    fn the_sheet_adds_the_keys() {
        let c = Context {
            selected: true,
            on: true,
            ..Context::default()
        };
        let all = rows(c, true);
        assert_eq!(all.len() - rows(c, false).len(), 9, "the keys alone");
        let keys: Vec<&str> = all
            .iter()
            .filter(|r| r.group == Group::Keyboard)
            .map(|r| r.key)
            .collect();
        assert!(keys.contains(&"Tab") && keys.contains(&"?"));
    }

    #[test]
    fn typing_filters_by_words_and_keys() {
        let r = rows(
            Context {
                selected: true,
                on: true,
                ..Context::default()
            },
            false,
        );
        let l: Vec<String> = r.iter().map(|r| r.label.replace('-', " ")).collect();
        let names =
            |q: &str| -> Vec<&str> { filter(&r, &l, q).into_iter().map(|i| r[i].label).collect() };
        assert_eq!(names("ADD list"), ["add-listen"]);
        assert_eq!(names("f2"), ["rename"]);
        assert_eq!(names("").len(), r.len());
        assert!(names("nothing like it").is_empty());
    }
}
