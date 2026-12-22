import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { resolutionChoices, resolutionGroups } from '../src/controls.ts'
import { launcherScript, modules } from './launcher-source.mjs'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})
globalThis.document = { documentElement: {} }
const { setLanguage } = await import('../src/i18n.ts')
const { backendText } = await import('../src/backend-text.ts')
const languages = ['ar', 'de', 'es', 'fr', 'it', 'ja', 'ko', 'pl', 'pt-BR', 'ru', 'tr', 'zh-CN', 'zh-TW']

function load(file, bindings, result) {
  const source = modules.find(module => module.fileName === file).statements
    .filter(node => !ts.isImportDeclaration(node))
    .map(node => node.getText().replace(/^export /, '')).join('\n')
  return runInNewContext(launcherScript(source + '\n;' + result), bindings)
}

function fixture(overrides = {}) {
  const calls = []
  const idle = { active: false, cacheReady: false, downloading: false, virageInstalled: false, virageVersion: '0.7.3', runs: [] }
  const options = modules.find(module => module.fileName === 'render.ts').statements
    .find(node => ts.isFunctionDeclaration(node) && node.name?.text === 'resolutionOptions')
  const resolutionOptions = runInNewContext(launcherScript(options.getText() + '\n;resolutionOptions'), {
    definitions: new Map(), resolutionChoices, resolutionGroups, esc: String, formatChoiceLabel: String, ...overrides,
  })
  const api = load('pages/benchmark.ts', {
    resolutionOptions,
    esc: String, t: String, tx: String, formatChoiceLabel: String, getLanguage: () => 'en',
    isBusyProcess: () => false, shadersReady: () => true, icons: {}, virageIcon: '',
    config: { paths: { gameDir: 'game', larpExe: 'core', dataDir: 'data', cacheDir: 'cache' }, launch: { console: 'series-x' } },
    values: {}, confirmAction: async () => true,
    openBenchmarkRun: async id => calls.push(['open', id]),
    deleteBenchmarkRun: async id => calls.push(['delete', id]),
    benchmarkHistory: async () => idle, updateChrome() {}, definitions: new Map(), backendText: String,
    flushPendingWrites: async () => calls.push('flush'), startBenchmark: async () => calls.push('start'),
    ...overrides,
  }, '({ page, renderBenchmark, renderDetail, renderHistory, renderOptions, manageRun, refresh, start, generate, showReport, onChange })')
  api.page.history = { ...idle }
  return { ...api, calls }
}

test('Benchmark variants show all output groups and keep the selected size', () => {
  const { page, renderBenchmark } = fixture({ hardware: { displayWidth: 5120, displayHeight: 1440 } })
  page.variants.push({ resolution: '2160x1440', profile: 'current', upscaler: 'current', upscalerMode: 'current', textureDetail: 'current' })
  const select = renderBenchmark().match(/data-bench-field="resolution"[^>]*>([\s\S]*?)<\/select>/)[1]
  assert.equal(select.match(/<optgroup/g).length, 6)
  assert.equal(select.match(/<option /g).length, 25)
  assert.match(select, /value="current">Current<\/option><optgroup label="32:9">/)
  assert.match(select, /value="2160x1440" selected/)
})

test('Benchmark explains the initial download and distinguishes it from running and stopping', () => {
  const { page, renderBenchmark } = fixture()
  assert.match(renderBenchmark(), /First run downloads VIrage/)
  Object.assign(page.history, { active: true, downloading: true })
  assert.match(renderBenchmark(), /Downloading VIrage…/)
  assert.doesNotMatch(renderBenchmark(), /First run downloads/)
  Object.assign(page.history, { downloading: false, virageInstalled: true })
  assert.match(renderBenchmark(), /Running…/)
  page.stopping = true
  assert.match(renderBenchmark(), /Stopping…/)
})

test('A populated cache unlocks a restarted launcher and profile changes only add a hint', async () => {
  const { page, renderBenchmark, refresh } = fixture({
    shadersReady: () => false,
    benchmarkHistory: async cacheDir => ({ active: false, cacheReady: cacheDir === 'cache', runs: [] }),
  })
  assert.match(renderBenchmark(), /data-bench-start disabled/)
  await refresh()
  assert.doesNotMatch(renderBenchmark(), /data-bench-start disabled/)
  assert.match(renderBenchmark(), /Frame generation is always off/)
  const variant = { profile: 'series-x', resolution: 'current', upscaler: 'current', upscalerMode: 'current', textureDetail: 'current' }
  page.variants.push(variant)
  assert.doesNotMatch(renderBenchmark(), /different console profile/)
  variant.profile = 'series-s'
  assert.match(renderBenchmark(), /different console profile/)
  assert.doesNotMatch(renderBenchmark(), /data-bench-start disabled/)
  const baselineOnly = fixture({ shadersReady: profile => profile !== 'series-s' })
  baselineOnly.page.variants.push(variant)
  assert.match(baselineOnly.renderBenchmark(), /different console profile/)
  const fresh = fixture()
  fresh.page.variants.push(variant)
  assert.doesNotMatch(fresh.renderBenchmark(), /different console profile/)
})

test('Start waits for pending settings and aborts on write failure or Stop', async () => {
  const ready = fixture()
  await ready.start()
  assert.deepEqual(ready.calls, ['flush', 'start'])
  const failed = fixture({ flushPendingWrites: async () => { throw Error('write failed') } })
  await failed.start()
  assert.match(failed.page.error, /write failed/)
  assert.equal(failed.page.pending, false)
  assert.deepEqual(failed.calls, [])
  const stopped = fixture({ flushPendingWrites: async () => { stopped.page.stopping = true } })
  await stopped.start()
  assert.deepEqual(stopped.calls, [])
})

test('Details show pacing, open the selected folder and drop deleted runs from comparisons', async () => {
  const { page, renderDetail, manageRun, calls } = fixture()
  const run = { id: 'run-1', started: 1, passes: [], track: 'atlantic', variant: 0, settings: { vsync: 'on', frame_pacing: 'off' } }
  page.history.runs = [run]
  page.detail = run.id
  page.selected = [run.id, 'run-2']
  assert.match(renderDetail(run), /VSync<\/dt><dd>on/)
  assert.match(renderDetail(run), /Smooth frame pacing<\/dt><dd>off/)
  page.history.active = true
  assert.match(renderDetail(run), /data-bench-delete="run-1" disabled/)
  await manageRun(run.id, false)
  await manageRun(run.id, true)
  assert.deepEqual(calls, [['open', 'run-1']])
  page.history.active = false
  await manageRun(run.id, true)
  assert.deepEqual(calls.at(-1), ['delete', 'run-1'])
  assert.equal(page.detail, '')
  assert.deepEqual([...page.selected], ['run-2'])
  assert.equal(page.history.runs.length, 0)
})

test('Benchmark track list matches the backend and every run option is selectable', () => {
  const rust = readFileSync(new URL('../src-tauri/src/benchmark.rs', import.meta.url), 'utf8')
  const block = /pub const TRACKS: &\[&str\] = &\[([\s\S]*?)\];/.exec(rust)[1]
  const backend = [...block.matchAll(/"([^"]+)"/g)].map(match => match[1])
  assert.equal(backend.length, 10)
  const { page, renderBenchmark, onChange } = fixture()
  const select = /<select id="bench-track"[^>]*>([\s\S]*?)<\/select>/.exec(renderBenchmark())[1]
  const options = [...select.matchAll(/<option value="([^"]+)"([^>]*)>([^<]+)<\/option>/g)]
  assert.deepEqual(options.map(option => option[1]), backend)
  assert.equal(options[0][1], 'virage-reference')
  assert.match(options[0][2], /\bselected\b/)
  assert.equal(options[0][3], 'VIrage Reference')
  assert.equal(options.find(option => option[1] === 'vice-city-downtown-1')[3], 'Vice City Downtown 1')
  let stopped = 0
  onChange({ target: { value: 'emerald-spring', dataset: { benchTrack: '' } }, stopPropagation() { stopped++ } })
  assert.equal(page.track, 'emerald-spring')
  assert.equal(stopped, 1)
  assert.match(renderBenchmark(), /<option value="emerald-spring" selected>Emerald Spring<\/option>/)
})

test('Benchmark pinned-download and provisioning failures are explained in every locale', async () => {
  const url = 'https://github.com/skuza-oss/vodka/releases/download/v0.9.0-rc.4/virage-v0.7.3.post1-win-x64.zip'
  const sha = 'Downloading VIrage: SHA-256 mismatch for virage-v0.7.3.post1-win-x64. Expected ' + 'a'.repeat(64) + ', received ' + 'b'.repeat(64)
  const missingInstall = 'The VIrage installation is incomplete. Remove C:\\Indica\\benchmark-tools\\virage-v0.7.3.post1-win-x64 and try again.'
  const missingTrack = 'VIrage track is missing: C:\\Indica\\tracks\\zones\\atlantic.toml'
  for (const lang of languages) {
    await setLanguage(lang, null)
    const http = backendText(`Downloading VIrage: HTTP status client error (404 Not Found) for url (${url})`)
    assert.ok(http.includes('404') && http.includes('VIrage'), lang + ' ' + http)
    assert.doesNotMatch(http, /Downloading VIrage|HTTP status client error|https?:\/\//, lang)
    const dns = backendText(`Downloading VIrage: error sending request for url (${url}): client error (Connect): dns error: failed to lookup address information`)
    assert.match(dns, /VIrage/, lang)
    assert.doesNotMatch(dns, /Downloading VIrage|error sending request|dns error|failed to lookup/, lang)
    const timeout = backendText(`Downloading VIrage: error sending request for url (${url}): operation timed out`)
    assert.doesNotMatch(timeout, /Downloading VIrage|error sending request|timed out/i, lang)
    const mismatch = backendText(sha)
    assert.ok(mismatch.includes('virage-v0.7.3.post1-win-x64') && mismatch.includes('a'.repeat(64)) && mismatch.includes('b'.repeat(64)), lang)
    assert.doesNotMatch(mismatch, /Downloading VIrage|SHA-256 mismatch for/, lang)
    const incomplete = backendText(missingInstall)
    assert.ok(incomplete.includes('C:\\Indica\\benchmark-tools\\virage-v0.7.3.post1-win-x64'), lang)
    assert.doesNotMatch(incomplete, /The VIrage installation is incomplete\. Remove/, lang)
    const track = backendText(missingTrack)
    assert.ok(track.includes('C:\\Indica\\tracks\\zones\\atlantic.toml'), lang)
    assert.doesNotMatch(track, /VIrage track is missing:/, lang)
    const failed = backendText('Downloading VIrage failed')
    assert.match(failed, /VIrage/, lang)
    assert.doesNotMatch(failed, /Downloading VIrage|Downloading VIrage failed/, lang)
    const tooLarge = backendText('Downloading VIrage: The VIrage archive is too large')
    assert.doesNotMatch(tooLarge, /Downloading VIrage|The VIrage archive is too large/, lang)
    const exit = backendText('VIrage failed (exit code: 1)')
    assert.ok(exit.includes('exit code: 1'), lang)
    assert.doesNotMatch(exit, /VIrage failed/, lang)
  }
  await setLanguage('en', null)
  assert.equal(backendText(`Downloading VIrage: HTTP status client error (404 Not Found) for url (${url})`), 'Could not download VIrage. HTTP error 404.')
  assert.equal(backendText('Downloading VIrage failed'), 'Could not download VIrage. Network request failed.')
  assert.equal(backendText('The VIrage archive is incomplete'), 'The VIrage archive is incomplete')
  assert.equal(backendText('VIrage failed (exit code: 1)'), 'VIrage failed (exit code: 1)')
  assert.equal(backendText('Could not download SDL3 3.4.20. HTTP error 503.'), 'Could not download SDL3 3.4.20. HTTP error 503.')
})

test('a failed start shows the localized pinned-download error and releases the busy state', async () => {
  const error = 'Downloading VIrage: HTTP status client error (404 Not Found) for url (https://github.com/skuza-oss/vodka/releases/download/v0.9.0-rc.4/virage-v0.7.3.post1-win-x64.zip)'
  await setLanguage('de', null)
  const api = fixture({ startBenchmark: async () => { throw error }, backendText })
  await api.start()
  assert.equal(api.page.pending, false)
  assert.equal(api.page.error, error)
  assert.equal(api.page.history.downloading, false)
  const html = api.renderBenchmark()
  assert.match(html, /Download von VIrage fehlgeschlagen\. HTTP-Fehler 404\./)
  assert.doesNotMatch(html, /HTTP status client error|github\.com\/skuza-oss/)
  assert.match(html, /data-bench-start(?![^>]*disabled)/)
  await setLanguage('en', null)
})

test('report generation failures show the localized message without an Error prefix', async () => {
  const run = { id: 'r1', started: 1700000000, track: 'atlantic', variant: 0, repeat: 1, warmup: false, status: 'complete', trackHash: 'h', summary: { fps_mean: 60, frametime_p95_ms: 16, frametime_p99_ms: 18 }, settings: {}, passes: [], batch: 'b', message: null }
  const { page, generate, renderHistory } = fixture({ renderReport: async () => { throw new Error('Could not create the PNG report.') } })
  page.history.runs = [run]
  page.selected = ['r1']
  await generate()
  assert.equal(page.reportError, 'Could not create the PNG report.')
  assert.match(renderHistory(), /bench-error" role="alert">Could not create the PNG report\.<\/p>/)
  const reportSource = modules.find(module => module.fileName === 'pages/benchmark/report.ts').statements
    .filter(node => !ts.isImportDeclaration(node)).map(node => node.getText().replace(/^export /, '')).join('\n')
  const failing = runInNewContext(launcherScript(reportSource + '\n;({ renderReport })'), {
    Image: class { async decode() { throw new Error('EncodingError') } }, virageIcon: '',
    document: { createElement: () => ({}) }, getComputedStyle: () => ({ getPropertyValue: () => '' }),
  })
  await assert.rejects(failing.renderReport([run], {
    title: 'Benchmark report', credit: 'Powered by VIrage', failure: 'Could not create the PNG report.',
    track: 'Atlantic', metrics: ['a', 'b', 'c'], name: () => 'A', number: String, settings: () => [],
  }), { message: 'Could not create the PNG report.' })
})

test('report preview saves and copies the PNG, reports cancel and errors, and cleans up on close', async () => {
  const saved = [], writesList = [], listeners = {}
  let saveResult = true, saveError, copyError
  const run = { id: 'r1', started: 1700000000, track: 'atlantic', variant: 0, repeat: 1, warmup: false, status: 'complete', trackHash: 'h', summary: { fps_mean: 60, frametime_p95_ms: 16, frametime_p99_ms: 18 }, settings: {}, passes: [], batch: 'b', message: null }
  const preview = { replaced: null, replaceChildren(node) { this.replaced = node } }
  const status = { textContent: '', classList: { toggled: null, toggle(name, on) { this.toggled = [name, on] } } }
  const dialog = {
    open: false, removed: false,
    setAttribute() {},
    addEventListener(type, fn) { (listeners[type] ??= []).push(fn) },
    querySelector(selector) {
      if (selector === '.bench-preview') return preview
      if (selector === '#bench-report-status') return status
      return null
    },
    showModal() { this.open = true },
    close() { this.open = false; for (const fn of listeners.close ?? []) fn() },
    remove() { this.removed = true },
  }
  class ClipboardItem { constructor(data) { this.data = data } }
  const canvas = { tag: 'canvas' }
  const api = fixture({
    document: { getElementById: () => null, createElement: tag => { assert.equal(tag, 'dialog'); return dialog }, body: { appendChild(node) { assert.equal(node, dialog) } } },
    navigator: { clipboard: { write: async items => { if (copyError) throw copyError; writesList.push(items) } } },
    ClipboardItem,
    saveBenchmarkReport: async bytes => { saved.push(bytes); if (saveError) throw saveError; return saveResult },
    renderReport: async () => ({ blob: new Blob([new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10])]), canvas }),
  })
  api.page.history = { ...api.page.history, runs: [run] }
  api.page.selected = ['r1']
  await api.generate()
  assert.equal(api.page.exporting, false)
  assert.equal(dialog.open, true)
  assert.equal(preview.replaced, canvas)
  const click = async action => {
    const target = action === 'backdrop' ? dialog : { closest: () => ({ dataset: { report: action } }) }
    for (const fn of listeners.click ?? []) await fn({ target })
  }
  await click('save')
  assert.deepEqual([...saved[0]], [137, 80, 78, 71, 13, 10, 26, 10])
  assert.equal(status.textContent, 'Report saved.')
  saveResult = false
  await click('save')
  assert.equal(status.textContent, '')
  saveError = 'Invalid benchmark report image'
  await click('save')
  assert.equal(status.textContent, 'Invalid benchmark report image')
  assert.deepEqual(status.classList.toggled, ['bench-error', true])
  saveError = undefined
  await click('copy')
  assert.equal(writesList.length, 1)
  assert.ok(writesList[0][0].data['image/png'])
  assert.equal(status.textContent, 'Report copied.')
  assert.deepEqual(status.classList.toggled, ['bench-error', false])
  copyError = new Error('Clipboard denied')
  await click('copy')
  assert.equal(status.textContent, 'Error: Clipboard denied')
  assert.deepEqual(status.classList.toggled, ['bench-error', true])
  await click('close')
  assert.equal(dialog.open, false)
  assert.equal(dialog.removed, true)
  assert.equal(api.page.report, undefined)
})

test('PNG report uses its translated heading and finite chart coordinates for invalid frame times', async () => {
  const labels = []
  const ctx = new Proxy({
    fillText: label => labels.push(label),
    roundRect: (...args) => assert.ok(args.slice(0, 4).every(Number.isFinite)),
    measureText: () => ({ width: 10 }),
  }, { get: (target, key) => target[key] ?? (() => {}) })
  const canvas = { getContext: () => ctx, toBlob: done => done({}) }
  const { renderReport, fpsAt } = load('pages/benchmark/report.ts', {
    Image: class { async decode() {} }, virageIcon: '',
    Path2D: class { addPath() {} }, document: { createElement: () => canvas },
    getComputedStyle: () => ({ getPropertyValue: () => '' }),
  }, '({ renderReport, fpsAt })')
  for (const ms of [0, -1, Infinity, NaN, Number.MIN_VALUE]) assert.equal(fpsAt(ms), 0)
  assert.equal(fpsAt(20), 50)
  await renderReport([{ summary: { fps_mean: 60, frametime_p95_ms: 0, frametime_p99_ms: -1 } }], {
    title: 'Rapport', credit: 'Avec VIrage', track: 'Atlantic', name: () => 'A', number: String, settings: () => [],
    metrics: ['FPS', 'p95', 'p99'],
  })
  assert.ok(labels.includes('Rapport · Atlantic'))
  assert.ok(labels.some(label => label.startsWith('Avec VIrage')))
})
