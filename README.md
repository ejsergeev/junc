<div align="center">

# JUNC

**Declarative audio routing for PipeWire.**
Virtual microphones, app-to-app audio and multichannel mixes that survive
reboots, re-plugs and app restarts, without adding a single sample of latency.

[![CI](https://github.com/ejsergeev/junc/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/ejsergeev/junc/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/tag/ejsergeev/junc?include_prereleases&label=release)](https://github.com/ejsergeev/junc/tags)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)
![Platforms](https://img.shields.io/badge/platform-Linux%20x86__64%20%7C%20aarch64-lightgrey)

[Quick start](#quick-start) · [Concepts](#concepts) · [Desktop app](#desktop-app) ·
[Configuration](#configuration) · [CLI](#cli) · [AI agents](#ai-agents) ·
[Roadmap](#status-and-roadmap) · [Contributing](#contributing)

<img src="docs/screenshots/main.png" alt="The JUNC desktop app: a Junction called Virtual Mic for Zoom with Spotify, Soundux and a USB microphone as Inputs, a four-channel Bus, and two Listen outputs, with a Cable from Firefox to OBS in the sidebar" width="860">

<sub>The desktop app, in beta testing. The daemon and CLI have been available since the alpha.</sub>

</div>

---

## Why JUNC

Linux audio can already do almost anything. Keeping it that way is the hard
part. `pw-loopback` scripts, null sinks in config fragments and patchbay
links work until an app restarts, a USB interface is re-plugged or
PipeWire restarts. Then the routing is gone or wrong.

JUNC turns routing into a small **declarative config**. You say *"a mic
called Zoom Mic, made of my USB mic and Spotify at 70 %"*, and the `juncd`
daemon keeps the PipeWire graph matching that, all the time.

- **Zero added latency, bit-exact at unity.** JUNC never touches samples.
  It only creates native PipeWire nodes and links, and PipeWire's real-time
  thread does the rest. There is no extra audio thread and no extra buffering.
- **Self-healing.** Apps and devices are matched by identity (binary, node
  name, role), not by object id. When they come back, JUNC re-links them
  within milliseconds.
- **Survives restarts.** Every object JUNC owns lingers in PipeWire, so
  restarting or upgrading the daemon does not drop audio. At login, ten
  Junctions are routed in well under a second.
- **Plays well with others.** JUNC only changes objects it tagged itself.
  If you remove one of its links with another tool, JUNC reports it and does
  not fight you.
- **Every API sees it.** Junctions show up as ordinary devices to
  PulseAudio, JACK and native PipeWire apps.
- **Idle means asleep.** 0 wakeups/s when nothing changes, about 6 MB of
  memory with ten Junctions, and a 3 MB binary.
- **Built for scripts and agents.** Every command has `--json`, stable error
  codes and documented exit codes. You can validate a config and dry-run it
  before applying, and an agent skill ships in the repo.

## Concepts

```
   Inputs                     Bus                    Listen
 ┌──────────────┐        ┌──────────┐        ┌───────────────────┐
 │ USB mic      │──1,2──▶│ Ch 1–2   │──1,2──▶│ Headphones        │
 │ Spotify  70% │──1,2──▶│          │        └───────────────────┘
 │ Soundux      │──1,2──▶│ Ch 3–4   │
 └──────────────┘        └──────────┘
                    Junction "Zoom Mic"
          (apps record from it like any microphone)
```

| Term | What it is |
| --- | --- |
| **Junction** | A virtual device. Apps record from it like a microphone and can play into it like a speaker. |
| **Input** | What feeds a Junction: an app (by binary), a hardware input, what an output is playing (monitor), or another Junction. |
| **Bus** | The Junction's channels: 2 by default, up to 64. |
| **Link** | One Input channel to one Bus channel. If you set no links, JUNC uses a sensible default mapping, and a mono source feeds both sides. |
| **Listen** | An output where you hear the Junction. `default` follows the system output. |
| **Cable** | One app straight into another app, for example Spotify into OBS. |

## Desktop app

`junc-gui` shows each Junction as Inputs, Bus and Listen, with the links
drawn between their channels. You can link channels by dragging or with the
keyboard, change volumes and watch live level meters. It also covers
Cables, templates, presets, import of existing setups and a system check.
The window, the config file and the CLI are equal ways in: change one, and
the others follow at once.

<table>
<tr>
<td><img src="docs/screenshots/light.png" alt="The same Junction in a light theme" width="420"></td>
<td><img src="docs/screenshots/palette.png" alt="The command palette over the Junction, listing commands with their shortcuts" width="420"></td>
</tr>
<tr>
<td><sub>The built-in light theme. On Omarchy the app takes the current theme's colours, live.</sub></td>
<td><sub>Ctrl+K opens the command palette; <kbd>?</kbd> lists every shortcut.</sub></td>
</tr>
</table>

- **Keyboard first.** Every action has a shortcut, and every control has an
  accessible name; the app has been walked through with the Orca screen
  reader.
- **Lives in the tray.** Closing the window keeps JUNC in the tray, and the
  tray menu turns Junctions on and off and brings the window back, from
  whichever workspace it is on. Routing never depends on the app: `juncd`
  keeps it running.
- **At home on Omarchy.** It follows the Omarchy theme and language live.
  `junc omarchy install` adds a Junc row under Setup in the Omarchy menu
  and gives Omarchy JUNC's icon for its icon sets, so the launcher shows it
  in the set's style and the theme's colours.
- **46 languages.** English plus 45 machine-drafted translations, picked by
  their own names in Settings or following Omarchy's language.
- **Light on the system.** First frame in 0.1–0.2 s, about 78 MB of memory,
  under 1 % of a core with meters running, and no CPU at all while hidden.

## Quick start

> [!NOTE]
> JUNC is in **beta** ([`v0.1.0-beta`](https://github.com/ejsergeev/junc/tree/v0.1.0-beta)).
> Packages come from the signed `junc-testing` repository, which follows
> every change; the stable `junc` repository starts with 1.0.

### Requirements

- Linux with **PipeWire** (1.0 or newer) and **WirePlumber** in a systemd
  user session. Tested with PipeWire 1.6 and WirePlumber 0.5 on Arch Linux
  and Arch Linux ARM (CI on every change), and on Asahi Linux on Apple
  Silicon. Which hardware has been checked: [`docs/compatibility.md`](docs/compatibility.md).

### Install from the signed repository

Arch Linux and Arch Linux ARM, x86_64 and aarch64. Trust JUNC's signing key
once (fingerprint `B130 F900 1007 A789 6B80  6280 A114 4334 DB94 F1F1`),
add the repository and install:

```sh
curl -fsSL https://ejsergeev.github.io/junc-pkgs/junc.asc -o /tmp/junc.asc
sudo pacman-key --add /tmp/junc.asc
sudo pacman-key --lsign-key B130F9001007A7896B806280A1144334DB94F1F1
printf '\n[junc-testing]\nServer = https://ejsergeev.github.io/junc-pkgs/$repo/$arch\n' \
  | sudo tee -a /etc/pacman.conf
sudo pacman -Syu junc-keyring junc-gui    # or just `junc` without a desktop

junc service enable   # start juncd now and at every login
junc doctor           # check PipeWire, WirePlumber, pipewire-pulse, JACK and juncd
```

`junc-keyring` keeps the key current from then on. On Omarchy, which runs
system upgrades through `omarchy update`, run that instead of `pacman -Syu`,
then `sudo pacman -S junc-keyring junc-gui`.

The packages bring `man junc`, `man juncd` and the
[user manual](docs/manual.md) (`/usr/share/doc/junc/manual.md`).

### Build from source

Needs **Rust 1.99+**, `clang` and `pkgconf`.

```sh
# Arch Linux / Arch Linux ARM
sudo pacman -S --needed base-devel rust clang pkgconf pipewire wireplumber \
  wayland libxkbcommon fontconfig   # the last three for the desktop app

git clone https://github.com/ejsergeev/junc.git
cd junc
cargo build --release --locked

sudo install -Dm755 target/release/juncd target/release/junc -t /usr/local/bin

# the desktop app, its launcher entry and icon
sudo install -Dm755 target/release/junc-gui -t /usr/local/bin
sudo install -Dm644 packaging/desktop/junc.desktop -t /usr/local/share/applications
sudo install -Dm644 packaging/icons/junc.svg -t /usr/local/share/icons/hicolor/scalable/apps

# systemd user unit and D-Bus activation, pointed at /usr/local/bin
mkdir -p ~/.config/systemd/user ~/.local/share/dbus-1/services
sed 's|/usr/bin/|/usr/local/bin/|' packaging/systemd/juncd.service \
  > ~/.config/systemd/user/juncd.service
sed 's|/usr/bin/|/usr/local/bin/|' packaging/dbus/io.github.ejsergeev.Junc1.service \
  > ~/.local/share/dbus-1/services/io.github.ejsergeev.Junc1.service
systemctl --user daemon-reload

junc service enable   # start juncd now and at every login
junc doctor           # check PipeWire, WirePlumber, pipewire-pulse, JACK and juncd
```

Updating: with the packages, a normal system upgrade; from source, install
the new binaries the same way. A running `juncd` notices
its executable was replaced (it waits for pacman to finish) and restarts
itself in place; audio keeps playing because its devices and links live on
in PipeWire.

Removing: `junc teardown --yes` stops and disables `juncd`, removes every
JUNC device and link, gives the default input and output back, unlinks
the agent skill and takes JUNC out of the Omarchy menu and icon sets. Your config stays in `~/.config/junc`. The package does
this for every logged-in user before it is removed.

### Your first virtual microphone

```sh
junc describe                                # apps and devices you can use, with exact names
junc create junction "Zoom Mic"
junc input add "Zoom Mic" --device alsa_input.usb-Blue_Yeti-00.analog-stereo
junc input add "Zoom Mic" --app spotify
junc volume "Zoom Mic" spotify 70            # Spotify a bit quieter in the mix
junc listen add "Zoom Mic" default           # optional: hear the mix yourself
junc status "Zoom Mic"
```

Now pick **Zoom Mic** as the microphone in Zoom, Discord, OBS or any other
app. To make every app use it, run `junc default "Zoom Mic" --as input`.

## Configuration

Everything lives in one TOML file, `~/.config/junc/junctions.toml`. The CLI
edits it for you and keeps your comments and ordering. You can also edit it
by hand: the daemon picks up every save, checks it, and falls back to the
last good version if it is invalid.

```toml
schema = 1

[[junction]]
id = "zoom-mic"
name = "Zoom Mic"
default = "input"                  # every app uses it as the microphone

[[junction.input]]
id = "mic"
match = { device = "alsa_input.usb-Blue_Yeti-00.analog-stereo" }
links = [[1, 1], [1, 2]]           # mono mic to both sides

[[junction.input]]
id = "spotify"
match = { binary = "spotify" }
volume = 70                        # percent, cubic like PulseAudio

[[junction.listen]]
id = "headphones"
target = "default"

[[junction]]
id = "spotify-to-obs"
name = "Spotify → OBS"
kind = "cable"
[[junction.input]]
id = "spotify"
match = { binary = "spotify" }
[junction.cable]
to = { binary = "obs" }
```

Safe workflow for larger changes:

```sh
junc config validate my.toml          # errors with file, line, column and "did you mean"
junc apply my.toml --dry-run          # what would change, in plain words
junc apply my.toml                    # do it
```

- **Full format:** [`skill/junc/junctions.md`](skill/junc/junctions.md)
- **Ready-made setups:** [`skill/junc/recipes.md`](skill/junc/recipes.md), with
  a call mic, a stream mix, app to app, separate recording tracks and nested
  Junctions
- **JSON Schema:** [`schema/junc-config-v1.json`](schema/junc-config-v1.json),
  also available from `junc schema`

## CLI

| Task | Command |
| --- | --- |
| See everything | `junc list` · `junc status [NAME]` · `junc describe` |
| Create, copy, remove | `junc create junction NAME` · `junc create cable FROM_APP TO_APP` · `junc duplicate` · `junc rename` · `junc delete NAME --yes` |
| Turn on and off | `junc enable` · `junc disable` · `junc toggle` · `junc switch NAME --as input` |
| Default device | `junc default NAME --as input\|output` · `junc default NAME --clear` |
| An app's microphone | `junc mic-for add NAME APP` · `junc mic-for remove NAME APP` (for apps that ignore the default, such as Zoom in a browser) |
| Inputs | `junc input add NAME --app BIN \| --device NODE \| --monitor SINK \| --junction J` · `remove` · `enable` · `disable` · `exclusive` |
| Channels and links | `junc bus add NAME [--mono] [--count N]` · `junc link NAME mic:1 2` · `junc unlink …` · `junc relink …` |
| Hearing a mix | `junc listen add NAME default\|OUTPUT` · `junc listen remove NAME ID` |
| Volume | `junc volume NAME [INPUT \| --listen ID] PERCENT` |
| Config | `junc config path\|validate\|edit` · `junc apply FILE [--dry-run] [--expect-revision N]` · `junc schema` |
| Templates and presets | `junc template list\|show` · `junc preset export\|import` |
| Service and health | `junc service enable\|disable\|status` · `junc doctor [--bug-report]` |
| Live events | `junc watch --json` (captured apps, Junctions on/off, notices) |
| Existing setups | `junc import scan` · `junc import ID… [--as junction\|cable]` |
| Desktop and agents | `junc omarchy install\|uninstall\|status` · `junc skill link\|unlink\|status` |
| Remove JUNC | `junc teardown --yes` |

Junctions can be named by id or by name, in any case, and a typo gets a
"did you mean". Add `--json` to any command for one machine-readable
document:

```json
{ "junc": 1, "ok": true, "revision": 42, "data": { "…": "…" } }
```

Exit codes: `0` ok · `1` error · `2` usage · `3` invalid config ·
`4` not found · `5` conflict · `6` daemon unavailable · `7` PipeWire
unavailable · `8` needs confirmation.

The daemon also has a D-Bus API, `io.github.ejsergeev.Junc1`, documented in
[`docs/dbus.md`](docs/dbus.md).

## AI agents

JUNC ships an [agent skill](skill/junc/SKILL.md) that teaches coding agents to
set up routing from a plain request, such as *"make a mic for Zoom with my
USB mic and Spotify"*. The agent inspects the system with `junc describe`,
writes the config into a copy, validates it, shows you the dry-run plan and
applies it only after you agree.

```sh
JUNC_SKILL_DIR="$PWD/skill/junc" junc skill link   # link the skill into your agents' skills folders
junc skill status
```

## How it works

```
 junc (CLI) ─┐
 GUI, bar  ──┼── D-Bus ──▶ juncd ──▶ PipeWire graph
 agents    ──┘               ▲        (tagged, lingering nodes and links)
                             │
             ~/.config/junc/junctions.toml (desired state, inotify)
```

`juncd` is a single event-driven process. It reads the desired state, watches
the live PipeWire graph and computes a plan, using a pure, deterministic
planner that is shared with `--dry-run`. It then creates or removes only the
difference. Volumes use server-side gain nodes, and defaults go through
WirePlumber metadata. The core is platform-agnostic: PipeWire is one
implementation of a `Backend` trait.

The design is described in [`docs/architecture.md`](docs/architecture.md).

| Crate | Role |
| --- | --- |
| [`junc-core`](crates/junc-core) | Model, config, identity matcher, planner. No I/O dependencies. |
| [`junc-pw`](crates/junc-pw) | PipeWire backend |
| [`junc-ipc`](crates/junc-ipc) | D-Bus contract, shared by the daemon and its clients |
| [`juncd`](crates/juncd) | The daemon |
| [`junc-cli`](crates/junc-cli) | The `junc` command |
| [`junc-l10n`](crates/junc-l10n) | Localization |
| [`junc-gui`](crates/junc-gui) | Desktop app and tray (Slint), in beta testing |

## Performance

Measured for the alpha in CI on x86_64 and aarch64, and on an M1 MacBook
running Asahi Linux. The details are in [`docs/alpha-review.md`](docs/alpha-review.md).

| Metric | Target | Result |
| --- | --- | --- |
| Added latency | 0 | 0 frames, bit-exact at unity |
| Idle wakeups | 0/s | 0/s |
| Daemon memory, 10 Junctions | < 10 MB | 5.5–5.9 MB PSS |
| Restore at login, 10 Junctions | < 1 s | 114–300 ms |
| Re-link after an app or device returns | < 100 ms | p95 6–9 ms in CI, 81–101 ms on a busy desktop |
| Daemon binary | < 5 MB | 2.9–3.1 MB |

A performance gate runs on every pull request. For v1, a 24 h soak on the
M1 kept the daemon's memory flat at 4.5 MB with no audio errors outside
an hour when the laptop ran out of memory, and JUNC's real-time cost grows
linearly: about 5 µs per channel or Input per 21 ms cycle, 1.5 % of the
cycle for 64 channels ([details](docs/architecture.md#114-performance-gates-prd-targets)).

## Status and roadmap

| Stage | Scope | State |
| --- | --- | --- |
| **Alpha** | `juncd`, CLI, agent skill, systemd and D-Bus integration | ✅ `v0.1.0-alpha` |
| **Beta** | Volumes, Exclusive, Pro Audio, Bluetooth warnings, import of existing setups, presets and templates, desktop app and tray, signed pacman repository | ✅ `v0.1.0-beta` |
| **v1** | App microphones ✅, feedback warning ✅, user manual and man pages ✅, 24 h soak ✅, scaling measured ✅, screen reader pass ✅, stable channel | 🚧 in progress |

Known limitations right now:
- The translations are machine-drafted. Corrections are welcome.
- Right-to-left languages are not supported yet: Arabic shows English.
- No default sample rate setting: a Junction follows PipeWire's rate
  unless its config sets `rate`.
- A short click when another sound ends is a PipeWire bug
  ([pipewire#5590](https://gitlab.freedesktop.org/pipewire/pipewire/-/work_items/5590)),
  with or without JUNC; the [manual](docs/manual.md) has the workaround.
- Apple Silicon (Asahi Linux): the built-in speakers can go silent after
  sleep, with or without JUNC. The kernel locks them when the speaker
  protection daemon misses its deadline on resume. The
  [manual](docs/manual.md) has the fix.
- Apple Silicon (Asahi Linux): the built-in speakers can stop when JUNC
  adds an app that plays on them to a Junction running at another sample
  rate (a 44.1 kHz video while the microphone runs at 48 kHz). PipeWire
  must switch the playing speakers to the Junction's rate, and the Asahi
  speaker driver fails. Under investigation; the
  [manual](docs/manual.md) has the fix and a likely way to avoid it.
- A DAW under JACK numbers a Junction's input after the sound cards'
  (`JUNC <name>`), so the numbers move when a card or Junction comes or
  goes; pick the input again on the track.

The full plan, including known issues, is in [`docs/plan.md`](docs/plan.md).

## Troubleshooting

The [user manual](docs/manual.md) walks through the app, common setups and
the warnings it shows. Start with `junc doctor`. It checks PipeWire, WirePlumber, pipewire-pulse,
JACK, the clock and `juncd`, and prints a fix for anything wrong. More help is
in [`skill/junc/troubleshooting.md`](skill/junc/troubleshooting.md). Notes on
Bluetooth and Apple Silicon are in [`skill/junc/devices.md`](skill/junc/devices.md).

When you report a bug, paste **Copy bug report…** from Settings, or the
output of `junc doctor --bug-report`, into the issue form.

## Contributing

Contributions are welcome. Read [`CONTRIBUTING.md`](CONTRIBUTING.md) for the
commit and branch conventions. Contributions are accepted under the
[DCO](CONTRIBUTING.md#developer-certificate-of-origin), with no CLA.

```sh
scripts/ci/check.sh          # fmt, clippy, tests, dependency rules, cargo-deny, release build
scripts/ci/live-pipewire.sh  # integration tests against a headless PipeWire
```

## License

JUNC is free software, licensed under the
[GNU General Public License v3.0 or later](LICENSE).
