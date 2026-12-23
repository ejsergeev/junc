// SPDX-License-Identifier: GPL-3.0-or-later

//! The Main screen's states of B18 and B19 (design boards 12–18, 20–27, 30, 31, 35–43, 46–49)
//! against their scenarios' mock IPC, on Slint's testing backend: what
//! each shows and that the keyboard and the pointer change the config the
//! way juncd would be asked to (F3, F4, F5, F6, F8, F11).

use i_slint_backend_testing::{AccessibleRole, ElementHandle, mock_elapsed_time};
use junc_gui::meter_service::Levels;
use junc_gui::scenario::{self, Mock};
use junc_gui::theme;
use junc_gui::ui::{self, AppWindow, TipLayer, View};
use slint::platform::PointerEventButton;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model, SharedString};
use std::cell::RefCell;
use std::rc::Rc;

type Opened = (AppWindow, Rc<RefCell<junc_gui::app::App>>, Mock);

fn open(name: &str) -> Opened {
    open_in(name, Some("en"))
}

/// `name` in `lang`, or in the language already chosen (`None`).
fn open_in(name: &str, lang: Option<&str>) -> Opened {
    let s = scenario::load(name).expect("scenario");
    let w = AppWindow::new().expect("window");
    if let Some(lang) = lang {
        ui::set_language(lang);
    }
    ui::apply(&w, &theme::fallback(false));
    w.window().set_size(LogicalSize::new(1440.0, 900.0));
    let (app, mock) = scenario::open(&s, &w, None, Levels::default());
    w.show().expect("show");
    settle();
    (w, app, mock)
}

/// `name` with its link being made or its hovered link, as its snapshot
/// shows it.
fn hovered(name: &str) -> Opened {
    let opened = open(name);
    let s = scenario::load(name).expect("scenario");
    assert!(scenario::hover(&s, &opened.1));
    settle();
    opened
}

fn key(w: &AppWindow, k: impl Into<SharedString>) {
    let text: SharedString = k.into();
    w.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    w.window().dispatch_event(WindowEvent::KeyReleased { text });
}

/// `k` with Ctrl (and Shift) held.
fn ctrl_shift(w: &AppWindow, shift: bool, k: &str) {
    let hold = |t: SharedString, down: bool| {
        w.window().dispatch_event(if down {
            WindowEvent::KeyPressed { text: t }
        } else {
            WindowEvent::KeyReleased { text: t }
        });
    };
    hold(Key::Control.into(), true);
    if shift {
        hold(Key::Shift.into(), true);
    }
    key(w, k);
    if shift {
        hold(Key::Shift.into(), false);
    }
    hold(Key::Control.into(), false);
}

fn ctrl(w: &AppWindow, k: &str) {
    ctrl_shift(w, false, k);
}

fn click(w: &AppWindow, e: &ElementHandle) {
    let (p, s) = (e.absolute_position(), e.size());
    click_at(w, LogicalPosition::new(p.x + s.width / 2.0, p.y + 10.0));
}

/// A left click at `position` in the window.
fn click_at(w: &AppWindow, position: LogicalPosition) {
    w.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    for down in [true, false] {
        w.window().dispatch_event(if down {
            WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            }
        } else {
            WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            }
        });
    }
}

fn settle() {
    mock_elapsed_time(std::time::Duration::from_millis(50));
}

fn has(w: &AppWindow, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(w, label)
        .next()
        .is_some()
}

fn on(mock: &Mock) -> bool {
    mock.config().expect("config").junction[0].enabled
}

#[test]
fn the_main_screen_states_work_from_the_keyboard_and_pointer() {
    i_slint_backend_testing::init_no_event_loop();

    // Board 18: off, a banner says so, nothing is linked; Space turns it
    // back on and the links return.
    let (w, app, mock) = open("junctionOff");
    let view = w.global::<View>();
    assert!(!view.get_junction_on());
    assert!(has(&w, "Junction is off — apps see silence"));
    assert_eq!(view.get_links().row_count(), 0);
    assert!(
        app.borrow().main().expect("main").inputs.len() == 3,
        "its cards stay"
    );
    key(&w, " ");
    settle();
    assert!(on(&mock));
    assert!(view.get_junction_on());
    assert!(!has(&w, "Junction is off — apps see silence"));
    assert!(view.get_links().row_count() > 0);
    // Space again turns it off, and on once more.
    key(&w, " ");
    settle();
    assert!(!on(&mock) && !view.get_junction_on());
    key(&w, " ");
    settle();
    assert!(on(&mock));
    // Off from its sidebar switch, on again from the banner's button.
    view.invoke_junction_toggled("virtual-mic-for-zoom".into(), false);
    settle();
    assert!(!on(&mock) && !view.get_junction_on());
    ElementHandle::find_by_accessible_label(&w, "Turn on")
        .next()
        .expect("Turn on")
        .invoke_accessible_default_action();
    settle();
    assert!(on(&mock));
    drop((w, app, mock));

    // Board 17: Ctrl+M opens the Add Listen output picker; added outputs
    // are refused; Enter adds the default output; Esc closes.
    let (w, _app, mock) = open("addListen");
    let view = w.global::<View>();
    assert!(view.get_picker_open() && view.get_picker_listen());
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_picker_open());
    ctrl(&w, "m");
    settle();
    assert!(view.get_picker_open() && view.get_picker_listen());
    let items = view.get_picker_items();
    let texts: Vec<String> = (0..items.row_count())
        .filter_map(|i| items.row_data(i))
        .map(|i| i.text.to_string())
        .collect();
    assert_eq!(
        texts,
        [
            "Default output (follows system)",
            "Built-in Audio Analog Stereo",
            "HDMI Output"
        ]
    );
    let listens = |m: &Mock| m.config().expect("config").junction[0].listen.clone();
    view.invoke_picker_picked(2);
    settle();
    assert_eq!(listens(&mock).len(), 2, "HDMI Output is heard already");
    key(&w, "\n");
    settle();
    assert!(!view.get_picker_open());
    let l = listens(&mock);
    assert_eq!(l.len(), 3);
    assert_eq!(
        (l[2].id.as_str(), l[2].target.as_str()),
        ("default", "default")
    );
    drop((w, _app, mock));

    // Board 11: the empty Listen column's button opens it too. The Bus
    // rows have free ports on both sides.
    let (w, _app, mock) = open("emptyJunction");
    let view = w.global::<View>();
    let sides: Vec<(i32, SharedString)> =
        view.get_ports().iter().map(|p| (p.side, p.state)).collect();
    assert_eq!(
        sides,
        [
            (0, "free".into()),
            (1, "free".into()),
            (0, "free".into()),
            (1, "free".into())
        ]
    );
    ElementHandle::find_by_accessible_label(&w, "Add listen output")
        .next()
        .expect("the empty state's button")
        .invoke_accessible_default_action();
    settle();
    assert!(view.get_picker_open() && view.get_picker_listen());
    key(&w, "\n");
    settle();
    let c = mock.config().expect("config");
    let j = c
        .junction
        .iter()
        .find(|j| j.id == "new-junction")
        .expect("selected");
    assert_eq!(j.listen.len(), 1);
    drop((w, _app, mock));

    // Board 16: Enter adds the stereo pair; Ctrl+Shift+N opens it again,
    // ↓ picks mono; Esc and a click outside add nothing.
    let (w, _app, mock) = open("addBus");
    let view = w.global::<View>();
    let channels = |m: &Mock| m.config().expect("config").junction[0].bus.channels;
    assert!(view.get_adding_bus());
    assert!(has(&w, "Apps that pick this Junction see 6 channels."));
    key(&w, "\n");
    settle();
    assert!(!view.get_adding_bus());
    assert_eq!(channels(&mock), 6);
    ctrl_shift(&w, true, "N");
    settle();
    assert!(view.get_adding_bus());
    // Tab and Shift+Tab stay in the popover: Cancel, Add, back to the
    // choice (↓ picks Mono there), and from the choice back past Add and
    // Cancel to it again (↑ picks the pair).
    for _ in 0..3 {
        key(&w, Key::Tab);
    }
    key(&w, Key::DownArrow);
    assert!(has(&w, "Apps that pick this Junction see 7 channels."));
    key(&w, Key::Backtab);
    key(&w, Key::UpArrow);
    assert!(
        has(&w, "Apps that pick this Junction see 7 channels."),
        "Shift+Tab left the choice for Add"
    );
    key(&w, Key::Backtab);
    key(&w, Key::Backtab);
    key(&w, Key::UpArrow);
    assert!(has(&w, "Apps that pick this Junction see 8 channels."));
    assert!(view.get_adding_bus());
    key(&w, Key::DownArrow);
    assert!(has(&w, "Apps that pick this Junction see 7 channels."));
    key(&w, "\n");
    settle();
    assert_eq!(channels(&mock), 7);
    ElementHandle::find_by_accessible_label(&w, "Add Bus channels")
        .next()
        .expect("+ on Bus")
        .invoke_accessible_default_action();
    settle();
    assert!(view.get_adding_bus());
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_adding_bus());
    assert_eq!(channels(&mock), 7);
    // A Bus card's menu removes its mono channel or its pair (owner,
    // 2026-12-01): 1–2, 3–4, 5–6, 7 → 3–4, 5–6 are left as 1–4.
    _app.borrow_mut().card_remove(1, 3);
    settle();
    assert_eq!(channels(&mock), 6);
    _app.borrow_mut().card_remove(1, 0);
    settle();
    assert_eq!(channels(&mock), 4);
    // Del on a focused Bus card does the same; the last pair stays.
    let card = |label: &str| {
        ElementHandle::find_by_accessible_label(&w, label)
            .next()
            .expect(label)
    };
    click(&w, &card("Ch 3–4"));
    settle();
    key(&w, Key::Delete);
    settle();
    assert_eq!(channels(&mock), 2);
    click(&w, &card("Ch 1–2"));
    settle();
    key(&w, Key::Delete);
    settle();
    assert_eq!(channels(&mock), 2, "a Bus keeps at least one channel");
    drop((w, _app, mock));

    // Board 15: Spotify's Options. Exclusive off, channel 1 to Bus 3 from
    // its select (↓ twice), Esc closes, Options opens it again, Del
    // removes the Input.
    let (w, app, mock) = open("inputOptions");
    let view = w.global::<View>();
    let spotify = |m: &Mock| {
        m.config().expect("config").junction[0]
            .input
            .iter()
            .find(|i| i.id == "spotify")
            .cloned()
    };
    assert!(view.get_options_open());
    assert!(has(&w, "Spotify options"));
    let feeds: Vec<i32> = (0..view.get_options_feeds().row_count())
        .filter_map(|i| view.get_options_feeds().row_data(i))
        .collect();
    assert_eq!(feeds, [1, 2]);
    ElementHandle::find_by_accessible_label(&w, "Exclusive")
        .find(|e| e.accessible_checkable() == Some(true))
        .expect("the Exclusive switch")
        .invoke_accessible_default_action();
    settle();
    assert!(!spotify(&mock).expect("spotify").exclusive);
    let select = ElementHandle::find_by_accessible_label(&w, "Channel 1 feeds")
        .next()
        .expect("channel 1's select");
    click(&w, &select);
    assert_eq!(select.accessible_expanded(), Some(true));
    key(&w, Key::DownArrow);
    key(&w, Key::DownArrow);
    key(&w, "\n");
    settle();
    assert_eq!(
        spotify(&mock).expect("spotify").links,
        Some(vec![[1, 3], [2, 2]])
    );
    assert_eq!(select.accessible_value().as_deref(), Some("Ch 3"));
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_options_open());
    view.invoke_options_toggled(0);
    settle();
    assert!(view.get_options_open());
    // Tab stays in Options: Exclusive, two selects, Remove input, back to
    // the top, and Exclusive again, which Space turns on.
    for _ in 0..6 {
        key(&w, Key::Tab);
    }
    key(&w, " ");
    settle();
    assert!(spotify(&mock).expect("spotify").exclusive, "Tab came round");
    assert!(view.get_options_open());
    key(&w, Key::Delete);
    settle();
    assert!(!view.get_options_open());
    assert!(spotify(&mock).is_none(), "removed");
    assert_eq!(app.borrow().main().expect("main").inputs.len(), 2);
    drop((w, app, mock));

    // Board 12: a Cable. Exclusive and Listen from their switches, the
    // Listen output from its select, the apps from Change app….
    let (w, _app, mock) = open("cable");
    let view = w.global::<View>();
    assert!(view.get_cable());
    assert_eq!(
        (view.get_cable_from().as_str(), view.get_cable_to().as_str()),
        ("Firefox", "OBS")
    );
    let cable = |m: &Mock| {
        m.config()
            .expect("config")
            .junction
            .into_iter()
            .find(|j| j.id == "firefox-to-obs")
            .expect("the Cable")
    };
    let switch = |label: &str| {
        ElementHandle::find_by_accessible_label(&w, label)
            .find(|e| e.accessible_checkable() == Some(true))
            .unwrap_or_else(|| panic!("the {label} switch"))
    };
    switch("Exclusive").invoke_accessible_default_action();
    settle();
    assert!(cable(&mock).input[0].exclusive);
    switch("Listen").invoke_accessible_default_action();
    settle();
    let l = cable(&mock).listen;
    assert_eq!((l.len(), l[0].target.as_str()), (1, "default"));
    assert!(view.get_cable_listen());
    let outputs: Vec<String> = (0..view.get_cable_outputs().row_count())
        .filter_map(|i| view.get_cable_outputs().row_data(i))
        .map(|s| s.to_string())
        .collect();
    let hdmi = outputs
        .iter()
        .position(|o| o == "HDMI Output")
        .expect("HDMI Output");
    view.invoke_cable_listen_target(i32::try_from(hdmi).expect("index"));
    settle();
    assert_eq!(
        cable(&mock).listen[0].target,
        "alsa_output.platform-hdmi.hdmi-stereo"
    );
    // From: the playing apps, Firefox taken; pick Spotify.
    let change: Vec<ElementHandle> =
        ElementHandle::find_by_accessible_label(&w, "Change app…").collect();
    assert_eq!(change.len(), 2);
    change[0].invoke_accessible_default_action();
    settle();
    assert!(view.get_picker_open());
    assert_eq!(view.get_picker_cable(), 1);
    let items = view.get_picker_items();
    let rows: Vec<(String, bool)> = (0..items.row_count())
        .filter_map(|i| items.row_data(i))
        .map(|i| (i.text.to_string(), i.added))
        .collect();
    assert!(rows.contains(&("Firefox".to_owned(), true)));
    let spotify = rows.iter().position(|r| r.0 == "Spotify").expect("Spotify");
    view.invoke_picker_picked(i32::try_from(spotify).expect("index"));
    settle();
    assert!(!view.get_picker_open());
    assert_eq!(
        cable(&mock).input[0].matcher.binary.as_deref(),
        Some("spotify")
    );
    // To: the recording apps; OBS is the one it has. Esc closes.
    change[1].invoke_accessible_default_action();
    settle();
    assert_eq!(view.get_picker_cable(), 2);
    assert_eq!(view.get_picker_items().row_count(), 1);
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_picker_open());
    drop((w, _app, mock));

    // Boards 13, 14: links from Soundux. Drag channel 1 onto Bus 1; then
    // Enter on channel 2, ↓ to the second target (Bus 2), Enter; Enter,
    // Esc makes nothing.
    let (w, _app, mock) = open("default");
    let view = w.global::<View>();
    let soundux = |m: &Mock| {
        m.config().expect("config").junction[0]
            .input
            .iter()
            .find(|i| i.id == "soundux")
            .and_then(|i| i.links.clone())
    };
    let centre = |label: &str| {
        let e = ElementHandle::find_by_accessible_label(&w, label)
            .next()
            .unwrap_or_else(|| panic!("{label}"));
        let (p, s) = (e.absolute_position(), e.size());
        LogicalPosition::new(p.x + s.width / 2.0, p.y + s.height / 2.0)
    };
    let (from, to) = (centre("Soundux channel 1"), centre("Bus channel 1 in"));

    w.window()
        .dispatch_event(WindowEvent::PointerMoved { position: from });
    w.window().dispatch_event(WindowEvent::PointerPressed {
        position: from,
        button: PointerEventButton::Left,
    });
    for t in [0.3, 0.7, 1.0] {
        let position =
            LogicalPosition::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        w.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
    }
    assert_eq!(view.get_linking(), 1);
    assert!(view.get_tip_visible(), "the tip names the link");
    w.window().dispatch_event(WindowEvent::PointerReleased {
        position: to,
        button: PointerEventButton::Left,
    });
    settle();
    assert_eq!(view.get_linking(), 0);
    assert_eq!(soundux(&mock), Some(vec![[1, 1], [1, 3], [2, 4]]));
    // A click focuses a port and links nothing.
    let port = ElementHandle::find_by_accessible_label(&w, "Soundux channel 2")
        .next()
        .expect("Soundux channel 2");
    click(&w, &port);
    settle();
    assert_eq!(view.get_linking(), 0);
    key(&w, "\n");
    assert_eq!(view.get_linking(), 2);
    key(&w, Key::DownArrow);
    key(&w, "\n");
    settle();
    assert_eq!(view.get_linking(), 0);
    assert_eq!(soundux(&mock), Some(vec![[1, 1], [1, 3], [2, 2], [2, 4]]));
    key(&w, "\n");
    assert_eq!(view.get_linking(), 2);
    key(&w, Key::Escape);
    settle();
    assert_eq!(view.get_linking(), 0);
    assert_eq!(soundux(&mock).map(|l| l.len()), Some(4));
    drop((w, _app, mock));

    // §7.4: Ctrl+2 selects the second Junction, Ctrl+1 the first; the
    // arrows move between cards (Space then toggles the one reached); Del
    // with the pointer on a link unlinks it.
    let (w, app, mock) = open("default");
    let view = w.global::<View>();
    ctrl(&w, "2");
    settle();
    assert_eq!(app.borrow().selected(), Some("firefox-to-obs"));
    ctrl(&w, "9");
    assert_eq!(app.borrow().selected(), Some("firefox-to-obs"), "no ninth");
    ctrl(&w, "1");
    settle();
    assert_eq!(app.borrow().selected(), Some("virtual-mic-for-zoom"));
    let config = |m: &Mock| m.config().expect("config").junction[0].clone();
    let spotify = ElementHandle::find_by_accessible_label(&w, "Spotify")
        .find(|e| e.accessible_role() == Some(AccessibleRole::ListItem))
        .expect("the Spotify card");
    click(&w, &spotify);
    key(&w, Key::DownArrow);
    key(&w, " ");
    settle();
    assert!(!config(&mock).input[1].enabled, "↓ to Soundux, Space");
    key(&w, Key::RightArrow);
    key(&w, Key::RightArrow);
    key(&w, " ");
    settle();
    assert!(
        !config(&mock)
            .listen
            .iter()
            .find(|l| l.id == "hdmi")
            .expect("hdmi")
            .enabled,
        "→ → past the Bus to HDMI Output, Space"
    );
    let point = {
        let a = app.borrow();
        let (m, l) = (a.main().expect("main"), a.layout().expect("layout"));
        let i = m
            .links
            .iter()
            .position(|k| k.owner == "builtin" && k.pair == [1, 1])
            .expect("Ch 1 → Built-in 1");
        l.curves[i].expect("drawn").at(0.5)
    };
    view.invoke_pointer_moved(point.x, point.y);
    assert!(view.get_tip_visible());
    key(&w, Key::Delete);
    settle();
    let builtin = config(&mock)
        .listen
        .into_iter()
        .find(|l| l.id == "builtin")
        .expect("builtin");
    assert_eq!(builtin.links, Some(vec![[2, 2]]));
    drop((w, app, mock));

    // Board 26: F2 opens the name selected; typing replaces it, Enter
    // saves. F2 again, Esc: the name stays. A double click on the title opens it too.
    let (w, _app, mock) = open("default");
    let view = w.global::<View>();
    let name = |m: &Mock| m.config().expect("config").junction[0].name.clone();
    key(&w, Key::F2);
    settle();
    assert!(view.get_renaming());
    assert!(has(&w, "Name"));
    for c in "Zoom Mic".chars() {
        key(&w, c.to_string());
    }
    key(&w, "\n");
    settle();
    assert!(!view.get_renaming());
    assert_eq!(name(&mock), "Zoom Mic");
    // Once: the field leaving focus as it closes must not save again (a
    // second Rename recreated the nodes twice in a few ms, and Omarchy's
    // shell crashed on the node that came and went).
    assert_eq!(mock.renames(), 1);
    key(&w, Key::F2);
    settle();
    key(&w, "x");
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_renaming());
    assert_eq!(name(&mock), "Zoom Mic");
    ElementHandle::find_by_accessible_label(&w, "Zoom Mic")
        .find(|e| {
            e.accessible_description()
                .is_some_and(|d| d.contains("rename"))
        })
        .expect("title")
        .invoke_accessible_default_action();
    settle();
    assert!(view.get_renaming());
    // A click on the empty canvas or beside the bars leaves the field: the
    // same name just closes it, a new one saves.
    for spot in [(1000.0, 820.0), (150.0, 800.0)] {
        let at = LogicalPosition::new(spot.0, spot.1);
        let before = mock.renames();
        click_at(&w, at);
        settle();
        assert!(!view.get_renaming(), "a click at {spot:?} closes the field");
        assert_eq!(mock.renames(), before);
        key(&w, Key::F2);
        settle();
        key(&w, "Y");
        click_at(&w, at);
        settle();
        assert!(!view.get_renaming());
        assert_eq!(name(&mock), "Y");
        key(&w, Key::F2);
        settle();
        for c in "Zoom Mic".chars() {
            key(&w, c.to_string());
        }
        key(&w, "\n");
        settle();
        ElementHandle::find_by_accessible_label(&w, "Zoom Mic")
            .find(|e| {
                e.accessible_description()
                    .is_some_and(|d| d.contains("rename"))
            })
            .expect("title")
            .invoke_accessible_default_action();
        settle();
    }
    drop((w, _app, mock));

    // Board 22: what goes with it and what stays; Esc keeps it, Ctrl+Delete
    // asks again, Ctrl+Enter deletes it.
    let (w, _app, mock) = open("deleteConfirm");
    let view = w.global::<View>();
    let count = |m: &Mock| m.config().expect("config").junction.len();
    assert!(view.get_confirming());
    assert!(has(&w, "Delete “Virtual Mic for Zoom”?"));
    assert!(has(&w, "3 Inputs · 12 Links"));
    assert!(has(&w, "Bus Ch 1–2, Ch 3–4 · 2 Listen outputs"));
    assert!(has(
        &w,
        "Spotify, Soundux and USB Microphone keep playing as before."
    ));
    // The pointer resting on Cancel shows its tip; closing the dialog takes
    // the tip with the button (it stayed on the canvas).
    let cancel = ElementHandle::find_by_accessible_label(&w, "Cancel")
        .next()
        .expect("cancel button");
    let (p, sz) = (cancel.absolute_position(), cancel.size());
    w.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(p.x + sz.width / 2.0, p.y + sz.height / 2.0),
    });
    mock_elapsed_time(std::time::Duration::from_millis(800));
    let tip = w.global::<TipLayer>();
    assert!(tip.get_shown());
    // Focus starts on Delete; Tab goes round the two buttons and stays in
    // the dialog: after Tab, Tab, Shift+Tab it is on Cancel, and Space
    // there keeps the Junction.
    for k in [Key::Tab, Key::Tab, Key::Backtab] {
        key(&w, k);
    }
    key(&w, " ");
    settle();
    assert!(!view.get_confirming(), "Cancel had the focus");
    assert_eq!(count(&mock), 2);
    ctrl(&w, &SharedString::from(Key::Delete));
    settle();
    assert!(view.get_confirming());
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_confirming());
    assert!(!tip.get_shown(), "the closed dialog's tip is gone");
    assert_eq!(count(&mock), 2);
    // Ctrl+Enter deletes from Cancel too.
    ctrl(&w, &SharedString::from(Key::Delete));
    settle();
    assert!(view.get_confirming());
    key(&w, Key::Tab);
    ctrl(&w, "\n");
    settle();
    assert_eq!(count(&mock), 1);
    drop((w, _app, mock));

    // Board 21: the menu on Duplicate, Enter copies the Junction after it;
    // the Menu key opens it again, ↓ ↓ Enter turns it off; Esc closes it;
    // Ctrl+D copies it too.
    let (w, _app, mock) = open("contextMenu");
    let view = w.global::<View>();
    let names = |m: &Mock| -> Vec<String> {
        m.config()
            .expect("config")
            .junction
            .iter()
            .map(|j| j.name.clone())
            .collect()
    };
    assert_eq!(view.get_menu_index(), 0);
    assert!(has(&w, "Export preset…"));
    key(&w, "\n");
    settle();
    assert_eq!(view.get_menu_index(), -1);
    assert_eq!(
        names(&mock)[..2],
        ["Virtual Mic for Zoom", "Virtual Mic for Zoom copy"]
    );
    key(&w, Key::Menu);
    settle();
    assert_eq!(view.get_menu_index(), 0);
    key(&w, Key::DownArrow);
    key(&w, Key::DownArrow);
    key(&w, "\n");
    settle();
    assert!(!on(&mock));
    key(&w, Key::Menu);
    settle();
    key(&w, Key::Escape);
    settle();
    assert_eq!(view.get_menu_index(), -1);
    ctrl(&w, "d");
    settle();
    assert_eq!(names(&mock).len(), 4);
    drop((w, _app, mock));

    // Board 23: Spotify quit; its card and the counts wait for it.
    let (w, _app, _mock) = open("appClosed");
    assert_eq!(w.global::<View>().get_waiting(), 1);
    // Its ports wait, hollow.
    let waiting = w
        .global::<View>()
        .get_ports()
        .iter()
        .filter(|p| p.state == "waiting")
        .count();
    assert_eq!(waiting, 2);
    assert!(has(&w, "Waiting for Spotify…"));
    assert!(has(&w, "· 1 waiting"));
    drop((w, _app, _mock));

    // Board 27: a New Cable stays in the window until both apps are
    // chosen: Enter picks Discord, the To picker opens, Enter picks OBS
    // and the Cable is written and selected.
    let (w, app, mock) = open("newCable");
    let view = w.global::<View>();
    assert_eq!(app.borrow().selected(), Some(junc_gui::app::DRAFT));
    assert!(view.get_cable_draft());
    assert!(has(&w, "No app yet"));
    assert_eq!(mock.config().expect("config").junction.len(), 2);
    assert_eq!(view.get_picker_cable(), 1);
    key(&w, "\n");
    settle();
    assert!(view.get_picker_open());
    assert_eq!(view.get_picker_cable(), 2);
    key(&w, "\n");
    settle();
    let config = mock.config().expect("config");
    let cable = config.junction.last().expect("cable");
    assert_eq!(cable.name, "New Cable");
    assert_eq!(cable.input[0].matcher.binary.as_deref(), Some("discord"));
    assert_eq!(
        cable.cable.as_ref().and_then(|c| c.to.binary.as_deref()),
        Some("obs")
    );
    assert_eq!(app.borrow().selected(), Some("new-cable"));
    assert!(!view.get_cable_draft());
    drop((w, app, mock));

    // Ctrl+Shift+K makes one; Delete drops it without asking juncd.
    let (w, app, mock) = open("default");
    ctrl_shift(&w, true, "K");
    settle();
    assert_eq!(app.borrow().selected(), Some(junc_gui::app::DRAFT));
    key(&w, Key::Escape);
    settle();
    w.global::<View>().invoke_delete_junction();
    settle();
    assert_ne!(app.borrow().selected(), Some(junc_gui::app::DRAFT));
    assert_eq!(mock.config().expect("config").junction.len(), 2);

    // The New button's menu makes a Cable too.
    ElementHandle::find_by_accessible_label(&w, "New")
        .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .expect("New")
        .invoke_accessible_default_action();
    settle();
    key(&w, Key::DownArrow);
    key(&w, "\n");
    settle();
    assert_eq!(app.borrow().selected(), Some(junc_gui::app::DRAFT));
    drop((w, app, mock));

    // Board 20: PipeWire does not answer. Doctor's rows show; L opens
    // juncd's journal; Enter checks again.
    let (w, _app, mock) = open("serviceDown");
    let view = w.global::<View>();
    assert!(has(&w, "Can't reach the audio service"));
    assert!(has(&w, "Audio service down"));
    assert_eq!(view.get_service_checks().row_count(), 2);
    key(&w, "l");
    assert!(mock.logs_opened());
    key(&w, "\n");
    assert!(view.get_checking());
    settle();
    assert!(!view.get_checking());
    drop((w, _app, mock));

    // Board 25: Settings asks systemd; the switch enables or disables
    // the unit; Esc leaves; Ctrl+, opens it again, a sidebar row leaves.
    let (w, _app, mock) = open("settings");
    let view = w.global::<View>();
    assert!(view.get_settings_open());
    assert!(view.get_service_known());
    assert!(view.get_start_at_login());
    view.invoke_start_at_login_changed(false);
    settle();
    assert!(!mock.start_at_login());
    assert!(!view.get_start_at_login());
    view.invoke_follow_theme_changed(false);
    assert!(!view.get_follow_theme());
    // Junctions shown to JACK apps: juncd's config, on by default.
    assert!(view.get_jack_ports_known());
    assert!(view.get_jack_ports());
    let jack = ElementHandle::find_by_accessible_label(&w, "Show Junctions to JACK apps")
        .find(|e| e.accessible_role() == Some(AccessibleRole::Switch))
        .expect("the JACK switch");
    jack.invoke_accessible_default_action();
    settle();
    assert!(!mock.config().expect("config").jack_ports);
    assert!(!view.get_jack_ports());
    // Show icon in tray: off leaves no tray, so closing would quit.
    assert!(view.get_show_tray());
    view.invoke_show_tray_changed(false);
    assert!(!view.get_show_tray());
    assert!(!_app.borrow().has_tray());
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_settings_open());
    ctrl(&w, ",");
    settle();
    assert!(view.get_settings_open());
    view.invoke_select("firefox-to-obs".into());
    settle();
    assert!(!view.get_settings_open());
    drop((w, _app, mock));

    // Board 24: two setups start checked, the loopback as a Cable; the
    // unconnected one is checked by hand, the Cable made a Junction, Enter
    // imports three; Esc imports nothing.
    let (w, _app, mock) = open("import");
    let view = w.global::<View>();
    let count = |m: &Mock| m.config().expect("config").junction.len();
    assert!(view.get_import_open());
    assert_eq!(view.get_import_count(), 2);
    assert!(has(&w, "Import 2"));
    let items = view.get_import_items();
    assert!(items.row_data(1).expect("loopback").as_cable);
    assert!(!items.row_data(2).expect("monitor").checked);
    view.invoke_import_toggled(2);
    view.invoke_import_cable(1, false);
    view.invoke_import_cable(0, true);
    assert!(
        !items.row_data(0).expect("sink").as_cable,
        "a sink cannot be a Cable"
    );
    assert_eq!(view.get_import_count(), 3);
    key(&w, "\n");
    settle();
    assert!(!view.get_import_open());
    let names: Vec<String> = mock
        .config()
        .expect("config")
        .junction
        .iter()
        .map(|j| j.name.clone())
        .collect();
    assert_eq!(
        names[2..],
        ["discord_mix", "firefox → obs", "stream_monitor"]
    );
    view.invoke_open_import();
    settle();
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_import_open());
    assert_eq!(count(&mock), 5);
    drop((w, _app, mock));

    // Board 31: Follow Omarchy off opens the picker: English first, then
    // the 46 languages; typing filters, Enter shows the UI in German; the
    // switch back on follows Omarchy (English here).
    let (w, _app, _mock) = open("langPicker");
    let view = w.global::<View>();
    assert!(!view.get_follow_language());
    assert!(view.get_lang_open());
    assert_eq!(view.get_lang_items().row_count(), 46);
    assert_eq!(
        view.get_lang_items().row_data(0).expect("current").text,
        "English"
    );
    let at = |i: i32| {
        view.get_lang_items()
            .row_data(usize::try_from(i).expect("row"))
            .expect("row")
            .text
    };
    assert_eq!(at(view.get_lang_cursor()), "Dansk", "the fixture's cursor");
    // Opened again, the cursor starts past the language in use.
    _app.borrow_mut().open_language_picker();
    settle();
    assert_eq!(view.get_lang_cursor(), 1);
    for c in "deu".chars() {
        key(&w, c.to_string());
    }
    settle();
    assert_eq!(view.get_lang_items().row_count(), 1);
    key(&w, "\n");
    settle();
    assert!(!view.get_lang_open());
    assert_eq!(view.get_language_name(), "Deutsch");
    assert!(has(&w, "Einstellungen"));
    view.invoke_follow_language_changed(true);
    settle();
    assert!(view.get_follow_language());
    assert_eq!(view.get_language_name(), "English");
    assert!(has(&w, "Settings"));

    // Board 32: Omarchy set to Arabic shows English until RTL (PRD).
    let sources = junc_l10n::Sources {
        explicit: None,
        omarchy_file: None,
        env: vec!["ar_EG.UTF-8".to_owned()],
    };
    ui::set_language(&junc_l10n::resolve(&sources));
    let (w, _app, _mock) = open_in("default", None);
    assert!(has(&w, "Delete"), "Arabic shows English");
    drop((w, _app, _mock));

    // Board 37: Virtual Mic for Zoom is the default input; ↓ Space makes
    // it the default output instead, Space again none; Esc closes.
    let (w, _app, mock) = open("useDefault");
    let view = w.global::<View>();
    let role = |m: &Mock| m.config().expect("config").junction[0].default;
    assert_eq!(view.get_default_role(), "input");
    assert!(view.get_defaults_open());
    assert_eq!(role(&mock), junc_core::model::DefaultRole::Input);
    key(&w, Key::DownArrow);
    key(&w, " ");
    settle();
    assert_eq!(role(&mock), junc_core::model::DefaultRole::Output);
    assert_eq!(view.get_default_role(), "output");
    key(&w, " ");
    settle();
    assert_eq!(role(&mock), junc_core::model::DefaultRole::None);
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_defaults_open());
    drop((w, _app, mock));

    // Board 39: another tool removed USB Microphone 2 → Ch 2; the banner
    // names it, Enter restores it.
    let (w, _app, mock) = open("linkOverridden");
    let view = w.global::<View>();
    assert_eq!(
        view.get_overridden(),
        "Another app removed the link USB Microphone 2 (R) → Ch 2"
    );
    key(&w, "\n");
    settle();
    assert_eq!(mock.resolved().as_deref(), Some("restore"));
    assert_eq!(view.get_overridden(), "");
    drop((w, _app, mock));

    // Board 38: the default input Junction was turned off; the toast says
    // what is the default now, Ctrl+Z turns it on and makes it the default
    // again.
    let (w, _app, mock) = open("defaultRestored");
    let view = w.global::<View>();
    assert_eq!(view.get_toast(), "Default input restored to USB Microphone");
    assert!(view.get_toast_undo());
    assert!(!on(&mock));
    ctrl(&w, "z");
    settle();
    assert!(on(&mock));
    assert_eq!(
        mock.config().expect("config").junction[0].default,
        junc_core::model::DefaultRole::Input
    );
    assert_eq!(view.get_toast(), "");
    drop((w, _app));

    // Board 35: the USB card gives 18 inputs in Pro Audio; Enter would add
    // its 2, Shift+Enter adds the card in Pro Audio.
    let (w, _app, mock) = open("proAudio");
    let view = w.global::<View>();
    let cursor = usize::try_from(view.get_picker_cursor()).expect("cursor");
    let row = view.get_picker_items().row_data(cursor).expect("row");
    assert_eq!(row.detail, "2 of 18 channels");
    assert_eq!(row.alt, "Use all channels");
    assert!(has(&w, "Switches the device to the Pro Audio profile"));
    let hold = |down: bool| {
        w.window().dispatch_event(if down {
            WindowEvent::KeyPressed {
                text: Key::Shift.into(),
            }
        } else {
            WindowEvent::KeyReleased {
                text: Key::Shift.into(),
            }
        });
    };
    hold(true);
    key(&w, "\n");
    hold(false);
    settle();
    let added = mock.config().expect("config").junction[0]
        .input
        .last()
        .cloned()
        .expect("input");
    assert_eq!(added.matcher.profile.as_deref(), Some("pro-audio"));
    assert_eq!(
        added.matcher.device.as_deref(),
        Some("alsa_card.usb-JUNC_Test_18in-00")
    );
    drop((w, _app, mock));

    // Board 40: a headset mic warns; Enter does not add it, Shift+Enter
    // adds it anyway.
    let (w, _app, mock) = open("btWarning");
    let view = w.global::<View>();
    let inputs = |m: &Mock| m.config().expect("config").junction[0].input.len();
    let before = inputs(&mock);
    assert!(has(&w, "Add anyway"));
    key(&w, "\n");
    settle();
    assert_eq!(inputs(&mock), before, "Enter does not add a warned mic");
    assert!(view.get_picker_open());
    w.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    key(&w, "\n");
    w.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    settle();
    assert_eq!(inputs(&mock), before + 1);
    drop((w, _app, mock));

    // Board 36: 18 channels in groups of eight, the first open; opening
    // In 9–16 gives each of its channels a row and a port.
    let (w, app, _mock) = open("multichannel");
    let view = w.global::<View>();
    let card = view
        .get_cards()
        .iter()
        .position(|c| c.title == "JUNC Test 18in")
        .expect("card");
    let rows = |v: &View| v.get_cards().row_data(card).expect("card").rows.row_count();
    let ports = |v: &View| {
        v.get_ports()
            .iter()
            .filter(|p| p.column == 0 && p.owner == "JUNC Test 18in")
            .count()
    };
    assert_eq!(
        rows(&view),
        1 + 8 + 2,
        "In 1–8 open, In 9–16 and In 17–18 closed"
    );
    assert_eq!(ports(&view), 8 + 2);
    let index = view.get_cards().row_data(card).expect("card").index;
    view.invoke_group_toggled(index, 9);
    settle();
    assert_eq!(rows(&view), 1 + 8 + 1 + 8 + 1);
    assert_eq!(ports(&view), 8 + 8 + 1);
    assert!(
        app.borrow()
            .main()
            .is_some_and(|m| m.inputs[2].groups[1].expanded)
    );
    drop((w, app, _mock));

    // Board 47: the config file does not validate; the banner says where,
    // Open file opens it, Esc dismisses it.
    let (w, _app, mock) = open("configError");
    let view = w.global::<View>();
    assert_eq!(
        view.get_config_error(),
        "Config error in junctions.toml line 14: unknown key 'volum'. Using last good config."
    );
    view.invoke_open_config();
    assert!(
        mock.opened()
            .is_some_and(|f| f.ends_with(".config/junc/junctions.toml"))
    );
    key(&w, Key::Escape);
    settle();
    assert_eq!(view.get_config_error(), "");
    drop((w, _app, mock));

    // Board 43: juncd was updated; What's new opens the release notes.
    let (w, _app, mock) = open("updated");
    let view = w.global::<View>();
    assert_eq!(view.get_toast(), "JUNC updated to 1.1 · audio kept running");
    view.invoke_open_news();
    assert!(
        mock.opened()
            .is_some_and(|u| u.ends_with("/releases/tag/v1.1"))
    );
    assert_eq!(view.get_toast(), "");
    drop((w, _app, mock));

    // Board 49: Mic + App with the mic picked and the app's picker open;
    // Enter picks Discord, Enter creates the Junction from the template.
    let (w, app, mock) = open("templateSlots");
    let view = w.global::<View>();
    let count = |m: &Mock| m.config().expect("config").junction.len();
    let before = count(&mock);
    assert_eq!(view.get_onboarding(), 3);
    assert!(view.get_slot_picker_open());
    assert!(!view.get_slot_ready());
    key(&w, "\n");
    settle();
    assert!(view.get_slot_ready());
    key(&w, "\n");
    settle();
    assert_eq!(view.get_onboarding(), 0);
    let config = mock.config().expect("config");
    assert_eq!(count(&mock), before + 1);
    let made = config.junction.last().expect("made");
    assert!(made.input.iter().any(|i| i.matcher.device.as_deref()
        == Some("alsa_input.usb-Generic_USB_Microphone-00.analog-stereo")));
    assert!(
        made.input
            .iter()
            .any(|i| i.matcher.binary.as_deref() == Some("discord"))
    );
    assert_eq!(app.borrow().selected(), Some(made.id.as_str()));
    drop((w, app, mock));

    // Board 46: the preset's parts, the USB mic and HDMI Output tied to
    // this machine; Enter exports to the presets folder; Ctrl+E opens it.
    let (w, _app, mock) = open("exportPreset");
    let view = w.global::<View>();
    assert!(view.get_export_open());
    assert_eq!(view.get_export_file(), "virtual-mic-for-zoom.junc.toml");
    let devices: Vec<bool> = view.get_export_rows().iter().map(|r| r.device).collect();
    assert_eq!(
        devices,
        [true, false, false, true],
        "Inputs, Bus, Links, Listen"
    );
    key(&w, "\n");
    settle();
    assert!(!view.get_export_open());
    assert!(
        mock.exported()
            .is_some_and(|p| p.ends_with("presets/virtual-mic-for-zoom.junc.toml"))
    );
    assert!(view.get_toast().starts_with("Exported to "));
    ctrl(&w, "e");
    settle();
    assert!(view.get_export_open());
    drop((w, _app, mock));

    // Board 48: the New menu on From template…, the six built-in
    // templates and the fixtures' preset beside it; ← and Esc come back
    // to the menu, → and Enter open the flyout again; the preset (no
    // slots) is added as it is; Ctrl+I lists presets only.
    let (w, app, mock) = open("newMenu");
    let view = w.global::<View>();
    let count = |m: &Mock| m.config().expect("config").junction.len();
    let before = count(&mock);
    assert!(view.get_new_menu());
    assert_eq!(view.get_new_cursor(), 2);
    assert!(view.get_tpl_open());
    assert_eq!(view.get_tpl_items().row_count(), 7);
    key(&w, Key::LeftArrow);
    settle();
    assert!(!view.get_tpl_open(), "← goes back");
    assert!(view.get_new_menu());
    key(&w, Key::RightArrow);
    settle();
    assert!(view.get_tpl_open(), "→ opens the flyout");
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_tpl_open(), "Esc goes back");
    assert!(view.get_new_menu());
    key(&w, Key::UpArrow);
    key(&w, Key::UpArrow);
    key(&w, Key::UpArrow);
    assert_eq!(view.get_new_cursor(), 0);
    key(&w, Key::RightArrow);
    settle();
    assert!(!view.get_tpl_open(), "only From template… has a flyout");
    key(&w, Key::DownArrow);
    key(&w, Key::DownArrow);
    key(&w, "\n");
    settle();
    assert!(view.get_tpl_open());
    // A template with slots asks for them; Back returns to the picker it
    // came from, not to onboarding's starting points.
    view.set_tpl_cursor(2);
    key(&w, "\n");
    settle();
    assert_eq!(view.get_onboarding(), 3);
    ElementHandle::find_by_accessible_label(&w, "Back")
        .next()
        .expect("Back")
        .invoke_accessible_default_action();
    settle();
    assert_eq!(view.get_onboarding(), 0, "not onboarding's step 2");
    assert!(view.get_tpl_open(), "back in the template picker");
    view.set_tpl_cursor(6);
    key(&w, "\n");
    settle();
    assert!(!view.get_tpl_open());
    assert!(!view.get_new_menu());
    assert_eq!(count(&mock), before + 1);
    assert_eq!(app.borrow().selected(), Some("virtual-mic-for-zoom-2"));
    ctrl(&w, "i");
    settle();
    assert_eq!(view.get_tpl_items().row_count(), 1);
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_tpl_open());
    // The New button opens the menu on Junction; Enter makes one.
    let new = ElementHandle::find_by_accessible_label(&w, "New")
        .next()
        .expect("New");
    click(&w, &new);
    settle();
    assert!(view.get_new_menu());
    assert_eq!(view.get_new_cursor(), 0);
    let before = count(&mock);
    key(&w, "\n");
    settle();
    assert!(!view.get_new_menu());
    assert_eq!(count(&mock), before + 1, "a new Junction");
    // Cable: a draft Cable in the window.
    click(&w, &new);
    settle();
    key(&w, Key::DownArrow);
    key(&w, "\n");
    settle();
    assert!(!view.get_new_menu());
    assert_eq!(app.borrow().selected(), Some(junc_gui::app::DRAFT));
    // Import preset…: the presets alone.
    click(&w, &new);
    settle();
    for _ in 0..3 {
        key(&w, Key::DownArrow);
    }
    key(&w, "\n");
    settle();
    assert!(!view.get_new_menu());
    assert!(view.get_tpl_open());
    assert_eq!(view.get_tpl_items().row_count(), 1);
    drop((w, app, mock));

    // Board 42: one issue among doctor's checks; R runs them again; Esc
    // goes back to Settings.
    let (w, _app, _mock) = open("doctorIssue");
    let view = w.global::<View>();
    assert!(view.get_doctor_open());
    assert_eq!(view.get_doctor_issues(), 1);
    assert_eq!(view.get_doctor_items().row_count(), 5);
    assert!(has(
        &w,
        "1 issue found. Audio works, but this one costs quality and a little latency."
    ));
    // The clock in numbers, the services in the GUI's words.
    let said = |name: &str| {
        ElementHandle::find_by_accessible_label(&w, name)
            .next()
            .and_then(|e| e.accessible_description())
            .map(|d| d.to_string())
    };
    assert_eq!(
        said("Quantum").as_deref(),
        Some("ok: 1024 at 48 kHz · about 21 ms per buffer")
    );
    assert_eq!(
        said("PipeWire").as_deref(),
        Some("ok: Audio server · running")
    );
    key(&w, "r");
    assert!(view.get_doctor_checking());
    settle();
    assert!(!view.get_doctor_checking());
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_doctor_open());
    assert!(view.get_settings_open());
    drop((w, _app, _mock));

    // Board 41: the report's first lines; Enter copies all of it; Save
    // writes it to ~/junc-bug-report.md.
    let (w, _app, mock) = open("bugReport");
    let view = w.global::<View>();
    assert!(view.get_report_open());
    assert!(view.get_report_preview().starts_with("junc 0.1.0"));
    key(&w, "\n");
    settle();
    assert!(!view.get_report_open());
    assert!(
        mock.copied()
            .is_some_and(|t| t.starts_with("## JUNC bug report"))
    );
    view.invoke_open_report();
    settle();
    view.invoke_report_save();
    assert!(
        mock.saved()
            .is_some_and(|p| p.ends_with("junc-bug-report.md"))
    );
}

#[test]
fn link_modes_mark_their_ports_and_the_hovered_link_its_ends() {
    i_slint_backend_testing::init_no_event_loop();
    let states = |w: &AppWindow| -> Vec<(SharedString, bool, bool)> {
        w.global::<View>()
            .get_ports()
            .iter()
            .map(|p| (p.state, p.dim, p.ring))
            .collect()
    };
    let count = |v: &[(SharedString, bool, bool)],
                 f: &dyn Fn(&(SharedString, bool, bool)) -> bool| {
        v.iter().filter(|p| f(p)).count()
    };

    // Board 14: the source and the target ringed, the target among the
    // Bus inputs, everything else dimmed; the source card drawn focused;
    // the tip under the Bus column.
    let (w, app, _mock) = hovered("linkKeys");
    let view = w.global::<View>();
    let ports = states(&w);
    assert_eq!(count(&ports, &|p| p.2), 2, "two rings");
    assert_eq!(count(&ports, &|p| p.0 == "source"), 1);
    // Ch 1–4 in, less Ch 3, which Soundux 1 feeds already.
    assert_eq!(count(&ports, &|p| p.0 == "valid"), 3, "the Bus inputs");
    assert_eq!(count(&ports, &|p| p.1), ports.len() - 4, "the rest dimmed");
    let sources: Vec<SharedString> = view
        .get_cards()
        .iter()
        .filter(|c| c.source)
        .map(|c| c.title)
        .collect();
    assert_eq!(sources, ["Soundux"]);
    let l = app.borrow().layout().cloned().expect("layout");
    let bottom = l.bus.iter().map(|r| r.y + r.h).fold(0.0, f32::max);
    assert!((view.get_tip_x() - l.columns[1].0).abs() < 0.5);
    assert!((view.get_tip_y() - bottom - 12.0).abs() < 0.5);
    drop((w, app, _mock));

    // Board 13: by the pointer, the target under it filled, no rings.
    let (w, _app, _mock) = hovered("linkDrag");
    let ports = states(&w);
    assert_eq!(count(&ports, &|p| p.2), 0);
    assert_eq!(count(&ports, &|p| p.0 == "snap"), 1);
    assert!(w.global::<View>().get_cards().iter().all(|c| !c.source));
    drop((w, _app, _mock));

    // Board 6: the hovered link's two ports, enlarged; nothing dimmed.
    let (w, _app, _mock) = hovered("wireHover");
    let ports = states(&w);
    assert_eq!(count(&ports, &|p| p.0 == "hot"), 2);
    assert_eq!(count(&ports, &|p| p.1), 0);
}

/// The last Input's Options near the window's bottom open above its card,
/// whole, not cut off by the bottom bar; a short window shows them all.
#[test]
fn the_last_inputs_options_fit_the_window() {
    i_slint_backend_testing::init_no_event_loop();
    let (w, app, _mock) = open("default");
    for (width, height) in [(1440.0, 900.0), (1256.0, 750.0), (1440.0, 640.0)] {
        w.window().set_size(LogicalSize::new(width, height));
        settle();
        let last = w.global::<View>().get_cards().row_count();
        let inputs = (0..last)
            .filter(|&i| {
                w.global::<View>()
                    .get_cards()
                    .row_data(i)
                    .is_some_and(|c| c.column == 0)
            })
            .count();
        app.borrow_mut()
            .toggle_options(i32::try_from(inputs - 1).expect("index"));
        settle();
        let panel = ElementHandle::find_by_accessible_label(&w, "USB Microphone options")
            .next()
            .expect("the Options panel");
        let (p, s) = (panel.absolute_position(), panel.size());
        assert!(
            p.y >= 0.0,
            "{height}: the panel starts in the window ({})",
            p.y
        );
        // The bottom bar is about 56 px high.
        assert!(
            p.y + s.height <= height - 56.0,
            "{height}: the panel ends above the bottom bar ({} + {})",
            p.y,
            s.height
        );
        app.borrow_mut()
            .toggle_options(i32::try_from(inputs - 1).expect("index"));
        settle();
    }
}

#[test]
fn esc_leaves_settings_after_a_resize_rebuilt_what_had_the_focus() {
    i_slint_backend_testing::init_no_event_loop();
    // Owner's report: the window went from half the screen to all of it
    // and Esc did nothing until a click on an empty spot.
    // Tall enough that every row of Settings is on screen at 700 px wide.
    for (from, to) in [(1440.0, 1440.0), (1440.0, 700.0), (700.0, 1440.0)] {
        for label in [
            "Source code",
            "Start at login",
            "Follow Omarchy theme",
            "Open logs",
            "Close",
        ] {
            let (w, _app, mock) = open("settings");
            let view = w.global::<View>();
            w.window().set_size(LogicalSize::new(from, 1000.0));
            settle();
            let e = ElementHandle::find_by_accessible_label(&w, label)
                .next()
                .expect(label);
            if label == "Close" {
                // Focus it from the keyboard instead: a click closes.
                key(&w, "\t");
            } else {
                click(&w, &e);
            }
            settle();
            w.window().set_size(LogicalSize::new(to, 1000.0));
            settle();
            if !view.get_settings_open() {
                drop((w, _app, mock));
                continue;
            }
            key(&w, Key::Escape);
            settle();
            assert!(
                !view.get_settings_open(),
                "{label}: {from} → {to}: Esc did nothing"
            );
            drop((w, _app, mock));
        }
    }
}

#[test]
fn show_listen_is_kept_in_the_state_file() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = std::env::temp_dir().join(format!("junc-show-listen-{}", std::process::id()));
    let file = dir.join("gui.toml");
    junc_gui::onboarding::mark_done(&file).expect("state file");
    let (w, app, mock) = open("default");
    app.borrow_mut().onboard_with(file.clone());
    let view = w.global::<View>();
    assert!(view.get_show_listen());
    view.set_show_listen(false);
    settle();
    assert_eq!(
        junc_gui::onboarding::flag(&file, "show_listen"),
        Some(false)
    );
    view.set_show_listen(true);
    settle();
    assert_eq!(junc_gui::onboarding::flag(&file, "show_listen"), Some(true));
    drop((w, app, mock));
    std::fs::remove_dir_all(&dir).expect("state dir");
}

#[test]
fn esc_leaves_settings_after_a_click_anywhere_on_it() {
    i_slint_backend_testing::init_no_event_loop();
    // A click on the screen's text or empty space left the focus with the
    // window's shortcuts, and Esc did nothing (owner, 2026-11-30).
    for (x, y) in [
        (688.0, 120.0),
        (688.0, 60.0),
        (1200.0, 800.0),
        (400.0, 300.0),
    ] {
        let (w, _app, mock) = open("settings");
        let view = w.global::<View>();
        click_at(&w, LogicalPosition::new(x, y));
        settle();
        assert!(view.get_settings_open());
        key(&w, Key::Escape);
        settle();
        assert!(!view.get_settings_open(), "a click at ({x}, {y})");
        drop((w, _app, mock));
    }
}

#[test]
fn tab_goes_round_menus_and_pickers_and_never_out() {
    i_slint_backend_testing::init_no_event_loop();
    // Owner, 2026-12-01: in every popup Tab and Shift+Tab stay inside. In
    // a menu or a picker they move through its rows like ↓ and ↑ and wrap.
    let (w, _app, mock) = open("contextMenu");
    let view = w.global::<View>();
    view.set_menu_cursor(0);
    key(&w, Key::Tab);
    assert_eq!(view.get_menu_cursor(), 1);
    key(&w, Key::Backtab);
    key(&w, Key::Backtab);
    let last = view.get_menu_cursor();
    assert!(last > 1, "Shift+Tab on the first row wraps to the last");
    key(&w, Key::Tab);
    assert_eq!(view.get_menu_cursor(), 0, "Tab on the last row wraps");
    assert_eq!(view.get_menu_index(), 0, "the menu is still open");
    drop((w, _app, mock));

    let (w, _app, mock) = open("commandPalette");
    let view = w.global::<View>();
    assert!(view.get_palette_open());
    let start = view.get_palette_cursor();
    key(&w, Key::Tab);
    assert_eq!(view.get_palette_cursor(), start + 1);
    key(&w, Key::Backtab);
    assert_eq!(view.get_palette_cursor(), start);
    assert!(view.get_palette_open(), "the palette is still open");
    drop((w, _app, mock));
}

#[test]
fn the_palette_runs_every_command_not_only_the_common_ones() {
    i_slint_backend_testing::init_no_event_loop();
    // Owner, 2026-12-01: the New menu shows no keys, so Ctrl+K lists every
    // command, among them the default role, the templates and System check.
    let (w, _app, mock) = open("useDefault");
    let view = w.global::<View>();
    let role = |m: &Mock| m.config().expect("config").junction[0].default;
    key(&w, Key::Escape);
    settle();
    let run = |words: &str| {
        ctrl(&w, "k");
        settle();
        assert!(view.get_palette_open());
        view.set_palette_search(words.into());
        view.invoke_palette_search_edited(words.into());
        settle();
        key(&w, "\n");
        settle();
    };
    run("default output");
    assert_eq!(role(&mock), junc_core::model::DefaultRole::Output);
    run("default output");
    assert_eq!(
        role(&mock),
        junc_core::model::DefaultRole::None,
        "again stops it, as in the Default menu"
    );
    run("template");
    assert!(view.get_tpl_open(), "From template… opens the templates");
    key(&w, Key::Escape);
    settle();
    run("system check");
    assert!(view.get_doctor_open());
    drop((w, _app, mock));
}

#[test]
fn the_empty_screen_buttons_work_and_a_click_shows_no_tip() {
    i_slint_backend_testing::init_no_event_loop();
    // Board 10: New Cable starts a draft Cable and asks for its app.
    let (w, app, _mock) = open("emptyNone");
    let view = w.global::<View>();
    let tip = w.global::<TipLayer>();
    let cable = ElementHandle::find_by_accessible_label(&w, "New Cable")
        .next()
        .expect("New Cable");
    click(&w, &cable);
    settle();
    assert!(app.borrow().selected().is_some(), "the draft is selected");
    assert!(view.get_picker_open(), "the picker asks for its app");
    assert!(!tip.get_shown(), "a click shows no tip");
    drop((w, app, _mock));

    // Import existing setups… opens the import dialog (F13).
    let (w, app, _mock) = open("emptyNone");
    let view = w.global::<View>();
    let import = ElementHandle::find_by_accessible_label(&w, "Import existing setups…")
        .next()
        .expect("Import");
    click(&w, &import);
    settle();
    assert!(view.get_import_open());
    drop((w, app, _mock));
}

/// Owner, 2026-12-12: "+" on Inputs clicked, then Esc, left "Add input"
/// on screen. The focus comes back to "+", without its tip; opened from
/// the keyboard, the focus brings the tip back as before (V4).
#[test]
fn esc_from_a_picker_the_pointer_opened_shows_no_tip() {
    i_slint_backend_testing::init_no_event_loop();
    let (w, _app, _mock) = open("default");
    let view = w.global::<View>();
    let tip = w.global::<TipLayer>();
    let plus = || {
        ElementHandle::find_by_accessible_label(&w, "Add input")
            .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
            .expect("+ on Inputs")
    };
    click(&w, &plus());
    settle();
    assert!(view.get_picker_open());
    // The pointer goes to the picker, off the button.
    w.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(5.0, 800.0),
    });
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_picker_open());
    assert!(!tip.get_shown(), "no tip after a click");

    plus().invoke_accessible_default_action();
    settle();
    assert!(view.get_picker_open());
    key(&w, Key::Escape);
    settle();
    assert!(tip.get_shown(), "the keyboard's focus shows the tip");
}

#[test]
fn del_enter_deletes_down_the_sidebar() {
    i_slint_backend_testing::init_no_event_loop();
    let (w, app, mock) = open("default");
    let view = w.global::<View>();
    let ids = |m: &Mock| -> Vec<String> {
        m.config()
            .expect("config")
            .junction
            .iter()
            .map(|j| j.id.clone())
            .collect()
    };
    let all = ids(&mock);
    assert!(all.len() >= 2, "the scenario has more than one Junction");
    let row = ElementHandle::find_by_accessible_label(&w, "Virtual Mic for Zoom")
        .find(|e| e.accessible_role() == Some(AccessibleRole::ListItem))
        .expect("sidebar row");
    click(&w, &row);
    settle();
    // Esc (or Cancel) keeps it, and Del still asks afterwards.
    key(&w, Key::Delete);
    settle();
    assert!(view.get_confirming(), "Del asks");
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_confirming());
    assert_eq!(ids(&mock), all);
    // Del, Enter: gone, the next one is selected, and Del asks for it.
    for n in 1..=all.len() {
        key(&w, Key::Delete);
        settle();
        assert!(view.get_confirming(), "Del asks ({n})");
        key(&w, "\n");
        settle();
        assert!(!view.get_confirming());
        let left = ids(&mock);
        assert_eq!(left, all[n..].to_vec(), "Enter deleted it ({n})");
        assert_eq!(app.borrow().selected(), left.first().map(String::as_str));
    }
}

#[test]
fn del_asks_for_a_new_junction_and_after_esc_on_the_canvas() {
    i_slint_backend_testing::init_no_event_loop();
    let (w, app, mock) = open("default");
    let view = w.global::<View>();
    let count = |m: &Mock| m.config().expect("config").junction.len();
    let before = count(&mock);
    // New, Enter: the new Junction is the sidebar's, so Del asks for it.
    let new = ElementHandle::find_by_accessible_label(&w, "New")
        .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .expect("New");
    click(&w, &new);
    settle();
    key(&w, "\n");
    settle();
    assert_eq!(count(&mock), before + 1, "a new Junction");
    let made = app.borrow().selected().map(str::to_owned);
    key(&w, Key::Delete);
    settle();
    assert!(view.get_confirming(), "Del asks for the new Junction");
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_confirming());
    assert_eq!(app.borrow().selected().map(str::to_owned), made);
    assert_eq!(count(&mock), before + 1, "Esc kept it");
    drop((w, app, mock));

    // A card focused on the canvas: Esc gives the keys back to the sidebar,
    // and Del asks for the selected Junction (not the card's Input).
    let (w, _app, mock) = open("default");
    let view = w.global::<View>();
    let inputs = |m: &Mock| m.config().expect("config").junction[0].input.len();
    let had = inputs(&mock);
    let card = ElementHandle::find_by_accessible_label(&w, "Spotify")
        .find(|e| e.accessible_role() == Some(AccessibleRole::ListItem))
        .expect("card");
    click(&w, &card);
    settle();
    key(&w, Key::Escape);
    settle();
    key(&w, Key::Delete);
    settle();
    assert!(view.get_confirming(), "Del asks for the Junction");
    assert_eq!(inputs(&mock), had, "the card's Input stays");
}

#[test]
fn open_options_hold_the_canvas_still() {
    i_slint_backend_testing::init_no_event_loop();
    // A short window: the canvas scrolls.
    let (w, _app, _mock) = open("inputOptionsMiddle");
    w.window().set_size(LogicalSize::new(1256.0, 600.0));
    settle();
    let view = w.global::<View>();
    assert!(view.get_options_open());
    let card = || {
        ElementHandle::find_by_accessible_label(&w, "Spotify")
            .find(|e| e.accessible_role() == Some(AccessibleRole::ListItem))
            .expect("card")
            .absolute_position()
            .y
    };
    let wheel = || {
        w.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(900.0, 300.0),
            delta_x: 0.0,
            delta_y: -200.0,
        });
        settle();
    };
    let before = card();
    wheel();
    assert!(view.get_options_open());
    assert!((card() - before).abs() < 0.5, "held while Options are open");
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_options_open());
    wheel();
    assert!(card() < before - 1.0, "the wheel scrolls once they close");
}

/// Owner, 2026-12-12: the Add Input picker's menu. "Select
/// application…" first, then the running apps (Telegram runs silent),
/// system audio, hardware inputs, Junctions; Chrome, not running, waits
/// behind the first row. Esc there goes back to the groups, Esc again
/// closes; picking Chrome there adds an Input by its launcher program.
#[test]
fn the_picker_goes_as_loopbacks_menu() {
    i_slint_backend_testing::init_no_event_loop();
    let (w, _app, mock) = open("picker");
    let view = w.global::<View>();
    let rows = |view: &View| -> Vec<(String, String)> {
        let items = view.get_picker_items();
        (0..items.row_count())
            .filter_map(|i| items.row_data(i))
            .map(|i| (i.group.to_string(), i.text.to_string()))
            .collect()
    };
    let main = rows(&view);
    assert_eq!(main[0], (String::new(), "Select application…".to_owned()));
    let groups: Vec<&str> = main
        .iter()
        .filter(|r| !r.0.is_empty())
        .map(|r| r.0.as_str())
        .collect();
    assert_eq!(
        groups,
        [
            "Running apps",
            "System audio",
            "Hardware inputs",
            "Junctions"
        ]
    );
    assert!(main.iter().any(|r| r.1 == "Telegram"), "running, silent");
    assert!(!main.iter().any(|r| r.1 == "Google Chrome"), "not running");

    view.invoke_picker_picked(0);
    settle();
    assert!(view.get_picker_open() && view.get_picker_browsing());
    let apps: Vec<String> = rows(&view).into_iter().map(|r| r.1).collect();
    assert_eq!(
        apps,
        ["Discord", "Google Chrome", "mpv Media Player", "Telegram"]
    );
    assert_eq!(rows(&view)[0].0, "Installed apps");
    key(&w, Key::Escape);
    settle();
    assert!(view.get_picker_open() && !view.get_picker_browsing());
    assert_eq!(rows(&view), main);
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_picker_open());

    view.invoke_open_picker();
    settle();
    view.invoke_picker_picked(0);
    settle();
    view.invoke_picker_picked(1);
    settle();
    mock.flush();
    assert!(!view.get_picker_open());
    let inputs = &mock.config().expect("config").junction[0].input;
    assert!(
        inputs
            .iter()
            .any(|i| i.matcher.binary.as_deref() == Some("google-chrome-stable"))
    );
}

#[test]
fn an_open_picker_shows_a_device_plugged_in_meanwhile() {
    i_slint_backend_testing::init_no_event_loop();
    // Owner, 2026-12-03: headphones connected while the Add Input picker
    // was open showed up only after closing and opening it again.
    let (w, app, _mock) = open("picker");
    let view = w.global::<View>();
    assert!(view.get_picker_open());
    let before = view.get_picker_items().row_count();
    let mut d = app.borrow().received().cloned().expect("describe");
    let mut c = d
        .candidates
        .iter()
        .find(|c| c.kind == "source")
        .cloned()
        .expect("a hardware input");
    c.node = "bluez_input.headset".into();
    c.description = "Headset Microphone".into();
    d.candidates.push(c);
    app.borrow_mut().update(Some(d));
    settle();
    assert!(view.get_picker_open());
    assert_eq!(view.get_picker_items().row_count(), before + 1);
}

#[test]
fn an_input_that_is_off_shows_no_exclusive_tag() {
    i_slint_backend_testing::init_no_event_loop();
    // Owner, 2026-12-03: "Exclusive" next to an off card's switch read as
    // the switch's name.
    let (w, _app, mock) = open("default");
    let view = w.global::<View>();
    assert!(has(&w, "Exclusive"), "Spotify is Exclusive and on");
    view.invoke_card_toggled(0, 0, false);
    settle();
    mock.flush();
    settle();
    assert!(!has(&w, "Exclusive"));
}

/// V12: the Default menu's "Microphone for apps". Chromium records from
/// Virtual Mic for Zoom; Discord from Music. ↓↓ to Chromium, Space lets it
/// go; ↓ to Discord (after it), Space moves it here from Music.
#[test]
fn the_default_menu_sets_an_apps_microphone() {
    i_slint_backend_testing::init_no_event_loop();
    let (w, _app, mock) = open("appMic");
    let view = w.global::<View>();
    let mic_for = |m: &Mock, j: usize| -> Vec<String> {
        m.config().expect("config").junction[j]
            .mic_for
            .iter()
            .filter_map(|a| a.binary.clone())
            .collect()
    };
    assert!(view.get_defaults_open());
    assert_eq!(view.get_mic_on(), 1);
    let names: Vec<String> = view
        .get_mic_apps()
        .iter()
        .map(|a| format!("{} {} {}", a.name, a.on, a.note))
        .collect();
    assert_eq!(
        names,
        [
            "Chromium true Recording",
            "Discord false Uses Music",
            "OBS false Recording"
        ]
    );
    // REAPER (JACK) picks the Junction's input itself, as on a Mac.
    assert_eq!(
        view.get_jack_hint(),
        "REAPER: pick “JUNC Virtual Mic for Zoom” as a track input."
    );
    assert!(has(&w, "Chromium") && has(&w, "Discord"));

    key(&w, Key::DownArrow);
    key(&w, Key::DownArrow);
    key(&w, " ");
    settle();
    assert!(mic_for(&mock, 0).is_empty());
    assert_eq!(view.get_mic_on(), 0);

    // The list keeps its rows; Discord is still the row after Chromium.
    key(&w, Key::DownArrow);
    key(&w, " ");
    settle();
    assert_eq!(mic_for(&mock, 0), ["Discord"]);
    assert!(mic_for(&mock, 1).is_empty(), "Music still has Discord");
    assert_eq!(view.get_mic_on(), 1);
    key(&w, Key::Escape);
    settle();
    assert!(!view.get_defaults_open());
}

/// V13 (B30): Chromium records from the Junction it plays into. Its card
/// says it feeds back and its Options say why; in the Add Input picker the
/// row warns, Enter does not take it and Shift+Enter does.
#[test]
fn an_app_that_records_from_the_junction_warns_of_feedback() {
    i_slint_backend_testing::init_no_event_loop();
    let (w, _app, _mock) = open("feedback");
    let view = w.global::<View>();
    let card = view
        .get_cards()
        .iter()
        .find(|c| c.column == 0 && c.id == "chromium")
        .expect("Chromium card");
    assert!(card.feedback);
    let mic = view
        .get_cards()
        .iter()
        .find(|c| c.column == 0 && c.id == "mic")
        .expect("mic card");
    assert!(!mic.feedback, "the USB mic does not record");
    assert!(view.get_options_feedback(), "Options of the Chromium card");
    // The card's own word is hidden from assistive tech (its description
    // says it); the Options say what it does.
    assert!(has(
        &w,
        "Chromium also records from this Junction: what it plays here comes back to it, \
         and a call hears itself. Turn this Input off, or give the call its own Junction."
    ));
    drop((w, _app, _mock));

    let (w, _app, mock) = open("feedbackPicker");
    let view = w.global::<View>();
    let inputs = |m: &Mock| m.config().expect("config").junction[0].input.len();
    let before = inputs(&mock);
    assert!(has(
        &w,
        "It also records from this Junction: what it plays would come back to it, \
         and a call would hear itself."
    ));
    assert!(has(&w, "Add anyway"));
    assert!(has(&w, "Choose another input"));
    key(&w, "\n");
    settle();
    assert_eq!(inputs(&mock), before, "Enter does not add a warned app");
    assert!(view.get_picker_open());
    w.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    key(&w, "\n");
    w.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    settle();
    assert_eq!(inputs(&mock), before + 1, "Shift+Enter adds it anyway");
    let added = mock.config().expect("config").junction[0]
        .input
        .last()
        .expect("input")
        .matcher
        .binary
        .clone();
    assert_eq!(added.as_deref(), Some("chromium"));
}

/// F23 (V7): the tray's "Capturing" row names the apps juncd reports in
/// `CaptureApps`, there is one check item per Junction, a click on one
/// turns it off, and a session that captures nothing has no such row.
#[test]
fn the_tray_says_what_is_captured_and_toggles_junctions() {
    use junc_gui::tray::{Entry, Event};
    i_slint_backend_testing::init_no_event_loop();
    let (w, app, mock) = open("default");
    let capture = app.borrow().capture_apps();
    assert!(!capture.is_empty(), "the default scenario captures Spotify");
    let entries = app.borrow().tray_entries();
    assert_eq!(
        entries.first(),
        Some(&Entry::Label(format!("Capturing: {}", capture.join(", "))))
    );
    let junctions: Vec<(String, bool)> = entries
        .iter()
        .filter_map(|e| match e {
            Entry::Junction { id, on, .. } => Some((id.clone(), *on)),
            _ => None,
        })
        .collect();
    let config = mock.config().expect("config");
    let want: Vec<(String, bool)> = config
        .junction
        .iter()
        .map(|j| (j.id.clone(), j.enabled))
        .collect();
    let sorted = |mut v: Vec<(String, bool)>| {
        v.sort();
        v
    };
    assert_eq!(sorted(junctions.clone()), sorted(want));
    let (id, on) = junctions.first().cloned().expect("a Junction");
    assert!(on);
    app.borrow_mut()
        .tray_event(&Event::Toggle(id.clone(), false));
    settle();
    let enabled = |m: &Mock| {
        let c = m.config().expect("config");
        c.junction.iter().find(|j| j.id == id).map(|j| j.enabled)
    };
    assert_eq!(enabled(&mock), Some(false), "the tray turned {id} off");
    drop((w, app, mock));

    let (_w, app, _mock) = open("emptyNone");
    assert!(
        !app.borrow()
            .tray_entries()
            .iter()
            .any(|e| matches!(e, Entry::Label(_))),
        "nothing captured, no Capturing row"
    );
}

/// Source code opens the browser: back in JUNC the clicked button shows
/// no tip, and a tip goes once a scroll moves its button (owner,
/// 2026-12-12: both stayed on screen).
#[test]
fn a_tip_neither_comes_back_after_another_window_nor_stays_through_a_scroll() {
    i_slint_backend_testing::init_no_event_loop();
    let (w, _app, mock) = open("settings");
    // Short enough that Settings scrolls; scrolled down to About, where
    // Source code is (off screen, the testing backend does not find it).
    w.window().set_size(LogicalSize::new(1440.0, 520.0));
    settle();
    w.window().dispatch_event(WindowEvent::PointerScrolled {
        position: LogicalPosition::new(800.0, 300.0),
        delta_x: 0.0,
        delta_y: -2000.0,
    });
    mock_elapsed_time(std::time::Duration::from_millis(400));
    let tip = w.global::<TipLayer>();
    let source = || {
        ElementHandle::find_by_accessible_label(&w, "Source code")
            .next()
            .expect("source code button")
    };
    let centre = |e: &ElementHandle| {
        let (p, sz) = (e.absolute_position(), e.size());
        LogicalPosition::new(p.x + sz.width / 2.0, p.y + sz.height / 2.0)
    };
    let at = centre(&source());
    w.window()
        .dispatch_event(WindowEvent::PointerMoved { position: at });
    mock_elapsed_time(std::time::Duration::from_millis(800));
    assert!(tip.get_shown(), "the pointer resting on it shows the tip");
    for e in [
        WindowEvent::PointerPressed {
            position: at,
            button: PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position: at,
            button: PointerEventButton::Left,
        },
    ] {
        w.window().dispatch_event(e);
    }
    mock_elapsed_time(std::time::Duration::from_millis(50));
    assert!(mock.opened().is_some(), "the click opened the source");
    assert!(!tip.get_shown(), "a click hides the tip");
    // The browser takes the keyboard and the pointer; then JUNC is back.
    w.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(false));
    w.window().dispatch_event(WindowEvent::PointerExited);
    mock_elapsed_time(std::time::Duration::from_millis(50));
    w.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    mock_elapsed_time(std::time::Duration::from_millis(800));
    assert!(!tip.get_shown(), "no tip for the button clicked before");

    // Hover again: the tip; a scroll moves the button and takes the tip.
    let before = source().absolute_position().y;
    let at = centre(&source());
    w.window()
        .dispatch_event(WindowEvent::PointerMoved { position: at });
    mock_elapsed_time(std::time::Duration::from_millis(800));
    assert!(tip.get_shown());
    w.window().dispatch_event(WindowEvent::PointerScrolled {
        position: at,
        delta_x: 0.0,
        delta_y: 60.0,
    });
    mock_elapsed_time(std::time::Duration::from_millis(400));
    assert!(
        (source().absolute_position().y - before).abs() > 1.0,
        "the scroll moved the button"
    );
    assert!(!tip.get_shown(), "the tip goes with the scroll");
}
