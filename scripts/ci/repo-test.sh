#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Every PR: build the signed junc-testing repository from .ci-cache/pkg as
# the publish workflow does, but with a throwaway key, into .ci-cache/repo
# (its public key in .ci-cache/repo/test-key.asc), for package-smoke.sh
# --repo. Run as root in the build container after package.sh.
set -euo pipefail
cd "$(dirname "$0")/../.."
for i in 1 2 3; do
  pacman -Sy --noconfirm --needed gnupg >/dev/null && break
  (( i == 3 )) && exit 1; sleep 20; pacman -Syy >/dev/null || true
done
export GNUPGHOME=$(mktemp -d /tmp/junc-gnupg-XXXXXX)
chmod 700 "$GNUPGHOME"
gpg --batch --passphrase '' --quick-generate-key "JUNC CI throwaway key" ed25519 sign 1d 2>/dev/null
key=$(gpg --batch --with-colons --list-keys "JUNC CI throwaway key" | awk -F: '/^fpr/ {print $10; exit}')
out=/src/.ci-cache/repo
rm -rf "$out"; mkdir -p "$out"
gpg --batch --armor --export "$key" >"$out/test-key.asc"
mapfile -t pkgs < <(ls /src/.ci-cache/pkg/*.pkg.tar.* | grep -v -- '-debug-')
scripts/ci/repo.sh "$out/junc-testing/$(uname -m)" junc-testing "$key" "${pkgs[@]}"
