#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# The publish and release workflows' signing step (architecture §10.3), as
# root in an Arch container: add the packages CI built for each architecture
# to the signed repository JUNC_REPO (junc-testing; junc for a release) in
# SITE (a checkout of ejsergeev/junc-pkgs) and
# write the page and the public key beside it. The signing subkey comes in
# JUNC_SIGNING_KEY (armored, exported with --export-secret-subkeys) and its
# passphrase in JUNC_SIGNING_PASSPHRASE; neither is ever written to SITE.
# usage: publish.sh SITE PKGDIR…   (each PKGDIR named after its arch)
set -euo pipefail
cd "$(dirname "$0")/../.."
site=$1; shift
repo=${JUNC_REPO:-junc-testing}
: "${JUNC_SIGNING_KEY:?}" "${JUNC_SIGNING_PASSPHRASE:?}"
# JUNC_SIGNING_FPR and JUNC_PUBLIC_KEY stand in for the shipped key in tests.
fpr=${JUNC_SIGNING_FPR:-$(cut -d: -f1 packaging/arch/junc-keyring/junc-trusted)}
public=${JUNC_PUBLIC_KEY:-packaging/arch/junc-keyring/junc.gpg}
for i in 1 2 3; do
  pacman -Sy --noconfirm --needed gnupg >/dev/null && break
  (( i == 3 )) && exit 1; sleep 20
done
export GNUPGHOME=$(mktemp -d /tmp/junc-gnupg-XXXXXX)
chmod 700 "$GNUPGHOME"
trap 'gpgconf --kill gpg-agent 2>/dev/null || true; rm -rf "$GNUPGHOME"' EXIT
echo allow-preset-passphrase >"$GNUPGHOME/gpg-agent.conf"
printf '%s\n' "$JUNC_SIGNING_KEY" | gpg --batch --import 2>/dev/null
gpg-connect-agent /bye >/dev/null
# Unlock the signing subkey (the primary is not here: offline).
for grip in $(gpg --batch --with-colons --with-keygrip --list-secret-keys "$fpr" \
              | awk -F: '/^grp/ {print $10}'); do
  printf '%s' "$JUNC_SIGNING_PASSPHRASE" | /usr/lib/gnupg/gpg-preset-passphrase --preset "$grip" 2>/dev/null || true
done
gpg --batch --list-secret-keys "$fpr" | grep -q '^ssb ' || { echo "no signing subkey in JUNC_SIGNING_KEY"; exit 1; }
for dir in "$@"; do
  arch=$(basename "$dir")
  mapfile -t pkgs < <(ls "$dir"/*.pkg.tar.* | grep -v -- '-debug-')
  scripts/ci/repo.sh "$site/$repo/$arch" "$repo" "$fpr" "${pkgs[@]}"
done
# Every signature checks out against the public key alone.
verify=$(mktemp -d); chmod 700 "$verify"
gpg --homedir "$verify" --batch --import "$public" 2>/dev/null
for sig in "$site"/*/*/*.sig; do
  gpg --homedir "$verify" --batch --verify "$sig" "${sig%.sig}" 2>/dev/null \
    || { echo "bad signature: $sig"; exit 1; }
done
rm -rf "$verify"
gpg --batch --armor --export "$fpr" >"$site/junc.asc"
touch "$site/.nojekyll"
pretty=$(sed -E 's/(.{4})/\1 /g; s/ $//' <<<"$fpr")
# The page sets up the release repository once there is one.
main=junc-testing other=junc
[[ -d $site/junc ]] && main=junc other=junc-testing
cat >"$site/index.html" <<HTML
<!doctype html>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>JUNC packages</title>
<style>body{font:15px/1.5 monospace;max-width:46rem;margin:2rem auto;padding:0 1rem}pre{background:#eee;padding:.75rem;overflow-x:auto}</style>
<h1>JUNC packages</h1>
<p>Signed pacman repositories for <a href="https://github.com/ejsergeev/junc">JUNC</a>
(x86_64, aarch64). <code>junc</code> has the releases; <code>junc-testing</code> follows
every change on main.</p>
<p>Signing key: <a href="junc.asc">junc.asc</a>, fingerprint <code>$pretty</code>.</p>
<pre>curl -fsSL https://ejsergeev.github.io/junc-pkgs/junc.asc -o /tmp/junc.asc
sudo pacman-key --add /tmp/junc.asc
sudo pacman-key --lsign-key $fpr
printf '\n[$main]\nServer = https://ejsergeev.github.io/junc-pkgs/\$repo/\$arch\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Syu junc-keyring junc-gui</pre>
<p>On Omarchy, which runs system upgrades through <code>omarchy update</code>: run that, then <code>sudo pacman -S junc-keyring junc-gui</code>.</p>
<p>The other repository, <code>[$other]</code>, is set up the same way, in place of <code>[$main]</code>.</p>
HTML
cat >"$site/README.md" <<MD
# junc-pkgs

Signed pacman repositories for [JUNC](https://github.com/ejsergeev/junc), served
at https://ejsergeev.github.io/junc-pkgs/: \`junc\` (releases) and
\`junc-testing\` (every change on main). Written by JUNC's publish and release
workflows; each replaces this branch with one commit. Signing key fingerprint:
\`$pretty\`.
MD
echo "== published to $site"
