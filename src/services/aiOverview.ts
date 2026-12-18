import { computed, ref, shallowRef } from 'vue'
import { moduleFlags } from '../modules/state'
import {
  accounts as codexAccounts,
  currentAccount as codexCurrentAccount,
  loaded as codexLoaded,
  loadTodayUsage as loadCodexTodayUsage,
  quotaAlertThreshold,
  refreshAccounts as refreshCodexAccounts,
  refreshQuotas as refreshCodexQuotas,
  usageToday as codexUsageToday,
} from './codexState'
import {
  agyAction,
  agyQuotaModelRemaining,
  agyQuotaSettings,
  agyQuotaWindows,
  agyTarget,
  type AgyAccount,
  type AgyInventory,
  type AgyStatus,
  type AgyTodayUsage,
} from './api/antigravity'
import { codexQuotaWindows } from '../utils/codexQuota'
import { formatHudReset } from '../utils/codexHud'

export interface AiQuotaBar {
  id: string
  label: string
  percentage: number
  low: boolean
  resetText: string | null
}

export interface AiPlatformSummary {
  id: 'codex' | 'antigravity'
  name: string
  routeName: 'codex' | 'antigravity'
  accountLabel: string | null
  envBadge: string | null
  windows: AiQuotaBar[]
  lowestPercentage: number | null
  severe: boolean
  todayTokens: number | null
  todayCostUsd: number | null
  error: string | null
}

interface AgyOverviewCache {
  account: AgyAccount | null
  distro: string | null
  todayTokens: number | null
  error: string | null
}

const agyCache = shallowRef<AgyOverviewCache>({
  account: null,
  distro: null,
  todayTokens: null,
  error: null,
})

const codexError = ref<string | null>(null)
export const aiOverviewLoading = ref(false)
export const aiOverviewLastRefreshedAt = ref<number | null>(null)

let refreshEpoch = 0
let inFlight: Promise<void> | null = null

/** 至少启用了 Codex 或 Antigravity 之一时，才展示总览入口 */
export const aiOverviewVisible = computed(() => Boolean(moduleFlags.codex || moduleFlags.antigravity))

function formatResetCountdown(resetSeconds: number | null | undefined, nowMs = Date.now()): string | null {
  const text = formatHudReset(resetSeconds, nowMs)
  return text ? text.replace(/重置$/, '') : null
}

function parseIsoReset(iso: string | null | undefined, nowMs = Date.now()): string | null {
  if (!iso) return null
  const ms = Date.parse(iso)
  if (!Number.isFinite(ms)) return null
  return formatResetCountdown(ms / 1000, nowMs)
}

export const codexOverview = computed<AiPlatformSummary | null>(() => {
  if (!moduleFlags.codex) return null
  const account = codexCurrentAccount.value
  const threshold = quotaAlertThreshold.value
  const rawWindows = account ? codexQuotaWindows(account, { applyWeeklyBlock: false }) : []
  const windows: AiQuotaBar[] = rawWindows.map((w) => ({
    id: w.id,
    label: w.label,
    percentage: w.percentage,
    low: w.percentage <= threshold,
    resetText: formatResetCountdown(w.resetTime),
  }))
  const lowestPercentage = windows.length ? Math.min(...windows.map((w) => w.percentage)) : null
  const today = codexUsageToday.value
  return {
    id: 'codex',
    name: 'Codex',
    routeName: 'codex',
    accountLabel: account ? (account.account_name?.trim() || account.email || '当前账号') : null,
    envBadge: account?.auth_mode === 'apikey' ? 'API' : null,
    windows,
    lowestPercentage,
    severe: windows.some((w) => w.low),
    todayTokens: today ? today.totalTokens : null,
    todayCostUsd: today ? today.estimatedCostUsd : null,
    error: codexError.value ?? account?.quota_error?.message ?? null,
  }
})

export const agyOverview = computed<AiPlatformSummary | null>(() => {
  if (!moduleFlags.antigravity) return null
  const cache = agyCache.value
  const account = cache.account
  const threshold = agyQuotaSettings.threshold
  const windows: AiQuotaBar[] = agyQuotaWindows(account ?? undefined).map((bucket) => {
    const percentage = Math.round(bucket.remaining * 100)
    return {
      id: bucket.id,
      label: bucket.id === '5h' ? '5 小时额度' : '周额度',
      percentage,
      low: percentage <= threshold,
      resetText: parseIsoReset(bucket.resetTime),
    }
  })
  if (!windows.length) {
    const model = agyQuotaModelRemaining(account ?? undefined)
    if (model != null) {
      const percentage = Math.round(model * 100)
      windows.push({
        id: 'model',
        label: '模型额度',
        percentage,
        low: percentage <= threshold,
        resetText: null,
      })
    }
  }
  const lowestPercentage = windows.length ? Math.min(...windows.map((w) => w.percentage)) : null
  return {
    id: 'antigravity',
    name: 'Antigravity',
    routeName: 'antigravity',
    accountLabel: account ? (account.name?.trim() || account.email) : null,
    envBadge: cache.distro ? `WSL · ${cache.distro}` : null,
    windows,
    lowestPercentage,
    severe: windows.some((w) => w.low),
    todayTokens: cache.todayTokens,
    todayCostUsd: null,
    error: cache.error,
  }
})

export const aiOverviewPlatforms = computed<AiPlatformSummary[]>(() => {
  const list: AiPlatformSummary[] = []
  if (codexOverview.value) list.push(codexOverview.value)
  if (agyOverview.value) list.push(agyOverview.value)
  return list
})

/** 合并今日总 Token（仅累加已读到的平台；均未读到时返回 null） */
export const aiTodayTotalTokens = computed<number | null>(() => {
  let hasAny = false
  let sum = 0
  for (const item of aiOverviewPlatforms.value) {
    if (item.todayTokens != null) {
      hasAny = true
      sum += item.todayTokens
    }
  }
  return hasAny ? sum : null
})

export const aiTodayTotalCostUsd = computed<number | null>(() => {
  const cost = codexOverview.value?.todayCostUsd
  return cost != null && Number.isFinite(cost) ? cost : null
})

/** 全局最低剩余额度与告警状态，用于标题栏胶囊一眼提示 */
export const aiLowestQuota = computed<number | null>(() => {
  const values = aiOverviewPlatforms.value
    .map((p) => p.lowestPercentage)
    .filter((v): v is number => v !== null)
  return values.length ? Math.min(...values) : null
})

export const aiOverviewSevere = computed(() => aiOverviewPlatforms.value.some((p) => p.severe))

async function refreshCodexPart(forceQuota: boolean, epoch: number): Promise<void> {
  if (!moduleFlags.codex) return
  try {
    codexError.value = null
    if (!codexLoaded.value || !codexAccounts.value.length || forceQuota) {
      await refreshCodexAccounts({ silent: true })
    }
    if (epoch !== refreshEpoch) return
    const current = codexCurrentAccount.value
    const tasks: Promise<unknown>[] = [loadCodexTodayUsage()]
    if (forceQuota && current) {
      tasks.push(refreshCodexQuotas([current.id], { silent: true }))
    }
    await Promise.all(tasks)
  } catch (e) {
    if (epoch === refreshEpoch) {
      codexError.value = e instanceof Error ? e.message : '读取 Codex 状态失败'
    }
  }
}

async function refreshAgyPart(forceQuota: boolean, epoch: number): Promise<void> {
  if (!moduleFlags.antigravity) return
  try {
    const todayTask = agyAction<AgyTodayUsage>('todayUsage').catch(() => null)
    const inventory = await agyAction<AgyInventory>('list', { background: true })
    if (epoch !== refreshEpoch) return

    let activeAccount: AgyAccount | null = null
    let activeDistro: string | null = null
    for (const distro of ['', ...inventory.targets.distros]) {
      const status = await agyAction<AgyStatus>('status', { target: agyTarget(distro), background: true }).catch(() => null)
      if (epoch !== refreshEpoch) return
      if (status?.email) {
        const matched = inventory.accounts.find((row) => !row.deleted && row.email === status.email)
        if (matched) {
          activeAccount = matched
          activeDistro = distro || null
          break
        }
      }
    }

    if (forceQuota && activeAccount) {
      const id = activeAccount.id
      try {
        const updated = await agyAction<AgyAccount[]>('quota', {
          id,
          target: agyTarget(activeDistro ?? ''),
        })
        if (epoch !== refreshEpoch) return
        activeAccount = updated.find((row) => row.id === id && !row.deleted) ?? activeAccount
      } catch {
        // 保留已有缓存额度，不覆盖账号信息
      }
    }

    const usage = await todayTask
    if (epoch !== refreshEpoch) return
    const todayTokens = usage
      ? Object.values(usage.sources).reduce((sum, n) => sum + n, 0)
      : agyCache.value.todayTokens

    agyCache.value = {
      account: activeAccount,
      distro: activeDistro,
      todayTokens,
      error: null,
    }
  } catch (e) {
    if (epoch === refreshEpoch) {
      agyCache.value = {
        ...agyCache.value,
        error: e instanceof Error ? e.message : '读取 AGY 状态失败',
      }
    }
  }
}

/** 刷新总览数据；forceQuota=true 时会主动请求远端最新配额 */
export function refreshAiOverview(forceQuota = false): Promise<void> {
  if (!aiOverviewVisible.value) return Promise.resolve()
  if (inFlight && !forceQuota) return inFlight
  const epoch = ++refreshEpoch
  aiOverviewLoading.value = true
  const task = Promise.all([
    refreshCodexPart(forceQuota, epoch),
    refreshAgyPart(forceQuota, epoch),
  ])
    .then(() => {
      if (epoch === refreshEpoch) {
        aiOverviewLastRefreshedAt.value = Date.now()
      }
    })
    .finally(() => {
      if (epoch === refreshEpoch) {
        aiOverviewLoading.value = false
      }
      if (inFlight === task) inFlight = null
    })
  inFlight = task
  return task
}

const STALE_MS = 60_000

/** 打开总览浮层时按需刷新，避免后台常驻轮询 */
export function ensureAiOverviewFresh(): void {
  const last = aiOverviewLastRefreshedAt.value
  if (last === null || Date.now() - last >= STALE_MS) {
    void refreshAiOverview(false)
  }
}

/** 锁屏或切档案时清空内存状态 */
export function resetAiOverview(): void {
  refreshEpoch++
  inFlight = null
  aiOverviewLoading.value = false
  aiOverviewLastRefreshedAt.value = null
  codexError.value = null
  agyCache.value = {
    account: null,
    distro: null,
    todayTokens: null,
    error: null,
  }
}
