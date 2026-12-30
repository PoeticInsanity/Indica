# Controls

`Docs / In-game menu (F10) / Controls`

The keyboard, the mouse, the controller and the wheel of every vehicle.

**On this page:** [The essentials](#the-essentials) · [Keyboard keys](#keyboard-keys) · [Mouse](#mouse) · [Vehicles and steering](#vehicles-and-steering) · [TrueKeys](#truekeys) · [Sticks](#sticks) · [DualSense and lights](#dualsense-and-lights) · [Controller buttons](#controller-buttons)

## The essentials

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Keyboard and mouse handled by** | Shown when [TrueKeys](#truekeys) is in the game's folder. | TrueKeys, Indica | TrueKeys | next launch |
| **Key layout** | Indica (default): stock Action layout plus Walk on Left Alt at 40% speed, CapsLock on LS/RS, Z on D-pad Down, Mouse1 + Q on RB in vehicles and boats, and mouse on. Modern: unmodified stock Action game defaults. Choosing one applies it at once; anything else shows Custom. | Indica, Modern | Indica | at once |
| **Mouse sensitivity** | How far the camera turns for the same move. | 0.25× to 6× | 1× | at once |
| **Invert mouse Y-axis** | Mouse up looks down. | Off, On | Off | at once |
| **Vehicle camera** | With the mouse: Auto returns behind the vehicle after 3 s without mouse movement; Free stays where you leave it; As on the console returns at once. With a controller, the camera always returns. | Auto, Free, As on the console | Auto | at once |
| **Open F10 with a controller** | Auto: the PS button on DualSense and DualShock 4, held 0.5 s; View + Menu on the others, held together 1 s. PS / Home on an Xbox controller may open the Game Bar too. | Off, Auto, PS / Home button, View + Menu | Auto | at once |
| **Button prompts** | The button icons the game shows. Auto follows the controller or the keyboard you play with. | Auto, Xbox, PlayStation, Keyboard | Auto | at once |
| **Vibration intensity** | 100%: the strength the game asks for. | 25%, 50%, 75%, 100% | 100% | at once |

A controller stops vibrating while you play with the keyboard and mouse, and vibrates again once you use it.

**Horn and headlights while driving.** While at the wheel, the game's native keyboard keys are **G** for the horn and **H** for the headlights; on a controller, clicking the left stick is the horn and **B** is the lights. The **Indica** layout keeps the stock **Action game** binding with **LS** on **LShift** and **Caps Lock**, so **Left Shift** or **Caps Lock** also triggers the left-stick horn mapping while driving (with **G** as the native driving key); no extra binding is added beyond the game's native wheel controls.

> [!NOTE]
> On a PlayStation controller, **View + Menu** shows as Create + Options.

## Keyboard keys

Every row takes two keys. Select it, then press the new key; mouse buttons work too. ← → pick the first or the second one, Delete clears it. If another row already uses the key, press it again to move it here, or Tab to swap the two.

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Keys for** | Each situation has its own keys. The game switches layouts on its own. | On foot, Vehicle, Boat, Aircraft, Passenger, Menus | On foot | at once |
| **A button** to **Right stick right** | One row for each button and direction of the controller: the keys assigned to it. The text at the right says what it does in the situation chosen in **Keys for**. | two keys | by layout | at once |
| **Focus** | Same as clicking both sticks together on a controller (L3 + R3). | two keys | Caps Lock | at once |
| **Sprint** | Hold while moving to sprint, as set in **Sprint key**. | two keys | none | at once |
| **Walk** | Hold to walk slowly with the move keys. | two keys | none | at once |
| **Steady aim** | Hold while zoomed in to slow the mouse down. | two keys | none | at once |
| **Mouse sensitivity down**, **Mouse sensitivity up** | Each press changes the mouse sensitivity by 15% and saves it. | two keys | none | at once |
| **Free the cursor** | Press to release the cursor from the window; press again to capture it. | two keys | none | at once |
| **First-person view** | Press to switch between first and third person. | two keys | none | at once |
| **DLSS 5 on or off** | Press to turn [DLSS 5](f10-graphics.md) on or off while you play; the new setting shows on the screen. It comes back in the mode you last had since the game started, otherwise in Auto. On an RTX 40 started without DLSS 5, turning it on waits for the next launch, and the screen says so. Grayed out on the cards that do not have it; no effect during a benchmark. | two keys | none | at once |
| **Sprint key** | Controller behavior the **Sprint** key triggers while you move (raw F10 option; the **Indica** and **Modern** layouts do not write **Sprint** or this mode). | Tap A, Hold A, Click left stick, Hold left stick | Tap A | at once |
| **Walk speed** | How far the left stick is pushed while the **Walk** key is held. | 20% to 80% | 40% | at once |
| **Aim** | Keyboard and mouse only. Toggle: one press starts aiming, the next one stops. | Hold, Toggle | Hold | at once |
| **Yaw left**, **Yaw right**, **Roll left**, **Roll right**, **Fire in flight** | Hold to turn, bank and fire in a plane or a helicopter, without the buttons the phone also uses. | two keys | A and D for the yaw, none for the others | at once |
| **Reset all keys** | Defaults follow the position of the keys: WASD on any layout. | | | at once |

The rows from **Focus** to **Aim** are listed for On foot, those from **Yaw left** to **Fire in flight** for Aircraft. The **Focus** key also works in vehicles, unless the vehicle has another use for it.

> [!NOTE]
> What each button does is given for the game's Default controller scheme. With another scheme picked in the game's own settings, some buttons do something else.

### The key layouts

**Action game** and **PC standard** differ by these keys, and are the same everywhere else:

| | Action game | PC standard |
| --- | --- | --- |
| Get into or out of a vehicle, interact | F | F or E, F to get out |
| Horn, in a vehicle or a boat | G or left Shift | E or G |
| Map | V | M or V |
| Key shown for A and B, on foot | Enter, Backspace | Space, left Ctrl |

**Classic** puts the controller's buttons on the letters of the same name, X on X and Y on Y, and leaves the mouse as it is.

- An update never changes your keys. PC standard is only given on the first start of Indica on a PC; to have it, pick it in **Key layout**.
- Picking a layout replaces the keys of On foot. In the other situations, the keys you changed stay, and the others follow the layout.
- **Reset all keys** gives back the keys of the layout you picked.
- A keys file exported by an earlier version brings the keys of Action game, those its player had.

**Indica and Modern key layouts.** At the top of the Controls page, in the launcher's Game settings and in F10, the **Key layout** row is a two-segment slider: **Indica** (default) and **Modern**. **Indica** uses the stock upstream 1.5.1 **Action game** key and mouse bindings with only these changes: **Walk** on **Left Alt** (`[keys] Walk = "LAlt"`), **DpadDown = "Down, Z"** (**Z** is a second D-pad Down key for the map and character wheel while the stock Down arrow remains, GTA V muscle memory), **LS = "LShift, CapsLock"** and **RS = "C, CapsLock"** (**Caps Lock** on LS and RS forms the L3 + R3 chord for slow-motion aim and on-foot scan), **40%** walk speed (`[on_foot] walk_scale = 0.4`, adjustable from 20% to 80% in F10), **RB = "Mouse1, Q"** in vehicles and boats (**Q** selects the next station while **Mouse1** remains), and `[mouse] enabled = true`. **Modern** restores the unmodified stock upstream 1.5.1 **Action game** defaults. Choosing either applies it at once; the row shows **Custom** when your keys match neither layout. There is no Sprint helper, no `[keys] Sprint` binding, no `on_foot.sprint_mode` write, no A, X or B override and no other change. A new installation uses **Indica** as its default without writing an overlay; existing users' overlays are not silently rewritten. Applying either layout writes its key maps in every context, removes legacy `[keys]` Sprint and Aircraft extras, and leaves prompts and unrelated settings untouched. Saved keybind profile data and customizations are preserved; stock per-game controls and F10 editing remain; the per-device profile UI is not shown in this follow-up. The legacy VODKA-only RightStickMouse bind is absent and unsupported in 1.5.0 and has been removed from this reference; Left Alt is reserved for Walk in the Indica layout, and any other key can be bound in F10.

## Mouse

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Mouse** | Moves the camera, and the pointer in the game's menus. If you turn it on during play, the buttons and wheel work immediately, the rest from the next launch. | Off, On | On | at once |
| **Scope sensitivity** | While aiming, through a scope or binoculars. The camera slows down as you zoom in. | Same as mouse, 0.1× to 6× | Same as mouse | at once |
| **Steady aim strength** | Scope sensitivity while the **Steady aim** key is held, as a percentage of the normal one. | 10% to 100% | 30% | at once |
| **Vehicle sensitivity** | 1×: the same as on foot. | 0.25× to 3× | 1× | at once |
| **Vertical sensitivity** | 1×: the same up and down as from side to side. | 0.25× to 3× | 1× | at once |
| **Invert the wheel** | Reverses the scroll direction: previous and next weapon are swapped. | Off, On | Off | at once |
| **Zoom with the wheel** | In a scope or binoculars, each notch zooms in or out instead of changing weapon. | Off, On | On | at once |
| **Camera turn speed** | Removes the game's limit on camera turn speed, for all inputs or the mouse only. | Unlimited, Mouse unlimited, Game's limit | Unlimited | next launch |
| **Keyboard and mouse** | Can be ignored while a controller is connected. F10 and Indica's other shortcuts still work. | Active, Ignored when a controller is connected | Active | at once |
| **Native keyboard and mouse** | Experimental, shown where it is offered. Each key triggers the game's own actions, depending on what you are doing. | Off, On | Off | at once |

## Vehicles and steering

These three rows are shared by all vehicles:

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Mouse steering key** | Hold to steer or fly with the mouse. Where a row below is on Always, hold to look around instead. | two keys | none | at once |
| **Steering keys** | Gradual: the keys turn the wheel little by little, as a stick does. Instant: full lock at once. | Instant, Gradual | Gradual | at once |
| **Accelerate key** | Cars, bikes and boats. Gradual: the throttle opens little by little while you hold the key, as with a controller trigger. Instant: full throttle at once. | Instant, Gradual | Instant | at once |

### Vehicle

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Mouse steering** | Cars and bikes. With the key: the mouse steers while **Mouse steering key** is held. Always: it steers all the time. | With the key, Always | With the key | at once |
| **Steering speed** | How far the wheels turn for the same mouse movement; they re-center when the mouse stops. | 10% to 100% | 50% | at once |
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

## TrueKeys

TrueKeys is a keyboard and mouse mod by another author. Indica does not download or install it; once it is in the game's folder, Indica recognizes it, whatever its version, and uses it from the next launch.

- **It handles** the keys, the mouse, the mouse camera and the keyboard button icons. Indica's own rows for them are grayed out and say so. TrueKeys has its own settings.
- **Indica still handles** controllers, the performance panel (F9), this menu (F10), and everything to do with performance and graphics.
- **Off with TrueKeys**: Indica's own shortcuts for the mouse sensitivity, the free cursor and the first-person view, and **Yaw on LB and RB**.
- **F11** still switches to full screen; **Ctrl+F11** goes to TrueKeys.
- **To play with Indica's keyboard and mouse**, set **Keyboard and mouse handled by** to Indica: TrueKeys stays in the game's folder and does not run.
- If TrueKeys has not started within a minute, Indica takes the keyboard and mouse back, and this menu says so. A benchmark never runs with TrueKeys.

The **Mods** tab of the game's page says whether TrueKeys is there, gives its version, and has a link to its page.

## Sticks

While playing only: the menus and the wheel keep the full push.

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Left stick sensitivity** | Below 100%, you move slower with the stick fully pushed. | 25% to 200% | 100% | at once |
| **Left stick curve** | Quadratic is more precise on small movements; full speed stays the same. | Linear, Quadratic | Linear | at once |
| **Right stick sensitivity** | Below 100%, the camera turns slower with the stick fully pushed. | 25% to 200% | 100% | at once |
| **Right stick curve** | As for the left stick. | Linear, Quadratic | Linear | at once |

## DualSense and lights

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Adaptive triggers** | L2 and R2 resist and vibrate as you shoot and drive. DualSense only. | Off, On | On | at once |
| **Trigger strength** | 100%: the strength the game asks for. | 25%, 50%, 75%, 100% | 100% | at once |
| **Haptic feedback** | Over USB, uses the controller's haptic motors; wirelessly, its improved rumble. Off: classic rumble. | Off, On | On | at once |
| **PS5 haptics (experimental)** | The game's PS5 vibration on the DualSense, over USB or Bluetooth. Auto: for a controller connected before the game starts. | Off, Auto, On | Off | next launch |
| **Touchpad** | A swipe presses the D-pad. With the split click, the right half is Menu and the left half View. | Button only, Swipes, Swipes and split click | Swipes | at once |
| **Light bar** | The game's colors, on a DualSense or a DualShock 4. Off: the controller keeps its own. | Off, On | On | at once |
| **Xbox button light** | Follows the game's colors. Off leaves it as it is. | Off, On | On | next launch |
| **Rumble glow** | The controller's light brightens with strong vibrations. | Off, On | On | next launch |
| **Player light** | Keeps the DualSense's player 1 light on. | Off, On | On | next launch |

## Controller buttons

One row for each button: select it, then press the button to use instead. A button already in use swaps with it. The names follow the last controller used, and the sticks can't be remapped. The button icons shown by the game stay the same.

**Buttons for**, above them, sets which situation you are changing: on foot, vehicle, boat or aircraft. Vehicles, boats and aircraft use the on-foot buttons until you change one; the game then switches layouts on its own when you get in or out. As a passenger and in menus, the on-foot buttons always apply.

**Yaw on LB and RB**, at the top, is for planes and helicopters: LB and RB turn the aircraft, X held opens the weapon wheel and A fires. It is off by default and applies at once.

**Reset all controller buttons** only affects the situation chosen in **Buttons for**. On foot, every button goes back to its default; vehicles, boats and aircraft go back to the on-foot buttons.

With one of the three controller folds selected (**Sticks**, **DualSense and lights**, **Controller buttons**), the text at the right gives the connected controller, its link and its battery, or "No controller connected".
