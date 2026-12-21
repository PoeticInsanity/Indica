import assert from 'node:assert/strict'
import test from 'node:test'
import { setImmediate as tick } from 'node:timers/promises'

const plain = value => JSON.parse(JSON.stringify(value))
import { Script } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'
import * as controls from '../src/controls.ts'
import {
  bindingDefaults, defaultKeys, detectKeyboardScheme, modernKeys, schemeBaseFor, schemeIds, schemeKeysFor, schemeLabel,
  schemeDiff,
} from '../src/pages/settings/bindings.ts'

const STORE_KEY = 'larp-kbm-schemes-v1'
const names = [
  'bindingPaths', 'applyBindings', 'refreshBindings', 'persistBindings',
  'schemeStore', 'writeSchemeStore', 'schemePath', 'schemeRecord', 'restoreSchemeStore',
  'rememberSchemeBaseBeforeEdit', 'applyKeyboardScheme', 'restoreCustomLayout', 'resetKeyboardScheme',
  'factoryResetBindings', 'confirmFactoryReset', 'formatSchemeKeys', 'formatKeyLabel', 'renderSchemePanel', 'handleBindingClick',
]
const handlers = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
assert.equal(handlers.length, names.length)
const script = new Script(launcherScript(handlers.map(node => node.getText()).join('\n')), { filename: 'launcher:kbm-schemes' })

function memoryStorage() {
  const data = new Map()
  return {
    getItem: key => data.has(key) ? data.get(key) : null,
    setItem: (key, value) => { data.set(key, String(value)) },
    dump: () => Object.fromEntries(data),
  }
}

function fixture({ keys = schemeKeysFor('classic'), path = 'D:/Games/Test/bindings.ini', stored = undefined, answer = 'cancel' } = {}) {
  const storage = memoryStorage()
  if (stored) storage.setItem(STORE_KEY, JSON.stringify(stored))
  const calls = [], saved = [], notices = []
  let rejectWith = null
  let dialogAnswer = answer
  let dialogs = 0
  const bindings = () => ({ enabled: true, ...structuredClone(bindingDefaults), keys: structuredClone(keys) })
  const state = {
    SCHEME_STORE_KEY: STORE_KEY,
    localStorage: storage, structuredClone,
    config: { paths: { bindings: '', gameDir: 'game', dataDir: 'data' } },
    bindingsState: undefined, bindingsSource: undefined, bindingsLoading: false, bindingsError: undefined,
    bindingsSaveTimer: undefined, bindingsRevision: 0, bindingsQueue: Promise.resolve(), bindingsSchemeBase: undefined,
    bindingsSchemePreview: undefined, capturingBind: null, tab: 'Settings', settingsTab: 'keybinds', savingCount: 0,
    saveError: undefined, changedOnly: false,
    window: { clearTimeout() {} }, t: String,
    tx: (source, ...args) => args.reduce((out, value, index) => out.replaceAll(`{${index}}`, String(value)), source),
    esc: String, keybindGroups: controls.keybindGroups, icons: {}, lookKeysOpen: false,
    promptStyleOptions: controls.promptStyleOptions, autoCenterOptions: controls.autoCenterOptions,
    sprintModeOptions: controls.sprintModeOptions, boot: { singleKeyActions: [] },
    renderBindingSwitch: () => '', renderChoices: () => '', renderSwitch: () => '', renderSubviewLink: () => '',
    drawSettingsTabContent() {}, syncSettingsCounts() {}, updateSyncPill() {},
    setNotice(text, error) { notices.push([text, !!error]) }, flashSaved(label) { saved.push(label) },
    reportSaveFailure(error) { state.failure = error }, el: () => null, saveConfig() {},
    detectKeyboardScheme, schemeBaseFor, schemeDiff, schemeIds, schemeKeysFor, schemeLabel,
    document: {
      body: { append() {} },
      createElement() {
        dialogs++
        const dialog = {
          innerHTML: '', returnValue: '',
          closeListener: null,
          addEventListener(type, fn) { if (type === 'close') dialog.closeListener = fn },
          setAttribute() {}, remove() {},
          showModal() {
            assert.match(dialog.innerHTML, /reset-heading/)
            dialog.returnValue = dialogAnswer
            dialog.closeListener?.()
          },
        }
        return dialog
      },
    },
    setReject(error) { rejectWith = error },
    setDialogAnswer(value) { dialogAnswer = value },
    dialogCount: () => dialogs,
    invoke(command, args) {
      calls.push([command, structuredClone(args)])
      if (rejectWith) return Promise.reject(rejectWith)
      if (command === 'load_bindings') return { source: { path, digest: 'load-digest' }, bindings: bindings(), error: null }
      if (command === 'save_bindings') {
        return { source: { path, digest: 'save-' + calls.length }, bindings: structuredClone(args.bindings), error: null }
      }
      if (command === 'reset_bindings') {
        return {
          source: { path, digest: 'reset-' + calls.length },
          bindings: { enabled: true, ...structuredClone(bindingDefaults), keys: schemeKeysFor('classic') }, error: null,
        }
      }
      throw new Error('unexpected command ' + command)
    },
  }
  script.runInNewContext(state)
  return { state, storage, calls, saved, notices }
}

test('scheme preview only applies on Apply, snapshots the custom layout and restores it', async () => {
  const customKeys = { ...schemeKeysFor('modern'), Horn: ['G'], QuickThrow: ['T'] }
  const { state, calls, saved } = fixture({ keys: customKeys })
  await state.refreshBindings()
  assert.equal(detectKeyboardScheme(state.bindingsState.keys), 'custom')
  assert.equal(state.bindingsSource.path, 'D:/Games/Test/bindings.ini')
  const loads = calls.length
  state.bindingsSchemePreview = 'classic'
  assert.equal(calls.length, loads)
  assert.deepEqual(plain(state.bindingsState.keys), customKeys)
  let html = state.renderSchemePanel(state.bindingsState)
  assert.match(html, /data-kb-scheme="classic"/)
  assert.match(html, /data-kb-scheme="modern"/)
  assert.match(html, /data-kb-scheme-apply="1"/)
  assert.match(html, /data-kb-scheme-cancel="1"/)
  assert.match(html, /Custom \(based on Modern\)/)
  assert.match(html, /Changes from your current layout/)
  assert.match(html, /data-kb-reset-scheme="1"/)
  assert.match(html, /data-kb-factory-reset="1"/)
  assert.doesNotMatch(html, /data-kb-restore-custom="1"/)
  state.bindingsSchemePreview = undefined
  html = state.renderSchemePanel(state.bindingsState)
  assert.doesNotMatch(html, /data-kb-scheme-apply/)
  for (const id of schemeIds) assert.equal(typeof schemeLabel(id), 'string')

  // Apply Classic explicitly replaces only the keys.
  state.bindingsState.sensitivity = 0.2
  state.bindingsSchemePreview = 'classic'
  await state.applyKeyboardScheme()
  assert.equal(calls.at(-1)[0], 'save_bindings')
  assert.deepEqual(calls.at(-1)[1].bindings.keys, defaultKeys)
  assert.equal(calls.at(-1)[1].bindings.sensitivity, 0.2)
  assert.deepEqual(plain(state.bindingsState.keys), defaultKeys)
  assert.equal(detectKeyboardScheme(state.bindingsState.keys), 'classic')
  assert.equal(state.bindingsSchemeBase, 'classic')
  assert.deepEqual(saved, ['Keyboard scheme applied'])
  let record = state.schemeRecord()
  assert.equal(record.base, 'classic')
  assert.deepEqual(plain(record.snapshot.keys), customKeys)
  assert.equal(record.snapshot.base, 'modern')
  html = state.renderSchemePanel(state.bindingsState)
  assert.match(html, /data-kb-restore-custom="1"/)
  assert.match(html, /Current scheme|Classic/)

  // Classic -> Modern keeps the previous custom snapshot.
  state.bindingsSchemePreview = 'modern'
  await state.applyKeyboardScheme()
  assert.deepEqual(calls.at(-1)[1].bindings.keys, modernKeys)
  assert.equal(detectKeyboardScheme(state.bindingsState.keys), 'modern')
  record = state.schemeRecord()
  assert.equal(record.base, 'modern')
  assert.deepEqual(plain(record.snapshot.keys), customKeys)
  // Full Modern -> Classic -> Modern roundtrip through the save path.
  state.bindingsSchemePreview = 'classic'
  await state.applyKeyboardScheme()
  assert.deepEqual(calls.at(-1)[1].bindings.keys, defaultKeys)
  state.bindingsSchemePreview = 'modern'
  await state.applyKeyboardScheme()
  assert.deepEqual(calls.at(-1)[1].bindings.keys, modernKeys)
  // Re-applying the current scheme writes nothing.
  const applied = calls.length
  state.bindingsSchemePreview = 'modern'
  await state.applyKeyboardScheme()
  assert.equal(calls.length, applied)

  // Restore the previous custom layout.
  await state.restoreCustomLayout()
  assert.deepEqual(plain(state.bindingsState.keys), customKeys)
  assert.equal(detectKeyboardScheme(state.bindingsState.keys), 'custom')
  assert.equal(state.bindingsSchemeBase, 'modern')
  assert.equal(state.schemeRecord().snapshot, undefined)
  assert.equal(state.schemeRecord().base, 'modern')
  assert.deepEqual(calls.at(-1)[1].bindings.keys, customKeys)
  assert.equal(state.bindingsState.sensitivity, 0.2)

  // Scheme memory is scoped to the bindings file path.
  assert.deepEqual(Object.keys(state.schemeStore()), ['D:/Games/Test/bindings.ini'])
  state.bindingsSource.path = 'D:/Games/Other/bindings.ini'
  assert.deepEqual(plain(state.schemeRecord()), {})
})

test('custom edits remember the edited base for per-key resets and Reset scheme', async () => {
  const { state, calls } = fixture({ keys: schemeKeysFor('classic') })
  await state.refreshBindings()
  state.bindingsSchemePreview = 'modern'
  state.rememberSchemeBaseBeforeEdit()
  assert.equal(state.bindingsSchemePreview, undefined)
  state.bindingsState.keys.Horn = ['Z']
  assert.equal(detectKeyboardScheme(state.bindingsState.keys), 'custom')
  assert.equal(state.schemeRecord().base, 'classic')
  // Reset scheme restores Classic keys only, snapshots the custom layout.
  state.bindingsState.sensitivity = 0.42
  state.bindingsState.invertY = true
  await state.resetKeyboardScheme()
  assert.deepEqual(plain(state.bindingsState.keys), defaultKeys)
  assert.equal(state.bindingsState.sensitivity, 0.42)
  assert.equal(state.bindingsState.invertY, true)
  assert.equal(state.schemeRecord().base, 'classic')
  assert.deepEqual(plain(state.schemeRecord().snapshot.keys.Horn), ['Z'])
  assert.equal(detectKeyboardScheme(state.bindingsState.keys), 'classic')
  assert.equal(calls.at(-1)[0], 'save_bindings')
  // Restore brings the custom layout back with its remembered base.
  await state.restoreCustomLayout()
  assert.deepEqual(plain(state.bindingsState.keys.Horn), ['Z'])
  assert.equal(state.schemeRecord().base, 'classic')
  assert.equal(detectKeyboardScheme(state.bindingsState.keys), 'custom')
  // A pre-change Custom file with no remembered base resets to Modern.
  const legacy = fixture({ keys: { ...schemeKeysFor('modern'), Horn: ['Z'] } })
  await legacy.state.refreshBindings()
  assert.equal(legacy.state.bindingsSchemeBase, undefined)
  await legacy.state.resetKeyboardScheme()
  assert.deepEqual(plain(legacy.state.bindingsState.keys), modernKeys)
  assert.equal(legacy.state.schemeRecord().base, 'modern')
  assert.deepEqual(plain(legacy.state.schemeRecord().snapshot.keys.Horn), ['Z'])
})

test('failed scheme saves keep the previous layout, base and snapshot', async () => {
  const customKeys = { ...schemeKeysFor('modern'), Horn: ['Z'] }
  const { state, calls, saved } = fixture({ keys: customKeys })
  await state.refreshBindings()
  state.bindingsSchemePreview = 'classic'
  state.setReject(new Error('disk full'))
  await state.applyKeyboardScheme()
  assert.deepEqual(plain(state.bindingsState.keys), customKeys)
  assert.equal(state.bindingsSchemeBase, undefined)
  assert.deepEqual(plain(state.schemeRecord()), {})
  assert.ok(state.failure instanceof Error)
  assert.deepEqual(saved, [])
  // External edit: bindings-changed clears the stale draft, scheme memory unchanged.
  const before = calls.length
  state.setReject('bindings-changed')
  state.bindingsSchemePreview = 'classic'
  await state.applyKeyboardScheme()
  assert.equal(state.bindingsState, undefined)
  assert.match(state.bindingsError, /Bindings changed on disk/)
  assert.deepEqual(plain(state.schemeRecord()), {})
  assert.ok(calls.length > before)
  // Reload recovers and the scheme applies again.
  state.setReject(null)
  await state.refreshBindings()
  state.bindingsSchemePreview = 'classic'
  await state.applyKeyboardScheme()
  assert.deepEqual(plain(state.bindingsState.keys), defaultKeys)
  assert.equal(saved.at(-1), 'Keyboard scheme applied')
  assert.deepEqual(plain(state.schemeRecord().snapshot.keys), customKeys)
})

test('factory reset asks for confirmation, resets to Classic and clears scheme memory', async () => {
  const customKeys = { ...schemeKeysFor('modern'), Horn: ['Z'] }
  const { state, calls, saved } = fixture({ keys: customKeys })
  await state.refreshBindings()
  state.bindingsSchemePreview = 'classic'
  await state.applyKeyboardScheme()
  assert.ok(state.schemeRecord().snapshot)
  state.bindingsState.invertY = true
  saved.length = 0
  // Cancel keeps everything.
  state.setDialogAnswer('cancel')
  await state.factoryResetBindings()
  assert.ok(!calls.some(([op]) => op === 'reset_bindings'))
  assert.ok(state.schemeRecord().snapshot)
  assert.equal(state.dialogCount(), 1)
  // Confirm: full reset through the existing reset_bindings path to Classic defaults.
  state.setDialogAnswer('reset')
  await state.factoryResetBindings()
  const resetCall = calls.find(([op]) => op === 'reset_bindings')
  assert.ok(resetCall)
  assert.equal(resetCall[1].expected.path, 'D:/Games/Test/bindings.ini')
  assert.equal(state.dialogCount(), 2)
  assert.deepEqual(plain(state.schemeStore()), {})
  assert.equal(state.bindingsSchemeBase, undefined)
  assert.deepEqual(plain(state.bindingsState.keys), defaultKeys)
  assert.equal(detectKeyboardScheme(state.bindingsState.keys), 'classic')
  assert.equal(state.bindingsState.invertY, false)
  assert.equal(state.bindingsState.sensitivity, bindingDefaults.sensitivity)
  assert.equal(saved.at(-1), 'Keybinds reset')

  // A failed factory reset keeps the stored base and snapshot.
  const stored = {
    'D:/Games/Test/bindings.ini': {
      base: 'classic',
      snapshot: { keys: customKeys, base: 'modern' },
    },
  }
  const failed = fixture({ keys: customKeys, stored })
  await failed.state.refreshBindings()
  failed.state.setDialogAnswer('reset')
  failed.state.setReject(new Error('write failed'))
  await failed.state.factoryResetBindings()
  assert.deepEqual(plain(failed.state.schemeStore()['D:/Games/Test/bindings.ini']), stored['D:/Games/Test/bindings.ini'])
  assert.equal(failed.state.bindingsSchemeBase, 'classic')
  assert.deepEqual(plain(failed.state.bindingsState.keys), customKeys)
})

test('scheme buttons preview, cancel and apply through handleBindingClick', async () => {
  const { state, calls } = fixture({ keys: schemeKeysFor('classic') })
  await state.refreshBindings()
  const click = dataset => state.handleBindingClick({ dataset })
  click({ kbScheme: 'modern' })
  assert.equal(state.bindingsSchemePreview, 'modern')
  assert.ok(!calls.some(([op]) => op === 'save_bindings'))
  click({ kbSchemeCancel: '1' })
  assert.equal(state.bindingsSchemePreview, undefined)
  click({ kbScheme: 'classic' })
  assert.equal(state.bindingsSchemePreview, 'classic')
  assert.match(state.renderSchemePanel(state.bindingsState), /No key differences/)
  click({ kbScheme: 'modern' })
  click({ kbSchemeApply: '1' })
  await state.bindingsQueue
  await tick()
  assert.equal(detectKeyboardScheme(state.bindingsState.keys), 'modern')
  assert.equal(state.bindingsSchemePreview, undefined)
  assert.deepEqual(Object.keys(state.schemeStore()), ['D:/Games/Test/bindings.ini'])
})

test('renderSchemePanel localizes status, preview rows, overflow and snapshot labels', async () => {
  const stored = {
    'D:/Games/Test/bindings.ini': {
      base: 'classic',
      snapshot: { keys: { ...schemeKeysFor('classic'), Horn: ['Z'] }, base: 'classic' },
    },
  }
  const { state } = fixture({ keys: { ...schemeKeysFor('classic'), Horn: ['Z'] }, stored })
  await state.refreshBindings()
  const html = state.renderSchemePanel(state.bindingsState)
  assert.match(html, /Custom \(based on Classic\)/)
  assert.match(html, /Restore previous custom layout/)
  assert.match(html, /The custom layout you had before switching is saved for this bindings file\./)
  assert.match(html, /Restores Classic keys only\./)
  state.bindingsSchemePreview = 'modern'
  const preview = state.renderSchemePanel(state.bindingsState)
  assert.match(preview, /Horn/)
  assert.match(preview, /Z/)
  assert.match(preview, /N/)
  assert.match(preview, /Keys change only after you press Apply\./)
})
