// SPDX-License-Identifier: GPL-3.0-or-later

//! The app icon in the current theme's colours (design board 50, Omarchy
//! template). Omarchy's launcher shows an app's icon as it is and looks in
//! `~/.local/share/icons` before `/usr/share/icons`, so the GUI writes the
//! icon there in the Omarchy theme's background and accent whenever that
//! theme changes. Only a theme read from Omarchy paints it: without one (not
//! Omarchy, or a test run with its own state directory) the file is left as
//! it is, and the packaged Tokyo Night icon stays the fallback. A file there
//! that JUNC did not write is left alone.
//!
//! Omarchy 4.6 draws app icons itself, from the icon set chosen
//! (`icons.name` beside the theme; `icons.revision` marks an Omarchy that
//! draws them), in the theme's colours. Where that set has JUNC's
//! template (`junc omarchy install` adds it to the user's sets) or is
//! `original` (every app's own icon), the GUI draws nothing and removes
//! the icon it drew, which Omarchy would keep as the user's. A set
//! without JUNC's template draws nothing for JUNC, so there the GUI
//! still draws it (owner, 2026-12-12: the packaged icon showed in every
//! theme).

use crate::theme::Tokens;
use std::path::{Path, PathBuf};

/// Marks the files JUNC wrote, so a user's own icon is never replaced.
const MARK: &str = "<!-- junc:themed-icon -->";

/// The icon drawn with `t`'s window background and accent.
pub fn svg(t: &Tokens) -> String {
    let (bg, fg) = (t.surface_window.hex(), t.accent.hex());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{MARK}\n\
         <svg xmlns=\"http://www.w3.org/2000/svg\" width=\"256\" height=\"256\" viewBox=\"0 0 24 24\">\n\
         \x20 <rect x=\"1\" y=\"1\" width=\"22\" height=\"22\" fill=\"{bg}\" stroke=\"{fg}\" stroke-width=\"2\"/>\n\
         \x20 <rect x=\"5\" y=\"5\" width=\"4\" height=\"4\" fill=\"{fg}\"/>\n\
         \x20 <rect x=\"15\" y=\"15\" width=\"4\" height=\"4\" fill=\"{fg}\"/>\n\
         \x20 <path d=\"M9 7h4v10h2\" fill=\"none\" stroke=\"{fg}\" stroke-width=\"2\"/>\n\
         </svg>\n"
    )
}

/// `$XDG_DATA_HOME/icons/hicolor/scalable/apps/junc.svg`.
pub fn path() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share")))?;
    Some(data.join("icons/hicolor/scalable/apps/junc.svg"))
}

/// Writes the icon for `t` to `file` unless it is already there or the file
/// is not JUNC's. Returns whether it wrote.
pub fn write_to(file: &Path, t: &Tokens) -> std::io::Result<bool> {
    let new = svg(t);
    match std::fs::read_to_string(file) {
        Ok(old) if old == new || !old.contains(MARK) => return Ok(false),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Ok(false),
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("svg.tmp");
    std::fs::write(&tmp, new)?;
    std::fs::rename(&tmp, file)?;
    Ok(true)
}

/// Whether the Omarchy whose theme is `dir` decides JUNC's launcher icon
/// itself: it draws app icons and its icon set is `original` or has
/// JUNC's template, in the user's sets (`config`, the Omarchy settings
/// folder) or in Omarchy's own (`builtin`).
pub fn omarchy_owns_icon(dir: &Path, config: &Path, builtin: &Path) -> bool {
    let Some(current) = dir.parent() else {
        return false;
    };
    if !current.join("icons.revision").is_file() {
        return false;
    }
    let set = std::fs::read_to_string(current.join("icons.name"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "papercraft".to_owned());
    if set == "original" {
        return true;
    }
    [config.join("icons"), builtin.join("icons")]
        .iter()
        .any(|root| {
            ["junc.svg.tpl", "junc.svg"]
                .iter()
                .any(|f| root.join(&set).join(f).is_file())
        })
}

/// The Omarchy settings folder and Omarchy's own folder.
fn omarchy_dirs() -> Option<(PathBuf, PathBuf)> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home.join(".config"), PathBuf::from)
        .join("omarchy");
    let builtin = std::env::var_os("OMARCHY_PATH")
        .filter(|v| !v.is_empty())
        .map_or_else(|| PathBuf::from("/usr/share/omarchy"), PathBuf::from);
    Some((config, builtin))
}

/// Removes the icon JUNC wrote to `file`; a user's icon stays. Returns
/// whether it removed one.
pub fn remove_from(file: &Path) -> bool {
    std::fs::read_to_string(file).is_ok_and(|t| t.contains(MARK))
        && std::fs::remove_file(file).is_ok()
}

/// Updates the user's icon for the Omarchy theme in `dir` off the UI
/// thread. Without a readable theme there nothing is written; failures are
/// ignored (the packaged icon remains).
pub fn update(dir: Option<&Path>) {
    let (Some(file), Some(dir)) = (path(), dir) else {
        return;
    };
    let dir = dir.to_owned();
    let _ = std::thread::Builder::new()
        .name("junc-icon".into())
        .spawn(move || {
            let owns = omarchy_dirs()
                .is_some_and(|(config, builtin)| omarchy_owns_icon(&dir, &config, &builtin));
            if owns {
                // Once: Omarchy links its own drawing where JUNC's was.
                if remove_from(&file) {
                    let _ = std::process::Command::new("omarchy-theme-set-icons")
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                }
            } else if let Ok(t) = crate::theme::load(&dir) {
                let _ = write_to(&file, &t);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    #[test]
    fn the_icon_takes_the_theme_colours() {
        let t = theme::fallback(true);
        let s = svg(&t);
        assert!(s.contains(&t.accent.hex()) && s.contains(&t.surface_window.hex()));
        assert!(!s.contains("#7aa2f7"));
    }

    #[test]
    fn writes_its_own_file_and_leaves_a_users_icon_alone() {
        let dir = std::env::temp_dir().join(format!("junc-icon-test-{}", std::process::id()));
        let file = dir.join("icons/junc.svg");
        let dark = theme::fallback(false);
        let light = theme::fallback(true);
        assert!(write_to(&file, &dark).expect("icon file"));
        assert!(
            !write_to(&file, &dark).expect("icon file"),
            "unchanged: no write"
        );
        assert!(write_to(&file, &light).expect("icon file"));
        assert_eq!(
            std::fs::read_to_string(&file).expect("icon file"),
            svg(&light)
        );
        std::fs::write(&file, "<svg/>").expect("icon file");
        assert!(
            !write_to(&file, &dark).expect("icon file"),
            "a user's icon stays"
        );
        assert_eq!(std::fs::read_to_string(&file).expect("icon file"), "<svg/>");
        assert!(!remove_from(&file), "a user's icon stays");
        assert!(file.exists());
        std::fs::remove_file(&file).expect("icon file");
        assert!(write_to(&file, &dark).expect("icon file"));
        assert!(remove_from(&file) && !file.exists());
        std::fs::remove_dir_all(&dir).expect("icon file");
    }

    #[test]
    fn omarchy_owns_the_icon_only_with_a_template_or_the_original_set() {
        let dir = std::env::temp_dir().join(format!("junc-icon-omarchy-{}", std::process::id()));
        let theme = dir.join("current/theme");
        let (config, builtin) = (dir.join("config"), dir.join("builtin"));
        std::fs::create_dir_all(&theme).expect("theme");
        let owns = || omarchy_owns_icon(&theme, &config, &builtin);
        assert!(!owns(), "Omarchy before 4.6");
        std::fs::write(dir.join("current/icons.revision"), "1\t1\n").expect("revision");
        assert!(!owns(), "papercraft (the default) without JUNC's template");
        let tpl = config.join("icons/papercraft/junc.svg.tpl");
        std::fs::create_dir_all(tpl.parent().expect("set")).expect("set");
        std::fs::write(&tpl, "<svg/>").expect("template");
        assert!(owns(), "the user's set has it");
        std::fs::write(dir.join("current/icons.name"), "arcade\n").expect("set");
        assert!(!owns(), "arcade has none");
        let up = builtin.join("icons/arcade/junc.svg.tpl");
        std::fs::create_dir_all(up.parent().expect("set")).expect("set");
        std::fs::write(&up, "<svg/>").expect("template");
        assert!(owns(), "Omarchy's own set has it (upstream)");
        std::fs::write(dir.join("current/icons.name"), "original\n").expect("set");
        assert!(owns(), "original: every app's own icon");
        std::fs::remove_dir_all(&dir).expect("theme");
    }
}
