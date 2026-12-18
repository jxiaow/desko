import { computed, ref, shallowRef, watch, type WatchStopHandle } from 'vue'
import { emitTo, type UnlistenFn } from '@tauri-apps/api/event'
import { errText } from './api/backup'
import { settingsApi } from './api/settings'
import { agyAction, agyAccountsRevision, agyQuotaModelRemaining, agyQuotaSettings, agyQuotaWindows, agyTarget, loadAgyQuotaSettings, type AgyAccount, type AgyInventory, type AgyStatus, type AgyTodayUsage } from './api/antigravity'
import { listen } from './events'
import { requestOpenSettingsTab } from './fileshareSettings'
import { invoke } from './transport'
import { isTauriRuntime } from './runtime'
import { appearance, polarityOf } from './theme'
import {
  accounts,
  currentAccount,
  currentId,
  loaded,
  usageToday,
  loadQuotaSettings,
  quotaRefreshMinutes,
  loadTodayUsage,
  refreshAccounts,
  refreshQuotas,
  refreshQuotasOnEnter,
  acquireQuotaTicker,
  releaseQuotaTicker,
  USAGE_REFRESH_MS,
} from './codexState'
import {
  DEFAULT_HUD_SKIN,
  buildCodexHudSnapshot,
  compareHudReadings,
  isHudSkin,
  type CodexHudEventPayload,
  type CodexHudSkin,
  type CodexHudState,
  type HudDisplayMode,
  type HudSource,
} from '../utils/codexHud'
import type { CodexQuotaAccount } from '../utils/codexQuota'
import { localDayKey } from '../utils/codexUsage'
import { moduleFlags } from '../modules/state'
import { useToastStore } from '../stores/toast'

export type { CodexHudSkin, CodexHudState, CodexHudWindow } from '../utils/codexHud'

const KEY_HUD_ENABLED = 'codex_hud_enabled'
const KEY_HUD_SKIN = 'codex_hud_skin'
const KEY_HUD_AMBIENT = 'codex_hud_ambient'
const KEY_HUD_PINNED = 'codex_hud_pinned'
const KEY_HUD_SOURCE = 'hud_source'
const HUD_LABEL = 'codex-hud'

export const hudEnabled = ref(true)
export const hudSkin = ref<CodexHudSkin>(DEFAULT_HUD_SKIN)
export const hudAmbient = ref(true)
export const hudPinned = ref(false)
export const hudSource = ref<HudDisplayMode>('codex')
export const activeHudSource = computed<HudDisplayMode | null>(() => {
  const selection = hudSource.value
  if (selection === 'both' ? moduleFlags.codex && moduleFlags.antigravity : moduleFlags[selection]) return selection
  return moduleFlags.codex ? 'codex' : moduleFlags.antigravity ? 'antigravity' : null
})
const showsCodex = () => activeHudSource.value === 'codex' || activeHudSource.value === 'both'
const showsAgy = () => activeHudSource.value === 'antigravity' || activeHudSource.value === 'both'

/** 落盘写入推进版本：慢一步的读回不得盖掉用户刚点的开关 */
let hudRevision = 0

export async function loadHudSettings(): Promise<void> {
  const revision = hudRevision
  const [enabled, skin, ambient, pinned, source] = await Promise.all([
    settingsApi.getSetting(KEY_HUD_ENABLED).catch(() => null),
    settingsApi.getSetting(KEY_HUD_SKIN).catch(() => null),
    settingsApi.getSetting(KEY_HUD_AMBIENT).catch(() => null),
    settingsApi.getSetting(KEY_HUD_PINNED).catch(() => null),
    settingsApi.getSetting(KEY_HUD_SOURCE).catch(() => null),
  ])
  if (revision !== hudRevision) return
  if (enabled !== null) hudEnabled.value = enabled !== 'false'
  if (skin !== null) hudSkin.value = isHudSkin(skin) ? skin : DEFAULT_HUD_SKIN
  if (ambient !== null) hudAmbient.value = ambient !== 'false'
  if (pinned !== null) hudPinned.value = pinned === 'true'
  if (source !== null) hudSource.value = source === 'antigravity' || source === 'both' ? source : 'codex'
}

export async function saveHudSource(source: HudDisplayMode): Promise<void> {
  if (source === hudSource.value) return
  hudRevision++
  await settingsApi.setSetting(KEY_HUD_SOURCE, source)
  hudSource.value = source
}

export async function saveHudPinned(pinned: boolean): Promise<void> {
  hudRevision++
  const previous = hudPinned.value
  hudPinned.value = pinned
  try {
    await settingsApi.setSetting(KEY_HUD_PINNED, String(pinned))
  } catch (e) {
    hudPinned.value = previous
    throw e
  }
}

export async function saveHudEnabled(enabled: boolean): Promise<void> {
  hudRevision++
  const previous = hudEnabled.value
  hudEnabled.value = enabled
  try {
    await settingsApi.setSetting(KEY_HUD_ENABLED, String(enabled))
  } catch (e) {
    hudEnabled.value = previous
    throw e
  }
}

export async function saveHudAmbient(ambient: boolean): Promise<void> {
  hudRevision++
  const previous = hudAmbient.value
  hudAmbient.value = ambient
  try {
    await settingsApi.setSetting(KEY_HUD_AMBIENT, String(ambient))
  } catch (e) {
    hudAmbient.value = previous
    throw e
  }
}

export async function saveHudSkin(skin: CodexHudSkin): Promise<void> {
  if (skin === hudSkin.value) return
  hudRevision++
  const previous = hudSkin.value
  hudSkin.value = skin
  try {
    await settingsApi.setSetting(KEY_HUD_SKIN, skin)
  } catch (e) {
    hudSkin.value = previous
    throw e
  }
}

function hudTheme(): CodexHudState['theme'] {
  return {
    theme: appearance.theme,
    base: polarityOf(appearance.theme),
    accent: appearance.accent,
    atmosphere: appearance.backgroundAtmosphere,
  }
}

export function buildCodexHudState(): CodexHudState {
  const account = currentAccount.value
  return {
    ...buildCodexHudSnapshot({
      account,
      skin: hudSkin.value,
      theme: hudTheme(),
      today: usageToday.value
        ? { tokens: usageToday.value.totalTokens, costUsd: usageToday.value.estimatedCostUsd }
        : null,
    }),
    accountLabel: account ? (account.account_name?.trim() || account.email || null) : null,
    envBadge: account?.auth_mode === 'apikey' ? 'API' : null,
  }
}

interface LockedHudPayload {
  account: (CodexQuotaAccount & { account_label?: string | null }) | null
  agyQuota: { hourly: number | null; weekly: number | null; model: number | null; accountLabel?: string | null; isWsl?: boolean } | null
  today: CodexHudState['today']
  quotaFailed: boolean
  usageFailed: boolean
}

interface LockedHudReading {
  state?: CodexHudState
  todayDay?: string
  quotaRequestedAt?: number
  quotaBusy?: boolean
  usageBusy?: boolean
}

let active = false
let bridgeReady: Promise<void> | null = null
let dataActive = false
let lockedAgyDistro: string | undefined
const lockedReadings = new Map<HudSource, LockedHudReading>()
let lockedTimer: ReturnType<typeof setInterval> | null = null
let lockedStarting: Promise<void> | null = null
/** 解锁、隐藏时递增，晚到的锁定刷新结果不得盖到新快照上。 */
let lockedEpoch = 0
let hudWanted = false
let hudReady = false
let dataTask: Promise<void> | null = null
let usageTimer: ReturnType<typeof setInterval> | null = null
let unlisten: UnlistenFn[] = []
let stopWantWatch: WatchStopHandle | null = null
let stopStateWatch: WatchStopHandle | null = null
let hudOpenHandler: ((source: HudSource) => void) | null = null
let windowSync: Promise<void> = Promise.resolve()

const agySnapshot = shallowRef<{ account?: AgyAccount; distro?: string; today: CodexHudState['today']; stale: boolean; usageStale?: boolean; quotaFailedAt?: number }>({
  today: null, stale: false,
})
let agyTask: Promise<void> | null = null
let agyEpoch = 0
let agyTimer: ReturnType<typeof setInterval> | null = null
let agyLastQuotaAttempt = 0
let agyTodayDay = ''
const agyTodaySources = new Map<string, number>()

function parseIsoSeconds(iso?: string | null): number | null {
  if (!iso) return null
  const ms = Date.parse(iso)
  return Number.isFinite(ms) ? Math.floor(ms / 1000) : null
}

function buildAgyHudState(): CodexHudState {
  const snapshot = dataActive ? agySnapshot.value : null
  const account = snapshot?.account
  const windows = agyQuotaWindows(account).map(bucket => ({
    label: bucket.id === '5h' ? '5h' : 'w',
    percentage: Math.round(bucket.remaining * 100),
    resetAt: parseIsoSeconds(bucket.resetTime),
  })).sort((a, b) => a.percentage - b.percentage)
  const model = agyQuotaModelRemaining(account)
  if (!windows.length && model != null) windows.push({ label: '模型', percentage: Math.round(model * 100), resetAt: null })
  return {
    source: 'antigravity', skin: hudSkin.value, theme: hudTheme(),
    accountLabel: account ? (account.name?.trim() || account.email) : null,
    envBadge: snapshot?.distro ? 'WSL' : null,
    primary: windows[0] ?? null, secondary: windows[1] ?? null,
    placeholder: windows.length ? null : account ? '暂无额度' : '暂无当前账号',
    severe: windows.some(window => window.percentage <= agyQuotaSettings.threshold),
    stale: !!(snapshot?.stale || snapshot?.usageStale || snapshot?.quotaFailedAt !== undefined),
    placeholderAlert: !!(snapshot?.stale || snapshot?.usageStale) && !windows.length,
    today: snapshot?.today ?? null, updatedAt: account?.quota ? Math.floor(account.quota.updatedAt / 1000) : null,
  }
}

function buildHudState(): CodexHudState {
  const agy = () => dataActive ? buildAgyHudState() : buildLockedHudState('antigravity')
  if (activeHudSource.value === 'antigravity') return agy()
  const codex = dataActive ? buildCodexHudState() : buildLockedHudState('codex')
  return activeHudSource.value === 'both' ? compareHudReadings(codex, agy()) : codex
}

function stopAgyRefresh() {
  agyEpoch++
  if (agyTimer) clearInterval(agyTimer)
  agyTimer = null
  agyTask = null
  agyLastQuotaAttempt = 0
  agyTodayDay = ''
  agyTodaySources.clear()
  agySnapshot.value = { today: null, stale: false }
}

function canReadAgyHud() {
  return active && hudWanted && dataActive && showsAgy()
}

async function refreshAgyHud(includeUsage = true): Promise<void> {
  if (!canReadAgyHud()) return
  if (agyTask) return agyTask
  const epoch = agyEpoch
  const current = () => epoch === agyEpoch && canReadAgyHud()
  const task = (async () => {
    const day = localDayKey(new Date())
    if (agyTodayDay !== day) {
      agyTodayDay = day
      agyTodaySources.clear()
      agySnapshot.value = { ...agySnapshot.value, today: null, usageStale: false }
    }
    const today = includeUsage
      ? agyAction<AgyTodayUsage>('todayUsage').catch(() => undefined)
      : Promise.resolve(undefined)
    try {
      const inventory = await agyAction<AgyInventory>('list', { background: true })
      if (!current()) return
      const previous = agySnapshot.value
      let account: AgyAccount | undefined
      let accountDistro: string | undefined
      let stale = Boolean(inventory.targets.wslError)
      let statusConfirmed = false
      for (const distro of ['', ...inventory.targets.distros]) {
        const status = await agyAction<AgyStatus>('status', { target: agyTarget(distro), background: true }).catch(() => null)
        if (!current()) return
        if (!status) {
          stale = true
          if (previous.distro === distro) {
            account = inventory.accounts.find(row => !row.deleted && row.id === previous.account?.id)
          }
        } else {
          account = inventory.accounts.find(row => !row.deleted && row.email === status.email)
          statusConfirmed = Boolean(account)
        }
        if (account) {
          accountDistro = distro
          break
        }
      }
      if (!account && inventory.targets.wslError && previous.distro) {
        account = inventory.accounts.find(row => !row.deleted && row.id === previous.account?.id)
        if (account) accountDistro = previous.distro
      }
      const quotaFailedAt = account && account.id === previous.account?.id
        && (account.quota?.updatedAt ?? 0) <= (previous.quotaFailedAt ?? -1)
        ? previous.quotaFailedAt : undefined
      agySnapshot.value = { ...previous, account, distro: accountDistro, stale, quotaFailedAt }
      void pushState()
      const minutes = agyQuotaSettings.interval
      const now = Date.now()
      const lastQuota = Math.max(account?.quota?.updatedAt ?? 0, agyLastQuotaAttempt)
      if (includeUsage && account && statusConfirmed && minutes > 0 && now - lastQuota >= minutes * 60_000) {
        const id = account.id
        agyLastQuotaAttempt = now
        try {
          const accounts = await agyAction<AgyAccount[]>('quota', { id, target: agyTarget(accountDistro) })
          if (current()) agySnapshot.value = { ...agySnapshot.value, account: accounts.find(row => row.id === id && !row.deleted), quotaFailedAt: undefined }
        } catch {
          if (current()) agySnapshot.value = { ...agySnapshot.value, quotaFailedAt: now }
        }
      }
    } catch {
      if (current()) agySnapshot.value = { ...agySnapshot.value, stale: true }
    } finally {
      const usage = await today
      if (current()) {
        if (includeUsage && day === localDayKey(new Date())) {
          if (usage) {
            for (const [source, tokens] of Object.entries(usage.sources)) agyTodaySources.set(source, tokens)
          }
          const tokens = [...agyTodaySources.values()].reduce((sum, value) => sum + value, 0)
          agySnapshot.value = {
            ...agySnapshot.value,
            today: agyTodaySources.size ? { tokens, costUsd: null } : null,
            usageStale: !usage || usage.discoveryFailed || usage.failedSources.length > 0,
          }
        }
        await pushState()
      }
    }
  })()
  agyTask = task
  try { await task } finally { if (agyTask === task) agyTask = null }
}

export function setCodexHudOpenHandler(handler: ((source: HudSource) => void) | null): void {
  hudOpenHandler = handler
}

async function pushState(reveal = false): Promise<void> {
  if (!active || !hudWanted) return
  if (!hudReady) return
  const state = buildHudState()
  try {
    await emitTo(HUD_LABEL, 'codex-hud:state', {
      state: dataActive ? state : { ...state, locked: true, skin: hudSkin.value, theme: hudTheme() },
      reveal,
      ambient: hudAmbient.value,
      pinned: hudPinned.value,
    } satisfies CodexHudEventPayload)
  } catch {
    // 一次 IPC 失败不能撤销 ready 握手；下一轮数据更新继续重试。
  }
}

function lockedQuotaMinutes(source: HudSource) {
  return source === 'codex' ? quotaRefreshMinutes.value : agyQuotaSettings.interval
}

function buildLockedHudState(source: HudSource): CodexHudState {
  const reading = lockedReadings.get(source)
  const state = reading?.state ?? {
    ...buildCodexHudSnapshot({ account: null, skin: hudSkin.value, theme: hudTheme(), today: null }),
    source,
    placeholder: lockedQuotaMinutes(source) > 0 ? '正在读取额度…' : '额度自动刷新已关闭',
  }
  return reading?.todayDay === localDayKey(new Date()) ? state : { ...state, today: null }
}

function buildLockedAgyQuota(quota: LockedHudPayload['agyQuota']): CodexHudState {
  const state = buildLockedHudState('antigravity')
  const windows = [
    { label: '5h', fraction: quota?.hourly },
    { label: 'w', fraction: quota?.weekly },
  ].flatMap(({ label, fraction }) => fraction == null ? [] : [{ label, percentage: Math.round(fraction * 100) }])
    .sort((a, b) => a.percentage - b.percentage)
  if (!windows.length && quota?.model != null) {
    windows.push({ label: '模型', percentage: Math.round(quota.model * 100) })
  }
  return {
    ...state,
    accountLabel: quota?.accountLabel ?? state.accountLabel ?? null,
    envBadge: quota?.isWsl ? 'WSL' : null,
    primary: windows[0] ?? null,
    secondary: windows[1] ?? null,
    severe: windows.some(window => window.percentage <= agyQuotaSettings.threshold),
    placeholder: windows.length ? null : '暂无实时额度',
    placeholderAlert: false,
  }
}

async function refreshLockedReading(source: HudSource, reading: LockedHudReading, refreshQuota: boolean): Promise<void> {
  const epoch = lockedEpoch
  const day = localDayKey(new Date())
  const busy = refreshQuota ? 'quotaBusy' : 'usageBusy'
  reading[busy] = true
  let result: LockedHudPayload
  try {
    const agyDistro = source === 'antigravity' && refreshQuota ? lockedAgyDistro : undefined
    result = await invoke<LockedHudPayload>('desko_hud_refresh_locked', { source, refreshQuota, ...(agyDistro !== undefined ? { agyDistro } : {}) })
    if (!result) throw new Error('挂件未收到刷新结果')
  } catch {
    result = { account: null, agyQuota: null, today: null, quotaFailed: refreshQuota, usageFailed: !refreshQuota }
  } finally {
    reading[busy] = false
  }
  if (epoch !== lockedEpoch || !active || dataActive || !(source === 'codex' ? showsCodex() : showsAgy())) return
  const previous = buildLockedHudState(source)
  if (refreshQuota) {
    const state = source === 'codex' ? {
      ...buildCodexHudSnapshot({
        account: result.account, skin: hudSkin.value, theme: hudTheme(), today: previous.today,
      }),
      accountLabel: result.account?.account_label ?? previous.accountLabel ?? null,
      envBadge: result.account?.auth_mode === 'apikey' ? 'API' : null,
    } : buildLockedAgyQuota(result.agyQuota)
    if (!state.primary) state.placeholder = result.quotaFailed ? '额度刷新失败' : '暂无实时额度'
    reading.state = { ...state, source, stale: previous.stale, placeholderAlert: result.quotaFailed }
  } else {
    reading.todayDay = day
    reading.state = { ...previous, today: result.today, stale: !!result.usageFailed }
  }
  await pushState()
}

function refreshLockedSource(source: HudSource): void {
  const reading = lockedReadings.get(source) ?? {}
  lockedReadings.set(source, reading)
  if (!reading.usageBusy) void refreshLockedReading(source, reading, false)
  const now = Date.now()
  const minutes = lockedQuotaMinutes(source)
  if (!reading.quotaBusy && minutes > 0
    && (reading.quotaRequestedAt === undefined || now - reading.quotaRequestedAt >= minutes * 60_000)) {
    reading.quotaRequestedAt = now
    void refreshLockedReading(source, reading, true)
  }
}

function refreshLockedData(): void {
  if (!active || !hudWanted || !hudReady || dataActive) return
  if ([...lockedReadings.values()].some(reading => reading.state?.today
    && reading.todayDay !== localDayKey(new Date()))) void pushState()
  if (showsCodex()) void refreshLockedSource('codex')
  if (showsAgy()) void refreshLockedSource('antigravity')
}

/** 本地用量继续轮询，联网额度沿用各来源自动刷新间隔。 */
async function startLockedRefresh(): Promise<void> {
  if (lockedStarting || lockedTimer || !active || !hudWanted || !hudReady || dataActive || !isTauriRuntime()) return
  const epoch = lockedEpoch
  const starting = Promise.all([
    showsCodex() ? loadQuotaSettings() : undefined,
    showsAgy() ? loadAgyQuotaSettings() : undefined,
  ]).then(() => {})
  lockedStarting = starting
  await starting.catch(() => {})
  if (lockedStarting === starting) lockedStarting = null
  if (epoch !== lockedEpoch || !active || !hudWanted || !hudReady || dataActive) return
  void pushState()
  refreshLockedData()
  lockedTimer = setInterval(refreshLockedData, USAGE_REFRESH_MS)
}

function stopLockedRefresh(): void {
  lockedEpoch++
  if (lockedTimer) clearInterval(lockedTimer)
  lockedTimer = null
  lockedStarting = null
  lockedReadings.clear()
}

async function refreshHudUsage(): Promise<void> {
  if (!active || !hudWanted || !dataActive || !showsCodex()) return
  await loadTodayUsage()
  await pushState()
}

function stopUsageRefresh(): void {
  if (usageTimer) clearInterval(usageTimer)
  usageTimer = null
}

function refreshOnResume(): void {
  if (!active || !hudWanted || document.visibilityState === 'hidden') return
  if (!dataActive) {
    if (lockedTimer) refreshLockedData()
    return
  }
  if (showsAgy()) void refreshAgyHud()
  if (!showsCodex()) return
  void refreshAccounts({ silent: true })
  void refreshHudUsage()
  void refreshQuotasOnEnter()
}

async function refreshFromHud(): Promise<void> {
  if (!active || !hudWanted) return
  if (!dataActive) {
    for (const reading of lockedReadings.values()) reading.quotaRequestedAt = undefined
    refreshLockedData()
    return
  }
  const tasks: Promise<unknown>[] = []
  if (showsCodex()) {
    tasks.push((async () => {
      await refreshAccounts({ silent: true })
      const current = currentAccount.value
      await Promise.all([
        loadTodayUsage(),
        current ? refreshQuotas([current.id], { silent: true }) : Promise.resolve(),
      ])
    })())
  }
  if (showsAgy()) {
    agyLastQuotaAttempt = 0
    tasks.push(refreshAgyHud(true))
  }
  await Promise.allSettled(tasks)
  await pushState()
}

async function ensureAgyHudData(): Promise<void> {
  await loadAgyQuotaSettings().catch(() => {})
  if (!canReadAgyHud()) return
  if (!agyTimer) agyTimer = setInterval(() => { void refreshAgyHud() }, USAGE_REFRESH_MS)
  void refreshAgyHud()
}

async function ensureCodexHudData(): Promise<void> {
  await loadQuotaSettings()
  if (!active || !hudWanted || !dataActive || !showsCodex()) return
  if (!loaded.value) await refreshAccounts()
  if (!active || !hudWanted || !dataActive || !showsCodex()) return
  acquireQuotaTicker('codex-hud')
  // 主窗口收进托盘时挂件仍可见，本地用量不随主窗口可见性或联网开关停更。
  if (!usageTimer) usageTimer = setInterval(() => { void refreshHudUsage() }, USAGE_REFRESH_MS)
  void refreshQuotasOnEnter().then(() => pushState())
  void refreshHudUsage()
}

async function ensureHudData(): Promise<void> {
  if (!dataActive) return
  await Promise.all([showsCodex() && ensureCodexHudData(), showsAgy() && ensureAgyHudData()])
}

async function showHud(): Promise<void> {
  hudWanted = true
  dataTask = ensureHudData()
  let created: boolean
  try {
    created = await invoke<boolean>('desko_hud_show')
  } catch (e) {
    hudWanted = false
    stopUsageRefresh()
    stopAgyRefresh()
    releaseQuotaTicker('codex-hud')
    useToastStore().showToast(`桌面挂件窗口创建失败：${errText(e)}`, 'error')
    return
  }
  if (!active || !hudEnabled.value || !activeHudSource.value) {
    await hideHud(true)
    return
  }
  hudReady = hudReady || !created
  if (!created) {
    await dataTask.catch(() => {})
    await pushState(true)
  }
  if (!dataActive) void startLockedRefresh()
}

async function hideHud(force = false): Promise<void> {
  stopLockedRefresh()
  stopUsageRefresh()
  stopAgyRefresh()
  releaseQuotaTicker('codex-hud')
  if (!hudWanted && !force) return
  hudWanted = false
  hudReady = false
  try {
    await invoke('desko_hud_hide')
    await invoke('desko_hud_destroy')
  } catch {
    /* 窗口可能已经被关闭手势销毁；设置里重新打开会再建 */
  }
}

function syncHudWindow(): Promise<void> {
  // Native hide/destroy/show must finish in order. A slow destroy from a
  // previous toggle must not remove the window just enabled by the next one.
  const task = windowSync.catch(() => {}).then(async () => {
    if (!active) return
    const want = hudEnabled.value && activeHudSource.value && isTauriRuntime()
    if (!want) await hideHud(true)
    else if (!hudWanted) await showHud()
  })
  windowSync = task
  return task
}

async function onHudReady(): Promise<void> {
  if (!active || !hudWanted) return
  hudReady = true
  if (dataTask) await dataTask.catch(() => {})
  await pushState(true)
  if (!dataActive) void startLockedRefresh()
}

/** 锁定态只接收后台的实时聚合读数。 */
export function suspendCodexHudData(): void {
  if (dataActive) lockedAgyDistro = agySnapshot.value.distro
  dataActive = false
  stopUsageRefresh()
  stopAgyRefresh()
  releaseQuotaTicker('codex-hud')
  void pushState()
  void startLockedRefresh()
}

async function closeFromHud(): Promise<void> {
  stopLockedRefresh()
  stopUsageRefresh()
  stopAgyRefresh()
  hudRevision++
  hudEnabled.value = false
  try {
    await settingsApi.setSetting(KEY_HUD_ENABLED, 'false')
  } catch (e) {
    useToastStore().showToast(`挂件已隐藏，但设置未保存：${errText(e)}`, 'error')
  }
}

/** 托盘勾选态与模块启用、挂件显示设置保持一致。 */
async function syncTrayItem(): Promise<void> {
  try {
    await invoke('desko_hud_set_tray', { checked: hudEnabled.value && !!activeHudSource.value })
  } catch {
    /* 托盘还没建起来时命令会报错，下一次开关变化会再报 */
  }
}

async function toggleHudFromTray(): Promise<void> {
  try {
    await saveHudEnabled(!hudEnabled.value)
  } catch (e) {
    useToastStore().showToast(`桌面挂件开关未保存：${errText(e)}`, 'error')
  }
}

export async function activateCodexHudBridge(unlocked = true): Promise<void> {
  if (!isTauriRuntime()) return
  dataActive = unlocked
  if (unlocked) {
    stopLockedRefresh()
    lockedAgyDistro = undefined
  }
  if (active) {
    await bridgeReady
    if (!active) return
    await syncHudWindow()
    if (hudWanted && unlocked) await ensureHudData()
    await pushState()
    return
  }
  active = true
  bridgeReady = initializeHudBridge()
  try {
    await bridgeReady
  } finally {
    bridgeReady = null
  }
  await syncHudWindow()
}

async function initializeHudBridge(): Promise<void> {
  await loadHudSettings()
  await syncTrayItem()
  unlisten = [
    await listen('codex-hud:ready', () => { void onHudReady() }),
    await listen('codex-hud:request-close', () => { void closeFromHud() }),
    await listen<HudSource | null>('codex-hud:open', (event) => {
      const source = event?.payload
      if (source === 'antigravity' && showsAgy()) hudOpenHandler?.('antigravity')
      else if (showsCodex()) hudOpenHandler?.('codex')
      else if (showsAgy()) hudOpenHandler?.('antigravity')
    }),
    await listen('codex-hud:open-settings', () => requestOpenSettingsTab('hud')),
    await listen('codex-hud:refresh', () => { void refreshFromHud() }),
    await listen('tray-hud-toggle', () => { void toggleHudFromTray() }),
  ]
  window.addEventListener('focus', refreshOnResume)
  document.addEventListener('visibilitychange', refreshOnResume)
  stopWantWatch = watch(
    [hudEnabled, activeHudSource],
    ([enabled, source], [, previousSource]) => {
      if (source !== previousSource) {
        if (!dataActive) stopLockedRefresh()
        if (!showsCodex()) {
          stopUsageRefresh()
          if (previousSource === 'codex' || previousSource === 'both') releaseQuotaTicker('codex-hud')
        }
        if (!showsAgy()) {
          stopAgyRefresh()
          lockedAgyDistro = undefined
        }
        if (enabled && source && hudWanted) {
          dataTask = ensureHudData()
          if (!dataActive) void startLockedRefresh()
          void pushState()
        }
      }
      void syncTrayItem()
      void syncHudWindow()
    },
  )
  unlisten.push(watch(agyAccountsRevision, () => { void refreshAgyHud(false) }))
  stopStateWatch = watch(
    [accounts, currentId, usageToday, hudSkin, hudAmbient, hudPinned,
      () => appearance.theme, () => appearance.accent, () => appearance.backgroundAtmosphere],
    () => { void pushState() },
    { deep: true },
  )
}

export async function deactivateCodexHudBridge(): Promise<void> {
  if (!active) return
  active = false
  dataActive = false
  stopLockedRefresh()
  stopUsageRefresh()
  stopAgyRefresh()
  lockedAgyDistro = undefined
  window.removeEventListener('focus', refreshOnResume)
  document.removeEventListener('visibilitychange', refreshOnResume)
  stopWantWatch?.()
  stopWantWatch = null
  stopStateWatch?.()
  stopStateWatch = null
  unlisten.forEach((stop) => stop())
  unlisten = []
  releaseQuotaTicker('codex-hud')
  hudWanted = false
  dataTask = null
  if (isTauriRuntime()) {
    windowSync = windowSync.catch(() => {}).then(async () => {
      try { await invoke('desko_hud_hide') } catch { /* 锁定收尾不能卡在窗口命令上 */ }
    })
    await windowSync
  }
}
