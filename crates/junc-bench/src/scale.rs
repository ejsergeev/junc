// SPDX-License-Identifier: GPL-3.0-or-later

//! `junc-bench scale`: what JUNC costs as a Junction grows (V3; PRD
//! "linear at 1/8/16/64 ch, 1–20 Inputs, nesting 1–4"). Runs under
//! `scripts/ci/with-pipewire.sh`: for each case a fresh juncd routes
//! players that play noise into Junctions, and the bench reads the DSP
//! time PipeWire reports for JUNC's nodes (pw-top's BUSY), the CPU of the
//! PipeWire process and juncd's PSS.

use crate::run::{Kill, log, rollup_kb, wait_for};
use junc_core::graph::Graph;
use junc_pw::PwBackend;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

/// One measured case.
pub struct Case {
    /// What grows: "channels", "inputs" or "nesting".
    pub kind: &'static str,
    /// How far.
    pub n: u32,
    /// Sum of pw-top's BUSY over JUNC's nodes, µs per cycle.
    pub busy_us: f64,
    /// CPU of the PipeWire process, % of one core.
    pub pipewire_cpu: f64,
    /// juncd's PSS, kB.
    pub pss_kb: f64,
}

const SECONDS: u64 = 10;

fn positions(ch: u32) -> String {
    match ch {
        1 => "MONO".to_owned(),
        2 => "FL,FR".to_owned(),
        n => (0..n)
            .map(|i| format!("AUX{i}"))
            .collect::<Vec<_>>()
            .join(","),
    }
}

/// Noise for `secs` seconds of `ch` channels, s16.
fn noise(path: &Path, ch: u32, secs: u32) -> Result<(), String> {
    let mut x: u32 = 0x1234_5678;
    let n = 48_000 * secs as usize * ch as usize;
    let mut bytes = Vec::with_capacity(n * 2);
    for _ in 0..n {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [_, _, lo, hi] = x.to_le_bytes();
        bytes.extend_from_slice(&[lo, hi]);
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn player(app: &str, ch: u32, file: &Path) -> Result<Kill, String> {
    Command::new("pw-cat")
        .args(["-p", "--raw", "--format", "s16", "--rate", "48000"])
        .args([
            "--channels",
            &ch.to_string(),
            "--channel-map",
            &positions(ch),
        ])
        // The quantum stays at the default; pw-cat's own 100 ms would
        // raise it to 2048 and halve the cycles measured.
        .args(["--latency", "1024", "-P"])
        .arg(format!(
            "{{ node.name={app} application.name={app} node.autoconnect=false }}"
        ))
        .arg(file)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(Kill)
        .map_err(|e| format!("pw-cat: {e}"))
}

/// The PipeWire process of this session (same `XDG_RUNTIME_DIR`).
fn pipewire_pid() -> Option<u32> {
    let ours = format!("XDG_RUNTIME_DIR={}", std::env::var("XDG_RUNTIME_DIR").ok()?);
    std::fs::read_dir("/proc").ok()?.flatten().find_map(|e| {
        let pid: u32 = e.file_name().to_str()?.parse().ok()?;
        let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        if comm.trim() != "pipewire" {
            return None;
        }
        let env = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
        env.split(|b| *b == 0)
            .any(|kv| kv == ours.as_bytes())
            .then_some(pid)
    })
}

/// utime + stime of `pid`, in clock ticks.
fn cpu_ticks(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = stat.rsplit_once(')')?.1;
    let f: Vec<&str> = rest.split_whitespace().collect();
    Some(f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?)
}

fn clock_ticks() -> f64 {
    Command::new("getconf")
        .arg("CLK_TCK")
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok())
        .unwrap_or(100.0)
}

/// "5.3us", "1.2ms" → µs.
fn micros(s: &str) -> Option<f64> {
    if let Some(v) = s.strip_suffix("us") {
        v.parse().ok()
    } else if let Some(v) = s.strip_suffix("ms") {
        v.parse::<f64>().ok().map(|v| v * 1000.0)
    } else {
        s.strip_suffix('s')
            .and_then(|v| v.parse::<f64>().ok())
            .map(|v| v * 1e6)
    }
}

/// Median over pw-top snapshots of the summed BUSY of `junc.` nodes (one
/// snapshot is too noisy on a busy desktop).
fn junc_busy_us() -> f64 {
    let out = Command::new("pw-top")
        .args(["-b", "-n", "9"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    // The first snapshot has no timings yet.
    let mut sums: Vec<f64> = out
        .split("S   ID")
        .skip(2)
        .map(|snap| {
            snap.lines()
                .filter_map(|l| {
                    let f: Vec<&str> = l.split_whitespace().collect();
                    (f.last()?.starts_with("junc.")).then(|| micros(f.get(5)?))?
                })
                .sum()
        })
        .collect();
    if sums.is_empty() {
        return 0.0;
    }
    crate::run::percentile(&mut sums, 0.5)
}

/// Runs one case: `config`, players `(app, channels)`, until `routed`.
fn measure(
    dir: &Path,
    kind: &'static str,
    n: u32,
    config: &str,
    players: &[(String, u32)],
    routed: impl Fn(&Graph) -> bool,
) -> Result<Case, String> {
    let juncd = crate::bins()?.join("juncd");
    let cfg = dir.join(format!("{kind}-{n}.toml"));
    std::fs::write(&cfg, config).map_err(|e| e.to_string())?;
    let (tx, rx) = channel();
    let _observer = PwBackend::spawn(move |e| {
        let _ = tx.send(e);
    })
    .map_err(|e| e.to_string())?;
    let mut g = Graph::default();
    let daemon = Kill(
        Command::new(&juncd)
            .args(["--no-dbus", "--config"])
            .arg(&cfg)
            .arg("--state-dir")
            .arg(dir)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("juncd: {e}"))?,
    );
    let mut running = Vec::new();
    for (app, ch) in players {
        let file = dir.join(format!("noise-{ch}.raw"));
        if !file.exists() {
            noise(&file, *ch, 20)?;
        }
        running.push(player(app, *ch, &file)?);
    }
    wait_for(&rx, &mut g, Duration::from_secs(10), &routed)
        .ok_or(format!("{kind} {n}: not routed within 10 s"))?;
    std::thread::sleep(Duration::from_secs(2));
    let pw = pipewire_pid().ok_or("no PipeWire process in this session")?;
    let before = cpu_ticks(pw).unwrap_or(0);
    std::thread::sleep(Duration::from_secs(SECONDS));
    let after = cpu_ticks(pw).unwrap_or(0);
    let busy_us = junc_busy_us();
    #[expect(
        clippy::cast_precision_loss,
        reason = "tick counts stay far below 2^52"
    )]
    let pipewire_cpu = (after - before) as f64 / clock_ticks() / SECONDS as f64 * 100.0;
    let pss_kb = rollup_kb(daemon.0.id(), "Pss").unwrap_or(0.0);
    drop(running);
    drop(daemon);
    // A config without Junctions takes everything down again.
    let empty = dir.join("empty.toml");
    std::fs::write(&empty, "schema = 1\n").map_err(|e| e.to_string())?;
    let clean = Kill(
        Command::new(&juncd)
            .args(["--no-dbus", "--config"])
            .arg(&empty)
            .arg("--state-dir")
            .arg(dir)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("juncd: {e}"))?,
    );
    wait_for(&rx, &mut g, Duration::from_secs(5), |g| {
        !g.nodes.values().any(junc_core::graph::Node::is_junc)
    })
    .ok_or("JUNC's nodes did not go away")?;
    drop(clean);
    let case = Case {
        kind,
        n,
        busy_us,
        pipewire_cpu,
        pss_kb,
    };
    log(&format!(
        "{kind} {n}: JUNC DSP {busy_us:.1} µs/cycle, PipeWire {pipewire_cpu:.2} % CPU, juncd PSS {pss_kb:.0} kB"
    ));
    Ok(case)
}

/// Every Input of these Junctions has a JUNC link from its player.
fn fed(g: &Graph, gains: &[String]) -> bool {
    gains.iter().all(|gain| {
        g.node_by_name(gain).is_some_and(|n| {
            g.links
                .values()
                .any(|l| l.is_junc() && l.input_node == n.id)
        })
    })
}

/// All cases, in order.
pub fn run() -> Result<Vec<Case>, String> {
    let dir = std::env::temp_dir().join(format!("junc-scale-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for ch in [1, 8, 16, 64] {
        let config = format!(
            "schema = 1\n[[junction]]\nid = \"s\"\nname = \"Scale\"\n[junction.bus]\nchannels = {ch}\n\
             [[junction.input]]\nid = \"app\"\nmatch = {{ app = \"scale-app\" }}\n"
        );
        let gains = vec!["junc.s.in.app".to_owned()];
        out.push(measure(
            &dir,
            "channels",
            ch,
            &config,
            &[("scale-app".to_owned(), ch)],
            |g| fed(g, &gains),
        )?);
    }
    for n in [1, 5, 10, 20] {
        let mut config = String::from("schema = 1\n[[junction]]\nid = \"s\"\nname = \"Scale\"\n");
        let mut players = Vec::new();
        let mut gains = Vec::new();
        for i in 0..n {
            config.push_str(&format!(
                "[[junction.input]]\nid = \"a{i}\"\nmatch = {{ app = \"scale-app-{i}\" }}\n"
            ));
            players.push((format!("scale-app-{i}"), 2));
            gains.push(format!("junc.s.in.a{i}"));
        }
        out.push(measure(&dir, "inputs", n, &config, &players, |g| {
            fed(g, &gains)
        })?);
    }
    for depth in [1, 2, 3, 4] {
        let mut config = String::from(
            "schema = 1\n[[junction]]\nid = \"n0\"\nname = \"N0\"\n\
             [[junction.input]]\nid = \"app\"\nmatch = { app = \"scale-app\" }\n",
        );
        let mut gains = vec!["junc.n0.in.app".to_owned()];
        for k in 1..=depth {
            config.push_str(&format!(
                "[[junction]]\nid = \"n{k}\"\nname = \"N{k}\"\n\
                 [[junction.input]]\nid = \"up\"\nmatch = {{ junction = \"n{}\" }}\n",
                k - 1
            ));
            gains.push(format!("junc.n{k}.in.up"));
        }
        out.push(measure(
            &dir,
            "nesting",
            depth,
            &config,
            &[("scale-app".to_owned(), 2)],
            |g| fed(g, &gains),
        )?);
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(out)
}
