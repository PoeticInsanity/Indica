import { t } from './i18n'
import { flushSettingWrites, forkDefaultProfile, saveConfig } from './persistence'
import { dlssFgStackState, isNvidiaGpu, settingValue } from './render'
import { state } from './state'
import type { LaunchOptions, Values } from './types'
import { views } from './views'

export type GraphicsPreset = {
  id?: string
  launch: Partial<LaunchOptions>
  settings: Values
}

// Frozen owner Ultra recipe (0.2.0-exp.4 plan Appendix A). Internal ID stays
// "quality" so existing profiles, actions and tests remain compatible.
const ULTRA_ID = 'quality'

// All 85 settings.ini values from the frozen owner reference. Launcher-only
// values (console, DLSS preset, RT, anisotropy, async compute, unlocker, Sun)
// live in ULTRA_LAUNCH; Raw/Light selection follows the build policy and is
// deliberately not part of this preset.
export const ULTRA_SETTINGS: Values = {
  // [picture]
  ray_reconstruction: 'on',
  reflex: 'boost',
  upscaler_mode: 'quality',
  frame_generation: 'off',
  draw_scale: '150%',
  crowd_density: '150%',
  traffic_density: '150%',
  upscaler_sharpening: 'off',
  motion_blur: 'off',
  frame_rate: '60',
  depth_of_field: 'on',
  frame_warp: 'off',
  heat_haze: 'on',
  motion_blur_scale: '0.25',
  vignette: 'on',
  upscaler: 'dlss',
  texture_detail: 'full',
  frame_generator: 'dlss',
  // [untested]
  directional_shadow_quality: 'high',
  global_illumination_quality: 'ultra',
  lighting_quality: 'high',
  local_shadow_quality: 'ultra',
  mirror_quality: 'high',
  particle_quality: 'ultra',
  reflection_quality: 'ultra',
  ssro_sample_count: '8',
  subsurface_scatter_quality: 'ultra',
  tessellation: 'ultra',
  texture_quality: 'ultra',
  volumetrics_quality: 'ultra',
  water_quality: 'high',
  async_compute_enabled: 'off',
  bvh_quality: 'ultra',
  damage_models_enabled: 'on',
  decal_quality: 'ultra',
  decoration_resolution_shift: '0',
  deepsurface_quality: 'ultra',
  directional_screen_space_shadow_quality: '2',
  fur_display_quality: 'ultra',
  hair_gpu_memory_budget: 'ultra',
  hair_simulation_quality: 'ultra',
  texture_streaming_quality: 'ultra',
  ped_max_texture_quality: 'ultra',
  ped_prop_max_texture_quality: 'ultra',
  pom_quality: 'ultra',
  rt_directional_shadows: 'low',
  rt_lod_light_shadows: 'on',
  rt_dynamic_shadows: 'on',
  shadow_alpha_shadow_quality: 'ultra',
  shadow_alpha_tinted_shadows: 'on',
  shadow_grass_shadows: 'ultra',
  shadow_long_shadows: 'on',
  shadow_particle_shadows: 'on',
  shadow_soft_shadows: 'ultra',
  tree_tessellation_enabled: 'off',
  vehicle_max_texture_quality: 'ultra',
  vehicle_hd_count: '8',
  volumetrics_lighting_quality: 'ultra',
  volumetrics_raymarch_resolution_unclamped: 'on',
  water_lighting_quality: 'ultra',
  water_simulation_quality: 'ultra',
  water_surface_wave_sim_quality: 'ultra',
  weapon_max_texture_quality: 'ultra',
  map_msaa: 'on',
  vrs_enabled: 'off',
  timecycle_quality: 'ultra',
  rt_local_shadows: 'low',
  alpha_transmission: 'high',
  max_tex_upgrades_per_frame: '40',
  small_cull_threshold: '4',
  tex_lod_scale_buildings: '2',
  tex_lod_scale_global: '4',
  tex_lod_scale_hd: '4',
  tex_lod_scale_lod: '8',
  tex_lod_scale_mat_high: '1',
  tex_lod_scale_mat_low: '2',
  tex_lod_scale_mat_med: '2',
  tex_lod_scale_objects: '2',
  tex_lod_scale_orphan_hd: '4',
  tex_lod_scale_slod1: '16',
  tex_lod_scale_slod2: '32',
  tex_lod_scale_slod3: '64',
  tex_lod_scale_slod4: '128',
  vehicle_lod_bias: '-0.5',
  water_tessellation_quality: 'ultra',
}

export const ULTRA_LAUNCH: Partial<LaunchOptions> = {
  console: 'series-x',
  dlssPreset: 'K',
  dlssInt8: 'off',
  rt: 'hardware',
  aniso16: true,
  asyncCompute: true,
  useMfgUnlocker: false,
  sunRr: false,
}

// Layer options whose omitted ("default") value already means the recipe value.
// Matching an existing owner profile treats these absent keys as equivalent.
const ULTRA_DEFAULT_EQUIVALENTS: Values = {
  depth_of_field: 'on',
  frame_warp: 'off',
  heat_haze: 'on',
  vignette: 'on',
  texture_detail: 'full',
}

const profiles = [
  { id: 'max-fps', label: 'Max FPS', mode: 'performance', draw: '50%', density: '40%',
    hint: 'Highest FPS for 8 GB GPUs. Softer image.' },
  { id: 'performance', label: 'Performance', mode: 'balanced', draw: '70%', density: '50%',
    hint: 'Smooth FPS with clean visuals.' },
  { id: 'balanced', label: 'Balanced', mode: 'quality', draw: '80%', density: '75%',
    hint: 'Best mix of sharpness and FPS.' },
  { id: ULTRA_ID, label: 'Ultra', mode: 'quality', draw: '150%', density: '150%',
    hint: 'High-end graphics with 150% draw distance, crowds and traffic. Uses more GPU memory.' },
]

// Adapted from recompdev/tequila v0.3.0 (49973e7, GPL-3.0) and LMB v0.6.3.
// Only the console selector owns these detail overrides.
const proDetail: Values = {
  bvh_quality: 'ultra',
  rt_directional_shadows: 'low',
  rt_lod_light_shadows: 'on',
  rt_dynamic_shadows: 'on',
  global_illumination_quality: 'high',
  reflection_quality: 'high',
  mirror_quality: 'high',
  directional_shadow_quality: 'high',
  local_shadow_quality: 'high',
  shadow_soft_shadows: 'high',
  directional_screen_space_shadow_quality: '2',
  lighting_quality: 'high',
  particle_quality: 'high',
  subsurface_scatter_quality: 'high',
  tessellation: 'high',
  texture_quality: 'high',
  volumetrics_quality: 'medium',
  water_quality: 'high',
  async_compute_enabled: 'on',
  damage_models_enabled: 'on',
  decal_quality: 'high',
  decoration_resolution_shift: '0',
  deepsurface_quality: 'high',
  fur_display_quality: 'high',
  hair_gpu_memory_budget: 'high',
  hair_simulation_quality: 'high',
  texture_streaming_quality: 'medium',
  ped_max_texture_quality: 'high',
  ped_prop_max_texture_quality: 'high',
  pom_quality: 'high',
  shadow_alpha_shadow_quality: 'high',
  shadow_alpha_tinted_shadows: 'on',
  shadow_grass_shadows: 'high',
  shadow_long_shadows: 'on',
  shadow_particle_shadows: 'on',
  tree_tessellation_enabled: 'off',
  vehicle_max_texture_quality: 'ultra',
  vehicle_hd_count: '2',
  volumetrics_lighting_quality: 'medium',
  volumetrics_raymarch_resolution_unclamped: 'on',
  water_lighting_quality: 'high',
  water_simulation_quality: 'high',
  water_surface_wave_sim_quality: 'high',
  weapon_max_texture_quality: 'medium',
  map_msaa: 'on',
  vrs_enabled: 'on',
  timecycle_quality: 'medium',
}

export function activeConsoleProfile() {
  if (state.config.launch.console !== 'series-x') return 'series-s'
  // Pro is stored as Series X plus overrides, with no separate profile ID.
  // A majority distinguishes a customized Pro from isolated Series X tweaks.
  const entries = Object.entries(proDetail)
  const matches = entries.filter(([key, value]) => settingValue(key) === value)
  return matches.length > entries.length / 2 ? 'ps5-pro' : 'series-x'
}

export function consoleProfileEdit(id: string): GraphicsPreset {
  const pro = id === 'ps5-pro'
  if (!pro && activeConsoleProfile() !== 'ps5-pro') {
    return { launch: { console: id }, settings: {} }
  }
  const nvidia = isNvidiaGpu()
  const dlss = nvidia && ['default', 'dlss'].includes(settingValue('upscaler'))
  const settings: Values = {
    ...proDetail,
    ray_reconstruction: nvidia ? 'on' : 'default',
    reflex: nvidia ? 'boost' : 'default',
  }
  if (!pro) {
    for (const [key, value] of Object.entries(settings)) {
      if (settingValue(key) !== value) delete settings[key]
      else settings[key] = key === 'reflex' && dlss ? 'on' : 'default'
    }
  }
  return { launch: { console: pro ? 'series-x' : id }, settings }
}

export function presetOverrides() {
  const pins = state.config.linux?.pins
  return (['upscaler', 'upscaler_mode', 'frame_generation'] as const).filter(key => pins?.[key])
}

export function smartFrameGeneration(enabled = true): GraphicsPreset {
  // Keep the unlocker choice: RTX 20/30 load it at launch to switch DLSS on in F10.
  if (!enabled) return { launch: {}, settings: { frame_generation: 'default' } }
  const multiplier = state.config.linux?.pins.frame_generation ?? '2x'
  const { provider, streamlineReady, mfgReady } = dlssFgStackState(multiplier, 'dlss')
  // Never trade away the player's neural rendering preference in an automatic preset.
  const unlock = provider === 'unlocker' && streamlineReady && mfgReady && settingValue('neural_rendering') !== 'on'
  const dlss = streamlineReady && (provider === 'native' || provider === 'int8' || unlock)
  return {
    launch: { useMfgUnlocker: unlock },
    settings: { frame_generator: dlss ? 'dlss' : 'fsr', frame_generation: '2x' },
  }
}

function ultraSettings(): Values {
  const settings: Values = { ...ULTRA_SETTINGS }
  if (!isNvidiaGpu()) {
    // Keep the exact recipe where supported. Without an NVIDIA RTX DLSS RR
    // path, use the same supported upscaler/RT/Reflex fallback as other presets.
    settings.upscaler = 'fsr'
    settings.ray_reconstruction = 'default'
    settings.reflex = 'default'
    settings.frame_generator = 'default'
  }
  for (const key of presetOverrides()) delete settings[key]
  return settings
}

function ultraLaunch(): Partial<LaunchOptions> {
  const launch: Partial<LaunchOptions> = { ...ULTRA_LAUNCH }
  if (!isNvidiaGpu()) launch.dlssPreset = 'default'
  return launch
}

export function graphicsPresets() {
  const nvidia = isNvidiaGpu()
  const fg = smartFrameGeneration()
  const pins = presetOverrides()
  return profiles.map(profile => {
    if (profile.id === ULTRA_ID) return { ...profile, launch: ultraLaunch(), settings: ultraSettings() }
    const settings: Values = {
      ...fg.settings,
      upscaler: nvidia ? 'dlss' : 'fsr', upscaler_mode: profile.mode,
      texture_detail: profile.id === 'max-fps' ? '1 level down' : 'full',
      draw_scale: profile.draw, lod_scale: 'default',
      crowd_density: profile.density, traffic_density: profile.density,
    }
    for (const key of pins) delete settings[key]
    return { ...profile, launch: fg.launch, settings }
  })
}

function launchValue(key: keyof LaunchOptions): unknown {
  return state.config.launch[key] ?? state.boot?.defaultLaunch?.[key]
}

function launchMatches(launch: Partial<LaunchOptions>, ignore: readonly string[] = []): boolean {
  return Object.entries(launch).every(([key, expected]) => {
    if (ignore.includes(key)) return true
    const current = launchValue(key as keyof LaunchOptions)
    if (key === 'dlssPreset' && expected === 'K') return current === 'K' || current === 'default'
    return current === expected
  })
}

// Frame generation is independently adjustable and runtime availability can change.
// Ultra also matches its launch recipe (console, DLSS K, RT, anisotropy, async
// compute, unlocker off, Sun off) and treats omitted layer defaults as equal.
export function matchesPreset(preset: GraphicsPreset): boolean {
  if (state.hardwarePending) return false
  const { id, launch, settings } = preset
  const skip = (key: string) => key === 'frame_generation' || key === 'frame_generator'
  const ultra = id === ULTRA_ID
  const settingsMatch = Object.entries(settings).every(([key, value]) => {
    if (skip(key)) return true
    const current = settingValue(key)
    if (current === value) return true
    if (!ultra || current !== 'default') return false
    if (ULTRA_DEFAULT_EQUIVALENTS[key] === value) return true
    return key === 'upscaler' && value === (isNvidiaGpu() ? 'dlss' : 'fsr')
  })
  if (!settingsMatch) return false
  if (!ultra) return true
  // A customized Pro profile must never be presented as Ultra.
  if (activeConsoleProfile() === 'ps5-pro') return false
  return launchMatches(launch)
}

// Whether the current values already look like the Ultra recipe (ignoring
// Frame Generation and, optionally, the launch recipe).
function ultraLikeSettings(ultra: GraphicsPreset): boolean {
  const settled = Object.entries(ultra.settings).filter(([key, value]) => {
    const current = settingValue(key)
    return current === value || (current === 'default' && ULTRA_DEFAULT_EQUIVALENTS[key] === value)
  }).length
  return settled >= Math.ceil(Object.keys(ultra.settings).length * 0.8)
}

// The Ultra base of a customized session: an edited Ultra profile no longer
// matches exactly, but its launch recipe (apart from unrelated Sun) and most
// of its 85 settings still do. Used only when switching away from Ultra.
function ultraBasePreset(settingsOnly = false): GraphicsPreset | undefined {
  const ultra: GraphicsPreset | undefined = graphicsPresets().find(item => item.id === ULTRA_ID)
  if (!ultra || state.hardwarePending || activeConsoleProfile() === 'ps5-pro') return undefined
  return (settingsOnly || launchMatches(ultra.launch, ['sunRr'])) && ultraLikeSettings(ultra) ? ultra : undefined
}

export function needsMoreVram(id: string): boolean {
  const bytes = state.hardware?.vramBytes
  return id === 'ps5-pro' && bytes != null && bytes > 0 && bytes < 11.5 * 2 ** 30
}

export function applyPreset({ launch, settings }: GraphicsPreset, label?: string): void {
  if (Object.keys(launch).length) {
    Object.assign(state.config.launch, launch)
    void saveConfig(Object.keys(settings).length ? undefined : label).catch(() => undefined) // saveConfig reports the error.
  }
  void applyPresetSettings(settings, label)
}

export function applyPresetSettings(settings: Values, label?: string): Promise<void> {
  if (!Object.keys(settings).length) return Promise.resolve()
  for (const [key, value] of Object.entries(settings)) {
    state.pendingSettingWrites[key] = value
    if (value === 'default') delete state.values[key]
    else state.values[key] = value
  }
  return flushSettingWrites(label)
}

// baseline is false when Ultra was re-applied over an Ultra-derived state, so
// its Undo snapshot is the Ultra recipe rather than a genuine pre-Ultra setup.
let historyEntry: { profile: string; dataDir: string; id?: string; undo?: GraphicsPreset; kind?: 'preset' | 'console'; baseline?: boolean } | undefined

export function clearPresetHistory(): void {
  historyEntry = undefined
}

export function presetHistory(currentId?: string) {
  if (currentId && state.settingsLoaded) {
    const { activeProfile: profile, paths: { dataDir } } = state.config
    if (historyEntry?.profile !== profile || historyEntry?.dataDir !== dataDir) {
      historyEntry = { profile, dataDir, id: currentId }
    } else historyEntry.id = currentId
  }
  if (historyEntry?.profile === state.config.activeProfile && historyEntry?.dataDir === state.config.paths.dataDir) {
    return historyEntry
  }
}

// Capture only keys owned by that action, including missing INI overrides.
export function presetUndo(edit: GraphicsPreset): GraphicsPreset {
  const launch = state.config.launch
  return {
    launch: Object.fromEntries(Object.keys(edit.launch).map(key => [key, launch[key as keyof LaunchOptions]])),
    settings: Object.fromEntries(Object.keys(edit.settings).map(key => [key, settingValue(key, 'saved')])),
  }
}

export function applyWithUndo(edit: GraphicsPreset, label: string, tier?: string, kind: 'preset' | 'console' = 'preset'): void {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  const undo = presetUndo(edit)
  const id = tier ?? presetHistory()?.id ?? graphicsPresets().find(matchesPreset)?.id
  if (state.config.activeProfile === 'Default') forkDefaultProfile()
  historyEntry = { profile: state.config.activeProfile, dataDir: state.config.paths.dataDir, id, undo, kind }
  applyPreset(edit, label)
  views.refreshSettingsViewPreservingFocus()
}

function savedSettingValue(key: string): string {
  return state.pendingSettingWrites[key] ?? state.values[key] ?? 'default'
}

// Switching away from Ultra removes/restores only Ultra-owned overrides that
// are still at their Ultra values. Manual edits and unrelated keys stay.
// The previous values come from the Ultra action's Undo while it is still in
// memory; after a restart the INI override is removed instead.
export function presetSwitchEdit(
  target: GraphicsPreset,
  previous: GraphicsPreset | undefined = graphicsPresets().find(matchesPreset),
  restoreHistory = true,
): GraphicsPreset {
  const edit: GraphicsPreset = { launch: { ...target.launch }, settings: { ...target.settings } }
  if (previous?.id !== ULTRA_ID || target.id === ULTRA_ID) return edit
  const pins = presetOverrides()
  const restore = restoreHistory && historyEntry?.kind === 'preset' && historyEntry.id === ULTRA_ID &&
    historyEntry.baseline !== false &&
    historyEntry.profile === state.config.activeProfile && historyEntry.dataDir === state.config.paths.dataDir
    ? historyEntry.undo : undefined
  const keepPro = activeConsoleProfile() === 'ps5-pro'
  for (const [key, value] of Object.entries(previous.settings)) {
    if (Object.hasOwn(target.settings, key) || (pins as readonly string[]).includes(key)) continue
    const current = savedSettingValue(key)
    if (current !== value) continue // absent/default or manually edited: leave it alone
    // A curated PS5 Pro value that coincides with Ultra belongs to the console profile.
    if (keepPro && proDetail[key] === current) continue
    const prior = restore?.settings && Object.hasOwn(restore.settings, key) ? restore.settings[key] : 'default'
    if (prior !== current) edit.settings[key] = prior
  }
  for (const [key, value] of Object.entries(previous.launch)) {
    if (Object.hasOwn(target.launch, key)) continue
    const k = key as keyof LaunchOptions
    const current = state.config.launch[k]
    const atValue = current === value || (k === 'dlssPreset' && value === 'K' && current === 'default')
    if (!atValue) continue
    // PS5 Pro is stored as Series X, so its console value is not an Ultra leftover.
    if (keepPro && k === 'console') continue
    const prior = restore?.launch && Object.hasOwn(restore.launch, key) && restore.launch[k] !== undefined
      ? restore.launch[k] : state.boot?.defaultLaunch?.[k]
    if (prior !== undefined && prior !== current) (edit.launch as Record<string, unknown>)[k] = prior
  }
  return edit
}

// The saved values the console row's Pro replaced, given back once when the row leaves Pro.
// Only keys still at their Pro value use them.
let beforePro: { profile: string; dataDir: string; settings: Values } | undefined

export function applyConsoleProfile(id: string): void {
  if (!['series-s', 'series-x', 'ps5-pro'].includes(id)) return
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  const edit = consoleProfileEdit(id)
  const entering = id === 'ps5-pro' && activeConsoleProfile() !== 'ps5-pro'
  const replaced = entering ? presetUndo(edit).settings : undefined
  const { activeProfile, paths: { dataDir } } = state.config
  if (id !== 'ps5-pro' && beforePro && beforePro.profile === activeProfile && beforePro.dataDir === dataDir) {
    // Only keys still at their Pro value are in the edit; edits made under Pro stay.
    for (const key of Object.keys(edit.settings)) {
      const value = beforePro.settings[key]
      if (value && value !== 'default') edit.settings[key] = value
    }
    // Once: no control returns to Pro after the row leaves it, so later values would be stale.
    beforePro = undefined
  }
  applyWithUndo(edit, t('Console profile'), undefined, 'console')
  // After the edit, which may have forked the Default profile.
  if (replaced) beforePro = { profile: state.config.activeProfile, dataDir: state.config.paths.dataDir, settings: replaced }
}

export function applyGraphicsPreset(id: string): void {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  const presets = graphicsPresets()
  const target = presets.find(item => item.id === id)
  if (!target) return
  const matched: GraphicsPreset | undefined = presets.find(matchesPreset)
  // Re-clicking the already active preset without any divergence is a no-op;
  // keep the existing one-step Undo instead of replacing it with its own values.
  if (matched?.id === id &&
    Object.entries(target.launch).every(([key, value]) => state.config.launch[key as keyof LaunchOptions] === value) &&
    Object.entries(target.settings).every(([key, value]) => savedSettingValue(key) === value)) {
    beforePro = undefined
    return
  }
  const history = historyEntry?.profile === state.config.activeProfile && historyEntry?.dataDir === state.config.paths.dataDir
    ? historyEntry : undefined
  const ultra = presets.find(item => item.id === ULTRA_ID)
  const ultraHistory = history?.id === ULTRA_ID && (history?.kind === 'preset' || history?.kind === 'console')
  let previous: GraphicsPreset | undefined = matched
  if (!previous && target.id !== ULTRA_ID) {
    previous = ultraBasePreset(true) ?? (ultraHistory ? ultra : undefined)
  }
  // Re-applying Ultra from an Ultra-derived state does not capture a genuine
  // pre-Ultra baseline; leaving Ultra later must still clear its overrides.
  const repeatUltra = target.id === ULTRA_ID &&
    (matched?.id === ULTRA_ID || !!ultraHistory || (!!ultra && ultraLikeSettings(ultra) && activeConsoleProfile() !== 'ps5-pro'))
  beforePro = undefined
  applyWithUndo(presetSwitchEdit(target, previous), t(target.label), id, 'preset')
  if (repeatUltra && historyEntry) historyEntry.baseline = false
}

export function undoGraphicsPreset(): void {
  const entry = presetHistory()
  if (!entry?.undo || state.editingProfile) return
  for (const key of presetOverrides()) delete entry.undo.settings[key]
  applyPreset(entry.undo, t('Undo'))
  entry.undo = undefined
  views.refreshSettingsViewPreservingFocus()
}

export function experimentalOverrides(): string[] {
  // A Pro profile can have extra overrides. Keep its curated detail intact.
  const pro = activeConsoleProfile() === 'ps5-pro'
  return [...state.definitions.values()]
    .filter(({ advanced, key }) => advanced && settingValue(key) !== 'default' && !(pro && settingValue(key) === proDetail[key]))
    .map(def => def.key)
}

export function resetExperimental(): void {
  const settings = Object.fromEntries(experimentalOverrides().map(key => [key, 'default']))
  applyPreset({ launch: {}, settings }, t('Reset'))
  views.refreshSettingsViewPreservingFocus()
}
