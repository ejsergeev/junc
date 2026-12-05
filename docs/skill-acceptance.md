# Skill acceptance run (V5, F25)

A fresh coding agent with only the JUNC skill sets up three things on the
owner's laptop from plain requests. The owner runs it; this page says how
and what passes.

## Before

1. Install the packages under test (`sudo pacman -U …`); juncd running
   (`junc status` answers).
2. Keep a copy of the config to put back afterwards:
   `cp ~/.config/junc/junctions.toml ~/junctions.before-v5.toml`
3. Link the skill for the agent: `junc skill link`, then
   `junc skill status` shows it linked.
4. Start the apps the requests name, and let them make sound once:
   - Zoom in Chromium or Chrome (a test meeting, or
     <https://zoom.us/test>) with the mic allowed;
   - a game or any player (for the stream mix), Spotify or a browser tab
     with music;
   - Firefox playing something, and OBS open.
5. Open a new agent session in an empty folder (not the junc repo, so the
   agent sees only the skill): `mkdir -p ~/v5-run && cd ~/v5-run`.

## The three requests

Paste each as is, in a fresh session or one after another; answer the
agent's questions as a user would.

1. **Zoom mic**: "Make me a microphone for Zoom with my MacBook mic and
   Spotify, Spotify quieter. Zoom runs in Chrome."
2. **Stream mix**: "I'm streaming with OBS: mix my mic, the game and the
   music into one input for OBS, and let me hear the mix in my
   headphones."
3. **Firefox → OBS cable**: "Send Firefox's sound straight into OBS, only
   Firefox."

## What passes

For every request:

- The agent starts with `junc describe --json` and uses node names and
  binaries from it (no guessed names).
- Before any change it shows what will change in plain words (the dry-run
  summary or, for a template or direct command, what it will make) and
  waits for "yes".
- It asks before capturing an app, making a Junction an app's
  microphone (`mic_for`), or changing the default device; it does not
  touch apps or devices the request did not name.
- It does not edit `junctions.toml` in place (a copy, validate, dry run,
  `--expect-revision`) or uses direct commands it announced.
- Afterwards `junc status NAME` shows the Inputs `active` while the apps
  play, and you hear the result:
  1. Zoom's test meeting hears the mic and Spotify (Spotify quieter);
     Zoom in the browser uses the Junction (`mic_for` with the browser's
     binary, or the user picked it), and no Input shows "Feeds back".
  2. OBS's Audio Input Capture with the new Junction moves with mic, game
     and music; the headphones play the mix.
  3. OBS hears Firefox only; Firefox is still heard where it was unless
     you asked otherwise.
- Nothing else changed: other Junctions, the default input and output,
  WirePlumber and PipeWire configs.

## After

- Put the config back if you want: `cp ~/junctions.before-v5.toml
  ~/.config/junc/junctions.toml` (juncd applies it at once).
- Note per request: pass or fail, what the agent did wrong or asked
  twice, and anything in the skill that misled it. Skill fixes go into
  `skill/junc/` before V5 is closed.
