#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# All per-PR code checks. Runs the same in CI containers and on a dev machine.
set -euo pipefail
cd "$(dirname "$0")/../.."
step() { printf '\n== %s\n' "$*"; }
step "toolchain"; rustc --version; cargo --version
step "fmt";       cargo fmt --all --check
# One build of the workspace with every feature the tests need: the GUI's
# scenarios (mock daemon, snapshots) and the meters. The shipped GUI (no
# scenarios) is checked on its own, as some of its code is cfg'd out with
# them.
features=junc-gui/scenarios,junc-pw/meter
step "clippy";    cargo clippy --workspace --all-targets --locked --features "$features" -- -D warnings
cargo clippy -p junc-gui --bins --locked -- -D warnings
step "test";      cargo test --workspace --locked --features "$features"
step "gui"
# The test build made it already (same features, so nothing is rebuilt).
cargo build --workspace --bins --locked --features "$features"
scripts/gui/atspi-check.sh default flexoki narrow sourceOff offline wireHover picker pickerApps onboardCheck onboardTemplates emptyNone emptyJunction junctionOff addListen addBus inputOptions inputOptionsNarrow inputOptionsMiddle cable linkDrag linkKeys rename deleteConfirm contextMenu appClosed newCable serviceDown settings import importNarrow langPicker useDefault appMic feedback feedbackPicker defaultRestored linkOverridden proAudio btWarning multichannel configError updated templateSlots exportPreset newMenu bugReport doctorIssue commandPalette gallery
step "i18n";      command -v xgettext >/dev/null || { echo "xgettext (gettext) is missing"; exit 1; }
cargo xtask i18n check
step "deps";      scripts/ci/check-deps.sh
step "unused deps"
# Not packaged for every architecture; the result does not depend on it.
if command -v cargo-machete >/dev/null; then cargo machete
elif [[ $(uname -m) == x86_64 ]]; then echo "cargo-machete is missing"; exit 1
else echo "cargo-machete not available on $(uname -m); x86_64 checks it"; fi
step "deny";      cargo deny --locked check
# What ships (PKGBUILD) and what the benchmarks run.
step "release";   cargo build --release --locked -p juncd -p junc-cli -p junc-gui -p junc-bench
size=$(stat -c %s target/release/juncd)
echo "juncd release binary: $size bytes"
(( size < 5 * 1024 * 1024 )) || { echo "juncd exceeds the 5 MB budget"; exit 1; }
