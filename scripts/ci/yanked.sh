#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Nightly, inside the Arch Linux container: fails on a crate of Cargo.lock
# that crates.io has yanked since. The PR and main checks only warn on one
# (deny.toml): a yank upstream is not a change of JUNC's.
set -euo pipefail
for i in 1 2 3; do
  pacman -Syu --noconfirm --needed rust cargo-deny >/dev/null && break
  (( i == 3 )) && exit 1; sleep 20; pacman -Syy >/dev/null || true
done
# The check is online (it asks the index which versions are yanked and
# fetches the advisory database), so the whole of it is tried three times:
# a network error is not read as a yanked crate, and a yanked crate fails
# all three. An index it cannot read fails too (cargo-deny only warns on
# one), or a blip would pass for "nothing yanked".
for i in 1 2 3; do
  cargo fetch --locked && cargo deny --locked check advisories -D yanked -D index-failure && exit 0
  (( i == 3 )) && exit 1; sleep 20
done
