// SPDX-License-Identifier: GPL-3.0-or-later

//! An app picked from the launcher before it played (owner, 2026-12-12)
//! is named by its entry's program; its stream may carry another binary
//! and its own name. Its own test binary: the launcher index is global.

use junc_core::backend::{Backend, MockBackend};
use junc_core::graph::{Graph, Props};
use junc_core::launcher::{App, Index, use_index};
use junc_core::matcher::{Use, resolve};
use junc_core::model::Match;

fn app(id: &str, name: &str, exec: &str) -> App {
    App {
        id: id.into(),
        name: name.into(),
        exec: Some(exec.into()),
        wm_class: None,
        no_display: false,
    }
}

fn by(binary: &str) -> Match {
    Match {
        binary: Some(binary.into()),
        ..Match::default()
    }
}

#[test]
fn a_launcher_entry_finds_its_app_by_any_of_its_names() {
    use_index(Index::new(vec![
        app("google-chrome", "Google Chrome", "google-chrome-stable"),
        app("Zoom", "Zoom", "zoom"),
        app("com.spotify.Client", "Spotify", "com.spotify.Client"),
    ]));
    let mut b = MockBackend::new(Graph::default());
    let mut stream = |name: &str, props: &[(&str, &str)]| {
        let p: Props = [("node.name", name), ("media.class", "Stream/Output/Audio")]
            .into_iter()
            .chain(props.iter().copied())
            .collect();
        b.add_node(p, 2)
    };
    let chrome = stream(
        "chrome",
        &[
            ("application.name", "Google Chrome"),
            ("application.process.binary", "chrome"),
        ],
    );
    let zoom = stream(
        "zoom",
        &[
            ("application.name", "ZOOM VoiceEngine"),
            ("application.process.binary", "zoom"),
        ],
    );
    let spotify = stream(
        "spotify",
        &[
            ("application.name", "spotify"),
            ("application.process.binary", "spotify"),
            ("pipewire.access.portal.app_id", "com.spotify.Client"),
        ],
    );
    let other = stream(
        "chromium",
        &[
            ("application.name", "Chromium"),
            ("application.process.binary", "chromium"),
        ],
    );
    let g = b.graph();
    assert_eq!(
        resolve(&by("google-chrome-stable"), Use::Input, g),
        [chrome]
    );
    assert_eq!(resolve(&by("zoom"), Use::Input, g), [zoom]);
    assert_eq!(resolve(&by("com.spotify.Client"), Use::Input, g), [spotify]);
    assert_eq!(resolve(&by("chromium"), Use::Input, g), [other]);
    assert!(resolve(&by("not-installed"), Use::Input, g).is_empty());
}
