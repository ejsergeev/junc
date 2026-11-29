// SPDX-License-Identifier: GPL-3.0-or-later

//! The name an app goes by in the window: what it calls itself, unless that
//! says nothing (no name, its executable's name, or PipeWire's ALSA plugin's
//! "PipeWire ALSA [cliamp]"); then the Name of its launcher entry, as the app
//! launcher shows it, else the executable the ALSA plugin wrapped.
//!
//! A real name is kept: a Python script calling itself "Radio" must not
//! become "Python 3 (IDLE)" because `python3` has a launcher entry.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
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
    ENTRIES.get_or_init(|| scan(&data_dirs()))
}

/// `$XDG_DATA_HOME` first, then `$XDG_DATA_DIRS`, as launchers read them.
fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    home.into_iter()
        .chain(system.split(':').map(PathBuf::from))
        .collect()
}

/// The launcher entries under `dirs`' `applications`; an earlier directory
/// wins, as it does for launchers.
fn scan(dirs: &[PathBuf]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(dir.join("applications")) else {
            continue;
        };
        let mut files: Vec<PathBuf> = read
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "desktop"))
            .collect();
        files.sort();
        for f in files {
            let Ok(text) = std::fs::read_to_string(&f) else {
                continue;
            };
            let Some((name, exec)) = parse(&text) else {
                continue;
            };
            let stem = f
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            for key in [Some(stem), exec.map(|e| e.to_lowercase())]
                .into_iter()
                .flatten()
                .filter(|k| !k.is_empty())
            {
                out.entry(key).or_insert_with(|| name.clone());
            }
        }
    }
    out
}

/// The entry's `Name` and the executable its `Exec` runs, from its
/// `[Desktop Entry]` group; `None` for hidden entries and those without a
/// name.
fn parse(text: &str) -> Option<(String, Option<String>)> {
    let mut in_entry = false;
    let (mut name, mut exec, mut hidden) = (None, None, false);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "Name" => name = Some(v.trim().to_owned()),
            "Exec" => exec = executable(v),
            "Hidden" => hidden = v.trim() == "true",
            _ => {}
        }
    }
    if hidden {
        return None;
    }
    Some((name.filter(|n| !n.is_empty())?, exec))
}

/// The program `Exec` runs: its first word without a path, past `env` and
/// its `VAR=value` words.
fn executable(exec: &str) -> Option<String> {
    let mut words = exec.split_whitespace();
    let mut first = words.next()?;
    if Path::new(first).file_name().is_some_and(|f| f == "env") {
        first = words.find(|w| !w.contains('=') && !w.starts_with('-'))?;
    }
    let first = first.trim_matches('"');
    Path::new(first)
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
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
        let e = scan(std::slice::from_ref(&dir));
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
