#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# What Orca says, without sound (plan V4): Orca and junc-gui --scenario in
# the private Xvfb session (session.sh), keys sent with xdotool 2.5 s
# apart, and one line per key: what has the focus and what Orca spoke.
# Needs a junc-gui built with --features scenarios; speech goes nowhere
# (no sound server in the session), Orca's debug log has every phrase.
# usage: scripts/gui/orca-walk.sh SCENARIO "KEY…" [OUT]   (xdotool key names)
set -euo pipefail
cd "$(dirname "$0")/../.."
scenario=$1; keys=$2; out=${3:+$(realpath -m "$3")}
bin=${JUNC_GUI:-${CARGO_TARGET_DIR:-target}/debug/junc-gui}
bin=$(realpath "$bin")
# shellcheck source=session.sh
. scripts/gui/session.sh
log=$session_tmp/orca.log
orca --replace --debug-file="$log" >"$session_tmp/orca.out" 2>&1 & session_pids+=($!)
sleep 6
JUNC_LANG=en "$bin" --scenario "$scenario" >"$session_tmp/gui.out" 2>&1 & gui=$!; session_pids+=($gui)
sleep 4
xdotool windowfocus --sync "$(xdotool search --pid "$gui" | tail -1)"
sleep 2
# Orca writes its log at its own offset, so the keys go in a file of
# their own with the time each was sent; Orca's lines carry theirs.
keylog=$session_tmp/keys
for k in $keys; do echo "$(date +%T.%6N) $k" >>"$keylog"; xdotool key "$k"; sleep 2.5; done
python3 -I - "$log" "$keylog" >"${out:-/dev/stdout}" <<'PY'
import re, sys
keys = [l.split(" ", 1) for l in open(sys.argv[2]).read().splitlines()]
rows = [[t, k.strip(), None, []] for t, k in keys]
def row(t):
    r = None
    for x in rows:
        if x[0] <= t:
            r = x
    return r
for line in open(sys.argv[1], errors="replace"):
    m = re.match(r"(\d\d:\d\d:\d\d\.\d+) - ", line)
    if not m:
        continue
    r = row(m.group(1))
    if r is None:
        continue
    if "Changing locus of focus from" in line:
        f = re.search(r" to \[(.*?) \(0x", line)
        r[2] = f.group(1) if f else r[2]
    elif "SPEECH OUTPUT: '" in line:
        s = re.search(r"SPEECH OUTPUT: '(.*?)'\{", line)
        if s and s.group(1) and s.group(1).lower() != r[1].lower():
            r[3].append(s.group(1))
for _, k, focus, said in rows:
    print(f"{k:10} {focus or '-':45} | {' / '.join(said)}")
PY
