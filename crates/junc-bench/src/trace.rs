// SPDX-License-Identifier: GPL-3.0-or-later

//! `junc-bench relink-trace` (B29): where a re-link's time goes. An
//! isolated juncd (own config, state and private D-Bus) runs on the
//! session's PipeWire with `JUNC_PW_DEBUG`, a light observer watches the
//! registry, and each app restart is split into stages:
//!
//! - **announce**: the server announced the app's node (light observer) →
//!   juncd's backend got the same global;
//! - **batch**: → juncd's backend sent the snapshot with it (bind, info,
//!   round trip, and waiting for other objects' info);
//! - **plan**: → juncd started applying the actions; this includes
//!   waiting for the app's own ports, so **ports** (announced app node →
//!   both its ports announced) is reported on its own too;
//! - **create**: → the server announced both new links (light observer).
//!
//! **juncd** is the total less **ports**: from the app's ports, which juncd
//! cannot link before they exist, to the links.

use crate::run::{Kill, log, percentile, pw_cat};
use junc_pw::light::{Light, Seen, View};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const APP: &str = "junc-relink-app";

/// One Junction whose Input is the trace app; nothing is heard anywhere.
fn config() -> String {
    format!(
        "schema = 1\n[[junction]]\nid = \"relink\"\nname = \"Relink trace\"\n\
         [[junction.input]]\nid = \"app\"\nmatch = {{ app = \"{APP}\" }}\n"
    )
}

/// One restart, in ms from the server's announcement of the app's node.
#[derive(Debug, Clone, Copy)]
pub struct Stages {
    pub ports: f64,
    pub announce: f64,
    pub batch: f64,
    pub plan: f64,
    pub create: f64,
}

impl Stages {
    fn total(&self) -> f64 {
        self.announce + self.batch + self.plan + self.create
    }

    /// From the app's ports to the links: what juncd itself adds.
    fn juncd(&self) -> f64 {
        self.total() - self.ports
    }
}

fn ms(a: Instant, b: Instant) -> f64 {
    b.saturating_duration_since(a).as_secs_f64() * 1000.0
}

/// juncd's stderr lines, stamped as they arrive.
fn stderr_lines(child: &mut std::process::Child) -> Receiver<(Instant, String)> {
    let (tx, rx) = channel();
    let err = child.stderr.take().expect("piped stderr");
    std::thread::spawn(move || {
        for line in BufReader::new(err).lines() {
            let Ok(line) = line else { break };
            if tx.send((Instant::now(), line)).is_err() {
                break;
            }
        }
    });
    rx
}

/// Splits one restart: `lines` are juncd's since the app started.
fn split(
    lines: &[(Instant, String)],
    app: u32,
    announced: Instant,
    ported: Instant,
    linked: Instant,
) -> Option<Stages> {
    let global = format!("junc-pw: global {app} ");
    let i = lines.iter().position(|(_, l)| l.starts_with(&global))?;
    let j = i + lines[i..]
        .iter()
        .position(|(_, l)| l.starts_with("junc-pw: snapshot"))?;
    let k = j + lines[j..]
        .iter()
        .position(|(_, l)| l.starts_with("juncd: applying"))?;
    let (b, c, d) = (lines[i].0, lines[j].0, lines[k].0);
    Some(Stages {
        ports: ms(announced, ported),
        announce: ms(announced, b),
        batch: ms(b, c),
        plan: ms(c, d),
        create: ms(d, linked),
    })
}

/// Runs `n` app restarts against an isolated `juncd` and prints the stages.
pub fn run(juncd: &Path, n: usize) -> Result<Vec<Stages>, String> {
    let dir = std::env::temp_dir().join(format!("junc-trace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let cfg = dir.join("junctions.toml");
    std::fs::write(&cfg, config()).map_err(|e| e.to_string())?;
    let (_bus, address) = crate::run::private_bus_with(&crate::gui::bus_config(&dir)?)?;

    let (_light, seen) = Light::spawn().map_err(|e| e.to_string())?;
    let mut view = View::default();
    let mut daemon = Kill(
        Command::new(juncd)
            .arg("--config")
            .arg(&cfg)
            .arg("--state-dir")
            .arg(&dir)
            .env("DBUS_SESSION_BUS_ADDRESS", &address)
            .env("JUNC_PW_DEBUG", "1")
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("juncd: {e}"))?,
    );
    let lines = stderr_lines(&mut daemon.0);
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let (_, l) = lines
            .recv_timeout(end.saturating_duration_since(Instant::now()))
            .map_err(|_| "juncd did not reach a complete graph")?;
        if l.starts_with("juncd: graph complete") {
            break;
        }
    }

    let mut out = Vec::new();
    for i in 0..n {
        let mut got = Vec::new();
        let r = restart(&seen, &mut view, APP, i, || {
            while let Ok(l) = lines.try_recv() {
                got.push(l);
            }
        });
        let r = match r {
            Ok(r) => r,
            Err(e) => {
                for (_, l) in got.iter().filter(|(_, l)| !l.starts_with("junc-pw:")) {
                    log(&format!("juncd said: {l}"));
                }
                return Err(e);
            }
        };
        // juncd's log lines up to the links (and a little after) are in.
        std::thread::sleep(Duration::from_millis(50));
        while let Ok(l) = lines.try_recv() {
            got.push(l);
        }
        match split(&got, r.app, r.announced, r.ported, r.linked) {
            Some(s) => out.push(s),
            None => log(&format!("restart {i}: could not split juncd's log")),
        }
    }
    print(&mut out.clone());
    Ok(out)
}

/// One app restart as the light observer saw it.
struct Restart {
    app: u32,
    announced: Instant,
    ported: Instant,
    linked: Instant,
}

/// Starts the app `app` once and waits for both its links into a Junction;
/// `tick` runs while waiting.
fn restart(
    seen: &Receiver<(Instant, Seen)>,
    view: &mut View,
    app_name: &str,
    i: usize,
    mut tick: impl FnMut(),
) -> Result<Restart, String> {
    // Settle, then catch up with what came before this restart.
    std::thread::sleep(Duration::from_millis(300));
    while let Ok((_, s)) = seen.try_recv() {
        view.apply(&s);
    }
    tick();
    let _proc = pw_cat(
        &["-p"],
        &format!("{{ node.name={app_name} application.name={app_name} }}"),
        Path::new("/dev/zero"),
    )?;
    let mut app: Option<(u32, Instant)> = None;
    let mut ported = None;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if Instant::now() > deadline {
            let to: Vec<_> = app
                .map(|(id, _)| {
                    view.links
                        .values()
                        .filter(|(f, _)| *f == id)
                        .map(|(_, t)| view.nodes.get(t).cloned().unwrap_or_default())
                        .collect()
                })
                .unwrap_or_default();
            tick();
            return Err(format!(
                "restart {i}: not re-linked within 3 s (app {app:?}, links to {to:?})"
            ));
        }
        if let Ok((t, s)) = seen.recv_timeout(Duration::from_millis(5)) {
            view.apply(&s);
            if let Seen::Node { id, name } = &s
                && name == app_name
            {
                app = Some((*id, t));
            }
            if let Some((id, announced)) = app {
                if ported.is_none() && view.ports_of(id) == 2 {
                    ported = Some(t);
                }
                if matches!(s, Seen::Link { .. }) && view.links_into_junc(id) == 2 {
                    return Ok(Restart {
                        app: id,
                        announced,
                        ported: ported.unwrap_or(announced),
                        linked: t,
                    });
                }
            }
        }
        tick();
    }
}

/// Re-link times of the juncd already running in this session (the owner's
/// laptop): `app` must match one of its Junctions' Inputs. Returns
/// (p50, p95, max) from the app's node and p95 from its ports, in ms.
pub fn live(app: &str, n: usize) -> Result<(f64, f64, f64, f64), String> {
    let (_light, seen) = Light::spawn().map_err(|e| e.to_string())?;
    let mut view = View::default();
    let (mut total, mut after) = (Vec::new(), Vec::new());
    for i in 0..n {
        let r = restart(&seen, &mut view, app, i, || {})?;
        total.push(ms(r.announced, r.linked));
        after.push(ms(r.ported, r.linked));
    }
    Ok((
        percentile(&mut total, 0.5),
        percentile(&mut total, 0.95),
        percentile(&mut total, 1.0),
        percentile(&mut after, 0.95),
    ))
}

fn print(v: &mut [Stages]) {
    if v.is_empty() {
        return;
    }
    let col = |f: fn(&Stages) -> f64, name: &str| {
        let mut x: Vec<f64> = v.iter().map(f).collect();
        println!(
            "{name:>9}: p50 {:6.1}  p95 {:6.1}  max {:6.1} ms",
            percentile(&mut x, 0.5),
            percentile(&mut x, 0.95),
            percentile(&mut x, 1.0)
        );
    };
    println!("re-link stages over {} restarts:", v.len());
    col(|s| s.ports, "ports");
    col(|s| s.announce, "announce");
    col(|s| s.batch, "batch");
    col(|s| s.plan, "plan");
    col(|s| s.create, "create");
    col(Stages::total, "total");
    col(Stages::juncd, "juncd");
}
