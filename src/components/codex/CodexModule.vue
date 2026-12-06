<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref, shallowRef, useId, watch, watchEffect } from 'vue'
import type { UnlistenFn } from '@tauri-apps/api/event'
import { listen } from '../../services/events'
import { writeClipboardText } from '../../utils/clipboard'
import { codexApi, type CodexAccount } from '../../services/api/codex'
import { errText } from '../../services/api/backup'
import {
  accounts,
  currentId,
  loaded,
  accountsError,
  accountsBusy,
  busyId,
  switchingId,
  switchStep,
  applySwitchProgress,
  batchDeleteDialogOpen,
  batchDeleteJob,
  sessions,
  sessionTotalCount,
  sessionsBusy,
  sessionQuery,
  sessionSearchMode,
  reloadSessions,
  loadRecycled,
  loadTrash,
  loadUsage,
  getUsageWeekBuckets,
  recycledAccounts,
  recycledBusy,
  recycledLoaded,
  setUsageRange,
  startBatchDelete,
  trashBusy,
  trashSessions,
  usageBusy,
  usageRange,
  usageReport,
  usageHistoryEmpty,
  usageError,
  usageReportRange,
  usageUpdatedAt,
  type UsageRange,
  type SwitchProgress,
  refreshAccounts,
  refreshQuotas,
  refreshQuotasOnEnter,
  runOn,
  loadQuotaSettings,
  loadWslAssignment,
  wslAssignment,
  acquireQuotaTicker,
  quotaTrendSamples,
  releaseQuotaTicker,
  codexAccountsViewRequests,
  syncDeleteTicker,
} from '../../services/codexState'
import { useToastStore } from '../../stores/toast'
import { useConfirmStore } from '../../stores/confirm'
import AppIcon from '../shared/AppIcon.vue'
import CreateAction from '../shared/CreateAction.vue'
import OptionSelect from '../shared/OptionSelect.vue'
import {
  filterCodexAccounts,
  codexNeedsAttention,
  codexQuotaRemaining,
  codexSubscriptionEnd,
  codexSubscriptionExpired,
  type CodexAccountAuthFilter,
  type CodexAccountStatusFilter,
  type CodexAccountSort,
} from '../../utils/codexAccounts'
import { hiddenCount, prune } from '../../utils/selection'
import PopoverMenu from '../shared/PopoverMenu.vue'
import CodexAuthDialog from './CodexAuthDialog.vue'
import CodexBatchDeleteDialog from './CodexBatchDeleteDialog.vue'
import CodexEditDialog from './CodexEditDialog.vue'
import CodexSessionsPanel from './CodexSessionsPanel.vue'
import CodexTrashPanel from './CodexTrashPanel.vue'
import CodexUsagePanel from './CodexUsagePanel.vue'
import CodexSwitchDialog from './CodexSwitchDialog.vue'
import CodexWslAssignDialog from './CodexWslAssignDialog.vue'
import { isWebRuntime } from '../../services/runtime'
import CodexPlanBadge from './CodexPlanBadge.vue'
import CodexQuotaPanel from './CodexQuotaPanel.vue'
import ResetCreditDialog from './ResetCreditDialog.vue'
import { usePageHeadStore } from '../../stores/pageHead'
import { usePageActive } from '../../composables/usePageActive'
import { usePageAutoRefresh } from '../../composables/usePageAutoRefresh'
import { useWorkspaceLayout, workspaceToolbarTarget } from '../layout/workspaceLayout'
import { codexPlan } from '../../utils/codexPlan'
import { codexCredits, codexQuotaTrendReadings } from '../../utils/codexQuota'
import { usagePosterData, type UsagePosterData } from '../../utils/codexUsagePoster'

const CodexUsageShareDialog = defineAsyncComponent(() => import('./CodexUsageShareDialog.vue'))

const pageActive = usePageActive()
const workspaceLayout = useWorkspaceLayout()
const toastStore = useToastStore()
const confirmStore = useConfirmStore()

/** 同一份官方数据的四档视图：账号（desko 的档案）、会话（官方目录）、回收站（desko 留底）、用量（现扫官方 rollout） */
const view = ref<'accounts' | 'sessions' | 'usage' | 'trash'>('accounts')
const poster = shallowRef<UsagePosterData | null>(null)
const showUsageShare = computed(() => !!usageReport.value && !usageHistoryEmpty.value)
const canShareUsage = computed(() => showUsageShare.value && usageUpdatedAt.value != null && usageReportRange.value === usageRange.value)
function shareUsage() {
  if (!canShareUsage.value) return
  const updatedAt = usageUpdatedAt.value!
  poster.value = usagePosterData(usageReport.value!, usageReportRange.value, updatedAt, getUsageWeekBuckets(updatedAt))
}
watch(pageActive, active => { if (!active) poster.value = null })
const locateSessionId = ref('')
function openUsageSession(sessionId: string) {
  sessionQuery.value = ''
  sessionSearchMode.value = 'title'
  locateSessionId.value = sessionId
  view.value = 'sessions'
}

const USAGE_RANGES: Array<{ key: UsageRange; label: string }> = [
  { key: 'today', label: '今天' },
  { key: 'week', label: '近 7 天' },
  { key: 'month', label: '近 30 天' },
  { key: 'all', label: '全部' },
]

const pickMode = ref(false)
const selected = ref<Set<string>>(new Set())
const menuAnchor = ref<HTMLElement | null>(null)
const menuAccount = ref<CodexAccount | null>(null)
const showAuth = ref(false)
/** 非空表示这轮登录是「重新授权」而不是新增 */
const reauthAccountId = ref<string | null>(null)
const editAccount = ref<CodexAccount | null>(null)
const resetAccount = ref<CodexAccount | null>(null)

const openAddAuth = () => {
  reauthAccountId.value = null
  showAuth.value = true
}

const openReauth = (a: CodexAccount) => {
  reauthAccountId.value = a.id
  showAuth.value = true
}

const isBatchMode = computed(() => pickMode.value || selected.value.size > 0)

const accountQuery = ref('')
const accountAuth = ref<CodexAccountAuthFilter>('all')
const accountStatus = ref<CodexAccountStatusFilter>('all')
const accountTag = ref('')
const accountSort = ref<CodexAccountSort>('default')
const showAccountFilters = computed(() => accounts.value.length > 1)
/** 空用量不摆统计窗口；已经换了档或有错要复核时留着。 */
const showUsageRanges = computed(() => !usageHistoryEmpty.value && (!!usageReport.value?.totals.fileCount || !!usageError.value || usageRange.value !== 'today'))
const visibleAccounts = computed(() => filterCodexAccounts(accounts.value, {
  query: accountQuery.value, auth: accountAuth.value, status: accountStatus.value,
  tag: accountTag.value, sort: accountSort.value,
}))
const previewAccountId = ref<string | null>(null)
const previewAccount = computed(() => {
  const options = visibleAccounts.value
  return options.find(account => account.id === previewAccountId.value)
    ?? options.find(account => account.id === currentId.value)
    ?? options[0]
})
const previewReading = computed(() => {
  if (!previewAccount.value) return null
  const readings = codexQuotaTrendReadings(previewAccount.value)
  return readings.find(reading => reading.key === 'hourly:5 小时额度') ?? readings[0] ?? null
})
const quotaGradientId = useId()
const previewSamples = computed(() =>
  quotaTrendSamples.value.get(previewAccount.value?.id ?? '')?.get(previewReading.value?.key ?? '') ?? [],
)
const trendHasHistory = computed(() => previewSamples.value.length > 1)
const quotaY = (remaining: number) => 31 - .28 * remaining
const quotaTrend = computed(() => {
  if (!trendHasHistory.value) return ''
  const samples = previewSamples.value
  const times = samples.map(sample => sample.updatedAt)
  const hasRealTime = times.every((ts): ts is number => typeof ts === 'number' && Number.isFinite(ts))
  const minTs = hasRealTime ? Math.min(...times) : 0
  const span = hasRealTime ? Math.max(...times) - minTs : 0
  return samples
    .map((sample, i) => {
      const x = span > 0 && sample.updatedAt !== null
        ? ((sample.updatedAt - minTs) / span) * 148
        : i * 148 / (samples.length - 1)
      return `${x.toFixed(1)},${quotaY(sample.remaining)}`
    })
    .join(' ')
})
const quotaTrendLabel = computed(() => {
  const reading = previewReading.value
  if (!reading) return ''
  if (!trendHasHistory.value) return `${reading.label} ${reading.percentage}% · 首次读数，等待后续刷新`
  const start = previewSamples.value[0].remaining
  return `近期 ${reading.label}趋势：${start}% → ${reading.percentage}%`
})
const previewTone = computed(() => {
  const remaining = previewReading.value?.percentage ?? (previewAccount.value ? codexQuotaRemaining(previewAccount.value) : null)
  if (previewAccount.value?.requires_reauth || remaining === 0) return 'low'
  return remaining !== null && remaining <= 20 ? 'mid' : ''
})
const quotaNow = ref(Date.now())
let quotaClock: ReturnType<typeof setInterval> | undefined
watch(() => view.value === 'accounts' && pageActive.value, active => {
  clearInterval(quotaClock)
  if (active) {
    quotaNow.value = Date.now()
    quotaClock = setInterval(() => { quotaNow.value = Date.now() }, 1000)
  }
}, { immediate: true })
onUnmounted(() => clearInterval(quotaClock))
watch(currentId, () => { previewAccountId.value = null })
const accountTags = computed(() => [...new Set(accounts.value.flatMap(a => a.tags ?? []))].sort())
const tagOptions = computed(() => [
  { value: '', label: '全部标签' }, ...accountTags.value.map(tag => ({ value: tag, label: `#${tag}` })),
])
const sortOptions: { value: CodexAccountSort; label: string; short: string }[] = [
  { value: 'default', label: '默认排序', short: '默认' },
  { value: 'quota', label: '可用配额优先', short: '可用配额' },
  { value: 'recent', label: '最近使用优先', short: '最近使用' },
  { value: 'name', label: '按名称排序', short: '名称' },
]
const sortLabel = computed(() => sortOptions.find(option => option.value === accountSort.value)?.short ?? '默认')
const accountFiltersAnchor = ref<HTMLElement | null>(null)
function closeAccountFiltersMenu(restoreFocus = false) {
  if (restoreFocus) accountFiltersAnchor.value?.focus()
  accountFiltersAnchor.value = null
}
const attentionCount = computed(() => accounts.value.filter(codexNeedsAttention).length)
const lowQuotaCount = computed(() => accounts.value.filter(a => {
  const rem = codexQuotaRemaining(a)
  return rem !== null && rem <= 20
}).length)
const expiredCount = computed(() => accounts.value.filter(a => codexSubscriptionExpired(a)).length)
const showDesktopQuickBar = computed(() => workspaceLayout && showAccountFilters.value)
watch([view, showDesktopQuickBar, pageActive], () => closeAccountFiltersMenu())
const accountFiltersActive = computed(() => !!accountQuery.value || accountAuth.value !== 'all' || accountStatus.value !== 'all' || !!accountTag.value)
/** V：此刻排在账号列表里的 id。批量钮的范围就是它；K 只用于披露。 */
const visibleAccountIds = computed(() => visibleAccounts.value.map(a => a.id))
const hiddenSelected = computed(() => hiddenCount(selected.value, visibleAccountIds.value))
/** 藏起来的条数：>0 才说一句，量词按 Codex 的「个」 */
const offScreenSentence = (ids: readonly string[]) => {
  const k = hiddenCount(new Set(ids), visibleAccountIds.value)
  return k > 0 ? `其中 ${k} 个不在当前筛选结果里。` : ''
}

// 账号删掉或回收后，残 id 不能混进下一次批量入参；筛选变化不剪枝——跨筛选攒批是有意保留的。
watch(accounts, list => {
  if (!list.length) pickMode.value = false
  const next = prune(selected.value, list.map(a => a.id))
  if (next !== selected.value) selected.value = next
}, { flush: 'post' })

function clearAccountFilters() {
  accountQuery.value = ''
  accountAuth.value = 'all'
  accountStatus.value = 'all'
  accountTag.value = ''
}

// 删到只剩一条时清掉隐藏的条件，避免剩余数据被挡住。
watch(showAccountFilters, show => { if (!show) clearAccountFilters() })
watch(sessionTotalCount, (count, previous) => {
  if (count <= 1 && previous > count) sessionQuery.value = ''
})

const initial = (a: CodexAccount) => {
  const words = a.email.split('@')[0].split(/[._+-]+/).filter(Boolean)
  return (words.length > 1 ? words.slice(0, 2).map(word => word[0]).join('') : words[0]?.slice(0, 2) || '?').toUpperCase()
}
const picked = (id: string) => selected.value.has(id)

const pad = (n: number) => String(n).padStart(2, '0')
const clockOf = (ms: number) => {
  const d = new Date(ms)
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}
const dateTimeOf = (ms: number) => {
  const d = new Date(ms)
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}

function recentAccountUse(seconds: number) {
  if (seconds <= 0) return '—'
  const ms = seconds * 1000
  const elapsed = quotaNow.value - ms
  if (elapsed < 0) return clockOf(ms)
  const minutes = Math.floor(elapsed / 60_000)
  if (minutes < 1) return '刚刚'
  if (minutes < 60) return `${minutes} 分钟前`
  const days = (calendarDay(quotaNow.value) - calendarDay(ms)) / 86_400_000
  if (days === 0) return `${Math.floor(minutes / 60)} 小时前`
  if (days === 1) return `昨天 ${clockOf(ms).slice(-5)}`
  return days <= 7 ? `${days} 天前` : clockOf(ms)
}

const quotaUpdatedLabel = (seconds: number | null | undefined) => {
  if (!seconds) return '—'
  const ms = seconds * 1000
  return calendarDay(ms) === calendarDay(quotaNow.value) ? clockOf(ms).slice(-5) : clockOf(ms)
}

const shortId = (v?: string | null) => {
  const s = (v || '').trim()
  if (!s) return ''
  return s.length > 9 ? `${s.slice(0, 8)}…` : s
}

/** Team Name：personal 或非 team 计划一律「个人账户」，team 计划退到组织 ID */
function teamName(a: CodexAccount): string {
  const structure = (a.account_structure || '').trim().toLowerCase()
  const plan = codexPlan(a).kind
  const teamLike = plan === 'team' || plan === 'business' || plan === 'enterprise'
  if (structure.includes('personal') || (!structure && !teamLike)) return '个人账户'
  return shortId(a.organization_id) || '团队账户'
}

/** 官方 id_token 根部的 auth_provider 才说明当初是用什么登进去的（Password/Google/…） */
function decodeAuthProvider(idToken?: string | null): string {
  if (!idToken) return ''
  try {
    const seg = idToken.split('.')[1]
    if (!seg) return ''
    const b64 = seg.replace(/-/g, '+').replace(/_/g, '/')
    const bin = atob(b64 + '='.repeat((4 - (b64.length % 4)) % 4))
    const json = JSON.parse(new TextDecoder().decode(Uint8Array.from(bin, (c) => c.charCodeAt(0))))
    const raw = String(json?.auth_provider ?? '').trim()
    if (!raw) return ''
    const known: Record<string, string> = {
      google: 'Google', github: 'GitHub', microsoft: 'Microsoft', apple: 'Apple', password: 'Password',
    }
    return known[raw.toLowerCase()] ?? raw
  } catch {
    return ''
  }
}

const loginWith = (a: CodexAccount) =>
  a.auth_mode === 'apikey' ? 'API Key' : decodeAuthProvider(a.tokens?.id_token) || 'OAuth'

const calendarDay = (ms: number) => {
  const date = new Date(ms)
  return Date.UTC(date.getFullYear(), date.getMonth(), date.getDate())
}
const expiryByAccount = computed(() => {
  const today = calendarDay(quotaNow.value)
  const entries = accounts.value.flatMap(account => {
    const at = codexSubscriptionEnd(account)
    if (at === null) return []
    const days = Math.abs(calendarDay(at) - today) / 86_400_000
    const date = clockOf(at).slice(0, 5)
    const expired = at <= quotaNow.value
    const past = days ? `已过期 ${days} 天` : '已过期'
    const row = expired ? past : `${date} · 剩 ${days} 天`
    const hero = expired ? `${row}（${date}）` : `${date} 到期 · 剩 ${days} 天`
    const title = expired ? `订阅已过期 · ${dateTimeOf(at)}` : `有效期至 ${dateTimeOf(at)}（剩 ${days} 天）`
    return [[account.id, { row, hero, title, at: new Date(at).toISOString(), tone: expired ? 'expired' : days <= 7 ? 'expiring' : '' }] as const]
  })
  return new Map(entries)
})
const previewExpiry = computed(() => previewAccount.value && expiryByAccount.value.get(previewAccount.value.id))
const accountRows = computed(() => visibleAccounts.value.map(account => ({
  account,
  expiry: expiryByAccount.value.get(account.id),
})))

const previewCredits = computed(() => {
  const credits = previewAccount.value && codexCredits(previewAccount.value)
  if (!credits) return { label: '—' }
  if (credits.unlimited) return { label: '不限额' }
  const format = (value: number) => value.toLocaleString('zh-CN', { maximumFractionDigits: 2 })
  const balance = credits.remaining === null ? '—' : format(credits.remaining)
  const label = credits.total === null ? balance : `${balance} / ${format(credits.total)}`
  const details = [credits.percentage !== null ? `剩余 ${credits.percentage}%` : '',
    credits.resetTime ? `重置 ${dateTimeOf(credits.resetTime * 1000)}` : ''].filter(Boolean)
  return { label, title: details.length ? details.join(' · ') : undefined }
})

/** 后端 pending 常量只有这一种取值，仍按不区分大小写读，免得上游换写法就漏 */
const pendingAuth = (a: CodexAccount) =>
  (a.authorization_status || '').trim().toLowerCase() === 'pending'

function toggleSelect(id: string) {
  const s = new Set(selected.value)
  if (s.has(id)) s.delete(id)
  else s.add(id)
  selected.value = s
}

function togglePick() {
  if (isBatchMode.value) {
    pickMode.value = false
    selected.value = new Set()
  } else {
    pickMode.value = true
  }
}

function openMenu(el: HTMLElement, a: CodexAccount) {
  menuAnchor.value = el
  menuAccount.value = a
}

function closeMenu(restoreFocus = false) {
  if (restoreFocus) menuAnchor.value?.focus({ preventScroll: true })
  menuAnchor.value = null
  menuAccount.value = null
}

function onRowClick(a: CodexAccount) {
  if (isBatchMode.value) toggleSelect(a.id)
  else previewAccountId.value = a.id
}

const switchAccount = shallowRef<CodexAccount | null>(null)
const wslAccount = shallowRef<CodexAccount | null>(null)
const hasWslTargets = computed(() => !isWebRuntime() && Boolean(wslAssignment.value?.targets.length))
const wslCurrentId = computed(() => wslAssignment.value?.consistent ? wslAssignment.value.current?.id : null)
function doSwitch(account: CodexAccount) {
  if (!busyId.value) switchAccount.value = account
}
function useInWsl(account: CodexAccount) {
  if (!busyId.value) wslAccount.value = account
  closeMenu(true)
}

async function copyEmail(a: CodexAccount) {
  try {
    await writeClipboardText(a.email)
    toastStore.showToast('邮箱已复制')
  } catch {
    toastStore.showToast('复制失败', 'error')
  }
}

function exportJson(ids: string[]) {
  if (!ids.length) return
  const selectedIds = [...ids]
  const scope = offScreenSentence(selectedIds)
  confirmStore.showConfirm(
    '导出账号凭据',
    `将 ${selectedIds.length} 个账号的凭据保存为 JSON 文件，可能含令牌、API Key 和私密资料。请妥善保管。${scope}继续导出？`,
    async () => {
      if (!active) return
      try {
        let filename = 'codex-accounts.json'
        if (selectedIds.length === 1) {
          const [id] = selectedIds
          const account = accounts.value.find(account => account.id === id)
          const email = account?.email.trim()
          const label = email || account?.account_name?.trim() || id
          const duplicateEmail = email && accounts.value.some(other =>
            other.id !== id && other.email.trim().toLowerCase() === email.toLowerCase())
          const suffix = duplicateEmail ? `-${id.slice(-8)}` : ''
          const safeLabel = label.replace(/[<>:"/\\|?*\u0000-\u001f\u007f-\u009f]/g, '-')
          const name = [...safeLabel].slice(0, 56).join('').replace(/[. ]+$/, '')
          filename = `codex-account-${name || id}${suffix}.json`
        }
        const web = isWebRuntime()
        const path = web ? null : await (await import('@tauri-apps/plugin-dialog')).save({
          defaultPath: filename,
          filters: [{ name: 'JSON 文件', extensions: ['json'] }],
        })
        if (!active || (!web && !path)) return
        const json = await codexApi.exportJson(selectedIds)
        if (!active) return
        if (path) {
          const { writeFile } = await import('@tauri-apps/plugin-fs')
          if (!active) return
          await writeFile(path, new TextEncoder().encode(json))
        } else {
          const url = URL.createObjectURL(new Blob([json], { type: 'application/json' }))
          const link = document.createElement('a')
          link.href = url
          link.download = filename
          document.body.append(link)
          link.click()
          link.remove()
          setTimeout(() => URL.revokeObjectURL(url), 60_000)
        }
        if (active) toastStore.showToast(web ? '账号 JSON 已开始下载' : `已保存 ${selectedIds.length} 个账号的 JSON`)
      } catch (e) {
        if (active) toastStore.showToast(errText(e), 'error')
      }
    },
  )
}

/** 详情刷新分两条路：OAuth 走订阅接口拿档位与到期，API Key 账号后端会直接拒订阅，只走 profile */
const refreshDetail = (a: CodexAccount) =>
  a.auth_mode === 'apikey' ? codexApi.refreshProfile(a.id) : codexApi.refreshSubscription(a.id)
const refreshDetailLabel = (a: CodexAccount) =>
  a.auth_mode === 'apikey' ? '刷新账号信息' : '刷新订阅信息'

function askResetCredit(a: CodexAccount) {
  // 额度重置一按即扣且不可撤销，先开弹窗把可用次数与明细摆出来看清楚
  resetAccount.value = a
}

function askRefreshTokens(a: CodexAccount) {
  confirmStore.showConfirm(
    '强制刷新令牌',
    `为「${a.email}」获取新令牌并更新已保存的凭据？`,
    () => void runOn(a.id, () => codexApi.forceRefreshTokens(a.id), '令牌已刷新'),
  )
}

function askDelete(a: CodexAccount) {
  confirmStore.showConfirm(
    '删除账号',
    `将 ${a.email} 移入回收站？可恢复，当前 Codex 登录不受影响。`,
    async () => {
      await runOn(a.id, () => codexApi.remove(a.id), '已移进回收站')
      recycledLoaded.value = false
    },
  )
}

function askBatchDelete() {
  const ids = Array.from(selected.value)
  if (!ids.length) return
  const scope = offScreenSentence(ids)
  confirmStore.showConfirm(
    '删除账号',
    `将选中的 ${ids.length} 个账号移入回收站？${scope}可恢复，当前 Codex 登录不受影响。删除过程可暂停。`,
    async () => {
      // 单选与批量共用同一句话术，走的是同一套「先留底再移走」
      selected.value = new Set()
      pickMode.value = false
      recycledLoaded.value = false
      await startBatchDelete(ids)
    },
  )
}

/** dock 上那条作业入口的文案：completed 含失败，所以只有跑完才敢说条数 */
const deleteJobLabel = computed(() => {
  const j = batchDeleteJob.value
  if (!j) return ''
  if (j.status === 'running') return `删除中 ${j.completed} / ${j.total}`
  if (j.status === 'paused') return `删除已暂停 ${j.completed} / ${j.total}`
  if (j.status === 'failed') return `删除结束 · ${j.failed} 条失败`
  return `删除完成 ${j.total} 条`
})

/** 回收站这一档的刷新：两份留底各自一次本地扫描，一起重读 */
function reloadTrashBin() {
  void loadRecycled()
  void loadTrash()
}

let unlisten: UnlistenFn[] = []
let active = true

async function refreshOnEnter() {
  // 自动刷新的间隔与阈值先落进 state，定时器才能按上一次的选择起
  await loadQuotaSettings()
  if (!active || !pageActive.value) return
  if (view.value === 'accounts') void loadWslAssignment()
  syncDeleteTicker()
  void refreshAccounts({ silent: loaded.value }).then(() => {
    if (!active || !pageActive.value) return
    acquireQuotaTicker('codex-page')
    void refreshQuotasOnEnter()
  })
}

usePageAutoRefresh(async () => {
  await Promise.all([refreshAccounts({ silent: true }), loadWslAssignment()])
}, () => view.value !== 'accounts' || accountsBusy.value || !!busyId.value)

function refreshOnResume() {
  if (document.visibilityState !== 'hidden' && pageActive.value) void refreshOnEnter()
}

onMounted(async () => {
  window.addEventListener('focus', refreshOnResume)
  document.addEventListener('visibilitychange', refreshOnResume)
  await refreshOnEnter()
  const stop = await listen<SwitchProgress>('codex:switch-progress', (e) => applySwitchProgress(e.payload))
  if (active) unlisten.push(stop)
  else stop()
})

watch(pageActive, visible => {
  if (visible) void refreshOnEnter()
  else releaseQuotaTicker('codex-page')
})

watch(view, value => { if (value === 'accounts' && pageActive.value) void refreshOnEnter() })

watch(codexAccountsViewRequests, () => {
  view.value = 'accounts'
})

onUnmounted(() => {
  active = false
  window.removeEventListener('focus', refreshOnResume)
  document.removeEventListener('visibilitychange', refreshOnResume)
  unlisten.forEach((f) => f())
  releaseQuotaTicker('codex-page')
})

const pageHead = usePageHeadStore()
watchEffect(() => {
  if (!pageActive.value) return
  if (view.value === 'accounts') {
    pageHead.setHead('Codex', accounts.value.length ? `${accounts.value.length} 个` : '')
  } else if (view.value === 'sessions') {
    pageHead.setHead('Codex 会话', sessionTotalCount.value ? `${sessions.value.length} 条` : '')
  } else if (view.value === 'usage') {
    const count = usageReport.value?.totals.requestCount ?? 0
    pageHead.setHead('Codex 用量', count ? `${count} 次请求` : '')
  } else {
    const accountCount = recycledAccounts.value.length
    const sessionCount = trashSessions.value.length
    pageHead.setHead('Codex 回收站', accountCount || sessionCount ? `${accountCount} 个账号 · ${sessionCount} 条会话` : '')
  }
})
</script>

<template>
  <div class="content-inner codex-content">
    <Teleport :to="workspaceToolbarTarget" :disabled="!workspaceLayout || !pageActive" defer>
      <span v-if="!workspaceLayout" class="stage-title">Codex</span>
      <nav class="cx-tabs seg" :class="{ 'cx-header-tabs': workspaceLayout }" aria-label="Codex 视图">
        <button class="cx-tab" :class="{ active: view === 'accounts' }" :aria-pressed="view === 'accounts'" type="button" @click="view = 'accounts'">
          账号
        </button>
        <button class="cx-tab" :class="{ active: view === 'sessions' }" :aria-pressed="view === 'sessions'" type="button" @click="view = 'sessions'">
          会话
        </button>
        <button class="cx-tab" :class="{ active: view === 'usage' }" :aria-pressed="view === 'usage'" type="button" @click="view = 'usage'">
          用量
        </button>
        <button class="cx-tab" :class="{ active: view === 'trash' }" :aria-pressed="view === 'trash'" type="button" @click="view = 'trash'">
          回收站
        </button>
      </nav>
    </Teleport>

    <Teleport :to="workspaceToolbarTarget" :disabled="!workspaceLayout || !pageActive" defer>
      <div class="cx-band-controls bar-r">
        <div v-if="view === 'accounts'" id="codex-view-filters" class="search-box acc-search-box">
          <span class="search-icon"><AppIcon name="search" :size="15" /></span>
          <input v-model="accountQuery" type="text" placeholder="搜索邮箱、名称、标签…" aria-label="搜索 Codex 账号" />
          <button v-if="accountQuery" class="search-clear" type="button" aria-label="清除账号搜索" @click="accountQuery = ''"><AppIcon name="x" :size="13" /></button>
        </div>

        <div v-if="view === 'accounts'" class="page-actions">
          <button class="btn-secondary bar-btn cx-compact-action" :disabled="!visibleAccounts.length && !isBatchMode" type="button" :title="isBatchMode ? '退出选择' : '选择'" :aria-label="isBatchMode ? '退出选择' : '选择'" @click="togglePick">
            <span class="cx-action-label">{{ isBatchMode ? '完成' : '选择' }}</span>
          </button>
          <button class="btn-secondary bar-btn cx-compact-action" :disabled="!accounts.length || accountsBusy" type="button" title="刷新配额" aria-label="刷新配额" @click="refreshQuotas(accounts.map((a) => a.id))">
            <span class="cx-action-label">刷新配额</span>
          </button>
          <CreateAction class="add-btn" label="添加账号" :disabled="!loaded" @click="openAddAuth" />
        </div>

        <template v-else-if="view === 'sessions'">
          <div class="session-search-group">
            <div class="search-box session-search-box">
              <span class="search-icon">
                <AppIcon name="search" :size="13" />
              </span>
              <input
                v-model="sessionQuery"
                type="text"
                :placeholder="sessionSearchMode === 'title' ? '搜索会话标题…' : '搜索会话正文…'"
                :aria-label="sessionSearchMode === 'title' ? '搜索会话标题' : '搜索会话正文'"
                @keydown.esc="sessionQuery ? sessionQuery = '' : undefined"
              />
              <button v-if="sessionQuery" class="search-clear" type="button" title="清除搜索" @click="sessionQuery = ''">
                <AppIcon name="x" :size="13" />
              </button>
              <button class="session-search-mode chip" type="button"
                :aria-label="sessionSearchMode === 'title' ? '当前按标题搜索，切换至正文' : '当前按正文搜索，切换至标题'" title="切换搜索范围：标题 / 正文"
                @click="sessionSearchMode = sessionSearchMode === 'title' ? 'content' : 'title'">
                {{ sessionSearchMode === 'title' ? '标题' : '正文' }}
              </button>
            </div>
          </div>
        <div class="page-actions">
          <button class="btn-secondary bar-btn cx-refresh" type="button" aria-label="刷新" title="每 30 秒自动刷新" :disabled="sessionsBusy" @click="reloadSessions()">
            <AppIcon name="refresh" :size="13" />
            <span class="cx-action-label">刷新</span>
          </button>
        </div>
        </template>

        <template v-else-if="view === 'usage'">
          <div class="page-actions usage-actions">
            <button class="btn-secondary bar-btn cx-refresh" type="button" aria-label="重新统计" title="每 30 秒自动刷新" :disabled="usageBusy" @click="loadUsage()">
              <AppIcon name="refresh" :size="13" />
              <span class="cx-action-label">重新统计</span>
            </button>
            <button class="btn-primary bar-btn" type="button" title="分享图片" aria-label="分享" :disabled="!canShareUsage" @click="shareUsage">
              <AppIcon name="image" :size="13" /><span class="cx-action-label">分享图片</span>
            </button>
          </div>
        </template>

        <div v-else class="page-actions">
          <button class="btn-secondary bar-btn cx-refresh" type="button" aria-label="刷新" :disabled="trashBusy || recycledBusy" @click="reloadTrashBin">
            <AppIcon name="refresh" :size="13" />
            <span class="cx-action-label">刷新</span>
          </button>
        </div>
      </div>
    </Teleport>

    <div v-if="!loaded" class="rcard-list" aria-hidden="true">
      <div class="rcard rcard-row acc-sk" v-for="n in 3" :key="n">
        <span class="skeleton-block"></span>
        <span class="skeleton-line w40"></span>
      </div>
    </div>

    <template v-else>
      <CodexSessionsPanel v-if="view === 'sessions'" :locate-session-id="locateSessionId" @located="locateSessionId = ''" />
      <CodexUsagePanel v-else-if="view === 'usage'" @open-session="openUsageSession">
        <template #ranges>
          <nav v-if="showUsageRanges" class="usage-ranges seg" aria-label="统计窗口">
            <button
              v-for="option in USAGE_RANGES"
              :key="option.key"
              class="seg-btn"
              :class="{ on: usageRange === option.key }"
              :aria-pressed="usageRange === option.key"
              type="button"
              @click="setUsageRange(option.key)"
            >
              {{ option.label }}
            </button>
          </nav>
        </template>
      </CodexUsagePanel>
      <CodexTrashPanel v-else-if="view === 'trash'" />

      <p v-if="view === 'accounts' && switchStep" class="switch-line">
        <AppIcon name="refresh" :size="12" />
        {{ switchStep }}
      </p>

      <div v-if="view === 'accounts' && accounts.length && ((!workspaceLayout && showAccountFilters) || showDesktopQuickBar || (!workspaceLayout && (accountFiltersActive || attentionCount)))" class="account-filters" :class="{ 'cx-quick-bar': workspaceLayout }">
        <template v-if="showDesktopQuickBar">
          <div class="cx-quick-pills" role="group" aria-label="快捷筛选">
            <button type="button" class="cx-pill" :aria-pressed="accountStatus === 'all'" :class="{ on: accountStatus === 'all' }" @click="accountStatus = 'all'">
              全部 <span class="cx-pill-num">{{ accounts.length }}</span>
            </button>
            <button type="button" :aria-pressed="accountStatus === 'attention'" class="cx-pill" :class="{ on: accountStatus === 'attention' }" @click="accountStatus = accountStatus === 'attention' ? 'all' : 'attention'">
              需处理 <span class="cx-pill-num">{{ attentionCount }}</span>
            </button>
            <button type="button" :aria-pressed="accountStatus === 'low'" class="cx-pill" :class="{ on: accountStatus === 'low' }" @click="accountStatus = accountStatus === 'low' ? 'all' : 'low'">
              低配额 <span class="cx-pill-num">{{ lowQuotaCount }}</span>
            </button>
            <button type="button" :aria-pressed="accountStatus === 'expired'" class="cx-pill" :class="{ on: accountStatus === 'expired' }" @click="accountStatus = accountStatus === 'expired' ? 'all' : 'expired'">
              已过期 <span class="cx-pill-num">{{ expiredCount }}</span>
            </button>
            <button v-if="accountFiltersActive" type="button" class="filter-reset" @click="clearAccountFilters">清除筛选</button>
          </div>
          <span v-if="accountFiltersActive" class="cx-filter-count" role="status">{{ visibleAccounts.length }} / {{ accounts.length }} 个账号</span>
          <button class="cx-pill cx-quick-sort" type="button" aria-label="账号排序" aria-haspopup="menu"
            :aria-expanded="!!accountFiltersAnchor" :title="accountTag ? `标签 #${accountTag}` : '排序与标签筛选'"
            @click="accountFiltersAnchor = accountFiltersAnchor ? null : $event.currentTarget as HTMLElement">
            排序：{{ sortLabel }}<AppIcon name="chevDown" :size="10" />
          </button>
          <PopoverMenu v-if="accountFiltersAnchor" :anchor="accountFiltersAnchor" :width="200" panel-class="codex-account-filters-menu"
            aria-label="账号排序与标签" @close="closeAccountFiltersMenu(true)">
            <div role="group" aria-label="排序">
              <button v-for="option in sortOptions" :key="option.value" class="pop-item cx-sort-option" type="button"
                role="menuitemradio" :aria-checked="accountSort === option.value"
                @click="accountSort = option.value; closeAccountFiltersMenu(true)">
                <span>{{ option.label }}</span><AppIcon v-if="accountSort === option.value" name="check" :size="12" />
              </button>
            </div>
            <template v-if="accountTags.length">
              <span class="pop-sep"></span>
              <div role="group" aria-label="账号标签">
                <div class="cx-filter-menu-heading" aria-hidden="true">标签筛选</div>
                <button v-for="option in tagOptions" :key="option.value" class="pop-item cx-sort-option" type="button"
                  role="menuitemradio" :aria-checked="accountTag === option.value" :title="option.label"
                  @click="accountTag = option.value; closeAccountFiltersMenu(true)">
                  <span>{{ option.label }}</span><AppIcon v-if="accountTag === option.value" name="check" :size="12" />
                </button>
              </div>
            </template>
          </PopoverMenu>
        </template>
        <template v-else-if="!workspaceLayout && showAccountFilters">
          <OptionSelect :model-value="accountAuth" aria-label="账号类型" :options="[
            { value: 'all', label: '全部类型' }, { value: 'oauth', label: 'OAuth' }, { value: 'apikey', label: 'API Key' },
          ]" @update:model-value="accountAuth = String($event) as CodexAccountAuthFilter" />
          <OptionSelect :model-value="accountStatus" aria-label="账号状态" :options="[
            { value: 'all', label: '全部状态' }, { value: 'attention', label: '需处理' },
            { value: 'low', label: '低配额 ≤20%' }, { value: 'expired', label: '订阅已过期' },
          ]" @update:model-value="accountStatus = String($event) as CodexAccountStatusFilter" />
          <OptionSelect v-if="accountTags.length" :model-value="accountTag" aria-label="账号标签" :options="tagOptions" @update:model-value="accountTag = String($event)" />
          <OptionSelect :model-value="accountSort" aria-label="账号排序" :options="sortOptions" @update:model-value="accountSort = String($event) as CodexAccountSort" />
        </template>
        <p v-if="!workspaceLayout && (accountFiltersActive || attentionCount)" class="account-summary">
          <span v-if="accountFiltersActive">{{ visibleAccounts.length }} / {{ accounts.length }} 个账号</span>
          <span v-if="attentionCount">{{ accountFiltersActive ? '· ' : '' }}{{ attentionCount }} 个需处理</span>
          <button v-if="accountFiltersActive" type="button" class="filter-reset" @click="clearAccountFilters">清除筛选</button>
        </p>
      </div>

      <div v-if="view === 'accounts' && !accounts.length" class="empty-state module-empty-state">
        <div class="empty-icon"><AppIcon name="navCodex" :size="24" /></div>
        <div class="empty-title">{{ accountsError ? '无法加载 Codex 账号' : '还没有 Codex 账号' }}</div>
        <div class="empty-desc">{{ accountsError || '登录或导入已有凭据，集中管理账号与配额。' }}</div>
        <div class="empty-actions">
          <button v-if="accountsError" class="btn-secondary" type="button" @click="refreshAccounts()">重试</button>
          <button v-else class="btn-primary" type="button" @click="openAddAuth"><AppIcon name="plus" :size="14" />添加第一个账号</button>
        </div>
      </div>

      <div v-else-if="view === 'accounts' && !visibleAccounts.length" class="empty-state module-empty-state" :class="{ 'is-filter': accountFiltersActive }">
        <div class="empty-icon"><AppIcon name="searchEmpty" :size="24" /></div>
        <div class="empty-title">没有匹配的账号</div>
        <p class="empty-desc">调整搜索或筛选条件，查看其他账号。</p>
        <button class="action-btn" type="button" @click="clearAccountFilters">清除筛选</button>
      </div>

      <template v-else-if="view === 'accounts'">
        <section v-if="previewAccount" class="cx-account-hero hero-deck" aria-label="实时额度仪表">
          <div class="hero-top">
            <div class="cx-hero-identity">
              <div class="cx-hero-status" :class="previewTone">
                {{ previewAccount.id === currentId ? '当前激活账号' : '预览账号' }}{{ previewAccount.id === wslCurrentId ? ' · WSL 使用中' : '' }}{{ previewAccount.requires_reauth ? ' · 需重新登录' : '' }}
              </div>
              <h2 :title="previewAccount.email">{{ previewAccount.email || previewAccount.account_name }}</h2>
              <div class="cx-hero-description">
                <CodexPlanBadge :account="previewAccount" />
                <span v-if="previewAccount.account_note || (previewAccount.account_name && previewAccount.account_name !== previewAccount.email)" class="cx-hero-note">
                  {{ previewAccount.account_note || previewAccount.account_name }}
                </span>
                <span v-for="tag in previewAccount.tags" :key="tag" class="chip cx-hero-tag" :title="tag">#{{ tag }}</span>
              </div>
            </div>
            <CodexQuotaPanel :account="previewAccount" :now="quotaNow" class="cx-hero-quota" hero />
            <div v-if="previewReading !== null" class="cx-hero-reading" :class="previewTone">
              <span class="mono">{{ previewReading.percentage }}<small>%</small></span>
              <span class="cx-trend-label">{{ previewReading.label }}<template v-if="!trendHasHistory"> · 首次读数</template></span>
              <svg class="cx-quota-trend" viewBox="0 0 148 34" role="img" :aria-label="quotaTrendLabel">
                <title>{{ quotaTrendLabel }}</title>
                <template v-if="trendHasHistory">
                  <defs>
                    <linearGradient :id="quotaGradientId" x1="0%" y1="0%" x2="0%" y2="100%">
                      <stop offset="0%" stop-color="currentColor" stop-opacity=".28" />
                      <stop offset="100%" stop-color="currentColor" stop-opacity="0" />
                    </linearGradient>
                  </defs>
                  <polygon :points="`0,34 ${quotaTrend} 148,34`" :fill="`url(#${quotaGradientId})`" />
                  <polyline :points="quotaTrend" fill="none" stroke="currentColor" stroke-width="1.8"
                    stroke-linecap="round" stroke-linejoin="round" />
                </template>
                <circle v-else cx="145" :cy="quotaY(previewReading.percentage)" r="2.5" fill="currentColor" />
              </svg>
            </div>
            <div v-else class="cx-hero-reading">
              <span class="mono">—</span>
              <span class="cx-trend-label">暂无额度趋势</span>
            </div>
          </div>
          <div class="hero-meta">
            <span>Credits <b class="mono" :title="previewCredits.title">{{ previewCredits.label }}</b></span>
            <span>工作区 <b :title="previewAccount.api_base_url || previewAccount.organization_id || undefined">{{ previewAccount.auth_mode === 'apikey' ? (previewAccount.api_provider_name || 'API 供应商') : teamName(previewAccount) }}</b></span>
            <span>登录 <b>{{ loginWith(previewAccount) }}</b></span>
            <span>订阅 <time v-if="previewExpiry" class="acc-preview-expiry acc-subscription-time" :class="previewExpiry.tone" :title="previewExpiry.title" :datetime="previewExpiry.at">{{ previewExpiry.hero }}</time><b v-else>—</b></span>
            <span>上次使用 <b class="mono" :title="previewAccount.last_used > 0 ? dateTimeOf(previewAccount.last_used * 1000) : undefined">{{ recentAccountUse(previewAccount.last_used) }}</b></span>
            <span class="hero-updated">额度更新 <b class="mono" :title="previewAccount.usage_updated_at ? dateTimeOf(previewAccount.usage_updated_at * 1000) : undefined">{{ quotaUpdatedLabel(previewAccount.usage_updated_at) }}</b></span>
          </div>
        </section>
        <div class="rcard-list cx-account-list">
          <div class="cx-account-head" aria-hidden="true">
            <span>账号</span><span>订阅 / 到期</span><span>5H 额度</span><span>7D 额度</span><span>操作</span>
          </div>
          <div
            v-for="{ account: a, expiry } in accountRows"
            :key="a.id"
            class="acc-row"
            :class="{ picked: picked(a.id), 'is-current': a.id === currentId, 'is-previewed': a.id === previewAccount?.id }"
            :data-email="a.email"
            @click="onRowClick(a)"
          >
            <div class="acc-main">
              <div class="acc-row-mark">
                <button v-if="isBatchMode" class="pick-box" :class="{ on: picked(a.id) }" type="button" :aria-label="`选择 ${a.account_name || a.email}`" :aria-pressed="picked(a.id)" @click.stop="toggleSelect(a.id)">
                  <AppIcon v-if="picked(a.id)" name="check" :size="12" />
                </button>
                <span v-else class="grid-slot acc-ico avatar" :class="{ on: a.id === currentId }">{{ initial(a) }}</span>
              </div>
              <div class="acc-row-copy">
                <div class="acc-l1">
                  <button v-if="!isBatchMode" class="mail acc-preview" type="button" :aria-pressed="a.id === previewAccount?.id" :title="[a.account_name, a.email].filter(Boolean).join('\n')" @click.stop="onRowClick(a)">{{ a.email || a.account_name }}</button>
                  <span v-else class="mail" :title="[a.account_name, a.email].filter(Boolean).join('\n')">{{ a.email || a.account_name }}</span>
                  <span class="acc-badges">
                    <span v-if="a.id === currentId" class="badge chip own">当前</span>
                    <span v-if="a.id === wslCurrentId" class="badge chip wsl" title="WSL 使用中">WSL</span>
                    <span v-if="a.requires_reauth" class="badge chip reauth warn" :title="a.reauth_reason || undefined">需重登</span>
                    <span v-else-if="pendingAuth(a)" class="badge chip warn" :title="`授权状态：${a.authorization_status}`">待授权</span>
                  </span>
                </div>

                <p v-if="a.account_note" class="acc-email" :title="a.account_note">{{ a.account_note }}</p>
              </div>
            </div>
            <div class="acc-plan">
              <CodexPlanBadge :account="a" />
              <time v-if="expiry" class="acc-subscription-time" :class="expiry.tone" :datetime="expiry.at" :title="expiry.title">{{ expiry.row }}</time>
            </div>
            <CodexQuotaPanel :account="a" :now="quotaNow" compact />

            <span class="acc-acts">
              <span v-if="!isBatchMode && switchingId === a.id" class="switch-row-status">正在处理…</span>
              <button
                v-else-if="!isBatchMode"
                class="action-btn"
                :class="{ primary: a.id !== currentId }"
                type="button"
                :disabled="!!busyId"
                :aria-label="a.id === currentId ? '重新应用' : '切换'"
                @click.stop="doSwitch(a)"
              >
                {{ a.id === currentId ? '重用' : '切换' }}
              </button>
              <button class="ib acc-more" type="button" title="更多操作" aria-label="更多操作" @click.stop="openMenu($event.currentTarget as HTMLElement, a)">
                <AppIcon name="dots" :size="15" />
              </button>
            </span>
          </div>
        </div>
      </template>

      <PopoverMenu v-if="view === 'accounts' && menuAccount" :anchor="menuAnchor" :width="184" panel-class="codex-account-menu" @close="closeMenu">
        <button class="pop-item" type="button" @click="runOn(menuAccount!.id, () => codexApi.refreshQuota(menuAccount!.id), '配额已刷新'); closeMenu()">
          <AppIcon name="refresh" :size="14" />刷新配额
        </button>
        <button class="pop-item" type="button" @click="runOn(menuAccount!.id, () => refreshDetail(menuAccount!), '信息已刷新'); closeMenu()">
          <AppIcon name="user" :size="14" />{{ refreshDetailLabel(menuAccount!) }}
        </button>
        <button v-if="menuAccount.auth_mode !== 'apikey'" class="pop-item" type="button" @click="askRefreshTokens(menuAccount!); closeMenu(true)">
          <AppIcon name="shield" :size="14" />强制刷新令牌
        </button>
        <button v-if="hasWslTargets" class="pop-item" type="button" :disabled="!!busyId || menuAccount.auth_mode === 'apikey'" @click="useInWsl(menuAccount!)">
          <AppIcon name="terminal" :size="14" />{{ menuAccount.id === wslCurrentId ? '重新应用到 WSL' : '在 WSL 中使用' }}
        </button>
        <button
          v-if="menuAccount.auth_mode !== 'apikey'"
          class="pop-item"
          type="button"
          @click="openReauth(menuAccount!); closeMenu(true)"
        >
          <AppIcon name="user" :size="14" />重新登录
        </button>
        <button
          v-if="(menuAccount.quota?.reset_credits_available ?? 0) > 0"
          class="pop-item"
          type="button"
          @click="askResetCredit(menuAccount!); closeMenu(true)"
        >
          <AppIcon name="undo" :size="14" />重置 5 小时额度
        </button>
        <span class="pop-sep"></span>
        <button class="pop-item" type="button" @click="editAccount = menuAccount; closeMenu(true)">
          <AppIcon name="edit" :size="14" />{{ menuAccount.auth_mode === 'apikey' ? '账号与密钥' : '名称与备注' }}
        </button>
        <button class="pop-item" type="button" @click="copyEmail(menuAccount!); closeMenu(true)">
          <AppIcon name="copy" :size="14" />复制邮箱
        </button>
        <button class="pop-item" type="button" @click="exportJson([menuAccount!.id]); closeMenu(true)">
          <AppIcon name="download" :size="14" />导出 JSON
        </button>
        <span class="pop-sep"></span>
        <button class="pop-item danger" type="button" @click="askDelete(menuAccount!); closeMenu(true)">
          <AppIcon name="trash" :size="14" />删除
        </button>
        <p v-if="hasWslTargets && menuAccount.auth_mode === 'apikey'" class="pop-note">API Key 账号不支持用于 WSL。</p>
      </PopoverMenu>

      <div v-if="view === 'accounts' && (selected.size || batchDeleteJob)" class="batch-dock">
        <template v-if="selected.size">
          <span class="dock-count" :data-tip="hiddenSelected ? `其中 ${hiddenSelected} 个不在当前筛选结果里` : undefined">已选 {{ selected.size }} 条</span>
          <button class="dock-btn" type="button" @click="selected = new Set([...selected, ...visibleAccountIds])">
            <AppIcon name="checkall" :size="12" />{{ accountFiltersActive ? '全选筛选结果' : '全选' }}
          </button>
          <button class="dock-btn" type="button" @click="refreshQuotas(Array.from(selected))">
            <AppIcon name="refresh" :size="12" />刷新配额
          </button>
          <button class="dock-btn" type="button" @click="exportJson(Array.from(selected))">
            <AppIcon name="download" :size="12" />导出所选 JSON
          </button>
          <span class="dock-sep"></span>
          <button class="dock-btn danger" type="button" @click="askBatchDelete">
            <AppIcon name="trash" :size="12" />删除选中
          </button>
          <button class="dock-btn" type="button" @click="togglePick">
            <AppIcon name="check" :size="12" />完成
          </button>
        </template>
        <!-- 作业活过弹窗：收窗只是看不见，这条入口就是重新打开它的把手 -->
        <template v-if="batchDeleteJob">
          <span v-if="selected.size" class="dock-sep"></span>
          <button class="dock-btn job" type="button" @click="batchDeleteDialogOpen = true">
            <AppIcon name="trash" :size="12" />{{ deleteJobLabel }}
          </button>
        </template>
      </div>
    </template>

    <CodexAuthDialog v-if="showAuth" :reauth-account-id="reauthAccountId" @close="showAuth = false; reauthAccountId = null" />
    <CodexSwitchDialog v-if="switchAccount" :account="switchAccount" @close="switchAccount = null" />
    <CodexWslAssignDialog v-if="wslAccount" :account="wslAccount" @close="wslAccount = null" />
    <CodexUsageShareDialog v-if="poster && pageActive && view === 'usage'" :data="poster" @close="poster = null" />
    <CodexEditDialog v-if="editAccount" :account="editAccount" @close="editAccount = null" />
    <ResetCreditDialog v-if="resetAccount" :account="resetAccount" @close="resetAccount = null" />
    <CodexBatchDeleteDialog v-if="batchDeleteDialogOpen && batchDeleteJob" />
  </div>
</template>

<style scoped>
.badge.wsl { display: inline-flex; align-items: center; gap: 4px; line-height: 1; color: var(--text-secondary); border: 0; background: var(--fill); }
.switch-row-status { color: var(--text-muted); font-size: var(--text-xs); }
.pop-note { padding: 8px; margin: 4px 0 0; border-top: 1px solid var(--border-subtle); color: var(--text-muted); font-size: var(--text-xs); line-height: 1.55; }
.pop-item:disabled { opacity: 1; color: var(--text-muted); cursor: default; }

.mono { font-family: var(--font-mono); font-variant-numeric: tabular-nums; letter-spacing: normal; }

.account-filters { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2); margin: 0 0 var(--space-3); }
.account-filters.cx-quick-bar { justify-content: space-between; margin: 0 0 14px; gap: 6px; }
.cx-quick-pills { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; min-width: 0; }
.cx-pill {
  display: inline-flex; align-items: center; gap: 5px;
  height: 24px; padding: 0 9px; border: 1px solid transparent; border-radius: var(--radius-sm);
  background: var(--chip-bg); color: var(--text-2);
  font: inherit; font-size: var(--text-xs); font-weight: 400; cursor: pointer;
  transition: background-color var(--transition-fast), color var(--transition-fast), border-color var(--transition-fast);
}
.cx-pill:hover { color: var(--text); background: var(--hover-chrome); }
.cx-pill.on { background: var(--accent-soft); color: var(--accent); font-weight: 500; }
.cx-pill-num { font-variant-numeric: tabular-nums; opacity: 0.78; font-weight: 400; }
.cx-filter-count { color: var(--text-muted); font-size: var(--text-xs); white-space: nowrap; }
.cx-quick-sort { display: flex; align-items: center; gap: 6px; margin-left: auto; }
.cx-quick-sort svg { flex: none; }
:global(.codex-account-filters-menu) { max-height: calc(100dvh - 16px); overflow-y: auto; }
.cx-sort-option { justify-content: space-between; }
.cx-sort-option[aria-checked="true"] { color: var(--accent); }
.cx-sort-option span { min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.cx-sort-option svg { flex: none; }
.cx-filter-menu-heading { padding: 4px 8px; font-size: 11px; color: var(--text-3); }
.account-summary { flex-basis: 100%; display: flex; align-items: center; gap: 6px; font-size: var(--text-xs); color: var(--text-muted); }
.filter-reset { margin-left: 4px; border: none; background: transparent; color: var(--accent); cursor: pointer; font: inherit; font-size: var(--text-xs); }
.account-filters :deep(.opt-trigger) { min-width: 100px; max-width: 160px; background: var(--bg-canvas-input); border: none; border-radius: var(--radius-ib); }
.account-filters :deep(.opt-value) { min-width: 0; white-space: nowrap; }
.cx-tabs.seg { display: inline-flex; margin-inline-end: 6px; pointer-events: auto; }
.cx-tabs .cx-tab {
  height: 24px;
  padding: 0 10px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-2);
  font: var(--text-xs) var(--font-ui);
  cursor: pointer;
}
.cx-tabs .cx-tab:hover { color: var(--text); background: var(--hover-bg); }
.cx-tabs .cx-tab.active { background: var(--surface-2); color: var(--text); box-shadow: var(--rim); font-weight: var(--weight-semibold); }
.cx-band-controls { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 6px; margin-inline-start: auto; min-width: 0; }
#workspace-page-toolbar > .cx-band-controls { flex: 1 1 auto; }
:global(#workspace-page-toolbar:has(> .cx-header-tabs) > .workspace-page-identity) { margin-inline-end: 10px; }
:global(#workspace-page-toolbar:has(> .cx-header-tabs) .workspace-page-count) { display: none; }
#workspace-page-toolbar .cx-band-controls .search-box { flex: 1 1 150px; width: auto; min-width: 116px; max-width: 220px; height: var(--workspace-button-height, 28px); margin: 0; }
#workspace-page-toolbar .cx-band-controls > .acc-search-box { flex: 0 1 184px; max-width: 184px; border-radius: var(--radius-sm); background: var(--input-bg); }
.session-search-group { display: flex; flex: 1 1 180px; justify-content: flex-end; min-width: 140px; max-width: 280px; }
.cx-band-controls .page-actions { gap: 6px; margin: 0; }
.cx-band-controls :is(.bar-btn, .create-action) { height: var(--workspace-button-height, 28px); min-height: var(--workspace-button-height, 28px); padding-inline: 10px; font-size: var(--text-xs); }
.cx-band-controls .bar-btn > svg { display: none; }
.cx-band-controls .session-search-mode {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  height: 19px;
  padding: 0 7px;
  margin-inline-end: -2px;
  border: 0;
  border-radius: 5px;
  background: var(--accent-soft);
  color: var(--accent);
  font-family: var(--font-ui);
  font-size: 11px;
  font-weight: 500;
  line-height: 1;
  cursor: pointer;
}
.cx-band-controls .session-search-mode:hover {
  background: color-mix(in srgb, var(--accent) 20%, transparent);
  color: var(--accent);
}
.cx-tabs, .cx-tab, .cx-band-controls :is(.bar-btn, .create-action, .chip), .cx-pill, .acc-badges > span, .acc-acts > button {
  white-space: nowrap;
  flex-shrink: 0;
}
:global(.codex-account-menu) { max-height: calc(100dvh - 16px); overflow-y: auto; }
@media (max-width: 760px) {
    :global(.app-root.web-runtime #workspace-page-toolbar:has(> .cx-header-tabs)) { padding-block: 1px 3px; }
  :global(.app-root.web-runtime #workspace-page-toolbar > .cx-header-tabs) { margin-inline-start: auto; margin-inline-end: 0; }
  #workspace-page-toolbar > .cx-band-controls { justify-content: flex-end; }
  #workspace-page-toolbar .cx-band-controls:has(.acc-search-box) { justify-content: flex-start; }
  #workspace-page-toolbar .cx-band-controls :is(.search-box, .bar-btn, .create-action) { height: var(--workspace-button-height, 40px); border-radius: var(--radius-md); }
  #workspace-page-toolbar .cx-band-controls > .acc-search-box { flex: 1 1 150px; min-width: 150px; max-width: none; border-radius: var(--radius-md); }
}

/* 切号进度：只在切的那几秒出现，一行字，不遮罩整页 */
.switch-line {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 8px 0 0;
  font-size: var(--text-xs);
  color: var(--accent);
}

/* 表头和每条账号使用同一组列宽。 */
.codex-content > .rcard-list { margin-top: 0; }
.cx-account-list {
  --account-columns: minmax(0, 1.75fr) minmax(0, 1fr) repeat(2, minmax(0, .85fr)) 112px;
  display: block;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--surface);
  box-shadow: var(--rim);
}
.cx-account-head, .cx-account-list .acc-row {
  display: grid;
  grid-template-columns: var(--account-columns);
  align-items: center;
  column-gap: 12px;
  padding-inline: 16px;
}
.cx-account-head {
  min-height: 34px;
  background: var(--head-bg);
  border-radius: 9px 9px 0 0;
  color: var(--text-3);
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
}
.cx-account-head > :last-child { text-align: right; }
.codex-content .cx-account-list .acc-row {
  min-height: 48px;
  padding-block: 7px;
  margin: 0;
  border: 0;
  border-top: 1px solid var(--border);
  border-radius: 0;
  background: transparent;
  box-shadow: none;
  cursor: pointer;
  transition: background-color 120ms var(--ease-out);
}
.cx-account-list .acc-row:last-child { border-radius: 0 0 9px 9px; }
.codex-content .cx-account-list .acc-row:hover { background: var(--hover-bg); }
.codex-content .cx-account-list .acc-row.is-previewed { background: var(--selected-bg); }
.codex-content .cx-account-list .acc-row.picked { background: var(--accent-soft); box-shadow: inset 2px 0 var(--accent); }
.cx-account-list .acc-acts :is(.action-btn, .acc-more) {
  min-height: 24px;
  height: 24px;
  padding-inline: 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--surface);
  color: var(--text-secondary);
}
.cx-account-list .acc-acts .acc-more {
  width: 24px;
  padding: 0;
}
.cx-account-list .acc-acts :is(.action-btn, .acc-more):hover {
  border-color: var(--border-hi);
  color: var(--text);
}
.rcard.acc-sk { min-height: 54px; }
.acc-row-mark { align-self: center; }
.acc-ico { width: 30px; height: 30px; border-radius: 8px; background: var(--chip-bg); border: 1px solid var(--border); line-height: 1; }
.pick-box {
  width: 18px;
  height: 18px;
  display: grid;
  place-items: center;
  padding: 0;
  border: 1px solid var(--border-hi, var(--border));
  border-radius: 5px;
  background: transparent;
  color: var(--accent-on);
  cursor: pointer;
}
.pick-box.on { background: var(--accent); border-color: var(--accent); }
.acc-main { display: grid; grid-template-columns: 30px minmax(0, 1fr); align-items: center; gap: 10px; min-width: 0; }
.acc-row-copy, .acc-plan, .acc-quota { min-width: 0; }
.cx-account-list .acc-quota { grid-column: 3 / span 2; }
.acc-plan { display: flex; flex-direction: column; align-items: flex-start; gap: 2px; }
.acc-subscription-time {
  display: block;
  max-width: 100%;
  overflow: hidden;
  color: var(--text-secondary);
  font: var(--text-xs) var(--font-mono);
  font-variant-numeric: tabular-nums;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.acc-subscription-time.expiring { color: var(--warn); }
.acc-subscription-time.expired { color: var(--danger); }
.acc-preview { display: inline; padding: 0; border: 0; background: transparent; font: inherit; cursor: pointer; text-align: left; }
.acc-preview:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

.cx-account-hero {
  display: flex;
  flex-direction: column;
  gap: 14px;
  margin-bottom: 14px;
  padding: 16px 20px 14px;
  border: 1px solid var(--accent-border);
  border-radius: var(--radius-lg);
  box-shadow: var(--rim);
  background: var(--hero-bg);
}
.hero-top { display: grid; grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr) 148px; align-items: center; gap: 20px; }
.hero-meta { display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px 18px; padding-top: 10px; border-top: 1px solid var(--border); font-size: var(--text-xs); color: var(--text-3); }
.hero-meta > span { display: inline-flex; align-items: baseline; gap: 5px; min-width: 0; }
.hero-meta b { color: var(--text-2); font-weight: 500; overflow-wrap: anywhere; }
.hero-meta .hero-updated { margin-inline-start: auto; }
.cx-hero-identity, .cx-hero-quota { min-width: 0; }
.cx-hero-tag { max-width: 100%; height: 20px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex-shrink: 0; font-size: var(--text-xs); }
.acc-plan :deep(.tier), .cx-hero-description :deep(.tier) { height: 20px; padding: 0 8px; font-size: var(--text-xs); letter-spacing: 0; white-space: nowrap; flex-shrink: 0; }
.cx-hero-quota { border: 0; padding: 0; }
.cx-hero-quota :deep(.quota-windows) { grid-template-columns: minmax(0, 1fr); gap: 9px; }
.cx-hero-quota :deep(.q) { gap: 4px; }
.cx-hero-quota :deep(.q-bar) { height: 5px; }
.cx-hero-quota :deep(.q-num) { font-family: var(--font-mono); font-size: var(--text-xs); }
.cx-hero-quota :deep(.q-meta) { font-size: var(--text-xs); }
.cx-hero-status { flex-wrap: wrap; display: inline-flex; align-items: center; gap: 6px; margin-bottom: 5px; color: var(--ok); font-size: var(--text-xs); font-weight: var(--weight-semibold); }
.cx-hero-status.low, .cx-hero-reading.low { color: var(--danger); }
.cx-hero-status.mid, .cx-hero-reading.mid { color: var(--warn); }
.cx-hero-status::before { content: ''; width: 7px; height: 7px; border-radius: 50%; background: currentColor; flex-shrink: 0; }
.cx-hero-identity h2 { margin: 0; font-size: var(--text-lg); font-weight: var(--weight-semibold); letter-spacing: -0.02em; overflow-wrap: anywhere; }
.cx-hero-description { display: flex; flex-wrap: wrap; align-items: center; gap: 0 6px; margin-top: 4px; color: var(--text-2); font-size: var(--text-xs); }
.cx-hero-note { overflow-wrap: anywhere; }
.cx-hero-reading { display: grid; gap: 6px; justify-items: end; color: var(--ok); white-space: nowrap; }
.cx-hero-reading .mono { color: var(--text-1); font-size: var(--text-2xl); font-weight: 700; line-height: 1; }
.cx-trend-label { max-width: 148px; overflow: hidden; text-overflow: ellipsis; font-size: var(--text-xs); color: var(--text-3); }
.cx-quota-trend { display: block; width: 148px; height: 34px; }
.cx-hero-reading small { color: var(--text-2); font-size: 13px; }
@media (max-width: 830px) {
  .hero-top { grid-template-columns: minmax(0, 1fr); gap: 12px; }
}
@media (max-width: 760px) {
  .cx-quick-pills { gap: 4px; }
  .cx-pill { padding-inline: 6px; border-radius: 5px; }
  .cx-account-hero { padding: 14px; gap: 12px; }
  :global(.app-root.web-runtime .cx-account-head) { display: none; }
  :global(.app-root.web-runtime .codex-content .cx-account-list .acc-row) {
    position: relative;
    grid-template-columns: minmax(0, 1fr) auto;
    grid-template-areas: 'identity identity' 'quota quota' 'plan actions';
    gap: 7px 6px;
    padding: 12px 14px;
  }
  :global(.app-root.web-runtime .cx-account-list .acc-main) { grid-area: identity; padding-inline-end: 48px; }
  :global(.app-root.web-runtime .cx-account-list .acc-quota) { grid-area: quota; }
  :global(.app-root.web-runtime .cx-account-list .acc-plan) { grid-area: plan; flex-direction: row; align-items: center; gap: 6px; }
  :global(.app-root.web-runtime .cx-account-list .acc-acts) { grid-area: actions; }
  :global(.app-root.web-runtime .cx-account-list .acc-row)::before {
    content: '';
    grid-column: 1 / -1;
    grid-row: 3;
    border-top: 1px solid var(--border);
    align-self: start;
  }
  :global(.app-root.web-runtime .cx-account-list :is(.acc-acts, .acc-plan)) { padding-top: 6px; }
  :global(.app-root.web-runtime .cx-account-list .acc-acts :is(.action-btn, .acc-more)) { height: 26px; }
}

/* 行内保留身份与状态，较长的档案信息随预览切换。 */
.acc-l1 { display: flex; align-items: center; gap: 4px 6px; min-width: 0; }
@media (max-width: 760px) {
  :global(.app-root.web-runtime .acc-main .acc-row-copy) { display: flex; flex-wrap: wrap; align-items: baseline; gap: 1px 5px; }
  :global(.app-root.web-runtime .acc-main .acc-l1) { display: contents; }
  :global(.app-root.web-runtime .acc-main .acc-l1 .mail) { flex: 0 1 100%; }
  :global(.app-root.web-runtime .acc-main .acc-email) { order: 1; min-width: 0; margin: 0; }
  :global(.app-root.web-runtime .acc-main .acc-badges) { order: 2; }
  :global(.app-root.web-runtime .acc-main .acc-badges > .badge) {
    height: auto; padding: 0; border: 0; background: none; color: var(--text-3); font-weight: 400;
  }
  :global(.app-root.web-runtime .acc-main .acc-row-copy:has(.acc-email) .acc-badges:not(:empty))::before { content: '·'; color: var(--text-3); }
}
.acc-l1 .mail {
  min-width: 0; max-width: 100%;
  font-size: 13px; font-weight: 500; color: var(--text);
  overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
}
.acc-badges { display: inline-flex; flex-shrink: 0; align-items: center; gap: 4px; }
.acc-badges .reauth { background: var(--danger-bg); color: var(--danger); }
.acc-badges:empty { display: none; }
.acc-badges > .badge { height: 18px; padding-inline: 6px; font-size: 10px; }
.acc-email {
  margin: 2px 0 0;
  font-size: var(--text-xs);
  line-height: 1.45;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
/* 行尾动作：与头像、身份区同居中轴线；更多按钮与 action-btn 共用 --workspace-button-height 严格等高 */
.acc-acts { display: flex; align-items: center; justify-content: flex-end; gap: 6px; align-self: center; }
.acc-acts .action-btn,
.acc-acts .acc-more {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  line-height: 1;
}
.acc-acts .acc-more {
  width: 24px;
  height: 24px;
  padding: 0;
}

/* 作业进行中那一条：读的是计数不是动作，所以吃 accent 而不是 danger（删除已经发生了） */
.dock-btn.job { color: var(--accent) }

</style>
