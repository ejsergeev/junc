// SPDX-License-Identifier: GPL-3.0-or-later

//! Text for people. Every sentence goes through the l10n functions; tables
//! are aligned by character count.

use junc_ipc::ErrorBody;
use junc_ipc::view::{Describe, InputView, JunctionView, State};
use junc_l10n::{tr, trf, trn};
use std::fmt::Write;

fn state(s: State) -> String {
    match s {
        State::Active => tr("active"),
        State::Waiting => tr("waiting"),
        State::Disabled => tr("off"),
        State::Unknown => tr("unknown"),
    }
    .into_owned()
}

fn role(j: &JunctionView) -> String {
    match j.default {
        junc_core::model::DefaultRole::None => String::new(),
        junc_core::model::DefaultRole::Input => tr("default input").into_owned(),
        junc_core::model::DefaultRole::Output => tr("default output").into_owned(),
    }
}

/// Rows as aligned columns, two spaces apart.
fn table(rows: &[Vec<String>]) -> String {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let width: Vec<usize> = (0..cols)
        .map(|c| {
            rows.iter()
                .filter_map(|r| r.get(c))
                .map(|s| s.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let mut out = String::new();
    for r in rows {
        let mut line = String::new();
        for (c, cell) in r.iter().enumerate() {
            line.push_str(cell);
            if c + 1 < r.len() {
                line.push_str(&" ".repeat(width[c] - cell.chars().count() + 2));
            }
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// `junc list`.
pub fn list(d: &Describe) -> String {
    if d.junctions.is_empty() {
        return tr("No Junctions yet. Create one: junc create junction \"Zoom Mic\"").into_owned();
    }
    let mut rows = vec![vec![
        tr("NAME").into_owned(),
        tr("ID").into_owned(),
        tr("STATUS").into_owned(),
        tr("INPUTS").into_owned(),
        tr("DEFAULT").into_owned(),
    ]];
    for j in &d.junctions {
        let active = j
            .inputs
            .iter()
            .filter(|i| i.status == State::Active)
            .count();
        rows.push(vec![
            j.name.clone(),
            j.id.clone(),
            if j.enabled {
                state(j.status)
            } else {
                state(State::Disabled)
            },
            format!("{active}/{}", j.inputs.len()),
            role(j),
        ]);
    }
    let mut out = table(&rows);
    out.push_str(&config_error_note(d));
    out
}

/// One line under `list` and `status NAME` while the file on disk is
/// broken: what is shown is the last good config, not the file.
pub fn config_error_note(d: &Describe) -> String {
    if d.config_error.is_empty() {
        return String::new();
    }
    let mut out =
        tr("The config file has errors; the last good config is in use. See: junc status")
            .into_owned();
    out.push('\n');
    out
}

/// `junc status` without a name.
pub fn daemon(d: &Describe) -> String {
    let mut out = trf(
        "juncd {v}: {state}, config revision {rev}, {count}.",
        &[
            ("v", &d.daemon_version),
            ("state", &d.state),
            ("rev", &d.revision),
            (
                "count",
                &trn(
                    "{n} Junction",
                    "{n} Junctions",
                    d.junctions.len() as u64,
                    &[],
                ),
            ),
        ],
    );
    out.push('\n');
    let _ = writeln!(
        out,
        "{}",
        trf("Config: {file}", &[("file", &d.config_file)])
    );
    if !d.capture_apps.is_empty() {
        let _ = writeln!(
            out,
            "{}",
            trf("Capturing: {apps}", &[("apps", &d.capture_apps.join(", "))])
        );
    }
    for e in &d.config_error {
        let at = e
            .location
            .as_ref()
            .map(|l| format!("{}:{}:{}: ", l.file, l.line, l.column))
            .unwrap_or_default();
        let _ = writeln!(out, "{at}{} [{}]", e.message, e.code);
        if let Some(h) = &e.hint {
            let _ = writeln!(out, "  {}", trf("hint: {h}", &[("h", h)]));
        }
    }
    out
}

fn source(i: &InputView) -> String {
    let m = &i.matcher;
    let (kind, value) = if let Some(v) = m
        .binary
        .as_ref()
        .or(m.app.as_ref())
        .or(m.node.as_ref())
        .or(m.role.as_ref())
    {
        (tr("app"), v)
    } else if let Some(v) = &m.device {
        (tr("device"), v)
    } else if let Some(v) = &m.monitor {
        (tr("monitor"), v)
    } else if let Some(v) = &m.junction {
        (tr("Junction"), v)
    } else {
        return String::new();
    };
    format!("{kind} {value}")
}

fn pairs(links: &[[u8; 2]]) -> String {
    links
        .iter()
        .map(|[a, b]| format!("{a}→{b}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `junc status NAME`.
pub fn junction(j: &JunctionView) -> String {
    let mut out = String::new();
    let st = if j.enabled {
        state(j.status)
    } else {
        state(State::Disabled)
    };
    let _ = writeln!(out, "{} ({}): {st}", j.name, j.id);
    let mut facts = vec![
        trf("volume {p}%", &[("p", &j.volume)]),
        trn(
            "{n} Bus channel",
            "{n} Bus channels",
            u64::from(j.channels),
            &[],
        ),
        trf("node {node}", &[("node", &j.node)]),
    ];
    let r = role(j);
    if !r.is_empty() {
        facts.insert(0, r);
    }
    let _ = writeln!(out, "  {}", facts.join(", "));
    if let Some(to) = &j.cable_to {
        let shown = to
            .app
            .as_ref()
            .or(to.binary.as_ref())
            .or(to.node.as_ref())
            .cloned()
            .unwrap_or_default();
        let shown = on_inputs(shown, to);
        let st = j.cable_target.map_or_else(String::new, state);
        let _ = writeln!(
            out,
            "  {}",
            trf("Delivers to {app}: {st}", &[("app", &shown), ("st", &st)])
        );
    }
    if !j.mic_for.is_empty() {
        let _ = writeln!(out, "  {}", tr("Microphone of:"));
        let rows: Vec<Vec<String>> = j
            .mic_for
            .iter()
            .map(|m| {
                let shown = m
                    .matcher
                    .app
                    .as_ref()
                    .or(m.matcher.binary.as_ref())
                    .cloned()
                    .unwrap_or_default();
                let shown = on_inputs(shown, &m.matcher);
                vec![format!("    {shown}"), state(m.status)]
            })
            .collect();
        out.push_str(&table(&rows));
    }
    if !j.inputs.is_empty() {
        let _ = writeln!(out, "  {}", tr("Inputs:"));
        let rows: Vec<Vec<String>> = j
            .inputs
            .iter()
            .map(|i| {
                vec![
                    format!("    {}", i.id),
                    source(i),
                    state(i.status),
                    format!("{}%", i.volume),
                    pairs(&i.links),
                ]
            })
            .collect();
        out.push_str(&table(&rows));
        // V13: an app that plays into the Junction and records from it
        // hears itself (a call fed back into itself, B30).
        for i in j.inputs.iter().filter(|i| i.feedback) {
            let _ = writeln!(
                out,
                "  {}",
                trf(
                    "! {input} feeds back: the app also records from this Junction",
                    &[("input", &i.id)]
                )
            );
        }
    }
    if !j.recorded_by.is_empty() {
        let _ = writeln!(out, "  {}", tr("Recorded by:"));
        let rows: Vec<Vec<String>> = j
            .recorded_by
            .iter()
            .map(|r| vec![format!("    {}", r.app), r.node.clone()])
            .collect();
        out.push_str(&table(&rows));
    }
    if !j.listens.is_empty() {
        let _ = writeln!(out, "  {}", tr("Listen:"));
        let rows: Vec<Vec<String>> = j
            .listens
            .iter()
            .map(|l| {
                vec![
                    format!("    {}", l.id),
                    l.target.clone(),
                    state(l.status),
                    format!("{}%", l.volume),
                    pairs(&l.links),
                ]
            })
            .collect();
        out.push_str(&table(&rows));
    }
    out
}

/// An error for stderr: what, where, how to fix.
pub fn error(e: &ErrorBody) -> String {
    let mut out = format!("junc: {}\n", e.message);
    if let Some(l) = e.diagnostics.first().and_then(|d| d.location.as_ref()) {
        let _ = writeln!(
            out,
            "  {}",
            trf(
                "at {file}:{line}:{col}",
                &[("file", &l.file), ("line", &l.line), ("col", &l.column)]
            )
        );
    }
    for d in e.diagnostics.iter().skip(1) {
        let _ = writeln!(out, "  {}", d.message);
    }
    if let Some(h) = &e.hint {
        let _ = writeln!(out, "  {}", trf("hint: {h}", &[("h", h)]));
    }
    out
}

/// One diagnostic: where, what, how to fix.
pub fn diag(d: &junc_ipc::view::Diag) -> String {
    let at = d
        .location
        .as_ref()
        .map(|l| format!("{}:{}:{}: ", l.file, l.line, l.column))
        .unwrap_or_default();
    let mut out = format!("{at}{}: {} [{}]", d.severity, d.message, d.code);
    if let Some(h) = &d.hint {
        out.push_str("\n  ");
        out.push_str(&trf("hint: {h}", &[("h", h)]));
    }
    out
}

/// A plan from `apply`.
pub fn plan(p: &junc_ipc::plan::PlanView, dry_run: bool) -> String {
    let mut out = if dry_run {
        tr("Dry run; nothing was changed. Applying would:").into_owned()
    } else {
        tr("Applied:").into_owned()
    };
    for s in &p.summary {
        let _ = write!(out, "\n  • {s}");
    }
    if !p.actions.is_empty() {
        out.push('\n');
        out.push_str(&trn(
            "{n} graph action in the first step",
            "{n} graph actions in the first step",
            p.actions.len() as u64,
            &[],
        ));
        if !p.complete {
            out.push_str(&tr("; links follow once the new nodes exist"));
        }
        out.push('.');
    }
    out
}

/// `junc doctor`.
pub fn doctor(checks: &[crate::doctor::Check]) -> String {
    use crate::doctor::Status;
    let rows: Vec<Vec<String>> = checks
        .iter()
        .map(|c| {
            let mark = match c.status {
                Status::Ok => "✓",
                Status::Warn => "!",
                Status::Missing | Status::Down => "✗",
            };
            vec![format!("{mark} {}", c.id), c.detail.clone()]
        })
        .collect();
    let table = table(&rows);
    let mut out = String::new();
    for (line, c) in table.lines().zip(checks) {
        out.push_str(line);
        out.push('\n');
        if let Some(f) = &c.fix
            && c.status != Status::Ok
        {
            let _ = writeln!(out, "    {}", trf("fix: {f}", &[("f", f)]));
        }
    }
    out
}

/// `junc skill`.
pub fn skill(entries: &[crate::skill::Entry]) -> String {
    use crate::skill::State;
    if entries.is_empty() {
        return tr("No agent skills folders found (~/.claude/skills, ~/.codex/skills, …).")
            .into_owned();
    }
    let rows: Vec<Vec<String>> = entries
        .iter()
        .map(|e| {
            let st = match e.state {
                State::Linked => tr("linked"),
                State::Missing => tr("not linked"),
                State::UsersOwn => tr("your own junc, kept"),
            };
            vec![e.folder.display().to_string(), st.into_owned()]
        })
        .collect();
    table(&rows)
}

/// `junc omarchy status|install|uninstall`.
pub fn omarchy(st: &crate::omarchy::Status) -> String {
    let menu = if st.menu {
        tr("on")
    } else {
        tr("not installed")
    };
    let icons = if st.icons {
        tr("on")
    } else {
        tr("not installed")
    };
    let mut out = table(&[
        vec![tr("Menu row").into_owned(), menu.into_owned()],
        vec![
            tr("Icon in Omarchy's icon sets").into_owned(),
            icons.into_owned(),
        ],
    ]);
    if st.menu {
        out.push('\n');
        out.push_str(&trf(
            "Tip: bind {key} to junc-gui in ~/.config/hypr/bindings.lua to open JUNC from anywhere.",
            &[("key", &st.keybinding)],
        ));
    }
    out
}

/// One line per importable setup (`junc import scan`).
pub fn importable(i: &junc_core::import::Importable) -> String {
    let show = |m: &junc_core::model::Match| {
        m.binary
            .clone()
            .or_else(|| m.app.clone())
            .or_else(|| m.device.clone())
            .or_else(|| m.monitor.as_ref().map(|s| format!("{s} (monitor)")))
            .unwrap_or_default()
    };
    let mut parts = vec![format!(
        "{}  {} · {} · {} ch",
        i.id,
        i.kind.replace('_', "-"),
        i.origin,
        i.channels
    )];
    if !i.inputs.is_empty() {
        parts.push(trf(
            "from {list}",
            &[(
                "list",
                &i.inputs.iter().map(show).collect::<Vec<_>>().join(", "),
            )],
        ));
    }
    if !i.listens.is_empty() {
        parts.push(trf("to {list}", &[("list", &i.listens.join(", "))]));
    }
    if !i.recorded_by.is_empty() {
        parts.push(trf(
            "recorded by {list}",
            &[(
                "list",
                &i.recorded_by
                    .iter()
                    .map(show)
                    .collect::<Vec<_>>()
                    .join(", "),
            )],
        ));
    }
    parts.push(trf("suggested: {kind}", &[("kind", &i.suggested)]));
    parts.join(" · ")
}

/// "REAPER on inputs 5, 6" for a JACK app given its inputs; else the name.
fn on_inputs(shown: String, m: &junc_core::model::Match) -> String {
    match &m.inputs {
        Some(inputs) => {
            let list: Vec<String> = inputs.iter().map(u8::to_string).collect();
            trf(
                "{app} on inputs {inputs}",
                &[("app", &shown), ("inputs", &list.join(", "))],
            )
        }
        None => shown,
    }
}
