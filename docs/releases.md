# Releases and updates

How a version of Indica is numbered, made and published, and what the launcher checks before it installs one. A player
needs none of this: updates are in the launcher, under **Settings › Updates**.

**On this page:** [Versions and channels](#versions-and-channels) · [Making a release](#making-a-release) ·
[The downloads branch](#the-downloads-branch) · [Withdrawing a release](#withdrawing-a-release) ·
[How the launcher updates](#how-the-launcher-updates) · [Where the zips come from](#where-the-zips-come-from) ·
[The copy on GitHub](#the-copy-on-github) · [Small updates](#small-updates) · [Repair](#repair)

## Versions and channels

Indica follows [Semantic Versioning](https://semver.org/). Release candidates, such as 0.3.0 RC.2 (`0.3.0-rc.2`), are
pre-releases. Indica 0.3.0 RC.2 is based on Coroq 1.5.0 (canonical Radicle project
https://oak.radicle.garden/z4UZCHMaBaq3yLXwHoG1q5DXVQL5U; upstream GitHub copy https://github.com/EternalEXE/coroq);
upstream copyright, licence, trademark terms and release history are preserved. The version lives in `[workspace.package]` of
[`engine/Cargo.toml`](../engine/Cargo.toml) and in [`launcher/Cargo.toml`](../launcher/Cargo.toml); both always carry the
same number. Releases without a suffix go to the stable channel. Pre-releases use `-beta.N` (the beta channel) and
`-test.N` (the testers' channel).

Each published version is a `vX.Y.Z` tag on `main`, with its notes on the
[Releases page](https://github.com/PoeticInsanity/Indica/releases).

## Making a release

1. **Freeze.** Take in what the release holds; from then on, only fixes for it.
2. **Version.** Bump both `Cargo.toml` files and their `Cargo.lock`, move the **Unreleased** entries of
   [CHANGELOG.md](../CHANGELOG.md) under the new version, and write
   [`launcher/RELEASE_NOTES.md`](../launcher/RELEASE_NOTES.md).
3. **Profile.** Record the PGO profile again on the final code and version (crate versions are part of every symbol),
   then commit `engine/pgo/coroq.profdata`: see [`engine/pgo/README.md`](../engine/pgo/README.md).
4. **Build and check.** `bash pgo/build.sh` in `engine\` (its freshness and size gates must pass), the launcher release
   build, every [check](../CONTRIBUTING.md#checks) and every self-test suite.
5. **Package.** Build the portable package with
   [`launcher/scripts/package_windows.py`](../launcher/scripts/package_windows.py), then Indica Setup and the installer
   with [`launcher/scripts/build_setup.py`](../launcher/scripts/build_setup.py) and
   [`launcher/installer/build_installer.py`](../launcher/installer/build_installer.py). Once a tree is complete,
   `python launcher/scripts/release_tree.py list --tree DIR` writes its `indica-files.json`: every file, and the SHA-256
   of each but the list itself.
6. **Update files.** Make the files of the [`downloads` branch](#the-downloads-branch) from the tree Indica Setup was
   built from, the one that holds `IndicaSetup.exe`: an update from a tree without it removes the uninstaller of an
   installed Indica.
7. **Tag and files.** Tag the release commit on `main` as `vX.Y.Z`: only the owner's account can create `v*` tags. Then
   put the files on the `downloads` branch and on the [GitHub releases page](https://github.com/PoeticInsanity/Indica/releases). They come before the release, because
   launchers ask for them as soon as they see it. One that does not find them waits quietly and takes them later.
8. **Publish.** Make the forge release as a draft with its notes, attach the installer and the portable build to it,
   then publish it: nobody sees a page without its files. GitHub takes release assets over 2 GiB only in parts; each file of this project is far below that.

## The `downloads` branch

This branch holds the files of the releases and no source code. The launcher reads it to update itself, so it is never
edited by hand: no commit, no pull request. It keeps the files of recent versions only; the notes of every version stay
on the Releases page.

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

- **`Indica-X.Y.Z-update.zip`** holds every file of the release at its path and nothing else: exactly the list of its
  `indica-files.json`. The two `windows-x64` zips are the same file under other names: the portable build of the release,
  and the portable build under a name that never changes. Git keeps a single copy of the three.
- **`SHA256SUMS.txt`** gives one `<sha256>  <file>` line for each of the other files.
- **`Indica-X.Y.Z-from-A.B.C.zip`** is a small update: the files of X.Y.Z that A.B.C does not have, or has otherwise, and
  always `indica-files.json`. Before it is published, it is put back over A.B.C, and the result must be exactly X.Y.Z.
  One that saves less than a tenth of the download is left out.

When many players are expected, `Indica-X.Y.Z-update.zip` joins the branch some time after the release, so that the forge
gives the small updates first. `SHA256SUMS.txt` names it from the start. Launchers after 1.4.2 find it on GitHub. An
older one that has no small update says that the version is announced and that its files are not online yet, then takes
it at a later check. Neither the branch nor the release may send the launcher to another site for an update: launchers up
to 1.4.2 refuse it, and tell the player that the update was refused.

The release's page holds, as attachments, the installer and the portable build under its two names. For launchers from
1.5.0 on, it also holds the small updates, as `launcher-update-A.B.C-to-X.Y.Z.zip`: a player does not take that name for
a build. An attachment is never called `Indica-X.Y.Z-update.zip` or `Indica-X.Y.Z-from-A.B.C.zip`: launchers up to 1.4.2
ask the page for these names when the branch does not have them, and the forge serves attachments from another site.

The links that always give the latest release are
`https://github.com/PoeticInsanity/Indica/releases/latest/download/IndicaSetup.exe` and
`https://github.com/PoeticInsanity/Indica/releases/latest/download/Indica-windows-x64.zip`: every release must have both.

## Withdrawing a release

A release with a serious fault is withdrawn by marking it as a pre-release on the GitHub releases page (or replacing the
latest release with the version before it). `releases/latest` then gives the version before it, and stable launchers no
longer offer the withdrawn one; publishing it as a release again offers it again.

This does not take the version back from anyone. A launcher that already downloaded it still installs it at its next
restart, the preview channel still offers it, and those who run it stay on it until a higher version is out.

## How the launcher updates

Updates are trusted through the forge's own permissions: only the owner's account can push the `downloads` branch and
create `v*` tags. Collaborators with write access can create and edit releases and their assets, so the launcher takes
nothing from a release on trust but its tag: it never follows asset links or release text, and the SHA-256 of an
update comes from the branch alone.

The launcher reads the releases of the Indica repository at start, every 10 minutes and when its window comes back (at
most once a minute). When the forge gets too many requests (HTTP 429 or 503), the next check comes
ten minutes later, even if the window comes back before, and the launcher gives its time. When the answer names a time
with `Retry-After`, the launcher sends the forge nothing before it, not even from **Check now**; it waits twelve hours
at most. What it takes depends on its channel:

- **Stable** asks for `releases/latest` and takes a release tagged `vX.Y.Z` that is not marked as a pre-release.
- **Release candidates**, on the release-candidate channel, ask for `releases?limit=20` and take only tags of the form
  `vX.Y.Z-rc.N` (with optional `vX.Y.Z` stable releases); other pre-release suffixes such as beta, alpha or test are
  refused.

The highest release above the running version wins; a tag that is not exactly `vX.Y.Z` or `vX.Y.Z-rc.N` is ignored for
the stable and release-candidate channels.
From its version alone the launcher builds the addresses it reads, over HTTPS and with redirects kept on the forge:
`raw/branch/downloads/vX.Y.Z/SHA256SUMS.txt`, which must give exactly one SHA-256 for `Indica-X.Y.Z-update.zip`, then the
zip itself, from [two faster places](#where-the-zips-come-from) first, then beside that file or, when the branch does
not hold it, at `releases/download/vX.Y.Z/Indica-X.Y.Z-update.zip`. The zip is refused over 4 GiB. It must match that
SHA-256, its entries must be exactly the files its `indica-files.json` lists, each a safe relative path, and installed
programs keep their Authenticode publisher. Anything else is refused and nothing is staged. The launcher keeps the file
list it built from the zip beside the staged files; the version kept for **Go back** is checked against it.

A download may take as long as it needs, and one that was cut goes on where it stopped. The launcher asks again in the
same check after 5, 15 and 45 seconds, counts anew each time 1 MiB more has come, and otherwise goes on at the next
check. It does the same for a download the player asked for while automatic ones are off.

On the release's page, `Indica-X.Y.Z-update.zip` may be an external asset that leads back to the branch. `SHA256SUMS.txt`,
`indica-files.json` and `changelog.json` stay on the branch. Launchers up to 1.2.9 read the branch only.

## Where the zips come from

The branch is slow when many players download at once. Launchers after 1.4.2 ask two faster places first, for the zips
and nothing else: which version is the latest, its SHA-256, its file list and its notes come from the forge's releases
and branch alone. Neither place can therefore make a launcher install anything else.

1. **The files of the release's page**, on GitHub. The whole update is there as
   `releases/download/vX.Y.Z/Indica-windows-x64.zip`, which is the same file, and a small one as
   `releases/download/vX.Y.Z/launcher-update-A.B.C-to-X.Y.Z.zip`. The forge sends to its storage, whose address is its
   own choice: the launcher follows it to any site over HTTPS, in two steps at most, for these files alone.
2. **A configured mirror.** Indica's `COROQ_UPDATE_MIRROR` is empty by default, so no second place is asked unless one
   is configured. When configured, a mirror serves `releases/download/vX.Y.Z/Indica-X.Y.Z-update.zip` and
   `releases/download/updates/Indica-X.Y.Z-from-A.B.C.zip`, with redirects kept to the configured host only.

The requests go over HTTPS and carry no account, cookie or token. The next place, and in the end the branch, goes on in
the same check, at the same byte, when a place

- answers anything but the file, sends where the launcher does not go, or does not answer within 15 seconds;
- gives nothing for 30 seconds, or less than 1 MiB in 30 seconds;
- was cut before it gave 1 MiB. After more than that, the first place is asked again.

After two minutes on the branch, then four, then eight and so on, the launcher asks both places again, and goes back to
them when one has a file of the same size. A zip that does not match its SHA-256 once one of them gave all or part of
it is thrown away and downloaded again from the start, in the same check and without the place that gave it: from
GitHub, then from the branch alone. The update is refused only when the branch's own file is wrong. The launcher's log
says where the zip came from, and why a place was left aside.

`COROQ_UPDATE_ATTACHED=0` leaves out the files of the release's page, and `COROQ_UPDATE_MIRROR=0` leaves out GitHub.
Another address in `COROQ_UPDATE_MIRROR` names another copy. When `COROQ_UPDATE_SOURCE` names another forge, only the
places these two name are asked, with `COROQ_UPDATE_ATTACHED=1` for the files of its pages.

## Upstream Coroq

Indica is derived from Coroq 1.5.0, canonical Radicle project
[z4UZCHMaBaq3yLXwHoG1q5DXVQL5U](https://oak.radicle.garden/z4UZCHMaBaq3yLXwHoG1q5DXVQL5U) (upstream GitHub copy:
[github.com/EternalEXE/coroq](https://github.com/EternalEXE/coroq)). Indica keeps the upstream Coroq copyright, GPL-3.0
licence, section 7(e) terms, credits and third-party notices in `NOTICE`, `THIRD_PARTY.md`, `CHANGELOG.md` and the older
sections of `launcher/RELEASE_NOTES.md`.

## Small updates

Most files of a release are already installed, and the small update spares their download. The launcher looks for one
when `SHA256SUMS.txt` names both `Indica-X.Y.Z-from-A.B.C.zip`, A.B.C being the version that runs, and
`indica-files.json`:

1. It reads `indica-files.json` from the branch, checks it against `SHA256SUMS.txt`, and has from it the SHA-256 of
   every file of X.Y.Z.
2. Before it downloads anything else, it reads each installed file that has the same SHA-256 in the installed list and
   in the new one. One that is missing or changed ends the matter: the small update would not bring it.
3. It takes the small update from the same places and under the same limits. Each entry must be a file of the list and
   have its SHA-256, and each file of the list that the zip leaves out must be installed with that SHA-256.

What is staged, the file list and the journal are then the same as from the whole update, and the rest of the update does
not know which one was used. A small update that was cut goes on where it stopped. When the server is in trouble or
does not answer, the check ends there and the launcher says so, as for the whole update; the next ones ask for the small
update again. It is left aside at the sixth check in a row that brings nothing of it, about an hour later, and what is
already here of it is kept. HTTP 429 and 503 never do that: the whole update would only ask more of a forge in high
demand. In every other case the launcher takes the whole update, in the same check and without a word to the player; its
log says why, and a small update that was refused is not downloaded again.
`COROQ_SMALL_UPDATES=0` always takes the whole update, as launchers up to 1.3.0 do.

## Repair

**Repair** reads the same addresses, for the version that runs. It compares the installed files with the SHA-256 in
their `indica-files.json`, or with those the last update recorded, and downloads nothing when they all match. Otherwise
it takes the whole update, never a small one, under the checks above and replaces only the files that differ, among those
the installed list names. A list without SHA-256 shows only missing and empty files, so the zip is then downloaded to
compare the rest.
