import type { Bindings } from '../../types'

// Bootstrap supplies singleKeyActions but no default bindings. Contract tests
// compare both the actions and every default with bindings.rs.
export const bindingDefaults: Omit<Bindings, 'enabled' | 'keys'> = {
  sensitivity: 0.135, nativeAim: true, aimSensitivity: 0.0015, invertY: false,
  menuMouse: true, prompts: 'auto', keyboardDriving: true, vehicleAutoCenter: 'auto',
  nativeActions: true, aircraftBumperYaw: false, aircraftTenkeyless: false, autoPadLayout: true, wheelWeaponSwitch: true, sprintMode: 'tap',
}

// Classic: the GTA V-style keyboard layout, default for fresh installs and
// factory resets. Kept identical to the runtime INI and bindings.rs defaults.
export const defaultKeys: Bindings['keys'] = {
  MoveUp: ['W'], MoveDown: ['S'], MoveLeft: ['A'], MoveRight: ['D'], Sprint: [],
  RT: ['Mouse1'], LT: ['Mouse2'], A: ['Shift', 'Enter'], B: ['R', 'Backspace'],
  X: ['Space'], Y: ['F'], LB: ['Tab'], RB: ['Q', 'Mouse5'], LS: ['Ctrl'], RS: ['C', 'Mouse3'],
  Menu: ['Esc'], View: ['V'], DpadUp: ['Up'], DpadDown: ['Down'], DpadLeft: ['Left'], DpadRight: ['E', 'Right'],
  Headlights: ['H'], QuickThrow: ['T'], SwitchShoulder: ['X'], Dive: ['Ctrl'], VehicleAim: ['Mouse2'],
  Horn: ['G'], Handbrake: ['Space'], AircraftYawLeft: ['A'], AircraftYawRight: ['D'],
  AircraftRollLeft: ['Num4'], AircraftRollRight: ['Num6'], AircraftFire: ['Mouse1'],
  AircraftPitchForward: ['Num8'], AircraftPitchBack: ['Num5'], AircraftGear: ['G'], Focus: ['CapsLock', 'Mouse4'],
  RightStickMouse: ['Alt'], LookUp: ['I'], LookDown: ['K'], LookLeft: ['J'], LookRight: ['L'],
}

// Modern: VODKA's original layout and flight behavior (pre-Classic defaults).
export const modernKeys: Bindings['keys'] = {
  MoveUp: ['W'], MoveDown: ['S'], MoveLeft: ['A'], MoveRight: ['D'], Sprint: [],
  RT: ['Mouse1'], LT: ['Mouse2'], A: ['Shift', 'Enter'], B: ['R', 'Backspace'],
  X: ['Space', 'X'], Y: ['F'], LB: ['Tab'], RB: ['Q', 'Mouse5'], LS: ['Ctrl'], RS: ['C', 'Mouse3'],
  Menu: ['Esc'], View: ['V'], DpadUp: ['Up'], DpadDown: ['Down'], DpadLeft: ['Left'], DpadRight: ['E', 'Right'],
  Headlights: ['H'], QuickThrow: ['G'], SwitchShoulder: ['X'], Dive: ['Ctrl'], VehicleAim: ['Mouse2'],
  Horn: ['N'], Handbrake: ['Space'], AircraftYawLeft: ['Q'], AircraftYawRight: ['E'],
  AircraftRollLeft: [], AircraftRollRight: [], AircraftFire: [],
  AircraftPitchForward: ['Shift'], AircraftPitchBack: ['Ctrl'], AircraftGear: ['G'], Focus: ['CapsLock', 'Mouse4'],
  RightStickMouse: ['Alt'], LookUp: ['I'], LookDown: ['K'], LookLeft: ['J'], LookRight: ['L'],
}

export type SchemeId = 'classic' | 'modern'
export type SchemeStatus = SchemeId | 'custom'
export const schemeIds: SchemeId[] = ['classic', 'modern']
export const schemeKeys: Record<SchemeId, Bindings['keys']> = { classic: defaultKeys, modern: modernKeys }

// Tokens arrive normalized from the backend, but users and old files may spell
// the same physical key as a hexadecimal virtual key. Compare physically.
const hexNames: Record<number, string> = {
  0x01: 'Mouse1', 0x02: 'Mouse2', 0x04: 'Mouse3', 0x05: 'Mouse4', 0x06: 'Mouse5',
  0x08: 'Backspace', 0x09: 'Tab', 0x0d: 'Enter', 0x10: 'Shift', 0x11: 'Ctrl', 0x12: 'Alt',
  0x14: 'CapsLock', 0x1b: 'Esc', 0x20: 'Space', 0x25: 'Left', 0x26: 'Up', 0x27: 'Right', 0x28: 'Down',
  0x60: 'Num0', 0x61: 'Num1', 0x62: 'Num2', 0x63: 'Num3', 0x64: 'Num4', 0x65: 'Num5',
  0x66: 'Num6', 0x67: 'Num7', 0x68: 'Num8', 0x69: 'Num9',
  0xa0: 'LShift', 0xa1: 'RShift', 0xa2: 'LCtrl', 0xa3: 'RCtrl', 0xa4: 'LAlt', 0xa5: 'RAlt',
}
for (let code = 0x41; code <= 0x5a; code++) hexNames[code] = String.fromCharCode(code).toUpperCase()
for (let code = 0x30; code <= 0x39; code++) hexNames[code] = String.fromCharCode(code)
for (let code = 0x70; code <= 0x7b; code++) hexNames[code] = `F${code - 0x6f}`

const namedAliases: Record<string, string> = {
  LMB: 'Mouse1', LEFTMOUSE: 'Mouse1', RMB: 'Mouse2', RIGHTMOUSE: 'Mouse2', MMB: 'Mouse3',
  MB4: 'Mouse4', XBUTTON1: 'Mouse4', MB5: 'Mouse5', XBUTTON2: 'Mouse5', WHEELUP: 'WheelUp', WHEELDOWN: 'WheelDown',
  BKSP: 'Backspace', BACK: 'Backspace', RETURN: 'Enter', CONTROL: 'Ctrl', MENU: 'Alt',
  LEFT_SHIFT: 'LShift', LEFTSHIFT: 'LShift', RIGHT_SHIFT: 'RShift', RIGHTSHIFT: 'RShift',
  LEFT_CTRL: 'LCtrl', LEFTCTRL: 'LCtrl', RIGHT_CTRL: 'RCtrl', RIGHTCTRL: 'RCtrl',
  LEFT_ALT: 'LAlt', LEFTALT: 'LAlt', RIGHT_ALT: 'RAlt', RIGHTALT: 'RAlt', CAPS: 'CapsLock', ESCAPE: 'Esc',
  SPACEBAR: 'Space', PGUP: 'PageUp', PGDN: 'PageDown', INS: 'Insert', DEL: 'Delete',
  ARROW_LEFT: 'Left', ARROW_UP: 'Up', ARROW_RIGHT: 'Right', ARROW_DOWN: 'Down',
  NUMPAD0: 'Num0', NUMPAD1: 'Num1', NUMPAD2: 'Num2', NUMPAD3: 'Num3', NUMPAD4: 'Num4',
  NUMPAD5: 'Num5', NUMPAD6: 'Num6', NUMPAD7: 'Num7', NUMPAD8: 'Num8', NUMPAD9: 'Num9',
}

const canonicalNames = new Set([
  ...Object.values(hexNames), ...Object.values(namedAliases),
  'Mouse1', 'Mouse2', 'Mouse3', 'Mouse4', 'Mouse5', 'WheelUp', 'WheelDown', 'Backspace', 'Tab', 'Enter',
  'Shift', 'LShift', 'RShift', 'Ctrl', 'LCtrl', 'RCtrl', 'Alt', 'LAlt', 'RAlt', 'CapsLock', 'Esc', 'Space',
  'PageUp', 'PageDown', 'End', 'Home', 'Left', 'Up', 'Right', 'Down', 'Insert', 'Delete',
])

export function canonicalKey(token: string): string {
  const trimmed = token.trim()
  if (/^0x[0-9a-f]{2}$/i.test(trimmed)) {
    const code = Number.parseInt(trimmed.slice(2), 16)
    return hexNames[code] ?? '0x' + code.toString(16).toUpperCase().padStart(2, '0')
  }
  if (trimmed.length === 1) return trimmed.toUpperCase()
  const upper = trimmed.toUpperCase()
  if (namedAliases[upper]) return namedAliases[upper]
  for (const name of canonicalNames) if (name.toUpperCase() === upper) return name
  return trimmed
}

export function sameKeyList(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((key, index) => canonicalKey(key) === canonicalKey(b[index]))
}

export function keysMatchScheme(keys: Bindings['keys'], scheme: SchemeId): boolean {
  const preset = schemeKeys[scheme]
  return Object.keys(preset).every(action => sameKeyList(keys[action] ?? [], preset[action] ?? []))
    && Object.keys(keys).every(action => Object.hasOwn(preset, action) || (keys[action] ?? []).length === 0)
}

export function detectKeyboardScheme(keys: Bindings['keys']): SchemeStatus {
  if (keysMatchScheme(keys, 'classic')) return 'classic'
  if (keysMatchScheme(keys, 'modern')) return 'modern'
  return 'custom'
}

export function schemeLabel(scheme: SchemeId): string {
  return scheme === 'classic' ? 'Classic' : 'Modern'
}

export function schemeKeysFor(scheme: SchemeId): Bindings['keys'] {
  return Object.fromEntries(Object.entries(schemeKeys[scheme]).map(([action, list]) => [action, [...list]]))
}

// The scheme a Custom layout is based on. Pre-change custom files are based on
// Modern (the layout they predate) unless the user edited from Classic.
export function schemeBaseFor(keys: Bindings['keys'] | undefined, remembered?: string | null): SchemeId {
  const status = keys ? detectKeyboardScheme(keys) : 'classic'
  if (status !== 'custom') return status
  return remembered === 'classic' ? 'classic' : 'modern'
}

export function schemeDiff(keys: Bindings['keys'], scheme: SchemeId): { action: string; from: string[]; to: string[] }[] {
  const preset = schemeKeys[scheme]
  return Object.keys(preset)
    .filter(action => !sameKeyList(keys[action] ?? [], preset[action] ?? []))
    .map(action => ({ action, from: [...(keys[action] ?? [])], to: [...(preset[action] ?? [])] }))
}

export function resetKeysToScheme(keys: Bindings['keys'], scheme: SchemeId): void {
  const preset = schemeKeys[scheme]
  for (const action of new Set([...Object.keys(preset), ...Object.keys(keys)])) {
    keys[action] = [...(preset[action] ?? [])]
  }
}

export function bindingChanged(b: Bindings, key: string, baseKeys: Bindings['keys'] = defaultKeys): boolean {
  if (Object.hasOwn(baseKeys, key)) {
    const current = b.keys[key] ?? []
    return !sameKeyList(current, baseKeys[key])
  }
  const prop = key as keyof typeof bindingDefaults
  return b[prop] !== bindingDefaults[prop]
}

export function resetBinding(b: Bindings, key: string, baseKeys: Bindings['keys'] = defaultKeys): void {
  if (Object.hasOwn(baseKeys, key)) b.keys[key] = [...baseKeys[key]]
  else if (Object.hasOwn(bindingDefaults, key)) Object.assign(b, { [key]: bindingDefaults[key as keyof typeof bindingDefaults] })
}

// The launcher groups by control type. Runtime dispatch in gameinput/mnk.rs
// instead depends on the seat, aiming, swimming, menus and stick overrides.
const onFoot = ['foot', 'aim']
const movement = [...onFoot, 'swim', 'vehicle', 'boat', 'aircraft']
const driving = ['vehicle', 'boat']
const gameplay = [...onFoot, ...driving]
const navigation = [...gameplay, 'menu']
export const actionContexts: Record<string, string[]> = {
  MoveUp: movement, MoveDown: movement, MoveLeft: movement, MoveRight: movement,
  Sprint: onFoot, RT: movement, LT: onFoot, A: [...onFoot, 'menu'], B: navigation,
  X: ['foot', 'boat'], Y: movement, LB: gameplay, RB: gameplay, LS: onFoot, RS: gameplay,
  Menu: [...movement, 'menu'], View: movement, DpadUp: navigation, DpadDown: navigation,
  DpadLeft: navigation, DpadRight: navigation,
  Headlights: driving, QuickThrow: onFoot, SwitchShoulder: ['aim'], Dive: ['swim'], VehicleAim: driving,
  Horn: driving, Handbrake: ['vehicle'], AircraftYawLeft: ['aircraft'], AircraftYawRight: ['aircraft'],
  AircraftRollLeft: ['aircraft'], AircraftRollRight: ['aircraft'], AircraftFire: ['aircraft'],
  AircraftPitchForward: ['aircraft'], AircraftPitchBack: ['aircraft'], AircraftGear: ['aircraft'],
  Focus: gameplay, RightStickMouse: ['stick'], LookUp: ['stick'], LookDown: ['stick'], LookLeft: ['stick'], LookRight: ['stick'],
}

// The backend canonicalizes spelling but preserves hexadecimal virtual keys.
// A generic modifier overlaps either side. Left and right remain independent.
const virtualKeys: Record<string, number> = {
  Mouse1: 1, Mouse2: 2, Mouse3: 4, Mouse4: 5, Mouse5: 6, Backspace: 8, Tab: 9, Enter: 13,
  Shift: 16, Ctrl: 17, Alt: 18, CapsLock: 20, Esc: 27, Space: 32, PageUp: 33, PageDown: 34,
  End: 35, Home: 36, Left: 37, Up: 38, Right: 39, Down: 40, Insert: 45, Delete: 46,
  LShift: 160, RShift: 161, LCtrl: 162, RCtrl: 163, LAlt: 164, RAlt: 165,
}

function codes(token: string): (number | string)[] {
  const canonical = canonicalKey(token)
  if (/^F\d+$/.test(canonical)) return [111 + Number(canonical.slice(1))]
  if (/^Num\d$/.test(canonical)) return [96 + Number(canonical.slice(3))]
  if (canonical.length === 1) return [canonical.charCodeAt(0)]
  const vk = /^0x/i.test(canonical) ? Number(canonical) : virtualKeys[canonical]
  if (vk >= 16 && vk <= 18) return [160 + (vk - 16) * 2, 161 + (vk - 16) * 2]
  return [vk ?? canonical]
}

function slotsOverlap(a: string[], b: string[]): boolean {
  return a.some(left => codes(left).some(code => b.some(right => codes(right).includes(code))))
}

// Runtime panel_key choices and virtual keys (crates/larp-game/src/settings.rs
// PANEL_KEYS). F10 is never a valid overlay key. A missing or default panel_key
// falls back to F9, which keeps the pre-panel_key rc.2 behaviour.
const panelKeyCodes: Record<string, number> = {
  f1: 0x70, f2: 0x71, f3: 0x72, f4: 0x73, f5: 0x74, f6: 0x75, f7: 0x76, f8: 0x77,
  f9: 0x78, f11: 0x7a, f12: 0x7b, insert: 0x2d, home: 0x24, end: 0x23, pageup: 0x21,
  pagedown: 0x22, pause: 0x13, scrolllock: 0x91, printscreen: 0x2c, off: 0,
}
const defaultOverlayKey = 0x78

/** Virtual key reserved by the active performance-overlay key; 0 when Off. */
export function panelKeyCode(value: string | undefined): number {
  const key = value?.trim().toLowerCase()
  if (!key || key === 'default') return defaultOverlayKey
  return Object.hasOwn(panelKeyCodes, key) ? panelKeyCodes[key] : defaultOverlayKey
}

const padButtonActions = ['A', 'B', 'X', 'Y', 'LB', 'RB', 'LS', 'RS', 'Menu', 'View', 'DpadUp', 'DpadDown', 'DpadLeft', 'DpadRight']
const list = (keys: Bindings['keys'], action: string): string[] => keys[action] ?? []
const flightKey = (keys: Bindings['keys'], action: string): string[] => list(keys, action).slice(0, 1)
const tokenCodes = (token: string): number[] => codes(token).filter((code): code is number => typeof code === 'number')
const isFixedFlightShortcut = (code: number): boolean =>
  (code >= 0x74 && code <= 0x77) || code === 0x79 || code === 0xdb || code === 0xdd

// Mirrors FlightControls::resolve in gameinput/mnk.rs: F5–F8, F10, [ and ] and
// the active overlay key cannot supply a reliable flight control. F9 is
// reserved only while it is the active overlay key; panel_key=off reserves no
// overlay key.
const rejectedFlightKey = (token: string, panelKey?: string): boolean => {
  const overlay = panelKeyCode(panelKey)
  return tokenCodes(token).some(code => isFixedFlightShortcut(code) || (overlay !== 0 && code === overlay))
}

export type ReservedShortcut = 'overlay' | 'shortcut'

// Why a flight slot's key is refused by the runtime hotkey reservation, if it is.
const reservedFlightReason = (token: string, panelKey: string): ReservedShortcut | null => {
  const overlay = panelKeyCode(panelKey)
  const codes = tokenCodes(token)
  if (overlay !== 0 && codes.includes(overlay)) return 'overlay'
  return codes.some(isFixedFlightShortcut) ? 'shortcut' : null
}

// Aircraft actions FlightControls::resolve filters through its hotkey check
// (pitch, roll, fire override and landing gear; yaw keeps the remaining-keys path).
const flightReservedActions = new Set([
  'AircraftPitchForward', 'AircraftPitchBack', 'AircraftRollLeft', 'AircraftRollRight', 'AircraftFire', 'AircraftGear',
])

// Mirrors FlightControls::resolve in gameinput/mnk.rs: the separate keyboard
// roll pair is active only when both directions have a usable key.
export function aircraftRollActive(keys: Bindings['keys'], panelKey?: string): boolean {
  const yaw = [...flightKey(keys, 'AircraftYawLeft'), ...flightKey(keys, 'AircraftYawRight')]
  const occupied = [...yaw, ...flightKey(keys, 'RightStickMouse'), ...list(keys, 'LT'), ...list(keys, 'RT'),
    ...list(keys, 'MoveLeft'), ...list(keys, 'MoveRight'), ...list(keys, 'MoveDown'), ...list(keys, 'MoveUp'),
    ...list(keys, 'LookLeft'), ...list(keys, 'LookRight'), ...list(keys, 'LookDown'), ...list(keys, 'LookUp'),
    ...list(keys, 'Focus')]
  const gear = flightKey(keys, 'AircraftGear')
  const fire = flightKey(keys, 'AircraftFire')
  const pitch = [...list(keys, 'AircraftPitchForward'), ...list(keys, 'AircraftPitchBack')]
  const buttons = padButtonActions.flatMap(action => list(keys, action))
  const usable = (token: string, otherDirection: string[]): boolean => {
    if (rejectedFlightKey(token, panelKey)) return false
    if (slotsOverlap([token], occupied) || slotsOverlap([token], gear) || slotsOverlap([token], fire)) return false
    if (slotsOverlap([token], pitch) || slotsOverlap([token], otherDirection) || slotsOverlap([token], buttons)) return false
    return true
  }
  const leftRaw = list(keys, 'AircraftRollLeft')
  const rightRaw = list(keys, 'AircraftRollRight')
  const left = leftRaw.filter(token => usable(token, rightRaw))
  const right = rightRaw.filter(token => usable(token, leftRaw))
  return left.length > 0 && right.length > 0
}

// Mirrors the fire override validation in FlightControls::resolve: the fire key
// may share a trigger (Mouse1 = RT) or the X/RB buttons; those yield in flight.
export function aircraftFireActive(keys: Bindings['keys'], panelKey?: string): boolean {
  const fire = flightKey(keys, 'AircraftFire')
  if (!fire.length) return false
  const yaw = [...flightKey(keys, 'AircraftYawLeft'), ...flightKey(keys, 'AircraftYawRight')]
  const reserved = [...yaw, ...flightKey(keys, 'RightStickMouse'), ...list(keys, 'MoveLeft'), ...list(keys, 'MoveRight'),
    ...list(keys, 'MoveDown'), ...list(keys, 'MoveUp'), ...list(keys, 'LookLeft'), ...list(keys, 'LookRight'),
    ...list(keys, 'LookDown'), ...list(keys, 'LookUp'), ...list(keys, 'Focus')]
  if (rejectedFlightKey(fire[0], panelKey) || slotsOverlap(fire, reserved)) return false
  if (slotsOverlap(fire, flightKey(keys, 'AircraftGear'))) return false
  const pitchOrRoll = ['AircraftPitchForward', 'AircraftPitchBack', 'AircraftRollLeft', 'AircraftRollRight'].flatMap(action => list(keys, action))
  if (slotsOverlap(fire, pitchOrRoll)) return false
  const buttons = padButtonActions.filter(action => action !== 'X' && action !== 'RB').flatMap(action => list(keys, action))
  return !slotsOverlap(fire, buttons)
}

export type BindingConflict = { index: number; others: string[]; reserved?: ReservedShortcut }

// Pass the active panel_key to include reserved flight-key conflicts as well as
// the action-vs-action conflicts. Calling without it keeps the previous output.
export function bindingConflicts(keys: Bindings['keys'], single: string[], panelKey?: string): Map<string, BindingConflict[]> {
  const result = new Map<string, BindingConflict[]>()
  const rollActive = aircraftRollActive(keys, panelKey)
  const fireActive = aircraftFireActive(keys, panelKey)
  const intentional = (a: string, b: string): boolean => {
    const pair = new Set([a, b])
    if (rollActive && pair.size === 2) {
      const yaw = pair.has('AircraftYawLeft') || pair.has('AircraftYawRight')
      const move = pair.has('MoveLeft') || pair.has('MoveRight')
      if (yaw && move) return true
    }
    if (fireActive && pair.size === 2 && pair.has('AircraftFire')) {
      if (pair.has('RT') || pair.has('LT') || pair.has('RB')) return true
    }
    return false
  }
  const slots = Object.entries(keys).flatMap(([action, list]) =>
    (single.includes(action) ? list.slice(0, 1) : list).map((token, index) => ({
      action, index, token, keys: codes(token), contexts: actionContexts[action] ?? [],
    })))
  for (const slot of slots) {
    const others = slots.filter(other => other.action !== slot.action &&
      slot.keys.some(code => other.keys.includes(code)) &&
      slot.contexts.some(ctx => other.contexts.includes(ctx)) &&
      !intentional(slot.action, other.action))
    if (!others.length) continue
    const conflicts = result.get(slot.action) ?? []
    conflicts.push({ index: slot.index, others: [...new Set(others.map(o => o.action))] })
    result.set(slot.action, conflicts)
  }
  if (panelKey !== undefined) {
    for (const slot of slots) {
      if (!flightReservedActions.has(slot.action)) continue
      const reserved = reservedFlightReason(slot.token, panelKey)
      if (!reserved) continue
      const conflicts = result.get(slot.action) ?? []
      conflicts.push({ index: slot.index, others: [], reserved })
      result.set(slot.action, conflicts)
    }
  }
  return result
}
