# Indica documentation

`Docs / Overview`

Install Indica, prepare a game, set it up for your PC, and find help when something goes wrong.

**On this page:** [The launcher](#the-launcher) · [The game page, saves and profiles](#the-game-page-saves-and-profiles) · [Updates and privacy](#updates-and-privacy) · [In the game](#in-the-game) · [Mods, benchmark and AI agents](#mods-benchmark-and-ai-agents) · [Help](#help) · [Before you start](#before-you-start) · [Ask for help](#ask-for-help)

> [!NOTE]
> Indica contains no game. It runs only a game you own, installed from your own lawful copy. Indica never supplies, downloads or changes game files.

> [!NOTE]
> **Indica Classic 0.4.0 RC1 public prerelease:** based on Coroq 1.6.1, while Indica 0.3.3 remains the current stable release and default update feed. Indica Flow is in Graphics right above Frame generation (launcher and F10). See `RELEASE_NOTES.md` beside the launcher for What's New, install and update steps, and disclosures.

## The launcher

- [Recommended settings](recommendations.md): See what the launcher recommends for your PC, how it picks it, and apply it to a game.
- [NVIDIA profile and Repair](nvidia-profile.md): Know what the NVIDIA driver profile sets for the engine, how it is kept in place, and what Repair fixes.

To start the launcher with Windows, add `--minimized` (the window starts minimized) or `--tray` (it waits in the notification area) after `Indica.exe` in the shortcut. Opening Indica again brings the window back.

## The game page, saves and profiles

- **Overview.** A game's page opens on **Overview**. Its facts show time played, the last session, the last save and the last benchmark for that game; select one to open its page. Below, a strip shows recent screenshots from that game's own sessions; select one to open it.
- **Screenshots and photos.** On **Saves**, **Screenshots** shows up to 12 of the newest screenshots from `Pictures\Indica` and the copies Indica keeps; use its menu to show one in its folder or delete it after confirmation, and the heading link opens the folder. **Phone photos** shows up to 12 of the newest photos saved in the game data's storage folders: select one to preview it, or use its menu to **Export PNG…**; **Export all…** writes the readable photos to a folder you choose and reports any it could not read. Both groups count older items not shown.
- **Manual saves and data import.** **Saves** › **Import…** lets you choose a folder, a ZIP or single files yourself; before replacing your saves, Indica copies the ones you have here under **Copies**. The optional manual data import in the first-run setup welcome and **Player profiles** takes an earlier installation's `data` folder that you select yourself: it imports only validated saves and storage, lists skipped files by reason, and creates a new profile while the current profile stays in use and existing profiles and saves are untouched. It keeps a settings backup first and rolls back on failure. It never scans for folders or offers imports automatically; other variants are unknown and unsupported, and no live cross-version compatibility is verified. The manual migration guide has the folder mapping and manual copy steps.
- **Profiles and profile bundles.** **Player profiles** lists the **Main profile** and named player and starting-point profiles; create, use, rename or delete them there. **Export profile…** works only for a player profile (starting-point profiles stay on this PC), and **Import profile…** creates a new player profile; both are unavailable while a game runs or shaders are being prepared. A profile bundle (`.zip`) carries that profile's saves, its name and creation date, and its per-profile graphics snippets; global presets, key bindings, mods, QoL add-ons and libraries are not included. Importing validates the bundle, refuses a damaged, unsafe, invalid or oversized one before changing anything, creates a new profile with a free name while the current profile stays in use and existing profiles and saves are untouched, keeps a settings backup first and rolls back on failure.

## Updates and privacy

- **Updates.** Settings › **Updates** says where your version stands, with one button for the next step. A new version is downloaded by itself and installed when you restart the launcher; **New versions** can also be set to **Only tell me** or **Do not check**. Usually only the files that changed are downloaded, and each one is first checked against its published SHA-256.
- **Channel.** **Stable** has finished versions only, **Beta** comes earlier, with changes still being tested, **Test builds** has everything first, bugs included.
- **Go back.** The version before an update stays on this PC: **Go back to …** restores it, with nothing to download. Your saves, settings and prepared shaders stay.
- **What is sent.** Nothing, except your activity on Discord while the switch in Settings › **Privacy** is on. Indica uses its built-in official Discord app by default, or a valid Discord application ID you set on this PC (`INDICA_DISCORD_APP_ID`); it sends only your activity and session time, never the game title or anything about your PC. The launcher goes online only for its updates and to repair its own files.

## In the game

- [In-game menu (F10)](f10-menu.md): Open the in-game menu from the keyboard or a controller, move through it, and find every setting of each page.

## Mods, benchmark and AI agents

- [Mods](mods.md): Add mods and script hooks to a game, choose their order, and find out why one does not load.
- [Writing a script hook](script-hooks.md): The entry point Indica calls in a script hook, its rules, and how to test a hook.
- [Benchmark and results](benchmark.md): Measure a game on this PC with the built-in benchmarking tool, then read and compare the results.

## Help

- [Troubleshooting](troubleshooting.md): The game stops, freezes, shows orange dots, runs short of memory or does not find your saves: what it means and what to do.
- [Logs and crash reports](crash-reports.md): Find the logs, read what the launcher says after a stop, and save a report you can share if you wish.
- [Release notes](../RELEASE_NOTES.md): Changes in the current Indica release.

## Before you start

- **Your own game.** The Xbox Series version of a game you own, in a folder of this PC.
- **Windows.** Windows 10 21H2 (build 19044) or later, or Windows 11. Direct writes to video memory come with Windows 11 24H2.
- **Graphics card.** Direct3D 12 with Shader Model 6.6 and enhanced barriers: NVIDIA GeForce GTX 10 series, AMD Radeon RX 5000 series, Intel Arc, or newer. The mesh shaders of the GTX 10 and RX 5000 are emulated, and ray tracing stays off on them. 8 GB of video memory or more is recommended.
- **Memory and processor.** 16 GB of RAM and 6 cores or more are recommended. A game asks for about 34 GB, RAM and paging file together: leave the paging file managed by Windows.

The launcher checks all of this on its first start, then in Settings › This PC, and says what is missing.

## Ask for help

Search with Ctrl K, or check the Indica releases page for news and updates (link in Settings › About). **Help**, at the foot of the side bar, has the checks of this PC, the last problems, these guides and the logs. **Report a problem**, at its top, makes a report of your logs, saved as a ZIP on this PC, that you can share if you wish.
