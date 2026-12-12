// SPDX-License-Identifier: GPL-3.0-or-later

//! The name an app goes by in the window: what it calls itself, unless that
//! says nothing (no name, its executable's name, or PipeWire's ALSA plugin's
//! "PipeWire ALSA [cliamp]"); then the Name of its launcher entry, as the app
//! launcher shows it, else the executable the ALSA plugin wrapped.
//!
//! A real name is kept: a Python script calling itself "Radio" must not
//! become "Python 3 (IDLE)" because `python3` has a launcher entry.

use junc_core::launcher::Index;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Launcher entries' names by executable and by entry file name, both
/// lower-case.
static ENTRIES: OnceLock<HashMap<String, String>> = OnceLock::new();

/// Uses `entries` instead of the system's launcher entries (scenarios and
/// tests, which must not depend on what the machine has installed). Only
/// the first call, before any lookup, has an effect.
pub fn use_entries(entries: HashMap<String, String>) {
    let _ = ENTRIES.set(entries);
}

/// The name to show for an app stream with `application.name` `app` and
/// `application.process.binary` `binary`.
pub fn display(app: Option<&str>, binary: Option<&str>) -> Option<String> {
    display_with(entries(), app, binary)
}

fn display_with(
    entries: &HashMap<String, String>,
    app: Option<&str>,
    binary: Option<&str>,
) -> Option<String> {
    let app = app.filter(|a| !a.trim().is_empty());
    let binary = binary.filter(|b| !b.is_empty());
    let wrapped = app.and_then(alsa_wrapped);
    let generic = match (app, binary) {
        (None, _) => true,
        (Some(a), Some(b)) => wrapped.is_some() || a.eq_ignore_ascii_case(b),
        (Some(_), None) => wrapped.is_some(),
    };
    if !generic {
        return app.map(str::to_owned);
    }
    let exe = binary.or(wrapped);
    exe.and_then(|e| entries.get(&e.to_lowercase()).cloned())
        .or_else(|| wrapped.map(str::to_owned))
        .or_else(|| app.map(str::to_owned))
}

/// "PipeWire ALSA [cliamp]" → "cliamp".
fn alsa_wrapped(app: &str) -> Option<&str> {
    app.strip_prefix("PipeWire ALSA [")?
        .strip_suffix(']')
        .filter(|s| !s.is_empty())
}

fn entries() -> &'static HashMap<String, String> {
    ENTRIES.get_or_init(|| names(&Index::system()))
}

/// Launcher entries' names by executable and by entry file name, both
/// lower-case; an earlier entry wins, as it does for launchers.
fn names(index: &Index) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for a in index.apps() {
        for key in [
            Some(a.id.to_lowercase()),
            a.exec.as_ref().map(|e| e.to_lowercase()),
        ]
        .into_iter()
        .flatten()
        .filter(|k| !k.is_empty())
        {
            out.entry(key).or_insert_with(|| a.name.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_entries_name_their_programs() {
        let dir = std::env::temp_dir().join(format!("junc-app-name-{}", std::process::id()));
        let apps = dir.join("applications");
        std::fs::create_dir_all(&apps).expect("dir");
        std::fs::write(
            apps.join("cliamp.desktop"),
            "[Desktop Entry]\nName=cliamp\nExec=cliamp\n",
        )
        .expect("write");
        std::fs::write(
            apps.join("org.example.Tool.desktop"),
            "[Desktop Entry]\nName=Example Tool\nName[de]=Werkzeug\nExec=env GDK_BACKEND=x11 /opt/tool/bin/tool-bin %U\n[Desktop Action new]\nName=New\n",
        )
        .expect("write");
        std::fs::write(
            apps.join("gone.desktop"),
            "[Desktop Entry]\nName=Gone\nExec=gone\nHidden=true\n",
        )
        .expect("write");
        let e = names(&Index::scan(std::slice::from_ref(&dir)));
        std::fs::remove_dir_all(&dir).expect("clean up");
        assert_eq!(e.get("cliamp").map(String::as_str), Some("cliamp"));
        assert_eq!(e.get("tool-bin").map(String::as_str), Some("Example Tool"));
        assert_eq!(
            e.get("org.example.tool").map(String::as_str),
            Some("Example Tool")
        );
        assert!(!e.contains_key("gone"));
    }

    #[test]
    fn only_a_name_that_says_nothing_is_replaced() {
        let e = HashMap::from([
            ("cliamp".to_owned(), "cliamp".to_owned()),
            ("spotify".to_owned(), "Spotify".to_owned()),
            ("python3".to_owned(), "Python 3 (IDLE)".to_owned()),
        ]);
        let d = |a: Option<&str>, b: Option<&str>| display_with(&e, a, b);
        assert_eq!(
            d(Some("PipeWire ALSA [cliamp]"), Some("cliamp")).as_deref(),
            Some("cliamp")
        );
        assert_eq!(
            d(Some("PipeWire ALSA [mpv]"), None).as_deref(),
            Some("mpv"),
            "no entry: the wrapped program"
        );
        assert_eq!(
            d(Some("spotify"), Some("spotify")).as_deref(),
            Some("Spotify")
        );
        assert_eq!(d(None, Some("spotify")).as_deref(), Some("Spotify"));
        assert_eq!(d(Some("Radio"), Some("python3")).as_deref(), Some("Radio"));
        assert_eq!(
            d(Some("Firefox"), Some("firefox")).as_deref(),
            Some("Firefox")
        );
        assert_eq!(d(None, None), None);
    }
}
