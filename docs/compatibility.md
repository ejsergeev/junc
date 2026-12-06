# Compatibility

What JUNC has been checked on, and what is known not to work. The
measurements behind it are in [hardware-matrix.md](hardware-matrix.md);
the beta's results are in [beta-review.md](beta-review.md).

If your system or device is not here, JUNC most likely works anyway: it
uses only PipeWire's own nodes and links, so anything PipeWire handles,
JUNC can route. Tell us either way: open an issue with
`junc doctor --bug-report`.

## Requirements

| What | Needed | Checked with |
| --- | --- | --- |
| PipeWire | 1.0 or newer | 1.6.9 (owner laptop), 1.6.11 (CI), 1.0.5 (prototype only) |
| WirePlumber | 0.5 (0.4 for the daemon prototype only) | 0.5.18, 0.5.19 |
| Session | systemd user session with a D-Bus session bus | Arch Linux, Arch Linux ARM |
| pipewire-pulse | for apps that use PulseAudio (most) | yes |
| pipewire-jack | for JACK apps; `jack2` bypasses PipeWire and JUNC | yes |
| Desktop app | Wayland, or X11 with `libx11` | Hyprland (Omarchy); X11 only in the package smoke test (Xvfb) |

## Systems

| System | Architecture | How it was checked |
| --- | --- | --- |
| Arch Linux ARM on a MacBook Pro 13" M1 (Asahi audio), Omarchy, Hyprland | aarch64 | daily use by the owner: the alpha run, Pro Audio, the beta walkthrough (52 steps), V12 and V13 |
| Arch Linux (container, headless PipeWire) | x86_64 | CI on every change: tests, live PipeWire tests, performance gate, package install |
| Arch Linux ARM (container, headless PipeWire) | aarch64 | the same as x86_64 |

Packages are built for Arch Linux and Arch Linux ARM. Other distributions
can build from source (see the README); nothing in JUNC is Arch-specific
except the packaging, but they are not tested.

Not checked yet: x86_64 laptops and desktops with real sound cards, other
desktops (GNOME, KDE Plasma, Sway), and the tray outside Omarchy's bar.

## Audio APIs

A Junction is an ordinary device to every API. Checked by a test on every
change (`every_audio_api_sees_a_junction`):

| API | Apps see a Junction as | Notes |
| --- | --- | --- |
| PulseAudio (through pipewire-pulse) | a source and a sink | `pactl`, browsers, Zoom, most desktop apps |
| JACK (through pipewire-jack) | capture and playback ports | needs pipewire-jack instead of jack2 |
| PipeWire native | an `Audio/Source` and `Audio/Sink` node | `pw-cat` |
| ALSA apps | the `pipewire` ALSA device | routed like any other app |

## Hardware

| Device | Kind | Result |
| --- | --- | --- |
| MacBook Pro M1 built-in speakers | Asahi DSP (`j293-convolver`) | ✅ as a Listen target through the DSP (`default`). The raw speaker nodes are hidden, so JUNC cannot bypass the speaker protection. |
| MacBook Pro M1 built-in mics | Asahi DSP (`j293-mic`) | ✅ as an Input |
| Native Instruments Komplete Audio 2 | USB audio interface | ✅ input and output, re-plugged 10 times. It has two channels in every profile, so Pro Audio adds nothing. Does not come back after suspend until re-plugged (a kernel/USB issue, not JUNC). |
| `snd-aloop` (Loopback) | virtual kernel card | ✅ Pro Audio switch, 32 channels, bit-exact through a Junction |
| Apple AirPods | Bluetooth (A2DP/AAC, HFP/mSBC) | ✅ playback; the mic works in the call profile, and JUNC warns that using it switches the headset to call quality |
| Google Pixel Buds 2a | Bluetooth (A2DP/AAC, HFP/LC3-SWB) | ✅ as AirPods |

**Pro Audio.** JUNC switches a card to the Pro Audio profile only when you
ask for it, and never switches built-in audio set up by UCM (Apple
Silicon included): it would bypass the speaker setup. A real interface
with more channels in Pro Audio than in its stereo profile has not been
checked on hardware yet; the logic is tested on recorded graphs and the
Loopback card.

**Bluetooth.** JUNC never changes a headset's profile itself. A headset's
mic exists only in the call profile; recording from it in high-quality
playback makes the system switch, which lowers playback quality while the
Junction uses it.

## Apps

Checked by hand on the owner's laptop:

| App | What was checked |
| --- | --- |
| Zoom (web, in Chromium and Google Chrome) | a Junction as its microphone; Zoom in a browser ignores the mic picked in it, so use **Microphone for apps** (`mic_for`) |
| Chromium, Google Chrome | as an Input; the feedback warning when the same browser records from the Junction |
| cliamp, `pw-cat` | as Inputs (found by the name they show) |
| Omarchy | theme and language follow, menu row, `omarchy update` keeps audio playing |

## Known issues below JUNC

Seen on the owner's laptop, not caused by JUNC:

- Once, the MacBook speakers stayed silent with sound reaching
  `j293-convolver`, until PipeWire was restarted.
- The Komplete Audio 2 does not come back after suspend until re-plugged.
- At login, WirePlumber's default-device history may pick a Junction as
  the default for a moment (about 1.5 s) before the configured device
  appears.
- Zoom in a browser records from the browser's own choice, not the
  microphone picked in Zoom; use Microphone for apps.
- PipeWire skips one buffer (about 20 ms) of everything playing when the
  graph's buffer size drops from 2048 to 1024, which happens when an app
  that asked for a larger buffer stops (a notification, `pw-cat`).
  [pipewire#5590](https://gitlab.freedesktop.org/pipewire/pipewire/-/work_items/5590);
  workaround `default.clock.max-quantum = 1024` (user manual, "When
  something is wrong"). JUNC's tests found it too (docs/coverage.md).
