#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Every scenario in every language (plan V2): renders each offscreen with
# the snapshot fonts into DIR/<scenario>/<lang>.png and fails listing
# every text that does not fit (JText's `overflows`; a debug build keeps
# what the check reads). The nightly CI job runs it and keeps DIR.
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
  "$bin" "$out" >"$report"
n=$(grep -c . "$report" || true)
echo "overflow: ${#scenarios[@]} scenarios × ${#langs[@]} languages, $n texts do not fit ($report)"
((n == 0))
