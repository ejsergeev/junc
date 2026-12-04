# Snapshot fonts

`JetBrainsMonoNerdFont-JuncSubset.ttf` is a subset of JetBrains Mono Nerd
Font 3.5.1 (`ttf-jetbrains-mono-nerd-basic`), licensed under the SIL Open
Font License 1.1 (`OFL.txt`; Nerd Fonts reserve no font name). It holds
Latin (with Romanian and Vietnamese), Greek, Cyrillic, the punctuation
and arrows JUNC uses and the icons of `ui/`. GUI snapshots (feature
`scenarios`) render with it and the subsets below only, never the
system's fonts, so they are the same on every machine. The app itself uses the
system font fontconfig names. Rebuild with `scripts/gui/subset-font.sh`.

The other scripts of the 46 languages come from Noto, licensed under
the SIL Open Font License 1.1, with no reserved font name. Each subset
holds the characters its GUI catalog uses and the language names of the
picker (every language shows them); `snapshot.rs` makes each the
fallback for its scripts, and `tests/fonts.rs` fails when a catalog
uses a character none of the fonts draws.

- `NotoSansCJKjp-`, `kr-`, `sc-`, `tc-JuncSubset.otf`: Noto Sans CJK
  JP, KR, SC and TC (Regular, `noto-fonts-cjk` 20240730,
  `NotoSansCJK-OFL.txt`), for `ja`, `ko`, `zh_CN` and `zh_TW`. Japanese
  comes first for Han and for common characters JetBrains Mono lacks
  (the Uzbek ʻ).
- `NotoSansBengali-`, `Devanagari-`, `Sinhala-`, `Tamil-`,
  `Thai-JuncSubset.ttf`: Noto Sans (`noto-fonts` 2026.10.01,
  `Noto-OFL.txt`), for `bn`, `hi`, `si`, `ta` and `th`, with their whole
  Unicode block: shaping composes characters the text does not hold.

`scripts/gui/subset-font.sh` rebuilds all of them.
