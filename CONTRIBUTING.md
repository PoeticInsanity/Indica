# Contributing to Indica

Thank you for helping. This guide is the rulebook for every change to this repository: how to propose it, how to write
it, what to check before asking for review, and how a release is made. Everyone taking part follows the
[Code of Conduct](CODE_OF_CONDUCT.md); [GOVERNANCE.md](GOVERNANCE.md) says who decides what.

**On this page:** [Ground rules](#ground-rules) · [Workflow](#workflow) · [Commits](#commits) · [Code style](#code-style) ·
[Checks before a pull request](#checks-before-a-pull-request) · [Pull requests and review](#pull-requests-and-review) ·
[Third-party code](#third-party-code) · [Release process](#release-process)

## Ground rules

1. **Nothing from any game, ever.** No game files, executables, assets, shader dumps, screenshots or data extracted
   from them, in any form: read the [asset policy](engine/docs/asset-policy.md) before your first change. A commit that
   breaks it is removed from history, not reverted.
2. **One engine on the graphics card at a time.** Never run two engines, two benchmarks or a benchmark and the game at
   once on the same card.
3. **Bugs before features.** A known defect in the area you touch is fixed before new work lands there.
4. **Secrets stay out.** Tokens, passwords, private keys and personal data never enter the repository, a log or an issue.
5. **Discuss first.** For anything larger than a fix, open an issue (feature request form) and agree on the approach
   before writing the code.

## Workflow

1. Members with write access push branches to this repository; everyone else forks it.
2. Branch from an up-to-date `main`, one topic per branch, named after the kind of change:

   | Prefix | For |
   | --- | --- |
   | `feat/` | a new feature: `feat/hdr-calibration` |
   | `fix/` | a bug fix: `fix/prep-stall-on-rx7000` |
   | `perf/` | a performance change with its measurement |
   | `refactor/` | a change of structure without a change of behavior |
   | `docs/` | documentation only: `docs/mods-load-order` |
   | `build/`, `chore/` | build scripts, packaging, repository maintenance |

   Names are lowercase, words separated by hyphens, in English.
3. Keep the branch current by rebasing on `main`; do not merge `main` into it.
4. Open a pull request against `main` and fill in its template.

## Commits

Commits follow [Conventional Commits 1.0](https://www.conventionalcommits.org/en/v1.0.0/), in English.

```text
fix(launcher): keep the library when a game folder is offline

The library dropped games whose drive was not mounted at start, so their
settings were rebuilt from defaults on the next launch. Mark them offline
and keep their entries until the folder is back or the player removes it.
```

- **Subject:** `type(scope): summary`, at most 72 characters, imperative mood ("add", not "added"), no final period.
- **Types:** `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `build`, `chore`, `revert`. A breaking change adds `!`
  after the type and a `BREAKING CHANGE:` paragraph in the body.
- **Scopes:** `engine`, `gpu`, `shader`, `hle`, `loader`, `game`, `launcher`, `overlay`, `cli`, `mcp`, `bench`,
  `installer`, `pgo`, `docs`, `repo`. Leave the scope out when none fits.
- **Body:** explains *why* the change is needed and what it affects, wrapped at 72 characters. The diff already shows
  *what* changed. Reference issues as `Fixes #123` or `Refs #123`.
- **One logical change per commit.** Each commit builds.
- **Trailers:** no attribution trailers for tools or generators of any kind. `Co-authored-by:` is used only for a real
  person who co-wrote the change. A `Signed-off-by:` line (`git commit -s`), certifying the
  [Developer Certificate of Origin](https://developercertificate.org/), is welcome and optional.
- **Identity:** commit under your forge handle or the name you use in the community, with an address you control.

## Code style

### Every language

- **Code explains itself.** Names, types and structure carry the meaning; the tree has no explanatory comments, and
  new code adds none. What a user needs to know goes into [`launcher/docs/`](launcher/docs); what a contributor needs
  goes into the pull request and the commit body.
- **Every new file starts with the license header**, in the comment syntax of its language, with the current year.
  This is the header used throughout the tree:

  ```rust
  // Copyright (C) 2026 the Coroq contributors.
  // SPDX-License-Identifier: GPL-3.0-or-later
  ```

  `#` in Python, TOML, YAML and shell scripts (after the `#!` line), `;` in Inno Setup scripts, `<!-- … -->` in XAML.
  Files under [`launcher/research/`](launcher/research) use `SPDX-License-Identifier: GPL-2.0-or-later`, as their
  folder's license says. Vendored third-party files keep their own headers.
- **Formatting basics** are set in [`.editorconfig`](.editorconfig): UTF-8, LF line endings, spaces, a final newline, no
  trailing whitespace. Line endings are normalized by [`.gitattributes`](.gitattributes).
- **Match the file you edit.** Do not reformat code you did not change, and never mix a reformatting with a change of
  behavior.

### Rust

- Edition 2024, 4-space indentation. The engine uses the toolchain pinned in
  [`engine/rust-toolchain.toml`](engine/rust-toolchain.toml); the launcher's minimum is Rust 1.88.
- `rustfmt` and `clippy` come with the pinned toolchain, but the tree has no `rustfmt.toml` and is not formatted by
  `cargo fmt`: do not run it over a whole workspace. Format only the lines you write, in the style around them.
- The engine's lints are set in [`engine/Cargo.toml`](engine/Cargo.toml) (`[workspace.lints]`): your change adds no
  warning to `cargo build` or `cargo clippy`.
- Dependencies are pinned through `Cargo.lock`; every build uses `--locked`. A new dependency is a
  [third-party addition](#third-party-code).

### C# and XAML (desktop app)

- The desktop app is compiled by the .NET Framework 4.8 compiler, which accepts **C# 5** only: no string
  interpolation, `?.`, `nameof`, expression-bodied members or other later syntax.
- As in [`launcher/src/launcher/`](launcher/src/launcher): types sit directly inside `namespace Coroq {`, members are
  indented by 4 spaces, braces open on the same line, arguments are separated by a comma without a space
  (`Path.Combine(home,"settings")`), and members are `internal` unless they must be public. XAML uses 2 spaces.
- Corner radii, colors and glass come from [`launcher/design/tokens.json`](launcher/design/tokens.json) through the
  theme; the build refuses raw rounded rectangles outside the theme files.

### User-facing text

- Every string shown to players exists in the nine languages of the launcher: `en`, `fr`, `es`, `de`, `it`, `pt-BR`,
  `ru`, `pl` and `zh-CN` (`locales/` and `menu/` in [`launcher/src/launcher/`](launcher/src/launcher)).
- English text is US English; the build checks it. Texts are short and plain: the label first, never a repeat of the
  title.
- Release notes and update highlights ([`launcher/RELEASE_NOTES.md`](launcher/RELEASE_NOTES.md),
  [`launcher/changelog.json`](launcher/changelog.json)) are for players, in every language:
  - **Result first.** One sentence, two at most, with a short title when it helps: "Opening F9 or F10 no longer causes a
    stutter of up to 160 ms when the GPU is busy."
  - **Players' words.** Frame, FPS, GPU, CPU, VRAM, stutter, freeze, loading, jagged edges, autosave: the usual term of
    each language, never a description of it ("stutter", not "the picture stops for a moment"). A setting or a button
    keeps the name it has on screen.
  - **No engine internals.** Details of drivers, buffers, queues or threads stay out, unless the player can act on them.
  - **Written, not translated.** Write each language from the facts, as a player would say it, then read it again
    without the English beside it.
  - **Exact.** A figure names the hardware it was measured on, and a change nobody has tried on real hardware says so.

  [`CHANGELOG.md`](CHANGELOG.md) follows the same rules of language and keeps the technical detail.
- A documentation change updates the English page and its French twin (`*.fr.md`) in [`launcher/docs/`](launcher/docs).

## Checks before a pull request

Run what your change touches. Builds and tests use the release profile, as the release does.

### Engine

```powershell
cd engine
cargo build --locked --release -p coroq-engine --bin coroq-engine --bin coroq-watch
cargo test --locked --release -p coroq-base -p coroq-loader -p coroq-engine -p coroq-game
```

Add `-p <crate>` for every other crate you changed (for example `-p coroq-gpu`). Tests that need game files read their
paths from environment variables and skip when they are unset.

`coroq-shader` is the exception for now: some of its test files are not in the repository, so its tests do not build. For a
change to the translator, build the engine and say in the pull request what you compared in the game.

### Launcher

```powershell
cd launcher
cargo build --locked --release
cargo test --locked --release --bin coroq-cli
python scripts/check_shipped_text.py .
```

`check_shipped_text.py` must report no finding beyond those already on `main`.

### Launcher self-tests

The desktop app carries its own test suites. Each suite is a `case` of `Checks.Run` in
[`launcher/src/launcher/Checks.cs`](launcher/src/launcher/Checks.cs). Run one by its name, from `launcher\` after the
release build:

```powershell
$run = Start-Process target\release\coroq-desktop.exe -ArgumentList '--self-test','releases' -Wait -PassThru
$run.ExitCode
```

`0` is a pass. Run the suites that cover what you changed and every suite you add, one at a time and while you are not
using the PC: some open launcher windows, and some write test files under `%APPDATA%\Indica`. A change must not turn a
passing suite into a failing one; the maintainers keep the list of known failures and run every suite before a
release.

### Packaging and installer

A change to [`launcher/scripts/`](launcher/scripts) or [`launcher/installer/`](launcher/installer) is checked by
building the package (`python launcher\scripts\package_windows.py --help` lists what it needs) and the installer.

## Pull requests and review

### Checklist

The [pull request template](.github/PULL_REQUEST_TEMPLATE.md) repeats it. Before you ask for review:

- [ ] The branch is rebased on `main` and named by the convention above.
- [ ] Every commit follows the commit rules, with no tool attribution trailer.
- [ ] The checks for the parts you touched pass, and no self-test that passes on `main` fails.
- [ ] New files carry the license header; no comment was added to code.
- [ ] New or changed texts exist in all nine languages; changed documentation is updated in English and French.
- [ ] Nothing from any game is included, in code, tests, fixtures, logs or screenshots.
- [ ] Third-party code is recorded as described below.
- [ ] User-visible changes are added under **Unreleased** in [CHANGELOG.md](CHANGELOG.md).

### Review rules

- Every pull request needs **one approval from a maintainer** who did not write it. A maintainer's own pull request
  needs another maintainer's approval.
- The author answers every review comment, with a change or a reason. The reviewer resolves the thread.
- A pull request that changes behavior says how it was verified: commands run, suites run, captures when the picture
  changes. A performance claim gives its measurement: hardware, settings, before and after.
- `main` keeps a linear history: pull requests are merged by **squash** (one commit, its message following the commit
  rules) or by **rebase** (when every commit stands on its own). No merge commits.
- The author deletes the branch after the merge.

## Third-party code

- **Compatible licenses only.** Code that enters an Indica build must be compatible with GPL-3.0-or-later: for example
  MIT, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Apache-2.0, MPL-2.0, LGPL-2.1-or-later, LGPL-3.0, GPL-3.0-or-later. Code
  under GPL-3.0-only makes the builds that contain it GPL-3.0; it needs a maintainer's approval. GPL-2.0-only code,
  code with no license, and non-commercial or source-available licenses are refused.
- **Redistributable binaries** (vendor SDK runtimes, for example) ship only under their redistribution terms, unmodified,
  with their license texts.
- **Record every addition** in the same pull request:
  - the component, version, origin, SPDX license and what was taken in `THIRD_PARTY.md` of the folder it ships with
    (`engine/`, `launcher/` or `bin/`), and its license text under that folder's `licenses/`;
  - code derived from another project in the "Upstream projects" list of `NOTICE` (both `engine/NOTICE` and
    `launcher/NOTICE`), with its authors and license, and the authors' copyright notices kept in the files;
  - vendored sources in [`engine/third-party/`](engine/third-party), as `<name>-<version>/`, unmodified.
- Rust crates come from crates.io through `Cargo.lock`; check the license of the crate and of what it pulls in.

## Release process

Indica follows [Semantic Versioning](https://semver.org/). The version lives in `[workspace.package]` of
[`engine/Cargo.toml`](engine/Cargo.toml) and in [`launcher/Cargo.toml`](launcher/Cargo.toml); both always carry the
same number. Pre-releases use `-beta.N` (the beta channel) and `-test.N` (the testers' channel);
releases without a suffix go to the stable channel.

1. **Freeze.** Merge what the release holds; from then on `main` takes only fixes for it.
2. **Version.** Bump both `Cargo.toml` files and their `Cargo.lock`, move the **Unreleased** entries of
   [CHANGELOG.md](CHANGELOG.md) under the new version, and write [`launcher/RELEASE_NOTES.md`](launcher/RELEASE_NOTES.md).
3. **Profile.** Record the PGO profile again on the final code and version (crate versions are part of every symbol),
   then commit `engine/pgo/coroq.profdata`: see [`engine/pgo/README.md`](engine/pgo/README.md).
4. **Build and check.** `bash pgo/build.sh` in `engine\` (its freshness and size gates must pass), the launcher release
   build, every check above and every self-test suite.
5. **Package.** Build the portable package with
   [`launcher/scripts/package_windows.py`](launcher/scripts/package_windows.py), then Indica Setup and the installer
   with [`launcher/scripts/build_setup.py`](launcher/scripts/build_setup.py) and
   [`launcher/installer/build_installer.py`](launcher/installer/build_installer.py). Once a tree is complete,
   `python launcher/scripts/release_tree.py list --tree DIR` writes its `indica-files.json`: every file, and the SHA-256
   of each but the list itself. **Repair** compares an installed copy with it.
6. **Update files.** Build them with `make-update.sh` (in the maintainers' release tools) from the release tree Indica
   Setup was built from, the one that holds `IndicaSetup.exe`: an update from a tree without it removes the uninstaller
   of an installed Indica. It writes `Indica-X.Y.Z-update.zip`, which holds every file of the tree at its path and
   nothing else (exactly the list of its `indica-files.json`), the same file again as `Indica-X.Y.Z-windows-x64.zip` and
   `Indica-windows-x64.zip`, and `SHA256SUMS.txt`, one `<sha256>  <file>` line for each of the others, among them
   `IndicaSetup.exe`, the installer, when given. `--dry-run` shows what it would write.

   `--from <tree or zip of A.B.C>`, given once for each of the last versions players come from, adds a small zip,
   `Indica-X.Y.Z-from-A.B.C.zip`: the files of the tree that A.B.C does not have, or has otherwise, and always
   `indica-files.json`, which is then written beside the zips as well. The script puts each small zip back over A.B.C
   and stops unless the result is exactly the tree. One that saves less than a tenth of the download is left out.
7. **Tag and publish.** Tag the release commit on `main` as `vX.Y.Z` (annotated), then publish the release with
   the release notes. Only the owner's account can create `v*` tags.
8. **Downloads.** `attach-update.sh vX.Y.Z <dir>` pushes the files of step 6 to the `downloads` branch under `vX.Y.Z/`,
   as one commit on top of the branch so that earlier versions stay, then adds them to the release as external
   assets pointing at the `downloads` branch of the Indica repository, at `vX.Y.Z/<file>`. The small zips and
   `indica-files.json` stay on the branch alone: on the release's page, a player could take a small zip for a build.
   `--dry-run` prints every command without running any. Until the files are there, launchers that find the release
   wait quietly and take it at a later check.

### Release layout

```text
downloads branch
  vX.Y.Z/
    SHA256SUMS.txt
    Indica-X.Y.Z-update.zip
    IndicaSetup.exe
    Indica-X.Y.Z-windows-x64.zip
    Indica-windows-x64.zip
    Indica-X.Y.Z-from-A.B.C.zip    one for each of the last versions
    indica-files.json              with at least one of those
```

The three whole zips are one file under three names, so git keeps a single copy of it: the update that the launcher
reads, the portable build of the release, and the portable build under a name that never changes. Every release must
have the last one: the download button of the site and the link in the README ask for
`https://github.com/PoeticInsanity/Indica/releases/latest/download/Indica-windows-x64.zip`.

Updates are trusted through the forge's own permissions: only the owner's account can push the `downloads` branch and
create `v*` tags. Collaborators with write access can create and edit releases and their assets, so the launcher takes
nothing from a release on trust but its tag: it never follows asset links or release text, and the SHA-256 of an
update comes from the branch alone.

The launcher reads releases from the update source configured for Indica (`COROQ_UPDATE_SOURCE`); no source is set by
default, so updates stay off until one is configured. When a source is set, it is read at start, every 10 minutes and
when the launcher's window comes back (at most once a minute). Each channel reads these releases:

| Launcher channel | Forge request | Releases taken |
| --- | --- | --- |
| Stable | `releases/latest` | not marked as pre-release, tag `vX.Y.Z` |
| Beta, or a stable build whose player chose the preview channel | `releases?limit=20` | the above, and pre-releases tagged `vX.Y.Z` |
| Testers | `releases?limit=20` | the above, and pre-releases tagged `vX.Y.Z-test.N` |

The highest release above the running version wins; a tag that is not exactly `vX.Y.Z` or `vX.Y.Z-word.N` is
ignored. From its version alone the launcher builds the addresses it reads, over HTTPS and with redirects kept on the
forge: `raw/branch/downloads/vX.Y.Z/SHA256SUMS.txt`, which must give exactly one SHA-256 for `Indica-X.Y.Z-update.zip`,
then the zip itself, beside it or, when the branch does not hold it, at
`releases/download/vX.Y.Z/Indica-X.Y.Z-update.zip`. The zip is resumed if it was cut and refused over 4 GiB. It must
match that SHA-256, its entries must be exactly the files its `indica-files.json` lists, each a safe relative path, and
installed programs keep their Authenticode publisher. Anything else is refused and nothing is staged. The launcher
keeps the file list it built from the zip beside the staged files; the version kept for **Go back** is checked against
it.

The second address lets the zip be an attachment of the release instead of a file in git. `SHA256SUMS.txt`,
`indica-files.json` and `changelog.json` stay on the branch. Launchers up to 1.2.9 read the branch only.

Most files of a release are already installed, and the small zip spares their download. The launcher looks for one when
`SHA256SUMS.txt` names both `Indica-X.Y.Z-from-A.B.C.zip`, A.B.C being the version that runs, and `indica-files.json`:

1. It reads `indica-files.json` from the branch, checks it against `SHA256SUMS.txt`, and has from it the SHA-256 of
   every file of X.Y.Z.
2. Before it downloads anything else, it reads each installed file that has the same SHA-256 in the installed list and
   in the new one. One that is missing or changed ends the matter: the small zip would not bring it.
3. It takes the small zip from the same two addresses and under the same limits. Each entry must be a file of the list
   and have its SHA-256, and each file of the list that the zip leaves out must be installed with that SHA-256.

What is staged, the file list and the journal are then the same as from the update zip, and the rest of the update does
not know which one was used. A small zip that was cut goes on where it stopped. When the server is busy or does not
answer, the check ends there and the launcher says so, as for the update zip; the next one asks for the small zip again,
and a second miss leaves it aside. In every other case the launcher takes the update zip, in the same check and without
a word to the player; its log says why, and a small zip that was refused is not downloaded again.
`COROQ_SMALL_UPDATES=0` always takes the update zip, as launchers up to 1.3.0 do.

**Repair** reads the same addresses, for the version that runs. It compares the installed files with the SHA-256 in
their `indica-files.json`, or with those the last update recorded, and downloads nothing when they all match. Otherwise
it takes the update zip, never a small one, under the checks above and replaces only the files that differ, among those
the installed list names. A list without SHA-256 shows only missing and empty files, so the zip is then downloaded to
compare the rest.
