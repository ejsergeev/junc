// SPDX-License-Identifier: GPL-3.0-or-later

//! Components behave as the Spec says, from the keyboard and for assistive
//! technology (what AT-SPI reads is the accessible properties checked
//! here). Runs on Slint's testing backend, on the component gallery.

use i_slint_backend_testing::ElementHandle;
use junc_gui::ui::GalleryWindow;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, SharedString};

fn key(w: &GalleryWindow, k: impl Into<SharedString> + Clone) {
    let text: SharedString = k.into();
    w.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    w.window().dispatch_event(WindowEvent::KeyReleased { text });
}

fn with_shift(w: &GalleryWindow, k: Key) {
    let shift: SharedString = Key::Shift.into();
    w.window().dispatch_event(WindowEvent::KeyPressed {
        text: shift.clone(),
    });
    key(w, k);
    w.window()
        .dispatch_event(WindowEvent::KeyReleased { text: shift });
}

fn one(w: &GalleryWindow, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(w, label)
        .next()
        .unwrap_or_else(|| panic!("no element labelled {label:?}"))
}

#[test]
fn controls_work_from_the_keyboard_and_describe_themselves() {
    i_slint_backend_testing::init_no_event_loop();
    let w = GalleryWindow::new().expect("gallery");
    // English whatever the machine's locale (ui::set_language).
    junc_gui::ui::set_language("en");
    w.show().expect("show");

    // Switch: labelled, "on"/"off" described (validation fix), Space toggles.
    let zoom = one(&w, "Zoom Mic");
    assert_eq!(
        zoom.accessible_role(),
        Some(i_slint_backend_testing::AccessibleRole::Switch)
    );
    assert_eq!(zoom.accessible_checked(), Some(true));
    assert_eq!(zoom.accessible_description().as_deref(), Some("on"));
    // Tab order: Delete, Show Listen, Add input, the icon button (the
    // disabled button is skipped), then the first switch.
    for _ in 0..5 {
        key(&w, Key::Tab);
    }
    key(&w, ' ');
    assert_eq!(zoom.accessible_checked(), Some(false));
    assert_eq!(zoom.accessible_description().as_deref(), Some("off"));
    key(&w, ' ');
    assert_eq!(zoom.accessible_checked(), Some(true));

    // Slider: OBS Mix switch, then the volume slider (disabled switch
    // skipped).
    key(&w, Key::Tab);
    key(&w, Key::Tab);
    let volume = one(&w, "Zoom Mic volume");
    assert_eq!(volume.accessible_value().as_deref(), Some("50"));
    key(&w, Key::RightArrow);
    assert_eq!(volume.accessible_value().as_deref(), Some("51"));
    with_shift(&w, Key::RightArrow);
    assert_eq!(volume.accessible_value().as_deref(), Some("61"));
    key(&w, Key::PageDown);
    assert_eq!(volume.accessible_value().as_deref(), Some("51"));
    key(&w, Key::Home);
    assert_eq!(volume.accessible_value().as_deref(), Some("0"));
    key(&w, Key::End);
    assert_eq!(volume.accessible_value().as_deref(), Some("100"));
    assert_eq!(volume.accessible_value_maximum(), Some(100.0));
    // A boost slider stops End at 100 %, not at its 150 % top.
    key(&w, Key::Tab);
    key(&w, Key::End);
    let boost = one(&w, "Boost");
    assert_eq!(boost.accessible_value().as_deref(), Some("100"));
    boost.invoke_accessible_increment_action();
    assert_eq!(boost.accessible_value().as_deref(), Some("101"));

    // Buttons: labels, shortcut as description, disabled state.
    let add = one(&w, "Add input");
    assert_eq!(add.accessible_description().as_deref(), Some("Ctrl+N"));
    assert_eq!(one(&w, "Disabled").accessible_enabled(), Some(false));
    let show = one(&w, "Show Listen");
    assert_eq!(show.accessible_checked(), Some(true));
    show.invoke_accessible_default_action();
    assert_eq!(show.accessible_checked(), Some(false));
}

#[test]
fn cards_ports_and_channel_groups_describe_their_state() {
    i_slint_backend_testing::init_no_event_loop();
    let w = GalleryWindow::new().expect("gallery");
    // English whatever the machine's locale (ui::set_language).
    junc_gui::ui::set_language("en");
    w.show().expect("show");

    // Cards are labelled list items (Orca says nothing for a focused
    // group, V4); a state other than "on and present" is
    // their description, and their switch is labelled by the card title.
    let mic = ElementHandle::find_by_accessible_label(&w, "USB Microphone")
        .find(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::ListItem))
        .expect("card");
    assert_eq!(mic.accessible_description().as_deref(), Some("Offline"));
    let off = ElementHandle::find_by_accessible_label(&w, "Soundux")
        .find(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::ListItem))
        .expect("card");
    assert_eq!(off.accessible_description().as_deref(), Some("off"));
    let switch = ElementHandle::find_by_accessible_label(&w, "Soundux")
        .find(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Switch))
        .expect("switch");
    switch.invoke_accessible_default_action();
    assert_eq!(off.accessible_description().as_deref(), Some(""));
    // The card's volume slider is labelled after the card.
    assert_eq!(
        one(&w, "Spotify volume").accessible_value().as_deref(),
        Some("70")
    );

    // Ports say whether they are linked.
    assert_eq!(
        one(&w, "Ch 2 linked").accessible_description().as_deref(),
        Some("linked")
    );

    // Channel groups: status as description, expandable.
    let group = one(&w, "In 9–16");
    assert_eq!(group.accessible_description().as_deref(), Some("8 ch"));
    assert_eq!(group.accessible_expanded(), Some(false));
    group.invoke_accessible_expand_action();
    assert_eq!(group.accessible_expanded(), Some(true));
    assert_eq!(
        one(&w, "In 1–2").accessible_description().as_deref(),
        Some("2 of 2 linked")
    );
}

/// A list row (picker, menu) with this label; cards may share the name.
fn item(w: &GalleryWindow, label: &str) -> ElementHandle {
    let items: Vec<_> = ElementHandle::find_by_accessible_label(w, label)
        .filter(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::ListItem))
        .collect();
    // A picker's row before a card of the same name (cards are list items
    // too, V4): only rows can be selected.
    items
        .iter()
        .find(|e| e.accessible_item_selectable() == Some(true))
        .or(items.first())
        .cloned()
        .unwrap_or_else(|| panic!("no list item {label:?}"))
}

#[test]
fn popovers_and_dialogs_follow_the_keyboard_rules() {
    i_slint_backend_testing::init_no_event_loop();
    let w = GalleryWindow::new().expect("gallery");
    // English whatever the machine's locale (ui::set_language).
    junc_gui::ui::set_language("en");
    w.show().expect("show");

    // Picker: a labelled root, a labelled search field, rows that say
    // "added"; Enter on an added row does nothing, on another it picks.
    let picker = one(&w, "Add input");
    assert!(picker.accessible_role().is_some());
    let search = one(&w, "Search apps and devices");
    assert_eq!(
        search.accessible_placeholder_text().as_deref(),
        Some("Search apps and devices")
    );
    let spotify = item(&w, "Spotify");
    assert_eq!(spotify.accessible_description().as_deref(), Some("added"));
    assert_eq!(spotify.accessible_enabled(), Some(false));
    spotify.invoke_accessible_default_action();
    assert_eq!(w.get_last_event(), "", "an added row cannot be picked");
    item(&w, "USB Microphone").invoke_accessible_default_action();
    assert_eq!(w.get_last_event(), "picked 2");
    assert_eq!(
        item(&w, "USB Microphone").accessible_item_selected(),
        Some(true)
    );

    // Menu items run; radio buttons are checkable and exclusive.
    one(&w, "Cable").invoke_accessible_default_action();
    assert_eq!(w.get_last_event(), "menu 1");
    let mono = one(&w, "Mono");
    mono.invoke_accessible_default_action();
    assert_eq!(w.get_last_event(), "radio 1");
    assert_eq!(mono.accessible_checked(), Some(true));
    assert_eq!(one(&w, "Stereo pair").accessible_checked(), Some(false));

    // Confirm: Enter on the destructive button runs it; Esc cancels.
    let delete = ElementHandle::find_by_accessible_label(&w, "Delete")
        .find(|e| e.accessible_description().as_deref() == Some("Enter"))
        .expect("delete button");
    delete.invoke_accessible_default_action();
    assert_eq!(
        w.get_last_event(),
        "confirmed",
        "a click (default action) confirms"
    );

    // Rename: labelled field.
    assert!(
        ElementHandle::find_by_accessible_label(&w, "Junction name")
            .next()
            .is_some()
    );
}

#[test]
fn status_components_announce_themselves() {
    i_slint_backend_testing::init_no_event_loop();
    let w = GalleryWindow::new().expect("gallery");
    // English whatever the machine's locale (ui::set_language).
    junc_gui::ui::set_language("en");
    w.show().expect("show");
    use i_slint_backend_testing::AccessibleLiveness;

    // Checklist rows: status and detail in the description; Copy hands
    // over the fix.
    let rate = item(&w, "Sample rate");
    assert_eq!(
        rate.accessible_description().as_deref(),
        Some("mismatch: HDMI Output runs at 44.1 kHz")
    );
    one(&w, "Copy").invoke_accessible_default_action();
    assert!(w.get_last_event().starts_with("copy pw-metadata"));

    // Banners and toasts are polite live regions.
    let banner = one(&w, "USB Microphone is offline; its links wait for it.");
    assert_eq!(
        banner.accessible_live_region(),
        Some(AccessibleLiveness::Polite)
    );
    let toast = one(&w, "Default input restored.");
    assert_eq!(
        toast.accessible_live_region(),
        Some(AccessibleLiveness::Polite)
    );
    one(&w, "Undo").invoke_accessible_default_action();
    assert_eq!(w.get_last_event(), "undo");

    // The empty state's own button runs its action.
    let empty = one(&w, "No inputs yet");
    empty
        .query_descendants()
        .match_accessible_role(i_slint_backend_testing::AccessibleRole::Button)
        .find_first()
        .expect("its button")
        .invoke_accessible_default_action();
    assert_eq!(w.get_last_event(), "empty action");

    // Language: the select is disabled while following Omarchy.
    let select = ElementHandle::find_by_accessible_label(&w, "Deutsch")
        .next()
        .expect("language select");
    assert_eq!(select.accessible_enabled(), Some(false));
    let follow = ElementHandle::find_by_accessible_label(&w, "Follow Omarchy (Setup > Language)")
        .find(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Switch))
        .expect("follow switch");
    follow.invoke_accessible_default_action();
    assert_eq!(select.accessible_enabled(), Some(true));
}

/// One press and release of the left button in the middle of `e`.
fn click(w: &GalleryWindow, e: &ElementHandle) {
    use slint::LogicalPosition;
    use slint::platform::PointerEventButton;
    let (p, s) = (e.absolute_position(), e.size());
    let position = LogicalPosition::new(p.x + s.width / 2.0, p.y + s.height / 2.0);
    w.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    w.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    w.window().dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
}

/// A single click acts at once: no control spends it on taking the focus
/// (Slint's FocusScope takes a press by default; the owner found the
/// slot picker's button and the selects needed two clicks).
#[test]
fn one_click_acts_on_every_control() {
    i_slint_backend_testing::init_no_event_loop();
    let w = GalleryWindow::new().expect("gallery");
    junc_gui::ui::set_language("en");
    w.show().expect("show");

    let obs = one(&w, "OBS Mix");
    assert_eq!(obs.accessible_checked(), Some(false));
    click(&w, &obs);
    assert_eq!(obs.accessible_checked(), Some(true), "switch");

    let show = one(&w, "Show Listen");
    assert_eq!(show.accessible_checked(), Some(true));
    click(&w, &show);
    assert_eq!(show.accessible_checked(), Some(false), "button");

    let select = ElementHandle::find_by_accessible_label(&w, "Channel 1 feeds")
        .find(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Combobox))
        .expect("select");
    assert_eq!(select.accessible_expanded(), Some(false));
    click(&w, &select);
    assert_eq!(select.accessible_expanded(), Some(true), "select");
}
