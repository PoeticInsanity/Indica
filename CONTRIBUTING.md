# Contributing to Indica

Thank you for helping. This page takes you from an idea to a pull request in six steps, then says what is checked, what
is refused, and what happens to your change. Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md);
[GOVERNANCE.md](GOVERNANCE.md) says who decides what.

You can help without writing code, too: [open a bug report or a feature
request](https://github.com/PoeticInsanity/Indica/issues/new/choose).

**On this page:** [Six steps](#six-steps) · [What is checked](#what-is-checked) · [What is refused](#what-is-refused) ·
[What happens next](#what-happens-next) · [Commits](#commits) · [Code style](#code-style) · [Checks](#checks) ·
[Third-party code](#third-party-code) · [Releases](#releases)

## Six steps

You need [Git](https://git-scm.com/) and an account on [GitHub](https://github.com).

1. **Talk first when it is more than a fix.** For a new feature, a new dependency or a change of structure, open a
   feature request and agree on the approach there before you write the code. A bug fix or a correction in the
   documentation can go straight to a pull request.
2. **Fork.** Press **Fork** on the [repository's page](https://github.com/PoeticInsanity/Indica). Keep **Copy the `main`
   branch only** ticked.
3. **Clone your fork and make a branch**, one per change. These commands leave out `bin/`, a prebuilt package that
   weighs more than everything else and that the build does not need:

   ```bash
   git clone --single-branch --branch main --filter=blob:none --sparse https://github.com/<you>/Indica.git
   cd Indica
   git sparse-checkout set .gitea benchmarks docs engine launcher
   git switch -c fix/library-offline-drive
   ```

   Name the branch after the kind of change, in lowercase English with hyphens: `feat/…`, `fix/…`, `perf/…`,
   `refactor/…`, `docs/…`, `build/…` or `chore/…`.
4. **Make the change**, with the rules on [commits](#commits) and [code style](#code-style). The README lists
   [the tools to install and how to run your build](README.md#build-from-source).
5. **Run the [checks](#checks)** for the parts you touched.
6. **Push the branch and open a pull request** against `main`, then fill in its template:

   ```bash
   git push -u origin fix/library-offline-drive
   ```

## What is checked

GitHub runs no automatic check here: run them on your PC, and say in the pull request which ones you ran and which ones
you could not. A maintainer then reads the change, builds it and looks at five points:

- **One change.** The pull request does what its title says and leaves the rest of the code as it was.
- **Nothing breaks.** The programs build, and what passes on `main` still passes.
- **Someone tried it.** The pull request says how: commands, self-tests, what you compared in the game, on which
  hardware. A performance change gives its measurement: hardware, settings, before and after.
- **It is complete.** Texts are in every language of the launcher, documentation pages in English and French, and a change
  that players or developers will notice has its line under **Unreleased** in [CHANGELOG.md](CHANGELOG.md).
- **Its origin is clear.** You wrote it, or its source and license are recorded as [described below](#third-party-code).

## What is refused

- **Anything from a game**, in any form: files, executables, assets, shader dumps, screenshots, or data extracted from
  them. The [asset policy](engine/docs/asset-policy.md) has the details.
- **What you have no right to share:** proprietary or confidential material, and code with no license or with an
  [incompatible one](#third-party-code).
- **Secrets and personal data:** tokens, passwords, private keys, people's names and addresses.
- **Files over 5 MB:** they slow the forge down for everyone who uses it. What a release needs is attached to it.
- **Mass reformatting, renaming or moving of code**, alone or mixed with a change of behavior.
- **Changes to what a release makes:** version numbers, release notes, `launcher/changelog.json`, the profile in
  `engine/pgo/`, the package in `bin/`, and everything on the `downloads` branch.

## What happens next

1. A maintainer answers in the pull request with questions, changes to make or a decision. Push your corrections to the
   same branch: the pull request follows it.
2. Once the change is accepted, **the maintainer takes it into the next version**. Pull requests are not merged with the
   button: `main` holds the published version, and your change reaches it with the next one. The maintainer may adjust
   it on the way, to fit what else is in that version.
3. The pull request is closed when that version is out, with its number.

Every commit on `main` carries the project's identity, so your name does not appear in the history. To be credited
in `NOTICE`, which ships with Indica, give the handle you want there in the pull request. Your
change is published under the license of the files it touches: GPL-3.0-or-later, or GPL-2.0-or-later in
[`launcher/research/`](launcher/research).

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
- **No trailers:** neither a person's nor a tool's.
- **Identity:** your forge handle, with an address you do not mind making public.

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
  `ru`, `pl` and `zh-CN` (`locales/` and `menu/` in [`launcher/src/launcher/`](launcher/src/launcher)). Where you do not
  write a language, put the English text and name that language in the pull request.
- English text is US English; the build checks it. Texts are short and plain: the label first, never a repeat of the
  title.
- **Players' words.** Frame, FPS, GPU, CPU, VRAM, stutter, freeze, loading, jagged edges, autosave: the usual term of
  each language, never a description of it ("stutter", not "the picture stops for a moment"). A setting or a button
  keeps the name it has on screen.
- A line in [`CHANGELOG.md`](CHANGELOG.md) starts with what changes for the player, then gives the technical detail. A
  figure names the hardware it was measured on, and a change nobody has tried on real hardware says so.
- A documentation change updates the English page and its French twin (`*.fr.md`) in [`launcher/docs/`](launcher/docs).
  These pages ship with the launcher and hold no web address.

## Checks

Run what your change touches. Builds and tests use the release profile, as the release does. If something already fails
on `main` without your change, say so in the pull request: it is not yours to fix. While you work on the engine,
`--profile quick` in place of `--release` is much faster to build; it is for development, never for a release or a
benchmark.

> [!WARNING]
> Never run two engines, two benchmarks, or a benchmark and the game at once on the same graphics card.

### Engine

```powershell
cd engine
cargo build --locked --release -p coroq-engine --bin coroq-engine --bin coroq-watch
cargo test --locked --release -p coroq-base -p coroq-loader -p coroq-engine -p coroq-game
```

Add `-p <crate>` for every other crate you changed (for example `-p coroq-gpu`). Tests that need game files read their
paths from environment variables and skip when they are unset.

`coroq-shader` and `coroq-translator` are the exception for now: some of their test files are not in the repository, so
their tests do not build. For a change to the translator, build the engine and say in the pull request what you compared
in the game.

### Launcher

```powershell
cd launcher
cargo build --locked --release
cargo test --locked --release --bin coroq-cli
python scripts/check_shipped_text.py .
python scripts/check_locale_parity.py .
```

`check_shipped_text.py` reads the documentation and the texts of the launcher, and must report no finding;
`check_locale_parity.py` checks the nine Classic locale groups for key and placeholder parity, valid UTF-8/JSON, no
stale visible names and the F10 achievement keys. For a change that only touches [`launcher/docs/`](launcher/docs),
`check_shipped_text.py` is the only check to run.

### Launcher self-tests

The launcher build makes the desktop app twice: `coroq-desktop.exe`, the one players get, and `coroq-desktop-tests.exe`,
the same program with its test suites (the shipped program leaves them out and `build_desktop.py` verifies that). Each
suite is a `case` of `Checks.Run` in [`launcher/src/launcher/Checks.cs`](launcher/src/launcher/Checks.cs). Run one by
its name, from `launcher\` after the release build:

```powershell
$run = Start-Process target\release\coroq-desktop-tests.exe -ArgumentList '--self-test','releases' -Wait -PassThru
$run.ExitCode
```

`0` is a pass. Run the suites that cover what you changed and every suite you add, one at a time and while you are not
using the PC: some open launcher windows, and some write test files under `%APPDATA%\Indica`.

A test goes in a file whose name holds `Checks` (`UpdateFeedChecks.cs`): the build leaves those files out of the app
players get, and stops if a name or a text of a test is still in it. Code of the app that needs something from its tests
calls a partial method, which is not there in the players' app.

### Packaging and installer

A change to [`launcher/scripts/`](launcher/scripts) or [`launcher/installer/`](launcher/installer) is checked by
building the package and the installer. Part of what they need is not in the repository
(`python launcher\scripts\package_windows.py --help` lists it): say in the pull request what you could build.

## Third-party code

- **Compatible licenses only.** Code that enters an Indica build must be compatible with GPL-3.0-or-later: for example
  MIT, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Apache-2.0, MPL-2.0, LGPL-2.1-or-later, LGPL-3.0, GPL-3.0-or-later. Code
  under GPL-3.0-only makes the builds that contain it GPL-3.0; it needs a maintainer's approval. GPL-2.0-only code,
  code with no license, and non-commercial or source-available licenses are refused.
- **Redistributable binaries** (vendor SDK runtimes, for example) ship only under their redistribution terms, unmodified,
  with their license texts.
- **Record every addition** in the same pull request:
  - the component, version, origin, SPDX license and what was taken in `THIRD_PARTY.md` of the folder it ships with
    (`engine/` or `launcher/`), and its license text under that folder's `licenses/`;
  - code derived from another project in the "Upstream projects" list of `NOTICE` (both `engine/NOTICE` and
    `launcher/NOTICE`), with its authors and license, and the authors' copyright notices kept in the files;
  - vendored sources in [`engine/third-party/`](engine/third-party), as `<name>-<version>/`, unmodified.
- Rust crates come from crates.io through `Cargo.lock`; check the license of the crate and of what it pulls in.

## Releases

A contributor has nothing to do for a release: the maintainers set the version, write its notes, build the package and
publish the files. [Releases and updates](docs/releases.md) describes the steps, the `downloads` branch and what the
launcher checks before it installs an update.
