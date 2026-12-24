# Controls

`Docs / In-game menu (F10) / Controls`

The keyboard, the mouse, the controller and the wheel of every vehicle.

**On this page:** [The essentials](#the-essentials) · [Keyboard keys](#keyboard-keys) · [Mouse](#mouse) · [Vehicles and steering](#vehicles-and-steering) · [Sticks](#sticks) · [DualSense and lights](#dualsense-and-lights) · [Controller buttons](#controller-buttons)

## The essentials

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Key layout** | Action game: WASD, the mouse for the camera and aim, Space to jump; it turns the mouse on. Custom shows when your keys follow neither. | Classic, Action game | Action game | at once |
| **Mouse sensitivity** | How far the camera turns for the same move. | 0.25× to 6× | 1× | at once |
| **Invert mouse vertical** | Mouse up looks down. | Off, On | Off | at once |
| **Vehicle camera** | With the mouse. Auto keeps your view until the mouse rests 3 s, then goes back behind the vehicle. Free keeps it. As on the console goes back at once. A controller always brings it back. | Auto, Free, As on the console | Auto | at once |
| **Open F10 with a controller** | Auto: the PS button on DualSense and DualShock 4, View + Menu on the others. PS / Home on an Xbox controller may open the Game Bar too. | Off, Auto, PS / Home button, View + Menu | Auto | at once |
| **Button prompts** | The buttons the game draws. Auto follows the controller or the keyboard you play with. | Auto, Xbox, PlayStation, Keyboard | Auto | at once |
| **Vibration intensity** | 100%: the strength the game asks for. | 25%, 50%, 75%, 100% | 100% | at once |

> [!NOTE]
> On a PlayStation controller, **View + Menu** shows as Create + Options.

## Keyboard and mouse presets

The launcher's controls page offers two keyboard-and-mouse presets; neither changes the physical gamepad layout.

| Preset | Selection | Keys | Indica-only reference binds |
| --- | --- | --- | --- |
| **Indica Classic** | Default for new installs and the launcher's control selection | RDR2-inspired shared keys: `A = Shift, Enter`, `Y = F`, `DpadRight = E, Right`, `LT = Mouse2`, `RT = Mouse1`, aircraft pitch on Numpad8/Numpad5 and roll on Numpad4/Numpad6; `SprintMode = holda` (hold Shift/Enter to sprint) | `Dive = Z`, `Headlights = H`, `QuickThrow = T`, `SwitchShoulder = X`, `VehicleAim = Mouse2`, `Horn = G`, `Handbrake = Space`, `AircraftGear = G`, `Focus = CapsLock, Mouse4`, `RightStickMouse = Alt` |
| **Indica Modern** | Non-default selectable; existing current bindings map here | The previous layout unchanged, with `SprintMode = tap` | `Dive = Ctrl` and the same other current binds |

Choosing a preset is opt-in: only after you pick one does the launcher write the shared key, mouse-camera, prompts-style and sprint-mode settings. It never silently overwrites an existing `overlay.toml`, `bindings.ini` or other settings. Neither preset binds any function key or overlay hotkey (F4, F5-F8, F9, F10, F12, Insert), and no physical controller mapping is written.

**Shared-subset limitation:** the engine applies only the shared keyboard/mouse layout (`keys*`, `mouse.vehicle_camera`, `prompts.style`, `on_foot.sprint_mode`). Indica-only actions (`Dive`, `Headlights`, `QuickThrow`, `SwitchShoulder`, `VehicleAim`, `Horn`, `Handbrake`, `AircraftGear`, `Focus`, `RightStickMouse`) and Indica-only numeric options are kept in the preset reference layout and are not applied by the engine; selecting a preset does not claim those binds take effect. `Indica Classic` and `Indica Modern` differ only in `on_foot.sprint_mode` in the shared sections.

## Keyboard keys

Every row takes two keys. Select it, then press the new key; mouse buttons work too. ← → pick the first or the second one, Delete clears it. If another row already uses the key, press it again to move it here, or Tab to swap the two.

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Keys for** | The situation whose keys are listed. Each has its own, and the game switches by itself. | On foot, Vehicle, Boat, Aircraft, Passenger, Menus | On foot | at once |
| **A button** to **Right stick right** | One row for each button and direction of the controller: the keys that play it. | two keys | by layout | at once |
| **Sprint** | Held while moving: sprints the way **Sprint key** says. | two keys | none | at once |
| **Walk** | Held: the move keys walk slowly. | two keys | none | at once |
| **Steady aim** | Held while zoomed in: the mouse turns slower. | two keys | none | at once |
| **Mouse sensitivity down**, **Mouse sensitivity up** | Each press changes the mouse sensitivity by 15% and saves it. | two keys | none | at once |
| **Free the cursor** | A press lets the pointer leave the window, another takes it back. | two keys | none | at once |
| **First-person view** | A press switches between first and third person. | two keys | none | at once |
| **Sprint key** | What **Sprint** presses while you move. | Tap A, Hold A, Click left stick, Hold left stick | Tap A | at once |
| **Walk speed** | How far the left stick goes while **Walk** is held. | 20% to 80% | 40% | at once |
| **Aim** | Keyboard and mouse only. Toggle: one press starts aiming, the next one stops. | Hold, Toggle | Hold | at once |
| **Yaw left**, **Yaw right**, **Roll left**, **Roll right**, **Fire in flight** | Held: turn, bank and fire in a plane or a helicopter, without the buttons the phone uses too. | two keys | A and D for the yaw, none for the others | at once |
| **Reset all keys** | Defaults follow the position of the keys: WASD on any layout. | | | at once |

The rows from **Sprint** to **Aim** are listed for On foot, those from **Yaw left** to **Fire in flight** for Aircraft.

## Mouse

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Mouse** | Moves the camera, and the pointer in the game's menus. If you turn it on during play, the buttons and wheel work immediately, the rest from the next launch. | Off, On | On | at once |
| **Scope sensitivity** | While aiming, in a scope or in binoculars. The turn follows the zoom. | Same as mouse, 0.25× to 6× | Same as mouse | at once |
| **Steady aim strength** | The share of the scope sensitivity kept while **Steady aim** is held. | 10% to 100% | 30% | at once |
| **Vehicle sensitivity** | 1×: the same as on foot. | 0.25× to 3× | 1× | at once |
| **Vertical sensitivity** | 1×: the same up and down as from side to side. | 0.25× to 3× | 1× | at once |
| **Invert the wheel** | Each notch the other way round: the weapon before and the one after swap. | Off, On | Off | at once |
| **Zoom with the wheel** | In a scope or in binoculars, each notch zooms instead of changing weapon. | Off, On | On | at once |
| **Camera turn speed** | Lifts the game's limit on how fast the camera turns, for everything or for the mouse only. | Unlimited, Mouse unlimited, Game's limit | Unlimited | next launch |
| **Keyboard and mouse** | Can be left out while a controller is connected. F10 and Indica's other keys still work. | Active, Ignored when a controller is connected | Active | at once |
| **Native keyboard and mouse** | Experimental, shown where it is offered. Each key sends the game its own action for what you are doing. | Off, On | Off | at once |

## Vehicles and steering

These two rows count for every vehicle:

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Mouse steering key** | Held: the mouse steers or flies. Where a row below is on Always, it looks around instead. | two keys | none | at once |
| **Steering keys** | Gradual: the keys turn the wheel little by little, as a stick does. Instant: full lock at once. | Instant, Gradual | Gradual | at once |

### Vehicle

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Mouse steering** | Cars and bikes. With the key: the mouse steers while **Mouse steering key** is held. Always: it steers all the time. | With the key, Always | With the key | at once |
| **Steering speed** | How far a move of the mouse turns. The wheel springs back when the mouse rests. | 10% to 100% | 50% | at once |
| **Lean bikes** | Pull the mouse back to lean back, push it to lean forward. | Off, On | On | at once |
| **Car camera**, **Bike camera** | The choices of **Vehicle camera**, for one kind of vehicle. | Auto, Free, As on the console | that of **Vehicle camera** | at once |

### Boat

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Mouse steering**, **Steering speed** | The same two, for boats. | as above | as above | at once |
| **Boat camera** | The choices of **Vehicle camera**, for boats. | Auto, Free, As on the console | that of **Vehicle camera** | at once |

### Aircraft

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Mouse flying**, **Steering speed** | The same two, for planes and helicopters. | as above | as above | at once |
| **Mouse left and right** | Roll banks the aircraft, Yaw turns its nose. | Roll, Yaw | Roll | at once |
| **Invert pitch** | Pushing the mouse forward raises the nose. | Off, On | Off | at once |
| **Plane camera**, **Helicopter camera** | The choices of **Vehicle camera**, for one kind of aircraft. | Auto, Free, As on the console | that of **Vehicle camera** | at once |

## Sticks

While playing only: the menus and the wheel keep the full push.

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Left stick sensitivity** | Below 100%, a full push moves less. | 25% to 200% | 100% | at once |
| **Left stick curve** | Quadratic is more precise on small movements; full speed stays the same. | Linear, Quadratic | Linear | at once |
| **Right stick sensitivity** | Below 100%, a full push turns the camera more slowly. | 25% to 200% | 100% | at once |
| **Right stick curve** | As for the left stick. | Linear, Quadratic | Linear | at once |

## DualSense and lights

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Adaptive triggers** | L2 and R2 resist and vibrate as you shoot and drive. DualSense only. | Off, On | On | at once |
| **Trigger strength** | 100%: the strength the game asks for. | 25%, 50%, 75%, 100% | 100% | at once |
| **Haptic feedback** | By USB, the vibration plays on the controller's actuators; wireless, through its improved rumble. Off: the classic rumble. | Off, On | On | at once |
| **PS5 haptics (experimental)** | The game's PS5 vibration on the DualSense's actuators, over USB or Bluetooth. Auto: for a controller connected before the game starts. | Off, Auto, On | Off | next launch |
| **Touchpad** | A swipe presses the D-pad. With the split click, the right half is Menu and the left half View. | Button only, Swipes, Swipes and split click | Swipes | at once |
| **Light bar** | The game's colors, on a DualSense or a DualShock 4. Off: the controller keeps its own. | Off, On | On | at once |
| **Xbox button light** | Follows the game's colors. Off leaves it as it is. | Off, On | On | next launch |
| **Rumble glow** | The controller's light brightens with strong vibrations. | Off, On | On | next launch |
| **Player light** | Keeps the DualSense's player 1 light on. | Off, On | On | next launch |

## Controller buttons

One row for each button: select it, then press the button to use instead. A button already in use swaps with it. The names follow the last controller used, and the sticks can't be remapped.

**Yaw on LB and RB**, above them, is for planes and helicopters: LB and RB turn the aircraft, X held opens the weapon wheel and A fires. It is off by default and applies at once.

**Reset all controller buttons** gives every button its own place back.

With one of the three controller folds selected (**Sticks**, **DualSense and lights**, **Controller buttons**), the text at the right gives the connected controller, its link and its battery, or "No controller connected".
