// SPDX-License-Identifier: GPL-3.0-or-later

//! `junc omarchy install|uninstall|status` (F21, architecture §10.4): put
//! JUNC into this user's Omarchy menu. It adds a "Junc" row (Audio
//! routing) under Setup to the user's menu extensions, marked so `uninstall`
//! removes it again; nothing of the user's own is touched. It never binds
//! a key: it suggests Super+Shift+J instead.
//!
//! It also puts JUNC's icon into Omarchy's icon sets: Omarchy draws an app's
//! icon from `<set>/<Icon=>.svg.tpl` in the theme's colours and lays the
//! user's `~/.config/omarchy/icons/<set>/` over its own sets, so the icon
//! follows the theme and the chosen set (`original` shows the packaged
//! icon). Until the templates are in Omarchy's own sets, JUNC adds them to
//! the user's, marked so `uninstall` takes only those away.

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

/// JUNC's icon for each of Omarchy's icon sets that draws one
/// (packaging/omarchy/icons).
const ICONS: [(&str, &str); 2] = [
    (
        "papercraft",
        include_str!("../../../packaging/omarchy/icons/papercraft/junc.svg.tpl"),
    ),
    (
        "arcade",
        include_str!("../../../packaging/omarchy/icons/arcade/junc.svg.tpl"),
    ),
];

/// Marks the icon templates `install` wrote.
const ICON_MARK: &str =
    "<!-- junc: added by `junc omarchy install`; `junc omarchy uninstall` removes it -->";

/// The mark of the icon the GUI drew itself before Omarchy drew icons
/// (junc-gui's app_icon.rs).
const GUI_ICON_MARK: &str = "<!-- junc:themed-icon -->";

/// Where JUNC stands in this user's Omarchy.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    /// The menu row is there.
    pub menu: bool,
    /// JUNC's icon is in every Omarchy icon set it draws one for.
    pub icons: bool,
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
    let icons = ICONS.iter().all(|(set, _)| {
        std::fs::read_to_string(icon_file(config, set)).is_ok_and(|t| t.contains(ICON_MARK))
    });
    Status {
        menu,
        icons,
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
/// takes trailing commas), between the markers. Named Junc, as Omarchy
/// names an app's row after the app (a longer label is cut off at the
/// menu's width); what it does is its description, which a search shows
/// and finds, as do the aliases. The icon is a mixer's faders
/// (nf-md-tune_vertical_variant).
fn menu_block(description: &str) -> String {
    let mut aliases = vec!["audio".to_owned(), "routing".to_owned()];
    let own = description.to_lowercase();
    if own != "audio routing" {
        aliases.push(own);
    }
    let row = serde_json::json!({
        "icon": "\u{f1543}",
        "label": "Junc",
        "description": description,
        "aliases": aliases,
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
fn with_block(text: &str, description: &str) -> Option<String> {
    let clean = without_block(text);
    if clean.trim().is_empty() {
        return Some(format!("{{\n{}}}\n", menu_block(description)));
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
            out.push_str(&menu_block(description));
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

fn icon_file(config: &Path, set: &str) -> PathBuf {
    config.join("icons").join(set).join("junc.svg.tpl")
}

/// `template` with the mark after its opening `<svg>` line.
fn marked(template: &str) -> String {
    template.replacen('\n', &format!("\n  {ICON_MARK}\n"), 1)
}

/// Writes JUNC's icon templates; a template of the user's own of that name
/// stays.
fn install_icons(config: &Path) -> Result<()> {
    for (set, template) in ICONS {
        let file = icon_file(config, set);
        let next = marked(template);
        match std::fs::read_to_string(&file) {
            Ok(old) if old == next || !old.contains(ICON_MARK) => continue,
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => continue,
        }
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| io(dir, &e))?;
        }
        let tmp = file.with_extension("tpl.junc-tmp");
        std::fs::write(&tmp, next).map_err(|e| io(&file, &e))?;
        std::fs::rename(&tmp, &file).map_err(|e| io(&file, &e))?;
    }
    Ok(())
}

/// Removes the icon templates JUNC wrote, and a set's folder it leaves
/// empty.
fn uninstall_icons(config: &Path) -> Result<()> {
    for (set, _) in ICONS {
        let file = icon_file(config, set);
        if std::fs::read_to_string(&file).is_ok_and(|t| t.contains(ICON_MARK)) {
            std::fs::remove_file(&file).map_err(|e| io(&file, &e))?;
            if let Some(dir) = file.parent() {
                let _ = std::fs::remove_dir(dir);
            }
        }
    }
    Ok(())
}

/// Has Omarchy redraw its app icons, when this user's Omarchy draws them
/// (`~/.local/state/omarchy/current/icons.revision`, Omarchy 4.6). After
/// `install` (`installed`), the icon the GUI drew itself goes first, or
/// Omarchy would keep it as the user's own; after `uninstall` it stays,
/// and the GUI goes on drawing it. Failures are ignored: the icon then
/// changes with the next theme.
pub fn redraw_icons(home: &Path, installed: bool) {
    let state = home.join(".local/state/omarchy/current");
    if !state.join("icons.revision").is_file() {
        return;
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home.join(".local/share"), PathBuf::from);
    let gui_icon = data.join("icons/hicolor/scalable/apps/junc.svg");
    if installed && std::fs::read_to_string(&gui_icon).is_ok_and(|t| t.contains(GUI_ICON_MARK)) {
        let _ = std::fs::remove_file(&gui_icon);
    }
    let _ = std::process::Command::new("omarchy-theme-set-icons")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// Adds the menu row and the icons; idempotent. Re-running it rewrites the row in the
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
    let description = tr("Audio routing");
    let Some(next) = with_block(&text, &description) else {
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
    install_icons(config)?;
    Ok(status(config))
}

/// Removes the menu row and the icons; only JUNC's own lines and files.
pub fn uninstall(config: &Path) -> Result<Status> {
    let menu = menu_file(config);
    if let Ok(text) = std::fs::read_to_string(&menu) {
        let next = without_block(&text);
        if next != text {
            write_menu(&menu, &next)?;
        }
    }
    uninstall_icons(config)?;
    Ok(status(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    const USERS: &str = "{\n  // Extend the menu.\n  \"personal\": {\"icon\":\"\",\"label\":\"Personal\"},\n  \"personal.notes\": {\"label\":\"Notes\",\"action\":\"x\"}\n}\n";

    #[test]
    fn the_menu_row_goes_in_after_the_brace_and_comes_out_clean() {
        let added = with_block(USERS, "Audio routing").expect("added");
        assert!(added.starts_with("{\n  // junc: begin"), "{added}");
        assert!(added.contains("\"setup.junc\": {"), "{added}");
        assert!(added.contains("Personal"), "the user's rows stay");
        // Idempotent, and a new language replaces the row.
        assert_eq!(
            with_block(&added, "Audio routing").as_deref(),
            Some(added.as_str())
        );
        let ru = with_block(&added, "Маршрутизация звука").expect("ru");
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
        let added = with_block(USERS, "Audio routing").expect("added");
        let json: String = added
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let v: serde_json::Value = serde_json::from_str(&json).expect("json");
        assert_eq!(v["setup.junc"]["action"], "uwsm-app -- junc-gui");
        assert_eq!(v["setup.junc"]["label"], "Junc");
        assert_eq!(v["setup.junc"]["description"], "Audio routing");
        assert_eq!(
            v["setup.junc"]["aliases"],
            serde_json::json!(["audio", "routing"])
        );
        assert_eq!(
            v["setup.junc"]["icon"], "\u{f1543}",
            "a mixer, not a git branch"
        );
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

    #[test]
    fn the_icons_go_into_the_users_sets_and_only_ours_come_out() {
        let home = std::env::temp_dir().join(format!("junc-omarchy-icons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let cfg = home.join(".config/omarchy");
        std::fs::create_dir_all(cfg.join("extensions")).expect("omarchy");
        // A set of the user's own with an icon of theirs in it.
        let theirs = cfg.join("icons/papercraft/youtube-music.svg.tpl");
        std::fs::create_dir_all(theirs.parent().expect("set")).expect("set");
        std::fs::write(&theirs, "<svg/>").expect("icon");

        let st = install(&cfg).expect("install");
        assert!(st.menu && st.icons);
        for (set, template) in ICONS {
            let t = std::fs::read_to_string(icon_file(&cfg, set)).expect("template");
            assert!(t.starts_with("<svg ") && t.contains(ICON_MARK), "{t}");
            assert_eq!(t.replace(&format!("  {ICON_MARK}\n"), ""), template);
            // Omarchy's roles only, so every theme can draw it.
            assert!(t.contains("{{ icon_main }}") && t.contains("{{ icon_edge }}"));
        }
        assert!(!uninstall(&cfg).expect("uninstall").icons);
        assert!(!icon_file(&cfg, "papercraft").exists());
        assert!(!cfg.join("icons/arcade").exists(), "the set JUNC made goes");
        assert_eq!(std::fs::read_to_string(&theirs).expect("theirs"), "<svg/>");

        // A junc.svg.tpl of the user's own stays through both.
        std::fs::write(icon_file(&cfg, "papercraft"), "<svg/>").expect("icon");
        assert!(!install(&cfg).expect("install").icons);
        uninstall(&cfg).expect("uninstall");
        assert_eq!(
            std::fs::read_to_string(icon_file(&cfg, "papercraft")).expect("theirs"),
            "<svg/>"
        );
        let _ = std::fs::remove_dir_all(&home);
    }
}
