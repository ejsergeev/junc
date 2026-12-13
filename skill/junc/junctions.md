# Junctions in the config

`junc config path` prints where the file is (normally
`~/.config/junc/junctions.toml`). Comments and layout are kept when JUNC
edits it. The full JSON Schema: `junc schema`.

```toml
schema = 1
jack_ports = false           # optional: JACK apps (REAPER) stop listing Junctions as card inputs (default true)

[[junction]]
id = "zoom-mic"              # stable id: lowercase letters, digits, "-"
name = "Zoom Mic"            # what apps show; any text
kind = "junction"            # or "cable"
enabled = true               # off keeps the config, routes nothing
volume = 100                 # percent, 0–150
default = "none"             # "input" or "output" makes it the system default
rate = "follow"              # or a fixed rate, 44100–192000
bus = { channels = 2 }       # 1–64
mic_for = [{ binary = "chromium" }]  # apps that record from this Junction, whatever mic they picked

[[junction.input]]
id = "spotify"
match = { binary = "spotify" }
name = "Spotify"             # optional: what JUNC shows, also while the source is away
enabled = true               # off silences it; the app plays on untouched
volume = 70
exclusive = false            # true: the app is no longer heard on the speakers (apps only)
links = [[1, 1], [2, 2]]     # [input channel, Bus channel]; omit for the default

[[junction.listen]]
id = "hp"
target = "default"           # or an output node name
volume = 100
links = [[1, 1], [2, 2]]     # [Bus channel, output channel]; omit for the default
```

Every key but `id`, the Junction's `name` and `match` can be left out;
the defaults are shown. Without an Input `name`, JUNC shows what the
source calls itself.

## Inputs: `match`

Exactly one kind per Input:

| Kind | Keys | Example |
| --- | --- | --- |
| App | `binary`, `app` (application name), `role`, `node` | `{ binary = "spotify" }` |
| Hardware input | `device` (node name) | `{ device = "alsa_input.usb-…" }` |
| What an output plays | `monitor` (output node name) | `{ monitor = "alsa_output.pci-…" }` |
| Another Junction | `junction` (its id) | `{ junction = "zoom-mic" }` |

An app that is not running yet is fine: the Input waits and is routed when
the app starts, every time it starts.

## An app's microphone: `mic_for`

Some apps ignore the microphone the user picks inside them: Zoom or Meet in
a browser keeps recording from the browser's own choice. `mic_for` makes
the Junction the microphone of those apps anyway: JUNC points every
recording stream of the app at the Junction while the Junction is on.

```sh
junc mic-for add zoom-mic chromium
junc mic-for remove zoom-mic chromium
```

`APP` is the app's `binary` from `junc describe --json` (a browser's
recording stream carries the browser's binary, e.g. `chromium`, `chrome`,
`firefox`). Each app can be on one Junction only; `add` moves it from the
Junction that had it. Apps only, not on a Cable (`E_CONFIG_MIC_FOR`). In
`junc status NAME --json`, `mic_for` lists each app with `status`:
`active` while it records, `waiting` while it does not. Turning the
Junction off or removing the app gives the app its own choice back. A
browser sharing a tab's sound keeps that stream as it is.

Ask the user before adding an app: it changes what the app records.

A JACK app (a DAW such as REAPER or Ardour on pipewire-jack) lists only
sound cards, so JUNC shows every Junction to JACK apps as a card's input,
`JUNC <name>`, after the real cards (top-level `jack_ports`, on by
default; `junc config jack-ports off` stops it). The user picks it on a
track, as on a Mac; a DAW started before the Junction is restarted.
Needs pipewire-pulse. To pin a Junction to given inputs instead (the
window does not offer this): a JACK app is not moved
by WirePlumber and has no `binary`: name it as it shows (`REAPER`), and
JUNC links the Junction into its input ports itself. `inputs` picks which
(numbers from 1; Bus channels 1, 2… go to them in order); without it, its
first inputs, which the DAW usually links to the sound card itself:

```sh
junc mic-for add grabber REAPER --inputs 5,6
```

```toml
schema = 1
[[junction]]
id = "grabber"
name = "Grabber"
mic_for = [{ app = "REAPER", inputs = [5, 6] }]
```

`junc describe --json` lists a JACK app's `inputs` with `used: true` on
those something else links into. A Cable delivers to a JACK app the same
way (`cable.to = { app = "REAPER", inputs = [5, 6] }`, or
`junc create cable FROM REAPER --inputs 5,6`). `inputs` anywhere else is
an error.

## Feedback: an app that hears itself

An app that plays into a Junction (it is an Input) and also records from
it hears itself: a browser playing music into "Zoom Mic" while the call in
the same browser records from "Zoom Mic" sends the call back into itself.
JUNC warns and does not refuse. In `junc status NAME --json` and
`junc describe --json`, each Junction has `recorded_by` (the apps
recording from it now: `app`, `binary`, `node`) and such an Input has
`feedback: true`. If you see it, tell the user and offer to turn that
Input off (`junc input disable NAME INPUT`) or to give the call its own
Junction. Never set up a Junction whose `mic_for` app is also one of its
Inputs without saying so.

## Links

Without `links`, JUNC maps channels by default: a mono source feeds Ch 1
and Ch 2; otherwise channel k feeds channel k as far as both go.
`junc status NAME --json` shows the links in use (`links`) and whether
they are custom (`custom_links`). Direct commands:

```sh
junc link zoom-mic mic:1 2
junc unlink zoom-mic mic:1 2
junc link zoom-mic 1 hp:2
junc bus add zoom-mic --count 1
junc bus remove zoom-mic 4
```

`mic:1` is channel 1 of the Input `mic`; a bare number is a Bus channel;
`hp:2` is channel 2 of the Listen output `hp`.

## Reading a plan

`junc apply FILE --dry-run --json` → `data.plan`:

- `summary`: one sentence per change; show these to the user.
- `actions`: what the next step does to the audio graph (nodes and links,
  by name). Usually you do not need them.
- `complete`: `false` when new Junctions are created first and linked a
  moment later; the summary already describes the whole change.
- `deferred`: renames that wait until no app uses the Junction (apps keep
  the old name until then).
- `junctions`: each Junction as it would be, with per-Input `status`,
  `matched` nodes and the `links` in use (`suppressed` lists links the user
  chose to keep removed).

## Cables

`kind = "cable"` with exactly one app Input and the app to deliver to:

```toml
schema = 1

[[junction]]
id = "browser-to-discord"
name = "Browser to Discord"
kind = "cable"

[[junction.input]]
id = "firefox"
match = { binary = "firefox" }

[junction.cable]
to = { binary = "Discord" }
```

JUNC points the target app's recording at the Cable, so the app hears the
Cable instead of its mic. If the user moves that app elsewhere afterwards,
JUNC leaves it there.
