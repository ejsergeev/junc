<!--
What changes and why, the requirement IDs (F10, F17) or issue it answers,
and how you checked it. See CONTRIBUTING.md.
-->

## What and why


## How it was checked


## Checklist

- [ ] Every commit is signed off (`git commit -s`) and starts with an area
      (`core:`, `daemon:`, `cli:`, `gui:`, `i18n:`, `skill:`, `packaging:`,
      `ci:`, `docs:`), subject at most 72 characters
- [ ] One logical change per commit; regenerated files in their own commit
- [ ] `cargo fmt --all --check` and
      `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] New or changed user-visible text: `cargo xtask i18n extract`, then
      `cargo xtask i18n check`
- [ ] Changed CLI options or help: `cargo xtask man` (`man-check` passes)
- [ ] Changed skill or CLI reference: `cargo xtask skill-check`
- [ ] Docs updated (README, docs/manual.md, docs/dbus.md) if behavior changed
