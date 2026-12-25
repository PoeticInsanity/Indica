# Security policy

**On this page:** [Supported versions](#supported-versions) · [Reporting a vulnerability](#reporting-a-vulnerability) ·
[What happens next](#what-happens-next) · [Scope](#scope) · [Disclosure](#disclosure)

## Supported versions

Security fixes go to the latest release of the stable channel. Older versions are not patched: update to the latest
release.

| Version | Supported |
| --- | --- |
| The latest stable release | Yes |
| Earlier stable releases | No: update to the latest |
| Beta and test builds | No |

## Reporting a vulnerability

> [!IMPORTANT]
> Do not describe a vulnerability in an issue, in a pull request or in any other public place.

Open a confidential report to the maintainers through [GitHub private vulnerability reporting](https://github.com/PoeticInsanity/Indica/security/advisories/new)
on the Indica repository. Give it a title that starts with `Security:` and include:

- the Indica version (`coroq-cli version`) and the component affected;
   - what an attacker can do, and what they need first (a local account, a file the player opens, a crafted package…);
   - the steps to reproduce, with a proof of concept if you have one;
   - whether anyone else already knows about it.

Never include game files or anything extracted from a game, and leave out personal data that the report does not need.
Reports may be written in English or French.

## What happens next

A maintainer tells you whether the problem is confirmed and how serious it is, then which version fixes it. A serious
problem does not wait for the next planned release. You agree together on the date of disclosure.

## Scope

In scope: the code in this repository and the packages built from it.

- **Indica's programs:** the launcher (`Indica.exe`, `coroq-desktop.exe`), `coroq-cli`, the engine (`coroq-engine.exe`,
  `coroq-watch.exe`), Indica Setup and the installer, and their native library (`coroq_simd.dll`).
- **Updates.** The launcher installs an update only after verifying the Ed25519 signature (embedded public key
  `df891c2727a8a82d8253a4b4d0a961e536be6f2068b2d571a164a3cce1078edd`) over the complete canonical schema-2
  `latest.json` from the Indica `indica-update-stable` or `indica-update-rc` feed branch, then matching the payload size
  and SHA-256 that the signed feed gives for `indica-payload.zip` on the matching Indica GitHub release. The launcher
  embeds no private key and accepts no unsigned, legacy schema-1, upstream Coroq, mirror, API, raw-branch or attached
  fallback. Feed reads follow no redirects; payload downloads allow at most one redirect from the exact
  `github.com/PoeticInsanity/Indica/releases/download/v<version>/indica-payload.zip` URL to GitHub's asset hosts
  (`release-assets.githubusercontent.com` or `objects.githubusercontent.com`, HTTPS, default port, no userinfo). Channels
  are strict (`stable` = non-prerelease only; `rc` = prerelease only); ordering is semantic (`rc.2` > `rc.1`, stable >
  release candidate), and upstream 1.x versions are refused. The payload zip must contain exactly the files listed by its
  `indica-files.json` manifest, with safe relative paths, and installed programs keep their Authenticode publisher.
  Anything else fails closed with an Indica message. The public environment override `COROQ_UPDATE_SOURCE` accepts only a
  loopback `http://127.0.0.1:<port>/...` test URL or an exact allowlisted Indica feed URL; any other value turns updates
  off instead of falling back. The legacy `feed-*` branches serve old 0.1.2/0.2.0 launchers and are not used by Indica 0.3.x.
  Any way to make the launcher install a file that does not match the signed feed, accept an unsigned/upstream feed or
  redirect elsewhere, or go back to an older version without the player's action is in scope.
- **The local MCP server** (`coroq-cli mcp`). It talks over standard input and output only and opens no network
  listener or socket. In scope: any way to make it listen on the network, to change settings, saves, mods or files
  without the player's consent dialog, or to read outside the Indica folder (`%APPDATA%\Indica`).
- **Privacy.** Logs and diagnostics reports that leak what the documentation says is masked, such as account names, and
  any network connection made by the launcher other than its update check: HTTPS GET requests only to the signed Indica
  feed on `raw.githubusercontent.com` (`PoeticInsanity/Indica/indica-update-stable` or `indica-update-rc`) and, for
  `indica-payload.zip`, to `github.com/PoeticInsanity/Indica/releases/download/...` and GitHub's asset host
  (`release-assets.githubusercontent.com` or `objects.githubusercontent.com`). They carry no account, token, cookie or
  identifier. There is none at all when `COROQ_LAUNCHER_UPDATES=0` is set; updates are also off by default in self-tests.
  No Coroq/Forgejo/GitHub API/mirror/attached host is contacted.
- **File handling.** Writing outside the folders Indica owns, or loading a DLL from an unexpected place into one of
  Indica's programs.

Out of scope:

- **Mods and script hooks.** They are DLLs that the player chooses to load, and they run with full rights by design
  (see the [mods guide](launcher/docs/mods.md)).
- **Third-party components** shipped with Indica, such as upscaler runtimes or the Direct3D 12 Agility SDK: report
  those to their vendors. A flaw in the way Indica ships or loads them is in scope.
- **The game itself** and its behavior.
- **Attacks that need an administrator account or an unlocked PC**, and Windows SmartScreen warnings about programs
  that are not code-signed.

## Disclosure

Indica follows coordinated disclosure. A vulnerability is made public once a fixed release is out, or after 90 days
from the report if no fix is available, whichever comes first, unless the reporter and the maintainers agree on
another date. The release notes name the issue and, if they wish, credit the reporter by their handle.
