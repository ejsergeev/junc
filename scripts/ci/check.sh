#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# All per-PR code checks. Runs the same in CI containers and on a dev machine.
# CI runs the parts next to each other, each in its own job.
# usage: scripts/ci/check.sh [lint|test|release]…   (no part: all of them)
set -euo pipefail
cd "$(dirname "$0")/../.."
step() { printf '\n== %s\n' "$*"; }
# One build of the workspace with every feature the tests need: the GUI's
# scenarios (mock daemon, snapshots) and the meters. The GUI without
# scenarios, as PKGBUILD's check() builds and tests it, is checked on its
# own: some of its code is cfg'd out with them.
features=junc-gui/scenarios,junc-pw/meter

lint() {
  step "fmt";       cargo fmt --all --check
  step "clippy";    cargo clippy --workspace --all-targets --locked --features "$features" -- -D warnings
  cargo clippy -p junc-gui --all-targets --locked -- -D warnings
  step "i18n";      command -v xgettext >/dev/null || { echo "xgettext (gettext) is missing"; exit 1; }
  cargo xtask i18n check
  step "deps";      scripts/ci/check-deps.sh
  step "unused deps"
  # Not packaged for every architecture; the result does not depend on it.
  if command -v cargo-machete >/dev/null; then cargo machete
  elif [[ $(uname -m) == x86_64 ]]; then echo "cargo-machete is missing"; exit 1
  else echo "cargo-machete not available on $(uname -m); x86_64 checks it"; fi
  step "deny"
  # What the check reads comes from the network: the advisory database from
  # GitHub, and the sources of every package of the lock for every platform
  # (cargo metadata needs them; the builds above fetch only the host's). A
  # failed fetch is tried again, not taken for a finding.
  for i in 1 2 3; do cargo fetch --locked && cargo deny --locked fetch db && break; (( i == 3 )) && exit 1; sleep 20; done
  cargo deny --locked --offline check
}

tests() {
  step "test";      cargo test --workspace --locked --features "$features"
  cargo test -p junc-gui --locked
  step "gui"
  # The binaries with the test build's features: AT-SPI drives the scenarios.
  cargo build --workspace --bins --locked --features "$features"
  scripts/gui/atspi-check.sh default flexoki narrow sourceOff offline wireHover picker pickerApps onboardCheck onboardTemplates emptyNone emptyJunction junctionOff addListen addBus inputOptions inputOptionsNarrow inputOptionsMiddle cable linkDrag linkKeys rename deleteConfirm contextMenu appClosed newCable serviceDown settings import importNarrow langPicker useDefault appMic feedback feedbackPicker defaultRestored linkOverridden proAudio btWarning multichannel configError updated templateSlots exportPreset newMenu bugReport doctorIssue commandPalette gallery
}

release() {
  # What ships, built as PKGBUILD builds it (features unify across the
  # packages named, so the size is the shipped one's), then the benchmarks.
  step "release";   cargo build --release --locked -p juncd -p junc-cli -p junc-gui
  size=$(stat -c %s target/release/juncd)
  echo "juncd release binary: $size bytes"
  (( size < 5 * 1024 * 1024 )) || { echo "juncd exceeds the 5 MB budget"; exit 1; }
  cargo build --release --locked -p junc-bench
}

step "toolchain"; rustc --version; cargo --version
(( $# )) || set -- lint test release
for part in "$@"; do
  case $part in
    lint) lint ;;
    test) tests ;;
    release) release ;;
    *) echo "check.sh: no part $part (lint, test, release)"; exit 2 ;;
  esac
done
