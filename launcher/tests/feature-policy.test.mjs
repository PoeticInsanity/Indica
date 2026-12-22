import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})

const { launchFields } = await import('../src/controls.ts')
const { t } = await import('../src/i18n.ts')
const { renderSwitch } = await import('../src/ui.ts')

const names = ['renderLaunchFieldRow', 'getFieldDimState', 'launchChoiceLabel', 'isLaunchModified']
const script = launcherScript(statements
  .filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
  .map(node => node.getText()).join('\n'))

function fixture(saved = {}) {
  const launch = {
    rrDenoiser: 'raw', sunRr: true, cpuPlacement: 'x3d', listPriority: 'on', translatorThreads: '6',
    ...saved,
  }
  const state = {
    config: { launch },
    boot: {
      defaultLaunch: { rrDenoiser: 'stock', sunRr: false, cpuPlacement: 'auto', listPriority: 'auto', translatorThreads: 'auto' },
      featurePolicy: {
        id: 'indica-exp.4-feature-policy-v1', version: 1, buildVersion: '0.2.0-exp.4',
        rawReflections: false, lightDenoiser: false, rawSun: false,
        cpuPlacementOverrides: false, titlePriorityOverrides: false, translatorThreadOverrides: false,
        rawReflectionsReason: 'Raw Reflections is unavailable in 0.2.0-exp.4 because matched gameplay acceptance is not verified; using Stock.',
        lightDenoiserReason: 'Light denoiser is unavailable in 0.2.0-exp.4; using Stock.',
        rawSunReason: 'Raw Sun Shadow Reconstruction is unavailable in 0.2.0-exp.4; using Off.',
        cpuPlacementReason: 'CPU placement overrides are unavailable in 0.2.0-exp.4; using Auto.',
        titlePriorityReason: 'List translator priority overrides are unavailable in 0.2.0-exp.4; using Auto.',
        translatorThreadsReason: 'Translator thread overrides are unavailable in 0.2.0-exp.4; using Auto.',
      },
    },
    launchFields, t, esc: String, tx: (...args) => t(...args), icons: {}, renderSwitch,
    getLanguage: () => 'en', settingValue: () => 'default',
  }
  runInNewContext(script, state)
  state.field = key => launchFields.find(field => field.key === key)
  return state
}

test('saved Raw, Light, Raw Sun and unverified scheduling requests render disabled effective values', () => {
  const app = fixture()
  for (const key of ['rrDenoiser', 'sunRr', 'cpuPlacement', 'listPriority', 'translatorThreads']) {
    const dim = app.getFieldDimState(key)
    assert.equal(dim.disabled, true, key)
    assert.match(dim.offHint, /^Unavailable in this build: .*0\.2\.0-exp\.4/, key)
  }
  assert.match(app.getFieldDimState('rrDenoiser').offHint, /using Stock/)
  assert.match(app.getFieldDimState('sunRr').offHint, /using Off/)
  assert.match(app.getFieldDimState('cpuPlacement').offHint, /using Auto/)
  const light = fixture({ rrDenoiser: 'light' })
  assert.match(light.getFieldDimState('rrDenoiser').offHint, /Light denoiser is unavailable/)
  assert.equal(light.config.launch.rrDenoiser, 'light', 'saved preference must survive')

  const rr = app.renderLaunchFieldRow(app.field('rrDenoiser'))
  assert.match(rr, /<select [^>]*data-option="rrDenoiser"[^>]* disabled>/)
  assert.match(rr, /<option value="raw">/)
  assert.match(rr, /<option value="stock" selected>/)
  assert.match(rr, /Unavailable in this build: Raw Reflections is unavailable/)
  assert.equal(app.config.launch.rrDenoiser, 'raw', 'saved Raw choice stays saved')
  assert.equal(app.config.launch.sunRr, true, 'saved Raw Sun choice stays saved')
  assert.equal(app.config.launch.cpuPlacement, 'x3d', 'saved CPU placement stays saved')

  const sun = app.renderLaunchFieldRow(app.field('sunRr'))
  assert.match(sun, /class="switch[^"]*"[^>]*disabled|disabled[^>]*role="switch"|role="switch"[^>]*disabled/)
  assert.match(sun, /Unavailable in this build: Raw Sun Shadow Reconstruction/)
  for (const key of ['cpuPlacement', 'listPriority', 'translatorThreads']) {
    const row = app.renderLaunchFieldRow(app.field(key))
    assert.match(row, new RegExp(`<select [^>]*data-option="${key}"[^>]* disabled>`), key)
    assert.match(row, /<option value="auto" selected>/, key)
    assert.match(row, /Unavailable in this build:/, key)
  }
})

test('policy-enabled builds still show the saved explicit denoiser choice', () => {
  const app = fixture()
  app.boot.featurePolicy.rawReflections = true
  assert.equal(app.getFieldDimState('rrDenoiser').disabled, false)
  assert.match(app.renderLaunchFieldRow(app.field('rrDenoiser')), /<option value="raw" selected>/)
  const light = fixture({ rrDenoiser: 'stock' })
  light.boot.featurePolicy.rawReflections = false
  light.boot.featurePolicy.lightDenoiser = true
  assert.equal(light.getFieldDimState('rrDenoiser').disabled, false)
  assert.match(light.renderLaunchFieldRow(light.field('rrDenoiser')), /<option value="stock" selected>/)
})
