// SPDX-License-Identifier: GPL-3.0-or-later

//! One JUNC window per session (architecture §7.1): the first junc-gui
//! owns the GUI's bus name; another one asks it to show its window and
//! ends. On a private bus that can start nothing.

use junc_gui::instance::{self, Claim};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A session bus that can start nothing.
const BUS_CONF: &str = r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

fn private_bus() -> Option<(Kill, String)> {
    // No service directories: with JUNC installed, the standard ones let
    // the bus start /usr/bin/juncd, on the user's PipeWire and config,
    // in place of the daemon under test.
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let conf = std::env::temp_dir().join(format!("junc-test-bus-{}-{n}.conf", std::process::id()));
    std::fs::write(&conf, BUS_CONF).ok()?;
    let mut child = Command::new("dbus-daemon")
        .arg(format!("--config-file={}", conf.display()))
        .args(["--nofork", "--nopidfile", "--print-address=1"])
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut line = String::new();
    BufReader::new(child.stdout.take()?)
        .read_line(&mut line)
        .ok()?;
    // Read at start; the bus no longer needs it.
    let _ = std::fs::remove_file(&conf);
    Some((Kill(child), line.trim().to_owned()))
}

#[test]
fn a_second_window_shows_the_first_and_ends() {
    let Some((_bus, address)) = private_bus() else {
        assert!(
            std::env::var_os("CI").is_none(),
            "dbus-daemon is missing in CI"
        );
        eprintln!("skipped: no dbus-daemon");
        return;
    };
    let shown = Arc::new(AtomicUsize::new(0));
    let s = shown.clone();
    let first = instance::claim(Some(&address), move || {
        s.fetch_add(1, Ordering::SeqCst);
    })
    .expect("claim");
    assert!(matches!(first, Claim::First(_)), "{first:?}");
    assert_eq!(shown.load(Ordering::SeqCst), 0);

    let second =
        instance::claim(Some(&address), || panic!("the second never shows")).expect("claim");
    assert!(matches!(second, Claim::Running), "{second:?}");
    let end = Instant::now() + Duration::from_secs(5);
    while shown.load(Ordering::SeqCst) == 0 {
        assert!(
            Instant::now() < end,
            "the first window was never asked to show"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(shown.load(Ordering::SeqCst), 1);

    // When the first one ends, the next junc-gui is the first again.
    drop(first);
    let again = instance::claim(Some(&address), || {}).expect("claim");
    assert!(matches!(again, Claim::First(_)), "{again:?}");
}
