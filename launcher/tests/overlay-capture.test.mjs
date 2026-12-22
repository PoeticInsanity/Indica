import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'
import * as controls from '../src/controls.ts'
import { t } from '../src/i18n.ts'
import {
  aircraftFireActive, aircraftRollActive, bindingConflicts, bindingDefaults, defaultKeys, detectKeyboardScheme,
  panelKeyCode, reservedShortcut, schemeBaseFor, schemeDiff, schemeIds, schemeKeysFor, schemeLabel,
} from '../src/pages/settings/bindings.ts'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})
const { esc, renderChoices, renderSwitch } = await import('../src/ui.ts')
globalThis.document = { documentElement: {} }

const read = file => readFileSync(new URL(file, import.meta.url), 'utf8')
const plain = value => JSON.parse(JSON.stringify(value))
const bindingsRust = read('../src-tauri/src/bindings.rs')
const singles = JSON.parse(bindingsRust.match(/const SINGLE_KEY_ACTIONS:[^=]+= &(\[[^;]+\]);/)[1].replace(/,\s*\]/, ']'))

function captureFixture({ keys = defaultKeys, values = {}, pendingSettingWrites = {} } = {}) {
  const names = ['formatKeyLabel', 'commitCapturedKey', 'handleBindingClick', 'domKeyToToken']
  const functions = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
  assert.equal(functions.length, names.length)
  const notices = [], saves = [], focused = []
  const state = {
    boot: { singleKeyActions: singles },
    bindingsState: { ...bindingDefaults, enabled: true, keys: structuredClone(keys) },
    values, pendingSettingWrites,
    capturingBind: null,
    drawCalls: 0,
    saveCalls: [],
    drawSettingsTabContent() { state.drawCalls++ },
    el(id) { return { focus() { focused.push(id) } } },
    t: (source, ...args) => args.reduce((out, value, index) => out.replaceAll(`{${index}}`, String(value)), source),
    persistBindings(label) { saves.push(label) },
    rememberSchemeBaseBeforeEdit() {},
    setNotice(text, error) { notices.push([text, !!error]) },
  }
  runInNewContext(launcherScript(functions.map(node => node.getText()).join('\n')), state)
  return { state, notices, saves, focused }
}

function keybindsFixture() {
  const names = ['renderBindingSwitch', 'renderKeybindsTab', 'renderSchemePanel', 'formatSchemeKeys', 'formatKeyLabel']
  const functions = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
  assert.equal(functions.length, names.length)
  const state = {
    bindingsLoading: false, bindingsSource: undefined, bindingsState: undefined,
    bindingConflicts, autoPadLayoutControl: controls.autoPadLayoutControl, keybindGroups: controls.keybindGroups,
    boot: { singleKeyActions: singles }, capturingBind: null, lookKeysOpen: false,
    promptStyleOptions: controls.promptStyleOptions, autoCenterOptions: controls.autoCenterOptions,
    sprintModeOptions: controls.sprintModeOptions, icons: {}, dualsenseFields: [], renderFieldByKey: () => '',
    t, tx: (...args) => esc(t(...args)), esc, renderSwitch, renderChoices,
    detectKeyboardScheme, schemeBaseFor, schemeDiff, schemeIds, schemeKeysFor, schemeLabel, schemeRecord: () => ({}),
    bindingsSchemeBase: undefined, bindingsSchemePreview: undefined,
    values: {}, pendingSettingWrites: {}, persistCalls: [],
    persistBindings(label) { state.persistCalls.push(label) },
  }
  runInNewContext(launcherScript(functions.map(node => node.getText()).join('\n')), state)
  return state
}

function row(html, action) {
  const marker = `<div class="setting-row" data-row-key="${action}">`
  const start = html.indexOf(marker)
  assert.ok(start >= 0, action)
  const ends = [
    html.indexOf('<div class="setting-row" data-row-key=', start + marker.length),
    html.indexOf('<div class="adv-section">', start + marker.length),
  ].filter(index => index > start)
  return html.slice(start, ends.length ? Math.min(...ends) : html.length)
}

test('commitCapturedKey refuses the active overlay key like the F10 menu and writes nothing', () => {
  for (const [values, pending, token, label] of [
    [{}, {}, 'F9', 'F9'],
    [{ panel_key: 'f9' }, {}, 'F9', 'F9'],
    [{ panel_key: 'default' }, {}, 'F9', 'F9'],
    [{ panel_key: 'f12' }, {}, 'F12', 'F12'],
    [{}, { panel_key: 'f12' }, 'f12', 'f12'],
    [{ panel_key: 'pageup' }, {}, '0x21', 'PgUp'],
  ]) {
    const { state, notices, saves, focused } = captureFixture({ values, pendingSettingWrites: pending })
    const before = structuredClone(state.bindingsState.keys)
    for (const index of [null, 0]) {
      state.capturingBind = { action: 'Horn', index }
      state.commitCapturedKey(token)
      assert.equal(state.capturingBind, null, label)
      assert.deepEqual(state.bindingsState.keys, before, label + ' ' + String(index))
      assert.deepEqual(notices.at(-1), [label + ' is used by the performance overlay.', true], label)
      assert.ok(focused.includes(index === null ? 'bind-Horn-add' : 'bind-Horn-0'), label)
    }
    assert.deepEqual(saves, [], label)
    assert.equal(state.drawCalls, 2, label)
  }
})

test('capture accepts F9 when panel_key is off or another key, and accepts other host shortcuts with a warning only', () => {
  const add = (values, pending, action, token) => {
    const fixture = captureFixture({ values, pendingSettingWrites: pending })
    fixture.state.capturingBind = { action, index: null }
    fixture.state.commitCapturedKey(token)
    return fixture
  }
  // F12 is the overlay key: F9 is a normal capture target again.
  let result = add({ panel_key: 'f12' }, {}, 'B', 'F9')
  assert.deepEqual(plain(result.state.bindingsState.keys.B), ['R', 'Backspace', 'F9'])
  assert.deepEqual(result.saves, ['Keybind saved'])
  assert.deepEqual(result.notices, [])
  // Pending panel_key edits count immediately.
  result = add({ panel_key: 'f9' }, { panel_key: 'f12' }, 'B', 'F9')
  assert.deepEqual(plain(result.state.bindingsState.keys.B), ['R', 'Backspace', 'F9'])
  assert.deepEqual(result.notices, [])
  // Off reserves no overlay key: F9 and F12 are both accepted.
  for (const token of ['F9', 'F12']) {
    result = add({ panel_key: 'off' }, {}, 'B', token)
    assert.deepEqual(plain(result.state.bindingsState.keys.B), ['R', 'Backspace', token])
    assert.deepEqual(result.saves, ['Keybind saved'])
  }
  // Fixed host shortcuts are captured (the Keybinds view warns); existing binds are not refused or rewritten.
  for (const token of ['F5', 'F10', 'F11', '0xDB', '0xDD']) {
    result = add({ panel_key: 'f9' }, {}, 'B', token)
    assert.deepEqual(plain(result.state.bindingsState.keys.B), ['R', 'Backspace', token], token)
    assert.deepEqual(result.saves, ['Keybind saved'], token)
  }
  // Replacing an existing single-key slot with F9 works once F9 is not the overlay key.
  result = captureFixture({ values: { panel_key: 'f12' } })
  result.state.capturingBind = { action: 'Horn', index: 0 }
  result.state.commitCapturedKey('F9')
  assert.deepEqual(plain(result.state.bindingsState.keys.Horn), ['F9'])
  assert.deepEqual(result.saves, ['Keybind saved'])
})

test('Esc bind, Delete token and Clear/Remove keep their existing capture and clear behavior', () => {
  const { state, saves, notices } = captureFixture({ keys: { ...defaultKeys, Horn: ['F5'], B: ['R', 'Backspace'] } })
  // Bind Escape key button commits Esc as a normal binding.
  state.capturingBind = { action: 'B', index: null }
  assert.equal(state.handleBindingClick({ dataset: { kbBindEsc: '1' } }), true)
  assert.deepEqual(plain(state.bindingsState.keys.B), ['R', 'Backspace', 'Esc'])
  assert.deepEqual(saves, ['Keybind saved'])
  // Delete stays a captured token (0x2E), never treated as the overlay key.
  state.capturingBind = { action: 'B', index: null }
  state.commitCapturedKey(state.domKeyToToken({ code: 'Delete', key: 'Delete' }))
  assert.deepEqual(plain(state.bindingsState.keys.B), ['R', 'Backspace', 'Esc', '0x2E'])
  assert.deepEqual(notices, [])
  // F-keys and hex navigation keys still translate for capture, Escape stays a cancel outside this path.
  assert.equal(state.domKeyToToken({ code: 'F9', key: 'F9' }), 'F9')
  assert.equal(state.domKeyToToken({ code: 'F12', key: 'F12' }), 'F12')
  assert.equal(state.domKeyToToken({ code: 'PageUp', key: 'PageUp' }), '0x21')
  assert.equal(state.domKeyToToken({ code: 'Escape', key: 'Escape' }), null)
  // Removing a host-shortcut binding still clears just that slot and saves once.
  assert.equal(state.handleBindingClick({ dataset: { kbRemove: 'Horn', kbIndex: '0' } }), true)
  assert.deepEqual(plain(state.bindingsState.keys.Horn), [])
  assert.deepEqual(saves, ['Keybind saved', 'Keybind saved', 'Keybind removed'])
})

test('host-shortcut collisions warn without rewriting or deleting any binding', () => {
  const keys = {
    ...defaultKeys, Horn: ['F5'], Handbrake: ['F11'], X: ['Space', '0xDB'],
    Headlights: ['F10'], QuickThrow: ['F9'], B: ['R', '0xDD'], AircraftYawLeft: ['F5'],
  }
  const snapshot = structuredClone(keys)
  assert.equal(bindingConflicts(keys, singles).size, 0)
  const conflicts = bindingConflicts(keys, singles, 'f9')
  assert.deepEqual(conflicts.get('Horn'), [{ index: 0, others: [], reserved: 'shortcut' }])
  assert.deepEqual(conflicts.get('Handbrake'), [{ index: 0, others: [], reserved: 'shortcut' }])
  assert.deepEqual(conflicts.get('X'), [{ index: 1, others: [], reserved: 'shortcut' }])
  assert.deepEqual(conflicts.get('Headlights'), [{ index: 0, others: [], reserved: 'shortcut' }])
  assert.deepEqual(conflicts.get('QuickThrow'), [{ index: 0, others: [], reserved: 'overlay' }])
  assert.deepEqual(conflicts.get('B'), [{ index: 1, others: [], reserved: 'shortcut' }])
  assert.deepEqual(conflicts.get('AircraftYawLeft'), [{ index: 0, others: [], reserved: 'shortcut' }])
  assert.deepEqual(keys, snapshot)
  // A new overlay key moves the overlay collision and releases F9.
  const custom = bindingConflicts({ ...defaultKeys, Horn: ['F9'], B: ['R', 'F12'] }, singles, 'f12')
  assert.equal(custom.has('Horn'), false)
  assert.deepEqual(custom.get('B'), [{ index: 1, others: [], reserved: 'overlay' }])
  // Off reserves no overlay key; fixed shortcuts still warn.
  const off = bindingConflicts({ ...defaultKeys, Horn: ['F9'], B: ['R', 'F12'], Handbrake: ['F11'] }, singles, 'off')
  assert.equal(off.has('Horn'), false)
  assert.equal(off.has('B'), false)
  assert.deepEqual(off.get('Handbrake'), [{ index: 0, others: [], reserved: 'shortcut' }])
  // F11 is the overlay key when selected, so its collision is the hard overlay kind.
  assert.deepEqual(bindingConflicts({ ...defaultKeys, Handbrake: ['F11'] }, singles, 'f11').get('Handbrake'),
    [{ index: 0, others: [], reserved: 'overlay' }])
  // A rejected roll key gets one warning (no duplicate) and drops the override, exposing yaw/steer.
  const roll = bindingConflicts({ ...defaultKeys, AircraftRollLeft: ['F5'] }, singles, 'f9')
  assert.equal(aircraftRollActive({ ...defaultKeys, AircraftRollLeft: ['F5'] }, 'f9'), false)
  assert.deepEqual(roll.get('AircraftRollLeft'), [{ index: 0, others: [], reserved: 'shortcut' }])
  assert.ok(roll.get('AircraftYawLeft')?.some(conflict => conflict.others.includes('MoveLeft')))
  assert.equal(reservedShortcut('F11', 'f9'), 'shortcut')
  assert.equal(reservedShortcut('F9', 'off'), null)
  assert.equal(reservedShortcut('F9', 'f12'), null)
  assert.equal(reservedShortcut('F12', 'f12'), 'overlay')
  assert.equal(panelKeyCode('f9'), 0x78)
})

test('renderKeybindsTab shows host-shortcut warnings without deleting existing binds', () => {
  const state = keybindsFixture()
  const keys = {
    ...defaultKeys, Horn: ['F5'], Handbrake: ['F11'], X: ['Space', '0xDB'],
    Headlights: ['F10'], QuickThrow: ['F9'], B: ['R', '0xDD'],
  }
  state.bindingsState = { ...bindingDefaults, enabled: true, keys: structuredClone(keys) }
  state.values = { panel_key: 'f9' }
  let html = state.renderKeybindsTab()
  assert.match(row(html, 'Horn'), /F5 is reserved for a built-in shortcut\./)
  assert.match(row(html, 'Handbrake'), /F11 is reserved for a built-in shortcut\./)
  assert.match(row(html, 'Headlights'), /F10 is reserved for a built-in shortcut\./)
  assert.match(row(html, 'QuickThrow'), /F9 is used by the performance overlay\./)
  assert.match(row(html, 'B'), /\] is reserved for a built-in shortcut\./)
  assert.match(row(html, 'B'), /data-kb-remove="B" data-kb-index="1"/)
  assert.deepEqual(state.bindingsState.keys, keys)
  assert.deepEqual(state.persistCalls, [])
  // Turning the overlay off drops only the overlay warning; fixed shortcuts still warn.
  state.values = { panel_key: 'off' }
  html = state.renderKeybindsTab()
  assert.doesNotMatch(row(html, 'QuickThrow'), /performance overlay/)
  assert.match(row(html, 'Horn'), /F5 is reserved for a built-in shortcut\./)
  // A pending panel_key change updates the warning immediately (F10 is never a valid overlay key).
  state.pendingSettingWrites = { panel_key: 'f12' }
  state.bindingsState.keys = { ...keys, B: ['R', '0xDD', 'F12'] }
  html = state.renderKeybindsTab()
  assert.match(row(html, 'B'), /F12 is used by the performance overlay\./)
  assert.match(row(html, 'B'), /\] is reserved for a built-in shortcut\./)
  assert.match(row(html, 'Headlights'), /F10 is reserved for a built-in shortcut\./)
  assert.deepEqual(state.bindingsState.keys, { ...keys, B: ['R', '0xDD', 'F12'] })
  assert.deepEqual(state.persistCalls, [])
})

test('panel_key absent from settings degrades exactly to the static F9 semantics', () => {
  const flight = (roll, fire = 'Mouse1') => ({
    ...defaultKeys, AircraftRollLeft: [roll], AircraftRollRight: ['Num6'], AircraftFire: [fire],
  })
  // Old static rc.2 rule: F5-F10 and [ / ] are refused for roll/fire, F11 and F12 are accepted.
  assert.equal(panelKeyCode(undefined), 0x78)
  assert.equal(panelKeyCode(undefined), panelKeyCode('default'))
  assert.equal(panelKeyCode(undefined), panelKeyCode('f9'))
  for (const panelKey of [undefined, 'default']) {
    for (const token of ['F5', 'F6', 'F7', 'F8', 'F9', 'F10', '0xDB', '0xDD']) {
      assert.equal(aircraftRollActive(flight(token), panelKey), false, String(panelKey) + ' ' + token)
      assert.equal(aircraftFireActive(flight('Num4', token), panelKey), false, String(panelKey) + ' ' + token)
    }
    assert.equal(aircraftRollActive(flight('F11'), panelKey), true)
    assert.equal(aircraftFireActive(flight('Num4', 'F11'), panelKey), true)
    assert.equal(aircraftRollActive(flight('F12'), panelKey), true)
    assert.equal(aircraftFireActive(flight('Num4', 'F12'), panelKey), true)
  }
  // Without a panel_key the conflict output matches the explicit F9 choice: F9 is the overlay key,
  // fixed host shortcuts (including F11) warn, and F12 stays free.
  const keys = {
    ...defaultKeys, Horn: ['F9'], Handbrake: ['F11'], QuickThrow: ['F12'],
    B: ['R', 'F10'], X: ['Space', '0xDB'], Headlights: ['F5'],
  }
  const fallback = bindingConflicts(keys, singles, 'default')
  assert.deepEqual(fallback, bindingConflicts(keys, singles, 'f9'))
  assert.equal(bindingConflicts(keys, singles).has('Horn'), false)
  assert.deepEqual(fallback.get('Horn'), [{ index: 0, others: [], reserved: 'overlay' }])
  assert.deepEqual(fallback.get('Handbrake'), [{ index: 0, others: [], reserved: 'shortcut' }])
  assert.deepEqual(fallback.get('Headlights'), [{ index: 0, others: [], reserved: 'shortcut' }])
  assert.deepEqual(fallback.get('B'), [{ index: 1, others: [], reserved: 'shortcut' }])
  assert.equal(fallback.has('QuickThrow'), false)
  // An rc.2-style settings state without panel_key (or pending writes) refuses F9 capture and accepts F12.
  const rc2 = captureFixture({ values: {} })
  delete rc2.state.values
  delete rc2.state.pendingSettingWrites
  rc2.state.capturingBind = { action: 'Horn', index: 0 }
  rc2.state.commitCapturedKey('F9')
  assert.deepEqual(plain(rc2.state.bindingsState.keys.Horn), ['G'])
  assert.deepEqual(rc2.notices, [['F9 is used by the performance overlay.', true]])
  assert.deepEqual(rc2.saves, [])
  rc2.state.capturingBind = { action: 'B', index: null }
  rc2.state.commitCapturedKey('F12')
  assert.deepEqual(plain(rc2.state.bindingsState.keys.B), ['R', 'Backspace', 'F12'])
  assert.deepEqual(rc2.saves, ['Keybind saved'])
  // The Keybinds view renders the same static F9 hint when the state carries no panel_key at all.
  for (const absent of [true, false]) {
    const view = keybindsFixture()
    if (absent) {
      delete view.values
      delete view.pendingSettingWrites
    }
    view.bindingsState = {
      ...bindingDefaults, enabled: true,
      keys: structuredClone({ ...defaultKeys, AircraftFire: ['F9'], AircraftRollLeft: ['F12'], AircraftRollRight: ['Num6'] }),
    }
    const html = view.renderKeybindsTab()
    assert.match(row(html, 'AircraftFire'), /F9 is used by the performance overlay\./)
    assert.doesNotMatch(row(html, 'AircraftRollLeft'), /performance overlay|built-in shortcut/)
    assert.doesNotMatch(row(html, 'AircraftYawLeft'), /Also bound to Move left/, String(absent))
  }
})
