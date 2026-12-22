# JUNC user manual

JUNC routes audio on Linux with PipeWire. It makes virtual devices, called
**Junctions**, that mix apps and microphones into one input any app can
pick, and it keeps that routing alive while apps restart, devices come and
go and the computer reboots.

This manual covers the desktop app and the `junc` command. The command
reference is `man junc`; the daemon is `man juncd`.

- [Install](#install)
- [Words](#words)
- [First start](#first-start)
- [The window](#the-window)
- [Common setups](#common-setups)
- [Default devices and app microphones](#default-devices-and-app-microphones)
- [Warnings you may see](#warnings-you-may-see)
- [Templates, presets and existing setups](#templates-presets-and-existing-setups)
- [Settings and the tray](#settings-and-the-tray)
- [Keyboard](#keyboard)
- [The command line](#the-command-line)
- [The config file](#the-config-file)
- [When something is wrong](#when-something-is-wrong)
- [Updating and removing](#updating-and-removing)

## Install

JUNC needs PipeWire (1.0 or newer) and WirePlumber in a systemd user
session. `pipewire-pulse` lets it route apps that use PulseAudio (most
do); `pipewire-jack` does the same for JACK apps.

On Arch Linux and Arch Linux ARM, install from JUNC's signed pacman
repository. Add the signing key once (fingerprint
`B130 F900 1007 A789 6B80  6280 A114 4334 DB94 F1F1`):

```sh
curl -fsSL https://ejsergeev.github.io/junc-pkgs/junc.asc -o /tmp/junc.asc
sudo pacman-key --add /tmp/junc.asc
sudo pacman-key --lsign-key B130F9001007A7896B806280A1144334DB94F1F1
```

Then add the repository to `/etc/pacman.conf` and install:

```ini
[junc-testing]
Server = https://ejsergeev.github.io/junc-pkgs/$repo/$arch
```

```sh
sudo pacman -Syu junc-keyring junc-gui
```

`junc-keyring` keeps the key up to date from then on. `junc-gui` brings
the daemon and the command line (`junc`) with it; install only `junc` on a
machine without a desktop. `junc-testing` follows every change; the stable
repository, `[junc]`, starts with version 1.0.

On Omarchy, which runs system upgrades through `omarchy update`, run that
instead of `pacman -Syu`, then `sudo pacman -S junc-keyring junc-gui`.

To build from source instead, see the README.

## Words

| Word | Meaning |
| --- | --- |
| **Junction** | A virtual device. Apps record from it like a microphone, and can play into it like a speaker. |
| **Input** | What feeds a Junction: an app, a hardware input (a mic, a line in), what an output plays ("system audio"), or another Junction. |
| **Bus** | The Junction's channels. Two by default (Ch 1–2, stereo), up to 64. |
| **Link** | One channel of an Input going to one Bus channel. JUNC links new Inputs for you: stereo to Ch 1–2, mono to both. |
| **Listen** | An output where you hear the Junction, such as your headphones. |
| **Cable** | One app straight into another app, with nothing else mixed in. |
| **Exclusive** | An app Input's sound goes only into the Junction, no longer to your speakers. |

An Input that is not there right now (the app is closed, the mic is
unplugged) **waits**: JUNC routes it the moment it appears, every time.

## First start

Open **JUNC** from the app launcher, or run `junc-gui`. The first time,
the app checks that PipeWire, WirePlumber and pipewire-pulse are installed
and running, and tells you what to install if something is missing (**Re-
check** after installing).

Then **Pick a starting point**:

- **Mic + App**: a mic and one app mixed into one input, for calls.
- **Combine Inputs**: two mics or line inputs mixed into one.
- **Separate tracks**: a mic and an app on separate Bus channels, for
  editing a recording later.
- **Stream mix**: mic, game and voice chat mixed into one input for
  streaming.
- **Cable**: one app's sound straight into another app.
- **Start empty**: a blank Junction; add Inputs yourself.

Pick what the template asks for (a mic, an app) and **Create Junction**.
Everything can be changed afterwards. The Junction now shows up as a
microphone in every app: pick it there by its name.

## The window

The sidebar lists your Junctions and Cables, each with a switch, a level
meter and its volume. **New** at the bottom makes another one.

The selected Junction fills the rest of the window, in three columns:

- **Inputs**, with **+** (Add input, Ctrl+N). The picker starts with
  **Select application…**, which lists every app in your app launcher;
  ← or Esc goes back. Then come **Running apps** (apps that play, and
  apps from your launcher that run but are silent), **System audio**,
  **Hardware inputs** and the other **Junctions**. An Input on an app
  takes it as soon as it plays. Apps without a launcher entry
  (command-line players) appear only while they play. Type to search all
  of them at once. Each Input card
  has a switch (off silences it in the Junction; the app plays on
  untouched), a meter per channel and
  a volume slider. **Options** holds:
  - **Exclusive** (apps only): the app is no longer heard on your speakers
    while the Junction takes it, and comes back when you turn it off.
  - **Feeds Bus**: which Bus channel each of its channels goes to.
  - **Remove input**.
- **Bus**, with **+** (Add bus channel, Ctrl+Shift+N): the channels apps
  record. A Junction with four channels can carry two stereo tracks.
- **Listen** (Show Listen, Ctrl+Shift+M), with **Add listen output**
  (Ctrl+M): play the mix on your headphones or speakers. **Default output
  (follows system)** follows whatever output the system uses.

**Links** are the lines between Inputs, Bus and Listen. Drag from a
channel's square to another to link them; click a line to unlink it. With
the keyboard: move to a channel, Enter starts a link, the arrows pick the
other end, Enter links; Del removes a link.

The header holds the Junction's name (the pencil, or F2, renames it; apps
that are using it keep the old name until they stop), the **Default
device** menu (below), and the device name other tools see
(`junc.<id>`).

Every change applies at once. Making a Junction the default device shows
a message with **Undo** (Ctrl+Z). The window, the config file and the `junc` command
are equal ways in: change one, and the others follow.

**Cables** have their own view: the app that plays, the app that listens,
and a switch. The listening app hears the Cable instead of its microphone;
if you move that app to another input yourself, JUNC leaves it there.

## Common setups

**A microphone for calls with music.** New Junction (or the Mic + App
template), add your mic and the music app, lower the app's volume. In
the call app, pick the Junction as the microphone. If the call runs in a
browser, see [app microphones](#default-devices-and-app-microphones).

**Hear what you send.** Add a Listen output to the Junction.

**A stream mix.** One Junction with your mic, the game and the music; OBS
records from it (Audio Input Capture). Add a Listen output to hear it.
To hear the game and music but not your own voice, make a second
Junction with the game, the music and the Listen output, and add that
Junction as an Input of the stream mix, next to the mic.

**One app into another.** New Cable (Ctrl+Shift+K): for example Firefox
into OBS. OBS's source pointed at the Cable hears only Firefox.

**Separate tracks.** Add Bus channels (four for two stereo tracks) and
link each Input to its own pair in its Options. A recorder that records
from the Junction gets each source on its own channels.

**More channels from an audio interface.** Many interfaces show only one
stereo pair until their card runs the **Pro Audio** profile. The picker
says "more in Pro Audio" next to such a device; adding it with **Use all
channels** switches the card, now and whenever it is plugged in. Other
apps using the card lose it for a moment while it switches. Built-in
audio on Apple Silicon is never switched: it would bypass the speaker
protection.

## Default devices and app microphones

The **Default device** menu in the header:

- **Use as default input**: apps that record from "default" get the
  Junction. **Use as default output**: apps that play to "default" feed
  it. JUNC remembers the previous default and puts it back when the
  Junction stops being the default, is turned off or deleted. If you
  pick another default in your system settings, JUNC does not fight it.
- **Microphone for apps**: a checked app records from this Junction even
  if it picked another microphone itself. Use it for apps that ignore
  their own microphone setting, such as Zoom or Meet in a browser. The
  menu lists the apps recording right now; an app belongs to one Junction
  at a time.

## Warnings you may see

- **Feeds back.** An app plays into this Junction and also records from
  it, so it hears itself: a browser playing music into "Zoom Mic" while
  the call in the same browser records from "Zoom Mic". The call echoes,
  and the browser can stall. The Input's Options explain it; turn that
  Input off, or give the call its own Junction. The picker marks such an
  app **Records from here** before you add it.
- **A Bluetooth headset's mic.** It works only in the headset's call
  profile, which lowers playback quality. The picker says so before you
  add it; offer it another mic if you have one.
- **Waiting.** The app is not playing or the device is not plugged in.
  Nothing is wrong; it is routed as soon as it appears.
- **A link was removed by another tool.** JUNC shows the Junction's link
  as removed and asks: **Restore**, or **Leave as is**.
- **Junction is off — apps see silence.** Apps recording from a Junction
  that is off hear silence until you turn it on or pick another input.

## Templates, presets and existing setups

- **From template…** (in New, or Ctrl+K) makes one of the ready-made
  setups from First start.
- **Export preset…** (Ctrl+E) saves the selected Junction to a file to
  share or to take to another computer. **Import preset…** (Ctrl+I) adds
  one. Devices tied to the old computer wait until a device with the same
  name appears.
- **Existing setups**: if you built routing before with null sinks
  (`pactl load-module module-null-sink`, PipeWire config fragments) or
  `pw-loopback` scripts, Settings → Existing setups → **Import…** lists
  them and turns the ones you pick into Junctions or Cables. JUNC does not
  remove the old setup; remove it yourself once the Junction works, and
  pick the Junction in the apps that recorded from the old one.

## Settings and the tray

Settings (Ctrl+,):

- **Start at login**: runs the daemon as a systemd user service, so your
  Junctions exist before you open the app.
- **Show icon in tray**: closing the window keeps JUNC in the tray, and
  the tray menu turns Junctions on and off. Off: closing the window quits
  the app. Routing never depends on the window: the daemon keeps it.
- **Language**: 46 languages, shown by their own names. On Omarchy, JUNC
  follows Setup > Language unless you turn that off. The translations are
  machine-drafted; corrections are welcome.
- **Appearance**: on Omarchy, JUNC follows the current theme's colours.
- **Diagnostics**: **Run checks** (the same as `junc doctor`), **Copy bug
  report…** and **Open logs**.

On Omarchy, `junc omarchy install` adds "Junc" (Audio routing) under Setup
in the Omarchy menu, and JUNC's icon to Omarchy's icon sets, so the icon
takes the style of the set you chose and the colours of your theme. JUNC binds no key itself; Super+Shift+J is free in
Omarchy's defaults if you want one for the app.

## Keyboard

Every action has a key. **Ctrl+K** opens the command palette; **?** lists
every shortcut.

| Key | Action |
| --- | --- |
| Ctrl+Shift+J / Ctrl+Shift+K | New Junction / New Cable |
| Ctrl+1 … 9 | Switch to the first nine Junctions |
| Space | Turn the focused switch on or off; with nothing focused, the selected Junction |
| F2 | Rename |
| Ctrl+N / Ctrl+Shift+N / Ctrl+M | Add input / Bus channel / Listen output |
| Ctrl+Shift+M | Show or hide Listen |
| Tab, arrows | Move between columns, move around |
| Enter, Del | Start a link, remove a link |
| Ctrl+D / Ctrl+Delete | Duplicate / Delete |
| Ctrl+E / Ctrl+I | Export / import a preset |
| Ctrl+Z | Undo a default-device change |
| Ctrl+, | Settings |

Every control has a name for screen readers.

## The command line

Everything the window does, `junc` does too, and every command takes
`--json` for scripts. A few examples:

```sh
junc list
junc status "Zoom Mic"
junc create junction "Zoom Mic"
junc input add "Zoom Mic" --device alsa_input.usb-Blue_Yeti-00.analog-stereo
junc input add "Zoom Mic" --app spotify
junc volume "Zoom Mic" spotify 70
junc mic-for add "Zoom Mic" chrome
junc mic-for add Grabber REAPER --inputs 5,6
junc config jack-ports on
junc create cable firefox obs
junc default "Zoom Mic" --as input
```

`junc describe` lists the apps and devices you can use with their exact
names. `junc watch` prints events as they happen (apps captured,
Junctions on and off, warnings), for status bars and scripts. The whole
reference: `man junc`.

**AI agents.** JUNC ships a skill that teaches coding agents to set up
routing from a plain request. `junc skill link` links it into the agents
installed for your user; the agent shows you what it will change and
applies it only after you agree.

## The config file

Your Junctions live in `~/.config/junc/junctions.toml`. The app and the
command line edit it for you and keep your comments. You can edit it by
hand (`junc config edit`): JUNC applies every save, and if the file has a
mistake it says where (file, line, column) and keeps using the last good
version until you fix it. For a larger change, check it first:

```sh
junc config validate my.toml
junc apply my.toml --dry-run
junc apply my.toml
```

The format: [`skill/junc/junctions.md`](../skill/junc/junctions.md); more
examples: [`skill/junc/recipes.md`](../skill/junc/recipes.md).

## When something is wrong

Run **Run checks** in Settings, or `junc doctor`. It checks PipeWire,
WirePlumber, pipewire-pulse, JACK, the clock and the daemon, and prints a
fix for anything wrong.

- **"Can't reach the audio service"**: the daemon is not running.
  **Retry**, or `systemctl --user start juncd`; `junc service enable`
  starts it at every login. Your Junctions are saved either way.
- **An app does not show up in the picker**: apps appear while they play
  (or record). Start playback once.
- **An app ignores the Junction picked in it**: make the Junction its
  microphone (Microphone for apps).
- **A call hears itself**: see Feeds back above.
- **Audio from a JACK app is missing**: replace `jack2` with
  `pipewire-jack` (`junc doctor` says so).
- **Recording a Junction in a DAW under JACK (REAPER, Ardour)**: as on a
  Mac, pick it in the DAW. Such a DAW lists only sound cards, so JUNC
  shows every Junction as one: an input named `JUNC <name>`, numbered
  after your cards' inputs (give the DAW enough input channels: REAPER,
  Preferences → Audio → Device). Pick it on a track as any input; a
  stereo Junction is the pair `JUNC <name>:output_FL / output_FR`. Start
  the DAW after the Junction exists, or restart it. The numbers move when
  a card or Junction comes or goes. Needs pipewire-pulse; Settings →
  Recording apps → Show Junctions to JACK apps turns it off. To pin a
  Junction to given inputs of the DAW instead, see `inputs` under
  `junc mic-for` in `man junc`.
- **A short click when another sound ends** (a notification, a terminal
  bell): PipeWire skips one buffer when its buffer size shrinks back after
  a sound that asked for a larger one, with or without JUNC
  ([pipewire#5590](https://gitlab.freedesktop.org/pipewire/pipewire/-/work_items/5590)).
  Until it is fixed, keeping the buffer size at its usual 1024 avoids it:
  put `context.properties = { default.clock.max-quantum = 1024 }` in
  `~/.config/pipewire/pipewire.conf.d/10-max-quantum.conf` and run
  `systemctl --user restart pipewire`.

- **Apple Silicon: the built-in speakers are silent after sleep**, with or
  without JUNC (the routing looks right, other outputs play). On resume
  the kernel locks the speakers when `speakersafetyd`, which keeps them
  from overheating, misses its deadline; `journalctl -k | grep macaudio`
  then shows `Speaker volumes locked: Lock timeout`. Run
  `sudo systemctl restart speakersafetyd`, then
  `systemctl --user restart wireplumber` (a DAW under JACK loses its
  connections: restart it). A reboot also fixes it. If it happens after
  every sleep, report it to Asahi Linux.

- **Apple Silicon: the built-in speakers stop when their sample rate
  switches.** They play at one rate (a 44.1 kHz video) and something needs
  another while they play: a 48 kHz sound starting, with or without JUNC,
  or JUNC adding the video to a Junction that runs at 48 kHz. PipeWire
  switches the playing speakers' rate, and the Asahi speaker driver fails:
  `journalctl --user -u pipewire` shows `set_hw_params: File descriptor in
  bad state` for `RawSpeakers` and then `hw:AppleJ293,1p` errors. To get the
  sound back, run the two commands above; if `wpctl status` still lists no
  speakers, run `systemctl --user restart pipewire
  pipewire-pulse wireplumber` (JUNC links everything again by itself). A
  single rate for the whole system avoids it, since then nothing has to
  switch (a temporary `pw-metadata -n settings 0 clock.allowed-rates
  "[ 48000 ]"` stopped it on an M1): put
  `context.properties = { default.clock.allowed-rates = [ 48000 ] }` in
  `~/.config/pipewire/pipewire.conf.d/10-rate.conf` and run
  `systemctl --user restart pipewire`.

Logs: `journalctl --user -u juncd`, or Settings → Open logs.

To report a bug, **Copy bug report…** in Settings (or `junc doctor
--bug-report`) and paste it into an issue at
<https://github.com/ejsergeev/junc/issues>. It holds versions, the routing
graph, the checks, your config and the daemon's recent log, with user and
host names, home paths and hardware addresses replaced. Nothing is sent
anywhere by itself.

## Updating and removing

Updates come with your normal system upgrade. The daemon notices it was
replaced, waits for pacman to finish and restarts itself in place; audio
keeps playing.

`junc teardown --yes` removes every JUNC device and link, gives the
default input and output back, stops the daemon and unlinks the agent
skill; your config stays. Removing the package does this for every
logged-in user.
