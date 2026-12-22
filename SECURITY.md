# Security policy

**On this page:** [Supported versions](#supported-versions) · [Reporting a vulnerability](#reporting-a-vulnerability) ·
[Response targets](#response-targets) · [Scope](#scope) · [Disclosure](#disclosure)

## Supported versions

Security fixes go to the latest release of the stable channel. Older versions are not patched: update to the latest
release.

| Version | Supported |
| --- | --- |
| 1.2.x, latest patch release | Yes |
| Earlier 1.2 patch releases | No: update to the latest |
| Before 1.2.7, beta and test builds | No |

## Reporting a vulnerability

> [!IMPORTANT]
> Do not report a vulnerability in a public issue, on the Fluxer server or in any other public place.

Open a confidential report to the maintainers on the forge. Give it a title that starts with `Security:` and include:

- the Coroq version (`coroq-cli version`) and the component affected;
- what an attacker can do, and what they need first (a local account, a file the player opens, a crafted package…);
- the steps to reproduce, with a proof of concept if you have one;
- whether the issue is already known to anyone else.

Never include game files or anything extracted from a game, and leave out personal data that the report does not need.
Reports may be written in English or French.

## Response targets

| Step | Target |
| --- | --- |
| Acknowledgement of the report | 3 working days |
| First assessment: confirmed or not, severity | 10 working days |
| Fix released, critical and high severity | 30 days |
| Fix released, medium and low severity | the next planned release |

The maintainers keep the reporter informed at each step, and agree with them on the date of disclosure.

## Scope

In scope: the code in this repository and the packages built from it.

- **Coroq's programs:** the launcher (`Coroq.exe`, `coroq-desktop.exe`), `coroq-cli`, the engine (`coroq-engine.exe`,
  `coroq-watch.exe`), Coroq Setup and the installer, and their native library (`coroq_simd.dll`).
- **Updates.** The launcher installs an update only when its package matches the SHA-256 that `SHA256SUMS.txt` gives for
  that version on the protected `downloads` branch of the Coroq repository, and its entries match its own file list.
  A package may hold only what changed since the installed version. The launcher then needs the list of the whole new
  version too, under its own SHA-256 in the same `SHA256SUMS.txt`, and every file of that list must have the SHA-256 the
  list gives, whether the package brings it or it is already installed; if not, the launcher takes the whole package.
  Packages come from that branch or, when they are not there, from the release of the same tag, at addresses built from
  the tag and the installed version alone. Only the owner's account can push that branch or create `v*` tags. Any way to
  make the launcher install or keep a file that does not match its SHA-256, to follow a release's asset links or text,
  or to go back to an older version from the forge is in scope.
- **The local MCP server** (`coroq-cli mcp`). It talks over standard input and output only and opens no network
  listener or socket. In scope: any way to make it listen on the network, to change settings, saves, mods or files
  without the player's consent dialog, or to read outside the Coroq folder (`%APPDATA%\Coroq`).
- **Privacy.** Logs and diagnostics reports that leak what the documentation says is masked, such as account names,
  and any network connection made by the launcher other than its update check: HTTPS GET requests to the releases of
  the Coroq repository on `git.gtahub.st`, without an account, token, cookie or identifier, and none at all when
  `COROQ_LAUNCHER_UPDATES=0` is set.
- **File handling.** Writing outside the folders Coroq owns, or loading a DLL from an unexpected place into one of
  Coroq's programs.

Out of scope:

- **Mods and script hooks.** They are DLLs that the player chooses to load, and they run with full rights by design
  (see the [mods guide](launcher/docs/mods.md)).
- **Third-party components** shipped with Coroq, such as upscaler runtimes or the Direct3D 12 Agility SDK: report
  those to their vendors. A flaw in the way Coroq ships or loads them is in scope.
- **The game itself** and its behavior.
- **Attacks that need an administrator account or an unlocked PC**, and Windows SmartScreen warnings about programs
  that are not code-signed.

## Disclosure

Coroq follows coordinated disclosure. A vulnerability is made public once a fixed release is out, or after 90 days
from the report if no fix is available, whichever comes first, unless the reporter and the maintainers agree on
another date. The release notes name the issue and, if they wish, credit the reporter by their handle.
