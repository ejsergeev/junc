// SPDX-License-Identifier: GPL-3.0-or-later

//! The launcher's apps that run now, playing or not, for the pickers'
//! Running apps, as Loopback lists running applications (owner,
//! 2026-12-12).
//!
//! A process is the user's when they own its `/proc` entry; its executable
//! is the app's when its name is one of the entry's names (`foot`), or
//! when it lies in the directory the entry's program resolves to (Chrome's
//! `google-chrome-stable` is `/opt/google/chrome/google-chrome`, the
//! process `/opt/google/chrome/chrome`). A directory many programs share
//! (`/usr/bin`, `/usr/lib`) says nothing. A Flatpak's process shows a path
//! inside its sandbox, so a Flatpak counts as running only by name.

use junc_core::launcher::Index;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The ids of `index`'s apps that run as one of `exes`; `resolve` gives
/// the file a program name runs (from `PATH`), `shared` the directories
/// that hold many programs.
pub fn ids(
    index: &Index,
    exes: &[PathBuf],
    resolve: impl Fn(&str) -> Option<PathBuf>,
    shared: &[PathBuf],
) -> BTreeSet<String> {
    let names: Vec<&str> = exes
        .iter()
        .filter_map(|e| e.file_name().and_then(|n| n.to_str()))
        .collect();
    let dirs: BTreeSet<&Path> = exes.iter().filter_map(|e| e.parent()).collect();
    index
        .apps()
        .iter()
        .filter(|a| {
            names.iter().any(|n| index.same_app(n, a.key()))
                || a.exec
                    .as_deref()
                    .and_then(&resolve)
                    .as_deref()
                    .and_then(Path::parent)
                    .is_some_and(|d| !shared.iter().any(|s| s == d) && dirs.contains(d))
        })
        .map(|a| a.id.clone())
        .collect()
}

/// The executables of the user's processes.
fn executables() -> Vec<PathBuf> {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = dir
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
        })
        // Another user's process hides its executable (EACCES).
        .filter_map(|e| std::fs::read_link(e.path().join("exe")).ok())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default()
}

/// The file `program` runs from `PATH`, links followed.
fn resolve(program: &str) -> Option<PathBuf> {
    path_dirs()
        .into_iter()
        .map(|d| d.join(program))
        .find(|p| p.is_file())
        .and_then(|p| std::fs::canonicalize(p).ok())
}

/// The directories many programs share: `PATH`'s and the library ones.
fn shared() -> Vec<PathBuf> {
    let libs = [
        "/bin",
        "/sbin",
        "/usr/bin",
        "/usr/sbin",
        "/usr/lib",
        "/usr/lib64",
        "/usr/libexec",
        "/usr/local/bin",
        "/usr/local/lib",
        "/usr/local/libexec",
    ];
    let mut out: Vec<PathBuf> = path_dirs()
        .into_iter()
        .chain(libs.iter().map(PathBuf::from))
        .flat_map(|d| {
            let real = std::fs::canonicalize(&d).ok();
            [Some(d), real]
        })
        .flatten()
        .collect();
    out.sort();
    out.dedup();
    out
}

thread_local! {
    /// The running apps a scenario gives this thread's window.
    static SCENARIO: std::cell::RefCell<Option<BTreeSet<String>>> =
        const { std::cell::RefCell::new(None) };
}

/// This thread's pickers take the apps `ids` as running, never the
/// machine's (scenarios, tests).
pub fn use_running(ids: BTreeSet<String>) {
    SCENARIO.with(|s| *s.borrow_mut() = Some(ids));
}

/// The ids of `index`'s apps that run now.
pub fn current(index: &Index) -> BTreeSet<String> {
    if let Some(ids) = SCENARIO.with(|s| s.borrow().clone()) {
        return ids;
    }
    ids(index, &executables(), resolve, &shared())
}

#[cfg(test)]
mod tests {
    use super::*;
    use junc_core::launcher::App;

    fn app(id: &str, name: &str, exec: &str) -> App {
        App {
            id: id.into(),
            name: name.into(),
            exec: Some(exec.into()),
            wm_class: None,
            no_display: false,
        }
    }

    fn index() -> Index {
        Index::new(vec![
            app("google-chrome", "Google Chrome", "google-chrome-stable"),
            app("foot", "Foot", "foot"),
            app("mpv", "mpv Media Player", "mpv"),
            app("htop", "Htop", "htop"),
        ])
    }

    fn resolve(program: &str) -> Option<PathBuf> {
        match program {
            "google-chrome-stable" => Some("/opt/google/chrome/google-chrome".into()),
            "foot" | "mpv" | "htop" => Some(PathBuf::from("/usr/bin").join(program)),
            _ => None,
        }
    }

    #[test]
    fn an_app_runs_by_its_name_or_its_programs_directory() {
        let exes: Vec<PathBuf> = [
            "/opt/google/chrome/chrome",
            "/usr/bin/foot",
            "/usr/bin/bash",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        let shared = vec![PathBuf::from("/usr/bin")];
        let got = ids(&index(), &exes, resolve, &shared);
        assert_eq!(
            got,
            BTreeSet::from(["foot".to_owned(), "google-chrome".to_owned()]),
            "Chrome by its directory, foot by name; bash in /usr/bin does not make mpv run"
        );
    }

    #[test]
    fn nothing_runs_without_processes() {
        let got = ids(&index(), &[], resolve, &[]);
        assert!(got.is_empty());
    }
}
