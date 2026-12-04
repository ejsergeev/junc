#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Rebuild the fonts GUI snapshots render with (crates/junc-gui/fonts/): a
# subset of JetBrains Mono Nerd Font (OFL-1.1, no reserved font name) with
# Latin (with Romanian and Vietnamese), Greek and Cyrillic (the language picker names languages in their
# own script), the punctuation and arrows JUNC uses, and the Nerd Font icons in
# ui/. Snapshots use only this font, so they look the same on every
# machine. Run it after adding an icon; commit the font on its own.
# usage: scripts/gui/subset-font.sh   (needs pyftsubset from fonttools)
set -euo pipefail
cd "$(dirname "$0")/../.."
src=${JUNC_FONT_SOURCE:-/usr/share/fonts/TTF/JetBrainsMonoNerdFont-Regular.ttf}
out=crates/junc-gui/fonts/JetBrainsMonoNerdFont-JuncSubset.ttf
pyft=${PYFTSUBSET:-pyftsubset}
# Nerd Font icons still used in ui/ and src/ (the design's outline icons
# are drawn as paths, so there may be none), plus the Spec's speaker and
# HDMI glyphs.
icons=$({ grep -rohE '\\u\{f[0-9a-f]{4,5}\}' crates/junc-gui/ui crates/junc-gui/src || true; } | sed -E 's/\\u\{(.*)\}/U+\1/' | sort -u | tr '\n' ',')
"$pyft" "$src" --output-file="$out" --layout-features='*' --no-hinting \
  --unicodes="U+0020-007E,U+00A0-024F,U+02B0-02FF,U+0370-03FF,U+0400-04FF,U+1E00-1EFF,U+2010-2027,U+2030-205E,U+2190-21FF,U+2212,U+2260-2265,U+25A0-25FF,U+27E6-27E7,${icons}U+F04C3,U+F087F"
ls -l "$out"

# The other scripts of the 46 languages, from Noto (OFL-1.1): for each,
# only the characters its GUI catalog uses and the language names of the
# picker (Omarchy's registry), which every language shows. The CJK
# fonts come from one collection, by face: JP 0, KR 1, SC 2, TC 3. The
# Brahmic scripts and Thai keep their whole block: shaping composes
# characters the text does not hold (Thai ำ draws as ํ and า).
# Japanese is also the fallback for common characters JetBrains Mono
# lacks (the Uzbek ʻ and ʼ). snapshot.rs registers each for its script.
cjk_src=${JUNC_CJK_FONT_SOURCE:-/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc}
noto=${JUNC_NOTO_DIR:-/usr/share/fonts/noto}
names=$(grep -oE '"name": *"[^"]*"' crates/junc-l10n/data/omarchy-locales.json | sed -E 's/.*"([^"]*)"$/\1/' | tr -d '\n')
catalog() { grep -h '^msgstr' "po/gui/$1.po" | sed -E 's/^msgstr(\[[0-9]+\])? "(.*)"$/\2/' | tr -d '\n'; }
subset() { # source face out text [whole block]
  "$pyft" "$1" --font-number="$2" --output-file="crates/junc-gui/fonts/$3" --layout-features='*' \
    --no-hinting --text="$4$names" --unicodes="U+0020-007E${5:+,$5}"
  ls -l "crates/junc-gui/fonts/$3"
}
subset "$cjk_src" 0 NotoSansCJKjp-JuncSubset.otf "$(catalog ja)、・「」（）ʻʼ"
subset "$cjk_src" 1 NotoSansCJKkr-JuncSubset.otf "$(catalog ko)"
subset "$cjk_src" 2 NotoSansCJKsc-JuncSubset.otf "$(catalog zh_CN)、，：（）"
subset "$cjk_src" 3 NotoSansCJKtc-JuncSubset.otf "$(catalog zh_TW)、，：（）"
subset "$noto/NotoSansBengali-Regular.ttf" 0 NotoSansBengali-JuncSubset.ttf "$(catalog bn)" U+0964-0965,U+0980-09FF,U+200C-200D,U+25CC
subset "$noto/NotoSansDevanagari-Regular.ttf" 0 NotoSansDevanagari-JuncSubset.ttf "$(catalog hi)" U+0900-097F,U+200C-200D,U+25CC
subset "$noto/NotoSansSinhala-Regular.ttf" 0 NotoSansSinhala-JuncSubset.ttf "$(catalog si)" U+0D80-0DFF,U+200C-200D,U+25CC
subset "$noto/NotoSansTamil-Regular.ttf" 0 NotoSansTamil-JuncSubset.ttf "$(catalog ta)" U+0B80-0BFF,U+200C-200D,U+25CC
subset "$noto/NotoSansThai-Regular.ttf" 0 NotoSansThai-JuncSubset.ttf "$(catalog th)" U+0E00-0E7F,U+25CC
