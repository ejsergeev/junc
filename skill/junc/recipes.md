# Recipes

The common setups also exist as templates (presets.md), which are quicker
when they fit. The recipes show the config to write by hand, to adjust a
setup, or to combine several.

Each recipe is a whole config to merge into the copy you are editing (keep
the user's existing Junctions), then validate, dry-run and apply as in
SKILL.md. Replace the `device` and `binary` values with the ones
`junc describe --json` lists under `candidates`. An app shows up there
only while it plays; if it is not running, ask the user to start it once,
or use its usual binary name and check after applying that its Input
turns `active` when the app plays (Flatpak and Snap builds can use other
names).

## A mic for calls: hardware mic plus an app

"Make a Zoom mic with my USB mic and Spotify, Spotify a bit quieter."

```toml
schema = 1

[[junction]]
id = "zoom-mic"
name = "Zoom Mic"

[[junction.input]]
id = "mic"
match = { device = "alsa_input.usb-Blue_Yeti-00.analog-stereo" }

[[junction.input]]
id = "spotify"
match = { binary = "spotify" }
volume = 70
```

`volume` is a percentage of full level (100 = unchanged); 70 is a
moderate cut (the scale is cubic, like PulseAudio's: 70 % is about −9 dB).
In the call app, pick "Zoom Mic" as the microphone. To have every app use
it, ask the user first, then add `default = "input"` to the Junction.

If the call runs in a browser (Zoom, Meet, Teams on the web), the picker
inside the page is often ignored. Make the Junction the browser's
microphone instead (ask first; use the browser's `binary`):

```toml
schema = 1

[[junction]]
id = "zoom-mic"
name = "Zoom Mic"
mic_for = [{ binary = "chromium" }]

[[junction.input]]
id = "mic"
match = { device = "alsa_input.usb-Blue_Yeti-00.analog-stereo" }

[[junction.input]]
id = "spotify"
match = { binary = "spotify" }
volume = 70
```

Do not add the same browser as an Input of this Junction: the call would
hear itself (junctions.md, "Feedback"). Music from a browser tab belongs
in another browser, or in its own Junction.

## A stream mix you also hear

"Mix my mic, the game and Spotify for OBS, and let me hear it." OBS records
from "Stream Mix"; the Listen output plays the same mix on the user's
output (`default` follows the system output).

```toml
schema = 1

[[junction]]
id = "stream"
name = "Stream Mix"

[[junction.input]]
id = "mic"
match = { device = "alsa_input.usb-Blue_Yeti-00.analog-stereo" }

[[junction.input]]
id = "game"
match = { binary = "steam" }

[[junction.input]]
id = "music"
match = { binary = "spotify" }
volume = 60

[[junction.listen]]
id = "headphones"
target = "default"
```

The Listen output plays the whole mix, the mic too. If the user does not
want to hear their own voice, put the game and the music in a Junction of
their own with the Listen output, and nest that Junction into "Stream Mix"
next to the mic (see "A Junction inside another" below). In OBS, add an "Audio Input Capture" with "Stream Mix".

## One app straight into another (Cable)

"Send Firefox into OBS." OBS's own input picker then shows the Cable, and
the OBS source pointed at it hears only Firefox, not the mic.

```toml
schema = 1

[[junction]]
id = "firefox-to-obs"
name = "Firefox to OBS"
kind = "cable"

[[junction.input]]
id = "firefox"
match = { binary = "firefox" }

[junction.cable]
to = { binary = "obs" }
```

Or in one command: `junc create cable firefox obs --name "Firefox to OBS"`. Firefox must be playing for
the Cable to carry anything; the Input stays `waiting` until then.

## Separate tracks for recording

A four-channel Junction: the mic on Ch 1–2, the game on Ch 3–4.

```toml
schema = 1

[[junction]]
id = "tracks"
name = "Tracks"
bus = { channels = 4 }

[[junction.input]]
id = "mic"
match = { device = "alsa_input.usb-Blue_Yeti-00.analog-stereo" }
links = [[1, 1], [1, 2]]

[[junction.input]]
id = "game"
match = { binary = "steam" }
links = [[1, 3], [2, 4]]
```

## A Junction inside another

Nesting reuses a mix: here the "Zoom Mic" from the first recipe also feeds
the stream. JUNC refuses loops (`E_CONFIG_CYCLE`).

```toml
schema = 1

[[junction]]
id = "zoom-mic"
name = "Zoom Mic"

[[junction.input]]
id = "mic"
match = { device = "alsa_input.usb-Blue_Yeti-00.analog-stereo" }

[[junction]]
id = "stream"
name = "Stream Mix"

[[junction.input]]
id = "voice"
match = { junction = "zoom-mic" }

[[junction.input]]
id = "desktop"
match = { monitor = "alsa_output.pci-0000_00_1f.3.analog-stereo" }
```

## Move an existing setup into JUNC

Users often already have null sinks (`pactl load-module module-null-sink`,
or a PipeWire config fragment) or `pw-loopback` scripts. List them:

```sh
junc import scan --json
```

Each item has an `id`, where it came from (`origin`), what feeds it
(`inputs`), where it plays (`listens`), which apps record from it
(`recorded_by`) and `suggested`: `cable` when it is one app into another,
otherwise `junction`. Show the user the list and ask which to import, then:

```sh
junc import discord_mix mylb
junc import cab_sink --as cable
```

JUNC does not remove the old setup: both run side by side until the user
unloads the module or stops the script. Say so, and that apps recording
from the old sink must be switched to the new Junction.

## Quick changes without a config edit

These apply at once; say what will happen first.

```sh
junc create junction "Podcast"
junc input add podcast --device alsa_input.usb-Blue_Yeti-00.analog-stereo --id mic
junc input add podcast --app firefox --exclusive
junc volume podcast firefox 60
junc listen add podcast default
junc disable podcast
junc enable podcast
junc status podcast
```
