# Indica {{VERSION}} - Experimental lightweight package

**Runtime core:** VODKA v0.9.0-rc.4  
**Build ID:** `{{BUILD_ID}}`  
**Channel:** Experimental (`feed-experimental`, launcher built with `INDICA_UPDATE_CHANNEL=experimental`)

This is a lightweight Indica package. It ships the launcher, runtime, approved 211-file shader pack, required support files, branding and licenses. Downloadable graphics runtimes are not bundled; the launcher's existing runtime downloader detects the GPU and installs the required components automatically (or from **System -> Runtimes**), checking every file against its pinned SHA-256.

## What is included

- `Indica Launcher.exe` and `indica.exe` (matching build ID)
- `shader-replace\` — the approved 211-file shader pack (103 DXIL files including the six Tequila replacements, 108 declaration files; no retired shaders)
- `indica-portable.txt`, `indica-version.txt`, `Indica.ico`, `xinput1_4.dll`
- `README.md`, this note, `LICENSE`, and third-party notices in `licenses\`

## What is downloaded on demand

- **Direct3D 12 Agility SDK**, **SDL3**, **NVIDIA DLSS / Ray Reconstruction / Frame Generation / Reflex / Neural Rendering**, **AMD FSR**, **Intel XeSS** and the optional **MFG-Unlocker** are installed by the launcher's runtime downloader only when the detected GPU and selected settings need them. A connection is required the first time they are needed.
- **Steam grid artwork** (icon, logo, box art, hero banner) is downloaded on demand from the immutable `v0.2.0-exp.4` release tag with pinned SHA-256 verification when you create the Steam shortcut, then cached locally. Existing custom Steam artwork is never overwritten. The optional download shares a bounded 20-second budget and stops after a network failure; if you are offline with an empty cache, the shortcut is still created without artwork and the launcher reports that artwork was skipped.

## Install and play

1. Run `Indica-Setup.exe` (or extract the lightweight portable ZIP into a folder of your choice). The installer needs no administrator rights and installs to `%LOCALAPPDATA%\Indica` by default with Desktop and Start Menu shortcuts.
2. Open **Indica Launcher**. Point **Settings -> Launcher -> Folders -> Game folder** at the folder containing `game_scarlett_master.exe`.
3. On first launch the launcher detects your GPU and offers or starts the required runtime downloads. Keep the launcher open until they finish. **System -> Runtimes** shows verification status and can repair a missing or mismatched file.
4. Check **System -> Health**, then use **Prepare shaders** once and let it finish before playing.

`indica-portable.txt` keeps launcher settings, data, cache, logs, and saves inside the install folder. The package contains no game files, personal settings, saves, logs, trainer state, caches, or secrets.

## Existing installs and updates

- Updating from 0.2.0-exp.3 through the launcher's signed feed keeps existing `dlss\`, `fsr\`, `xess\`, `streamline\`, `D3D12\`, `SDL3.dll`, mods, settings, saves, bindings, backups, and caches in place. The updater payload remains the small managed set (`indica.exe`, `Indica Launcher.exe`, `indica-version.txt`, `shader-replace\**`).
- Because exp.4 keeps Raw Reflections, Light, Raw Sun and unverified scheduling overrides inactive, old saved requests for them are preserved but ignored (effective Stock/Off/Auto).
- To roll back manually, keep a copy of the previous install folder. Older launchers such as 0.1.2 do not have the release chooser.

## Credits and licenses

Indica is a private patched redistribution of **VODKA** by **skuza** and contributors (GPL-3.0-or-later). Full credits and license notices are in `README.md`, `LICENSE`, and `licenses\`. Kerosene/ViceHook and GTA-VI-Spotify-Radio are optional third-party projects credited in `README.md`; they are not bundled in this lightweight package. This project is independent of and not endorsed by the game's developer, publisher, or any console platform holder.
