#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Add packages to a signed pacman repository folder (architecture §10.2):
# sign each package, add it to the signed database, keep the last three
# versions of every package and serve plain files (GitHub Pages does not
# follow the symlinks repo-add makes). GNUPGHOME must hold KEY's secret
# signing (sub)key, unlocked.
# usage: scripts/ci/repo.sh DIR NAME KEY PACKAGE…
#   e.g. repo.sh site/junc-testing/x86_64 junc-testing B130… pkg/*.pkg.tar.*
set -euo pipefail
dir=$1 name=$2 key=$3; shift 3
keep=${JUNC_REPO_KEEP:-3}
mkdir -p "$dir"
added=()
for p in "$@"; do
  f=$(basename "$p")
  cp -f "$p" "$dir/$f"
  rm -f "$dir/$f.sig"
  gpg --batch --yes --detach-sign --no-armor --local-user "$key" --output "$dir/$f.sig" "$dir/$f"
  added+=("$f")
done
cd "$dir"
# repo-add writes the db's links; plain copies replace them below.
rm -f "$name.db" "$name.db.sig" "$name.files" "$name.files.sig"
repo-add --quiet --sign --key "$key" "$name.db.tar.zst" "${added[@]}"
for l in "$name.db" "$name.db.sig" "$name.files" "$name.files.sig"; do
  [[ -L $l ]] && cp --remove-destination "$(readlink -f "$l")" "$l"
done
# Older versions: keep the newest $keep of each package (by vercmp).
declare -A seen=()
for f in *.pkg.tar.*; do
  [[ $f == *.sig ]] && continue
  n=${f%-*-*-*}
  seen[$n]=1
done
for n in "${!seen[@]}"; do
  mapfile -t files < <(for f in "$n"-*.pkg.tar.*; do
    [[ $f == *.sig ]] && continue
    [[ ${f%-*-*-*} == "$n" ]] || continue
    echo "$f"
  done)
  (( ${#files[@]} > keep )) || continue
  # Sort oldest first with pacman's vercmp.
  sorted=()
  for f in "${files[@]}"; do
    v=${f#"$n"-}; v=${v%-*}   # pkgver-pkgrel
    i=${#sorted[@]}
    while (( i > 0 )); do
      pv=${sorted[i-1]#"$n"-}; pv=${pv%-*}
      (( $(vercmp "$pv" "$v") > 0 )) || break
      i=$((i - 1))
    done
    sorted=("${sorted[@]:0:i}" "$f" "${sorted[@]:i}")
  done
  for f in "${sorted[@]:0:${#sorted[@]}-keep}"; do
    rm -f "$f" "$f.sig"
  done
done
ls -l
