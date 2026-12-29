# Contributing to JUNC

JUNC is free software under the GNU General Public License, version 3 or (at
your option) any later version (`GPL-3.0-or-later`). Contributions are accepted
under the same license through the Developer Certificate of Origin (DCO). There
is no CLA: you keep the copyright on what you write.

Before changing code, read [`docs/architecture.md`](docs/architecture.md) and
[`docs/plan.md`](docs/plan.md). The PRD is the source of truth for *what* JUNC
does; `architecture.md` describes *how*; `plan.md` tracks what is done.

## Git rules

These rules apply to every commit. A pull request that breaks them is asked to rewrite its history.

### Sign-off (DCO)

Every commit carries a DCO sign-off line. Use `git commit -s`, which appends
your git identity:

```
Signed-off-by: Your Name <you@example.com>
```

The sign-off certifies the [Developer Certificate of Origin](#developer-certificate-of-origin)
below. CI rejects commits without a sign-off that matches the author.

### One logical change per commit

- One coherent change per commit, for example `core: add graph model`,
  `daemon: tag owned links`, `docs: describe D-Bus API`.
- Never mix unrelated changes, formatting with logic, or generated files with
  hand-written code. Regenerated files (JSON Schema, translation templates,
  screenshots, lock files after a dependency bump) go in their own commit.
- Each commit builds and passes the tests on its own (`git rebase -x` with the
  check command must succeed).

### Commit messages

```
area: imperative subject, at most 72 characters

Body explaining why the change is needed when that is not obvious from the
subject. Wrap at 72 columns. Reference requirements (F10, F17) and issues.

Signed-off-by: Your Name <you@example.com>
```

`area` is one of: `core`, `daemon`, `cli`, `gui`, `i18n`, `skill`, `packaging`,
`ci`, `docs`. Use the area the change belongs to; a change that needs two areas
is usually two commits.

### Branches and pull requests

- `main` is always releasable to the testing channel.
- Work happens on short-lived branches named `<area>/<topic>`, e.g.
  `daemon/relink-backoff`.
- Pull request descriptions follow the same rules as commit messages: what and
  why, requirement IDs, how it was checked.
- Pull requests are merged by fast-forwarding `main` once CI is green (no
  merge button: GitHub's merge, squash and rebase buttons would make GitHub
  the committer). Stacked branches catch up with `git merge`, not force-push.
- Releases are tagged `vMAJOR.MINOR.PATCH` by the maintainer.

## Building and checking

Needs Rust 1.99+, `clang`, `pkgconf` and, for the catalog checks, `gettext`.

```sh
# Arch Linux / Arch Linux ARM
sudo pacman -S --needed base-devel rust clang pkgconf gettext pipewire \
  wireplumber wayland libxkbcommon fontconfig
cargo build --workspace            # juncd, junc, junc-gui
```

Before you open a pull request, run what CI runs on every commit:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo build -p juncd               # some tests start the real daemon
cargo test --workspace --no-fail-fast
cargo xtask i18n check             # catalogs against the templates
cargo xtask man-check              # packaging/man/junc.1 matches the CLI
cargo xtask skill-check            # skill/junc/reference.md matches the CLI
```

`scripts/ci/check.sh` is the full per-PR set (GUI scenarios, accessibility
checks, dependency audit, release size budget); CI runs its parts (`lint`,
`test`, `release`) next to each other, each in an Arch Linux container, and
`check.sh lint` runs one of them. Generated files are refreshed with `cargo
xtask i18n extract` (translation templates), `cargo xtask man` (the `junc` man
page) and `cargo xtask skill-ref` (the skill's CLI reference); commit them on
their own.

## Translations

JUNC speaks 46 languages. English is the source; the other 45 catalogs were
drafted by a machine, and nobody has read most of them yet. Corrections from
people who speak the language are the most useful contribution there is.

Where the text lives:

- `po/gui/<lang>.po`: the desktop app and the tray;
- `po/cli/<lang>.po`: `junc`, and the notices juncd shows;
- `po/gui/junc-gui.pot`, `po/cli/junc.pot`: the English templates.
  Never edit them by hand: `cargo xtask i18n extract` writes them.

Every catalog's header says whether a person has reviewed it:

```
"X-Junc-Machine-Drafted: yes\n"
```

### Reviewing a catalog

1. Read the whole catalog, not only the line you came for, preferably next to
   the running app (Settings → Language) so you see each text in place.
2. Fix what is wrong, clumsy or too long. Keep every placeholder (`{name}`,
   `{0}`, `{n}`) exactly as in the English text; their order may change.
   Plural entries need every form the header's `Plural-Forms` asks for.
3. Keep the app's own words consistent. "Junction" stays "Junction" in
   every language, like a name. Input, Listen, Cable, Bus and the like get
   one term in your language, used everywhere: look at how the catalog
   already says them before you choose. Everything else takes the
   desktop's usual words.
4. When you have read every entry, set the header to
   `X-Junc-Machine-Drafted: no` and put yourself in `Last-Translator`.
   `no` means a person who speaks the language has read the whole catalog;
   a partial pass keeps `yes`.
5. One commit per language, area `i18n`, for example
   `i18n: review the German catalogs`, signed off as usual.

Once a catalog says `no`, changes to it need a review by someone who speaks
the language: the author of the change, if they do, says so in the pull
request; otherwise the maintainer asks for a second reader before merging.
A new English text lands in every catalog untranslated (an empty `msgstr`
shows English), and a reviewed catalog stays `no`: the new entry is simply
waiting for its translation.

`cargo xtask i18n check` fails on a malformed catalog, a missing entry, a
placeholder that differs from the English or a header without
`X-Junc-Machine-Drafted`; it never fails on an untranslated entry. Do not run
`msgmerge` over the catalogs: it reformats whole files. Add new entries in
place, keeping the file's layout.

You can also report a bad text without touching any file: use the
"Translation fix" issue form.

## Reporting bugs

Use **Copy bug report…** in Settings, or `junc doctor --bug-report`, and paste
the result into the "Bug report" issue form. It holds versions, the routing
graph, the checks, your config and juncd's recent log, with user and host
names, home paths and hardware addresses replaced. Never audio. Read it
before you paste it.

Security problems: report them privately on the repository's
[Security tab](https://github.com/ejsergeev/junc/security), not in an issue.

## Code of conduct

Everyone taking part in JUNC follows the [code of conduct](CODE_OF_CONDUCT.md)
(Contributor Covenant 2.1). Report a breach privately on the
[Security tab](https://github.com/ejsergeev/junc/security) or with GitHub's
"Report content".

## Developer Certificate of Origin

```
Developer Certificate of Origin
Version 1.1

Copyright (C) 2004, 2006 The Linux Foundation and its contributors.

Everyone is permitted to copy and distribute verbatim copies of this
license document, but changing it is not allowed.


Developer's Certificate of Origin 1.1

By making a contribution to this project, I certify that:

(a) The contribution was created in whole or in part by me and I
    have the right to submit it under the open source license
    indicated in the file; or

(b) The contribution is based upon previous work that, to the best
    of my knowledge, is covered under an appropriate open source
    license and I have the right under that license to submit that
    work with modifications, whether created in whole or in part
    by me, under the same open source license (unless I am
    permitted to submit under a different license), as indicated
    in the file; or

(c) The contribution was provided directly to me by some other
    person who certified (a), (b) or (c) and I have not modified
    it.

(d) I understand and agree that this project and the contribution
    are public and that a record of the contribution (including all
    personal information I submit with it, including my sign-off) is
    maintained indefinitely and may be redistributed consistent with
    this project or the open source license(s) involved.
```
