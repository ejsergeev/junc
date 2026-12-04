# Beta exit review

Date: 2026-12-04. Scope: the GUI, tray, packages and signed repository
(docs/plan.md, "Beta", B1–B30). Main at 55c5565, the same code as the
packages r722 in `junc-testing`. The tag `v0.1.0-beta` is made only
after the owner says go.

## Verdict

**Go, with the known issues below.** Every v1 requirement F1–F25 is in
the GUI or the CLI as the PRD places it, has automated tests that CI runs
on both architectures, and was run by the owner on the laptop with the
Komplete Audio 2, Bluetooth headsets, Zoom and Omarchy (B27). Every
performance target is met on the owner's M1. What is left is test
depth where CI has no hardware, and v1 work already in the plan.

## Exit criteria

"All v1 features in the GUI; all agent checks green; owner walkthrough
with the real USB interface. Packages in `junc-testing`."

| Criterion | State | |
| --- | --- | --- |
| All v1 features in the GUI | F1–F11, F13–F19, F21–F24 have screens (46 scenarios, goldens in en, en_XA, de, ja; AT-SPI trees); F12 and F25 are the CLI and the skill; F20 shows "JUNC updated … audio kept running" | ✅ |
| All agent checks green | skill check (commands parse, examples validate, reference fresh), JSON goldens (`describe`, plans, validation, schema), dry run changes nothing; CI on x86_64 and aarch64 | ✅ |
| Owner walkthrough with the real USB interface | B27: 52 steps, 50 marked, none failed, the other two tried by hand; fixes in PR #94 | ✅ |
| Packages in `junc-testing` | signed (B24 key), published from main by CI, installed on both architectures; the owner runs r722 | ✅ |

## Requirements and their proof

CI = `scripts/ci/in-container.sh` on every PR and on main, x86_64 and
aarch64: the workspace tests (about 290), live tests on an isolated
PipeWire, the systemd user session, GUI goldens and AT-SPI trees,
hidden-window CPU, daemon bench. Full table: architecture §11.2–11.3.

| Req | What | Strongest automated proof | Owner laptop (B27) | |
| --- | --- | --- | --- | --- |
| F1 | Junction as a device | `every_audio_api_sees_a_junction` (pactl, JACK, native) | Zoom, PulseAudio, JACK | ✅ |
| F2 | Inputs, nesting | `nesting_four_deep_is_bit_exact`, loops refused | Komplete, apps, nested Junction | ✅ (monitor Inputs not routed in a test) |
| F3/F4 | Bus channels, links | `custom_links_place_an_input_on_chosen_bus_channels`; drag and keys in the GUI | drag, keys, Del, channel removal | ✅ |
| F5 | Cable | `cable_delivers_one_app_to_another_bit_exact` | browser → recorder | ✅ |
| F6/F7/F8 | Listen, volume, meters, on/off | `on_off_and_listen_channels`, `volumes_scale_the_audio`, meter tests | Komplete headphones, sliders, Space | ✅ |
| F9 | Login, restart, crash | systemd session in CI (login, logout, restore < 1 s); PipeWire restart | PipeWire restart, SIGKILL of juncd | ✅ (systemd restart after a crash is hand-checked only) |
| F10 | Re-link | 60 app restarts p95 < 100 ms; 10 device re-plugs | app and Komplete come and go | ✅ |
| F11 | Exclusive | `exclusive_takes_the_app_off_the_speakers_and_back` | incl. Omarchy's output switch (#94) | ✅ |
| F12 | CLI | config edits keep comments, error codes and hints | the whole pass of s10–s17 by CLI | ✅ |
| F13 | Import | null sinks and `pw-loopback` imported live | null-sink imported | ✅ |
| F14 | Languages | live switch, Omarchy follow, CLI messages, 4-language goldens | de, ru live | ✅ (46 languages are V1/V2) |
| F15 | Pro Audio | profile logic on the mock graph; picker offer | — (Komplete has 2 channels either way) | ⚠️ unit and GUI only |
| F16 | Default device | `default_input_set_restored_and_cleared` | default input set and restored | ✅ (default output unit-tested only) |
| F17 | Never fight | `relinks_on_churn_and_does_not_fight_overrides` | link removed by another tool | ✅ |
| F18 | Bluetooth | profile warning on the mock graph and in the GUI | AirPods/Pixel Buds mic, headset profile (#94) | ⚠️ no bluez in CI; hand-checked |
| F19 | Doctor, bug report | doctor cases incl. Asahi; report scrubbed, golden | 8 checks green; no personal data | ✅ |
| F20 | Upgrade, teardown | re-exec mid-playback, teardown, `pre_remove` | omarchy update r694 → r698 kept the audio | ✅ |
| F21 | Omarchy | live theme retint, language follow, menu row | theme, language, menu row | ✅ |
| F22 | Hand edits | live apply; bad edit keeps the last good config | both | ✅ |
| F23 | Capture indicator, watch | `watch_reports_captured_apps`; tray menu tree | `junc watch`, tray | ✅ (tray label not tied to `CaptureApps` in a test) |
| F24 | Presets, templates | 11 preset tests, CLI templates, GUI slots | export, import, Mic + App | ✅ |
| F25 | Agent skill | skill check, `describe`/schema goldens, dry run | agent built a Junction through the CLI | ✅ |

## Measured against the PRD

Daemon, `junc-bench` (10 Junctions, isolated PipeWire). Laptop: the
installed r722 binaries on the owner's busy desktop, one run.

| Metric | Target | CI x86_64 | CI aarch64 | Owner laptop |
| --- | --- | --- | --- | --- |
| Added latency | 0 quanta | 0 | 0 | 0 |
| Bit-exact at unity | exact | ✅ | ✅ | ✅ |
| Daemon PSS | < 10 MB | 6.0 MB | 5.5 MB | 4.4 MB |
| Idle wakeups | 0/s | 0 | 0 | 0 |
| Restore, 10 Junctions | < 1 s | 173 ms | 124 ms | 366 ms |
| Re-link p95 | < 100 ms | 13 ms | 11 ms | 58 ms |
| Recovery after a PipeWire restart (JUNC's share) | < 1 s | 15 ms | 10 ms | 45 ms (1.2 s with WirePlumber) |
| `junc enable` p95 | < 50 ms | 6.5 ms | 5.4 ms | 16 ms |
| Daemon binary | < 5 MB | 3.3 MB | 3.1 MB | 2.3 MB (package) |

The laptop's restore and re-link are above the CI runners' baselines (the
gate's regression check is for CI runners, not this desktop) and well
inside the PRD targets; B29 measured re-link p95 40–55 ms here.

GUI, `scripts/gui/perf.sh --hyprland` on the owner's M1 (window on a
temporary headless monitor), four runs of r722:

| Metric | Target | Owner laptop | B26 (2026-11-28) |
| --- | --- | --- | --- |
| First frame with juncd's state | < 300 ms | 142–178 ms warm, 273 ms cold | 114–193 ms |
| PSS | < 80 MB | 56.9–58.0 MB | 77.8–79.0 MB |
| CPU, meters moving | < 2 % | 0.7–0.8 % | 0.6–0.7 % |
| CPU, hidden | 0 % | 0 % in three runs, one tick in one | one tick in one run of five |
| Drag render p95 | < 16 ms | 9.3–10.1 ms | 8.5–8.7 ms |

The hidden tick is the known library wakeup (owner decision 2026-11-28,
slint-ui/slint#15234). New: junc-gui's main thread also switched 9 times
in 10 s while hidden (well under one tick); worth a look in v1.

## Known issues

1. **CLI gaps** noted in the walkthrough: three were already closed the
   same evening and are in r722 (`junc relink … [--leave]`, `junc input
   exclusive NAME INPUT on|off`, `--app` also finds an app by the name it
   shows, for `pw-cat` and ALSA clients). The fourth, `junc status NAME`
   not mentioning a broken config file, is fixed before the tag.
2. **Zoom in Chromium ignores its own microphone choice** and keeps
   Chromium's default capture stream. v1 task V12 (owner, 2026-12-01).
3. **An Input of an app that also records** can feed a call back into
   itself. v1 task V13.
4. **Test depth where CI has no hardware**: no live test routes a monitor
   Input; systemd's restart after a juncd crash, a Junction as the default
   output, a real Pro Audio switch and Bluetooth are unit, GUI or hand
   checks only; the tray's "Capturing" label is not tested against
   `CaptureApps`; most GUI states sit in one long test
   (`states.rs`), where the first failure hides the rest. For V7.
5. **No nightly run yet**: the 46-language screenshots (V2) and the 24 h
   soak (V3) are v1 work.
6. **Below JUNC**, seen on the laptop: once, the MacBook speakers stayed
   silent with the signal at `j293-convolver`, until PipeWire was
   restarted; the Komplete Audio 2 does not come back after suspend
   until re-plugged; quickshell 0.3.2 crashes when a watched node goes
   away. Not reported upstream yet.
7. **WirePlumber's default-node history** may pick a Junction for a moment
   at login (owner decision 2026-11-29, unchanged).

## Owner decisions (2026-12-04)

- **Go**: tag `v0.1.0-beta` on main.
- **Known issue 1 first**: the CLI gaps are fixed in a small batch before
  the tag. Three turned out to be fixed already (2026-12-01); the batch is
  `junc status NAME` reporting a broken config file.

## After go

The developer tags main as `v0.1.0-beta` (annotated, by the owner's
identity, no AI mention) once the CLI batch is on main, and pushes the
tag; v1 starts with V1.
