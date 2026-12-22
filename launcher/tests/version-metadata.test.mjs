import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const repo = fileURLToPath(new URL('../../', import.meta.url))
const read = path => readFileSync(new URL(path, `file:///${repo.replace(/\\/g, '/')}/`), 'utf8')

const version = '0.2.0-exp.4'

test('experimental candidate version metadata agrees across frontend, Tauri, Rust and runtime', () => {
  assert.equal(JSON.parse(read('launcher/package.json')).version, version)
  assert.equal(JSON.parse(read('launcher/src-tauri/tauri.conf.json')).version, version)
  assert.match(read('launcher/src-tauri/Cargo.toml'), new RegExp(`^version = "${version.replaceAll('.', '\\.')}"$`, 'm'))
  assert.match(read('launcher/src-tauri/Cargo.lock'), new RegExp(`name = "larp-launcher"\\r?\\nversion = "${version.replaceAll('.', '\\.')}"`))
  assert.match(read('apps/larp/src/main.rs'), new RegExp(`const INDICA_VERSION: &str = "${version.replaceAll('.', '\\.')}";`))
  assert.match(read('README.md'), new RegExp(`## Status: ${version.replaceAll('.', '\\.')} experimental`))
  const updater = read('launcher/src-tauri/src/indica_update.rs')
  assert.match(updater, /option_env!\("INDICA_UPDATE_CHANNEL"\)\.unwrap_or\("stable"\)/)
  assert.match(updater, /"experimental"/)
  assert.match(read('launcher/src-tauri/build.rs'), /cargo:rerun-if-env-changed=INDICA_UPDATE_CHANNEL/)
})

test('all 13 localization catalogs carry active Raw and inactive Light/Raw Sun copy', () => {
  const dir = new URL('../src/locales/', import.meta.url)
  const files = readdirSync(dir).filter(name => name.endsWith('.ts')).sort()
  assert.equal(files.length, 13)
  const required = [
    '"Indica 0.2.0 experiments": "Indica 0.2.0 experiments"',
    '"Ray Reconstruction Denoiser (experimental)":',
    '"Raw Sun Shadow Reconstruction (experimental)":',
    'Stock keeps Indica native filtering. Light is reserved and inactive in this build. Raw Reflections enables the experimental raw reflection pipeline and requires Ray Reconstruction and a restart.',
    'Reserved for the deferred Raw Sun Shadow Reconstruction experiment and inactive in this build. Off by default.',
  ]
  for (const name of files) {
    const source = readFileSync(new URL(name, dir), 'utf8')
    for (const text of required) {
      assert.ok(source.includes(text), `${name} missing ${text}`)
    }
    const keys = [...source.matchAll(/^\s*"([^"]+)":/gm)].map(match => match[1])
    assert.equal(keys.length, new Set(keys).size, `${name} has duplicate localization keys`)
  }
})
