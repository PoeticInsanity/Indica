# Indica documentation

`Docs / Overview`

Install Indica, prepare a game, set it up for your PC, and find help when something goes wrong.

**On this page:** [The launcher](#the-launcher) · [Updates and privacy](#updates-and-privacy) · [In the game](#in-the-game) · [Mods, benchmark and AI agents](#mods-benchmark-and-ai-agents) · [Help](#help) · [Before you start](#before-you-start) · [Ask for help](#ask-for-help)

> [!NOTE]
> Indica contains no game. It runs only a game you own, installed from your own lawful copy. Indica never supplies, downloads or changes game files.

## The launcher

- [Recommended settings](recommendations.md): See what the launcher recommends for your PC, how it picks it, and apply it to a game.
- [NVIDIA profile and Repair](nvidia-profile.md): Know what the NVIDIA driver profile sets for the engine, how it is kept in place, and what Repair fixes.

To start the launcher with Windows, add `--minimized` (the window starts minimized) or `--tray` (it waits in the notification area) after `Indica.exe` in the shortcut. Opening Indica again brings the window back.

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
- **Windows.** Windows 10 21H2 (build 19044) or later; Windows 11 is recommended.
- **Graphics card.** Direct3D 12 with Shader Model 6.6 and enhanced barriers: NVIDIA GeForce GTX 10 series, AMD Radeon RX 5000 series, Intel Arc, or newer. The mesh shaders of the GTX 10 and RX 5000 are emulated, and ray tracing stays off on them. 8 GB of video memory or more is recommended.
- **Memory and processor.** 16 GB of RAM and 6 cores or more are recommended. A game asks for about 34 GB, RAM and paging file together: leave the paging file managed by Windows.

The launcher checks all of this on its first start, then in Settings › This PC, and says what is missing.

## Ask for help

Search with Ctrl K, or check the Indica releases page for news and updates (link in Settings › About). **Help**, at the foot of the side bar, has the checks of this PC, the last problems, these guides and the logs. **Report a problem**, at its top, makes a report of your logs, saved as a ZIP on this PC, that you can share if you wish.
