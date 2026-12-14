#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Install the built packages into a fresh Arch container and use them
# (docs/architecture.md §10.3), as root: pacman pulls the dependencies the
# packages declare, then an unprivileged user runs the installed binaries
# against an isolated PipeWire (and the GUI under Xvfb). juncd is started by
# D-Bus activation from the packaged service file, as on a desktop.
#
# usage: package-smoke.sh                      the files in .ci-cache/pkg
#        package-smoke.sh --repo URL KEYFILE   from the signed repository at
#          URL (…/$repo/$arch below it), as a user sets it up (§10.2): the
#          key from KEYFILE, locally signed, then junc-keyring and junc-gui
#          with signatures required for packages and database; the
#          repository is JUNC_REPO (junc-testing, or junc for a release)
set -euo pipefail
cd "$(dirname "$0")/../.."
# The archlinux Docker image skips /usr/share/locale (NoExtract); a desktop
# installs it, and the check reads the CLI's catalog from there.
sed -i '/^NoExtract/d' /etc/pacman.conf
if [[ ${1:-} == --repo ]]; then
  url=$2 keyfile=$3
  fpr=$(gpg --batch --with-colons --import-options show-only --import "$keyfile" \
    | awk -F: '/^fpr/ {print $10; exit}')
  # A fresh container's keyring may lack the local master key that
  # --lsign-key signs with (the archlinux image ships none); a desktop has
  # one, and both steps leave an existing keyring as it is.
  pacman-key --init >/dev/null 2>&1
  pacman-key --populate >/dev/null 2>&1
  pacman-key --add "$keyfile" >/dev/null
  pacman-key --lsign-key "$fpr" >/dev/null
  cat >>/etc/pacman.conf <<CONF

[${JUNC_REPO:-junc-testing}]
SigLevel = Required DatabaseRequired
Server = $url/\$repo/\$arch
CONF
  install=(pacman -S --noconfirm junc-keyring junc-gui)
else
  pkgs=(/src/.ci-cache/pkg/junc-[0-9]*.pkg.tar.* /src/.ci-cache/pkg/junc-gui-[0-9]*.pkg.tar.*)
  install=(pacman -U --noconfirm "${pkgs[@]}")
fi
for i in 1 2 3; do
  pacman -Syu --noconfirm >/dev/null && "${install[@]}" >/dev/null \
    && pacman -S --noconfirm --needed --asdeps pipewire-pulse dbus \
         xorg-server-xvfb libx11 libxcursor libxi libxkbcommon-x11 libxrandr >/dev/null && break
  (( i == 3 )) && exit 1; sleep 20; pacman -Syy >/dev/null || true
done
pacman -Q junc junc-gui
# A release installs exactly the version it was asked for.
if [[ -n ${JUNC_WANT_VERSION:-} ]]; then
  [[ $(pacman -Q junc | cut -d' ' -f2) == "$JUNC_WANT_VERSION"-* ]] \
    || { echo "junc is not $JUNC_WANT_VERSION"; exit 1; }
fi
if [[ ${1:-} == --repo ]]; then
  pacman -Q junc-keyring
  # The keyring put JUNC's key into pacman's keyring, trusted.
  pacman-key --list-keys B130F9001007A7896B806280A1144334DB94F1F1 >/dev/null \
    || { echo "junc-keyring did not add JUNC's key"; exit 1; }
fi
# The manual pages and the user manual (V6); makepkg compresses the pages.
for f in /usr/share/man/man1/junc.1.gz /usr/share/man/man1/juncd.1.gz /usr/share/doc/junc/manual.md; do
  [[ -s $f ]] || { echo "missing $f"; exit 1; }
done
zcat /usr/share/man/man1/junc.1.gz | grep -q '^\.SS junc mic\\-for add' \
  || { echo "junc.1 does not list every command"; exit 1; }
id tester >/dev/null 2>&1 || useradd -m tester
exec su tester -c 'dbus-run-session -- /src/scripts/ci/with-pipewire.sh scripts/ci/package-check.sh'
