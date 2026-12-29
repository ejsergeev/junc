#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Entry point inside an Arch Linux / Arch Linux ARM container: install the
# build dependencies from the distro, then run the checks as an unprivileged
# user (makepkg-style), with cargo's home inside the mounted workspace cache.
# usage: in-container.sh [lint|test|release]   (no part: all of them)
# JUNC_CI_PRUNE=1 leaves in .ci-cache only what the next run can reuse.
set -euo pipefail
part=${1:-all}
[[ $part == @(all|lint|test|release) ]] || { echo "in-container.sh: no part $part"; exit 2; }
# cargo-machete is packaged for x86_64, where check.sh requires it.
extra=; [[ $(uname -m) == x86_64 ]] && extra=cargo-machete
for i in 1 2 3; do
  pacman -Syu --noconfirm --needed $extra base-devel git rust clang pkgconf pipewire cargo-deny dbus \
    wireplumber pipewire-pulse libpulse pipewire-jack jack-example-tools fontconfig \
    xorg-server-xvfb at-spi2-core python-gobject ttf-jetbrains-mono nodejs \
    libx11 libxext libxcursor libxrandr libxi libxkbcommon-x11 mesa >/dev/null && break
  (( i == 3 )) && exit 1; sleep 20; pacman -Syy >/dev/null || true
done
id builder >/dev/null 2>&1 || useradd -m builder
chown -R builder: /src
exec su builder -c "exec /src/scripts/ci/run-part.sh $part"
