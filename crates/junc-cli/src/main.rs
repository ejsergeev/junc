// SPDX-License-Identifier: GPL-3.0-or-later

//! `junc`: command-line interface to the JUNC daemon (docs/architecture.md
//! §5). Every command talks to juncd over D-Bus; nothing here touches
//! PipeWire or the config file directly.
//!
//! With `--json`, every command prints exactly one document,
//! `{"junc": 1, "ok": …, "revision": …, "data" | "error": …}`, and the exit
//! code tells what kind of failure it was (§5.3).

#![forbid(unsafe_code)]

mod client;
mod doctor;
mod edit;
mod human;
mod omarchy;
mod preset;
mod report;
mod service;
mod skill;
mod watch;

use clap::Parser;
use client::Client;
use edit::{End, Result, Source, usage};
use junc_cli::args::{
    BusCmd, Cli, Cmd, ConfigCmd, Create, InputCmd, ListenCmd, MicForCmd, OmarchyCmd, PresetCmd,
    Role, ServiceCmd, SkillCmd, SourceArgs, TemplateCmd,
};
use junc_core::edit::{LinkRef, Part};
use junc_ipc::ErrorBody;
use junc_l10n::{tr, trf};
use serde_json::{Value, json};
use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

fn to_source(a: SourceArgs) -> Source {
    match a {
        SourceArgs { app: Some(a), .. } => Source::App(a),
        SourceArgs {
            device: Some(d), ..
        } => Source::Device(d),
        SourceArgs {
            monitor: Some(m), ..
        } => Source::Monitor(m),
        SourceArgs {
            junction: Some(j), ..
        } => Source::Junction(j),
        // clap requires exactly one of the four.
        _ => unreachable!("clap enforces the group"),
    }
}

/// What a successful command reports.
struct Done {
    revision: Option<u64>,
    data: Value,
    text: String,
}

/// `junc config jack-ports [on|off]`: Junctions shown to JACK apps.
fn jack_ports(state: Option<&str>) -> Result<Done> {
    let c = Client::connect()?;
    let (on, rev) = match state {
        None => {
            let (config, rev) = c.config()?;
            (config.jack_ports, rev)
        }
        Some(s) => {
            let on = s == "on";
            c.edit(|cfg| {
                cfg.jack_ports = on;
                Ok(on)
            })?
        }
    };
    let text = if on {
        trf("JACK apps see every Junction as an input.", &[])
    } else {
        trf("JACK apps do not see Junctions.", &[])
    };
    Ok(done(rev, json!({ "jack_ports": on }), text))
}

fn done(revision: u64, data: Value, text: String) -> Done {
    Done {
        revision: Some(revision),
        data,
        text,
    }
}

fn percent(text: &str) -> Result<u16> {
    text.trim_end_matches('%').parse::<u16>().map_err(|_| {
        usage(
            trf("'{t}' is not a volume.", &[("t", &text)]),
            "Give a percentage, e.g. 80.",
        )
    })
}

/// Index of the Junction called `name`; its display name goes to `shown`.
fn named(cfg: &junc_core::model::Config, name: &str, shown: &mut String) -> Result<usize> {
    let i = edit::find(cfg, name)?;
    shown.clone_from(&cfg.junction[i].name);
    Ok(i)
}

/// Id and display name of the Junction called `name`.
fn resolve(c: &Client, name: &str) -> Result<(String, String)> {
    let (config, _) = c.config()?;
    let j = &config.junction[edit::find(&config, name)?];
    Ok((j.id.clone(), j.name.clone()))
}

fn confirm(question: &str) -> bool {
    eprint!("{question} [y/N] ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).is_ok()
        && matches!(answer.trim(), "y" | "Y" | "yes" | "Yes")
}

/// The config file juncd uses, or the default location.
fn config_path(c: Option<&Client>) -> PathBuf {
    if let Some(d) = c.and_then(|c| c.describe().ok()) {
        return PathBuf::from(d.config_file);
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_default()
        .join("junc/junctions.toml")
}

fn read_input(file: &std::path::Path) -> Result<String> {
    let mut text = String::new();
    let r = if file.as_os_str() == "-" {
        std::io::stdin().read_to_string(&mut text).map(|_| ())
    } else {
        std::fs::read_to_string(file).map(|t| text = t)
    };
    r.map(|()| text).map_err(|e| {
        ErrorBody::new(
            "E_USAGE",
            trf("cannot read {f}: {e}", &[("f", &file.display()), ("e", &e)]),
            Some("Check the path."),
        )
    })
}

fn validate(file: &std::path::Path) -> Result<Done> {
    let name = file.display().to_string();
    let text = read_input(file)?;
    match junc_core::config::load(&text, &name) {
        Ok(l) => {
            let warnings: Vec<junc_ipc::view::Diag> =
                l.warnings.iter().map(junc_ipc::view::Diag::from).collect();
            let mut out = trf("{file}: valid", &[("file", &name)]);
            for w in &warnings {
                out.push('\n');
                out.push_str(&human::diag(w));
            }
            Ok(Done {
                revision: None,
                data: json!({ "file": name, "valid": true, "warnings": warnings }),
                text: out,
            })
        }
        Err(d) => Err(ErrorBody::from_diagnostics(&d)),
    }
}

/// Commands that work without juncd.
fn offline(cmd: &Cmd) -> Option<Result<Done>> {
    Some(match cmd {
        Cmd::Schema { schema_version: 1 } => {
            let text = junc_core::schema::json_schema();
            let data = serde_json::from_str(&text).unwrap_or(Value::Null);
            Ok(Done {
                revision: None,
                data,
                text,
            })
        }
        Cmd::Schema { schema_version } => Err(usage(
            trf(
                "There is no config schema version {v}.",
                &[("v", &schema_version)],
            ),
            "This build knows schema version 1.",
        )),
        Cmd::Config(ConfigCmd::Validate { file: Some(f) }) => validate(f),
        Cmd::Template(TemplateCmd::List) => Ok(preset::list()),
        Cmd::Template(TemplateCmd::Show { template }) => preset::show(template),
        Cmd::Service(sub) => {
            if let ServiceCmd::Enable | ServiceCmd::Disable = sub
                && let Err(e) = service::set(matches!(sub, ServiceCmd::Enable))
            {
                return Some(Err(e));
            }
            let client = Client::connect().ok();
            match service::status(client.as_ref()) {
                Ok(st) => {
                    let text = service::describe(&st);
                    Ok(Done {
                        revision: None,
                        data: json!(st),
                        text,
                    })
                }
                Err(e) => Err(e),
            }
        }
        Cmd::Skill(sub) => {
            let run = || -> Result<Vec<skill::Entry>> {
                let dir = skill::skill_dir()?;
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_default();
                match sub {
                    SkillCmd::Link => skill::link(&home, &dir),
                    SkillCmd::Unlink => skill::unlink(&home, &dir),
                    SkillCmd::Status => Ok(skill::status(&home, &dir)),
                }
            };
            match run() {
                Ok(entries) => {
                    let text = human::skill(&entries);
                    Ok(Done {
                        revision: None,
                        data: json!({ "folders": entries }),
                        text,
                    })
                }
                Err(e) => Err(e),
            }
        }
        Cmd::Omarchy(sub) => {
            let run = || -> Result<omarchy::Status> {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_default();
                let config = omarchy::omarchy_config(&home);
                let installed = matches!(sub, OmarchyCmd::Install);
                let st = match sub {
                    OmarchyCmd::Install => omarchy::install(&config),
                    OmarchyCmd::Uninstall => omarchy::uninstall(&config),
                    OmarchyCmd::Status => return Ok(omarchy::status(&config)),
                }?;
                omarchy::redraw_icons(&home, installed);
                Ok(st)
            };
            match run() {
                Ok(st) => {
                    let text = human::omarchy(&st);
                    Ok(Done {
                        revision: None,
                        data: json!(st),
                        text,
                    })
                }
                Err(e) => Err(e),
            }
        }
        Cmd::Doctor { bug_report } => {
            let client = Client::connect().ok();
            let facts = doctor::Facts::gather(client.as_ref());
            let checks = doctor::checks(&facts);
            if *bug_report {
                let text = report::gather(client.as_ref(), facts, checks.clone());
                return Some(Ok(Done {
                    revision: None,
                    data: json!({ "report": text, "checks": checks }),
                    text: text.trim_end().to_owned(),
                }));
            }
            let text = human::doctor(&checks);
            Ok(Done {
                revision: None,
                data: json!({ "checks": checks }),
                text,
            })
        }
        // juncd answers these. Listed, not `_`: a new command does not
        // compile until it is put on one side or the other.
        Cmd::Config(
            ConfigCmd::Validate { file: None }
            | ConfigCmd::Path
            | ConfigCmd::Edit
            | ConfigCmd::JackPorts { .. },
        )
        | Cmd::Teardown { .. }
        | Cmd::Watch
        | Cmd::Describe
        | Cmd::Import { .. }
        | Cmd::Apply { .. }
        | Cmd::List
        | Cmd::Status { .. }
        | Cmd::Create(_)
        | Cmd::Rename { .. }
        | Cmd::Duplicate { .. }
        | Cmd::Delete { .. }
        | Cmd::Enable { .. }
        | Cmd::Disable { .. }
        | Cmd::Toggle { .. }
        | Cmd::Switch { .. }
        | Cmd::Default { .. }
        | Cmd::Volume { .. }
        | Cmd::Input(_)
        | Cmd::MicFor(_)
        | Cmd::Bus(_)
        | Cmd::Link { .. }
        | Cmd::Unlink { .. }
        | Cmd::Relink { .. }
        | Cmd::Listen(_)
        | Cmd::Preset(_) => return None,
    })
}

fn run(cmd: Cmd, json_mode: bool) -> Result<Done> {
    if let Some(result) = offline(&cmd) {
        return result;
    }
    if let Cmd::Teardown { yes } = cmd {
        return teardown(yes, json_mode);
    }
    if let Cmd::Watch = cmd {
        let c = Client::connect()?;
        watch::run(&c, json_mode)?;
        return Ok(Done {
            revision: None,
            data: Value::Null,
            text: String::new(),
        });
    }
    if let Cmd::Config(sub) = cmd {
        // Use juncd's path when it runs; otherwise the default one.
        let client = Client::connect().ok();
        let path = config_path(client.as_ref());
        return match sub {
            ConfigCmd::Path => Ok(Done {
                revision: None,
                data: json!({ "path": path }),
                text: path.display().to_string(),
            }),
            ConfigCmd::Validate { .. } => validate(&path),
            ConfigCmd::Edit => {
                let editor = std::env::var("VISUAL")
                    .or_else(|_| std::env::var("EDITOR"))
                    .unwrap_or_else(|_| "nano".into());
                let status = std::process::Command::new(&editor).arg(&path).status();
                if !status.is_ok_and(|s| s.success()) {
                    return Err(ErrorBody::new(
                        "E_EDITOR",
                        trf("{editor} did not finish cleanly", &[("editor", &editor)]),
                        Some("Set $EDITOR to your editor."),
                    ));
                }
                validate(&path)
            }
            ConfigCmd::JackPorts { state } => jack_ports(state.as_deref()),
        };
    }
    let c = Client::connect()?;
    match cmd {
        Cmd::Describe => {
            let d = c.describe()?;
            let text = serde_json::to_string_pretty(&d).unwrap_or_default();
            Ok(done(d.revision, json!(d), text))
        }
        Cmd::Import { ids, kind } => import(&c, &ids, kind),
        Cmd::Apply {
            file,
            dry_run,
            expect_revision,
        } => {
            let text = read_input(&file)?;
            // The daemon checks the text as its own config file: point its
            // diagnostics at the file given (`-`: standard input).
            let at_file = |mut e: ErrorBody| {
                let name = file.display().to_string();
                for d in &mut e.diagnostics {
                    if let Some(l) = &mut d.location {
                        l.file.clone_from(&name);
                    }
                }
                e
            };
            if dry_run {
                let (_, rev) = c.get_config()?;
                let plan = c.plan(&text).map_err(at_file)?;
                let out = human::plan(&plan, true);
                Ok(done(rev, json!({ "applied": false, "plan": plan }), out))
            } else {
                let (rev, plan) = c
                    .apply(&text, expect_revision.unwrap_or(0))
                    .map_err(at_file)?;
                let plan: Value = serde_json::from_str(&plan).unwrap_or(Value::Null);
                let parsed = serde_json::from_value(plan.clone()).ok();
                let out = parsed.map_or_else(String::new, |p| human::plan(&p, false));
                Ok(done(rev, json!({ "applied": true, "plan": plan }), out))
            }
        }
        Cmd::Schema { .. }
        | Cmd::Doctor { .. }
        | Cmd::Config(_)
        | Cmd::Service(_)
        | Cmd::Skill(_)
        | Cmd::Omarchy(_)
        | Cmd::Teardown { .. }
        | Cmd::Template(_)
        | Cmd::Watch => Err(ErrorBody::new(
            junc_ipc::codes::INTERNAL,
            "a command without juncd reached the daemon's dispatch",
            None,
        )),
        Cmd::List => {
            let d = c.describe()?;
            let text = human::list(&d);
            Ok(done(d.revision, json!({ "junctions": d.junctions }), text))
        }
        Cmd::Status { name: None } => {
            let d = c.describe()?;
            let text = human::daemon(&d);
            let data = json!({
                "state": d.state, "daemon_version": d.daemon_version,
                "config_file": d.config_file, "config_error": d.config_error,
                "junctions": d.junctions.len(), "capture_apps": d.capture_apps,
                "defaults": d.defaults,
            });
            Ok(done(d.revision, data, text))
        }
        Cmd::Status { name: Some(name) } => {
            let d = c.describe()?;
            let (config, _) = c.config()?;
            let id = &config.junction[edit::find(&config, &name)?].id;
            let j = d.junctions.iter().find(|j| &j.id == id).ok_or_else(|| {
                ErrorBody::new(
                    junc_ipc::codes::NOT_FOUND,
                    trf("No Junction called '{name}'.", &[("name", &name)]),
                    None,
                )
            })?;
            let mut text = human::junction(j);
            text.push_str(&human::config_error_note(&d));
            Ok(done(
                d.revision,
                json!({ "junction": j, "config_error": d.config_error }),
                text,
            ))
        }
        Cmd::Create(Create::Junction {
            name,
            template: Some(t),
            slots,
        }) => preset::create(&c, &name, &t, &slots),
        Cmd::Preset(PresetCmd::Export { name, output }) => {
            preset::export(&c, &name, output.as_deref())
        }
        Cmd::Preset(PresetCmd::Import { file, slots, name }) => {
            preset::import(&c, &file, &slots, name.as_deref())
        }
        Cmd::Create(Create::Junction { name, .. }) => {
            let (path, rev) = c.create_junction(&name)?;
            let id = junc_ipc::junction_id(&path).unwrap_or_default();
            let text = trf("Created {name} ({id}).", &[("name", &name), ("id", &id)]);
            Ok(done(rev, json!({ "id": id, "path": path }), text))
        }
        Cmd::Create(Create::Cable {
            from_app,
            to_app,
            name,
            inputs,
        }) => {
            let (id, rev) = c.edit(|cfg| {
                let id = edit::create_cable(cfg, &from_app, &to_app, name.as_deref());
                if !inputs.is_empty()
                    && let Some(cable) = cfg.junction.last_mut().and_then(|j| j.cable.as_mut())
                {
                    cable.to.inputs = Some(inputs.clone());
                }
                Ok(id)
            })?;
            let text = trf(
                "Created a Cable from {from} to {to} ({id}).",
                &[("from", &from_app), ("to", &to_app), ("id", &id)],
            );
            Ok(done(rev, json!({ "id": id }), text))
        }
        Cmd::Rename { name, new_name } => {
            let (id, old) = resolve(&c, &name)?;
            let rev = c.junction(&id, async |j| j.rename(&new_name).await)?;
            let text = trf(
                "Renamed {old} to {new}.",
                &[("old", &old), ("new", &new_name)],
            );
            Ok(done(rev, json!({ "id": id, "name": new_name }), text))
        }
        Cmd::Duplicate { name, new_name } => {
            let mut shown = String::new();
            let (id, rev) = c.edit(|cfg| {
                let i = named(cfg, &name, &mut shown)?;
                Ok(edit::duplicate(cfg, i, new_name.as_deref()))
            })?;
            let text = trf(
                "Created {id} as a copy of {name}.",
                &[("id", &id), ("name", &shown)],
            );
            Ok(done(rev, json!({ "id": id }), text))
        }
        Cmd::Delete { name, yes } => {
            let (id, display) = resolve(&c, &name)?;
            let interactive = std::io::stdin().is_terminal() && !json_mode;
            if !yes
                && !(interactive
                    && confirm(&trf(
                        "Delete {name}? Its routing stops.",
                        &[("name", &display)],
                    )))
            {
                return Err(ErrorBody::new(
                    "E_NEEDS_CONFIRMATION",
                    trf("Not deleting {name}.", &[("name", &display)]),
                    Some("Add --yes to delete without asking."),
                ));
            }
            let rev = c.junction(&id, async |j| j.delete(true).await)?;
            let text = trf("Deleted {name}.", &[("name", &display)]);
            Ok(done(rev, json!({ "id": id }), text))
        }
        Cmd::Enable { name } => set_enabled(&c, &name, Some(true)),
        Cmd::Disable { name } => set_enabled(&c, &name, Some(false)),
        Cmd::Toggle { name } => set_enabled(&c, &name, None),
        Cmd::Switch { name, role } => {
            let (config, _) = c.config()?;
            let j = &config.junction[edit::find(&config, &name)?];
            let role = role.map_or_else(
                || match j.default {
                    junc_core::model::DefaultRole::Output => "output",
                    _ => "input",
                },
                Role::as_str,
            );
            let (id, display) = (j.id.clone(), j.name.clone());
            c.junction(&id, async |p| p.set_enabled(true).await)?;
            let rev = c.junction(&id, async |p| p.set_default(role).await)?;
            let text = trf(
                "Switched to {name} as the default {role}.",
                &[("name", &display), ("role", &role)],
            );
            Ok(done(
                rev,
                json!({ "id": id, "enabled": true, "default": role }),
                text,
            ))
        }
        Cmd::Default { name, role, clear } => {
            let (id, display) = resolve(&c, &name)?;
            let role = if clear {
                "none"
            } else {
                role.map_or("none", Role::as_str)
            };
            let rev = c.junction(&id, async |j| j.set_default(role).await)?;
            let text = if role == "none" {
                trf(
                    "{name} is no longer a default device.",
                    &[("name", &display)],
                )
            } else {
                trf(
                    "{name} is now the default {role}.",
                    &[("name", &display), ("role", &role)],
                )
            };
            Ok(done(rev, json!({ "id": id, "default": role }), text))
        }
        Cmd::Volume { name, args, listen } => volume(&c, &name, &args, listen.as_deref()),
        Cmd::Input(cmd) => input(&c, cmd),
        Cmd::MicFor(MicForCmd::Add { name, app, inputs }) => {
            let mut shown = String::new();
            let inputs = (!inputs.is_empty()).then_some(inputs);
            let ((id, from), rev) = c.edit(|cfg| {
                let i = named(cfg, &name, &mut shown)?;
                let prev = edit::mic_for_add(cfg, i, &app, inputs.clone())?;
                Ok((
                    cfg.junction[i].id.clone(),
                    prev.map(|p| (cfg.junction[p].id.clone(), cfg.junction[p].name.clone())),
                ))
            })?;
            let mut text = trf(
                "{app} records from {name} now, whatever microphone it picked.",
                &[("app", &app), ("name", &shown)],
            );
            if let Some((_, other)) = &from {
                text.push('\n');
                text.push_str(&trf(
                    "It no longer records from {other}.",
                    &[("other", other)],
                ));
            }
            Ok(done(
                rev,
                json!({ "id": id, "app": { "binary": app, "inputs": inputs }, "moved_from": from.map(|(id, _)| id) }),
                text,
            ))
        }
        Cmd::MicFor(MicForCmd::Remove { name, app }) => {
            let mut shown = String::new();
            let (id, rev) = c.edit(|cfg| {
                let i = named(cfg, &name, &mut shown)?;
                edit::mic_for_remove(cfg, i, &app)?;
                Ok(cfg.junction[i].id.clone())
            })?;
            let text = trf(
                "{app} records from the microphone it picked again.",
                &[("app", &app)],
            );
            Ok(done(
                rev,
                json!({ "id": id, "app": { "binary": app } }),
                text,
            ))
        }
        Cmd::Bus(BusCmd::Add { name, mono, count }) => {
            let per = if mono { 1 } else { 2 };
            let n = count.saturating_mul(per);
            let mut shown = String::new();
            let (channels, rev) = c.edit(|cfg| {
                let i = named(cfg, &name, &mut shown)?;
                edit::bus_add(cfg, i, n)?;
                Ok(cfg.junction[i].bus.channels)
            })?;
            let text = trf(
                "{name} now has {n} Bus channels.",
                &[("name", &shown), ("n", &channels)],
            );
            Ok(done(rev, json!({ "channels": channels }), text))
        }
        Cmd::Bus(BusCmd::Remove { name, channel }) => {
            let mut shown = String::new();
            let (channels, rev) = c.edit(|cfg| {
                let i = named(cfg, &name, &mut shown)?;
                edit::bus_remove(cfg, i, channel)?;
                Ok(cfg.junction[i].bus.channels)
            })?;
            let text = trf(
                "{name} now has {n} Bus channels.",
                &[("name", &shown), ("n", &channels)],
            );
            Ok(done(rev, json!({ "channels": channels }), text))
        }
        Cmd::Link { name, from, to } => links(&c, &name, &from, &to, true),
        Cmd::Unlink { name, from, to } => links(&c, &name, &from, &to, false),
        Cmd::Relink {
            name,
            from,
            to,
            leave,
        } => {
            let (id, shown) = resolve(&c, &name)?;
            let reference = match (from.parse::<End>()?, to.parse::<End>()?) {
                (End::Entry(input, ch), End::Bus(bus)) => LinkRef {
                    part: Part::Input(input),
                    pair: [ch, bus],
                }
                .to_string(),
                (End::Bus(bus), End::Entry(listen, ch)) => LinkRef {
                    part: Part::Listen(listen),
                    pair: [bus, ch],
                }
                .to_string(),
                _ => {
                    return Err(usage(
                        tr(
                            "A link goes from an Input channel to a Bus channel, or from a Bus channel to a Listen output channel.",
                        )
                        .into_owned(),
                        "Example: junc relink zoom mic:1 1",
                    ));
                }
            };
            let action = if leave { "leave" } else { "restore" };
            let rev = c.resolve_link(&id, &reference, action)?;
            let text = if leave {
                trf(
                    "Left {from} → {to} unlinked in {name}.",
                    &[("from", &from), ("to", &to), ("name", &shown)],
                )
            } else {
                trf(
                    "Put {from} → {to} back in {name}.",
                    &[("from", &from), ("to", &to), ("name", &shown)],
                )
            };
            Ok(done(
                rev,
                json!({ "reference": reference, "action": action }),
                text,
            ))
        }
        Cmd::Listen(ListenCmd::Add { name, output, id }) => {
            let mut shown = String::new();
            let (id, rev) = c.edit(|cfg| {
                let i = named(cfg, &name, &mut shown)?;
                edit::listen_add(cfg, i, &output, id.as_deref())
            })?;
            let text = trf(
                "{name} now plays to {output} ({id}).",
                &[("name", &shown), ("output", &output), ("id", &id)],
            );
            Ok(done(rev, json!({ "id": id }), text))
        }
        Cmd::Listen(ListenCmd::Remove { name, id }) => {
            let mut shown = String::new();
            let ((), rev) = c.edit(|cfg| {
                let i = named(cfg, &name, &mut shown)?;
                edit::listen_remove(cfg, i, &id)
            })?;
            let text = trf(
                "Removed Listen output {id} from {name}.",
                &[("id", &id), ("name", &shown)],
            );
            Ok(done(rev, json!({ "id": id }), text))
        }
    }
}

fn set_enabled(c: &Client, name: &str, to: Option<bool>) -> Result<Done> {
    let (config, _) = c.config()?;
    let j = &config.junction[edit::find(&config, name)?];
    let on = to.unwrap_or(!j.enabled);
    let (id, display) = (j.id.clone(), j.name.clone());
    let rev = c.junction(&id, async |p| p.set_enabled(on).await)?;
    let text = if on {
        trf("Turned {name} on.", &[("name", &display)])
    } else {
        trf("Turned {name} off.", &[("name", &display)])
    };
    Ok(done(rev, json!({ "id": id, "enabled": on }), text))
}

fn volume(c: &Client, name: &str, args: &[String], listen: Option<&str>) -> Result<Done> {
    match (args, listen) {
        ([p], None) => {
            let p = percent(p)?;
            let (id, display) = resolve(c, name)?;
            let rev = c.junction(&id, async |j| j.set_volume(u32::from(p)).await)?;
            let text = trf("{name} volume {p}%.", &[("name", &display), ("p", &p)]);
            Ok(done(rev, json!({ "id": id, "volume": p }), text))
        }
        ([p], Some(l)) => {
            let p = percent(p)?;
            let mut shown = String::new();
            let ((), rev) = c.edit(|cfg| {
                let i = named(cfg, name, &mut shown)?;
                edit::listen_volume(cfg, i, l, p)
            })?;
            let text = trf("Listen output {id} volume {p}%.", &[("id", &l), ("p", &p)]);
            Ok(done(rev, json!({ "listen": l, "volume": p }), text))
        }
        ([input, p], None) => {
            let p = percent(p)?;
            let mut shown = String::new();
            let ((), rev) = c.edit(|cfg| {
                let i = named(cfg, name, &mut shown)?;
                edit::input_volume(cfg, i, input, p)
            })?;
            let text = trf("Input {id} volume {p}%.", &[("id", input), ("p", &p)]);
            Ok(done(rev, json!({ "input": input, "volume": p }), text))
        }
        _ => Err(usage(
            "Give PERCENT, INPUT PERCENT, or --listen ID PERCENT.".into(),
            "Example: junc volume zoom mic 80",
        )),
    }
}

fn input(c: &Client, cmd: InputCmd) -> Result<Done> {
    match cmd {
        InputCmd::Add {
            name,
            source,
            exclusive,
            pro_audio,
            id,
        } => {
            let source = to_source(source);
            let described = c.describe().ok();
            // A device or an output keeps the name it shows now, so it
            // still reads as such while unplugged (owner, 2026-12-01).
            let label = match &source {
                Source::Device(node) | Source::Monitor(node) => described.as_ref().and_then(|d| {
                    d.candidates
                        .iter()
                        .find(|k| &k.node == node)
                        .map(|k| k.description.clone())
                        .filter(|t| !t.trim().is_empty())
                }),
                _ => None,
            };
            let mut shown = String::new();
            let (id, rev) = c.edit(|cfg| {
                let i = named(cfg, &name, &mut shown)?;
                let options = edit::InputOptions {
                    exclusive,
                    pro_audio,
                    id: id.as_deref(),
                    name: label.as_deref(),
                };
                edit::input_add(cfg, i, &source, &options)
            })?;
            let mut text = trf(
                "Added Input {id} to {name}.",
                &[("id", &id), ("name", &shown)],
            );
            let mut data = json!({ "id": id });
            // F18: a headset mic in A2DP switches the headset to its call
            // profile once it is recorded from.
            if let Source::Device(node) = &source
                && let Some(bt) = described.and_then(|d| {
                    d.candidates
                        .into_iter()
                        .find(|k| &k.node == node)
                        .and_then(|k| k.bluetooth)
                })
                && bt.switches_to_call
            {
                text.push('\n');
                text.push_str(&tr(
                    "Note: this is a Bluetooth headset mic. Using it switches the \
                     headset to its call profile, so playback drops to call quality \
                     while the mic is in use.",
                ));
                data["warning"] = json!("bluetooth_call_profile");
                data["bluetooth"] = json!(bt);
            }
            Ok(done(rev, data, text))
        }
        InputCmd::Remove { name, input } => {
            let mut shown = String::new();
            let ((), rev) = c.edit(|cfg| {
                let i = named(cfg, &name, &mut shown)?;
                edit::input_remove(cfg, i, &input)
            })?;
            let text = trf(
                "Removed Input {id} from {name}.",
                &[("id", &input), ("name", &shown)],
            );
            Ok(done(rev, json!({ "id": input }), text))
        }
        InputCmd::Enable { name, input } => input_enable(c, &name, &input, true),
        InputCmd::Disable { name, input } => input_enable(c, &name, &input, false),
        InputCmd::Exclusive { name, input, state } => {
            let on = state == "on";
            let mut shown = String::new();
            let ((), rev) = c.edit(|cfg| {
                let i = named(cfg, &name, &mut shown)?;
                edit::input_exclusive(cfg, i, &input, on)
            })?;
            let text = if on {
                trf("Input {id} is exclusive now.", &[("id", &input)])
            } else {
                trf("Input {id} is no longer exclusive.", &[("id", &input)])
            };
            Ok(done(rev, json!({ "id": input, "exclusive": on }), text))
        }
    }
}

fn input_enable(c: &Client, name: &str, input: &str, on: bool) -> Result<Done> {
    let mut shown = String::new();
    let ((), rev) = c.edit(|cfg| {
        let i = named(cfg, name, &mut shown)?;
        edit::input_enable(cfg, i, input, on)
    })?;
    let text = if on {
        trf("Turned Input {id} on.", &[("id", &input)])
    } else {
        trf("Turned Input {id} off.", &[("id", &input)])
    };
    Ok(done(rev, json!({ "id": input, "enabled": on }), text))
}

fn links(c: &Client, name: &str, from: &str, to: &str, add: bool) -> Result<Done> {
    let (from_end, to_end): (End, End) = (from.parse()?, to.parse()?);
    // The mapping in use, for Inputs and Listen outputs on the default one.
    let d = c.describe()?;
    let mut shown = String::new();
    // Set when an entry on the default mapping has no mapping in use yet
    // (its source or output is missing): it now has only the links given.
    let mut unknown_mapping = false;
    let (changed, rev) = c.edit(|cfg| {
        let i = named(cfg, name, &mut shown)?;
        let view = d.junctions.iter().find(|v| v.id == cfg.junction[i].id);
        let entry = match (&from_end, &to_end) {
            (End::Entry(id, _), _) | (_, End::Entry(id, _)) => Some(id),
            _ => None,
        };
        unknown_mapping = view.zip(entry).is_some_and(|(v, id)| {
            v.inputs
                .iter()
                .map(|x| (&x.id, x.custom_links, x.links.is_empty()))
                .chain(
                    v.listens
                        .iter()
                        .map(|x| (&x.id, x.custom_links, x.links.is_empty())),
                )
                .any(|(x, custom, empty)| x == id && !custom && empty)
        });
        if add {
            edit::link(cfg, i, view, &from_end, &to_end)
        } else {
            edit::unlink(cfg, i, view, &from_end, &to_end).map(|()| true)
        }
    })?;
    let text = match (add, changed) {
        (true, true) => trf("Linked {from} → {to}.", &[("from", &from), ("to", &to)]),
        (true, false) => trf(
            "{from} → {to} was already linked.",
            &[("from", &from), ("to", &to)],
        ),
        (false, _) => trf("Unlinked {from} → {to}.", &[("from", &from), ("to", &to)]),
    };
    let text = if unknown_mapping && add {
        format!(
            "{text}\n{}",
            tr(
                "It was not connected, so its default links were unknown: it now has only the links you set."
            )
        )
    } else {
        text
    };
    Ok(done(
        rev,
        json!({ "from": from, "to": to, "linked": add }),
        text,
    ))
}

fn error_json(e: &ErrorBody) -> Value {
    let mut error = json!({ "code": e.code, "message": e.message });
    if let Some(h) = &e.hint {
        error["hint"] = json!(h);
    }
    if let Some(loc) = e.diagnostics.first().and_then(|d| d.location.as_ref()) {
        error["location"] = json!(loc);
    }
    if e.diagnostics.len() > 1 {
        error["diagnostics"] = json!(e.diagnostics);
    }
    json!({ "junc": 1, "ok": false, "error": error })
}

fn print_json(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

fn main() -> ExitCode {
    let wants_json = std::env::args().any(|a| a == "--json");
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if wants_json && e.use_stderr() => {
            let text = e.render().to_string();
            let first = text.lines().next().unwrap_or_default();
            let message = first.strip_prefix("error: ").unwrap_or(first).to_owned();
            let body = ErrorBody::new("E_USAGE", message, Some("See `junc --help`."));
            print_json(&error_json(&body));
            return ExitCode::from(2);
        }
        Err(e) => e.exit(),
    };
    // Text for people follows --lang, Omarchy's language or the locale;
    // --json output is always English (architecture §5).
    if !cli.json {
        junc_l10n::set_language(&junc_l10n::resolve(&junc_l10n::Sources::from_env(
            cli.lang.as_deref(),
        )));
    }
    let _ = cli.no_color; // Output has no colors yet.
    match run(cli.cmd, cli.json) {
        Ok(d) if cli.json => {
            let mut doc = json!({ "junc": 1, "ok": true, "data": d.data });
            if let Some(rev) = d.revision {
                doc["revision"] = json!(rev);
            }
            print_json(&doc);
            ExitCode::SUCCESS
        }
        Ok(d) => {
            if !cli.quiet && !d.text.is_empty() {
                println!("{}", d.text.trim_end());
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            if cli.json {
                print_json(&error_json(&e));
            } else {
                eprint!("{}", human::error(&e));
            }
            ExitCode::from(junc_cli::errors::exit_code(&e.code))
        }
    }
}

/// `junc import scan` and `junc import ID…` (F13).
fn import(c: &Client, ids: &[String], kind: Option<junc_cli::args::ImportAs>) -> Result<Done> {
    let found = c.scan_importable()?;
    if ids == ["scan"] {
        let text = if found.is_empty() {
            tr("No null sinks or loopbacks to import.").into_owned()
        } else {
            found
                .iter()
                .map(human::importable)
                .collect::<Vec<_>>()
                .join("\n")
        };
        return Ok(Done {
            revision: None,
            data: json!(found),
            text,
        });
    }
    let items = ids
        .iter()
        .map(|id| {
            found.iter().find(|i| &i.id == id).ok_or_else(|| {
                ErrorBody::new(
                    "E_NOT_FOUND",
                    trf("No setup '{id}' to import.", &[("id", id)]),
                    Some("List them with: junc import scan"),
                )
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let (made, rev) = c.edit(|cfg| {
        items
            .iter()
            .map(|item| {
                let as_cable = match kind {
                    Some(k) => k == junc_cli::args::ImportAs::Cable,
                    None => item.suggested == "cable",
                };
                edit::import(cfg, item, as_cable)
            })
            .collect::<Result<Vec<String>>>()
    })?;
    let text = trf(
        "Imported as {ids}. The old setups still run; remove them when the new ones work.",
        &[("ids", &made.join(", "))],
    );
    Ok(done(rev, json!({ "ids": made }), text))
}

/// The juncd next to this junc (or `JUNC_JUNCD`, or the one in PATH).
fn juncd_path() -> PathBuf {
    if let Some(p) = std::env::var_os("JUNC_JUNCD") {
        return PathBuf::from(p);
    }
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("juncd")))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("juncd"))
}

/// `junc teardown` (F20, uninstall): stop and disable the daemon, remove
/// every JUNC object through `juncd --teardown`, unlink the skill.
fn teardown(yes: bool, json_mode: bool) -> Result<Done> {
    let interactive = std::io::stdin().is_terminal() && !json_mode;
    if !yes
        && !(interactive
            && confirm(&tr(
                "Remove all JUNC devices and links and stop juncd? Your config stays.",
            )))
    {
        return Err(ErrorBody::new(
            "E_NEEDS_CONFIRMATION",
            tr("Nothing removed.").into_owned(),
            Some("Add --yes to remove without asking."),
        ));
    }
    // 1. The daemon must not run, or it would build everything again.
    let service = match service::disable_and_stop() {
        Ok(()) => "disabled",
        Err(e) if e.code == "E_NOT_FOUND" => "not_installed",
        Err(e) if e.code == "E_NO_SYSTEMD" => "no_systemd",
        Err(e) => return Err(e),
    };
    if Client::connect().is_ok_and(|c| c.running()) {
        return Err(ErrorBody::new(
            "E_SERVICE",
            tr("juncd still runs (it was started outside systemd).").into_owned(),
            Some("Stop it (pkill -x juncd), then run junc teardown again."),
        ));
    }
    // 2. Its objects linger in PipeWire; juncd itself removes them and puts
    //    the system defaults back.
    let juncd = juncd_path();
    let status = std::process::Command::new(&juncd)
        .arg("--teardown")
        .status()
        .map_err(|e| {
            ErrorBody::new(
                "E_SERVICE",
                trf(
                    "cannot run {juncd}: {e}",
                    &[("juncd", &juncd.display()), ("e", &e)],
                ),
                Some("Is the junc package installed completely?"),
            )
        })?;
    if !status.success() {
        return Err(ErrorBody::new(
            "E_SERVICE",
            tr("Some JUNC objects could not be removed.").into_owned(),
            Some("They go away at the next PipeWire restart: systemctl --user restart pipewire"),
        ));
    }
    // 3. Skill links (best effort: a missing skill directory is fine).
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let skill = skill::skill_dir()
        .and_then(|dir| skill::unlink(&home, &dir))
        .map(|e| json!(e))
        .unwrap_or(Value::Null);
    // 4. The Omarchy menu row and icons (best effort too).
    let omarchy = omarchy::uninstall(&omarchy::omarchy_config(&home))
        .map(|e| json!(e))
        .unwrap_or(Value::Null);
    omarchy::redraw_icons(&home, false);
    Ok(Done {
        revision: None,
        data: json!({
            "service": service, "objects_removed": true, "skill": skill, "omarchy": omarchy,
        }),
        text: tr("JUNC is removed from the audio system. Your config is kept in ~/.config/junc.")
            .into_owned(),
    })
}
