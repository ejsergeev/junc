// SPDX-License-Identifier: GPL-3.0-or-later

//! `docs/coverage.md`: every requirement F1–F25 names tests that exist.

use std::collections::BTreeSet;
use std::path::Path;

/// The v1 requirements.
const LAST: u32 = 25;

/// Names of every `#[test]` function under `crates/` and `xtask/`.
fn test_names(root: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut dirs = vec![root.join("crates"), root.join("xtask")];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "target") {
                    dirs.push(path);
                }
            } else if path.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let mut armed = false;
                for line in text.lines().map(str::trim) {
                    if line.starts_with("#[test]") {
                        armed = true;
                    } else if armed && line.starts_with("#[") {
                        // Another attribute between #[test] and the fn.
                    } else if armed {
                        if let Some(name) = line
                            .strip_prefix("fn ")
                            .or_else(|| line.strip_prefix("async fn "))
                            .and_then(|r| r.split('(').next())
                        {
                            out.insert(name.trim().to_owned());
                        }
                        armed = false;
                    }
                }
            }
        }
    }
    out
}

/// Every problem with the coverage table.
pub fn check(root: &Path) -> Vec<String> {
    let doc = root.join("docs/coverage.md");
    let Ok(text) = std::fs::read_to_string(&doc) else {
        return vec![format!("{} is missing", doc.display())];
    };
    let tests = test_names(root);
    let mut problems = Vec::new();
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("| F") else {
            continue;
        };
        let Some(n) = rest.split(' ').next().and_then(|n| n.parse::<u32>().ok()) else {
            problems.push(format!("not a requirement row: {line}"));
            continue;
        };
        if !seen.insert(n) {
            problems.push(format!("F{n} has two rows"));
        }
        let cells: Vec<&str> = line.split('|').collect();
        let names: Vec<&str> = cells
            .get(3)
            .unwrap_or(&"")
            .split('`')
            .skip(1)
            .step_by(2)
            .collect();
        if names.is_empty() {
            problems.push(format!("F{n} names no test"));
        }
        for name in names {
            if name.contains('/') {
                if !root.join(name).is_file() {
                    problems.push(format!("F{n}: {name} does not exist"));
                }
            } else if !tests.contains(name) {
                problems.push(format!("F{n}: no test named {name}"));
            }
        }
    }
    for n in 1..=LAST {
        if !seen.contains(&n) {
            problems.push(format!("F{n} has no row in docs/coverage.md"));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_requirement_has_a_test() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let problems = check(&root);
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }
}
