import { reactive, ref } from 'vue'
import { invoke } from '../transport'
import { settingsApi } from './settings'

export interface AgyQuotaBucket {
  id: string
  name: string | null
  window: string | null
  remaining: number
  resetTime: string | null
}
export interface AgyAccount {
  id: string
  email: string
  name?: string
  note?: string
  tags?: string[]
  deleted: boolean
  quota: {
    groups: { name: string; buckets: AgyQuotaBucket[] }[]
    updatedAt: number
    source?: 'google'
    cliWarning?: string
  } | null
}
export interface AgyStatus { version: string; email: string | null; signedIn: boolean }
export interface AgyImportResult {
  accounts: AgyAccount[]
  importedIds: string[]
}
export interface AgyInventory {
  cleanupPending?: boolean
  cleanupScanFailed?: boolean
  accounts: AgyAccount[]
  targets: { distros: string[]; runningDistros: string[]; wslError?: string }
}
export interface AgyTodayUsage {
  sources: Record<string, number>
  failedSources: string[]
  discoveryFailed: boolean
}

// null 表示账号页没有运行自动刷新，空字符串代表 Windows。
export const activeAgyQuotaDistro = ref<string | null>(null)
export const agyAccountsRevision = ref(0)
export const agyAccountsViewRequest = ref(0)
const accountChanges = new Set(['login', 'importLocal', 'importFile', 'importJson', 'switch', 'quota', 'updateAccount', 'recycle', 'restore', 'delete'])

export async function agyAction<T>(action: string, params: Record<string, unknown> = {}) {
  const result = await invoke<T>('antigravity_action', { request: { action, ...params } })
  if (accountChanges.has(action)) agyAccountsRevision.value++
  return result
}

function isGeminiQuota(groupName?: string | null, bucket?: Pick<AgyQuotaBucket, 'id' | 'name'>) {
  return [groupName, bucket?.id, bucket?.name].some(text => text?.toLowerCase().includes('gemini'))
}

function preferredAgyQuotaBuckets(row?: AgyAccount, predicate?: (bucket: AgyQuotaBucket) => boolean) {
  const all: AgyQuotaBucket[] = []
  const gemini: AgyQuotaBucket[] = []
  for (const group of row?.quota?.groups ?? []) {
    for (const bucket of group.buckets) {
      if (predicate && !predicate(bucket)) continue
      all.push(bucket)
      if (isGeminiQuota(group.name, bucket)) gemini.push(bucket)
    }
  }
  return gemini.length ? gemini : all
}

export function agyQuotaWindows(row?: AgyAccount) {
  const minimums = new Map<string, AgyQuotaBucket>()
  for (const bucket of preferredAgyQuotaBuckets(row, bucket => bucket.window === '5h' || bucket.window === 'weekly')) {
    const window = bucket.window!
    const existing = minimums.get(window)
    if (!existing || bucket.remaining < existing.remaining) minimums.set(window, bucket)
  }
  return ['5h', 'weekly'].flatMap(window => {
    const bucket = minimums.get(window)
    return bucket ? [{ ...bucket, id: window }] : []
  })
}

export function agyQuotaRemaining(row?: AgyAccount) {
  return preferredAgyQuotaBuckets(row)
    .reduce<number | null>((lowest, bucket) => lowest === null ? bucket.remaining : Math.min(lowest, bucket.remaining), null)
}

export function agyQuotaModelRemaining(row?: AgyAccount) {
  return preferredAgyQuotaBuckets(row, bucket => !bucket.window)
    .reduce<number | null>((lowest, bucket) => lowest === null ? bucket.remaining : Math.min(lowest, bucket.remaining), null)
}

const QUOTA_SETTINGS = 'antigravity_quota_settings'
const DEFAULT_QUOTA_INTERVAL = 10
export const agyQuotaIntervals = [0, 5, 10, 15, 30, 60]
export const agyQuotaThresholds = [5, 10, 15, 20, 30, 50]
export const agyQuotaSettings = reactive({ interval: DEFAULT_QUOTA_INTERVAL, threshold: 20 })

export async function loadAgyQuotaSettings() {
  const text = await settingsApi.getSetting(QUOTA_SETTINGS)
  let value: { interval?: number; threshold?: number } = {}
  try { value = JSON.parse(text || '{}') ?? {} } catch { /* use defaults for older or malformed settings */ }
  agyQuotaSettings.interval = agyQuotaIntervals.find(interval => interval === value.interval) ?? DEFAULT_QUOTA_INTERVAL
  agyQuotaSettings.threshold = agyQuotaThresholds.find(threshold => threshold === value.threshold) ?? 20
}

export async function saveAgyQuotaSettings(interval: number, threshold: number) {
  if (!agyQuotaIntervals.includes(interval) || !agyQuotaThresholds.includes(threshold)) return
  await settingsApi.setSetting(QUOTA_SETTINGS, JSON.stringify({ interval, threshold }))
  Object.assign(agyQuotaSettings, { interval, threshold })
}

export type AgyView = 'accounts' | 'sessions' | 'usage' | 'trash'
export interface AgyTokens { fresh: number; cached: number; output: number; requests: number }
export interface AgySession {
  id: string
  source: string
  title: string
  project: string
  updatedAt: number
  hasTranscript: boolean
  tokens: AgyTokens
}
export interface AgyUsageEntry {
  id: string
  source: string
  at: number
  model: string
  tokens: AgyTokens
}
export interface AgyHistory {
  sessions: AgySession[]
  usage: AgyUsageEntry[]
  matches: [source: string, id: string][]
  errors: string[]
}
export interface AgyMessages {
  messages: { role: 'user' | 'assistant'; content: string; at: number | null }[]
  next: number | null
}

export const agySessionKey = (source: string, id: string) => JSON.stringify([source, id])
export const agyTarget = (distro = '') => distro ? { kind: 'wsl', distro } : { kind: 'windows' }
export const agyTotal = (tokens: AgyTokens) => tokens.fresh + tokens.cached + tokens.output
