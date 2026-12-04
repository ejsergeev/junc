#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Nightly entry point inside the Arch Linux container (plan V2): every GUI
# scenario in every language, offscreen with the snapshot fonts, failing
# on any text that does not fit (scripts/gui/overflow.sh). Leaves the
# report and the PNGs of the failing scenarios in .ci-cache/overflow-out.
set -euo pipefail
for i in 1 2 3; do
  pacman -Syu --noconfirm --needed base-devel git rust clang pkgconf pipewire fontconfig \
    libxkbcommon mesa >/dev/null && break
  (( i == 3 )) && exit 1; sleep 20; pacman -Syy >/dev/null || true
done
id builder >/dev/null 2>&1 || useradd -m builder
chown -R builder: /src
exec su builder -c 'export CARGO_HOME=/src/.ci-cache/cargo CARGO_TARGET_DIR=/src/.ci-cache/target; \
  mkdir -p "$CARGO_HOME"; cd /src \
  && cargo build --locked -p junc-gui --features scenarios \
  && out=/src/.ci-cache/overflow && rm -rf "$out" /src/.ci-cache/overflow-out \
  && status=0 && JUNC_OVERFLOW_JOBS=$(nproc) scripts/gui/overflow.sh "$out" || status=$?; \
  mkdir -p /src/.ci-cache/overflow-out && cp "$out/report.txt" "$out/pseudo.txt" /src/.ci-cache/overflow-out/; \
  cut -d: -f1 "$out/report.txt" | sort -u | while read -r s l; do \
    mkdir -p "/src/.ci-cache/overflow-out/$s" && cp "$out/$s/$l.png" "/src/.ci-cache/overflow-out/$s/"; done; \
  exit $status'
