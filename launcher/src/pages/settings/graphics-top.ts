import type { ConfigFit } from '../../budget'
import { graphicsPresets, matchesPreset, presetHistory, type GraphicsPreset } from '../../graphics-presets'
import { t } from '../../i18n'
import { compactGpuName, displayChoice, el, formatChoiceLabel, formatSliderReadout, isNvidiaGpu, replaceContent, settingValue, tx } from '../../render'
import { state } from '../../state'
import { esc } from '../../ui'
import { renderFitHint } from '../../vram-fit'
import { settingCopy } from './copy'

const customHint = 'Your own mix of the settings below.'

function verdict(fit: ConfigFit, preset?: string): string {
  if (!fit.budget_gb) return t('Quality preset')
  const gpu = compactGpuName(state.hardware?.gpu)
  if (fit.verdict === 'over') {
    return preset ? t('{0} needs more VRAM than your {1} has', preset, gpu) : t('Your mix needs more VRAM than your {0} has', gpu)
  }
  // Compute advice also makes the verdict tight, without any shortage of memory.
  if (fit.reasons.some(reason => !reason.params.length)) {
    return preset ? t('{0} only just fits your {1}', preset, gpu) : t('Your mix only just fits your {0}', gpu)
  }
  return preset ? t('{0} fits your {1}', preset, gpu) : t('Your mix fits your {0}', gpu)
}

export function renderGraphicsTop(fit: ConfigFit): string {
  const presets = graphicsPresets()
  const current = presets.find(matchesPreset)
  const history = presetHistory(current?.id)
  const entry = current ?? presets.find(item => item.id === history?.id) ?? presets.find(item => item.id === 'balanced')!
  const pending = state.hardwarePending || !state.settingsLoaded
  const art = (id: string) => `<canvas width="264" height="264" data-art="${id}" aria-hidden="true"></canvas>`
  const hint = renderFitHint(fit) + (history?.undo && (history.kind === 'preset' || !history.undo.launch.console)
    ? `<button type="button" class="link-btn" id="undo-preset" data-action="undo-preset">${tx('Undo')}</button>` : '')
  return `<div class="verdict"><h1>${esc(verdict(fit, current && t(current.label)))}</h1>${hint}</div>
    <div class="looks" role="radiogroup" aria-label="${tx('Quality preset')}">
      ${presets.map(item => `<button type="button" class="look" role="radio" id="graphics-${item.id}"
        data-action="graphics-preset" data-profile="${item.id}" aria-checked="${item === current}"
        tabindex="${item === entry ? 0 : -1}"${pending ? ' disabled' : ''}>${art(item.id)}<span>${tx(item.label)}</span></button>`).join('')}
      <span class="look custom" role="radio" data-profile="custom" aria-disabled="true"
        aria-checked="${!current && !pending}"><span>${tx('Custom')}</span></span>
    </div>`
}

const sliderFacts = new Set(['draw_scale', 'crowd_density', 'traffic_density'])

/** Facts shown beside the preset picker; Ultra lists the actual recipe, not only its top-level scales. */
export function previewFacts(preset?: GraphicsPreset): { label: string; text: string }[] {
  const ultra = preset?.id === 'quality'
  const keys = ultra
    ? ['upscaler_mode', 'texture_detail', 'ray_reconstruction', 'global_illumination_quality', 'reflection_quality',
        'frame_generation', 'draw_scale', 'crowd_density', 'traffic_density']
    : ['upscaler_mode', 'texture_detail', 'draw_scale', 'crowd_density', 'traffic_density']
  const value = (key: string) => key === 'frame_generation'
    ? settingValue(key)
    : preset?.settings[key] ?? (key === 'upscaler_mode' && !preset ? displayChoice(key) : settingValue(key))
  const facts = keys.map(key => {
    const current = value(key)
    const text = sliderFacts.has(key)
      ? formatSliderReadout(key, current).text
      : formatChoiceLabel(key === 'texture_detail' && current === 'default' ? 'full' : current)
    return { label: tx(settingCopy[key].label), text }
  })
  if (ultra) {
    facts.push({
      label: tx('16× anisotropic filtering (experimental)'),
      text: (preset?.launch.aniso16 ?? state.config.launch.aniso16) ? t('On') : t('Off'),
    })
  }
  return facts
}

/** Describe a preset, or the player's own mix, in the side panel. */
export function showPreset(id?: string): void {
  const info = el('row-info')
  if (!info) return
  const presets = graphicsPresets()
  const preset = id === 'custom' ? undefined : presets.find(item => item.id === id) ?? presets.find(matchesPreset)
  document.querySelector('.setting-row.focused')?.classList.remove('focused')
  info.dataset.preset = preset?.id ?? 'custom'
  info.innerHTML = `<h2>${tx(preset?.label ?? 'Custom')}</h2><p>${tx(preset?.hint ?? customHint)}</p>
    ${preset?.id === 'quality' && !isNvidiaGpu() ? `<p class="quick-hint">${tx('Exact Ultra needs an NVIDIA RTX GPU with DLSS Ray Reconstruction. This system gets the supported FSR fallback.')}</p>` : ''}
    <dl class="costs">${previewFacts(preset).map(({ label, text }) => `<div><dt>${esc(label)}</dt><dd>${esc(text)}</dd></div>`).join('')}</dl>`
}

// The Indica leaf, coarser or finer like the picture each preset gives.
const leafPath = 'M 0 0.02 C -0.075 -0.08 -0.165 -0.16 -0.156 -0.26 C -0.285 -0.34 -0.285 -0.4 -0.174 -0.44 C -0.306 -0.55 -0.276 -0.62 -0.138 -0.68 C -0.165 -0.8 -0.066 -0.92 0 -1 C 0.066 -0.92 0.165 -0.8 0.138 -0.68 C 0.276 -0.62 0.306 -0.55 0.174 -0.44 C 0.285 -0.4 0.285 -0.34 0.156 -0.26 C 0.165 -0.16 0.075 -0.08 0 0 Z'
const veinPath = 'M 0 -0.02 L 0 -0.88 M 0 -0.20 L -0.165 -0.46 M 0 -0.20 L 0.165 -0.46 M 0 -0.40 L -0.138 -0.66 M 0 -0.40 L 0.138 -0.66'
const leaflets: readonly [number, number][] = [
  [-64, 42], [-43, 58], [-22, 74], [0, 86], [22, 74], [43, 58], [64, 42],
]
const presetGrid = (id: string, size: number) =>
  id === 'max-fps' ? 11 : id === 'performance' ? 20 : id === 'balanced' ? 44 : size

function drawArt(): void {
  const leaf = new Path2D(leafPath)
  const veins = new Path2D(veinPath)
  for (const canvas of document.querySelectorAll<HTMLCanvasElement>('.look canvas')) {
    const context = canvas.getContext('2d')
    const id = canvas.dataset.art!
    const size = canvas.width
    const grid = presetGrid(id, size)
    const source = document.createElement('canvas')
    source.width = source.height = grid
    const draw = source.getContext('2d', { willReadFrequently: grid < size })
    if (!context || !draw) continue
    const look = canvas.closest<HTMLElement>('.look')!
    const color = getComputedStyle(look).color
    const alpha = look.getAttribute('aria-checked') === 'true' ? 0.24 : 0.15
    draw.scale(grid / 128, grid / 128)
    draw.fillStyle = draw.strokeStyle = color
    draw.lineCap = 'round'
    draw.lineJoin = 'round'
    // stem
    draw.lineWidth = 5
    draw.beginPath()
    draw.moveTo(64, 108)
    draw.lineTo(64, 122)
    draw.stroke()
    for (const [angle, length] of leaflets) {
      draw.save()
      draw.translate(64, 108)
      draw.rotate(angle * Math.PI / 180)
      draw.translate(0, -14)
      draw.scale(length, length)
      draw.fill(leaf)
      if (id === 'quality') {
        // Finest tier: cut leaf veins into the silhouette so it reads as the most detailed.
        draw.save()
        draw.globalCompositeOperation = 'destination-out'
        draw.lineWidth = 0.014
        draw.stroke(veins)
        draw.restore()
      }
      draw.restore()
    }
    context.clearRect(0, 0, size, size)
    context.globalAlpha = alpha
    if (grid === size) {
      context.drawImage(source, 0, 0)
      continue
    }
    const pixels = draw.getImageData(0, 0, grid, grid).data
    const step = size / grid
    context.fillStyle = color
    for (let x = 0; x < grid; x++) {
      for (let y = 0; y < grid; y++) {
        const cover = pixels[(y * grid + x) * 4 + 3] / 255
        if (cover <= 0.12) continue
        context.globalAlpha = alpha * cover
        context.fillRect(x * step + 0.5, y * step + 0.5, step - 1.5, step - 1.5)
      }
    }
  }
}

export function drawGraphicsTop(fit: ConfigFit, show: boolean): void {
  const host = el('graphics-top')
  if (!host) return
  host.hidden = !show
  replaceContent(host, show ? renderGraphicsTop(fit) : '')
  if (show) drawArt()
}
