import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'
import * as controls from '../src/controls.ts'
import { LAUNCHER_LANGUAGES, setLanguage, t } from '../src/i18n.ts'
import {
  aircraftFireActive, aircraftRollActive, bindingConflicts, bindingDefaults, defaultKeys, detectKeyboardScheme,
  panelKeyCode, schemeBaseFor, schemeDiff, schemeIds, schemeKeysFor, schemeLabel,
} from '../src/pages/settings/bindings.ts'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})
const { esc, renderChoices, renderSwitch } = await import('../src/ui.ts')
globalThis.document = { documentElement: {} }

const read = file => readFileSync(new URL(file, import.meta.url), 'utf8')
const bindingsRust = read('../src-tauri/src/bindings.rs')
const singles = JSON.parse(bindingsRust.match(/const SINGLE_KEY_ACTIONS:[^=]+= &(\[[^;]+\]);/)[1].replace(/,\s*\]/, ']'))
const titleRust = read('../../crates/larp-game/src/settings.rs').replaceAll('\r\n', '\n')
const runtimePanelKeys = [...titleRust.match(/const PANEL_KEYS: &\[Choice\] = &\[([\s\S]*?)\n\];/)[1]
  .matchAll(/c\("([^"]+)",\s*(0x[0-9a-fA-F]+|\d+)\s+as f64\)/g)].map(([, name, value]) => [name, Number(value)])

const flightKeys = (roll, fire = 'Mouse1') => ({
  ...defaultKeys, AircraftRollLeft: [roll], AircraftRollRight: ['Num6'], AircraftFire: [fire],
})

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

test('panel_key choices and fallback mirror the runtime PANEL_KEYS list', () => {
  assert.equal(runtimePanelKeys.length, 20)
  assert.deepEqual(runtimePanelKeys.map(([name]) => name), [
    'f1', 'f2', 'f3', 'f4', 'f5', 'f6', 'f7', 'f8', 'f9', 'f11', 'f12',
    'insert', 'home', 'end', 'pageup', 'pagedown', 'pause', 'scrolllock', 'printscreen', 'off',
  ])
  for (const [name, value] of runtimePanelKeys) assert.equal(panelKeyCode(name), value, name)
  assert.equal(panelKeyCode('F12'), 0x7b)
  assert.equal(panelKeyCode('off'), 0)
  // Missing, default or unknown values fall back to F9 exactly like the runtime default;
  // F10 is never a valid overlay key.
  for (const missing of [undefined, '', 'default', 'DEFAULT', 'f10', 'F10', 'not-a-key']) {
    assert.equal(panelKeyCode(missing), 0x78, String(missing))
  }
})

test('panel_key f9 keeps the previous static F5–F10 flight-key reservation', () => {
  assert.equal(aircraftRollActive(flightKeys('F9')), false)
  assert.equal(aircraftRollActive(flightKeys('F9'), 'f9'), false)
  assert.equal(aircraftRollActive(flightKeys('F9'), 'default'), false)
  assert.equal(aircraftFireActive(flightKeys('Num4', 'F9')), false)
  assert.equal(aircraftFireActive(flightKeys('Num4', 'F9'), 'f9'), false)
  assert.equal(aircraftRollActive(flightKeys('Num4')), true)
  assert.equal(aircraftFireActive(flightKeys('Num4')), true)
  for (const token of ['F5', 'F6', 'F7', 'F8', 'F9', 'F10', '0xDB', '0xDD']) {
    assert.equal(aircraftRollActive(flightKeys(token), 'f9'), false, token)
    assert.equal(aircraftFireActive(flightKeys('Num4', token), 'f9'), false, token)
  }
})

test('panel_key f12 reserves F12 for the overlay and releases F9 for flight keys', () => {
  assert.equal(aircraftRollActive(flightKeys('F12'), 'f12'), false)
  assert.equal(aircraftFireActive(flightKeys('Num4', 'F12'), 'f12'), false)
  assert.equal(aircraftRollActive(flightKeys('F9'), 'f12'), true)
  assert.equal(aircraftFireActive(flightKeys('Num4', 'F9'), 'f12'), true)
  for (const token of ['F5', 'F6', 'F7', 'F8', 'F10', '0xDB', '0xDD']) {
    assert.equal(aircraftRollActive(flightKeys(token), 'f12'), false, token)
    assert.equal(aircraftFireActive(flightKeys('Num4', token), 'f12'), false, token)
  }
  // F11 is not part of the flight reservation unless it is the active overlay key.
  assert.equal(aircraftRollActive(flightKeys('F11'), 'f12'), true)
  assert.equal(aircraftFireActive(flightKeys('Num4', 'F11'), 'f12'), true)
  assert.equal(aircraftRollActive(flightKeys('F11'), 'f11'), false)
  assert.equal(aircraftFireActive(flightKeys('Num4', 'F11'), 'f11'), false)
})

test('panel_key off reserves no overlay key while fixed flight shortcuts stay reserved', () => {
  assert.equal(aircraftRollActive(flightKeys('F9'), 'off'), true)
  assert.equal(aircraftFireActive(flightKeys('Num4', 'F9'), 'off'), true)
  assert.equal(aircraftRollActive(flightKeys('F12'), 'off'), true)
  assert.equal(aircraftFireActive(flightKeys('Num4', 'F12'), 'off'), true)
  assert.equal(aircraftRollActive(flightKeys('F11'), 'off'), true)
  for (const token of ['F5', 'F6', 'F7', 'F8', 'F10', '0x74', '0x79', '0xDB', '0xDD']) {
    assert.equal(aircraftRollActive(flightKeys(token), 'off'), false, token)
    assert.equal(aircraftFireActive(flightKeys('Num4', token), 'off'), false, token)
  }
})

test('bindingConflicts reports reserved flight keys only when the active panel_key is supplied', () => {
  const rollF9 = { ...defaultKeys, AircraftRollLeft: ['F9'] }
  assert.equal(bindingConflicts(rollF9, singles).has('AircraftRollLeft'), false)
  assert.equal(bindingConflicts(rollF9, singles, 'f9').has('AircraftRollLeft'), true)
  assert.deepEqual(bindingConflicts(rollF9, singles, 'f9').get('AircraftRollLeft'), [{ index: 0, others: [], reserved: 'overlay' }])
  assert.equal(bindingConflicts(rollF9, singles, 'f12').has('AircraftRollLeft'), false)
  const rollF12 = { ...defaultKeys, AircraftRollLeft: ['F12'] }
  assert.equal(bindingConflicts(rollF12, singles, 'f9').has('AircraftRollLeft'), false)
  assert.deepEqual(bindingConflicts(rollF12, singles, 'f12').get('AircraftRollLeft'), [{ index: 0, others: [], reserved: 'overlay' }])
  const pitchF5 = { ...defaultKeys, AircraftPitchForward: ['F5', 'Num8'] }
  assert.deepEqual(bindingConflicts(pitchF5, singles, 'f9').get('AircraftPitchForward'), [{ index: 0, others: [], reserved: 'shortcut' }])
  const fireF10 = { ...defaultKeys, AircraftFire: ['F10'] }
  assert.equal(aircraftFireActive(fireF10, 'f9'), false)
  assert.deepEqual(bindingConflicts(fireF10, singles, 'f9').get('AircraftFire'), [{ index: 0, others: [], reserved: 'shortcut' }])
})

test('renderKeybindsTab uses the live panel_key for flight validation and hints without rewriting bindings', async () => {
  await setLanguage('en', null)
  const state = keybindsFixture()
  const keys = { ...defaultKeys, AircraftRollLeft: ['F12'], AircraftRollRight: ['Num6'], AircraftFire: ['F9'] }
  state.bindingsState = { ...bindingDefaults, enabled: true, keys: structuredClone(keys) }

  // Absent panel_key falls back to F9: the F9 fire override is refused with its reason
  // while the F12 roll pair stays active.
  let html = state.renderKeybindsTab()
  assert.match(row(html, 'AircraftFire'), /F9 is used by the performance overlay\./)
  assert.doesNotMatch(row(html, 'AircraftRollLeft'), /performance overlay/)
  assert.doesNotMatch(row(html, 'AircraftYawLeft'), /Also bound to Move left/)

  // A live edit in Settings → Display wins while it is still pending (no restart).
  state.pendingSettingWrites = { panel_key: 'f12' }
  html = state.renderKeybindsTab()
  assert.match(row(html, 'AircraftRollLeft'), /F12 is used by the performance overlay\./)
  assert.doesNotMatch(row(html, 'AircraftFire'), /performance overlay/)
  assert.match(row(html, 'AircraftYawLeft'), /Also bound to Move left/)
  assert.match(row(html, 'AircraftRollLeft'), /data-kb-remove="AircraftRollLeft"/)

  // After the write completes, saved values drive the same validation.
  state.pendingSettingWrites = {}
  state.values = { panel_key: 'f12' }
  html = state.renderKeybindsTab()
  assert.match(row(html, 'AircraftRollLeft'), /F12 is used by the performance overlay\./)
  assert.doesNotMatch(row(html, 'AircraftFire'), /performance overlay/)

  // Off releases every overlay key: both F9 and F12 are usable flight keys again.
  state.values = { panel_key: 'off' }
  html = state.renderKeybindsTab()
  assert.doesNotMatch(html, /is used by the performance overlay/)
  assert.doesNotMatch(row(html, 'AircraftYawLeft'), /Also bound to Move left/)

  // Fixed host shortcuts remain rejected for flight slots on every panel_key choice.
  state.values = { panel_key: 'off' }
  state.bindingsState.keys = { ...keys, AircraftPitchForward: ['F10'] }
  html = state.renderKeybindsTab()
  assert.match(row(html, 'AircraftPitchForward'), /F10 is reserved for a built-in shortcut\./)

  // Rendering never edits bindings or persists the file.
  assert.deepEqual(state.bindingsState.keys, { ...keys, AircraftPitchForward: ['F10'] })
  assert.deepEqual(state.persistCalls, [])
})

test('overlay and built-in shortcut warnings are translated in all 13 locales', async () => {
  const messages = [
    ['{0} is used by the performance overlay.', 'F9 is used by the performance overlay.'],
    ['{0} is reserved for a built-in shortcut.', 'F5 is reserved for a built-in shortcut.'],
  ]
  const languages = LAUNCHER_LANGUAGES.map(([code]) => code).filter(code => !['auto', 'en'].includes(code))
  assert.equal(languages.length, 13)
  for (const lang of languages) {
    const catalog = (await import('../src/locales/' + lang + '.ts')).default
    for (const [key] of messages) {
      assert.ok(catalog[key]?.trim(), lang + ' missing ' + key)
      assert.notEqual(catalog[key], key, lang + ' untranslated ' + key)
      assert.deepEqual(catalog[key].match(/\{\d\}/g)?.sort(), ['{0}'], lang + ' ' + key)
    }
  }
  const state = keybindsFixture()
  state.bindingsState = {
    ...bindingDefaults, enabled: true,
    keys: { ...defaultKeys, AircraftRollLeft: ['F9'], AircraftRollRight: ['Num6'], AircraftPitchForward: ['F5'] },
  }
  try {
    for (const lang of languages) {
      await setLanguage(lang, null)
      const catalog = (await import('../src/locales/' + lang + '.ts')).default
      const html = state.renderKeybindsTab()
      for (const [key, value] of [['{0} is used by the performance overlay.', 'F9'], ['{0} is reserved for a built-in shortcut.', 'F5']]) {
        assert.equal(t(key), catalog[key], lang + ' ' + key)
        assert.ok(html.includes(esc(t(key, value))), lang + ' ' + key)
      }
    }
  } finally {
    await setLanguage('en', null)
  }
})
