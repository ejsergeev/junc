# Troubleshooting

Start with:

```sh
junc doctor --json
```

Each check has `status` (`ok`, `warn`, `missing`, `down`), a `detail`, and
for problems a `fix`: show it to the user and run it only if they agree
(`sudo` commands always need the user).

| Check | Problem | Fix |
| --- | --- | --- |
| `pipewire` | not running or older than 1.0 | `systemctl --user start pipewire`, or update |
| `wireplumber` | not running | `systemctl --user start wireplumber` |
| `pipewire-pulse` | missing | apps using PulseAudio cannot be routed: `sudo pacman -S pipewire-pulse` |
| `jack` | jack2 installed | JACK apps bypass PipeWire: replace jack2 with `sudo pacman -S pipewire-jack` (pacman offers to remove jack2) |
| `clock` | shows rate and quantum | latency ≈ quantum / rate |
| `rates` | a hardware device cannot run at the graph's rate | its audio is resampled; the `fix` adds its rate to `clock.allowed-rates` (lasts until PipeWire restarts) |
| `asahi` | only on Apple Silicon Macs: no DSP in front of the speakers, or speakersafetyd not running | speakers sound thin or stay quiet: `sudo pacman -S --needed asahi-audio`, `sudo systemctl enable --now speakersafetyd` |
| `juncd` | down | `systemctl --user start juncd`; config errors are shown here too |

## Common situations

- **`E_DAEMON_UNAVAILABLE`**: juncd is not running. `junc service status`
  tells whether it starts at login; `junc service enable` turns that on.
- **An Input stays `waiting`**: the app is not playing, or the device is
  unplugged, or the `match` names something that does not exist. Check
  `candidates` in `junc describe --json` for the exact name. Right after
  an apply, a status can lag for a moment while the new nodes appear;
  look again before concluding anything.
- **`link_overridden`**: another tool removed one of JUNC's links (`junc
  watch --json` reports it, with a `ref`). JUNC does not put it back on its
  own. With the user's agreement, `junc relink NAME FROM TO` restores it
  (`junc relink zoom-mic mic:1 1`), `--leave` keeps it removed. A `ref`
  starting with `cable/target/` or `mic/target/` means the user moved an
  app's recording elsewhere themselves; JUNC leaves it there, and the
  JUNC window's Restore puts it back.
- **A call hears itself, or the browser stalls in a call**: an app records
  from a Junction it also plays into. Look for `feedback: true` on an
  Input and `recorded_by` on the Junction (junctions.md, "Feedback").
- **An app ignores the microphone picked in it** (calls in a browser):
  make the Junction its microphone with `junc mic-for add NAME APP`
  (junctions.md).
- **An app the user wants is not in `candidates`**: it is not playing.
  An Input can still name it before it plays: use the program its app
  launcher entry runs as `binary` (`google-chrome-stable` for Chrome);
  juncd takes the app's stream by any name of that entry once it plays.
- **A DAW under JACK (REAPER, Ardour) does not offer a Junction**: such a
  DAW lists only sound cards; every Junction shows as a card input
  `JUNC <name>` (`junc config jack-ports` says whether it is on; needs
  pipewire-pulse). The user picks it on a track, restarting a DAW started
  before the Junction. Or make the Junction
  the DAW's microphone on inputs the card does not use:
  `junc mic-for add NAME REAPER --inputs 5,6` (in `junc describe --json`
  a JACK app's candidate lists `inputs`, each with `used` when something
  else links into it; pick unused ones). JUNC links them and keeps them
  across DAW restarts. The DAW may need more input channels in its audio
  settings first; the user then picks those inputs on a track.
- **The config file has errors**: `junc status` and `junc doctor` show
  them with file, line and column; JUNC keeps using the last good config
  meanwhile. `junc config validate` checks the file.
- **`E_CONFIG_CONFLICT`**: the config changed since you read it. Read it
  again, redo the edit, dry-run, apply.
- **The skill is missing for an agent**: `junc skill status`, then
  `junc skill link`.
- **The user wants JUNC gone**: `junc teardown --yes` stops and disables
  juncd, removes every JUNC device and link, restores the defaults and
  unlinks this skill; the config stays. Ask first: every Junction stops.
- **After an update**: nothing to do. juncd restarts itself in place and
  audio keeps playing.

Logs: `journalctl --user -u juncd`.

## Reporting a bug

```sh
junc doctor --bug-report
```

prints one Markdown text to paste into an issue: versions, the Junction
graph, the checks above, the config and juncd's last 200 log lines. It
contains no audio; user and host names, home paths and hardware
addresses are replaced, and nothing is sent anywhere. Show it to the
user before they post it; with `--json` it is `data.report`.
