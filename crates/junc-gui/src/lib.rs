// SPDX-License-Identifier: GPL-3.0-or-later

//! JUNC graphical interface (Slint), docs/architecture.md §7. The logic
//! lives here, as a library, so it is tested without a display; `main.rs`
//! only starts it.

// deny, not forbid: the code Slint generates (ui.rs) needs `unsafe`;
// JUNC's own code has none.
#![deny(unsafe_code)]

pub mod actions;
pub mod app;
pub mod app_icon;
pub mod app_name;
pub mod checks;
pub mod daemon;
pub mod edits;
pub mod instance;
pub mod language;
pub mod layout;
pub mod linking;
pub mod main_view;
pub mod meter_service;
pub mod meters;
pub mod onboarding;
pub mod palette;
pub mod perf;
pub mod picker;
pub mod running;
#[cfg(feature = "scenarios")]
pub mod scenario;
#[cfg(feature = "scenarios")]
pub mod snapshot;
pub mod state;
pub mod theme;
pub mod theme_service;
pub mod tray;
pub mod ui;
pub mod visibility;
