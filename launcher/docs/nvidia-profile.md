# NVIDIA profile and Repair

`Docs / Launcher / NVIDIA profile and Repair`

Know what the NVIDIA driver profile sets for the engine, how it is kept in place, and what Repair fixes.

**On this page:** [The profile](#the-profile) · [Before each game](#before-each-game) · [The engine in another profile](#the-engine-in-another-profile) · [Repair](#repair) · [The driver's shader cache file](#the-driver-s-shader-cache-file) · [Without an NVIDIA card](#without-an-nvidia-card)

## The profile

On an NVIDIA card, the launcher gives the engine a profile of its own in the NVIDIA driver settings, named **Indica**. Settings › This PC has it under **NVIDIA driver**. The tool that writes it, `coroq-nvprofile.exe`, is next to the launcher.

The profile holds `coroq-engine.exe` and the executables of the games in your library, and only the settings measured for the engine:

| Setting | Value | Why |
| --- | --- | --- |
| Shader heap address space | 2 GB (Automatic, 1 GB when the card's VRAM is not known; 1 or 2 GB can be chosen), instead of the driver's DirectX 12 default of 512 MB | more room for the shaders, ray tracing ones included |
| Driver shader cache size | 10 GB | the driver opens its whole shader cache at every start; a smaller cache keeps that memory low, and the engine's own pipelines leave the driver little to compile |
| Resizable BAR | on, up to 1 GB, where the PC has it on and the setting **Resizable BAR** is not off | the engine writes straight into VRAM |

> [!NOTE]
> Changing driver settings needs administrator rights: Windows may ask once. NVIDIA's own profiles are never changed, and a setting you add yourself to the Indica profile stays when the launcher applies it again.

| Control | What it does | Default |
| --- | --- | --- |
| **Keep the NVIDIA profile up to date** | On: the profile is applied, and checked before each game. Off: it is removed from the driver, whose own settings apply. | On |
| **Apply now** | Applies the profile at once. Shown while it is not in place. | — |
| **Address space for shaders** | Automatic, 1 GB or 2 GB: the first setting above. | Automatic |
| **Driver shader cache: 10 GB** | Raises the driver's own cache size, the same for every program, to 10 GB when it is smaller; never lowers it. Off: the size before comes back. | On |
| **Repair the NVIDIA settings** | See [Repair](#repair) below. Grayed out during a game. | — |

The line under the switch gives the state:

- **Only the settings measured for the engine**, then the list: the profile is in place.
- **Applied before the next game starts**
- **Missing or changed in the driver**
- **Windows did not give administrator rights: the profile is not applied. Apply it from here when you want.**
- **Off: the driver's own settings are used**
- **The engine is in the NVIDIA profile "…": Indica's settings do not apply to it**

## Before each game

The driver can lose the profile without the launcher seeing it: a clean driver install, NVIDIA's settings reset or imported. So, while **Keep the NVIDIA profile up to date** is on, the launcher reads the driver before each game (read only) and checks three things: the profile is there, the engine is in it, each setting has its value.

- Something missing or changed, or the library's games changed since the last time: the profile is applied again before the game. If it had been lost or changed, the launcher says so.
- Administrator rights refused before: the launcher does not ask again, and says it in one line: **Indica's NVIDIA profile is missing or changed: Settings › This PC › Repair the NVIDIA settings**
- No NVIDIA driver responds: nothing is checked.

The game starts in every case. What the check found goes to `launcher.log`, and crash reports carry the profile's state.

## The engine in another profile

Another tool can put `coroq-engine.exe` in a profile of its own. Indica's settings then do not reach the engine. Before a game, once per launcher start, the launcher asks **Put the engine back in Indica's profile?**: *It is in the NVIDIA profile "…", where Indica's settings do not apply*.

- **Put it back** moves the engine into the Indica profile, then the game starts.
- **Leave it** changes nothing, and the game starts.

The engine is never moved without your yes. Crash reports never carry the other profile's name.

## Repair

Settings › This PC › **Repair the NVIDIA settings**. **Repair** runs these steps, then sums up what it did:

1. **The profile** is applied again, while **Keep the NVIDIA profile up to date** is on. Off, it is left as it is.
2. **The driver's caches** of the engine that are too large for this PC are deleted. The driver creates new ones.
3. **Old installations**: the launcher looks in `%LOCALAPPDATA%`, `%APPDATA%` and `%LOCALAPPDATA%\Programs` for what earlier installations left: an engine's folder, its cache, its data folder. They are recognized by what they hold, never by a name. When it finds some, it asks **Remove old installations?**: *Folders: 2 (3.1 GB). Saves stay where they are.* **Remove** or **Keep**.
4. **The engine in another profile**: **Put the engine back in Indica's profile?**, as above.

The summary is one notice: **NVIDIA profile applied again.** or **NVIDIA profile already in place.**, then **Driver caches cleared: 1.**, **Old installations removed: 2 (3.1 GB).**, **Saves left in place.**, or **Nothing to repair.**

> [!IMPORTANT]
> Repair never touches a save. Every `saves` and `storage` folder, and every copy of the saves made before a folder move, stays where it is, with the folders that hold it.

Never taken for an old installation: Indica's current folders, the Kelvaroq folders it imports from, the folders set in Settings › Shaders and storage, the launcher's folder, the games' folders and Windows' temporary folder. Nothing is removed while an engine runs (**Old installations not removed: an engine is running.**). Each folder is checked again just before its removal, and a file in use stays (**Partly removed, files in use: 1.**).

## The driver's shader cache file

The NVIDIA driver keeps the engine's compiled shaders in one file of `%LOCALAPPDATA%\NVIDIA\DXCache` and maps it whole at every start. The profile's 10 GB size does not shrink a file already there. After each game, or once shaders are prepared, while no engine runs, the launcher deletes the engine's file when it is over this PC's threshold.

| PC memory | Threshold |
| --- | --- |
| 16 GB or less, or unknown | 8 GB |
| up to 32 GB | 16 GB |
| more than 32 GB | 32 GB |

When a new version of Indica prepares the shaders again, the launcher deletes the file once, at its first start: the preparation fills a new one.

A file Windows still holds is renamed `.old`, then deleted at the next start of the launcher. Only the engine's own files are touched, by their exact names.

Settings › Shaders and storage › **NVIDIA driver cache** › **Clear…** deletes it at once: the driver recreates it the next time the game starts.

## Without an NVIDIA card

On an AMD or Intel card there is no profile: neither the **NVIDIA driver** rows nor **NVIDIA driver cache** are shown. The driver's own settings apply.
