# Releases and updates

How a version of Coroq is numbered, made and published, and what the launcher checks before it installs one. A player
needs none of this: updates are in the launcher, under **Settings › Updates**.

**On this page:** [Versions and channels](#versions-and-channels) · [Making a release](#making-a-release) ·
[The files of a release](#the-files-of-a-release) · [The downloads branch](#the-downloads-branch) ·
[Withdrawing a release](#withdrawing-a-release) · [How the launcher updates](#how-the-launcher-updates) ·
[Where the zips come from](#where-the-zips-come-from) · [Copies of the releases](#copies-of-the-releases) ·
[Small updates](#small-updates) · [Repair](#repair)

## Versions and channels

Coroq follows [Semantic Versioning](https://semver.org/). The version lives in `[workspace.package]` of
[`engine/Cargo.toml`](../engine/Cargo.toml) and in [`launcher/Cargo.toml`](../launcher/Cargo.toml); both always carry the
same number. Releases without a suffix go to the stable channel. Pre-releases use `-beta.N` (the beta channel) and
`-test.N` (the testers' channel).

Each published version is a `vX.Y.Z` tag on `main`, with its notes on the
[Releases page](https://git.gtahub.st/InternalEXE/coroq/releases).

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
   [`launcher/scripts/package_windows.py`](../launcher/scripts/package_windows.py), then Coroq Setup and the installer
   with [`launcher/scripts/build_setup.py`](../launcher/scripts/build_setup.py) and
   [`launcher/installer/build_installer.py`](../launcher/installer/build_installer.py). Once a tree is complete,
   `python launcher/scripts/release_tree.py list --tree DIR` writes its `coroq-files.json`: every file, and the SHA-256
   of each but the list itself.
6. **Update files.** Make the [update files](#the-files-of-a-release) from the tree Coroq Setup was built from, the one
   that holds `CoroqSetup.exe`: an update from a tree without it removes the uninstaller of an installed Coroq.
7. **Tag and branch.** Tag the release commit on `main` as `vX.Y.Z`: only the owner's account can create `v*` tags. Then
   put the few files launchers read there on the [`downloads` branch](#the-downloads-branch), beside those of the version
   before. They come before the release, because launchers ask for them as soon as they see it. One that does not find
   them waits quietly and takes them later.
8. **Publish.** Make the forge release as a draft with its notes, attach every large file to it, then publish it: nobody
   sees a page without its files. The forge takes files over 95 MiB [in parts](https://git.gtahub.st/_gt/bigupload/).
9. **Tidy the branch.** Once the page is out and its files were read back, make the `downloads` branch again as one
   commit, with the archives of this version alone.

## The files of a release

Large files are attached to the release, never committed: the forge serves attachments from its storage, at full speed,
while an archive in a repository slows the whole forge down. No commit brings a file over 5 MB to `main` or
`downloads`, except the package in `bin/`, the PGO profile and the small updates described below.

| File | On the release's page | On the `downloads` branch |
| --- | --- | --- |
| Installer | `CoroqSetup.exe` | |
| Portable build | `Coroq-X.Y.Z-windows-x64.zip`, `Coroq-windows-x64.zip` | |
| Small updates, for launchers from 1.5.0 on | `launcher-update-A.B.C-to-X.Y.Z.zip` | |
| Small updates, for launchers from 1.3.1 to 1.4.2 | | `Coroq-X.Y.Z-from-A.B.C.zip` |
| Checksums and notes | links to the branch | `SHA256SUMS.txt`, `changelog.json` |
| File list | | `coroq-files.json` |

- **The portable build** is also the whole update: it holds every file of the release at its path and nothing else,
  exactly the list of its `coroq-files.json`. Its second name never changes.
- **A small update** holds the files of X.Y.Z that A.B.C does not have, or has otherwise, and always `coroq-files.json`.
  Before it is published, it is put back over A.B.C, and the result must be exactly X.Y.Z. One that saves less than a
  tenth of the download is left out. On the page it has a name that a player does not take for a build.
- **`SHA256SUMS.txt`** gives one `<sha256>  <file>` line for each file. It names the whole update
  `Coroq-X.Y.Z-update.zip` and the small ones `Coroq-X.Y.Z-from-A.B.C.zip`, wherever they are.

An attachment never has one of these last two names. Launchers up to 1.4.2 ask the page for them when the branch does
not have them, and refuse a file that comes from another site, as attachments do: the player would read that the update
was refused. Without such an attachment, they say that the version is announced and that its files are not online yet.

The links that always give the latest release are
`https://git.gtahub.st/InternalEXE/coroq/releases/download/latest/CoroqSetup.exe` and
`https://git.gtahub.st/InternalEXE/coroq/releases/download/latest/Coroq-windows-x64.zip`: every release must have both.

## The `downloads` branch

This branch holds what the launcher reads there to update itself, and no source code. It is never edited by hand: no
commit, no pull request.

```text
downloads branch
  vX.Y.Z/                         the latest version
    SHA256SUMS.txt
    coroq-files.json
    changelog.json
    Coroq-X.Y.Z-from-A.B.C.zip    one for each version from 1.3.1 to 1.4.2
  vA.B.C/                         each version before it
    SHA256SUMS.txt
    coroq-files.json
    changelog.json
```

Each release makes the branch again as a single commit, so its history does not grow. The three texts of a former
version stay: a launcher that still runs it repairs itself from them. Its archives go.

Launchers up to 1.4.2 take an update from this branch and nowhere else, and only a small one is there for them. A player
who has 1.3.0 or an older version, or who changed a file of Coroq before 1.5.0, installs the new version with
`CoroqSetup.exe`: saves and settings stay.

On a day the attachments cannot be reached, the small updates of the page can join the branch, where launchers from
1.5.0 on look next.

## Withdrawing a release

A release with a serious fault is withdrawn by marking it as a pre-release on the forge:

```sh
tea releases edit --login NAME --repo InternalEXE/coroq --prerelease true vX.Y.Z
```

`releases/latest` then gives the version before it, and stable launchers no longer offer the withdrawn one.
`--prerelease false` offers it again.

This does not take the version back from anyone. A launcher that already downloaded it still installs it at its next
restart, the preview channel still offers it, and those who run it stay on it until a higher version is out. Launchers up
to 1.4.2 take the version before only once its small updates are back on the `downloads` branch.

## How the launcher updates

Updates are trusted through the forge's own permissions: only the owner's account can push the `downloads` branch and
create `v*` tags. Collaborators with write access can create and edit releases and their assets, so the launcher takes
nothing from a release on trust but its tag: it never follows asset links or release text, and the SHA-256 of an
update comes from the branch alone.

The launcher reads the releases of `InternalEXE/coroq` on `git.gtahub.st` at start, every 10 minutes and when its
window comes back (at most once a minute). When the forge gets too many requests (HTTP 429 or 503), the next check comes
ten minutes later, even if the window comes back before, and the launcher gives its time. When the answer names a time
with `Retry-After`, the launcher sends the forge nothing before it, not even from **Check now**; it waits twelve hours
at most. What it takes depends on its channel:

- **Stable** asks for `releases/latest` and takes a release tagged `vX.Y.Z` that is not marked as a pre-release.
- **Beta**, or a stable build whose player chose the preview channel, asks for `releases?limit=20` and also takes the
  pre-releases tagged `vX.Y.Z`.
- **Testers** ask for `releases?limit=20` and also take the pre-releases tagged with a suffix, such as `vX.Y.Z-test.N`.

The highest release above the running version wins; a tag that is not exactly `vX.Y.Z` or `vX.Y.Z-word.N` is ignored.
From its version alone the launcher builds the addresses it reads, over HTTPS and with redirects kept on the forge:
`raw/branch/downloads/vX.Y.Z/SHA256SUMS.txt`, which must give exactly one SHA-256 for `Coroq-X.Y.Z-update.zip`, then the
zip itself, from [the release's page](#where-the-zips-come-from) first, then beside that file or, when the branch does
not hold it, at `releases/download/vX.Y.Z/Coroq-X.Y.Z-update.zip`, where a release no longer puts anything. The zip is refused over 4 GiB. It must match that
SHA-256, its entries must be exactly the files its `coroq-files.json` lists, each a safe relative path, and installed
programs keep their Authenticode publisher. Anything else is refused and nothing is staged. The launcher keeps the file
list it built from the zip beside the staged files; the version kept for **Go back** is checked against it.

A download may take as long as it needs, and one that was cut goes on where it stopped. The launcher asks again in the
same check after 5, 15 and 45 seconds, counts anew each time 1 MiB more has come, and otherwise goes on at the next
check. It does the same for a download the player asked for while automatic ones are off.

`SHA256SUMS.txt`, `coroq-files.json` and `changelog.json` come from the branch alone. Launchers up to 1.2.9 read nothing
else than the branch.

## Where the zips come from

Launchers after 1.4.2 take the zips, and nothing else, from **the files of the release's page**, on the forge. The whole update is there as
`releases/download/vX.Y.Z/Coroq-windows-x64.zip`, which is the same file, and a small one as
`releases/download/vX.Y.Z/launcher-update-A.B.C-to-X.Y.Z.zip`. The forge sends to its storage, whose address is its own
choice: the launcher follows it to any site over HTTPS, in two steps at most, for these files alone.

Which version is the latest, its SHA-256, its file list and its notes come from the forge's releases and branch alone.
The place that gives the zip can therefore never make a launcher install anything else.

The requests go over HTTPS and carry no account, cookie or token. The launcher turns to the branch in the same check, at
the same byte, when the page

- answers anything but the file, sends where the launcher does not go, or does not answer within 15 seconds;
- gives nothing for 30 seconds, or less than 1 MiB in 30 seconds;
- was cut before it gave 1 MiB. After more than that, the page is asked again.

After two minutes on the branch, then four, then eight and so on, the launcher asks the page again, and goes back to it
when it has a file of the same size. A zip that does not match its SHA-256 once the page gave all or part of it is
thrown away and downloaded again from the start, in the same check, from the branch alone. The update is refused only
when the branch's own file is wrong. The launcher's log says where the zip came from, and why the page was left aside.

`COROQ_UPDATE_ATTACHED=0` leaves out the files of the release's page. When `COROQ_UPDATE_SOURCE` names another forge,
they are asked only with `COROQ_UPDATE_ATTACHED=1`.

## Copies of the releases

The launcher asks no other site by itself. `COROQ_UPDATE_MIRROR` may name a copy of the releases elsewhere, such as
`https://example.org/owner/repository`: it is then asked after the release's page and before the branch, for the zips
alone and under the same rules. It has the whole update at `releases/download/vX.Y.Z/Coroq-X.Y.Z-update.zip`, and all
the small ones on one page, `releases/download/updates/Coroq-X.Y.Z-from-A.B.C.zip`.

The launcher of 1.5.0 has the address of such a copy, `github.com/EternalEXE/coroq`, which closed on 24 December 2026.
It asks it only when the release's page does not give the file, gets nothing from it and goes on with the branch;
`COROQ_UPDATE_MIRROR=0` spares that request. Whatever answers at that address one day, the SHA-256 still comes from the
forge: another file is refused.

The source is also on [Radicle](https://radicle.network/nodes/iris.radicle.network/rad:z4UZCHMaBaq3yLXwHoG1q5DXVQL5U):
`main` and the version tags, brought up to date with each publication. From 1.5.1 on, that copy goes without `bin/`, the
prebuilt programs and libraries: they are in the zip on each release's page.

## Small updates

Most files of a release are already installed, and the small update spares their download. The launcher looks for one
when `SHA256SUMS.txt` names both `Coroq-X.Y.Z-from-A.B.C.zip`, A.B.C being the version that runs, and
`coroq-files.json`:

1. It reads `coroq-files.json` from the branch, checks it against `SHA256SUMS.txt`, and has from it the SHA-256 of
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
their `coroq-files.json`, or with those the last update recorded, and downloads nothing when they all match. Otherwise
it takes the whole update, never a small one, under the checks above and replaces only the files that differ, among those
the installed list names. A list without SHA-256 shows only missing and empty files, so the zip is then downloaded to
compare the rest.

Launchers up to 1.4.2 look for the whole update on the branch, which no longer has it. Their **Repair** names the files
that changed and asks the player to download Coroq again.
