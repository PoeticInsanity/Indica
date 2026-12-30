# In-game menu (F10)

`Docs / In-game menu (F10)`

Change the game's settings while you play: open the menu, find a row, and know when your change applies.

**On this page:** [The pages](#the-pages) · [Achievements](#achievements) · [Open and close the menu](#open-and-close-the-menu) · [Move and change](#move-and-change) · [Find a setting](#find-a-setting) · [When a change applies](#when-a-change-applies) · [See the game](#see-the-game) · [Restart or quit](#restart-or-quit) · [Language](#language)

## The pages

| Page | What is there |
| --- | --- |
| [Quick settings](f10-quick.md) | One preset for all the graphics, and the settings players change most |
| [Graphics](f10-graphics.md) | Upscaling, frame rate, frame generation, ray tracing, textures, shadows, distances, memory |
| [Display](f10-display.md) | The window, the resolution, brightness and HDR, the camera, the screen effects |
| [Controls](f10-controls.md) | The keyboard, the mouse, the controller, steering |
| [Sound](f10-sound.md) | The output, the volume, the speakers, the latency |
| [Overlay](f10-overlay.md) | The performance panel (F9), its keys, the alerts |
| [Achievements](#achievements) | When offline achievements are enabled: local progress, filters, 54 base achievements and the completion trophy |
| [System](f10-system.md) | The language, the console, the DLC, the processor, restarting the game |

- To set all the graphics at once, pick a **Preset** on Quick settings.
- The rows players change most stand on each page. The others are in folds: select one to open it. To keep them all open, in F10 and in the launcher, turn on **Expand all sections** in the launcher: Settings › General. Leave a fold tagged **For support** alone unless support asks.
- A row that means nothing on this PC is not shown. A row fixed for this session stays and says by what: "Set by … for this session; your choice is kept."
- The launcher's **Game settings** writes the same files: a change made on one side shows on the other. At the first launch, the launcher writes the [recommended settings](recommendations.md) for this PC.

## Achievements

The **Achievements** tab is a dedicated Purple Haze trophy page. It appears only when offline achievements are enabled; existing opt-outs, quiet sync, unlock notifications and the direct `--play` launch are unchanged.

- It shows the same launcher catalog, progress and active profile through a safe read-only bridge view; the engine never writes it. Progress is local only: nothing is uploaded or imported, and there is no network access.
- Filter the 54 base achievements with **All**, **In progress**, **Unlocked** or **Locked**; the completion trophy is a distinct pinned section above the filtered list and is never counted among the 54. Each row shows its name, full description, percentage and progress bar, with honest status and local dates: unlocked rows show a date or **Unlock date unknown** when it is missing, and locked or in-progress rows show no date. Hidden achievements stay masked until unlocked; missing, invalid or partial data shows a clear state or warning and never invents progress or dates.

## Open and close the menu

| From | Opens and closes the menu |
| --- | --- |
| Keyboard | **F10** |
| Controller | hold the PS or Home button 0.5 s, or View + Menu together 1 s; one may go down before the other |

- The list of pages is at the left. The menu reopens on the page you left.
- **Open F10 with a controller**, on [Controls](f10-controls.md), picks the gesture.
- While the menu is open, the game receives no keys and no buttons. View or Menu pressed alone reaches the game 80 ms later. Pressed at the same moment to open the menu, neither reaches it. If one goes down first, the game gets that one only, as a press.
- **F9** shows the performance panel. F11 and Alt+Enter switch the window.

## Move and change

| Action | Keyboard | Controller |
| --- | --- | --- |
| Move | ↑ ↓ | D-pad or left stick |
| Change a value | ← → | ← → |
| Select | Enter | A (Cross) |
| Go back | Esc | B (Circle) |
| Previous or next page | Page Up, Page Down, Tab | LB, RB (L1, R1) |
| First or last row | Home, End | |
| Back to the default | Delete | Y (Triangle) |
| Search | Ctrl+F | View (Create) |
| Go to the changes that wait | Ctrl+Enter | press the right stick (R3) |
| See the game | hold C | hold LT (L2) |
| Close the menu | F10 | Menu (Options) |

- Select flips a switch, goes to the next of a few choices, opens a list or a fold, and makes a key row wait for the new key.
- Go back leaves a list, a search or a fold. At the first level, it closes the menu.
- The default of a game setting is the game's own value, as on the console. For the others, it is in the Default column of these guides. On a fold, Delete or Y puts back every row inside.
- The mouse works everywhere: click a row or a value, scroll with the wheel, right-click to go back. A click outside the menu closes it.

## Find a setting

Ctrl+F, or View on the controller, searches every page at once, folds included. Type the start of a word, in your language or in English, then select a result to go to its row. With a controller, a keyboard opens on the screen. A setting that another one hides comes last and says which: select it to go to that one.

## When a change applies

| In the guides | What happens |
| --- | --- |
| at once | You see it while the menu is open. |
| short pause | The game freezes for a moment while the change applies. It waits in the bar at the bottom of the menu until you choose **Apply** or close the menu. |
| next launch | It is saved at once and used the next time the game starts. The bar says so and offers **Restart now**. |

A dot marks the pages, the folds and the rows where a change waits. With the bar selected, or the pointer on it, the column on the right lists each change with its new value. **Discard**, in the bar, drops everything that waits.

## See the game

On [Graphics](f10-graphics.md), [Display](f10-display.md) and [Overlay](f10-overlay.md), hold C, or LT on the controller: the menu fades, the game shows, and the selected row stays at the bottom with its value. ← → still change it. Let go to bring the menu back.

## Restart or quit

- **Restart now**, in the bar, and **Restart the game**, on [System](f10-system.md), start the game again with every change that waits.
- **Quit game**, at the foot of the list of pages, closes the game as the window's close button does. With the keys or a controller, it is one step below the last row, or one above the first.

Both ask first and say when the last save was. The answer that keeps you in the game is the one selected.

> [!WARNING]
> Either way, progress since the last save is lost.

## Language

**Language** is the first row of [System](f10-system.md), the last page. It changes the menu and the launcher at once.
