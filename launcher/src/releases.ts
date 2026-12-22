// Pure verification-facing helpers for the signed multi-release catalog.
// The native backend verifies the Ed25519 catalog and resolves payloads; the
// UI only ever passes a version that came from this normalized list.

export type ReleaseChannel = 'stable' | 'rc' | 'experimental'

export interface ReleaseEntry {
  version: string
  buildId: string
  channel: ReleaseChannel
  published: string
  notes: string
  size: number
  sha256?: string
  payloadUrl?: string
}

export interface ReleaseCatalog {
  currentVersion: string
  defaultChannel: ReleaseChannel | ''
  releases: ReleaseEntry[]
}

export interface ReleaseConfirmation {
  fromVersion: string
  toVersion: string
  currentChannel: ReleaseChannel
  targetChannel: ReleaseChannel
  crossChannel: boolean
  prerelease: boolean
  downgrade: boolean
  pickerLoss: boolean
}

const CHANNELS: readonly ReleaseChannel[] = ['stable', 'rc', 'experimental']
const VERSION_RE = /^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z][0-9A-Za-z.-]*)?(?:\+[0-9A-Za-z][0-9A-Za-z.-]*)?$/

export function normalizeVersion(value: unknown): string {
  if (typeof value !== 'string') return ''
  const version = value.trim().replace(/^[vV]/, '')
  return VERSION_RE.test(version) ? version : ''
}

function normalizeChannel(value: unknown): ReleaseChannel | null {
  if (typeof value !== 'string') return null
  const channel = value.trim().toLowerCase()
  return (CHANNELS as readonly string[]).includes(channel) ? channel as ReleaseChannel : null
}

export function normalizeReleaseChannel(value: unknown): ReleaseChannel | '' {
  return normalizeChannel(value) ?? ''
}

function text(value: unknown): string {
  return typeof value === 'string' ? value.trim() : ''
}

function objectValue(raw: Record<string, unknown>, ...keys: string[]): unknown {
  for (const key of keys) {
    if (raw[key] !== undefined && raw[key] !== null) return raw[key]
  }
  return undefined
}

type VersionParts = {
  core: [number, number, number]
  pre: string[]
}

function parseVersion(version: string): VersionParts | null {
  const clean = version.replace(/^[vV]/, '').split('+')[0]
  const dash = clean.indexOf('-')
  const coreText = dash < 0 ? clean : clean.slice(0, dash)
  const preText = dash < 0 ? '' : clean.slice(dash + 1)
  const parts = coreText.split('.')
  if (parts.length !== 3 || parts.some(part => !/^\d+$/.test(part))) return null
  const [major, minor, patch] = parts.map(Number)
  if (![major, minor, patch].every(Number.isSafeInteger)) return null
  return { core: [major, minor, patch], pre: preText ? preText.split('.') : [] }
}

function compareIdentifier(a: string, b: string): number {
  const numeric = (value: string) => /^\d+$/.test(value)
  const an = numeric(a)
  const bn = numeric(b)
  if (an && bn) {
    const ax = a.replace(/^0+(?=\d)/, '')
    const bx = b.replace(/^0+(?=\d)/, '')
    return ax.length - bx.length || (ax < bx ? -1 : ax > bx ? 1 : 0) || (a < b ? -1 : a > b ? 1 : 0)
  }
  if (an !== bn) return an ? -1 : 1
  return a < b ? -1 : a > b ? 1 : 0
}

/** SemVer precedence; positive means `a` is newer than `b`. */
export function compareVersions(a: string, b: string): number {
  const left = parseVersion(a)
  const right = parseVersion(b)
  if (!left || !right) return 0
  for (let i = 0; i < 3; i++) {
    if (left.core[i] !== right.core[i]) return left.core[i] - right.core[i]
  }
  if (!left.pre.length && !right.pre.length) return 0
  if (!left.pre.length) return 1
  if (!right.pre.length) return -1
  const length = Math.max(left.pre.length, right.pre.length)
  for (let i = 0; i < length; i++) {
    if (i >= left.pre.length) return -1
    if (i >= right.pre.length) return 1
    const order = compareIdentifier(left.pre[i], right.pre[i])
    if (order) return order
  }
  return 0
}

export function sortReleases(releases: readonly ReleaseEntry[]): ReleaseEntry[] {
  return [...releases].sort((a, b) => compareVersions(b.version, a.version))
}

function normalizeEntry(raw: unknown): ReleaseEntry {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) throw new Error('Malformed release entry')
  const item = raw as Record<string, unknown>
  const version = normalizeVersion(objectValue(item, 'version', 'tag', 'tagName'))
  const channel = normalizeChannel(objectValue(item, 'channel'))
  const buildId = text(objectValue(item, 'buildId', 'build_id', 'build'))
  const published = text(objectValue(item, 'published', 'publishedAt', 'published_at', 'date'))
  const rawSize = objectValue(item, 'size', 'payloadSize', 'payload_size', 'assetSize', 'asset_size')
  const size = typeof rawSize === 'number' ? rawSize : typeof rawSize === 'string' && rawSize.trim() ? Number(rawSize) : NaN
  const notes = typeof objectValue(item, 'notes') === 'string' ? String(objectValue(item, 'notes')) : ''
  if (!version || !channel || !buildId || !published || !Number.isSafeInteger(size) || size <= 0) {
    throw new Error('Malformed release entry')
  }
  const sha256 = text(objectValue(item, 'sha256', 'payloadSha256', 'payload_sha256'))
  const payloadUrl = text(objectValue(item, 'payloadUrl', 'payload_url', 'url'))
  return {
    version,
    buildId,
    channel,
    published,
    notes,
    size,
    ...(sha256 ? { sha256 } : {}),
    ...(payloadUrl ? { payloadUrl } : {}),
  }
}

/**
 * Validate the native command's reply into a release catalog. Accepts the
 * documented object shape (or a bare array for convenience) and rejects any
 * malformed, unknown-channel, duplicate or non-positive entry instead of
 * displaying an installable row for it.
 */
export function normalizeCatalog(raw: unknown): ReleaseCatalog {
  let root: Record<string, unknown> = {}
  let entries: unknown
  if (Array.isArray(raw)) {
    entries = raw
  } else if (raw && typeof raw === 'object') {
    root = raw as Record<string, unknown>
    entries = root.releases
  } else {
    throw new Error('Malformed release catalog')
  }
  if (!Array.isArray(entries)) throw new Error('Malformed release catalog')
  const releases = entries.map(normalizeEntry)
  const seen = new Set<string>()
  for (const release of releases) {
    if (seen.has(release.version)) throw new Error('Duplicate release version')
    seen.add(release.version)
  }
  const rawDefault = objectValue(root, 'defaultChannel', 'default_channel', 'channel')
  let defaultChannel: ReleaseChannel | '' = ''
  if (rawDefault !== undefined && rawDefault !== '') {
    const channel = normalizeChannel(rawDefault)
    if (!channel) throw new Error('Unknown default channel')
    defaultChannel = channel
  }
  const current = objectValue(root, 'currentVersion', 'current_version')
  const currentVersion = current === undefined ? '' : normalizeVersion(current)
  if (current !== undefined && current !== '' && !currentVersion) throw new Error('Malformed installed version')
  return { currentVersion, defaultChannel, releases: sortReleases(releases) }
}

export function releaseChannelKey(channel: ReleaseChannel): 'Stable' | 'RC' | 'Experimental' {
  return channel === 'stable' ? 'Stable' : channel === 'rc' ? 'RC' : 'Experimental'
}

export function shortBuildId(buildId: string): string {
  const clean = buildId.trim()
  const head = clean.split('-')[0]
  return (head || clean).slice(0, 12)
}

export function formatReleaseDate(published: string, locale = 'en'): string {
  const trimmed = published.trim()
  if (!trimmed) return ''
  const date = new Date(trimmed)
  if (Number.isNaN(date.getTime())) return trimmed
  try {
    return new Intl.DateTimeFormat(locale, { year: 'numeric', month: 'short', day: 'numeric', timeZone: 'UTC' }).format(date)
  } catch {
    return trimmed
  }
}

export function isInstalledRelease(release: ReleaseEntry, currentVersion: string): boolean {
  const installed = normalizeVersion(currentVersion)
  return !!installed && release.version === installed
}

export function sameRelease(a: ReleaseEntry, b: ReleaseEntry): boolean {
  return a.version === b.version && a.channel === b.channel && a.buildId === b.buildId &&
    a.size === b.size && a.published === b.published && a.sha256 === b.sha256 && a.payloadUrl === b.payloadUrl
}

export function confirmationFor(
  release: ReleaseEntry,
  catalog: ReleaseCatalog,
  currentVersion: string,
): ReleaseConfirmation {
  const fromVersion = normalizeVersion(currentVersion) || normalizeVersion(catalog.currentVersion) || currentVersion
  const installedEntry = catalog.releases.find(entry => entry.version === fromVersion)
  const currentChannel = installedEntry?.channel ??
    (catalog.defaultChannel || 'stable') as ReleaseChannel
  return {
    fromVersion,
    toVersion: release.version,
    currentChannel,
    targetChannel: release.channel,
    crossChannel: release.channel !== currentChannel,
    prerelease: release.channel !== 'stable' || release.version.includes('-'),
    downgrade: !!normalizeVersion(fromVersion) && compareVersions(release.version, fromVersion) < 0,
    pickerLoss: compareVersions(release.version, '0.1.2') <= 0,
  }
}
