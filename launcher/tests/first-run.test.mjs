import assert from 'node:assert/strict'
import test from 'node:test'
import { Script } from 'node:vm'
import ts from 'typescript'
import { launcherScript, modules, statements } from './launcher-source.mjs'
import { pathsReady, pathFields } from '../src/controls.ts'

const setup = modules.filter(file => ['pages/first-run.ts', 'pages/settings-launcher-rows.ts'].includes(file.fileName))
const shared = ['reportSaveFailure', 'flashSaved', 'updateSyncPill', 'flushSettingWrites', 'showProcessResult',
  'refineFailureNotice', 'renderNoticeActions', 'requiredSetupFailure', 'runnerBlocked', 'saveConfig', 'refreshReady', 'isBusyProcess', 'esc', 'renderSwitch', 'slotCount', 'tx']
const source = [...setup.flatMap(file => [...file.statements].filter(n => !ts.isImportDeclaration(n))),
  ...statements.filter(n => ts.isFunctionDeclaration(n) && shared.includes(n.name.text))]
const script = new Script(launcherScript(source.map(n => n.getText().replace(/^export /, '')).join('\n')))

function fixture() {
  const buttons = [{ disabled: false }, { disabled: false }]
  const paths = { gameDir: '/games/title', larpExe: '/app/core', dataDir: '/current', cacheDir: '/cache' }
  const calls = []
  const elements = {}
  const state = {
    boot: { firstRun: true }, config: { paths, rememberWindowState: true }, tab: 'Play',
    runtimeBusy: false, modsBusy: false, updateInstalling: false, starting: false,
    firstRunPending: true, setupBusy: null, setupResults: {}, setupChecks: [{ title: 'Driver', status: 'bad' }],
    calls, buttons, elements, pathsReady, pathFields, icons: { check: '✓', setup: '', folder: '', shaders: '' },
    ready: true, pathStates: Object.fromEntries(Object.keys(paths).map(k => [k, { state: 'ok', detail: 'Ready' }])),
    saveSources: [{ label: 'Source <1>', dataDir: '/source', newest: 42, slots: 2 }],
    configQueue: Promise.resolve(), savingCount: 0, updateRevision: 0, structuredClone,
    confirmAction: async () => true,
    t: (key, ...args) => key.replace(/\{(\d+)\}/g, (_, pos) => String(args[pos])),
    backendText: String, saveDate: String, shadersReady: () => false, el: id => elements[id], updateChrome() {}, renderPane() {},
    updateFactsBar() {}, refreshSettingsViewPreservingFocus() {}, refreshSettings() {},
    settingsQueue: Promise.resolve(), pendingSettingWrites: {}, settingsRequest: 0,
    setNotice(text, error = false, actions) { state.notice = text ? { text: String(text), error, actions } : undefined },
    document: {
      createElement() { return { setAttribute() {}, remove() {} } },
      body: { append(el) { state.toast = el } }, querySelectorAll: () => buttons,
    },
    window: {
      setTimeout(fn) { return state.timer = fn },
      clearTimeout(timer) { if (state.timer === timer) state.timer = undefined },
    },
    invoke(cmd, args) { calls.push([cmd, args]) },
  }
  script.runInNewContext(state)
  state.click = (onboard, attrs = {}) => state.runFirstRunAction({ dataset: { onboard, ...attrs } }, state.pick, state.prepare)
  return state
}

test('first install keeps optional steps on Play without blocking it or requiring PC fixes', async () => {
  const s = fixture()
  assert.equal(s.showFirstRun(), true)
  assert.equal(s.firstRunReady(), true)
  assert.equal(s.firstRunPlayHint(), 'Finish setup to blaze')
  assert.equal(s.firstRunSubtitle(), 'Indica finds most things on its own.')
  const html = s.renderFirstRunSetup()
  assert.equal(html.match(/<li /g).length, 4)
  assert.equal(html.match(/aria-current="step"/g).length, 1)
  assert.match(html, /Source &lt;1&gt;/)
  assert.match(html, /data-tab="System"/)
  assert.doesNotMatch(html, /choose-core|setup-prepare|Version |minutes/)
  await s.click('skip')
  assert.match(s.renderFirstRunSetup(), /Skipped. Import later from Saves./)
  assert.match(s.renderFirstRunSetup(), /setup-prepare/)
  s.prepare = async kind => { s.process = { kind, active: true } }
  await s.click('prepare')
  assert.match(s.renderFirstRunSetup(), /Preparation continues after setup/)
  await s.click('finish')
  assert.equal(s.showFirstRun(), false)
  assert.equal(s.process.active, true)
  assert.deepEqual(s.calls.map(([command]) => command), ['save_config'])
})

test('only missing required paths start setup on an existing install and version follows validation', async () => {
  const s = fixture()
  s.firstRunPending = s.ready = s.boot.firstRun = false
  let valid = true
  s.invoke = async (cmd, args) => {
    if (cmd === 'inspect_game_dir') return '1.2.3.4'
    if (args.key === 'larpExe' && !valid) throw 'Missing core'
  }
  await s.refreshReady()
  assert.equal(s.showFirstRun(), false)
  valid = false
  await s.refreshReady()
  assert.equal(s.firstRunReady(), false)
  assert.match(s.renderFirstRunSetup(), /choose-core/)
  valid = true
  await s.refreshReady()
  assert.equal(s.firstRunReady(), true)
  assert.match(s.renderFirstRunSetup(), /Version 1.2.3.4/)
  assert.doesNotMatch(s.renderFirstRunSetup(), /choose-core/)
  s.pick = async () => { s.setNotice('Invalid <folder>', true); return false }
  await s.click('gameDir')
  assert.match(s.renderFirstRunSetup(), /Invalid &lt;folder&gt;/)
  assert.equal(s.notice, undefined)
  assert.equal(s.setupBusy, null)
  s.invoke = async cmd => { if (cmd === 'inspect_game_dir') throw 'Missing files' }
  await s.refreshReady()
  assert.equal(s.firstRunReady(), false)
  assert.doesNotMatch(s.renderFirstRunSetup(), /Version 1.2.3.4|setup-import/)
})

test('only a successful shared import for the current destination advances setup', async () => {
  const s = fixture()
  const args = { source: '/source', destination: '/current' }
  const calls = []
  s.importSaveSource = async src => { calls.push(src); return null }
  await s.click('import', { ...args, destination: '/stale' })
  await s.click('import', { ...args, source: '/missing' })
  assert.equal(calls.length, 0)
  await s.click('import', args)
  assert.deepEqual(calls, [s.saveSources[0]])
  assert.doesNotMatch(s.renderFirstRunSetup(), /setup-prepare/)
  s.importSaveSource = async () => {
    s.setupResults['saves:["/current","/source"]'] = 'Save files changed'
    s.setNotice('Save files changed', true)
    return null
  }
  await s.click('import', args)
  assert.match(s.renderFirstRunSetup(), /Save files changed/)
  s.importSaveSource = async () => ({ slots: 2, backupId: null })
  await s.click('import', args)
  assert.match(s.renderFirstRunSetup(), /Imported 2 slots./)
  assert.doesNotMatch(s.renderFirstRunSetup(), /backup was kept|Save files changed/)
  s.config.paths.dataDir = '/different'
  assert.doesNotMatch(s.renderFirstRunSetup(), /setup-prepare/)
  const deferred = Promise.withResolvers()
  s.importSaveSource = () => deferred.promise
  const done = s.click('import', { ...args, destination: '/different' })
  s.config.paths.dataDir = '/new'
  deferred.resolve({ slots: 2, backupId: 'backup' })
  await done
  assert.doesNotMatch(s.renderFirstRunSetup(), /setup-prepare/)
})

test('preparation blocks path changes and import, while Skip and Finish remain available', async () => {
  const s = fixture()
  s.boot.platform = { pickers: [['gameDir', 'fileOrDirectory']], runnerChoices: [] }
  s.process = { kind: 'shaders', active: true }
  const html = s.renderFirstRunSetup()
  for (const button of ['data-runner-action="gameFile"', 'data-onboard="gameDir"', 'data-onboard="import"']) {
    assert.match(html, new RegExp(button + '[^>]* disabled>'))
  }
  assert.match(html, /Wait for shader preparation/)
  assert.match(html, /data-onboard="skip">/)
  s.pick = s.importSaveSource = () => assert.fail('blocked action dispatched')
  await s.click('gameDir')
  await s.click('import', { source: '/source', destination: '/current' })
  const button = { dataset: { onboard: 'import' } }
  const file = {}
  s.document.querySelectorAll = selector => selector.includes('runner-action') ? [file] : [button]
  for (const busy of [true, false]) {
    s.process.active = busy
    s.updateFirstRunActions()
    assert.equal(button.disabled, busy)
    assert.equal(file.disabled, busy)
  }
  assert.doesNotMatch(s.renderFirstRunSetup(), /Wait for shader preparation/)
})

test('guided preparation announces one failure and keeps the appropriate recovery and unrelated notices', async () => {
  const s = fixture()
  await s.click('skip')
  s.setNotice('Other error', true)
  s.shaderResult = { interrupted: true }
  s.process = { kind: 'shaders', failed: true, message: 'Shader preparation incomplete', total: 0 }
  s.showProcessResult(s.process)
  s.firstRunProcessChanged()
  assert.equal(s.notice.text, 'Other error')
  const html = s.renderFirstRunSetup()
  assert.equal(html.match(/role="alert"/g).length, 1)
  assert.match(html, /Shader preparation incomplete.*notice-pick-game.*open-logs/s)
  s.process.total = 3
  assert.doesNotMatch(s.renderFirstRunSetup(), /notice-pick-game/)
  assert.match(s.renderFirstRunSetup(), /open-logs/)
  s.tab = 'Settings'
  s.showProcessResult(s.process)
  assert.equal(s.notice.text, s.process.message)
  s.tab = 'Play'
  s.elements['setup-shader-recovery'] = {}
  s.document.querySelectorAll = () => []
  s.updateFirstRunActions()
  assert.equal(s.notice, undefined)
  s.setNotice('Keep me', true)
  s.updateFirstRunActions()
  assert.equal(s.notice.text, 'Keep me')
})

function withStatus() {
  const s = fixture()
  s.tab = 'Settings'
  const classes = new Set()
  const button = {}
  const pill = s.elements['settings-sync-pill'] = {
    classList: {
      add: name => classes.add(name), remove: (...names) => names.forEach(name => classes.delete(name)),
      contains: name => classes.has(name), toggle: (name, active) => active ? classes.add(name) : classes.delete(name),
    },
    querySelector: () => pill.innerHTML.includes('<button') ? button : null,
  }
  return { s, pill, classes, button }
}

test('a rejected toggle retires Saved, announces failure and retries the staged value on the current row', async () => {
  const { s, pill, classes, button } = withStatus()
  const id = 'launcher-rememberWindowState'
  const input = s.elements[id] = { checked: false, focus() { s.document.activeElement = this } }
  s.document.activeElement = s.document.body
  await s.setWindowPreference(input)
  await s.configQueue
  assert.equal(classes.has('is-flash'), true)
  input.checked = true
  s.invoke = async () => { throw 'Disk <full>' }
  await s.setWindowPreference(input)
  await s.configQueue
  assert.equal(s.timer, undefined)
  assert.equal(s.saveFlashText, '')
  assert.equal(s.config.rememberWindowState, false)
  assert.equal(input.checked, false)
  assert.equal(s.document.activeElement, input)
  assert.equal(pill.role, 'alert')
  assert.equal(pill.title, 'Disk <full>')
  assert.match(pill.innerHTML, /Save failed.*Retry/)
  assert.doesNotMatch(pill.innerHTML, /Saved|<full>/)
  assert.deepEqual([...classes], ['is-error'])
  const row = s.elements[id] = { ...input }
  s.document.activeElement = s.document.body
  s.config.paths.gameDir = '/new'
  s.invoke = async (_, { config }) => {
    assert.equal(config.rememberWindowState, true)
    assert.equal(config.paths.gameDir, '/new')
  }
  button.onclick()
  assert.equal(row.disabled, true)
  await s.configQueue
  assert.equal(row.disabled, false)
  assert.equal(row.checked, true)
  assert.equal(s.document.activeElement, row)
  assert.equal(pill.role, 'status')
  assert.deepEqual([...classes], ['is-flash'])
})

test('settings batches share failure feedback and cannot retry over a newer edit', async () => {
  const { s, pill, button } = withStatus()
  s.flashSaved('Old')
  s.pendingSettingWrites = { hdr: 'off' }
  s.invoke = async () => { throw 'Read only' }
  await s.flushSettingWrites('HDR')
  assert.match(pill.innerHTML, /Save failed.*Retry/)
  s.flashSaved('Another write')
  assert.doesNotMatch(pill.innerHTML, /Saved/)
  s.invoke = async (_, { changes }) => changes
  button.onclick()
  await s.settingsQueue
  assert.equal(s.values.hdr, 'off')
  const pending = Promise.withResolvers()
  s.invoke = () => pending.promise
  s.pendingSettingWrites = { hdr: 'on' }
  const failed = s.flushSettingWrites('HDR')
  await Promise.resolve()
  s.pendingSettingWrites = { hdr: 'default' }
  s.invoke = async (_, { changes }) => changes
  const newer = s.flushSettingWrites('HDR')
  pending.reject('Read only')
  await Promise.all([failed, newer])
  assert.equal(s.values.hdr, 'default')
  assert.doesNotMatch(pill.innerHTML, /Retry/)
})

test('a failed window preference write rolls back and never leaks into a queued save', async () => {
  const s = fixture()
  const input = s.elements['launcher-rememberWindowState'] = { checked: false }
  const snapshots = []
  s.invoke = async (cmd, { config }) => {
    assert.equal(cmd, 'save_config')
    snapshots.push(config.rememberWindowState)
    if (snapshots.length === 1) throw 'Read-only'
  }
  const first = s.setWindowPreference(input)
  assert.equal(input.disabled, true)
  await Promise.all([first, s.saveConfig()])
  assert.deepEqual(snapshots, [false, true])
  assert.equal(input.checked, true)
  assert.equal(input.disabled, false)
  assert.equal(s.notice.text, 'Read-only')
  input.checked = false
  await s.setWindowPreference(input)
  assert.equal(s.config.rememberWindowState, false)
  assert.doesNotMatch(s.renderLauncherRows(), / checked/)
  delete s.config.rememberWindowState
  assert.match(s.renderLauncherRows(), / checked/)
})

test('shortcut actions wait for pending settings, prevent double clicks and report every native outcome', async () => {
  const s = fixture()
  const flush = Promise.withResolvers()
  const calls = []
  s.createDesktopShortcut = async () => { calls.push('create'); return 'created' }
  const creating = s.editShortcut('create', () => flush.promise)
  assert.ok(s.buttons.every(b => b.disabled))
  await s.editShortcut('remove', () => {})
  assert.equal(calls.length, 0)
  flush.resolve()
  await creating
  assert.deepEqual(calls, ['create'])
  assert.equal(s.toast.textContent, 'Shortcut "Indica" created on the desktop')
  s.createDesktopShortcut = async () => 'updated'
  await s.editShortcut('create', () => {})
  assert.equal(s.toast.textContent, 'Shortcut "Indica" updated on the desktop')
  for (const [result, expected] of [['removed', 'Desktop shortcut removed'], ['absent', 'No quick-play shortcut found']]) {
    s.removeDesktopShortcut = async () => result
    await s.editShortcut('remove', () => {})
    assert.equal(s.toast.textContent, expected)
  }
  s.removeDesktopShortcut = async () => { throw 'Permission denied' }
  await s.editShortcut('remove', () => {})
  assert.equal(s.notice.text, 'Permission denied')
  assert.ok(s.buttons.every(b => !b.disabled))
})

test('shortcut confirmations explain the target and cancel without touching the native shortcut', async () => {
  const s = fixture()
  const calls = []
  const prompts = []
  s.createDesktopShortcut = async () => { calls.push('create'); return 'created' }
  s.confirmAction = async (heading, body, action) => { prompts.push({ heading, body, action }); return false }
  await s.editShortcut('create', async () => { calls.push('flush') })
  await s.editShortcut('remove', async () => { calls.push('flush') })
  assert.deepEqual(calls, [])
  assert.equal(prompts[0].heading, 'Create desktop shortcut?')
  assert.equal(prompts[0].action, 'Create shortcut')
  assert.match(prompts[0].body, /Indica\.lnk/)
  assert.match(prompts[0].body, /Indica icon/)
  assert.equal(prompts[1].heading, 'Remove desktop shortcut?')
  assert.equal(prompts[1].action, 'Remove shortcut')
  s.confirmAction = async () => true
  const creating = s.editShortcut('create', async () => { calls.push('flush') })
  assert.ok(s.buttons.every(b => b.disabled))
  s.buttons.forEach(button => { button.disabled = false })
  await creating
  assert.deepEqual(calls, ['flush', 'create'])
})

test('Steam shortcut actions confirm, mention Steam state and report every native outcome', async () => {
  const s = fixture()
  s.config.steamCloseRunning = true
  s.boot.platform = { shortcut: true, steamShortcut: true }
  const status = {
    steamFound: true, steamRunning: true, accounts: 1, entryFound: true,
    entryExe: 'D:\\Games\\Larp More Better\\larp-launcher.exe', entryStartDir: 'D:\\Games\\Larp More Better',
    targetExe: 'D:\\Games\\Indica\\Indica Launcher.exe', targetDir: 'D:\\Games\\Indica',
  }
  s.steamShortcutStatus = async () => status
  const prompts = []
  const calls = []
  s.confirmAction = async (heading, body, action) => { prompts.push({ heading, body, action }); return true }
  s.createSteamShortcut = async () => { calls.push('create'); return { outcome: 'updated', artwork: 'installed' } }
  s.removeSteamShortcut = async () => { calls.push('remove'); return 'removed' }
  await s.editShortcut('steam-create', async () => { calls.push('flush') })
  assert.deepEqual(calls, ['flush', 'create'])
  assert.equal(prompts[0].heading, 'Update Steam shortcut?')
  assert.equal(prompts[0].action, 'Update shortcut')
  assert.match(prompts[0].body, /Indica Launcher\.exe&quot; --play/)
  assert.match(prompts[0].body, /Existing shortcut: D:\\Games\\Larp More Better\\larp-launcher\.exe/)
  assert.match(prompts[0].body, /Steam accounts: 1/)
  assert.match(prompts[0].body, /icon and grid art are kept/)
  assert.match(prompts[0].body, /including custom art/)
  assert.match(prompts[0].body, /Missing official artwork is downloaded on first use/)
  assert.match(prompts[0].body, /close it and reopen it automatically/)
  assert.equal(s.toast.textContent, 'Steam shortcut updated · Artwork installed.')
  await s.editShortcut('steam-remove', async () => { calls.push('flush') })
  assert.deepEqual(calls, ['flush', 'create', 'remove'])
  assert.equal(prompts[1].heading, 'Remove Steam shortcut?')
  assert.equal(prompts[1].action, 'Remove shortcut')
  assert.match(prompts[1].body, /Grid art files stay in place/)
  assert.match(prompts[1].body, /close it and reopen it automatically/)
  assert.equal(s.toast.textContent, 'Steam shortcut removed')

  // A cancelled Steam confirmation makes no native call.
  s.confirmAction = async () => false
  await s.editShortcut('steam-create', async () => { calls.push('flush') })
  assert.deepEqual(calls, ['flush', 'create', 'remove'])

  s.confirmAction = async (heading, body, action) => { prompts.push({ heading, body, action }); return true }
  s.config.steamCloseRunning = false
  for (const [result, expected] of [
    [{ outcome: 'created', artwork: 'installed' }, 'Steam shortcut added · Artwork installed.'],
    [{ outcome: 'updated', artwork: 'kept' }, 'Steam shortcut updated · Existing artwork kept.'],
    [{ outcome: 'updated', artwork: 'skipped' }, 'Steam shortcut updated · Artwork skipped (offline or timed out).'],
  ]) {
    s.createSteamShortcut = async () => result
    await s.editShortcut('steam-create', async () => {})
    assert.equal(s.toast.textContent, expected)
  }
  assert.equal(prompts.at(-1).heading, 'Update Steam shortcut?')
  assert.match(prompts.at(-1).body, /Close Steam and try again/)
  status.entryFound = false
  status.entryExe = null
  await s.editShortcut('steam-create', async () => {})
  assert.equal(prompts.at(-1).heading, 'Add Steam shortcut?')
  assert.equal(prompts.at(-1).action, 'Add shortcut')
  assert.match(prompts.at(-1).body, /It will launch:/)
  assert.doesNotMatch(prompts.at(-1).body, /Existing shortcut/)
  for (const [result, expected] of [['removed', 'Steam shortcut removed'], ['absent', 'No Steam shortcut found']]) {
    s.removeSteamShortcut = async () => result
    await s.editShortcut('steam-remove', async () => {})
    assert.equal(s.toast.textContent, expected)
  }

  status.steamFound = false
  await s.editShortcut('steam-create', async () => {})
  assert.equal(s.notice.text, 'Steam is not installed, or its folder could not be found.')
  assert.ok(s.buttons.every(b => !b.disabled))
})

test('Steam shortcut creation reports on-demand artwork work until it returns and clears it on failure', async () => {
  const s = fixture()
  s.boot.platform = { shortcut: true, steamShortcut: true }
  s.config.steamCloseRunning = false
  s.steamShortcutStatus = async () => ({
    steamFound: true, steamRunning: false, accounts: 1, entryFound: false, entryExe: null, entryStartDir: null,
    targetExe: 'C:\\Games\\Indica\\Indica Launcher.exe', targetDir: 'C:\\Games\\Indica',
  })
  s.confirmAction = async () => true
  const row = { attrs: {}, setAttribute(key, value) { this.attrs[key] = value } }
  const progress = { hidden: true, textContent: '' }
  s.elements['steam-shortcut-row'] = row
  s.elements['steam-shortcut-progress'] = progress
  const settle = async () => { for (let i = 0; i < 6; i++) await new Promise(resolve => setImmediate(resolve)) }

  const idle = s.renderLauncherRows()
  assert.match(idle, /id="steam-shortcut-row"[^>]*aria-busy="false"/)
  assert.match(idle, /id="steam-shortcut-progress" role="status" hidden><\/p>/)

  // Creating while artwork downloads keeps an indeterminate status and marks the row busy.
  let releaseCreate
  s.createSteamShortcut = () => new Promise(resolve => { releaseCreate = resolve })
  const creating = s.editShortcut('steam-create', async () => {})
  await settle()
  assert.equal(progress.hidden, false)
  assert.equal(progress.textContent, 'Adding to Steam…')
  assert.equal(row.attrs['aria-busy'], 'true')
  assert.ok(s.buttons.every(button => button.disabled))
  const pendingHtml = s.renderLauncherRows()
  assert.match(pendingHtml, /id="steam-shortcut-row"[^>]*aria-busy="true"/)
  assert.match(pendingHtml, /id="steam-shortcut-progress" role="status">Adding to Steam…<\/p>/)
  releaseCreate({ outcome: 'created', artwork: 'installed' })
  await creating
  assert.equal(s.toast.textContent, 'Steam shortcut added · Artwork installed.')
  assert.equal(progress.hidden, true)
  assert.equal(progress.textContent, '')
  assert.equal(row.attrs['aria-busy'], 'false')
  assert.ok(s.buttons.every(button => !button.disabled))

  // Removing uses its own status text.
  let releaseRemove
  s.removeSteamShortcut = () => new Promise(resolve => { releaseRemove = resolve })
  const removing = s.editShortcut('steam-remove', async () => {})
  await settle()
  assert.equal(progress.hidden, false)
  assert.equal(progress.textContent, 'Removing from Steam…')
  assert.equal(row.attrs['aria-busy'], 'true')
  releaseRemove('removed')
  await removing
  assert.equal(s.toast.textContent, 'Steam shortcut removed')
  assert.equal(progress.hidden, true)
  assert.equal(row.attrs['aria-busy'], 'false')

  // Cancelling before the native call never claims to be adding anything.
  s.confirmAction = async () => false
  let native = 0
  s.createSteamShortcut = async () => { native++; return { outcome: 'created', artwork: 'installed' } }
  await s.editShortcut('steam-create', async () => {})
  assert.equal(native, 0)
  assert.equal(progress.hidden, true)
  assert.equal(row.attrs['aria-busy'], 'false')

  // A native failure clears the busy state, re-enables the buttons and surfaces the error.
  s.confirmAction = async () => true
  s.createSteamShortcut = async () => { throw 'Steam artwork download failed' }
  await s.editShortcut('steam-create', async () => {})
  assert.equal(s.notice.text, 'Steam artwork download failed')
  assert.equal(s.notice.error, true)
  assert.equal(progress.hidden, true)
  assert.equal(progress.textContent, '')
  assert.equal(row.attrs['aria-busy'], 'false')
  assert.ok(s.buttons.every(button => !button.disabled))
})

test('the close-Steam toggle renders under the Steam row and saves through the config queue', async () => {
  const s = fixture()
  s.boot.platform = { shortcut: true, steamShortcut: true }
  s.config.steamCloseRunning = false
  const html = s.renderLauncherRows()
  assert.match(html, /data-row-key="steamShortcut"/)
  assert.match(html, /data-shortcut="steam-create"/)
  assert.match(html, /data-shortcut="steam-remove"/)
  assert.match(html, /id="launcher-steamCloseRunning"[^>]*data-launcher="steamCloseRunning"/)
  assert.match(html, /Close Steam automatically/)
  assert.match(html, /closes it to write the change and reopens it afterwards/)
  s.boot.platform.steamShortcut = false
  assert.doesNotMatch(s.renderLauncherRows(), /data-row-key="steamShortcut"/)

  s.boot.platform.steamShortcut = true
  s.config.steamCloseRunning = true
  const input = s.elements['launcher-steamCloseRunning'] = { checked: false }
  const snapshots = []
  s.invoke = async (cmd, { config }) => {
    assert.equal(cmd, 'save_config')
    snapshots.push(config.steamCloseRunning)
    if (snapshots.length === 1) throw 'Read-only'
  }
  const first = s.setSteamClosePreference(input)
  assert.equal(input.disabled, true)
  await Promise.all([first, s.saveConfig()])
  assert.deepEqual(snapshots, [false, true])
  assert.equal(input.checked, true)
  assert.equal(input.disabled, false)
  assert.equal(s.notice.text, 'Read-only')
  input.checked = false
  await s.setSteamClosePreference(input)
  assert.equal(s.config.steamCloseRunning, false)
  assert.doesNotMatch(s.renderLauncherRows(), /id="launcher-steamCloseRunning"[^>]*checked/)
  input.checked = true
  await s.setSteamClosePreference(input)
  assert.equal(s.config.steamCloseRunning, true)
  assert.match(s.renderLauncherRows(), /id="launcher-steamCloseRunning"[^>]*checked/)
  delete s.config.steamCloseRunning
  assert.doesNotMatch(s.renderLauncherRows(), /id="launcher-steamCloseRunning"[^>]*checked/)
})
