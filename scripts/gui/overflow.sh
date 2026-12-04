#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Every scenario in every language (plan V2): renders each offscreen with
# the snapshot fonts into DIR/<scenario>/<lang>.png and fails listing
# every text that does not fit (JText's `overflows`, or a text running
# past an element around it; a debug build keeps what the check reads).
# The pseudo-locale en_XA (+40 %) goes to DIR/pseudo.txt: a hint where a
# long translation would break first, not a failure (it does not fit
# everywhere at the narrowest windows). The nightly CI job runs it and
# keeps the report.
#
# usage: scripts/gui/overflow.sh [DIR] [SCENARIO…]
#   needs: cargo build -p junc-gui --features scenarios
set -euo pipefail
cd "$(dirname "$0")/../.."
bin=${CARGO_TARGET_DIR:-target}/debug/junc-gui
[[ -x $bin ]] || { echo "overflow: cargo build -p junc-gui --features scenarios first"; exit 1; }
out=${1:-${CARGO_TARGET_DIR:-target}/overflow}
shift || true
if (($#)); then scenarios=("$@"); else
  mapfile -t scenarios < <(ls tests/fixtures/scenarios | sed -n 's/\.toml$//p')
fi
# English, the pseudo-locale and every catalog: the 46 languages.
mapfile -t langs < <({ echo en; echo en_XA; ls po/gui | sed -n 's/\.po$//p'; })
mkdir -p "$out"
report=$out/report.txt
: >"$report"
# Two at a time: each render is single-threaded.
for s in "${scenarios[@]}"; do
  mkdir -p "$out/$s"
  for l in "${langs[@]}"; do echo "$s $l"; done
done | xargs -P "${JUNC_OVERFLOW_JOBS:-2}" -L 1 sh -c \
  '"$0" --scenario "$2" --lang "$3" --snapshot "$1/$2/$3.png" --overflow 2>/dev/null || true' \
  "$bin" "$out" >"$out/all.txt"
grep ' en_XA: ' "$out/all.txt" >"$out/pseudo.txt" || true
grep -v ' en_XA: ' "$out/all.txt" >"$report" || true
rm "$out/all.txt"
n=$(grep -c . "$report" || true)
p=$(grep -c . "$out/pseudo.txt" || true)
echo "overflow: ${#scenarios[@]} scenarios × ${#langs[@]} languages, $n texts do not fit ($report); en_XA: $p ($out/pseudo.txt)"
((n == 0))
