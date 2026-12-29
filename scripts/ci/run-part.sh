#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# One part of the checks as the unprivileged user of in-container.sh:
#   lint     fmt, clippy, catalogs, dependency rules, cargo-deny
#   test     the tests, the GUI's accessibility trees, live PipeWire
#   release  the shipped build, its size budget and the benchmarks
#   all      the three, one after the other
set -euo pipefail
part=$1
cd "$(dirname "$0")/../.."
export CARGO_HOME=$PWD/.ci-cache/cargo CARGO_TARGET_DIR=$PWD/.ci-cache/target
mkdir -p "$CARGO_HOME" "$CARGO_TARGET_DIR"
ln -sfn "$CARGO_TARGET_DIR" target
# From a restored cache these would pass for this run's.
rm -f target/bench-results.json target/gui-bench-results.json
# ci.yml names the cache after it: a new compiler rebuilds everything.
rustc --version | cut -d' ' -f2 >.ci-cache/rustc-version

timed() { # what, command…
  local s=$SECONDS what=$1; shift
  "$@"
  took=$((SECONDS - s)); echo "== $what took $took s"
}
if [[ $part == all ]]; then timed checks scripts/ci/check.sh
else timed checks scripts/ci/check.sh "$part"; fi
if [[ $part == all || $part == test ]]; then
  timed "layer-2 suite" scripts/ci/live-pipewire.sh
  (( took < 600 )) || { echo "layer-2 suite over its 10 min budget"; exit 1; }
  scripts/ci/with-pipewire.sh scripts/gui/hidden-check.sh
fi
if [[ $part == all || $part == release ]]; then
  timed bench scripts/ci/bench.sh
  cat target/bench-results.json
  timed "GUI bench" sh -c 'scripts/gui/perf.sh >/dev/null'
  cat target/gui-bench-results.json
fi

# The cache: dependencies only. JUNC's own crates are built again anyway
# (a checkout is newer than any cache), and cargo unpacks the sources again.
if [[ -n ${JUNC_CI_PRUNE:-} ]]; then
  keep=$(mktemp -d)
  # systemd-user.sh installs these after this script.
  for b in juncd junc; do
    [[ ! -e target/release/$b ]] || cp -p "target/release/$b" "$keep/"
  done
  cargo clean --workspace --locked
  if [[ -e $keep/juncd ]]; then mkdir -p target/release; cp -p "$keep"/* target/release/; fi
  rm -rf "$keep" "$CARGO_HOME/registry/src"
  du -sh .ci-cache
fi
