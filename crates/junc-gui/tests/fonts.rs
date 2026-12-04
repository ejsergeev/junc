// SPDX-License-Identifier: GPL-3.0-or-later

//! No tofu in the snapshots (plan V2): every character a GUI catalog
//! uses, and every language name the picker shows, has a glyph in one of
//! the fonts snapshots render with (`fonts/README.md`). A new message in
//! a script the fonts lack, or a catalog edit after the subsets were
//! made, fails here: run `scripts/gui/subset-font.sh`.

use junc_gui::snapshot;
use skrifa::MetadataProvider;
use std::collections::BTreeSet;
use std::path::Path;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// The msgstr texts of a catalog, continuation lines joined, escapes
/// undone (enough for the characters; the header is skipped).
fn translations(po: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut open = false;
    for line in po.lines() {
        let quoted = |l: &str| {
            l.find('"')
                .map(|i| l[i + 1..l.len().saturating_sub(1)].to_owned())
        };
        if line.starts_with("msgstr") {
            out.push(quoted(line).unwrap_or_default());
            open = true;
        } else if open && line.starts_with('"') {
            if let (Some(last), Some(more)) = (out.last_mut(), quoted(line)) {
                last.push_str(&more);
            }
        } else {
            open = false;
        }
    }
    out.into_iter()
        .skip(1)
        .map(|s| {
            s.replace("\\n", " ")
                .replace("\\\"", "\"")
                .replace("\\\\", "\\")
        })
        .collect()
}

#[test]
fn every_character_of_every_language_has_a_glyph() {
    let fonts: Vec<skrifa::FontRef<'static>> = std::iter::once(snapshot::FONT)
        .chain(snapshot::SCRIPTS.iter().map(|(data, _)| *data))
        .map(|data| skrifa::FontRef::new(data).expect("a font"))
        .collect();
    let drawn = |c: char| fonts.iter().any(|f| f.charmap().map(c).is_some());

    let mut texts: Vec<(String, String)> = Vec::new();
    let mut catalogs: Vec<_> = std::fs::read_dir(root().join("po/gui"))
        .expect("po/gui")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "po"))
        .collect();
    catalogs.sort();
    assert!(catalogs.len() >= 45, "{} catalogs", catalogs.len());
    for path in &catalogs {
        let name = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        let po = std::fs::read_to_string(path).expect("catalog");
        texts.extend(translations(&po).into_iter().map(|t| (name.clone(), t)));
    }
    // The picker lists the v1 languages by their own names.
    texts.extend(
        junc_l10n::registry::v1().map(|l| ("the language picker".to_owned(), l.name.clone())),
    );

    let mut missing: BTreeSet<String> = BTreeSet::new();
    for (whose, text) in &texts {
        for c in text.chars() {
            // Spaces, joiners and marks of direction draw nothing.
            if c.is_whitespace() || c.is_control() || ('\u{200b}'..='\u{200f}').contains(&c) {
                continue;
            }
            if !drawn(c) {
                missing.insert(format!("{whose}: {c} U+{:04X}", u32::from(c)));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "no glyph (run scripts/gui/subset-font.sh):\n{}",
        missing.into_iter().collect::<Vec<_>>().join("\n")
    );
}

/// Han characters take the shapes of the UI language: Chinese and Korean
/// put their own Noto CJK family first, any other language gets the
/// original order back (Japanese first in snapshots).
#[test]
fn han_follows_the_language() {
    // Offscreen, with the snapshot fonts: never a window on the desktop.
    snapshot::install(200, 100).expect("offscreen platform");
    let _w = junc_gui::ui::AppWindow::new().expect("window");
    for (lang, family) in [
        ("zh_CN", "Noto Sans CJK SC"),
        ("zh_TW", "Noto Sans CJK TC"),
        ("ko", "Noto Sans CJK KR"),
        ("de", "Noto Sans CJK JP"),
        ("ja", "Noto Sans CJK JP"),
        ("zh_CN", "Noto Sans CJK SC"),
        ("en", "Noto Sans CJK JP"),
    ] {
        junc_gui::ui::set_language(lang);
        assert_eq!(
            junc_gui::ui::han_fallback().as_deref(),
            Some(family),
            "{lang}"
        );
    }
}
