// SPDX-License-Identifier: GPL-3.0-or-later

//! `junc omarchy install|uninstall|status` (F21, architecture §10.4): put
//! JUNC into this user's Omarchy menu. It adds an "Audio routing · JUNC"
//! row under Setup to the user's menu extensions, marked so `uninstall`
//! removes it again; nothing of the user's own is touched. It never binds
//! a key: it suggests Super+Shift+J instead.

use crate::edit::Result;
use junc_ipc::ErrorBody;
use junc_l10n::{tr, trf};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The menu row's id: under Setup.
pub const MENU_ID: &str = "setup.junc";
/// The key JUNC suggests (free in Omarchy's defaults).
pub const KEYBINDING: &str = "Super+Shift+J";

const BEGIN: &str =
    "// junc: begin (added by `junc omarchy install`; `junc omarchy uninstall` removes it)";
const END: &str = "// junc: end";

/// `$XDG_CONFIG_HOME/omarchy`, else `~/.config/omarchy`.
pub fn omarchy_config(home: &Path) -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home.join(".config"), PathBuf::from)
        .join("omarchy")
}

/// Where JUNC stands in this user's Omarchy.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    /// The menu row is there.
    pub menu: bool,
    /// The shortcut JUNC suggests; never bound by JUNC.
    pub keybinding: &'static str,
}

fn menu_file(config: &Path) -> PathBuf {
    config.join("extensions/omarchy-menu.jsonc")
}

/// Current state; `config` is the Omarchy settings folder
/// ([`omarchy_config`]).
pub fn status(config: &Path) -> Status {
    let menu = std::fs::read_to_string(menu_file(config)).is_ok_and(|t| t.contains(BEGIN));
    Status {
        menu,
        keybinding: KEYBINDING,
    }
}

fn io(what: &Path, e: &std::io::Error) -> ErrorBody {
    ErrorBody::new(
        "E_OMARCHY",
        trf(
            "cannot change {f}: {e}",
            &[("f", &what.display()), ("e", e)],
        ),
        Some("Check the permissions of that folder."),
    )
}

/// The menu row, one JSONC member with a trailing comma (Omarchy's JSONC
/// takes trailing commas), between the markers.
fn menu_block(label: &str) -> String {
    let row = serde_json::json!({
        "icon": "\u{f062c}",
        "label": label,
        "when": "command -v junc-gui",
        "action": "uwsm-app -- junc-gui",
    });
    format!("  {BEGIN}\n  \"{MENU_ID}\": {row},\n  {END}\n")
}

/// `text` without our block (and nothing else changed).
fn without_block(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t == BEGIN {
            inside = true;
        } else if inside && t == END {
            inside = false;
        } else if !inside {
            out.push_str(line);
        }
    }
    out
}

/// `text` with our block right after the opening brace, so the user's
/// entries (with or without trailing commas) stay valid.
fn with_block(text: &str, label: &str) -> Option<String> {
    let clean = without_block(text);
    if clean.trim().is_empty() {
        return Some(format!("{{\n{}}}\n", menu_block(label)));
    }
    let mut out = String::with_capacity(clean.len() + 200);
    let mut done = false;
    for line in clean.split_inclusive('\n') {
        out.push_str(line);
        if !done && !line.trim_start().starts_with("//") && line.contains('{') {
            // Only a line that is just the opening brace is safe to split.
            if line.trim() != "{" {
                return None;
            }
            if !line.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&menu_block(label));
            done = true;
        }
    }
    done.then_some(out)
}

fn write_menu(menu: &Path, text: &str) -> Result<()> {
    if let Some(dir) = menu.parent() {
        std::fs::create_dir_all(dir).map_err(|e| io(dir, &e))?;
    }
    // Written whole and renamed, so the shell never reads half a file.
    let tmp = menu.with_extension("jsonc.junc-tmp");
    std::fs::write(&tmp, text).map_err(|e| io(menu, &e))?;
    std::fs::rename(&tmp, menu).map_err(|e| io(menu, &e))
}

/// Adds the menu row; idempotent. Re-running it rewrites the row in the
/// current language.
pub fn install(config: &Path) -> Result<Status> {
    if !config.is_dir() {
        return Err(ErrorBody::new(
            "E_OMARCHY",
            trf(
                "no Omarchy settings at {dir}",
                &[("dir", &config.display())],
            ),
            Some("This is for the Omarchy desktop; run it as the user who logs in to it."),
        ));
    }
    let menu = menu_file(config);
    let text = std::fs::read_to_string(&menu).unwrap_or_default();
    let label = tr("Audio routing · JUNC");
    let Some(next) = with_block(&text, &label) else {
        return Err(ErrorBody::new(
            "E_OMARCHY",
            trf(
                "cannot find where to add the menu row in {path}",
                &[("path", &menu.display())],
            ),
            Some("Put the opening { of that file on a line of its own, then run this again."),
        ));
    };
    if next != text {
        write_menu(&menu, &next)?;
    }
    Ok(status(config))
}

/// Removes the menu row; only JUNC's own lines.
pub fn uninstall(config: &Path) -> Result<Status> {
    let menu = menu_file(config);
    if let Ok(text) = std::fs::read_to_string(&menu) {
        let next = without_block(&text);
        if next != text {
            write_menu(&menu, &next)?;
        }
    }
    Ok(status(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    const USERS: &str = "{\n  // Extend the menu.\n  \"personal\": {\"icon\":\"\",\"label\":\"Personal\"},\n  \"personal.notes\": {\"label\":\"Notes\",\"action\":\"x\"}\n}\n";

    #[test]
    fn the_menu_row_goes_in_after_the_brace_and_comes_out_clean() {
        let added = with_block(USERS, "Audio routing · JUNC").expect("added");
        assert!(added.starts_with("{\n  // junc: begin"), "{added}");
        assert!(added.contains("\"setup.junc\": {"), "{added}");
        assert!(added.contains("Personal"), "the user's rows stay");
        // Idempotent, and a new language replaces the row.
        assert_eq!(
            with_block(&added, "Audio routing · JUNC").as_deref(),
            Some(added.as_str())
        );
        let ru = with_block(&added, "Маршрутизация звука · JUNC").expect("ru");
        assert_eq!(ru.matches("junc: begin").count(), 1);
        assert!(ru.contains("Маршрутизация"));
        assert_eq!(without_block(&ru), USERS);
        // A missing or empty file gets a whole object.
        assert_eq!(
            with_block("", "L").expect("new"),
            format!("{{\n{}}}\n", menu_block("L"))
        );
        // A brace sharing its line with a row is not split.
        assert_eq!(with_block("{ \"a\": {} }\n", "L"), None);
    }

    #[test]
    fn the_row_is_valid_json_once_comments_and_the_trailing_comma_go() {
        let added = with_block(USERS, "Audio routing · JUNC").expect("added");
        let json: String = added
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let v: serde_json::Value = serde_json::from_str(&json).expect("json");
        assert_eq!(v["setup.junc"]["action"], "uwsm-app -- junc-gui");
        assert_eq!(v["setup.junc"]["when"], "command -v junc-gui");
    }

    #[test]
    fn install_adds_the_row_and_uninstall_removes_only_ours() {
        let home = std::env::temp_dir().join(format!("junc-omarchy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        // Always a folder of the test's own: never the settings of whoever
        // runs it.
        let cfg = home.join(".config/omarchy");

        // Not an Omarchy user: nothing is created.
        assert!(install(&cfg).is_err());
        assert!(!cfg.exists());

        std::fs::create_dir_all(cfg.join("extensions")).expect("omarchy");
        std::fs::write(menu_file(&cfg), USERS).expect("menu");
        assert!(install(&cfg).expect("install").menu);
        assert!(install(&cfg).expect("again").menu);
        assert!(!uninstall(&cfg).expect("uninstall").menu);
        assert_eq!(
            std::fs::read_to_string(menu_file(&cfg)).expect("menu"),
            USERS
        );
        let _ = std::fs::remove_dir_all(&home);
    }
}
