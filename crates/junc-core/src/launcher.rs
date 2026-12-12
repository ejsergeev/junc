// SPDX-License-Identifier: GPL-3.0-or-later

//! The apps in the app launcher (`.desktop` entries), so an app can be
//! picked before it plays, as Loopback offers every installed app (owner,
//! 2026-12-12).
//!
//! An entry's `Exec` is not always the executable PipeWire reports: Chrome's
//! entry runs `google-chrome-stable`, its stream says binary `chrome` and
//! name "Google Chrome". So an entry is known by all its names (file name,
//! `Exec`, `Name`, `StartupWMClass`), and two names are the same app when
//! one entry carries both ([`Index::same_app`]).
//!
//! The index juncd and the GUI match with is empty until a program installs
//! one ([`use_system`] or [`use_index`]), so tests never depend on what the
//! machine has installed.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// One launcher entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// File name without `.desktop`, as written (`google-chrome`,
    /// `org.mozilla.firefox`).
    pub id: String,
    /// `Name`, as the launcher shows it.
    pub name: String,
    /// The program `Exec` runs, without a path (`google-chrome-stable`);
    /// for a Flatpak, what `flatpak run` runs.
    pub exec: Option<String>,
    /// `StartupWMClass`.
    pub wm_class: Option<String>,
    /// `NoDisplay=true`: not listed in the launcher (helpers, handlers).
    pub no_display: bool,
}

impl App {
    /// What a [`crate::model::Match`]'s `binary` names this app by: its
    /// program, else its id.
    pub fn key(&self) -> &str {
        self.exec.as_deref().unwrap_or(&self.id)
    }

    fn names(&self) -> impl Iterator<Item = &str> {
        [
            Some(self.id.as_str()),
            self.exec.as_deref(),
            Some(&self.name),
        ]
        .into_iter()
        .chain([self.wm_class.as_deref()])
        .flatten()
        .filter(|n| !n.is_empty())
    }
}

/// The launcher entries, an earlier data directory first, as launchers
/// read them; an entry id seen before is skipped.
#[derive(Debug, Clone, Default)]
pub struct Index {
    apps: Vec<App>,
    /// Lower-case name → entries carrying it.
    by_name: HashMap<String, Vec<usize>>,
}

impl Index {
    /// An index of `apps`.
    pub fn new(apps: Vec<App>) -> Self {
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, a) in apps.iter().enumerate() {
            for n in a.names() {
                let v = by_name.entry(n.to_lowercase()).or_default();
                if !v.contains(&i) {
                    v.push(i);
                }
            }
        }
        Self { apps, by_name }
    }

    /// The entries under `dirs`' `applications` folders.
    pub fn scan(dirs: &[PathBuf]) -> Self {
        let mut apps = Vec::new();
        let mut seen = BTreeSet::new();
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
                let Some(id) = f.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                    continue;
                };
                if !seen.insert(id.clone()) {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&f) else {
                    continue;
                };
                if let Some(app) = parse(&id, &text) {
                    apps.push(app);
                }
            }
        }
        Self::new(apps)
    }

    /// The entries of the user's data directories.
    pub fn system() -> Self {
        Self::scan(&data_dirs())
    }

    /// Every entry, hidden ones (`Hidden=true`) left out.
    pub fn apps(&self) -> &[App] {
        &self.apps
    }

    /// The entries carrying `name` (any case).
    pub fn find(&self, name: &str) -> impl Iterator<Item = &App> {
        self.by_name
            .get(&name.to_lowercase())
            .into_iter()
            .flatten()
            .filter_map(|&i| self.apps.get(i))
    }

    /// Whether `a` and `b` name one app: equal (any case), or both names of
    /// one entry.
    pub fn same_app(&self, a: &str, b: &str) -> bool {
        if a.eq_ignore_ascii_case(b) {
            return true;
        }
        let (Some(x), Some(y)) = (
            self.by_name.get(&a.to_lowercase()),
            self.by_name.get(&b.to_lowercase()),
        ) else {
            return false;
        };
        x.iter().any(|i| y.contains(i))
    }
}

/// How often the system index may be read again: an app installed while
/// juncd runs is found within this.
const RESCAN: Duration = Duration::from_secs(30);

enum Source {
    /// A fixed index (scenarios, tests).
    Fixed,
    /// The user's data directories, read again after [`RESCAN`].
    System(Instant),
}

static CURRENT: Mutex<Option<(Source, Arc<Index>)>> = Mutex::new(None);

/// Matches use the user's launcher entries (juncd, the GUI).
pub fn use_system() {
    let index = Arc::new(Index::system());
    *CURRENT.lock().unwrap_or_else(PoisonError::into_inner) =
        Some((Source::System(Instant::now()), index));
}

/// Matches use `index` (scenarios and tests).
pub fn use_index(index: Index) {
    *CURRENT.lock().unwrap_or_else(PoisonError::into_inner) =
        Some((Source::Fixed, Arc::new(index)));
}

/// The index in use.
pub fn current() -> Arc<Index> {
    CURRENT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map_or_else(|| Arc::new(Index::default()), |(_, i)| Arc::clone(i))
}

/// The index in use, read again first if it is the system one, has no
/// entry named `name` and is older than [`RESCAN`]: an app installed while
/// juncd runs is found, and a known one never costs a read.
pub fn knowing(name: &str) -> Arc<Index> {
    let mut cur = CURRENT.lock().unwrap_or_else(PoisonError::into_inner);
    match cur.as_mut() {
        None => Arc::new(Index::default()),
        Some((Source::System(at), index))
            if at.elapsed() >= RESCAN && index.find(name).next().is_none() =>
        {
            *index = Arc::new(Index::system());
            *at = Instant::now();
            Arc::clone(index)
        }
        Some((_, index)) => Arc::clone(index),
    }
}

/// `$XDG_DATA_HOME` first, then `$XDG_DATA_DIRS`, as launchers read them.
pub fn data_dirs() -> Vec<PathBuf> {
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

/// The `[Desktop Entry]` group of `text`; `None` for hidden entries, links
/// and those without a name.
pub fn parse(id: &str, text: &str) -> Option<App> {
    let mut in_entry = false;
    let (mut name, mut exec, mut wm_class) = (None, None, None);
    let (mut hidden, mut no_display, mut app_type) = (false, false, None);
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
        let v = v.trim();
        match k.trim() {
            "Name" => name = Some(v.to_owned()),
            "Exec" => exec = executable(v),
            "StartupWMClass" => wm_class = Some(v.to_owned()).filter(|s| !s.is_empty()),
            "Hidden" => hidden = v == "true",
            "NoDisplay" => no_display = v == "true",
            "Type" => app_type = Some(v.to_owned()),
            _ => {}
        }
    }
    if hidden || app_type.as_deref().is_some_and(|t| t != "Application") {
        return None;
    }
    Some(App {
        id: id.to_owned(),
        name: name.filter(|n| !n.is_empty())?,
        exec,
        wm_class,
        no_display,
    })
}

/// The program `Exec` runs: its first word without a path, past `env` and
/// its `VAR=value` words; for `flatpak run`, the app id it runs.
pub fn executable(exec: &str) -> Option<String> {
    let mut words = exec.split_whitespace().map(|w| w.trim_matches('"'));
    let mut first = words.next()?;
    if base(first) == Some("env") {
        first = words.find(|w| !w.contains('=') && !w.starts_with('-'))?;
    }
    if base(first) == Some("flatpak") {
        return words
            .filter(|w| !w.starts_with('-') && !w.starts_with('@') && !w.starts_with('%'))
            .nth(1)
            .map(str::to_owned);
    }
    base(first).map(str::to_owned)
}

fn base(word: &str) -> Option<&str> {
    Path::new(word).file_name().and_then(|f| f.to_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str, exec: Option<&str>, wm: Option<&str>) -> App {
        App {
            id: id.into(),
            name: name.into(),
            exec: exec.map(Into::into),
            wm_class: wm.map(Into::into),
            no_display: false,
        }
    }

    #[test]
    fn entries_are_read_with_every_name() {
        let dir = std::env::temp_dir().join(format!("junc-launcher-{}", std::process::id()));
        let apps = dir.join("applications");
        std::fs::create_dir_all(&apps).expect("dir");
        let write = |f: &str, t: &str| std::fs::write(apps.join(f), t).expect("write");
        write(
            "google-chrome.desktop",
            "[Desktop Entry]\nType=Application\nName=Google Chrome\nExec=/usr/bin/google-chrome-stable %U\nStartupWMClass=Google-chrome\n[Desktop Action new-window]\nName=New Window\nExec=/usr/bin/google-chrome-stable --new-window\n",
        );
        write(
            "org.example.Tool.desktop",
            "[Desktop Entry]\nName=Example Tool\nName[de]=Werkzeug\nExec=env GDK_BACKEND=x11 /opt/tool/bin/tool-bin %U\n",
        );
        write(
            "com.spotify.Client.desktop",
            "[Desktop Entry]\nName=Spotify\nExec=/usr/bin/flatpak run --branch=stable --arch=aarch64 --command=spotify com.spotify.Client @@u %U @@\n",
        );
        write(
            "gone.desktop",
            "[Desktop Entry]\nName=Gone\nExec=gone\nHidden=true\n",
        );
        write(
            "web.desktop",
            "[Desktop Entry]\nType=Link\nName=Web\nURL=x\n",
        );
        write(
            "handler.desktop",
            "[Desktop Entry]\nName=Handler\nExec=handler\nNoDisplay=true\n",
        );
        let i = Index::scan(std::slice::from_ref(&dir));
        std::fs::remove_dir_all(&dir).expect("clean up");
        let ids: Vec<&str> = i.apps().iter().map(|a| a.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "com.spotify.Client",
                "google-chrome",
                "handler",
                "org.example.Tool"
            ]
        );
        let chrome = &i.apps()[1];
        assert_eq!(chrome.name, "Google Chrome");
        assert_eq!(chrome.key(), "google-chrome-stable");
        assert_eq!(i.apps()[0].key(), "com.spotify.Client");
        assert_eq!(i.apps()[3].key(), "tool-bin");
        assert!(i.apps()[2].no_display);
        // The stream says binary "chrome" and name "Google Chrome".
        assert!(i.same_app("google-chrome-stable", "Google Chrome"));
        assert!(i.same_app("google-chrome-stable", "google-chrome"));
        assert!(i.same_app("Google-chrome", "google-chrome-stable"));
        assert!(!i.same_app("google-chrome-stable", "chrome"));
        assert!(!i.same_app("google-chrome-stable", "Spotify Free"));
        assert!(i.same_app("com.spotify.Client", "spotify"));
    }

    #[test]
    fn names_two_entries_share_link_both() {
        let i = Index::new(vec![
            app("chromium", "Chromium", Some("chromium"), None),
            app("chromium-x", "Chromium (X11)", Some("chromium"), None),
        ]);
        assert!(i.same_app("Chromium", "chromium"));
        assert!(i.same_app("Chromium (X11)", "Chromium"));
        assert_eq!(i.find("CHROMIUM").count(), 2);
    }
}
