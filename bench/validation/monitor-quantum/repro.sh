#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# V7: a native PipeWire client that closes its stream loses one quantum
# on a node linked to the monitor of the sink it played to. No JUNC
# involved: a plain null sink is linked to fake.obs's monitor and its own
# monitor is recorded; the same audio recorded from fake.obs's monitor by
# a stream arrives whole, and so does a PulseAudio client's (paplay).
#
# usage: scripts/ci/with-pipewire.sh bench/validation/monitor-quantum/repro.sh
# Needs python3. Prints, per player, the frames lost on the way.
set -euo pipefail
dir=$(mktemp -d "${XDG_RUNTIME_DIR:?}/monitor-quantum-XXXXXX")
trap 'pw-cli destroy t.node >/dev/null 2>&1 || true; rm -rf "$dir"' EXIT
F=(--raw --format s16 --rate 48000 --channels 2 --channel-map FL,FR)

python3 -I - "$dir/src.raw" <<'PY'
import array, random, sys
random.seed(1)
a = array.array('h', [random.randint(-32000, 32000) | 1 for _ in range(48000 * 2 * 2)])
open(sys.argv[1], 'wb').write(a.tobytes())
PY

pw-cli create-node adapter "{ factory.name=support.null-audio-sink node.name=t.node
  media.class=Audio/Duplex/Internal audio.channels=2 audio.position=[ FL FR ]
  node.driver=false node.autoconnect=false object.linger=true }" >/dev/null
sleep 0.5
pw-link fake.obs:monitor_FL t.node:playback_FL
pw-link fake.obs:monitor_FR t.node:playback_FR

lost() { # source recording
  python3 -I - "$1" "$2" <<'PY'
import array, sys
src = array.array('h', open(sys.argv[1], 'rb').read())
rec = array.array('h', open(sys.argv[2], 'rb').read())
probe = 24000 * 2
at = rec.tobytes().find(src[probe:probe + 1920].tobytes()) // 2
i, j = probe, at
while i < len(src) and j < len(rec) and src[i] == rec[j]:
    i += 1; j += 1
rest = rec[j:j + 64].tobytes()
pos = src.tobytes().find(rest) // 2 if any(rec[j:j + 64]) else -1
if pos > i:
    print(f"lost frames {i // 2}..{pos // 2} ({(pos - i) // 2}) of {len(src) // 2}")
else:
    print(f"whole up to frame {i // 2} of {len(src) // 2} (the rest is the player's last partial buffer)")
PY
}

for player in pw-cat paplay; do
  pw-cat -r --target t.node "${F[@]}" -P '{ node.name=rec-node stream.capture.sink=true }' "$dir/node.raw" &
  a=$!
  pw-cat -r --target fake.obs "${F[@]}" -P '{ node.name=rec-monitor stream.capture.sink=true }' "$dir/monitor.raw" &
  b=$!
  sleep 0.5
  case $player in
    pw-cat) pw-cat -p --target fake.obs "${F[@]}" "$dir/src.raw" ;;
    paplay) paplay --raw --format=s16le --rate=48000 --channels=2 --device=fake.obs "$dir/src.raw" ;;
  esac
  sleep 0.5
  kill -INT "$a" "$b"; wait "$a" "$b" 2>/dev/null || true
  echo "== $player"
  printf 'null sink on the monitor: '; lost "$dir/src.raw" "$dir/node.raw"
  printf 'stream on the monitor:    '; lost "$dir/src.raw" "$dir/monitor.raw"
done
