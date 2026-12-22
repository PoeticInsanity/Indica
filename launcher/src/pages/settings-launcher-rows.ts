import {
  createDesktopShortcut,
  createSteamShortcut,
  removeDesktopShortcut,
  removeSteamShortcut,
  steamShortcutStatus,
  type ArtworkStatus,
  type CreateShortcutResult,
  type CreateSteamShortcutResult,
  type RemoveShortcutResult,
  type SteamShortcutStatus,
} from '../api/launcherShell'
import { confirmAction } from '../confirm'
import { flashSaved, setNotice } from '../feedback'
import { t } from '../i18n'
import { saveConfig } from '../persistence'
import { el, tx } from '../render'
import { state } from '../state'
import { esc, renderSwitch } from '../ui'
import { views } from '../views'

let savingWindowState: boolean | undefined
let savingSteamClose: boolean | undefined
let editingShortcut = false
let pendingSteamShortcut: 'create' | 'remove' | undefined
let shortcutError: typeof state.notice

function steamProgressLabel(action?: 'create' | 'remove'): string {
  if (action === 'create') return t('Adding to Steam…')
  if (action === 'remove') return t('Removing from Steam…')
  return ''
}

export function renderLauncherRows(): string {
  const checked = savingWindowState ?? state.config.rememberWindowState ?? true
  const steamClose = savingSteamClose ?? state.config.steamCloseRunning ?? false
  const disabled = editingShortcut ? ' disabled' : ''
  const steamPending = editingShortcut ? steamProgressLabel(pendingSteamShortcut) : ''
  const steam = state.boot?.platform?.steamShortcut === false ? '' : `<div class="setting-row" id="steam-shortcut-row" data-row-key="steamShortcut" aria-busy="${steamPending ? 'true' : 'false'}">
      <div class="setting-info">
        <span class="setting-label" id="steam-shortcut-label">${tx('Steam shortcut')}</span>
        <p class="setting-desc">${tx('Adds "Grand Theft Auto VI" to Steam with the same name and art, launching straight into the game.')}</p>
        <label class="shortcut-steam-toggle" for="launcher-steamCloseRunning">
          ${renderSwitch('launcher', 'steamCloseRunning', 'Close Steam automatically', steamClose, editingShortcut || savingSteamClose !== undefined)}
          <span>${tx('Close Steam automatically')}</span>
        </label>
        <p class="setting-desc">${tx('If Steam is running, Indica closes it to write the change and reopens it afterwards.')}</p>
        <p class="setting-desc shortcut-progress" id="steam-shortcut-progress" role="status"${steamPending ? '' : ' hidden'}>${esc(steamPending)}</p>
      </div>
      <div class="setting-control-cell shortcut-actions" role="group" aria-labelledby="steam-shortcut-label">
        <button type="button" class="btn sm" id="steam-shortcut-create" data-shortcut="steam-create"${disabled}${savingSteamClose !== undefined ? ' disabled' : ''}>${tx('Add to Steam')}</button>
        <button type="button" class="btn sm ghost" id="steam-shortcut-remove" data-shortcut="steam-remove"${disabled}${savingSteamClose !== undefined ? ' disabled' : ''}>${tx('Remove from Steam')}</button>
      </div>
    </div>`
  return `
    <div class="setting-row" data-row-key="rememberWindowState">
      <div class="setting-info">
        <label class="setting-label" for="launcher-rememberWindowState">${tx('Remember window size and maximized state')}</label>
      </div>
      <div class="setting-control-cell">
        ${renderSwitch('launcher', 'rememberWindowState', 'Remember window size and maximized state', checked, savingWindowState !== undefined)}
      </div>
    </div>
    ${state.boot?.platform?.shortcut === false ? '' : `<div class="setting-row" data-row-key="desktopShortcut">
      <div class="setting-info">
        <span class="setting-label" id="shortcut-label">${tx('Desktop shortcut')}</span>
        <p class="setting-desc">${tx('Creates a shortcut that launches straight into the game.')}</p>
      </div>
      <div class="setting-control-cell shortcut-actions" role="group" aria-labelledby="shortcut-label">
        <button type="button" class="btn sm" id="shortcut-create" data-shortcut="create"${disabled}>${tx('Create shortcut')}</button>
        <button type="button" class="btn sm ghost" id="shortcut-remove" data-shortcut="remove"${disabled}>${tx('Remove shortcut')}</button>
      </div>
    </div>`}
    ${steam}`
}

export async function setWindowPreference(input: HTMLInputElement, value = input.checked): Promise<void> {
  if (state.updateInstalling || savingWindowState !== undefined) return
  savingWindowState = value
  input.disabled = true
  try {
    await saveConfig(undefined, { key: 'rememberWindowState', value }, async () => {
      // The row may have been rebuilt by search or a background refresh.
      const current = el<HTMLInputElement>('launcher-rememberWindowState') ?? input
      await setWindowPreference(current, value)
      views.refreshSettingsViewPreservingFocus()
    })
    flashSaved(t('Saved'))
  } catch {
    // The shared queue reports the error and leaves the committed value intact.
  } finally {
    savingWindowState = undefined
    const current = el<HTMLInputElement>('launcher-rememberWindowState')
    if (current) {
      current.checked = state.config.rememberWindowState ?? true
      current.disabled = false
      if (document.activeElement === document.body) current.focus({ preventScroll: true })
    }
  }
}

export async function setSteamClosePreference(input: HTMLInputElement, value = input.checked): Promise<void> {
  if (state.updateInstalling || editingShortcut || savingSteamClose !== undefined) return
  savingSteamClose = value
  input.disabled = true
  try {
    await saveConfig(undefined, { key: 'steamCloseRunning', value }, async () => {
      const current = el<HTMLInputElement>('launcher-steamCloseRunning') ?? input
      await setSteamClosePreference(current, value)
      views.refreshSettingsViewPreservingFocus()
    })
    flashSaved(t('Saved'))
  } catch {
    // The shared queue reports the error and leaves the committed value intact.
  } finally {
    savingSteamClose = undefined
    const current = el<HTMLInputElement>('launcher-steamCloseRunning')
    if (current) {
      current.checked = state.config.steamCloseRunning ?? false
      current.disabled = false
      if (document.activeElement === document.body) current.focus({ preventScroll: true })
    }
  }
}

function artworkMessage(status: ArtworkStatus): string {
  switch (status) {
    case 'installed': return t('Artwork installed.')
    case 'kept': return t('Existing artwork kept.')
    case 'skipped': return t('Artwork skipped (offline or timed out).')
  }
}

function shortcutMessage(
  result: CreateShortcutResult | RemoveShortcutResult | CreateSteamShortcutResult,
  steam: boolean,
): string {
  if (typeof result === 'object') {
    const outcome = result.outcome === 'created'
      ? t('Steam shortcut added')
      : t('Steam shortcut updated')
    return `${outcome} · ${artworkMessage(result.artwork)}`
  }
  if (steam) {
    switch (result) {
      case 'removed': return t('Steam shortcut removed')
      case 'absent': return t('No Steam shortcut found')
    }
  }
  switch (result) {
    case 'created': return t('Shortcut "Indica" created on the desktop')
    case 'updated': return t('Shortcut "Indica" updated on the desktop')
    case 'removed': return t('Desktop shortcut removed')
    case 'absent': return t('No quick-play shortcut found')
  }
}

function steamRunningNote(status: SteamShortcutStatus): string {
  if (!status.steamRunning) return ''
  const note = state.config.steamCloseRunning
    ? t('Steam is running. Indica will close it and reopen it automatically.')
    : t('Steam is running. Close Steam and try again, or turn on "Close Steam automatically".')
  return `<p>${esc(note)}</p>`
}

function steamConfirmation(status: SteamShortcutStatus, create: boolean): { heading: string; body: string; action: string } {
  const running = steamRunningNote(status)
  if (!create) {
    return {
      heading: t('Remove Steam shortcut?'),
      body: `<p>${esc(t('Removes "Grand Theft Auto VI" from your Steam library. Grid art files stay in place.'))}</p>${running}`,
      action: t('Remove shortcut'),
    }
  }
  const lead = status.entryFound
    ? t('Steam library entry "Grand Theft Auto VI" will launch:')
    : t('Adds "Grand Theft Auto VI" to your Steam library. It will launch:')
  const previous = status.entryFound && status.entryExe
    ? `<p>${esc(t('Existing shortcut: {0}', status.entryExe))}</p>`
    : ''
  return {
    heading: status.entryFound ? t('Update Steam shortcut?') : t('Add Steam shortcut?'),
    body: `<p>${esc(lead)}</p>`
      + `<p><code>${esc(`"${status.targetExe}" --play`)}</code></p>`
      + previous
      + `<p>${esc(t('Steam accounts: {0}', status.accounts))}</p>`
      + `<p>${esc(t('Existing Grand Theft Auto VI icon and grid art are kept, including custom art. Missing official artwork is downloaded on first use.'))}</p>`
      + running,
    action: status.entryFound ? t('Update shortcut') : t('Add shortcut'),
  }
}

export async function editShortcut(action: string, flush: () => Promise<void>): Promise<void> {
  const steam = action === 'steam-create' || action === 'steam-remove'
  const create = action === 'create' || action === 'steam-create'
  const remove = action === 'remove' || action === 'steam-remove'
  if (editingShortcut || state.updateInstalling || (!create && !remove)) return
  if (steam ? state.boot?.platform?.steamShortcut === false : state.boot?.platform?.shortcut === false) return
  const revision = state.updateRevision
  const disable = (disabled: boolean) => {
    editingShortcut = disabled
    for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-shortcut]')) btn.disabled = disabled
    const toggle = el<HTMLInputElement>('launcher-steamCloseRunning')
    if (toggle) toggle.disabled = disabled || savingSteamClose !== undefined
  }
  const setSteamProgress = (action?: 'create' | 'remove') => {
    pendingSteamShortcut = action
    const text = steamProgressLabel(action)
    const row = el('steam-shortcut-row')
    const status = el('steam-shortcut-progress')
    if (row) row.setAttribute('aria-busy', String(!!text))
    if (status) {
      status.textContent = text
      status.hidden = !text
    }
  }
  disable(true)
  el('shortcut-toast')?.remove()
  if (shortcutError && state.notice === shortcutError) setNotice()
  try {
    if (steam) {
      const status = await steamShortcutStatus()
      if (!status.steamFound) throw t('Steam is not installed, or its folder could not be found.')
      const prompt = steamConfirmation(status, create)
      if (!(await confirmAction(prompt.heading, prompt.body, prompt.action))) return
    } else {
      const heading = create ? t('Create desktop shortcut?') : t('Remove desktop shortcut?')
      const body = create
        ? t('Creates "Indica.lnk" on your desktop with the Indica icon. It launches straight into the game without opening the launcher window.')
        : t('Removes the Indica quick-play shortcut from your desktop.')
      if (!(await confirmAction(heading, `<p>${esc(body)}</p>`, create ? t('Create shortcut') : t('Remove shortcut')))) return
    }
    if (create) await flush()
    if (state.updateInstalling || revision !== state.updateRevision) return
    // On-demand Steam artwork is downloaded inside this command, which can take
    // a while on first use; show an indeterminate status until it returns.
    if (steam) setSteamProgress(create ? 'create' : 'remove')
    const result = steam
      ? await (create ? createSteamShortcut() : removeSteamShortcut())
      : await (create ? createDesktopShortcut() : removeDesktopShortcut())
    const toast = document.createElement('div')
    toast.id = 'shortcut-toast'
    toast.setAttribute('role', 'status')
    document.body.append(toast)
    toast.textContent = shortcutMessage(result, steam)
    window.setTimeout(() => toast.remove(), 3200)
  } catch (error) {
    setNotice(error, true)
    shortcutError = state.notice
    el('notice')?.scrollIntoView({ block: 'nearest' })
  } finally {
    if (steam) setSteamProgress(undefined)
    disable(false)
    if (document.activeElement === document.body) el('shortcut-' + action)?.focus({ preventScroll: true })
  }
}
