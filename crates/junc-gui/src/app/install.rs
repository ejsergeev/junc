// SPDX-License-Identifier: GPL-3.0-or-later

//! Wiring the window's callbacks to a new controller.

use super::*;

/// Wires `window`'s callbacks to a new controller.
pub fn install(
    window: &AppWindow,
    actions: Rc<dyn Actions>,
    meters: Option<Rc<MeterService>>,
    levels: Levels,
) -> Rc<RefCell<App>> {
    let view = window.global::<View>();
    view.set_levels(ModelRc::from(levels.levels.clone()));
    view.set_peaks(ModelRc::from(levels.peaks.clone()));
    view.set_version(env!("CARGO_PKG_VERSION").into());
    let names: Vec<String> = crate::language::rows("en", "")
        .into_iter()
        .map(|r| r.name)
        .collect();
    view.set_font_warmup(names.join(" ").into());
    let width = Rc::new(Cell::new(0.0));
    let app = Rc::new(RefCell::new(App {
        window: window.as_weak(),
        actions,
        meters,
        levels,
        describe: None,
        sidebar: state::snapshot(None),
        selected: None,
        main: None,
        mic_apps: Vec::new(),
        layout: None,
        width: width.clone(),
        hovered: None,
        pending: Rc::default(),
        timer: slint::Timer::default(),
        onboarding: None,
        state_file: None,
        checks: Vec::new(),
        creating: None,
        received: None,
        draft: None,
        tray: None,
        form: None,
        tpl_rows: Vec::new(),
        tpl_shown: Vec::new(),
        tpl_presets_only: false,
        presets: None,
        languages: Vec::new(),
        overridden: Vec::new(),
        holders: BTreeMap::new(),
        undo: None,
        groups_open: BTreeMap::new(),
        dismissed_error: None,
        picker: None,
        picking: Picking::Input,
        palette: None,
        options: None,
        linking: None,
    }));
    // Runs `f` on the controller unless it is busy (a callback raised while
    // it updates the window, such as a relayout when the canvas appears).
    let w = Rc::downgrade(&app);
    let call = move |f: &dyn Fn(&mut App)| {
        if let Some(a) = w.upgrade()
            && let Ok(mut a) = a.try_borrow_mut()
        {
            f(&mut a);
        }
    };
    let call = Rc::new(call);

    {
        let c = call.clone();
        view.on_select(move |id| c(&|a| a.select(id.as_str())));
    }
    {
        let c = call.clone();
        view.on_junction_toggled(move |id, on| {
            c(&|a| {
                if let Some(path) = a.path(id.as_str()) {
                    a.actions.send(Command::Enabled { path, on });
                }
            });
        });
    }
    {
        let c = call.clone();
        view.on_junction_volume(move |id, v| {
            c(&|a| {
                if let Some(path) = a.path(id.as_str()) {
                    let percent = u16::try_from(v).unwrap_or(0);
                    a.later(format!("j/{id}"), Command::Volume { path, percent });
                }
            });
        });
    }
    {
        let (c, width) = (call.clone(), width);
        view.on_relayout(move |w| {
            width.set(w);
            c(&App::relayout);
        });
    }
    {
        let c = call.clone();
        view.on_card_toggled(move |column, i, on| {
            c(&|a| {
                if let Some((junction, part)) = a.part(column, i) {
                    a.actions.send(Command::Edit {
                        junction,
                        edit: Edit::Enabled(part, on),
                    });
                }
            });
        });
    }
    {
        let c = call.clone();
        view.on_card_volume(move |column, i, v| {
            c(&|a| {
                if let Some((junction, part)) = a.part(column, i) {
                    let key = format!("{junction}/{part:?}");
                    let edit = Edit::Volume(part, u16::try_from(v).unwrap_or(0));
                    a.later(key, Command::Edit { junction, edit });
                }
            });
        });
    }
    {
        let c = call.clone();
        view.on_pointer_moved(move |x, y| c(&|a| a.hover(Some(Point { x, y }))));
    }
    {
        let c = call.clone();
        view.on_pointer_left(move || c(&|a| a.hover(None)));
    }
    {
        let c = call.clone();
        view.on_link_clicked(move || {
            c(&|a| {
                if let Some(i) = a.hovered {
                    a.unlink(&[i]);
                }
            });
        });
    }
    {
        let c = call.clone();
        view.on_port_remove(move |column, card, ch, side| {
            c(&|a| a.remove_port(column, card, ch, side));
        });
    }
    {
        let c = call.clone();
        view.on_recheck(move || c(&App::recheck));
        let c = call.clone();
        view.on_open_settings(move || c(&App::open_settings));
        let c = call.clone();
        view.on_open_doctor(move || c(&App::open_doctor));
        let c = call.clone();
        view.on_open_report(move || c(&App::open_report));
        let c = call.clone();
        view.on_report_copy(move || c(&App::report_copy));
        let c = call.clone();
        view.on_report_save(move || c(&App::report_save));
        let c = call.clone();
        view.on_open_templates(move |presets| c(&|a| a.open_templates(presets)));
        let c = call.clone();
        view.on_tpl_search_edited(move |t| c(&|a| a.show_templates(t.as_str())));
        let c = call.clone();
        view.on_tpl_picked(move |i| c(&|a| a.tpl_picked(i)));
        let c = call.clone();
        view.on_open_export(move || c(&App::open_export));
        let c = call.clone();
        view.on_export_run(move || c(&App::export_run));
        let c = call.clone();
        view.on_slot_pick(move |i| c(&|a| a.pick_slot(i)));
        let c = call.clone();
        view.on_slot_chosen(move |i| c(&|a| a.slot_chosen(i)));
        let c = call.clone();
        view.on_slots_create(move || c(&App::create_from_slots));
        let c = call.clone();
        view.on_slots_back(move || {
            c(&App::slots_back);
        });
        let c = call.clone();
        view.on_group_toggled(move |card, first| c(&|a| a.toggle_group(card, first)));
        let c = call.clone();
        view.on_open_config(move || c(&|a| a.open_config()));
        let c = call.clone();
        view.on_open_news(move || {
            c(&|a| {
                if let Some(w) = a.window.upgrade() {
                    let view = w.global::<View>();
                    a.actions
                        .send(Command::Open(view.get_toast_news().to_string()));
                    view.set_toast("".into());
                }
            });
        });
        let c = call.clone();
        view.on_dismiss_config_error(move || c(&App::dismiss_config_error));
        let c = call.clone();
        view.on_restore_link(move || c(&|a| a.resolve_link("restore")));
        let c = call.clone();
        view.on_leave_link(move || c(&|a| a.resolve_link("leave")));
        let c = call.clone();
        view.on_undo_default(move || c(&App::undo_default));
        let c = call.clone();
        view.on_toast_dismissed(move || {
            c(&|a| {
                a.undo = None;
                if let Some(w) = a.window.upgrade() {
                    w.global::<View>().set_toast("".into());
                }
            });
        });
        let c = call.clone();
        view.on_set_default(move |role| {
            c(&|a| {
                if let Some(path) = a.selected.clone().and_then(|id| a.path(&id)) {
                    a.actions.send(Command::SetDefault {
                        path,
                        role: role.to_string(),
                    });
                }
            });
        });
        let c = call.clone();
        view.on_mic_toggled(move |k| c(&|a| a.toggle_mic(k)));
        let c = call.clone();
        view.on_follow_language_changed(move |on| {
            c(&|a| a.choose_language((!on).then(ui::language).as_deref()));
        });
        let c = call.clone();
        view.on_open_language_picker(move || c(&App::open_language_picker));
        let c = call.clone();
        view.on_language_search_edited(move |t| c(&|a| a.show_languages(t.as_str())));
        let c = call.clone();
        view.on_language_picked(move |i| {
            c(&|a| {
                let code = usize::try_from(i)
                    .ok()
                    .and_then(|i| a.languages.get(i))
                    .map(|r| r.code.clone());
                if let Some(code) = code {
                    a.choose_language(Some(&code));
                }
            });
        });
        let c = call.clone();
        view.on_open_import(move || c(&App::open_import));
        let c = call.clone();
        view.on_import_toggled(move |i| c(&|a| a.import_change(i, |r| r.checked = !r.checked)));
        let c = call.clone();
        view.on_import_cable(move |i, on| {
            c(&|a| {
                a.import_change(i, |r| {
                    r.as_cable = on && r.cable_ok;
                    r.checked = true;
                });
            });
        });
        let c = call.clone();
        view.on_import_run(move || c(&App::import_run));
        let c = call.clone();
        view.on_start_at_login_changed(move |on| {
            c(&|a| a.actions.send(Command::Service(Some(on))));
        });
        let c = call.clone();
        view.on_follow_theme_changed(move |on| c(&|a| a.follow_theme(on)));
        let c = call.clone();
        view.on_jack_ports_changed(move |on| c(&|a| a.jack_ports(on)));
        let c = call.clone();
        view.on_show_listen_changed(move |on| c(&|a| a.keep_flag("show_listen", on)));
        let c = call.clone();
        view.on_show_tray_changed(move |on| c(&|a| a.show_tray(on)));
        let c = call.clone();
        view.on_open_source(move || {
            c(&|a| {
                a.actions
                    .send(Command::Open(env!("CARGO_PKG_REPOSITORY").to_owned()));
            });
        });
        let c = call.clone();
        view.on_open_logs(move || c(&|a| a.actions.send(Command::OpenLogs)));
    }
    {
        let c = call.clone();
        view.on_copy(move |t| c(&|a| a.actions.send(Command::Copy(t.to_string()))));
    }
    {
        let c = call.clone();
        view.on_onboarding_continue(move || {
            c(&|a| {
                if checks::passed(&a.checks) {
                    a.set_step(Some(Step::Templates));
                }
            });
        });
    }
    {
        let c = call.clone();
        view.on_onboarding_back(move || c(&|a| a.set_step(Some(Step::Check))));
    }
    {
        let c = call.clone();
        view.on_template_chosen(move |id| c(&|a| a.template(id.as_str())));
    }
    {
        let c = call.clone();
        view.on_new_junction(move || c(&App::new_junction));
        let c = call.clone();
        view.on_new_cable(move || c(&App::new_cable));
    }
    {
        let c = call.clone();
        view.on_open_picker(move || c(&App::open_picker));
        let c = call.clone();
        view.on_open_listen_picker(move || c(&App::open_listen_picker));
        let c = call.clone();
        view.on_card_arrow(move |i, dx, dy| {
            c(&|a| {
                let Some(w) = a.window.upgrade() else { return };
                let view = w.global::<View>();
                let cards: Vec<_> = view.get_cards().iter().collect();
                if let Some(j) = usize::try_from(i)
                    .ok()
                    .and_then(|i| ui::arrow_target(&cards, i, dx, dy))
                {
                    view.set_focus_card(i32::try_from(j).unwrap_or(-1));
                }
            });
        });
        let c = call.clone();
        view.on_link_start(move |col, card, ch, side| {
            c(&|a| {
                if let Some(e) = ui::port_end(col, card, ch, side) {
                    a.link_start(e, false);
                }
            });
        });
        let c = call.clone();
        view.on_link_key(move |col, card, ch, side| {
            c(&|a| {
                if let Some(e) = ui::port_end(col, card, ch, side) {
                    a.link_key(e);
                }
            });
        });
        let c = call.clone();
        view.on_link_drag(move |x, y| c(&|a| a.link_drag(Point { x, y })));
        let c = call.clone();
        view.on_link_drop(move || c(&App::link_finish));
        let c = call.clone();
        view.on_link_step(move |d| c(&|a| a.link_step(d)));
        let c = call.clone();
        view.on_link_cancel(move || c(&App::link_cancel));
        let c = call.clone();
        view.on_open_cable_picker(move |to| c(&|a| a.open_cable_picker(to)));
        let c = call.clone();
        view.on_cable_exclusive_changed(move |on| c(&|a| a.cable_exclusive(on)));
        let c = call.clone();
        view.on_cable_listen_toggled(move |on, i| c(&|a| a.cable_listen(on, i)));
        let c = call.clone();
        view.on_cable_listen_target(move |i| c(&|a| a.cable_listen_target(i)));
        let c = call.clone();
        view.on_options_toggled(move |i| c(&|a| a.toggle_options(i)));
        let c = call.clone();
        view.on_options_closed(move || c(&App::close_options));
        let c = call.clone();
        view.on_options_exclusive_changed(move |on| c(&|a| a.options_exclusive(on)));
        let c = call.clone();
        view.on_options_feed(move |ch, bus| c(&|a| a.options_feed(ch, bus)));
        let c = call.clone();
        view.on_options_remove(move || c(&App::options_remove));
        let c = call.clone();
        view.on_card_remove(move |col, i| c(&|a| a.card_remove(col, i)));
        let c = call.clone();
        view.on_add_bus(move |n| {
            c(&|a| {
                if let (Some(m), Ok(n)) = (&a.main, u8::try_from(n)) {
                    a.actions.send(Command::Edit {
                        junction: m.id.clone(),
                        edit: Edit::AddBus(n),
                    });
                }
            });
        });
    }
    {
        let c = call.clone();
        view.on_picker_search_edited(move |t| c(&|a| a.search(t.as_str())));
    }
    {
        let c = call.clone();
        view.on_picker_picked(move |i| c(&|a| a.pick(i)));
        let c = call.clone();
        view.on_picker_picked_alt(move |i| c(&|a| a.pick_alt(i)));
    }
    {
        let c = call.clone();
        view.on_picker_closed(move || c(&App::picker_closed));
    }
    {
        let c = call.clone();
        view.on_open_palette(move |sheet| c(&|a| a.open_palette(sheet)));
        let c = call.clone();
        view.on_palette_search_edited(move |_| c(&App::load_palette));
        let c = call.clone();
        view.on_palette_picked(move |i| c(&|a| a.palette_pick(i)));
        let c = call.clone();
        view.on_palette_closed(move || c(&App::close_palette));
    }
    {
        let c = call.clone();
        view.on_rename(move |name| c(&|a| a.rename(name.as_str())));
    }
    {
        let c = call.clone();
        view.on_duplicate(move |id| c(&|a| a.duplicate(id.as_str())));
    }
    {
        let c = call;
        view.on_delete_junction(move || {
            c(&|a| {
                if a.selected.as_deref() == Some(DRAFT) {
                    a.draft = None;
                    a.redraw();
                    return;
                }
                if let Some(path) = a.selected.clone().and_then(|id| a.path(&id)) {
                    a.actions.send(Command::Delete { path });
                }
            });
        });
    }
    app
}
