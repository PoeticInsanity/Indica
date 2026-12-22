import { backendText } from './backend-text'
import { icons } from './controls'
import { closeDropdown } from './dropdown'
import { setNotice } from './feedback'
import { getLanguage, t } from './i18n'
import { flushPendingWrites } from './pages/settings'
import {
  confirmationFor, formatReleaseDate, isInstalledRelease, normalizeCatalog, normalizeReleaseChannel, normalizeVersion,
  releaseChannelKey, shortBuildId, type ReleaseCatalog, type ReleaseEntry,
} from './releases'
import { el, formatBytes, isBusyProcess, tx } from './render'
import { state } from './state'
import { type UpdateInfo } from './types'
import { esc } from './ui'
import { views } from './views'
import { invoke } from '@tauri-apps/api/core'
import './releases.css'

const laterKey = 'vodka.updateLater'

function dismissUpdate(): void {
  const version = state.updateInfo?.latestVersion
  if (!version) return
  state.dismissedVersion = version
  try { localStorage.setItem(laterKey, version) } catch { /* session only */ }
  drawUpdateUi()
  el('rail-update-btn')?.focus({ preventScroll: true })
}

function updateBusy(): boolean {
  return state.editingProfile || isBusyProcess() || state.runtimeBusy || state.modsBusy || !!state.setupBusy || state.updateInstalling
}

function releaseSummary(info: UpdateInfo): string {
  const lines = info.notes.split(/\r?\n/).map(line => line.trim())
  const first = lines.find(line => line && !line.startsWith('#') && !line.startsWith('<!--'))
  return (first ?? info.releaseName).replace(/^[-*+]\s+/, '').replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').replace(/[*\x60]/g, '')
}

function updateMenu(): string {
  return `<button type="button" class="rail-update-btn" id="rail-update-btn" popovertarget="update-menu"
      aria-label="About Indica"></button>
    <div class="action-menu" popover id="update-menu" role="group" aria-label="About Indica">
      <p><strong>INDICA</strong> · Purple Haze edition</p>
      <p>A little poetry. A little insanity. A little Purple Haze.</p>
      <p>Poetic Insanity's launcher · v${esc(state.boot.appVersion)} · private build</p>
      <p>Private build for Poetic Insanity and authorized friends only. Not for distribution.</p>
      <p>Built on patched VODKA v0.9.0-rc.4. Indica updates are signed and verified.</p>
      ${state.boot.platform?.updateMode === 'manual' ? '' : `
      <button type="button" data-action="review-update" id="menu-update" hidden></button>
      <button type="button" data-action="check-update" id="menu-check">${icons.refresh}${tx('Check for updates')}</button>
      <button type="button" data-action="show-releases" id="menu-versions">${icons.clock}${tx('All releases')}</button>
      <p role="status" id="update-result" hidden></p>`}
    </div>`
}

export function positionUpdateMenu(): void {
  const menu = el('update-menu')
  const trigger = el('rail-update-btn')
  if (!menu?.matches(':popover-open') || !trigger) return
  const anchor = trigger.getBoundingClientRect()
  const { width, height } = menu.getBoundingClientRect()
  const margin = 12
  const gap = 6
  const left = document.documentElement.dir === 'rtl' ? anchor.right - width : anchor.left
  const above = anchor.top - height - gap
  const below = anchor.bottom + gap
  const top = above >= margin || anchor.top > window.innerHeight - anchor.bottom ? above : below
  menu.style.left = Math.max(margin, Math.min(left, window.innerWidth - width - margin)) + 'px'
  menu.style.top = Math.max(margin, Math.min(top, window.innerHeight - height - margin)) + 'px'
}

function drawUpdateUi(): void {
  const close = document.querySelector<HTMLButtonElement>('[data-action="win-close"]')
  if (close) close.disabled = updateLocksClose()
  const info = state.updateInfo
  const available = state.boot.platform?.updateMode !== 'manual' && info?.updateAvailable ? info : null
  const version = state.boot.appVersion
  const rail = el<HTMLButtonElement>('rail-update-btn')
  if (rail) {
    rail.disabled = state.updateInstalling
    rail.classList.toggle('has-update', !!available && !state.updateInstalling)
    const label = state.updateInstalling ? t('Updating…') : state.updateChecking ? t('Checking…')
      : available ? t('Update v{0}', available.latestVersion) : 'Purple Haze'
    rail.innerHTML = `<bdi dir="ltr" class="rail-update-ver">v${esc(version)}</bdi><span class="rail-update-label">${esc(label)}</span>`
    rail.title = available ? `Indica v${version} · Update v${available.latestVersion} · Poetic Insanity` : `Indica v${version} · Purple Haze · Poetic Insanity`
    rail.setAttribute('aria-label', rail.title)
  }
  const review = el<HTMLButtonElement>('menu-update')
  if (review) {
    review.hidden = !available
    review.disabled = updateBusy() || state.updateChecking
    if (available) review.innerHTML = icons.download + tx('Update v{0}', available.latestVersion)
  }
  const check = el<HTMLButtonElement>('menu-check')
  if (check) check.setAttribute('aria-disabled', String(state.updateChecking || state.updateInstalling))
  const versions = el<HTMLButtonElement>('menu-versions')
  if (versions) versions.disabled = updateBusy()
  const progress = el('update-progress')
  if (progress) {
    progress.hidden = !state.updateInstalling
    if (state.updateInstalling) drawInstallProgress(progress)
  }
  const banner = el('update-banner')
  if (!banner) return
  banner.hidden = !available || !state.ready || !!state.process?.active || state.updateInstalling ||
    available.latestVersion === state.dismissedVersion
  if (!available || banner.hidden) return
  if (banner.dataset.version !== available.latestVersion) {
    banner.dataset.version = available.latestVersion
    banner.innerHTML = `
      <div class="update-banner-head">
        ${icons.download}
        <div class="update-banner-copy">
          <strong>${tx('Indica {0} is available', available.latestVersion)}</strong>
          <small>${esc(releaseSummary(available))}</small>
        </div>
        <div class="update-banner-actions">
          <button type="button" class="btn sm ghost" data-action="dismiss-update">${tx('Later')}</button>
          <button type="button" class="btn sm primary" data-action="review-update">${tx('Update')}</button>
        </div>
      </div>`
  }
  banner.querySelector<HTMLButtonElement>('[data-action="review-update"]')!.disabled = updateBusy() || state.updateChecking
}

function drawInstallProgress(banner: HTMLElement): void {
  const p = state.updateProgress
  const msg = p?.message ? backendText(p.message) : t('Preparing update…')
  const hasTotal = p?.total != null && p.total > 0
  const pct = hasTotal ? Math.min(100, Math.round((p!.bytes / p!.total!) * 100)) : null
  const detail =
    p?.stage === 'downloading' && hasTotal
      ? `${t('{0} / {1}', formatBytes(p.bytes), formatBytes(p.total!))} (${pct}%)`
      : p?.stage === 'downloading' && p.bytes > 0
        ? formatBytes(p.bytes)
        : ''
  banner.innerHTML = `
    <div class="update-banner-head">
      <div class="update-banner-copy">
        <strong>${esc(msg)}</strong>
        ${detail ? `<small>${esc(detail)}</small>` : ''}
      </div>
    </div>
    <div class="update-banner-track${pct == null ? ' indeterminate' : ''}">
      <div class="update-banner-fill" style="width:${pct ?? 35}%"></div>
    </div>`
}

function showCheckResult(text: string, error = false, pending = false): void {
  const result = el('update-result')
  if (!result) return
  result.hidden = false
  result.classList.toggle('error', error)
  result.textContent = text
  if (!pending && !el('update-menu')?.matches(':popover-open')) setNotice(text, error)
}

async function checkForUpdates(manual: boolean): Promise<void> {
  if (state.boot?.platform?.updateMode === 'manual') return
  if (state.updateChecking || state.updateInstalling || (!manual && state.updateInfo)) return
  state.updateChecking = true
  if (manual) showCheckResult(t('Checking…'), false, true)
  drawUpdateUi()
  try {
    const info = await invoke<UpdateInfo>('check_update')
    state.updateInfo = info
    if (!state.dismissedVersion) {
      try { state.dismissedVersion = localStorage.getItem(laterKey) ?? '' } catch { /* session only */ }
    }
    if (manual) showCheckResult(info.updateAvailable
      ? t('Indica {0} is available', info.latestVersion)
      : t("You're up to date"))
  } catch (error) {
    if (manual) showCheckResult(backendText(String(error)), true)
  } finally {
    state.updateChecking = false
    drawUpdateUi()
  }
}

function guardRepeat(event: KeyboardEvent): void {
  if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault()
}

function showUpdate(): void {
  if (state.boot?.platform?.updateMode === 'manual') return
  const info = state.updateInfo
  if (!info?.updateAvailable || state.updateChecking || updateBusy() || document.querySelector('dialog.version-picker')) return
  const dialog = document.createElement('dialog')
  dialog.className = 'version-picker'
  dialog.setAttribute('aria-labelledby', 'version-title')
  const size = info.assetSize ? ` · ${formatBytes(info.assetSize)}` : ''
  dialog.innerHTML = `
    <h2 id="version-title">${tx('Indica {0} is available', info.latestVersion)}${esc(size)}</h2>
    <p>${tx('Installed v{0}', info.currentVersion)}</p>
    <p>${tx('Indica will verify the download against the SHA-256 checksum from {0}.', info.source ?? 'GitHub')}</p>
    <div class="release-notes" tabindex="0" dir="auto">${esc(info.notes.trim() || info.releaseName)}</div>
    <p>${tx('Your settings, saves and shader cache are kept.')}</p>
    <div class="version-actions">
      <button class="btn" type="button" autofocus>${tx('Cancel')}</button>
      <button class="btn primary" type="button">${tx('Update & Restart')}</button>
    </div>`
  const [cancel, next] = dialog.querySelectorAll('button')
  dialog.onkeydown = guardRepeat
  dialog.onclose = () => dialog.remove()
  cancel.onclick = () => dialog.close()
  next.onclick = event => {
    if (!dialog.open || event.detail > 1 || info.latestVersion !== state.updateInfo?.latestVersion) return
    dialog.close()
    void installUpdate('v' + info.latestVersion)
  }
  document.querySelector('#app')!.append(dialog)
  dialog.showModal()
}

// Lock the editable regions, keeping the progress banner and window buttons
// available. A picker opened before the lock may return even after a failed
// update. Its result belongs to the previous revision and must be discarded.
function setUpdateEditingLocked(locked: boolean): void {
  state.updateInstalling = locked
  if (locked) {
    state.updateRevision++
    state.cacheEdit = undefined
    const cache = el<HTMLInputElement>('path-cacheDir')
    if (cache) cache.value = cache.title = state.config.paths.cacheDir
    state.capturingBind = null
  }
  for (const region of document.querySelectorAll<HTMLElement>('.rail, .page-head, #pane, .actionbar, #palette-drawer')) {
    region.inert = locked
  }
}

function updateLocksClose(): boolean {
  return state.updateInstalling && (state.updateProgress?.stage === 'installing' || state.updateProgress?.stage === 'restarting')
}

function channelText(channel: 'stable' | 'rc' | 'experimental'): string {
  return tx(releaseChannelKey(channel))
}

function releaseRowHtml(release: ReleaseEntry, installed: boolean): string {
  const date = formatReleaseDate(release.published, getLanguage())
  return `<li><button type="button" class="release-row" data-release-action="select" data-release-version="${esc(release.version)}"${installed ? ' disabled aria-current="true"' : ''}>
    <span class="release-main"><bdi dir="ltr" class="release-version">v${esc(release.version)}</bdi>${installed ? `<span class="release-installed">${tx('Installed')}</span>` : ''}</span>
    <span class="release-meta"><span class="release-badge release-${esc(release.channel)}">${channelText(release.channel)}</span><span dir="ltr">${tx('Build {0}', shortBuildId(release.buildId))}</span><span>${esc(date)}</span><bdi dir="ltr">${esc(formatBytes(release.size))}</bdi></span>
  </button></li>`
}

// Fetch the signed catalog only on request. Keep the selected version local
// to this dialog, separate from the default-channel Notify banner. Opening
// this chooser never downloads or installs anything.
async function showReleases(): Promise<void> {
  if (state.boot?.platform?.updateMode === 'manual') return
  if (updateBusy() || document.querySelector('dialog.version-picker')) return
  const dialog = document.createElement('dialog')
  dialog.className = 'version-picker release-chooser'
  dialog.setAttribute('aria-labelledby', 'release-title')
  dialog.innerHTML = `
    <h2 id="release-title">${tx('All releases')}</h2>
    <p class="release-summary" id="release-summary" role="status">${tx('Loading versions…')}</p>
    <div class="release-content" id="release-content"></div>
    <p class="release-status" id="release-status" role="status" hidden></p>
    <div class="version-actions release-dialog-actions">
      <button class="btn" type="button" data-release-action="cancel" autofocus>${tx('Cancel')}</button>
    </div>`
  const summary = dialog.querySelector<HTMLElement>('#release-summary')!
  const content = dialog.querySelector<HTMLElement>('#release-content')!
  const status = dialog.querySelector<HTMLElement>('#release-status')!
  let catalog: ReleaseCatalog | undefined
  let selectedVersion: string | undefined
  let loadToken = 0
  let loading = false
  const installed = () => normalizeVersion(catalog?.currentVersion || state.boot.appVersion)
  const setStatus = (text: string, error = false): void => {
    status.hidden = !text
    status.textContent = text
    status.classList.toggle('error', error)
  }
  const updateSummary = (): void => {
    const current = installed()
    if (!current) {
      summary.textContent = ''
      return
    }
    const defaultChannel = catalog?.defaultChannel ||
      normalizeReleaseChannel((state.boot.platform as { updateChannel?: string } | undefined)?.updateChannel)
    summary.textContent = tx('Installed v{0}', current) +
      (defaultChannel ? ' · ' + tx('Default channel: {0}', channelText(defaultChannel)) : '')
  }
  const renderError = (): void => {
    dialog.removeAttribute('aria-describedby')
    updateSummary()
    content.innerHTML = `<p class="release-error" role="alert">${tx('Could not load releases. Check your connection and try again.')}</p>
      <div class="version-actions"><button class="btn" type="button" data-release-action="retry">${tx('Retry')}</button></div>`
  }
  const renderList = (): void => {
    if (!catalog) return
    dialog.removeAttribute('aria-describedby')
    updateSummary()
    const current = installed()
    content.innerHTML = catalog.releases.length
      ? `<p class="release-hint">${tx('Choose a version')}</p>
        <ul class="release-list" role="list">${catalog.releases.map(release => releaseRowHtml(release, isInstalledRelease(release, current))).join('')}</ul>`
      : `<p class="release-empty" role="status">${tx('No releases available.')}</p>`
    const first = content.querySelector<HTMLButtonElement>('button.release-row:not(:disabled)')
    if (first && dialog.open) first.focus()
  }
  const renderConfirm = (release: ReleaseEntry): void => {
    if (!catalog) return
    dialog.setAttribute('aria-describedby', 'release-confirm-title')
    const confirmation = confirmationFor(release, catalog, installed())
    const warnings: string[] = []
    if (confirmation.crossChannel) {
      warnings.push(tx('This changes your update channel from {0} to {1}.',
        channelText(confirmation.currentChannel), channelText(confirmation.targetChannel)))
    }
    if (confirmation.prerelease) warnings.push(tx('This is a prerelease. It may be less stable than a stable release.'))
    if (confirmation.downgrade) {
      warnings.push(tx('This is a downgrade from v{0} to v{1}. Your settings may not be compatible.',
        confirmation.fromVersion, confirmation.toVersion))
    }
    if (confirmation.pickerLoss) {
      warnings.push(tx("v0.1.2's launcher has no release chooser. To return to a newer release, install it manually or wait for a later stable build."))
    }
    content.innerHTML = `<h3 id="release-confirm-title" tabindex="-1">${tx('Switch from v{0} to v{1}?',
        confirmation.fromVersion, confirmation.toVersion)}</h3>
      <p>${tx('Channel: {0}', channelText(confirmation.targetChannel))}</p>
      ${warnings.length ? `<div class="release-warnings" role="note">${warnings.map(warning => `<p>${warning}</p>`).join('')}</div>` : ''}
      <p>${tx('This replaces Indica and its launcher. Your game and saves stay in place. Older versions may ignore newer settings.')}</p>
      <div class="version-actions">
        <button class="btn" type="button" data-release-action="back">${tx('Back')}</button>
        <button class="btn primary" type="button" data-release-action="install"${updateBusy() ? ' disabled' : ''}>${tx('Install and restart')}</button>
      </div>`
    content.querySelector<HTMLButtonElement>('[data-release-action="back"]')?.focus()
  }
  const loadCatalog = async (): Promise<void> => {
    const token = ++loadToken
    loading = true
    selectedVersion = undefined
    dialog.removeAttribute('aria-describedby')
    setStatus('')
    content.innerHTML = `<p role="status">${tx('Loading versions…')}</p>`
    updateSummary()
    try {
      const raw = await invoke<unknown>('release_catalog')
      if (!dialog.open || token !== loadToken) return
      catalog = normalizeCatalog(raw)
      loading = false
      renderList()
    } catch {
      if (!dialog.open || token !== loadToken) return
      loading = false
      catalog = undefined
      renderError()
    }
  }
  dialog.onclick = event => {
    const target = (event.target as Element | null)?.closest<HTMLElement>('[data-release-action]')
    if (!target || !dialog.open) return
    const action = target.dataset.releaseAction
    if (action === 'cancel') {
      dialog.close()
    } else if (action === 'retry') {
      void loadCatalog()
    } else if (action === 'back') {
      selectedVersion = undefined
      setStatus('')
      renderList()
    } else if (action === 'select') {
      if (!catalog || loading) return
      if (updateBusy()) {
        setStatus(t('Wait for the current task to finish before updating.'), true)
        return
      }
      const version = target.dataset.releaseVersion
      const release = catalog.releases.find(item => item.version === version)
      if (!release || isInstalledRelease(release, installed())) return
      selectedVersion = release.version
      setStatus('')
      renderConfirm(release)
    } else if (action === 'install') {
      if (!catalog || loading || !dialog.open) return
      if (event.detail > 1) return // A double-click on Install must not approve twice.
      if (updateBusy() || state.updateInstalling) {
        setStatus(t('Wait for the current task to finish before updating.'), true)
        return
      }
      // Resolve the exact verified entry again; never accept an arbitrary version string.
      const release = catalog.releases.find(item => item.version === selectedVersion)
      if (!release || isInstalledRelease(release, installed())) return
      selectedVersion = undefined
      dialog.close()
      void installUpdate(release.version, true)
    }
  }
  dialog.onkeydown = event => {
    guardRepeat(event)
    if (event.key === 'Escape' && !event.repeat) {
      event.preventDefault()
      dialog.close()
      return
    }
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return
    const buttons = [...dialog.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')]
    if (!buttons.length) return
    event.preventDefault()
    const current = buttons.indexOf(document.activeElement as HTMLButtonElement)
    let next: number
    if (event.key === 'Home') next = 0
    else if (event.key === 'End') next = buttons.length - 1
    else if (current < 0) next = event.key === 'ArrowUp' ? buttons.length - 1 : 0
    else next = (current + (event.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length
    buttons[next].focus()
  }
  dialog.onclose = () => {
    loadToken++
    closeDropdown(dialog)
    dialog.remove()
  }
  document.querySelector('#app')!.append(dialog)
  dialog.showModal()
  await loadCatalog()
}

async function installUpdate(version?: string, catalogRelease = false): Promise<void> {
  if (state.boot?.platform?.updateMode === 'manual') return
  if (state.updateInstalling) return
  if (state.editingProfile || state.modsBusy || state.setupBusy) {
    setNotice(t('Wait for the current task to finish before updating.'), true)
    return
  }
  if (isBusyProcess()) {
    setNotice(t('Stop Indica before installing an update.'), true)
    return
  }
  if (state.runtimeBusy) {
    setNotice(t('Wait for runtime installation to finish before updating.'), true)
    return
  }
  if (catalogRelease && !version) return
  setUpdateEditingLocked(true)
  state.updateProgress = { stage: 'checking', message: 'Starting update…', bytes: 0, total: null }
  views.updateChrome()
  try {
    if (state.runtimeAuto?.active) await state.runtimeAuto.stop()
    await flushPendingWrites()
    if (catalogRelease) {
      // The backend re-verifies the signed catalog and resolves this exact entry itself.
      await invoke<UpdateInfo>('install_release', { larpExe: state.config.paths.larpExe, version })
    } else {
      await invoke<UpdateInfo>('install_update', { larpExe: state.config.paths.larpExe, version: version ?? null })
    }
  } catch (error) {
    setUpdateEditingLocked(false)
    state.updateProgress = undefined
    setNotice(error, true)
    views.updateChrome()
    state.runtimeAuto?.settled()
  }
}

export { checkForUpdates, dismissUpdate, drawUpdateUi, guardRepeat, showReleases, showUpdate, updateLocksClose, updateMenu }
