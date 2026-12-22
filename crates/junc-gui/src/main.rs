// SPDX-License-Identifier: GPL-3.0-or-later

//! JUNC graphical interface (Slint): starts the window, follows the
//! Omarchy theme and juncd live. The logic is in the library.

#![forbid(unsafe_code)]

use junc_gui::actions::{Actions, Command, Dbus};
use junc_gui::{
    app, app_icon, daemon, instance, meter_service, onboarding, theme, theme_service, tray, ui,
};
use slint::ComponentHandle;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

fn main() -> Result<(), slint::PlatformError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "--scenario") {
        let name = args.get(i + 1).cloned().unwrap_or_default();
        return scenario(&name, &args);
    }
    junc_gui::perf::init();
    // The launcher's apps, for Add Input's apps that are not playing; read
    // off the start path.
    std::thread::Builder::new()
        .name("junc-launcher".into())
        .spawn(junc_core::launcher::use_system)
        .ok();
    // One window per session: another junc-gui shows that one and ends.
    // Without a session bus this one runs alone.
    let _instance = match instance::claim(None, || {
        let _ = slint::invoke_from_event_loop(|| app::tray_current(&tray::Event::Open));
    }) {
        Ok(instance::Claim::Running) => return Ok(()),
        Ok(instance::Claim::First(i)) => Some(i),
        Err(_) => None,
    };
    let window = ui::AppWindow::new()?;
    junc_gui::perf::mark("window");
    // The Wayland app_id / X11 class: launchers and the compositor match
    // the window to junc.desktop and its icon by it. It needs the platform
    // the window just started, and must come before the window is shown.
    slint::set_xdg_app_id("junc")?;
    let dir = theme::omarchy_dir();
    // Settings › Follow Omarchy theme (board 25), on unless turned off.
    let pref = onboarding::state_file()
        .and_then(|f| onboarding::flag(&f, "follow_theme"))
        .unwrap_or(true);
    let follow = Arc::new(AtomicBool::new(pref));
    let (tokens, _) =
        theme_service::current(dir.as_deref(), pref, theme_service::portal_prefers_light);
    ui::apply(&window, &tokens);
    // The launcher icon follows Omarchy's theme even when the window does
    // not: the launcher is Omarchy's.
    app_icon::update(dir.as_deref());
    window.global::<ui::View>().set_follow_theme(pref);
    // Show Listen as it was left (owner, 2026-11-30).
    if let Some(shown) = onboarding::state_file().and_then(|f| onboarding::flag(&f, "show_listen"))
    {
        window.global::<ui::View>().set_show_listen(shown);
    }
    if let Some(dir) = dir.clone() {
        let weak = window.as_weak();
        let follow = follow.clone();
        // Not on Omarchy or no inotify: the theme stays as it started.
        let theme_dir = dir.clone();
        let _ = theme_service::watch(dir, theme_service::portal_prefers_light, move |t| {
            app_icon::update(Some(&theme_dir));
            if !follow.load(Ordering::Relaxed) {
                return;
            }
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(w) = weak.upgrade() {
                    ui::apply(&w, &t);
                }
            });
        });
    }
    {
        let weak = window.as_weak();
        app::set_theme_switch(Box::new(move |on| {
            follow.store(on, Ordering::Relaxed);
            let (t, _) =
                theme_service::current(dir.as_deref(), on, theme_service::portal_prefers_light);
            if let Some(w) = weak.upgrade() {
                ui::apply(&w, &t);
            }
        }));
    }
    // The language: Settings' choice, else Omarchy's, followed live
    // (architecture §8).
    let chosen = onboarding::state_file().and_then(|f| onboarding::text(&f, "language"));
    let explicit = Arc::new(std::sync::Mutex::new(chosen.clone()));
    let resolve =
        |explicit: Option<&str>| junc_l10n::resolve(&junc_l10n::Sources::from_env(explicit));
    ui::set_language(&resolve(chosen.as_deref()));
    window
        .global::<ui::View>()
        .set_follow_language(chosen.is_none());
    {
        let explicit = explicit.clone();
        let _ = junc_l10n::watch::spawn(junc_l10n::Sources::from_env(None), move |lang| {
            if explicit.lock().is_ok_and(|e| e.is_some()) {
                return;
            }
            let _ = slint::invoke_from_event_loop(move || {
                ui::set_language(&lang);
                app::refresh_current();
            });
        });
    }
    app::set_language_switch(Box::new(move |choice| {
        if let Ok(mut e) = explicit.lock() {
            e.clone_from(&choice);
        }
        ui::set_language(&resolve(choice.as_deref()));
    }));
    let levels = meter_service::Levels::default();
    // Without PipeWire the window shows no levels.
    let meters = meter_service::start(&window, &levels).map(Rc::new);
    let actions: Rc<dyn Actions> = match Dbus::spawn(None) {
        Ok(d) => Rc::new(d),
        Err(_) => Rc::new(Nowhere),
    };
    junc_gui::perf::mark("services");
    let controller = app::install(&window, actions, meters.clone(), levels);
    if let Some(file) = onboarding::state_file() {
        controller.borrow_mut().onboard_with(file);
    }
    app::set_current(&controller);
    // Without a session bus the window shows juncd as unreachable.
    let _ = daemon::follow(None, move |d| {
        let _ = slint::invoke_from_event_loop(move || {
            let junctions = d.as_ref().is_some_and(|d| !d.junctions.is_empty());
            app::update_current(d);
            junc_gui::perf::live(junctions);
        });
    });
    let _ = daemon::notices(None, |kind, body| {
        let _ = slint::invoke_from_event_loop(move || app::notice_current(&kind, &body));
    });
    // The tray, when the shell has a StatusNotifierWatcher (§7.8) and
    // Settings › Show icon in tray is on (the default).
    let start_tray = || {
        tray::Tray::start(None, |e| {
            let _ = slint::invoke_from_event_loop(move || app::tray_current(&e));
        })
        .ok()
        .filter(|(_, shown)| *shown)
        .map(|(t, _)| t)
    };
    let show_tray = onboarding::state_file()
        .and_then(|f| onboarding::flag(&f, "show_tray"))
        .unwrap_or(true);
    window.global::<ui::View>().set_show_tray(show_tray);
    app::set_tray_start(Box::new(start_tray));
    if show_tray && let Some(t) = start_tray() {
        controller.borrow_mut().set_tray(t);
    }
    junc_gui::perf::mark("loop");
    let background = args.iter().any(|a| a == "--background");
    // With an icon in the tray, closing the window keeps JUNC there (Quit
    // in its menu ends it); without one, closing quits (owner,
    // 2026-12-01). Asked at the close, as the switch can change meanwhile.
    // Weak: the service still goes with `drop((controller, meters))`.
    let hidden = meters.as_ref().map(Rc::downgrade);
    window.window().on_close_requested(move || {
        if !app::has_tray_current() {
            let _ = slint::quit_event_loop();
        }
        if let Some(m) = hidden.as_ref().and_then(std::rc::Weak::upgrade) {
            m.set_hidden(true);
        }
        slint::CloseRequestResponse::HideWindow
    });
    if background && let Some(m) = &meters {
        m.set_hidden(true);
    }
    // Started hidden with no tray to show it from: nothing to do.
    let run = if background && !app::has_tray_current() {
        Ok(())
    } else {
        if !background {
            window.show()?;
        }
        slint::run_event_loop_until_quit()
    };
    drop((controller, meters));
    run
}

/// Where requests go when there is no session bus to send them on.
struct Nowhere;

impl Actions for Nowhere {
    fn send(&self, _: Command) {}
}

/// The value after `flag`.
#[cfg(feature = "scenarios")]
fn arg<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).map(String::as_str)
}

/// `--scenario NAME [--theme light|dark] [--size WxH] [--lang L]
/// [--snapshot OUT.png [--overflow]] [--scale N] [--meters]` (architecture §7.5, §11.3): the window fed by a scenario
/// fixture through the mock IPC, or the component gallery (`gallery`). With
/// `--snapshot` it renders once offscreen with the bundled font and
/// writes a PNG, and with `--overflow` fails listing every text that
/// does not fit (plan V2); otherwise it opens a normal window (AT-SPI
/// checks).
/// `--meters` meters the scenario's Junctions on the PipeWire it finds (the
/// hidden-window gate); snapshots never do.
#[cfg(feature = "scenarios")]
fn scenario(name: &str, args: &[String]) -> Result<(), slint::PlatformError> {
    use junc_gui::{scenario, snapshot};
    let fail = |e: String| slint::PlatformError::Other(e);
    let loaded = if name == "gallery" {
        None
    } else {
        Some(scenario::load(name).map_err(fail)?)
    };
    let (theme_name, size) = loaded
        .as_ref()
        .map_or(("dark".to_owned(), (1640, 1013)), |s| {
            (s.theme.clone(), s.size)
        });
    let size = arg(args, "--size")
        .and_then(|v| v.split_once('x'))
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .unwrap_or(size);
    let light = arg(args, "--theme").unwrap_or(&theme_name) == "light";
    let shot = arg(args, "--snapshot").map(std::path::PathBuf::from);
    // `--scale 2`: a HiDPI snapshot, `--size` logical pixels at that
    // scale factor.
    let scale: u32 = arg(args, "--scale")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .max(1);
    let pixels = (size.0 * scale, size.1 * scale);
    let offscreen = match &shot {
        Some(_) => {
            let o = snapshot::install(pixels.0, pixels.1)?;
            if scale > 1 {
                #[expect(clippy::cast_precision_loss, reason = "scale factors are small")]
                o.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                    scale_factor: scale as f32,
                });
            }
            Some(o)
        }
        None => None,
    };
    let lang = arg(args, "--lang").unwrap_or("en");
    let mut tokens = theme::fallback(light);
    if offscreen.is_some() {
        snapshot::FAMILY.clone_into(&mut tokens.font_family);
    }
    // Keep the window alive until rendered or closed.
    let (mut gallery, mut window, mut controller, mut meters) = (None, None, None, None);
    if let Some(s) = &loaded {
        let w = ui::AppWindow::new()?;
        ui::set_language(lang);
        ui::apply(&w, &tokens);
        let levels = meter_service::Levels::default();
        if shot.is_none() && args.iter().any(|a| a == "--meters") {
            meters = meter_service::start(&w, &levels).map(Rc::new);
        }
        let (app, mock) = scenario::open(s, &w, meters.clone(), levels);
        w.show()?;
        if let Some(o) = &offscreen {
            snapshot::settle(o, pixels.0, pixels.1);
            if !scenario::hover(s, &app) {
                return Err(fail(format!("{name}: hover {:?} is not a link", s.hover)));
            }
        } else {
            // A real window lays out on the event loop; hover after it.
            let (s, a) = (s.clone(), Rc::downgrade(&app));
            slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
                if let Some(a) = a.upgrade() {
                    scenario::hover(&s, &a);
                }
            });
        }
        controller = Some((app, mock));
        window = Some(w);
    } else {
        let w = ui::GalleryWindow::new()?;
        ui::set_language(lang);
        ui::apply_to(&w.global::<ui::Tokens>(), &tokens);
        w.show()?;
        gallery = Some(w);
    }
    match (offscreen, shot) {
        (Some(o), Some(path)) => {
            let rgb = snapshot::render(&o, pixels.0, pixels.1);
            snapshot::write_png(&path, pixels.0, pixels.1, &rgb).map_err(fail)?;
            let over = if args.iter().any(|a| a == "--overflow") {
                window
                    .as_ref()
                    .map(scenario::overflowing)
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            drop((gallery, o, window, controller, meters));
            if over.is_empty() {
                Ok(())
            } else {
                for line in &over {
                    println!("{name} {lang}: {line}");
                }
                Err(fail(format!(
                    "{name} {lang}: {} texts do not fit",
                    over.len()
                )))
            }
        }
        _ => {
            if let Some(w) = &window {
                w.window().set_size(slint::LogicalSize::new(
                    f32::from(u16::try_from(size.0).unwrap_or(u16::MAX)),
                    f32::from(u16::try_from(size.1).unwrap_or(u16::MAX)),
                ));
            }
            let run = slint::run_event_loop();
            drop((controller, meters));
            run
        }
    }
}

#[cfg(not(feature = "scenarios"))]
fn scenario(_: &str, _: &[String]) -> Result<(), slint::PlatformError> {
    Err(slint::PlatformError::Other(
        "this junc-gui was built without the scenarios feature".into(),
    ))
}
