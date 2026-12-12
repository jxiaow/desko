<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch, watchEffect } from 'vue'
import {
  bypassApi,
  needsApply,
  type ApplyOutcome,
  type ApplyPlan,
  type BypassStatus,
  type BypassTarget,
  type ProbeReport,
  type RouteOverride,
} from '../../services/api/bypass'
import { errText } from '../../services/api/backup'
import { useToastStore } from '../../stores/toast'
import AppIcon from '../shared/AppIcon.vue'
import EmptyIllustration from '../shared/EmptyIllustration.vue'
import PopoverMenu from '../shared/PopoverMenu.vue'
import BypassProbeDialog from './BypassProbeDialog.vue'
import BypassApplyDialogs from './BypassApplyDialogs.vue'
import BypassChipDialog from './BypassChipDialog.vue'
import BypassTargetDetail from './BypassTargetDetail.vue'
import BypassToolbar from './BypassToolbar.vue'
import { usePageHeadStore } from '../../stores/pageHead'
import { usePageActive } from '../../composables/usePageActive'
import { useBypassProbe } from './useBypassProbe'
import {
  clockOf,
  faceNote,
  flagsOf,
  hostOf,
  rowNote,
  verdictClass,
  verdictLabel,
  zoneOf,
  type Zone,
} from './bypassView'

const toastStore = useToastStore()
const pageActive = usePageActive()
const pendingAction = ref<{
  title: string
  detail: string
  entries: string[]
  run: () => void
} | null>(null)
let actionTrigger: HTMLElement | null = null

function confirmAction(title: string, detail: string, entries: string[], run: () => void, trigger?: HTMLElement | null) {
  actionTrigger = trigger ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null)
  pendingAction.value = { title, detail, entries, run }
}

function cancelAction() {
  pendingAction.value = null
  const trigger = actionTrigger
  actionTrigger = null
  void nextTick(() => trigger?.focus({ preventScroll: true }))
}

function acceptAction() {
  if (operationBusy.value || !pendingAction.value) return
  const { run } = pendingAction.value
  cancelAction()
  run()
}

const input = ref('')
const scrollBody = ref<HTMLElement | null>(null)

function revealProbe() {
  if (scrollBody.value) scrollBody.value.scrollTop = 0
}
/** 两档忙分别闸门：页栏探测、行内动作。混用一个 busy 会让页栏在行重探时报「正在探测」 */
const probeTask = useBypassProbe()
const activeProbe = probeTask.active
const probeSeconds = probeTask.elapsed
const saving = ref(false)
const busyProbe = computed(() => saving.value || activeProbe.value?.kind === 'probe')
const busyRowId = computed(() => activeProbe.value?.rowId ?? null)
/** 当前结论对应哪份输入：加入按钮只认探过的那个值 */
const probedInput = ref('')
/** 这份结论是否已在清单里（加入、重探都会置上） */
const recorded = ref(false)

const targets = ref<BypassTarget[]>([])
const status = ref<BypassStatus | null>(null)
const loading = ref(true)
const loadError = ref('')
const busyDelete = ref(false)
let mounted = true
onUnmounted(() => {
  mounted = false
  stopRequested.value = true
})
const openRowId = ref<string | null>(null)

/* 筛选只作用于直连可用的目标，待处理列表常驻。 */
const filter = ref('')
const matches = (t: BypassTarget, q: string) =>
  !q || t.host.toLowerCase().includes(q) || t.input.toLowerCase().includes(q)

/* ---------- 按处理状态分区 ---------- */
const ZONE_RANK: Record<Zone, number> = { check: 0, write: 1, ok: 2 }
const byName = (a: BypassTarget, b: BypassTarget) => hostOf(a).localeCompare(hostOf(b))

const todoTargets = computed(() =>
  targets.value
    .filter((t) => zoneOf(t) !== 'ok')
    .sort((a, b) => ZONE_RANK[zoneOf(a)] - ZONE_RANK[zoneOf(b)] || byName(a, b)),
)
const okTargets = computed(() =>
  targets.value.filter((t) => zoneOf(t) === 'ok').sort(byName),
)
const okShown = computed(() => {
  const q = filter.value.trim().toLowerCase()
  return q ? okTargets.value.filter((t) => matches(t, q)) : okTargets.value
})
const lastOkCheck = computed(() => okTargets.value.reduce((max, t) => Math.max(max, t.checkedAt), 0))

/* 概览：出口按接口分组数一遍，网段单独一档（它不过出口接口） */
const egressText = computed(() => {
  const byIface = new Map<string, number>()
  let cidr = 0
  for (const t of targets.value) {
    if (t.kind === 'cidr') {
      cidr += 1
      continue
    }
    const name = t.interfaceName || '未确定'
    byIface.set(name, (byIface.get(name) ?? 0) + 1)
  }
  const buckets = [...byIface.entries()]
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .map(([name, n]) => `${name} ${n}`)
  if (cidr) buckets.push(`按网段路由 ${cidr}`)
  return buckets.length ? `出口：${buckets.join(' · ')}` : ''
})
const hostsText = computed(() => {
  const s = status.value
  if (!s) return ''
  return s.hostsError ? `无法读取本功能管理的 hosts 记录：${s.hostsError}` : `hosts 管理记录 ${s.managedHosts} 条`
})
const configuredCount = computed(() => targets.value.filter(t => t.applyState === 'applied').length)
const invalidTargets = computed(() => targets.value.filter(t => t.stale || t.verdict === 'unreachable'))
const routeStatus = computed(() => {
  if (loading.value) return '正在读取'
  if (!status.value || loadError.value || status.value.hostsError) return '状态待确认'
  return pendingCount.value ? `待配置 ${pendingCount.value} 项` : '无待写入项'
})
const routeStatusDetail = computed(() => [egressText.value, hostsText.value].filter(Boolean).join(' · '))

const report = ref<ProbeReport | null>(null)
const existingTarget = computed(() => targets.value.find((t) => t.host === report.value?.target.host))
const operationBusy = computed(() => loading.value || !!loadError.value || saving.value || !!activeProbe.value || busyApply.value || busyPlan.value || busyDelete.value || !!revalidating.value)

const canRecord = computed(
  () =>
    !!report.value &&
    !recorded.value &&
    // 不可达的不给加入：清单里留死地址，之后每次写入都白试一遍
    report.value.verdict !== 'unreachable' &&
    probedInput.value === input.value.trim(),
)
const canConfigureReport = computed(() => recorded.value && !!existingTarget.value
  && !!report.value && (report.value.verdict === 'directOk'
    || (['hostsOnly', 'needRoute'].includes(report.value.verdict) && needsApply(existingTarget.value))))

function closeReport() {
  if (busyProbe.value || busyPlan.value) return
  report.value = null
  probedInput.value = ''
}


async function loadTargets() {
  try {
    targets.value = await bypassApi.list()
    loadError.value = ''
  } catch (e) {
    loadError.value = errText(e)
  } finally {
    loading.value = false
  }
}

async function retryLoad() {
  loading.value = true
  await Promise.all([loadTargets(), loadStatus(), loadRollback()])
}

async function loadStatus() {
  try {
    status.value = await bypassApi.status()
  } catch {
    // 托管区读不出来只在概览那行改口并给原因，不值得打断清单
    status.value = null
  }
}

onMounted(async () => {
  loadTargets()
  loadStatus()
  loadRollback()
})

/* 探测只出结论，不写库：用户查看结论后可加入清单 */
async function probeOnly() {
  const value = input.value.trim()
  if (!value || operationBusy.value) return
  try {
    const next = await probeTask.run('probe', value, (requestId) => bypassApi.probe(value, requestId))
    if (!next || !mounted) return
    report.value = next
    probedInput.value = value
    recorded.value = false
  } catch (e) {
    report.value = null
    probedInput.value = ''
    toastStore.showToast(errText(e), 'error')
  }
}

async function cancelProbe() {
  const batch = activeProbe.value?.kind === 'revalidate'
  if (batch) stopRequested.value = true
  try {
    if (await probeTask.cancel()) {
      if (!batch) toastStore.showToast('已取消探测')
      await Promise.all([loadTargets(), loadStatus()])
    }
  } catch (e) {
    toastStore.showToast(`取消失败：${errText(e)}`, 'error')
  }
}

async function recordCurrent() {
  if (!canRecord.value || operationBusy.value) return
  const updating = !!existingTarget.value
  saving.value = true
  try {
    report.value = await bypassApi.save(probedInput.value)
    recorded.value = true
    await Promise.all([loadTargets(), loadStatus()])
    toastStore.showToast(updating ? '已更新清单' : '已加入清单')
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  } finally {
    saving.value = false
  }
}

/* 重探更新对应目标并显示本次结论。 */
async function recheckRow(t: BypassTarget) {
  if (operationBusy.value) return
  revealProbe()
  try {
    const next = await probeTask.run('row', t.input || t.host, (requestId) => bypassApi.recheck(t.id, requestId), t.id)
    if (!next || !mounted) return
    report.value = next
    probedInput.value = next.input
    recorded.value = true
    await Promise.all([loadTargets(), loadStatus()])
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  }
}

/* 改原文（域名写错、URL 要换端口）→ 按新原文重探，覆盖回这一条 */
async function applyEdit(t: BypassTarget, value: string) {
  const next = value.trim()
  if (operationBusy.value || !next || next === (t.input || t.host)) return
  revealProbe()
  try {
    const result = await probeTask.run('edit', next, (requestId) => bypassApi.edit(t.id, next, requestId), t.id)
    if (!result || !mounted) return
    report.value = result
    probedInput.value = next
    recorded.value = true
    await Promise.all([loadTargets(), loadStatus()])
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  }
}

function toggleRow(t: BypassTarget) {
  openRowId.value = openRowId.value === t.id ? null : t.id
}

/* 直连目标的详情跟随选中的目标展开。 */
const detailId = ref<string | null>(null)
let detailTrigger: HTMLElement | null = null
const toggleDetail = (target: BypassTarget, trigger: HTMLElement) => {
  if (operationBusy.value) return
  closeMenu()
  if (detailId.value === target.id) {
    closeDetail()
    return
  }
  detailId.value = target.id
  detailTrigger = trigger
}
function closeDetail(restoreFocus = false) {
  const trigger = detailTrigger
  detailId.value = null
  detailTrigger = null
  if (restoreFocus) trigger?.focus({ preventScroll: true })
}
watch(okShown, shown => {
  if (detailId.value && !shown.some(target => target.id === detailId.value)) closeDetail()
})
const recheckFromDetail = (t: BypassTarget) => {
  closeDetail(true)
  void recheckRow(t)
}
const removeFromDetail = (t: BypassTarget) => {
  const trigger = detailTrigger
  closeDetail()
  askDelete(t, trigger)
}

/* ---------- 落盘：判定已在清单里，写系统攒成一批、共用一次 UAC ---------- */
const plan = ref<ApplyPlan | null>(null)
const planOpen = ref(false)
let planTrigger: HTMLElement | null = null
const busyApply = ref(false)
const busyPlan = ref(false)
let planRequest = 0
/** helper 起来到用户答完 UAC 之间没有进度可报，只能明说在等授权 */
const awaitingAuth = ref(false)
const applyResult = ref<ApplyOutcome | null>(null)
/** 有回滚点的那一批；空 = 没有可撤销的写入 */
const rollbackBatch = ref('')
/** 用户在确认弹窗里坚持要钉的 CDN 条目；改了要向后端重算一次账 */
const allowCdn = ref<string[]>([])
const routeOverrides = ref<RouteOverride[]>([])
/** 单目标更换出口不受「待配置」数量限制，也不带入其他目标。 */
const configureTargetId = ref<string | undefined>()
let planSource: 'report' | 'detail' | undefined

const pendingCount = computed(() => targets.value.filter(needsApply).length)

function closePlan() {
  const trigger = planTrigger
  planTrigger = null
  void nextTick(() => trigger?.focus({ preventScroll: true }))
  planRequest += 1
  busyPlan.value = false
  planOpen.value = false
  plan.value = null
  allowCdn.value = []
  routeOverrides.value = []
  configureTargetId.value = undefined
}

async function loadRollback() {
  try {
    rollbackBatch.value = await bypassApi.rollbackBatch()
  } catch {
    rollbackBatch.value = ''
  }
}

async function openApplyPlan(targetId?: string, source?: 'report' | 'detail') {
  if (operationBusy.value || (!targetId && !pendingCount.value)) return
  planTrigger = document.activeElement instanceof HTMLElement ? document.activeElement : null
  configureTargetId.value = targetId
  planSource = source
  allowCdn.value = []
  routeOverrides.value = []
  const request = ++planRequest
  busyPlan.value = true
  try {
    const next = await requestPlan([], [])
    if (request !== planRequest || !mounted) return
    plan.value = next
    planOpen.value = true
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  } finally {
    if (request === planRequest) busyPlan.value = false
  }
}

async function configureFromReport() {
  if (!canConfigureReport.value || operationBusy.value) return
  await openApplyPlan(report.value?.verdict === 'directOk' ? existingTarget.value?.id : undefined, 'report')
}

async function configureFromDetail(t: BypassTarget) {
  await openApplyPlan(t.id, 'detail')
}

function requestPlan(allow: string[], routes: RouteOverride[]) {
  return configureTargetId.value
    ? bypassApi.plan(allow, routes, configureTargetId.value)
    : bypassApi.plan(allow, routes)
}

function retryReport() {
  if (operationBusy.value) return
  const target = recorded.value ? existingTarget.value : undefined
  closeReport()
  if (target) void recheckRow(target)
  else void probeOnly()
}

/** CDN 授权和出口选择共同重算方案；失败时恢复已确认的选项。 */
async function updatePlan(nextAllow: string[], nextRoutes: RouteOverride[]) {
  if (busyPlan.value) return
  const previousAllow = allowCdn.value
  const previousRoutes = routeOverrides.value
  const request = ++planRequest
  allowCdn.value = nextAllow
  routeOverrides.value = nextRoutes
  busyPlan.value = true
  try {
    const next = await requestPlan(nextAllow, nextRoutes)
    if (request !== planRequest || !mounted) return
    allowCdn.value = nextAllow
    routeOverrides.value = nextRoutes
    plan.value = next
  } catch (e) {
    if (request === planRequest && mounted) {
      allowCdn.value = previousAllow
      routeOverrides.value = previousRoutes
      toastStore.showToast(errText(e), 'error')
    }
  } finally {
    if (request === planRequest) busyPlan.value = false
  }
}

function toggleCdn(id: string) {
  const next = allowCdn.value.includes(id) ? allowCdn.value.filter((v) => v !== id) : [...allowCdn.value, id]
  void updatePlan(next, routeOverrides.value)
}

function changeRoute(id: string, value: string) {
  const option = plan.value?.rows.filter((r) => r.id === id).flatMap((r) => r.routeOptions ?? [])
    .find((r) => `${r.interfaceIndex}|${r.gateway}` === value)
  if (value && !option) return
  const next = routeOverrides.value.filter((r) => r.id !== id)
  if (option) next.push({ id, interfaceIndex: option.interfaceIndex, gateway: option.gateway })
  void updatePlan(allowCdn.value, next)
}

async function runApply() {
  if (operationBusy.value || !plan.value || plan.value.ready === 0) return
  busyApply.value = true
  planTrigger = null
  if (planSource === 'report') closeReport()
  if (planSource === 'detail') closeDetail()
  planOpen.value = false
  awaitingAuth.value = true
  let written: string[] = []
  let verifySuccessfulBatch = false
  try {
    const args = [allowCdn.value, routeOverrides.value, plan.value.planKey] as const
    const outcome = await (configureTargetId.value
      ? bypassApi.apply(...args, configureTargetId.value)
      : bypassApi.apply(...args))
    written = outcome.cancelled ? [] : [...new Set(outcome.items.map((i) => i.id))]
    if (outcome.cancelled) {
      toastStore.showToast('已取消授权，系统未改动')
    } else if (!outcome.items.length) {
      toastStore.showToast(outcome.error || '没有需要配置的目标', outcome.error ? 'error' : undefined)
    } else if (outcome.items.every((i) => i.ok) && !outcome.rolledBack && !outcome.error) {
      verifySuccessfulBatch = true
      // 全批干净落盘不值得拦一只弹窗，一行 toast 就是完整的账
      // 单位跟概览对齐，按清单条目数：一条域名可能落两个动作，数动作会和「本批写入 N 项」打架
      const anyChanged = new Map<string, boolean>()
      for (const i of outcome.items) anyChanged.set(i.id, (anyChanged.get(i.id) ?? false) || i.changed)
      const changed = [...anyChanged.values()].filter(Boolean).length
      const idle = anyChanged.size - changed
      toastStore.showToast(`已配置 ${changed} 项${idle ? `，${idle} 项无需更改` : ''}，正在检查连接`)
    } else {
      applyResult.value = outcome
    }
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  } finally {
    awaitingAuth.value = false
    plan.value = null
    allowCdn.value = []
    routeOverrides.value = []
    configureTargetId.value = undefined
    await Promise.all([loadTargets(), loadStatus(), loadRollback()])
    // 写完不靠回执自证：这一批逐条重探一遍，判定变了才算真落定
    if (written.length) {
      const failed = await revalidateIds(written, true)
      const unresolved = targets.value.filter((t) => written.includes(t.id) && t.verdict !== 'directOk').length
      if (mounted && verifySuccessfulBatch && !stopRequested.value && (failed || unresolved)) {
        toastStore.showToast(`配置已写入，${Math.max(failed, unresolved)} 项尚未确认直连，请重新探测查看原因`, 'error')
      }
    }
    busyApply.value = false
  }
}

async function runRevert(batch: string) {
  if (operationBusy.value || !batch) return
  busyApply.value = true
  awaitingAuth.value = true
  closeMenu()
  // 还原托管区或覆盖网段路由会影响其他条目；成功撤销后复验当前清单。
  const ids = targets.value.map((t) => t.id)
  let reverted = false
  try {
    const outcome = await bypassApi.revert(batch)
    if (outcome.cancelled) toastStore.showToast('已取消授权，系统未改动')
    else if (outcome.error || !outcome.rolledBack || outcome.items.some((i) => !i.ok)) {
      toastStore.showToast(`撤销未完成：${outcome.error || outcome.items.find((i) => !i.ok)?.error || '系统状态未知'}`, 'error')
    } else {
      applyResult.value = null
      toastStore.showToast('已撤销上次配置')
      reverted = true
    }
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  } finally {
    awaitingAuth.value = false
    await Promise.all([loadTargets(), loadStatus(), loadRollback()])
    // 退回原样以后判定该重新算一遍：不重探就会停在「已写入」那半句
    if (reverted && ids.length) await revalidateIds(ids, true)
    busyApply.value = false
  }
}

const askRevert = () => {
  const batch = rollbackBatch.value
  const trigger = heroMenuAnchor.value
  closeMenu()
  if (!batch || operationBusy.value) return
  confirmAction(
    '撤销上次配置',
    '将按回滚记录恢复本功能管理的 hosts 和本次替换的原有路由，并移除本次新增的持久路由。下方列出仍关联此批次的目标。需管理员授权。',
    targets.value.filter(t => t.applyBatch === batch).map(t => t.host),
    () => runRevert(batch),
    trigger,
  )
}

/* 包含已配置的目标，便于在写入后同步代理客户端的直连名单。 */
async function copyTargetList() {
  closeMenu()
  const list = targets.value
  if (!list.length) {
    toastStore.showToast('清单为空')
    return
  }
  try {
    const hosts = [...new Set(list.map((t) => t.host))]
    await navigator.clipboard.writeText(hosts.join('\n'))
    toastStore.showToast(`已复制 ${hosts.length} 条目标`)
  } catch {
    toastStore.showToast('复制失败', 'error')
  }
}

/* ---------- 重验：逐条串行复用单条重探，出口漂移要整轮才看得出来 ---------- */
const revalidating = ref<{ total: number; done: number } | null>(null)
const stopRequested = ref(false)

async function revalidateIds(ids: string[], quiet = false) {
  if (revalidating.value) {
    return 0
  }
  if (!ids.length) return 0
  revalidating.value = { total: ids.length, done: 0 }
  stopRequested.value = false
  let failed = 0
  for (const id of ids) {
    if (stopRequested.value || !mounted) break
    try {
      const t = targets.value.find((t) => t.id === id)
      const next = await probeTask.run('revalidate', t?.input || t?.host || id, (requestId) => bypassApi.recheck(id, requestId), id)
      if (!next) { stopRequested.value = true; break }
    } catch {
      // 单条探测失败不停整轮：一条挂了不代表其余目标也验不了
      failed += 1
    }
    if (revalidating.value) revalidating.value.done += 1
  }
  const done = revalidating.value?.done ?? 0
  await Promise.all([loadTargets(), loadStatus()])
  revalidating.value = null
  // 写完的那一批就地重验是收尾，不再念一遍「重验完成」压掉落盘那行账
  if (mounted && (stopRequested.value || !quiet)) toastStore.showToast(stopRequested.value ? `已停止检查，完成 ${done}/${ids.length} 项${failed ? `，${failed} 项探测失败` : ''}` : failed ? `检查结束，${failed} 项探测失败` : '检查完成')
  return failed
}

const refreshRoutes = () => {
  if (revalidating.value) { stopRequested.value = true; void cancelProbe(); return }
  if (loading.value || loadError.value) { if (!loading.value) void retryLoad(); return }
  if (operationBusy.value) return
  if (targets.value.length) void revalidateIds(targets.value.map((t) => t.id))
  else void retryLoad()
}

function routeEntry(t: BypassTarget) {
  const destination = t.address && t.address !== t.host ? `${hostOf(t)} → ${t.address}` : hostOf(t)
  return t.nextHop ? `${destination} · 网关 ${t.nextHop}` : destination
}

function nodeOf(t: BypassTarget) {
  return [t.kind === 'cidr' ? t.host : t.address, t.interfaceName, t.nextHop]
    .filter(Boolean).join(' · ')
}

const cleanupDetail = '将同时清理本功能为所列目标创建、且未被其他清单项共用的 hosts 和路由。列表中的地址和网关来自上次探测，实际清理范围以配置记录为准。原有系统配置会保留，需要时将请求管理员授权。'

async function removeTargets(rows: BypassTarget[], bulk: boolean) {
  if (operationBusy.value) return
  busyDelete.value = true
  let removed = 0
  try {
    for (const t of rows) {
      if (!await bypassApi.remove(t.id)) {
        toastStore.showToast(bulk ? `已清理 ${removed} 项，已停止清理其余规则` : '已取消授权，目标仍在清单中')
        return
      }
      removed += 1
      if (openRowId.value === t.id) openRowId.value = null
    }
    toastStore.showToast(bulk ? `已清理 ${removed} 项失效规则` : '已移出清单')
  } catch (e) {
    toastStore.showToast(bulk ? `已清理 ${removed} 项，清理失败：${errText(e)}` : errText(e), 'error')
  } finally {
    if (removed) await Promise.all([loadTargets(), loadStatus(), loadRollback()])
    busyDelete.value = false
  }
}

function askDelete(t: BypassTarget, trigger?: HTMLElement | null) {
  if (operationBusy.value) return
  confirmAction('移出清单', `「${hostOf(t)}」将从网络选路清单移除。${cleanupDetail}`,
    [routeEntry(t)], () => removeTargets([t], false), trigger)
}

function askCleanup() {
  if (operationBusy.value || !invalidTargets.value.length) return
  const rows = invalidTargets.value
  confirmAction('清理失效规则', `以下 ${rows.length} 项在上次探测中不可达或固定地址已失效。${cleanupDetail}`,
    rows.map(routeEntry), () => removeTargets(rows, true))
}

const heroMenuAnchor = ref<HTMLElement | null>(null)

function openHeroMenu(e: MouseEvent) {
  heroMenuAnchor.value = heroMenuAnchor.value ? null : e.currentTarget as HTMLElement
}

function closeMenu() {
  heroMenuAnchor.value = null
}

const pageHead = usePageHeadStore()
watchEffect(() => {
  if (pageActive.value) pageHead.setHead('网络选路', targets.value.length ? `${targets.value.length} 项` : '')
})
</script>

<template>
  <div class="network-direct">
    <header class="stage-bar">
      <div class="bar-l">
        <h1 class="stage-title">网络选路</h1>
        <span class="stage-count">已配置直连 {{ configuredCount }} 条</span>
        <span class="stage-status" :class="{ bad: !!status?.hostsError }" :title="routeStatusDetail">
          系统路由：{{ routeStatus }}
        </span>
      </div>
      <div class="bar-r">
        <button
          class="btn btn-secondary btn-ghost"
          type="button"
          title="刷新路由并检查全部目标"
          :disabled="revalidating ? busyApply || stopRequested : operationBusy && !loadError"
          :aria-label="revalidating ? '停止检查' : '刷新路由'"
          @click="refreshRoutes"
        >
          {{ revalidating ? (stopRequested ? '正在停止' : `停止检查 ${revalidating.done}/${revalidating.total}`) : '刷新路由' }}
        </button>
        <button class="btn btn-secondary btn-ghost" type="button" :disabled="operationBusy || !invalidTargets.length" @click="askCleanup">
          清理失效规则
        </button>
        <button
          v-if="targets.length || rollbackBatch"
          class="btn btn-secondary btn-ghost hero-more"
          type="button"
          title="更多操作"
          :disabled="operationBusy"
          @click="openHeroMenu"
        >
          <AppIcon name="dots" :size="14" />
        </button>
        <button v-if="pendingCount" class="btn btn-primary" type="button" :disabled="operationBusy" @click="openApplyPlan()">
          {{ awaitingAuth ? '正在配置' : busyPlan ? '正在准备' : `配置直连 ${pendingCount}` }}
        </button>
      </div>
    </header>

    <div ref="scrollBody" class="scroll-body">
      <BypassToolbar
        v-model:input="input"
        :busy="operationBusy"
        :saving="saving"
        :active-probe="activeProbe"
        :seconds="probeSeconds"
        @probe="probeOnly"
        @cancel="cancelProbe"
      >
        <BypassProbeDialog
          v-if="report"
          :report="report"
          :recorded="recorded"
          :can-record="canRecord"
          :busy="operationBusy"
          :existing="!!existingTarget"
          :can-configure="canConfigureReport"
          :configure-count="report.verdict === 'directOk' ? 1 : pendingCount"
          @close="closeReport"
          @record="recordCurrent"
          @configure="configureFromReport"
          @retry="retryReport"
        />
      </BypassToolbar>

      <div v-if="loading" class="panel loading-panel" aria-hidden="true">
        <span class="skeleton-block"></span>
        <span class="skeleton-line w40"></span>
      </div>

      <div v-else-if="loadError" class="panel empty-state" role="alert">
        <div class="empty-title">清单加载失败</div>
        <div class="empty-desc">{{ loadError }}</div>
        <button class="btn-secondary" type="button" @click="retryLoad">重新加载</button>
      </div>

      <template v-else>
        <section v-if="todoTargets.length" class="panel" aria-label="待处理">
          <div class="sec-head"><h3>待处理（{{ todoTargets.length }} 项）</h3><span>探测完成后可写入系统直连路由</span></div>
          <div
            v-for="t in todoTargets"
            :key="t.id"
            class="bp-card"
            :class="{ on: openRowId === t.id, probing: busyRowId === t.id }"
          >
            <div class="tunnel-flow">
              <button class="card-main" type="button" :aria-expanded="openRowId === t.id" @click="toggleRow(t)">
                <span class="l1">
                  <span class="row-host mono" :title="t.host">{{ hostOf(t) }}</span>
                  <span class="badge" :class="verdictClass(t.verdict)">{{ verdictLabel(t.verdict) }}</span>
                  <span v-for="f in flagsOf(t)" :key="f.label" class="badge" :class="f.cls" :title="f.tip">{{ f.label }}</span>
                </span>
                <span class="l2">
                  <span v-if="t.kind === 'cidr'" class="l2-note">按网段路由，无需 DNS 解析</span>
                  <span v-else-if="t.address && t.address !== hostOf(t)" class="mono">{{ t.address }}</span>
                  <span v-else-if="!t.address" class="l2-note">尚未确认实际地址</span>
                  <span v-if="t.interfaceName">出口 {{ t.interfaceName }}</span>
                  <span v-if="faceNote(t)" class="l2-note">{{ faceNote(t) }}</span>
                </span>
              </button>
              <span class="link-wire warn" aria-hidden="true"></span>
              <span class="node-pill" :class="{ mono: nodeOf(t) }" :title="nodeOf(t)">{{ nodeOf(t) || '出口未确定' }}</span>
              <div class="card-acts">
                <button class="action-btn" type="button" title="重新探测" :disabled="operationBusy" @click="recheckRow(t)">
                  <AppIcon name="refresh" :size="13" />
                  重新探测
                </button>
                <button class="action-btn danger" type="button" title="移出清单" :disabled="operationBusy" @click="askDelete(t, $event.currentTarget as HTMLElement)">
                  移出
                </button>
              </div>
            </div>

            <div v-if="openRowId === t.id" class="row-card">
              <BypassTargetDetail
                :target="t"
                :note="rowNote(t)"
                :busy="operationBusy"
                @edit="applyEdit(t, $event)"
              />
            </div>
          </div>
        </section>

        <section v-if="okTargets.length" class="panel" aria-label="已配置直连">
          <div class="sec-head">
            <h3>已配置直连与可用目标</h3>
            <span>{{ filter.trim() ? `${okShown.length} / ${okTargets.length}` : `${okTargets.length}` }} 项</span>
            <span class="sec-when" :title="`上次检查 ${clockOf(lastOkCheck)}`">上次检查 {{ clockOf(lastOkCheck) }}</span>
            <label class="search-wrap bp-filter">
              <AppIcon name="search" :size="14" aria-hidden="true" />
              <input v-model="filter" type="text" spellcheck="false" placeholder="按名称筛选..." aria-label="按名称筛选清单" />
            </label>
          </div>
          <div v-if="okShown.length" class="bp-ok-list">
            <div v-for="t in okShown" :key="t.id" class="bp-ok-row">
              <div class="tunnel-flow">
                <button
                  class="chip bp-rule-toggle"
                  type="button"
                  :disabled="operationBusy"
                  :title="t.address || t.host"
                  :aria-expanded="detailId === t.id"
                  :aria-controls="detailId === t.id ? `bypass-detail-${t.id}` : undefined"
                  @click="toggleDetail(t, $event.currentTarget as HTMLElement)"
                >
                  <span class="bp-ok-identity">
                    <span class="bp-ok-host mono">{{ hostOf(t) }}</span>
                    <span class="bp-ok-status"><i class="dot" aria-hidden="true"></i>{{ t.applyState === 'applied' ? '已配置直连' : '直连可用' }}</span>
                  </span>
                  <span class="link-wire" aria-hidden="true"></span>
                  <span class="node-pill" :class="{ mono: nodeOf(t) }" :title="nodeOf(t)">{{ nodeOf(t) || '出口未确定' }}</span>
                  <span class="bp-ok-toggle">{{ detailId === t.id ? '收起' : '详情' }}</span>
                </button>
                <div v-if="detailId !== t.id" class="card-acts">
                  <button class="action-btn" type="button" aria-label="重测" :disabled="operationBusy" @click="recheckRow(t)">重测</button>
                  <button class="action-btn danger" type="button" :disabled="operationBusy" @click="askDelete(t, $event.currentTarget as HTMLElement)">移除</button>
                </div>
              </div>
              <BypassChipDialog
                v-if="detailId === t.id"
                :id="`bypass-detail-${t.id}`"
                :target="t"
                :note="rowNote(t)"
                :busy="operationBusy"
                @close="closeDetail(true)"
                @edit="applyEdit(t, $event)"
                @recheck="recheckFromDetail(t)"
                @remove="removeFromDetail(t)"
                @configure="configureFromDetail(t)"
              />
            </div>
          </div>
          <p v-else class="bp-nohit">没有与「{{ filter }}」匹配的目标</p>
        </section>

        <div v-if="!targets.length" class="panel empty-state">
          <EmptyIllustration icon="navBypass" />
          <div class="empty-title">清单为空</div>
          <div class="empty-desc bypass-empty-desc">仅桌面版可用。先探测并加入清单，再选择网卡并应用配置。</div>
        </div>
      </template>

      <p v-if="busyDelete" class="page-note" role="status">正在移除目标并清理配置，请完成可能出现的管理员授权…</p>
      <p v-if="awaitingAuth" class="page-note" role="status">请完成 Windows 管理员授权…</p>
      <p v-if="!loading && targets.length" class="page-note">
        <AppIcon name="info" :size="13" />
        仅桌面版可用。清单显示上次探测结果。网络变化后请重新检查；使用代理时，还需将目标同步到其直连规则。
      </p>

      <BypassApplyDialogs
        :plan="plan"
        :pending-action="pendingAction"
        :plan-open="planOpen"
        :busy-plan="busyPlan"
        :busy="operationBusy"
        :apply-result="applyResult"
        :rollback-batch="rollbackBatch"
        :targets="targets"
        :allow-cdn="allowCdn"
        :route-overrides="routeOverrides"
        @close-plan="closePlan"
        @cancel-action="cancelAction"
        @confirm-action="acceptAction"
        @close-result="applyResult = null"
        @apply="runApply"
        @cdn="toggleCdn"
        @route="changeRoute"
        @revert="askRevert"
      />
    </div>

    <PopoverMenu v-if="heroMenuAnchor" :anchor="heroMenuAnchor" :width="160" @close="closeMenu">
      <button v-if="targets.length" class="pop-item" type="button" :disabled="operationBusy" @click="copyTargetList">
        <AppIcon name="copy" :size="14" />
        复制直连清单
      </button>
      <button v-if="rollbackBatch" class="pop-item" type="button" :disabled="operationBusy" @click="askRevert">
        <AppIcon name="undo" :size="14" />
        撤销上次配置
      </button>
    </PopoverMenu>
  </div>
</template>

<style scoped>
.network-direct {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  min-width: 0;
  font-family: var(--font-ui);
  font-size: 13px;
  line-height: 1.5;
}
:global(.workspace-main:has(.network-direct) > .workspace-head) { display: none; }
.stage-bar, .bar-l, .bar-r { display: flex; flex-wrap: nowrap; align-items: center; gap: 8px; white-space: nowrap; }
.stage-bar { min-height: var(--stage-header-height); flex-shrink: 0; justify-content: space-between; padding: 6px 18px; border-bottom: 1px solid var(--border); }
.stage-title { margin: 0; font-size: var(--stage-title-size); font-weight: 650; letter-spacing: -0.01em; }
.stage-count, .stage-status { color: var(--text-2); font-size: 12px; }
.stage-status.bad { color: var(--warn); }
.bar-r { flex-shrink: 0; }
.bar-r .btn { height: var(--workspace-button-height, 28px); padding: 0 10px; border-radius: var(--radius-sm); font-size: var(--text-xs); white-space: nowrap; }
.bar-r .hero-more { width: var(--workspace-button-height, 28px); padding: 0; }

.scroll-body { display: flex; flex: 1; flex-direction: column; min-height: 0; overflow: auto; scrollbar-gutter: stable; padding: 16px 18px 28px; gap: 14px; }
.scroll-body > * { flex-shrink: 0; }
.loading-panel { display: grid; gap: 8px; padding: 14px 16px; }
.bypass-empty-desc { max-width: 500px; margin-inline: auto; }
.page-note { margin: 0; font-size: var(--text-description); line-height: 1.6; align-items: flex-start; }
.page-note :deep(svg) { flex-shrink: 0; margin-top: 3px; }
.network-direct :deep(.mono) {
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
  letter-spacing: normal;
}

.sec-head { display: flex; align-items: center; gap: 8px; min-height: 34px; padding: 5px 14px; border-bottom: 1px solid var(--border); background: var(--head-bg); color: var(--text-3); font-size: var(--text-xs); }
.sec-head h3 { margin: 0; color: var(--ok); font-size: inherit; font-weight: 600; }
[aria-label="待处理"] .sec-head h3 { color: var(--warn); }
.sec-when { white-space: nowrap; }
.bp-filter {
  display: inline-flex;
  flex-shrink: 0;
  align-items: center;
  gap: 6px;
  height: 24px;
  margin-inline-start: auto;
  padding: 0 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--input-bg);
  color: var(--text-3);
  transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
}
.bp-filter:focus-within { border-color: var(--accent); box-shadow: var(--focus-ring); color: var(--text-2); }
.bp-filter input {
  width: 128px;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--text-1);
  font: 400 var(--text-xs)/1.5 var(--font-ui);
}
.bp-filter input::placeholder { color: var(--text-muted); opacity: 1; }
.bp-filter input:focus-visible { outline: none; }
.bp-nohit { margin: 0; padding: 12px 16px; color: var(--text-2); font-size: var(--text-description); overflow-wrap: anywhere; }

:is(.bp-card, .bp-ok-row) + :is(.bp-card, .bp-ok-row) { border-top: 1px solid var(--border); }
.tunnel-flow { display: flex; align-items: center; gap: 10px; min-height: 58px; padding: 8px 16px; }
.tunnel-flow:hover, .tunnel-flow:has([aria-expanded="true"]) { background: var(--hover-bg); }
.card-main, .bp-ok-row .bp-rule-toggle { display: flex; flex: 1; min-width: 0; padding: 0; border: 0; background: transparent; text-align: left; color: var(--text-1); cursor: pointer; }
.card-main { flex-direction: column; gap: 3px; }
.l1, .l2 { display: flex; align-items: center; gap: 6px; min-width: 0; }
.row-host, .bp-ok-host { font-weight: 600; font-size: 13px; }
.row-host, .bp-ok-host, .l2 > *, .node-pill { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.l2 { color: var(--text-2); font-size: var(--text-xs); }
.l2 .mono { flex-shrink: 0; }
.card-acts { display: flex; align-items: center; flex-shrink: 0; gap: 4px; }
.card-acts .action-btn { height: 24px; padding-inline: 7px; white-space: nowrap; }
.bp-card.probing { box-shadow: inset 2px 0 var(--accent); }

.bp-ok-row .bp-rule-toggle { height: auto; align-items: center; gap: 10px; font-family: inherit; }
.bp-rule-toggle:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.bp-ok-identity { display: grid; flex: 0 1 160px; gap: 2px; min-width: 0; }
.bp-ok-status { color: var(--ok); font-size: var(--text-xs); white-space: nowrap; }
.bp-ok-status .dot { display: inline-block; width: 6px; height: 6px; margin-inline-end: 5px; border-radius: 50%; background: currentColor; }
.bp-ok-toggle { flex-shrink: 0; padding: 3px 8px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--surface); color: var(--text-2); font-size: var(--text-xs); }
.link-wire { --wire-color: var(--accent); position: relative; flex: 1 1 40px; min-width: 18px; height: 1.5px; border-radius: 99px; background: linear-gradient(90deg, var(--border-hi), color-mix(in srgb, var(--wire-color) 65%, var(--border-hi))); }
.link-wire::after { content: ""; position: absolute; right: 0; top: -3px; width: 7px; height: 7px; border-radius: 50%; background: var(--wire-color); box-shadow: 0 0 0 2px var(--surface); }
.bp-card .link-wire { flex: 0 1 40px; }
.link-wire.warn { --wire-color: var(--warn); }
.node-pill { flex: 0 1 auto; max-width: 40%; padding: 5px 10px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--surface-2); font-size: var(--text-xs); }
.bp-rule-toggle .node-pill { color: var(--accent); border-color: var(--accent-border); }
.row-card { padding: 12px 16px; border-top: 1px solid var(--border); background: var(--head-bg); }

@media (max-width: 900px) {
  .stage-bar, .bar-l, .bar-r { gap: 6px; }
  .stage-bar { padding-inline: 12px; }
  .scroll-body { padding-inline: 12px; }
  .tunnel-flow { gap: 6px; padding-inline: 10px; }
  .node-pill { padding-inline: 6px; }
}
</style>
