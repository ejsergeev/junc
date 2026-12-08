#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Nightly entry point inside the Arch Linux container (plan V3): what a
# Junction costs at 1/8/16/64 channels, 1–20 Inputs and nesting 1–4
# (architecture §11.4). Tracked, not gated: CI runners are shared and
# noisy. Leaves .ci-cache/scale-results.json.
set -euo pipefail
for i in 1 2 3; do
  pacman -Syu --noconfirm --needed base-devel git rust clang pkgconf pipewire dbus pipewire-jack \
    wireplumber pipewire-pulse >/dev/null && break
  (( i == 3 )) && exit 1; sleep 20; pacman -Syy >/dev/null || true
done
id builder >/dev/null 2>&1 || useradd -m builder
chown -R builder: /src
exec su builder -c 'export CARGO_HOME=/src/.ci-cache/cargo CARGO_TARGET_DIR=/src/.ci-cache/target; \
  mkdir -p "$CARGO_HOME"; ln -sfn "$CARGO_TARGET_DIR" /src/target; cd /src \
  && cargo build --locked --release -p juncd -p junc-bench \
  && timeout -k 10 900 scripts/ci/with-pipewire.sh target/release/junc-bench scale \
       --out /src/.ci-cache/scale-results.json \
  && cat /src/.ci-cache/scale-results.json'
