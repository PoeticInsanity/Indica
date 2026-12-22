import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { setImmediate as tick } from 'node:timers/promises'
import { Script } from 'node:vm'
import test from 'node:test'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'
import {
  compareVersions, confirmationFor, formatReleaseDate, isInstalledRelease, normalizeCatalog, normalizeReleaseChannel,
  normalizeVersion, releaseChannelKey, shortBuildId, sortReleases,
} from '../src/releases.ts'

const handlers = ['drawUpdateUi', 'showCheckResult', 'releaseSummary', 'showUpdate', 'dismissUpdate', 'guardRepeat',
  'updateBusy', 'showReleases', 'channelText', 'releaseRowHtml', 'installUpdate', 'isBusyProcess', 'checkForUpdates',
  'updateLocksClose', 'setUpdateEditingLocked', 'pickPath', 'changePath', 'savePath', 'flushPendingWrites', 'saveConfig',
  'reportSaveFailure']
const nodes = statements.filter(node => ts.isFunctionDeclaration(node) && handlers.includes(node.name?.text))
assert.equal(nodes.length, handlers.length)
const script = new Script(launcherScript("const laterKey = 'vodka.updateLater'\n" + nodes.map(node => node.getText()).join('\n')),
  { filename: 'launcher:releases' })

const entry = (overrides = {}) => ({
  version: '0.2.0-exp.4',
  buildId: '123456789abc-20261221000000',
  channel: 'experimental',
  published: '2026-12-21T08:00:00Z',
  notes: 'notes',
  size: 10 * 1024 * 1024,
  sha256: 'a'.repeat(64),
  payloadUrl: 'https://github.com/PoeticInsanity/Indica/releases/download/v0.2.0-exp.4/indica-payload.zip',
  ...overrides,
})

const catalog = {
  currentVersion: '0.2.0-exp.3',
  defaultChannel: 'experimental',
  releases: [
    entry({ version: '0.1.2', buildId: 'stablebuild01-20261201010101', channel: 'stable', published: '2026-12-01T00:00:00Z', size: 8 * 1024 * 1024 }),
    entry({ version: '0.2.0-exp.3', buildId: 'exp3build001-20261220202020', published: '2026-12-20T00:00:00Z' }),
    entry({ version: '0.2.0-rc.1', buildId: 'rcbuild00001-20261221000000', channel: 'rc', published: '2026-12-21T00:00:00Z', size: 9 * 1024 * 1024 }),
    entry(),
  ],
}

const esc = value => String(value ?? '').replace(/[&<>"']/g, ch => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[ch])
const t = (text, ...args) => text.replace(/\{(\d+)\}/g, (_, index) => args[Number(index)] ?? `{${index}}`)
const tx = (text, ...args) => esc(t(text, ...args))
const formatBytes = bytes => `${(bytes / (1024 * 1024)).toFixed(1)} MB`

function fakeButton(dialog, html, parent = 'content') {
  const attrs = Object.fromEntries([...html.matchAll(/([\w-]+)(?:="([^"]*)")?/g)].map(match => [match[1], match[2] ?? '']))
  const button = {
    tag: 'button', parent, dataset: {}, disabled: /\bdisabled\b/.test(html), hidden: false, focused: false,
    classList: { toggle() {} },
    closest(selector) { return selector === '[data-release-action]' ? button : null },
    focus() { this.focused = true; dialog.owner.document.activeElement = this },
    click(detail = 1) { if (!this.disabled) dialog.onclick({ target: this, detail }) },
  }
  if (attrs['data-release-action']) button.dataset.releaseAction = attrs['data-release-action']
  if (attrs['data-release-version']) button.dataset.releaseVersion = attrs['data-release-version']
  return button
}

function makeContent(dialog) {
  const content = {
    _html: '', buttons: [],
    set innerHTML(html) {
      this._html = String(html)
      this.buttons = [...this._html.matchAll(/<button\b[^>]*>/g)].map(match => fakeButton(dialog, match[0]))
    },
    get innerHTML() { return this._html },
    querySelector(selector) {
      if (selector === 'button.release-row:not(:disabled)') {
        return this.buttons.find(button => button.dataset.releaseAction === 'select' && !button.disabled) ?? null
      }
      const action = /data-release-action="([^"]+)"/.exec(selector)?.[1]
      if (action) return this.buttons.find(button => button.dataset.releaseAction === action) ?? null
      return null
    },
  }
  return content
}

function fixture() {
  const requests = [], notices = []
  const state = {
    ...{
      normalizeCatalog, normalizeReleaseChannel, normalizeVersion, isInstalledRelease, confirmationFor, formatReleaseDate,
      releaseChannelKey, shortBuildId, compareVersions, sortReleases,
    },
    esc, t, tx, formatBytes, getLanguage: () => 'en', closeDropdown() {}, el: () => null, backendText: String,
    setNotice(text, error) { notices.push({ text: String(text), error }) }, icons: {}, updateChrome() {},
    boot: { appVersion: '0.2.0-exp.3', platform: { updateMode: 'automatic' } },
    config: { paths: { larpExe: 'F:/fixture/indica.exe', dataDir: 'F:/fixture/data' } },
    updateInstalling: false, updateChecking: false, updateProgress: undefined, updateInfo: undefined,
    editingProfile: false, starting: false, process: undefined, runtimeBusy: false, modsBusy: false, setupBusy: null,
    runtimeAuto: undefined, updateRevision: 0, capturingBind: null, regions: [],
    flushPendingWrites: async () => {}, requests, notices,
    invoke(command, args) {
      const request = Promise.withResolvers()
      requests.push({ command, args, ...request })
      return request.promise
    },
    document: {
      activeElement: null,
      querySelectorAll: () => [],
      querySelector(selector) {
        if (selector === '#app') return state.app
        if (selector === 'dialog.version-picker') return state.dialog?.open ? state.dialog : null
        return null
      },
      createElement(tag) {
        assert.equal(tag, 'dialog')
        const dialog = {
          open: false, attrs: {}, removed: false, owner: { document: state.document },
          classList: { toggle() {} },
          setAttribute(key, value) { this.attrs[key] = value },
          removeAttribute(key) { delete this.attrs[key] },
        }
        const content = makeContent(dialog)
        const summary = { textContent: '', classes: [], classList: { toggle() {} } }
        const status = { textContent: '', hidden: true, classes: [], classList: { toggle(name, on) { this._ = [name, on] } } }
        const cancel = fakeButton(dialog, '<button data-release-action="cancel">', 'footer')
        let html = ''
        Object.defineProperty(dialog, 'innerHTML', {
          get: () => html,
          set(value) {
            html = String(value)
            content.innerHTML = ''
          },
        })
        dialog.querySelector = selector => ({ '#release-summary': summary, '#release-content': content, '#release-status': status }[selector] ?? null)
        dialog.querySelectorAll = selector => {
          assert.equal(selector, 'button:not(:disabled)')
          return [...content.buttons.filter(button => !button.disabled), cancel]
        }
        dialog.showModal = () => { dialog.open = true }
        dialog.close = () => { dialog.open = false; dialog.onclose?.() }
        dialog.remove = () => { dialog.removed = true; state.dialog = null }
        Object.defineProperties(dialog, {
          summary: { get: () => summary }, status: { get: () => status }, content: { get: () => content },
          cancel: { get: () => cancel },
        })
        return dialog
      },
    },
    app: { append(dialog) { state.dialog = dialog } },
  }
  script.runInNewContext(state)
  return state
}

function click(state, action, version, detail = 0) {
  const dialog = state.dialog
  const button = action === 'cancel' ? dialog.cancel : dialog.content.buttons.find(item =>
    item.dataset.releaseAction === action && (version === undefined || item.dataset.releaseVersion === version))
  assert.ok(button, `missing ${action} ${version ?? ''}`)
  dialog.onclick({ target: button, detail })
  return button
}

async function open(state, reply = catalog) {
  const opening = state.showReleases()
  const request = state.requests.at(-1)
  assert.equal(request.command, 'release_catalog')
  if (reply instanceof Error) request.reject(reply.message)
  else request.resolve(reply)
  await opening
  return state.dialog
}

const backendFixture = JSON.parse(readFileSync(new URL('./fixtures/release-catalog.json', import.meta.url), 'utf8'))

test('the Agent 1 ReleaseCatalogView fixture sorts, marks the installed release and drives confirmation', async () => {
  const normalized = normalizeCatalog(backendFixture)
  assert.deepEqual(normalized.releases.map(release => release.version), ['0.2.0-rc.1', '0.2.0-exp.4', '0.2.0-exp.3', '0.1.2'])
  assert.equal(normalized.currentVersion, '0.2.0-exp.4')
  assert.equal(normalized.defaultChannel, 'experimental')
  const experimental = normalized.releases.find(release => release.version === '0.2.0-exp.4')
  assert.equal(experimental.buildId, '665544332211-20261222000001')
  assert.equal(experimental.size, 10485760)
  assert.equal(experimental.sha256, '3'.repeat(64))
  assert.equal(experimental.payloadUrl, 'https://github.com/PoeticInsanity/Indica/releases/download/v0.2.0-exp.4/indica-payload.zip')

  const state = fixture()
  const dialog = await open(state, backendFixture)
  assert.deepEqual(state.requests.map(request => request.command), ['release_catalog'])
  assert.equal(state.updateInstalling, false)
  assert.equal(dialog.summary.textContent, 'Installed v0.2.0-exp.4 · Default channel: Experimental')
  const rows = dialog.content.buttons.filter(button => button.dataset.releaseAction === 'select')
  assert.deepEqual(rows.map(button => button.dataset.releaseVersion), ['0.2.0-rc.1', '0.2.0-exp.4', '0.2.0-exp.3', '0.1.2'])
  const installed = rows.find(button => button.dataset.releaseVersion === '0.2.0-exp.4')
  assert.equal(installed.disabled, true)
  assert.match(dialog.content.innerHTML, /data-release-version="0\.2\.0-exp\.4"[^>]*disabled[^>]*aria-current="true"/)
  assert.match(dialog.content.innerHTML, /release-installed">Installed</)
  assert.match(dialog.content.innerHTML, /release-badge release-rc">RC</)
  assert.match(dialog.content.innerHTML, /release-badge release-experimental">Experimental</)
  assert.match(dialog.content.innerHTML, /release-badge release-stable">Stable</)
  assert.match(dialog.content.innerHTML, /665544332211/)
  assert.match(dialog.content.innerHTML, /0123456789ab/)
  assert.match(dialog.content.innerHTML, /10\.0 MB/)
  // The installed release is rejected even if its row is activated directly.
  click(state, 'select', '0.2.0-exp.4')
  assert.doesNotMatch(dialog.content.innerHTML, /Switch from/)
  // Downgrade across channels to v0.1.2 carries every warning.
  click(state, 'select', '0.1.2')
  assert.match(dialog.content.innerHTML, /Switch from v0\.2\.0-exp\.4 to v0\.1\.2\?/)
  assert.match(dialog.content.innerHTML, /update channel from Experimental to Stable/)
  assert.match(dialog.content.innerHTML, /This is a downgrade from v0\.2\.0-exp\.4 to v0\.1\.2/)
  assert.match(dialog.content.innerHTML, /v0\.1\.2&#39;s launcher has no release chooser|v0\.1\.2's launcher has no release chooser/)
  assert.doesNotMatch(dialog.content.innerHTML, /This is a prerelease/)
  click(state, 'back')
  click(state, 'select', '0.2.0-rc.1')
  assert.match(dialog.content.innerHTML, /update channel from Experimental to RC/)
  assert.match(dialog.content.innerHTML, /This is a prerelease/)
  assert.doesNotMatch(dialog.content.innerHTML, /This is a downgrade/)
  click(state, 'back')
  click(state, 'select', '0.2.0-exp.3')
  assert.doesNotMatch(dialog.content.innerHTML, /update channel from/)
  assert.match(dialog.content.innerHTML, /This is a prerelease/)
  assert.match(dialog.content.innerHTML, /This is a downgrade from v0\.2\.0-exp\.4 to v0\.2\.0-exp\.3/)
  click(state, 'cancel')
  assert.equal(state.dialog, null)
  assert.deepEqual(state.requests.map(request => request.command), ['release_catalog'])
})

test('signed catalog normalization validates, sorts and rejects malformed entries', () => {
  const normalized = normalizeCatalog(catalog)
  assert.deepEqual(normalized.releases.map(release => release.version), ['0.2.0-rc.1', '0.2.0-exp.4', '0.2.0-exp.3', '0.1.2'])
  assert.equal(normalized.currentVersion, '0.2.0-exp.3')
  assert.equal(normalized.defaultChannel, 'experimental')
  assert.equal(normalizeCatalog(catalog.releases).releases.length, 4)
  assert.equal(normalizeVersion('v0.1.2'), '0.1.2')
  assert.equal(normalizeVersion('../0.1.2'), '')
  assert.equal(normalizeReleaseChannel(' RC '), 'rc')
  assert.equal(normalizeReleaseChannel('nightly'), '')
  assert.equal(normalizeCatalog({ releases: [{ version: '0.1.2', build_id: 'abc', channel: 'stable', published: '2026-01-01', payloadSize: 12 }] }).releases[0].buildId, 'abc')
  const backend = normalizeCatalog({
    schema: 1, generated: '2026-12-21T09:00:00Z', currentVersion: '0.2.0-exp.3', defaultChannel: 'experimental',
    releases: [{
      version: '0.1.2', channel: 'stable', buildId: 'abc123', published: '2026-12-01T00:00:00Z', notes: '',
      payloadUrl: 'https://github.com/PoeticInsanity/Indica/releases/download/v0.1.2/indica-payload.zip',
      payloadSha256: 'b'.repeat(64), payloadSize: 123456,
      releaseUrl: 'https://github.com/PoeticInsanity/Indica/releases/tag/v0.1.2', installed: false,
    }],
  })
  assert.equal(backend.releases[0].size, 123456)
  assert.equal(backend.releases[0].sha256, 'b'.repeat(64))
  assert.equal(backend.releases[0].payloadUrl, 'https://github.com/PoeticInsanity/Indica/releases/download/v0.1.2/indica-payload.zip')
  for (const bad of [
    null, {}, { releases: 'nope' },
    { releases: [entry({ channel: 'nightly' })] },
    { releases: [entry({ version: 'v0.1' })] },
    { releases: [entry({ buildId: '' })] },
    { releases: [entry({ published: '' })] },
    { releases: [entry({ size: 0 })] },
    { releases: [entry({ size: -1 })] },
    { releases: [entry(), entry()] },
    { currentVersion: 'nope', releases: [] },
    { defaultChannel: 'nightly', releases: [] },
  ]) assert.throws(() => normalizeCatalog(bad), JSON.stringify(bad))
})

test('version ordering, short build IDs, dates and release confirmations', () => {
  assert.ok(compareVersions('0.1.2', '0.2.0-exp.4') < 0)
  assert.ok(compareVersions('0.2.0', '0.2.0-exp.4') > 0)
  assert.ok(compareVersions('0.2.0-exp.10', '0.2.0-exp.3') > 0)
  assert.ok(compareVersions('0.2.0-rc.1', '0.2.0-exp.9') > 0)
  assert.equal(compareVersions('0.2.0+build', '0.2.0'), 0)
  assert.equal(shortBuildId('123456789abc-20261221000000'), '123456789abc')
  assert.equal(shortBuildId('short'), 'short')
  assert.match(formatReleaseDate('2026-12-21T08:00:00Z', 'en'), /2026/)
  const normalized = normalizeCatalog(catalog)
  const byVersion = version => normalized.releases.find(release => release.version === version)
  const installed = byVersion('0.2.0-exp.3')
  assert.equal(isInstalledRelease(byVersion('0.2.0-exp.3'), 'v0.2.0-exp.3'), true)
  assert.equal(isInstalledRelease(byVersion('0.2.0-exp.4'), installed.version), false)
  const older = confirmationFor(byVersion('0.1.2'), normalized, '0.2.0-exp.3')
  assert.deepEqual(
    { cross: older.crossChannel, pre: older.prerelease, down: older.downgrade, picker: older.pickerLoss },
    { cross: true, pre: false, down: true, picker: true },
  )
  const rc = confirmationFor(byVersion('0.2.0-rc.1'), normalized, '0.2.0-exp.3')
  assert.deepEqual({ cross: rc.crossChannel, pre: rc.prerelease, down: rc.downgrade, picker: rc.pickerLoss }, { cross: true, pre: true, down: false, picker: false })
  const exp = confirmationFor(byVersion('0.2.0-exp.4'), normalized, '0.2.0-exp.3')
  assert.deepEqual({ cross: exp.crossChannel, pre: exp.prerelease, down: exp.downgrade, picker: exp.pickerLoss }, { cross: false, pre: true, down: false, picker: false })
  const stable = confirmationFor(entry({ version: '0.2.0', channel: 'stable', published: '2026-12-22' }), normalized, '0.1.2')
  assert.deepEqual({ cross: stable.crossChannel, pre: stable.prerelease, down: stable.downgrade, picker: stable.pickerLoss }, { cross: false, pre: false, down: false, picker: false })
})

test('All releases lists the whole signed catalog, marks installed rows disabled and never installs on open', async () => {
  const state = fixture()
  const dialog = await open(state)
  assert.deepEqual(state.requests.map(request => request.command), ['release_catalog'])
  assert.equal(state.updateInstalling, false)
  assert.match(dialog.innerHTML, /All releases/)
  assert.match(dialog.summary.textContent, /Installed v0\.2\.0-exp\.3/)
  assert.match(dialog.summary.textContent, /Default channel: Experimental/)
  const rows = dialog.content.buttons.filter(button => button.dataset.releaseAction === 'select')
  assert.deepEqual(rows.map(button => button.dataset.releaseVersion), ['0.2.0-rc.1', '0.2.0-exp.4', '0.2.0-exp.3', '0.1.2'])
  assert.match(dialog.content.innerHTML, /release-badge release-rc">RC</)
  assert.match(dialog.content.innerHTML, /release-badge release-experimental">Experimental</)
  assert.match(dialog.content.innerHTML, /release-badge release-stable">Stable</)
  assert.match(dialog.content.innerHTML, /123456789abc/)
  assert.match(dialog.content.innerHTML, /10\.0 MB/)
  assert.match(dialog.content.innerHTML, /2026/)
  const installed = rows.find(button => button.dataset.releaseVersion === '0.2.0-exp.3')
  assert.equal(installed.disabled, true)
  assert.match(dialog.content.innerHTML, /data-release-version="0\.2\.0-exp\.3"[^>]*disabled[^>]*aria-current="true"/)
  assert.match(dialog.content.innerHTML, /release-installed">Installed</)
  // Selecting the installed release or a forged version changes nothing.
  click(state, 'select', '0.2.0-exp.3')
  assert.doesNotMatch(dialog.content.innerHTML, /Switch from/)
  const forged = { dataset: { releaseAction: 'select', releaseVersion: '9.9.9' }, closest() { return forged } }
  dialog.onclick({ target: forged, detail: 0 })
  assert.doesNotMatch(dialog.content.innerHTML, /Switch from/)
  dialog.onclick({ target: { dataset: { releaseAction: 'install' }, closest() { return this } }, detail: 0 })
  assert.deepEqual(state.requests.map(request => request.command), ['release_catalog'])
})

test('explicit confirmation covers channels, prereleases, downgrades, v0.1.2 picker loss, cancel and back', async () => {
  const state = fixture()
  const dialog = await open(state)
  click(state, 'select', '0.1.2')
  assert.equal(dialog.attrs['aria-describedby'], 'release-confirm-title')
  assert.equal(dialog.attrs['aria-labelledby'], 'release-title')
  assert.match(dialog.content.innerHTML, /Switch from v0\.2\.0-exp\.3 to v0\.1\.2\?/)
  assert.match(dialog.content.innerHTML, /Channel: Stable/)
  assert.match(dialog.content.innerHTML, /update channel from Experimental to Stable/)
  assert.match(dialog.content.innerHTML, /This is a downgrade from v0\.2\.0-exp\.3 to v0\.1\.2/)
  assert.match(dialog.content.innerHTML, /v0\.1\.2&#39;s launcher has no release chooser|v0\.1\.2's launcher has no release chooser/)
  assert.match(dialog.content.innerHTML, /settings, saves and shader cache|game and saves stay in place/)
  assert.equal(dialog.content.querySelector('[data-release-action="back"]').focused, true)
  click(state, 'cancel')
  assert.equal(state.dialog, null)
  assert.deepEqual(state.requests.map(request => request.command), ['release_catalog'])
  const again = await open(state)
  click(state, 'select', '0.2.0-rc.1')
  assert.match(state.dialog.content.innerHTML, /update channel from Experimental to RC/)
  assert.match(state.dialog.content.innerHTML, /This is a prerelease/)
  assert.doesNotMatch(state.dialog.content.innerHTML, /This is a downgrade/)
  click(state, 'back')
  assert.equal(state.dialog.attrs['aria-describedby'], undefined)
  assert.match(state.dialog.content.innerHTML, /data-release-action="select"/)
  assert.doesNotMatch(state.dialog.content.innerHTML, /Switch from/)
  click(state, 'select', '0.2.0-exp.4')
  assert.doesNotMatch(state.dialog.content.innerHTML, /update channel from/)
  assert.match(state.dialog.content.innerHTML, /This is a prerelease/)
  assert.doesNotMatch(state.dialog.content.innerHTML, /This is a downgrade/)
})

test('confirming installs only the verified selected version, locks busy state and handles double-click', async () => {
  const state = fixture()
  const dialog = await open(state)
  click(state, 'select', '0.1.2')
  // Double clicks and busy states do not approve.
  click(state, 'install', undefined, 2)
  assert.equal(state.requests.length, 1)
  state.runtimeBusy = true
  click(state, 'install')
  assert.equal(state.requests.length, 1)
  assert.match(dialog.status.textContent, /Wait for the current task to finish/)
  state.runtimeBusy = false
  const install = state.installUpdate
  state.flushPendingWrites = async () => {}
  click(state, 'install')
  assert.equal(state.dialog, null)
  await tick()
  assert.equal(state.requests.at(-1).command, 'install_release')
  assert.equal(state.requests.at(-1).args.version, '0.1.2')
  assert.equal(state.requests.at(-1).args.larpExe, 'F:/fixture/indica.exe')
  assert.equal(state.updateInstalling, true)
  const request = state.requests.at(-1)
  request.reject('fixture install failed')
  await tick()
  assert.equal(state.updateInstalling, false)
  assert.equal(state.notices.at(-1).text, 'fixture install failed')
  void install
})

test('chooser blocks busy opens, loads empty/error/retry states and ignores stale replies after close', async () => {
  const busy = fixture()
  busy.runtimeBusy = true
  await busy.showReleases()
  assert.equal(busy.requests.length, 0)
  const state = fixture()
  const failed = state.showReleases()
  state.requests[0].reject('offline')
  await failed
  assert.match(state.dialog.content.innerHTML, /Could not load releases\. Check your connection and try again\./)
  assert.equal(click(state, 'retry').dataset.releaseAction, 'retry')
  assert.equal(state.requests.length, 2)
  state.requests[1].resolve({ currentVersion: '0.2.0-exp.3', defaultChannel: 'experimental', releases: [] })
  await tick()
  assert.match(state.dialog.content.innerHTML, /No releases available\./)
  click(state, 'cancel')
  const malformed = fixture()
  await open(malformed, { releases: [{ version: 'bad' }] })
  assert.match(malformed.dialog.content.innerHTML, /Could not load releases/)
  click(malformed, 'cancel')
  const stale = fixture()
  const late = stale.showReleases()
  const old = stale.dialog
  old.close()
  const fresh = await open(stale)
  stale.requests[0].resolve(catalog)
  await late
  assert.equal(old.content.buttons.length, 0)
  assert.equal(stale.dialog, fresh)
  assert.match(fresh.content.innerHTML, /data-release-action="select"/)
})

test('dialog keyboard and gamepad-style navigation skip disabled rows, wrap and close on Escape', async () => {
  const state = fixture()
  const dialog = await open(state)
  assert.equal(state.document.activeElement, dialog.content.buttons.find(button => button.dataset.releaseVersion === '0.2.0-rc.1'))
  const buttons = () => dialog.querySelectorAll('button:not(:disabled)')
  let prevented = 0
  const key = (key, repeat = false) => dialog.onkeydown({ key, repeat, preventDefault() { prevented++ } })
  key('ArrowDown')
  assert.equal(state.document.activeElement, buttons()[1])
  key('End')
  assert.equal(state.document.activeElement, buttons().at(-1))
  key('ArrowDown')
  assert.equal(state.document.activeElement, buttons()[0])
  key('ArrowUp')
  assert.equal(state.document.activeElement, buttons().at(-1))
  key('Home')
  assert.equal(state.document.activeElement, buttons()[0])
  assert.ok(prevented >= 5)
  key('Enter', true)
  key(' ', true)
  key('Escape', true)
  assert.equal(dialog.open, true, 'held Escape does not close')
  key('Escape')
  assert.equal(dialog.open, false)
  assert.equal(state.dialog, null)
})

test('all 13 locales carry the Ultra and release chooser copy', async () => {
  const { readdirSync, readFileSync } = await import('node:fs')
  const dir = new URL('../src/locales/', import.meta.url)
  const files = readdirSync(dir).filter(name => name.endsWith('.ts')).sort()
  assert.equal(files.length, 13)
  const keys = [
    'High-end graphics with 150% draw distance, crowds and traffic. Uses more GPU memory.',
    'Exact Ultra needs an NVIDIA RTX GPU with DLSS Ray Reconstruction. This system gets the supported FSR fallback.',
    'All releases', 'Build {0}', 'Stable', 'RC', 'Default channel: {0}', 'Loading versions…',
    'Could not load releases. Check your connection and try again.', 'No releases available.',
    'Switch from v{0} to v{1}?', 'Channel: {0}', 'This changes your update channel from {0} to {1}.',
    'This is a prerelease. It may be less stable than a stable release.',
    'This is a downgrade from v{0} to v{1}. Your settings may not be compatible.',
    "v0.1.2's launcher has no release chooser. To return to a newer release, install it manually or wait for a later stable build.",
  ]
  for (const name of files) {
    const source = readFileSync(new URL(name, dir), 'utf8')
    const entries = new Map([...source.matchAll(/^\s*"([^"]+)":\s*"([^"]*)",?$/gm)].map(match => [match[1], match[2]]))
    for (const key of keys) {
      assert.ok(entries.get(key)?.trim(), `${name} missing ${key}`)
      const tokens = text => (text.match(/\{\d+\}/g) ?? []).sort()
      assert.deepEqual(tokens(entries.get(key)), tokens(key), `${name} placeholders for ${key}`)
    }
    const allKeys = [...source.matchAll(/^\s*"([^"]+)":/gm)].map(match => match[1])
    assert.equal(allKeys.length, new Set(allKeys).size, `${name} duplicate keys`)
  }
})
