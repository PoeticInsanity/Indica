# Manual migration from Coroq

Indica uses `%APPDATA%\Indica` and `%LOCALAPPDATA%\Indica`. Existing Coroq, Kelvaroq or VODKA folders are left
untouched; Indica never scans for them or imports from them automatically. Indica data already in its own folders
stays in place. No migration is required to use Indica; the steps below are optional and must be done by you.

**Optional built-in Coroq saves/storage import.** Indica also offers an optional, explicit opt-in **Bring Coroq data over…** action in the first-run setup welcome and the Profiles pane. It never scans for Coroq folders and never offers imports automatically: you confirm the opt-in and choose Coroq's `data` folder yourself (for example `%LOCALAPPDATA%\Coroq\data`). Only validated saves and storage from that folder are read; logs, crash reports, `live\`, `session*`, binaries, mods, QoL, caches, credentials and downloads are skipped and listed by reason. The import creates a new Indica profile with a free name, leaves the current profile in use and existing profiles/saves untouched, writes a settings backup first, and rolls the new profile and settings back on failure. Coroq folders remain untouched. Other Coroq-lineage variants are not detected, offered or claimed compatible. Compatibility is documentation-level only: no live cross-version verification has been performed; the manual mapping below remains the documented reference if you prefer to copy files yourself.

**Upgrading from Coroq (manual migration).** Indica starts with fresh `%APPDATA%\Indica` and `%LOCALAPPDATA%\Indica` folders. Your existing `%APPDATA%\Coroq` and `%LOCALAPPDATA%\Coroq` folders are left untouched, are not deleted and are not imported automatically. Your Coroq settings and saves remain on disk but are not used by Indica until you copy them yourself. This manual copy path is optional documentation-level guidance only, not a live-verified cross-version import. No migration is required to use Indica; to keep them, close the game and launcher, back up both Coroq folders, then copy (creating target folders as needed):

| What | From (Coroq) | To (Indica) |
| --- | --- | --- |
| Launcher settings and game library | `%APPDATA%\Coroq\settings` | `%APPDATA%\Indica\settings` |
| Per-game settings, key bindings and saved config | `%APPDATA%\Coroq\games\<key>\` | `%APPDATA%\Indica\games\<key>\` |
| Launcher default graphics/bindings files | `%APPDATA%\Coroq\graphics.json`, `%APPDATA%\Coroq\overlay.toml` | `%APPDATA%\Indica\` |
| Saved graphics presets | `%APPDATA%\Coroq\presets\` | `%APPDATA%\Indica\presets\` |
| Save snapshots/history (optional) | `%APPDATA%\Coroq\snapshots\` | `%APPDATA%\Indica\snapshots\` |
| Saves and game data (save slots, storage, settings.ini) | `%LOCALAPPDATA%\Coroq\data\` | `%LOCALAPPDATA%\Indica\data\` |
| Save backup copies (optional) | `%LOCALAPPDATA%\Coroq\data-save-copies\` | `%LOCALAPPDATA%\Indica\data-save-copies\` |
| Shader cache and fonts (optional; shaders can be rebuilt) | `%LOCALAPPDATA%\Coroq\cache\`, `fonts\` | `%LOCALAPPDATA%\Indica\cache\`, `fonts\` |
| Mods, if any (add-ons remain off by default) | `%LOCALAPPDATA%\Coroq\mods\` | `%LOCALAPPDATA%\Indica\mods\` |

After copying `settings`, open the copied `%APPDATA%\Indica\settings` in a text editor and change the `"cache"` and `"data"` values (and `"defenderRoot"` / `"defenderFolders"` if present) from `...\AppData\Local\Coroq\...` to `...\AppData\Local\Indica\...` so Indica uses the migrated Local folders; leave `library[].path` game-install paths unchanged. Do not copy logs, crash reports, `live\`, or `session*` lock/state files. Alternatively, re-enter graphics/control settings in Indica or export/import presets from the launcher. Keep the original Coroq folders as a backup until you have verified your saves and settings in Indica. Compatibility is documentation-level only: Coroq and Indica use the documented save format on the shared engine base, but no live cross-version verification has been performed; copied `data\<title-id>\saves` and `overlay.toml`/`graphics.json` are not guaranteed to load unchanged across versions.
