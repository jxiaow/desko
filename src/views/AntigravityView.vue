<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch, watchEffect } from 'vue'
import { open, save } from '@tauri-apps/plugin-dialog'
import { agyAction, agyAccountsRevision, agyAccountsViewRequest, agyTarget, agyQuotaRemaining, agyQuotaSettings, agyQuotaWindows, loadAgyQuotaSettings, type AgyAccount, type AgyHistory, type AgyImportResult, type AgyInventory, type AgyStatus, type AgyView } from '../services/api/antigravity'
import { errText } from '../services/api/backup'
import { useToastStore } from '../stores/toast'
import { usePageHeadStore } from '../stores/pageHead'
import { usePageActive } from '../composables/usePageActive'
import { useDialogFocus } from '../composables/useDialogFocus'
import { useEscapeClose } from '../composables/useEscapeClose'
import { useWorkspaceLayout, workspaceToolbarTarget } from '../components/layout/workspaceLayout'
import { accountInitials } from '../utils/avatar'
import { writeClipboardText } from '../utils/clipboard'
import AppliedFilter from '../components/shared/AppliedFilter.vue'
import { onOpenRecord, useRecordFocus } from '../composables/useRecordNavigation'
import AppIcon from '../components/shared/AppIcon.vue'
import EmptyIllustration from '../components/shared/EmptyIllustration.vue'
import OptionSelect from '../components/shared/OptionSelect.vue'
import ConfirmDialog from '../components/shared/ConfirmDialog.vue'
import CreateAction from '../components/shared/CreateAction.vue'
import PopoverMenu from '../components/shared/PopoverMenu.vue'
import CodexAccountConfirm from '../components/codex/CodexAccountConfirm.vue'
import AgyQuotaPanel from '../components/antigravity/AgyQuotaPanel.vue'
import AgySessionsPanel from '../components/antigravity/AgySessionsPanel.vue'
import AgyUsagePanel from '../components/antigravity/AgyUsagePanel.vue'

defineOptions({ name: 'antigravity' })

type Filter = 'all' | 'attention' | 'low'
type Action = 'export' | 'recycle' | 'delete'
type Method = 'local' | 'json'
type QuotaRefreshSource = 'all' | 'selected' | 'account'

const accounts = ref<AgyAccount[]>([])
const cleanupPending = ref(false)
const cleanupScanFailed = ref(false)
const retryingCleanup = ref(false)
const distros = ref<string[]>([])
const localTarget = ref('')
const statuses = ref<Record<string, AgyStatus>>({})
const status = computed(() => statuses.value[''])
const view = ref<AgyView>('accounts')
const trash = computed(() => view.value === 'trash')
const history = ref<AgyHistory>()
const historyBusy = ref(false)
const historyError = ref('')
const historyUpdated = ref(0)
const sessionQuery = ref('')
const searchBody = ref(false)
const locateSession = ref('')
const views = [
  { id: 'accounts', label: '账号' }, { id: 'sessions', label: '会话' },
  { id: 'usage', label: '用量' }, { id: 'trash', label: '回收站' },
] as const
const checking = ref('')
const error = ref('')
const targetError = ref('')
const discoveryError = ref('')
const rowErrors = ref<Record<string, string>>({})
const refreshing = ref('')
const quotaRefresh = ref<{ source: QuotaRefreshSource; accountId?: string }>()
const backgroundRefreshing = computed(() => quotaRefresh.value ? '' : refreshing.value)
const loaded = ref(false)
const searching = ref('')
const filter = ref<Filter>('all')
const filterTag = ref('')
const sorts = [
  { value: 'default', label: '默认排序', short: '默认' },
  { value: 'quota', label: '可用配额优先', short: '可用配额' },
  { value: 'name', label: '按名称排序', short: '名称' },
] as const
const sort = ref<typeof sorts[number]['value']>('default')
const sortAnchor = ref<HTMLElement>()
const previewId = ref('')
const showDetails = ref(false)
const multi = ref(false)
const picked = ref<string[]>([])
const menu = ref<{ row: AgyAccount; anchor: HTMLElement }>()
const confirm = ref<{ action: Action; ids: string[] }>()
const modal = ref<'add' | 'switch' | 'edit'>()
const reauth = ref<AgyAccount>()
const editRow = ref<AgyAccount>()
const editName = ref('')
const editNote = ref('')
const editTags = ref('')
const dialogElement = ref<HTMLElement | null>(null)
const method = ref<Method>('local')
let authorization: AbortController | undefined
const jsonInput = ref('')
const switchRow = ref<AgyAccount>()
const switchTarget = ref('')
const switchWsl = ref(false)
const now = ref(Date.now())
const timestamp = new Intl.DateTimeFormat('zh-CN', { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' })
const toast = useToastStore()
const pageHead = usePageHeadStore()
const pageActive = usePageActive()
const workspace = useWorkspaceLayout()
const showAdd = computed(() => pageActive.value && (modal.value === 'add' || modal.value === 'edit'))
const authTitle = computed(() => modal.value === 'edit' ? '名称与备注' : reauth.value ? '重新登录 Antigravity 账号' : '添加 Antigravity 账号')
const { trapFocus } = useDialogFocus(dialogElement, { when: () => showAdd.value })
useEscapeClose(closeModal, () => showAdd.value)

const targets = computed(() => [{ value: '', label: 'Windows 原生' },
  ...distros.value.map(value => ({ value, label: `WSL · ${value}` }))])
const switchOptions = computed(() => distros.value.map(value => ({ value, label: value })))
const localStatus = computed(() => statuses.value[localTarget.value])
const localLabel = computed(() => targets.value.find(item => item.value === localTarget.value)?.label ?? '当前环境')
const quotaTarget = computed(() => status.value ? '' : distros.value.find(distro => statuses.value[distro]) ?? '')
const wslUsing = (row: AgyAccount) => distros.value.filter(distro => statuses.value[distro]?.email === row.email)
const switchTitle = computed(() => switchWsl.value ? '在 WSL 中使用' : '切换账号')
const saved = computed(() => accounts.value.filter(row => !row.deleted))
const recycled = computed(() => accounts.value.filter(row => row.deleted))
const current = computed(() => saved.value.find(row => row.email === status.value?.email))
const remaining = (row: AgyAccount) => agyQuotaRemaining(row)
function isLow(row: AgyAccount) {
  const value = remaining(row)
  return value !== null && value * 100 <= agyQuotaSettings.threshold
}
const hasError = (row: AgyAccount) => !!rowErrors.value[row.id] || !!row.quota?.cliWarning
const filters = computed(() => [
  { id: 'all' as const, label: '全部', count: saved.value.length },
  { id: 'attention' as const, label: '需处理', count: saved.value.filter(hasError).length },
  { id: 'low' as const, label: '低配额', count: saved.value.filter(isLow).length },
])
const tags = computed(() => [...new Set(saved.value.flatMap(row => row.tags ?? []))].sort())
const filtersActive = computed(() => !!searching.value.trim() || filter.value !== 'all' || !!filterTag.value)
const visible = computed(() => (trash.value ? recycled.value : saved.value)
  .filter(row => [row.email, row.name, row.note, ...(row.tags ?? [])].some(value => value?.toLowerCase().includes(searching.value.trim().toLowerCase()))
    && (trash.value || !filterTag.value || row.tags?.includes(filterTag.value))
    && (trash.value || filter.value === 'all' || (filter.value === 'attention' ? hasError(row) : isLow(row))))
  .sort((a, b) => {
    const name = a.email.localeCompare(b.email)
    if (trash.value || sort.value === 'name') return name
    if (sort.value === 'quota') return (remaining(b) ?? -1) - (remaining(a) ?? -1) || name
    return Number(b.id === current.value?.id) - Number(a.id === current.value?.id) || name
  }))
const preview = computed(() => visible.value.find(row => row.id === previewId.value)
  ?? visible.value.find(row => row.id === current.value?.id) ?? visible.value[0])
const previewBuckets = computed(() => agyQuotaWindows(preview.value))
const previewReading = computed(() => {
  const bucket = previewBuckets.value[0]
  if (!bucket) return null
  return { percentage: Math.round(bucket.remaining * 100), label: bucket.window === '5h' ? '5 小时最低配额' : '7 天最低配额' }
})
const previewTone = computed(() => previewReading.value?.percentage === 0 ? 'low'
  : (previewReading.value?.percentage ?? 101) <= agyQuotaSettings.threshold ? 'mid' : '')
const allPicked = computed(() => !!visible.value.length && visible.value.every(row => picked.value.includes(row.id)))
const heroEmail = computed(() => preview.value?.email ?? status.value?.email ?? (status.value?.signedIn ? '已登录 · 身份待确认' : loaded.value ? '未登录' : '正在检查登录…'))
const heroLabel = computed(() => preview.value ? preview.value.id === current.value?.id ? '当前激活账号' : '预览账号' : '当前登录')
const confirmDialog = computed(() => {
  if (!confirm.value) return { show: false, title: '', message: '' }
  const { action, ids } = confirm.value
  const count = ids.length
  if (action === 'export') return { show: true, title: '导出账号',
    message: `将 ${count} 个账号保存为 JSON。文件包含可用于登录的凭据，请妥善保管。`, actionLabel: '选择保存位置' }
  if (action === 'recycle') return { show: true, title: '移入回收站',
    message: `将 ${count} 个账号移入回收站，可以随时恢复。`, actionLabel: '移入回收站' }
  return { show: true, title: '永久删除账号',
    message: `永久删除 ${count} 个账号在 Desko 的凭据和额度记录。此操作无法恢复。`, actionLabel: '永久删除' }
})

watchEffect(() => {
  const section = views.find(item => item.id === view.value)
  const count = view.value === 'sessions' ? history.value?.sessions.length
    : view.value === 'usage' ? 0 : trash.value ? recycled.value.length : saved.value.length
  if (pageActive.value) pageHead.setHead(view.value === 'accounts' ? 'Antigravity' : `Antigravity ${section?.label}`, count ? `${count} 个` : '')
})
watch(agyAccountsViewRequest, () => changeView('accounts'))
watch([view, pageActive], ([section, active]) => {
  if (active && ['sessions', 'usage'].includes(section) && !history.value) void loadHistory()
})
// Check only the outstanding counter while the native cleanup worker retries.
// Do not refresh quotas, enumerate WSL or stop a CLI on page entry.
watch([cleanupPending, pageActive, checking], ([pending, active, busy], _, onCleanup) => {
  if (!pending || !active || busy) return
  let cancelled = false
  const timers = [1000, 3500, 9000, 25000].map(ms => setTimeout(async () => {
    try {
      const remaining = await agyAction<boolean>('cleanupStatus')
      if (!cancelled && remaining === false) cleanupPending.value = false
    } catch { /* The next inventory refresh will reconcile the status. */ }
  }, ms))
  onCleanup(() => { cancelled = true; timers.forEach(timer => clearTimeout(timer)) })
})
let inventoryRevision = -1
watch([agyAccountsRevision, pageActive, view, checking, loaded], async ([revision, active, section, busy, ready], _, onCleanup) => {
  if (!active || !ready || busy || (section !== 'accounts' && section !== 'trash') || revision === inventoryRevision) return
  let current = true
  onCleanup(() => { current = false })
  try {
    const inventory = await agyAction<AgyInventory>('list')
    if (current && revision === agyAccountsRevision.value && !checking.value) {
      cleanupScanFailed.value = !!inventory.cleanupScanFailed
      cleanupPending.value = !!inventory.cleanupPending
      accounts.value = inventory.accounts
      inventoryRevision = revision
    }
  } catch { /* A foreground refresh can retry without replacing the current rows. */ }
})
watch(visible, rows => {
  const ids = new Set(rows.map(row => row.id))
  picked.value = picked.value.filter(id => ids.has(id))
  if (menu.value && !ids.has(menu.value.row.id)) menu.value = undefined
})

async function run(name: string, action: () => Promise<void>) {
  if (checking.value) return false
  checking.value = name
  error.value = ''
  try {
    await action()
    return true
  } catch (cause) {
    error.value = errText(cause)
    return false
  } finally {
    checking.value = ''
  }
}

async function readStatus(distro = '') {
  if (!distro) targetError.value = ''
  try { statuses.value[distro] = await agyAction<AgyStatus>('status', { target: agyTarget(distro) }) }
  catch (cause) {
    delete statuses.value[distro]
    if (!distro) targetError.value = errText(cause)
  }
}

async function load() {
  await run('正在检查账号…', async () => {
    const revision = agyAccountsRevision.value
    const inventory = await agyAction<AgyInventory>('list')
    cleanupScanFailed.value = !!inventory.cleanupScanFailed
    cleanupPending.value = !!inventory.cleanupPending
    accounts.value = inventory.accounts
    inventoryRevision = revision
    distros.value = inventory.targets.distros
    discoveryError.value = inventory.targets.wslError ?? ''
    if (localTarget.value && !distros.value.includes(localTarget.value)) localTarget.value = ''
    await readStatus()
    const running = new Set(inventory.targets.runningDistros)
    for (const distro of Object.keys(statuses.value)) {
      if (distro && !running.has(distro)) delete statuses.value[distro]
    }
    for (const distro of running) await readStatus(distro)
  })
  loaded.value = true
}

async function retryCleanup() {
  if (checking.value) return
  retryingCleanup.value = true
  try { await load() }
  finally { retryingCleanup.value = false }
}

async function loadHistory() {
  if (historyBusy.value) return
  historyBusy.value = true
  historyError.value = ''
  try {
    history.value = await agyAction<AgyHistory>('history')
    historyUpdated.value = Date.now()
  } catch (cause) { historyError.value = errText(cause) }
  finally { historyBusy.value = false }
}

function openUsageSession(key: string) {
  sessionQuery.value = ''
  locateSession.value = key
  changeView('sessions')
}

function changeView(next: AgyView) {
  if (view.value === next) return
  view.value = next
  picked.value = []
  multi.value = false
  clearFilters()
  menu.value = undefined
  sortAnchor.value = undefined
}

function clearFilters() { searching.value = ''; filter.value = 'all'; filterTag.value = '' }

const focusAccount = useRecordFocus(visible)
onOpenRecord('antigravity', (id, session) => {
  if (session) return openUsageSession(id)
  changeView('accounts')
  clearFilters()
  previewId.value = id
  focusAccount(id)
})

function closeSort(restoreFocus = false) {
  if (restoreFocus) sortAnchor.value?.focus()
  sortAnchor.value = undefined
}

function onRowClick(row: AgyAccount) {
  if (multi.value) pick(row.id)
  else previewId.value = row.id
}

function pick(id: string) {
  picked.value = picked.value.includes(id) ? picked.value.filter(value => value !== id) : [...picked.value, id]
}

function selectAll() {
  picked.value = allPicked.value ? [] : visible.value.map(row => row.id)
}

function toggleMulti() {
  multi.value = !multi.value
  if (!multi.value) picked.value = []
}

function openAdd(initial: Method = 'local', account?: AgyAccount) {
  reauth.value = account
  menu.value = undefined
  error.value = ''
  jsonInput.value = ''
  localTarget.value = quotaTarget.value
  method.value = initial
  modal.value = 'add'
}

function openEdit(row: AgyAccount) {
  error.value = ''
  menu.value = undefined
  editRow.value = row
  editName.value = row.name ?? ''
  editNote.value = row.note ?? ''
  editTags.value = row.tags?.join('，') ?? ''
  modal.value = 'edit'
}

async function saveEdit() {
  const row = editRow.value
  if (!row) return
  const done = await run('正在保存账号…', async () => {
    accounts.value = await agyAction<AgyAccount[]>('updateAccount', {
      id: row.id, name: editName.value, note: editNote.value, tags: editTags.value.split(/[,，]+/),
    })
  })
  if (done) {
    modal.value = undefined
    toast.showToast('已保存账号信息')
  }
}

function openSwitch(row: AgyAccount, inWsl = false) {
  error.value = ''
  menu.value = undefined
  switchRow.value = row
  switchWsl.value = inWsl
  switchTarget.value = inWsl ? wslUsing(row)[0] ?? distros.value[0] ?? '' : ''
  modal.value = 'switch'
}

function closeModal() {
  if (checking.value && !authorization) return
  authorization?.abort()
  modal.value = undefined
}

async function addAccount(via: Method, file = false) {
  let importedIds: string[] | undefined
  const distro = localTarget.value
  const target = via === 'local' ? agyTarget(distro) : undefined
  const success = await run('正在导入账号…', async () => {
    const path = file ? await open({ title: '导入 Antigravity 账号', multiple: false,
      filters: [{ name: 'JSON', extensions: ['json'] }] }) : null
    if (file && !path) return
    const result = via === 'local'
      ? await agyAction<AgyImportResult>('importLocal', { target, id: reauth.value?.id })
        : path
          ? await agyAction<AgyImportResult>('importFile', { path })
          : await agyAction<AgyImportResult>('importJson', { content: jsonInput.value })
    accounts.value = result.accounts
    importedIds = result.importedIds
    if (via === 'local') await readStatus(distro)
  })
  if (success && importedIds) {
    modal.value = undefined
    jsonInput.value = ''
    toast.showToast(reauth.value ? 'Antigravity 账号已重新登录' : 'Antigravity 账号已导入')
    void refresh('import', importedIds, target)
  }
}

async function openAgyLogin() {
  if (checking.value) return
  const controller = new AbortController()
  const target = agyTarget(localTarget.value)
  const id = reauth.value?.id
  authorization = controller
  let loginId: string | undefined
  let importedIds: string[] | undefined
  await run('等待浏览器授权…', async () => {
    try {
      const session = await agyAction<{ loginId: string }>('openLogin', { target })
      loginId = session.loginId
      while (!controller.signal.aborted) {
        const { ready } = await agyAction<{ ready: boolean }>('loginStatus', { loginId })
        if (controller.signal.aborted) return
        if (ready) {
          authorization = undefined
          checking.value = '正在导入账号…'
          const result = await agyAction<AgyImportResult>('importLocal', { target, id, loginId })
          accounts.value = result.accounts
          importedIds = result.importedIds
          return
        }
        await new Promise<void>(resolve => setTimeout(resolve, 500))
      }
    } catch (cause) {
      if (!controller.signal.aborted) throw cause
    } finally {
      authorization = undefined
      if (loginId && !importedIds) {
        await agyAction('cancelLogin', { loginId }).catch(() => undefined)
      }
    }
  })
  if (importedIds) {
    modal.value = undefined
    toast.showToast(id ? 'Antigravity 账号已重新登录' : 'Antigravity 账号已添加')
    void refresh('import', importedIds, target)
  }
}

async function applySwitch() {
  if (!switchRow.value) return
  const row = switchRow.value
  const next = switchTarget.value
  await run('正在退出目标环境的 AGY 并切换账号…', async () => {
    const result = await agyAction<{ email: string }>('switch', {
      id: row.id, target: agyTarget(next),
    })
    modal.value = undefined
    previewId.value = row.id
    statuses.value[next] = { ...statuses.value[next], email: result.email, signedIn: true, version: statuses.value[next]?.version ?? '' }
    if (!next) targetError.value = ''
    toast.showToast(next ? `已在 WSL · ${next} 应用账号` : '已切换 Windows AGY 账号')
  })
}

async function copyEmail(row: AgyAccount) {
  menu.value = undefined
  try {
    await writeClipboardText(row.email)
    toast.showToast('已复制邮箱')
  } catch (cause) { toast.showToast(errText(cause), 'error') }
}

function ask(action: Action, ids: string[]) {
  if (!ids.length) return
  menu.value = undefined
  confirm.value = { action, ids: [...ids] }
}

async function mutate(action: 'recycle' | 'delete' | 'restore', ids: string[]) {
  if (!ids.length) return
  menu.value = undefined
  const done = await run('正在更新账号…', async () => {
    accounts.value = await agyAction<AgyAccount[]>(action, { ids })
  })
  if (done) {
    picked.value = picked.value.filter(id => !ids.includes(id))
    toast.showToast(action === 'restore' ? '账号已恢复' : action === 'recycle' ? '账号已移入回收站' : '账号已永久删除')
  }
}

async function applyConfirmation() {
  const pending = confirm.value
  confirm.value = undefined
  if (!pending) return
  if (pending.action !== 'export') return mutate(pending.action, pending.ids)
  await run('正在导出账号…', async () => {
    const path = await save({ defaultPath: pending.ids.length === 1 ? 'antigravity-account.json' : 'antigravity-accounts.json',
      filters: [{ name: 'JSON', extensions: ['json'] }] })
    if (!path) return
    await agyAction('export', { ids: pending.ids, path })
    toast.showToast(`已导出 ${pending.ids.length} 个账号`)
  })
}

const alerted = new Set<string>()
async function refresh(source: QuotaRefreshSource | 'automatic' | 'import', ids: string[], target = agyTarget(quotaTarget.value)) {
  const rows = saved.value.filter(row => ids.includes(row.id))
  if (!rows.length) return
  await run('正在刷新额度…', async () => {
    menu.value = undefined
    const manual = source !== 'automatic' && source !== 'import'
    let feedback: Promise<void> | undefined
    if (manual) {
      quotaRefresh.value = { source, accountId: source === 'account' ? rows[0].id : undefined }
      feedback = new Promise(resolve => setTimeout(resolve, 360))
    }
    let failed = 0
    let low = 0
    try {
      for (const [index, row] of rows.entries()) {
        if (!pageActive.value && source === 'automatic') break
        checking.value = `正在刷新额度 · ${index + 1} / ${rows.length}`
        refreshing.value = row.id
        try {
          accounts.value = await agyAction<AgyAccount[]>('quota', { id: row.id, target })
          delete rowErrors.value[row.id]
          const updated = accounts.value.find(account => account.id === row.id)
          if (updated && isLow(updated)) {
            if (!alerted.has(row.id)) low++
            alerted.add(row.id)
          } else { alerted.delete(row.id) }
        } catch (cause) {
          rowErrors.value[row.id] = errText(cause)
          failed++
        }
      }
    } finally {
      refreshing.value = ''
      if (feedback) await feedback
      quotaRefresh.value = undefined
    }
    if (failed) error.value = rows.length === 1 ? rowErrors.value[rows[0].id] : `${failed} 个账号刷新失败，原有额度已保留。`
    if (low) toast.showToast(`${low} 个账号的额度已达到低额阈值`, 'info')
    else if (!failed && manual) toast.showToast('额度已刷新')
  })
}

function refreshTimer() {
  if (!(pageActive.value && view.value === 'accounts' && !checking.value && !modal.value && document.visibilityState === 'visible')) return
  void refresh('automatic', saved.value.map(row => row.id))
}
let clock: ReturnType<typeof setInterval> | undefined
let auto: ReturnType<typeof setInterval> | undefined
function stopTimers() { clearInterval(clock); clearInterval(auto); clock = undefined; auto = undefined }
watch([pageActive, () => agyQuotaSettings.interval], ([visible, interval]) => {
  stopTimers()
  if (!visible) {
    menu.value = undefined
    sortAnchor.value = undefined
    return
  }
  now.value = Date.now()
  clock = setInterval(() => { now.value = Date.now() }, 30_000)
  if (interval > 0) auto = setInterval(refreshTimer, interval * 60_000)
}, { immediate: true })
onUnmounted(() => {
  authorization?.abort()
  stopTimers()
})
onMounted(() => { void loadAgyQuotaSettings().catch(() => {}); void load() })
</script>

<template>
  <div class="content-inner codex-content agy-page" :aria-busy="Boolean(checking)">
    <Teleport v-if="pageActive" :to="workspaceToolbarTarget" :disabled="!workspace" defer>
      <span v-if="!workspace" class="stage-title">Antigravity</span>
      <nav class="cx-tabs seg" :class="{ 'cx-header-tabs': workspace }" aria-label="Antigravity 视图">
        <button v-for="section in views" :key="section.id" class="cx-tab" :class="{ active: view === section.id }"
          :aria-pressed="view === section.id" type="button" @click="changeView(section.id)">{{ section.label }}</button>
      </nav>
      <div class="cx-band-controls bar-r">
        <AppliedFilter v-if="view === 'accounts'" module="antigravity" mode="account" v-model="searching" />
        <AppliedFilter v-if="view === 'sessions'" module="antigravity" v-model="sessionQuery"
          :mode="searchBody ? 'content' : 'title'" @mode="searchBody = $event === 'content'" />
        <div class="page-actions">
          <template v-if="view === 'accounts'">
            <button class="btn-secondary bar-btn cx-compact-action" :disabled="!visible.length && !multi" type="button"
              :title="multi ? '退出选择' : '选择'" :aria-label="multi ? '退出选择' : '选择'" @click="toggleMulti">
              <span class="cx-action-label">{{ multi ? '完成' : '选择' }}</span>
            </button>
            <button class="btn-secondary bar-btn cx-compact-action" :disabled="!saved.length || !!checking" type="button"
              :aria-busy="quotaRefresh?.source === 'all'" @click="refresh('all', saved.map(row => row.id))">
              <span class="quota-refresh-icon"><AppIcon :name="quotaRefresh?.source === 'all' ? 'spinner' : 'refresh'" :size="13" /></span>
              <span class="cx-action-label">{{ quotaRefresh?.source === 'all' ? '正在刷新' : '刷新配额' }}</span>
            </button>
            <CreateAction class="add-btn" label="添加账号" :disabled="!loaded || !!checking" @click="openAdd()" />
          </template>
          <button v-else-if="view === 'usage' || view === 'sessions'" class="btn-secondary bar-btn cx-refresh" type="button"
            :disabled="historyBusy" @click="loadHistory">{{ view === 'usage' ? '重新统计' : '刷新' }}</button>
          <button v-else class="btn-secondary bar-btn cx-refresh" type="button" aria-label="刷新" :disabled="!!checking" @click="load">
            <AppIcon name="refresh" :size="13" /><span class="cx-action-label">刷新</span>
          </button>
        </div>
      </div>
    </Teleport>

    <AgySessionsPanel v-if="view === 'sessions'" :report="history" :pending="historyBusy" :failure="historyError" :query="sessionQuery"
      :search-body="searchBody" :locate="locateSession" @retry="loadHistory" @located="locateSession = ''" />
    <AgyUsagePanel v-else-if="view === 'usage'" :report="history" :pending="historyBusy" :failure="historyError" :updated-at="historyUpdated" :active="pageActive"
      @retry="loadHistory" @session="openUsageSession" />
    <div v-else-if="!loaded" class="rcard-list" aria-hidden="true">
      <div v-for="n in 3" :key="n" class="rcard rcard-row acc-sk">
        <span class="skeleton-block"></span><span class="skeleton-line w40"></span>
      </div>
    </div>
    <template v-else>
      <p v-if="checking && !modal && !quotaRefresh && !retryingCleanup" class="switch-line" role="status"><AppIcon name="refresh" :size="12" />{{ checking }}</p>
      <p v-if="cleanupPending" class="agy-error" role="status">AGY 临时凭据清理尚未完成。切换账号时会自动重试。
        <button type="button" class="btn-secondary agy-retry-btn" :disabled="!!checking" :aria-busy="retryingCleanup" @click="retryCleanup">
          <span v-if="retryingCleanup" class="quota-refresh-icon"><AppIcon name="refresh" :size="12" /></span>
          <span>{{ retryingCleanup ? '正在清理…' : '重试清理' }}</span>
        </button>
      </p>
      <p v-if="cleanupScanFailed" class="agy-error" role="status">启动时无法检查部分 AGY 临时目录，请检查目录访问权限。</p>
      <p v-if="error && !modal && (saved.length || trash)" class="agy-error" role="alert">{{ error }}</p>

      <div v-if="trash" class="thr-view">
        <div v-if="!recycled.length" class="empty-state module-empty-state">
          <div class="empty-icon"><AppIcon name="trash" :size="24" /></div>
          <div class="empty-title">回收站是空的</div>
          <div class="empty-desc">已删除的账号会显示在这里，可恢复或彻底删除。</div>
        </div>
        <template v-else>
          <div class="thr-toolbar">
            <div class="thr-tabs seg"><span class="thr-tab active">账号 <span class="thr-tab-count">{{ recycled.length }}</span></span></div>
            <div class="thr-clear-actions">
              <button class="thr-empty-btn" type="button" :aria-pressed="multi" @click="toggleMulti">{{ multi ? '完成' : '选择' }}</button>
              <button class="thr-empty-btn danger" type="button" :disabled="!!checking" @click="ask('delete', recycled.map(row => row.id))">清空账号</button>
            </div>
          </div>
          <div class="rcard thr-list" aria-label="已删除账号">
            <article v-for="row in visible" :key="row.id" class="thr-row">
              <button v-if="multi" class="pick-box" :class="{ on: picked.includes(row.id) }" type="button" :aria-label="`选择 ${row.email}`"
                :aria-pressed="picked.includes(row.id)" @click="pick(row.id)"><AppIcon v-if="picked.includes(row.id)" name="check" :size="12" /></button>
              <div class="thr-main">
                <div class="thr-head"><span class="thr-title" :title="row.email">{{ row.email }}</span><span class="badge chip off">账号</span></div>
              </div>
              <div v-if="!multi" class="thr-acts">
                <button class="action-btn" type="button" :disabled="!!checking" @click="mutate('restore', [row.id])"><AppIcon name="undo" :size="13" />恢复</button>
                <button class="thr-del-btn" type="button" :aria-label="`彻底删除账号 ${row.email}`" :disabled="!!checking" @click="ask('delete', [row.id])"><AppIcon name="trash" :size="14" /></button>
              </div>
            </article>
          </div>
        </template>
      </div>

      <template v-else>
        <div v-if="saved.length > 1 || filtersActive" class="account-filters cx-quick-bar">
          <div class="cx-quick-pills" role="group" aria-label="快捷筛选">
            <button v-for="option in filters" :key="option.id" class="cx-pill" :class="{ on: filter === option.id }" type="button"
              :aria-pressed="filter === option.id" @click="filter = filter === option.id ? 'all' : option.id">
              {{ option.label }} <span class="cx-pill-num">{{ option.count }}</span>
            </button>
            <button v-if="filtersActive" class="filter-reset" type="button" @click="clearFilters">清除筛选</button>
          </div>
          <span v-if="filtersActive" class="cx-filter-count" role="status">{{ visible.length }} / {{ saved.length }} 个账号</span>
          <button class="cx-pill cx-quick-sort" type="button" aria-label="账号排序" aria-haspopup="menu"
            :aria-expanded="!!sortAnchor" @click="sortAnchor ? closeSort() : sortAnchor = $event.currentTarget as HTMLElement">
            排序：{{ sorts.find(option => option.value === sort)?.short }}<AppIcon name="chevDown" :size="10" />
          </button>
          <PopoverMenu v-if="sortAnchor && pageActive" :anchor="sortAnchor" :width="200" panel-class="codex-account-filters-menu" aria-label="账号排序" @close="closeSort(true)">
            <button v-for="option in sorts" :key="option.value" class="pop-item cx-sort-option" type="button" role="menuitemradio" :aria-checked="sort === option.value"
              @click="sort = option.value; closeSort(true)"><span>{{ option.label }}</span><AppIcon v-if="sort === option.value" name="check" :size="12" /></button>
            <template v-if="tags.length">
              <span class="pop-sep"></span>
              <button v-for="tag in ['', ...tags]" :key="tag" class="pop-item cx-sort-option" type="button" role="menuitemradio"
                :aria-checked="tag === filterTag" @click="filterTag = tag; closeSort(true)">{{ tag ? `#${tag}` : '全部标签' }}</button>
            </template>
          </PopoverMenu>
        </div>

        <section v-if="preview || !saved.length" class="cx-account-hero hero-deck" aria-label="账号预览">
          <div class="hero-top">
            <div class="cx-hero-identity">
              <div class="cx-hero-status" :class="previewTone">
                {{ heroLabel }}<template v-if="preview && wslUsing(preview).length"> · WSL 使用中</template>
              </div>
              <h2 :title="heroEmail">{{ heroEmail }}</h2>
              <div class="cx-hero-description">
                <span v-if="preview" class="badge chip off">Google</span>
                <span v-if="preview?.note || preview?.name" class="cx-hero-note">{{ preview.note || preview.name }}</span>
                <span v-for="tag in preview?.tags" :key="tag" class="chip cx-hero-tag" :title="tag">#{{ tag }}</span>
                <span v-if="current && preview !== current" :title="current.email">当前使用 {{ current.email }}</span>
              </div>
            </div>
            <AgyQuotaPanel :buckets="previewBuckets" :now="now" :pending="preview?.id === refreshing" :error="preview && rowErrors[preview.id]"
              class="cx-hero-quota" hero />
            <div class="cx-hero-reading" :class="previewTone">
              <span v-if="previewReading" class="mono">{{ previewReading.percentage }}<small>%</small></span>
              <span v-else class="mono">—</span>
              <span class="cx-trend-label">{{ previewReading?.label ?? '暂无配额读数' }}</span>
            </div>
          </div>
          <div class="hero-meta">
            <span v-if="status?.version">版本 <b class="mono">{{ status.version }}</b></span>
            <button v-if="localStatus?.signedIn && !saved.some(row => row.email === localStatus?.email)" class="action-btn" type="button" :disabled="!!checking" @click="openAdd('local')">导入当前登录</button>
            <button v-if="preview?.quota?.groups.length" class="action-btn agy-detail-toggle" type="button" :aria-expanded="showDetails" aria-controls="agy-quota-details"
              @click="showDetails = !showDetails">模型组配额 <AppIcon name="chevDown" :class="{ 'is-open': showDetails }" :size="11" /></button>
            <span v-if="preview?.quota?.source === 'google'" :title="preview.quota.cliWarning">Google 备用接口</span>
            <span v-if="preview?.quota?.updatedAt" class="hero-updated">额度更新 <b class="mono">{{ timestamp.format(preview.quota.updatedAt) }}</b></span>
          </div>
          <p v-if="targetError || discoveryError" class="agy-runtime-error" role="status">{{ [targetError, discoveryError].filter(Boolean).join(' · ') }}</p>
          <div v-if="showDetails && preview?.quota?.groups.length" id="agy-quota-details" class="agy-quota-groups">
            <section v-for="group in preview.quota.groups" :key="group.name">
              <h3>{{ group.name }}</h3>
              <AgyQuotaPanel :buckets="group.buckets" :now="now" />
            </section>
          </div>
        </section>

        <div v-if="!saved.length" class="empty-state module-empty-state compact-empty-state">
          <div v-if="error" class="empty-icon"><AppIcon name="alert" :size="24" /></div>
          <EmptyIllustration v-else icon="terminal" />
          <div class="empty-title">{{ error ? '无法加载 Antigravity 账号' : '还没有 Antigravity 账号' }}</div>
          <div class="empty-desc">{{ error || '登录或导入已有凭据，集中管理账号与配额。' }}</div>
          <div class="empty-actions">
            <button v-if="error" class="btn-secondary" type="button" @click="load">重试</button>
            <button v-else class="btn-primary" type="button" :disabled="!!checking" @click="openAdd()"><AppIcon name="plus" :size="14" />添加第一个账号</button>
          </div>
        </div>
        <div v-else-if="!visible.length" class="empty-state module-empty-state is-filter">
          <div class="empty-icon"><AppIcon name="searchEmpty" :size="24" /></div>
          <div class="empty-title">没有匹配的账号</div>
          <p class="empty-desc">调整搜索或筛选条件，查看其他账号。</p>
          <button class="action-btn" type="button" @click="clearFilters">清除筛选</button>
        </div>
        <div v-else class="rcard-list cx-account-list" aria-label="AGY 账号列表">
          <div class="cx-account-head" aria-hidden="true"><span>账号</span><span>登录方式</span><span>5H 额度</span><span>7D 额度</span><span>操作</span></div>
          <article v-for="row in visible" :key="row.id" class="acc-row" :data-record-id="row.id" tabindex="-1"
            :class="{ picked: picked.includes(row.id), 'is-current': row.id === current?.id, 'is-previewed': row.id === preview?.id }" @click="onRowClick(row)">
            <div class="acc-main">
              <div class="acc-row-mark">
                <button v-if="multi" class="pick-box" :class="{ on: picked.includes(row.id) }" type="button" :aria-label="`选择 ${row.email}`"
                  :aria-pressed="picked.includes(row.id)" @click.stop="pick(row.id)"><AppIcon v-if="picked.includes(row.id)" name="check" :size="12" /></button>
                <span v-else class="grid-slot acc-ico avatar" :class="{ on: row.id === current?.id }" aria-hidden="true">{{ accountInitials(row.email) }}</span>
              </div>
              <div class="acc-row-copy">
                <div class="acc-l1">
                  <button v-if="!multi" class="mail acc-preview" type="button" :aria-pressed="row.id === preview?.id" :title="row.email" @click.stop="onRowClick(row)">{{ row.email }}</button>
                  <span v-else class="mail" :title="row.email">{{ row.email }}</span>
                  <span class="acc-badges">
                    <span v-if="row.id === current?.id" class="badge chip own">当前</span>
                    <span v-if="wslUsing(row).length" class="badge chip off" :title="wslUsing(row).join(', ')">WSL</span>
                    <span v-if="rowErrors[row.id]" class="badge chip reauth warn" :title="rowErrors[row.id]">刷新失败</span>
                  </span>
                </div>
                <p v-if="row.note || row.name" class="acc-email" :title="row.note || row.name">{{ row.note || row.name }}</p>
                <p v-if="backgroundRefreshing === row.id || row.quota?.source === 'google'" class="acc-email" :title="row.quota?.cliWarning">
                  {{ backgroundRefreshing === row.id ? '正在刷新…' : 'Google 备用配额' }}
                </p>
              </div>
            </div>
            <div class="acc-plan"><span class="badge chip off">Google</span></div>
            <AgyQuotaPanel :buckets="agyQuotaWindows(row)" :now="now" :error="rowErrors[row.id]" :pending="row.id === refreshing" compact />
            <span class="acc-acts">
              <button v-if="!multi" class="action-btn" :class="{ primary: row.id !== current?.id }" type="button" :disabled="!!checking"
                :aria-label="row.id === current?.id ? '重新应用' : '切换账号'" @click.stop="openSwitch(row)">{{ row.id === current?.id ? '重用' : '切换' }}</button>
              <button class="ib acc-more" type="button" :disabled="!!checking" :aria-busy="quotaRefresh?.accountId === row.id"
                :aria-label="quotaRefresh?.accountId === row.id ? `${row.email}正在刷新配额` : `${row.email}的更多操作`"
                :title="quotaRefresh?.accountId === row.id ? '正在刷新' : '更多操作'" :aria-expanded="menu?.row.id === row.id"
                @click.stop="menu = menu?.row.id === row.id ? undefined : { row, anchor: $event.currentTarget as HTMLElement }">
                <AppIcon v-if="quotaRefresh?.accountId === row.id" class="quota-refresh-icon" name="spinner" :size="15" />
                <AppIcon v-else name="dots" :size="15" />
              </button>
            </span>
          </article>
        </div>

        <PopoverMenu v-if="menu && pageActive" :anchor="menu.anchor" :width="184" panel-class="codex-account-menu" aria-label="账号操作" @close="menu = undefined">
          <button class="pop-item" type="button" role="menuitem" @click="refresh('account', [menu.row.id])"><AppIcon name="refresh" :size="14" />刷新配额</button>
          <button v-if="distros.length" class="pop-item" type="button" role="menuitem" @click="openSwitch(menu.row, true)">
            <AppIcon name="terminal" :size="14" />在 WSL 中使用
          </button>
          <button class="pop-item" type="button" role="menuitem" @click="openAdd('local', menu.row)"><AppIcon name="user" :size="14" />重新登录</button>
          <span class="pop-sep"></span>
          <button class="pop-item" type="button" role="menuitem" @click="openEdit(menu.row)"><AppIcon name="edit" :size="14" />名称与备注</button>
          <button class="pop-item" type="button" role="menuitem" @click="copyEmail(menu.row)"><AppIcon name="copy" :size="14" />复制邮箱</button>
          <button class="pop-item" type="button" role="menuitem" @click="ask('export', [menu.row.id])"><AppIcon name="download" :size="14" />导出 JSON</button>
          <span class="pop-sep"></span>
          <button class="pop-item danger" type="button" role="menuitem" @click="ask('recycle', [menu.row.id])"><AppIcon name="trash" :size="14" />删除</button>
        </PopoverMenu>
      </template>

      <div v-if="multi" class="batch-dock" aria-label="批量操作">
        <span class="dock-count">已选 {{ picked.length }} 条</span>
        <button class="dock-btn" type="button" :disabled="!visible.length || !!checking" @click="selectAll"><AppIcon name="checkall" :size="12" />{{ allPicked ? '取消全选' : filtersActive ? '全选筛选结果' : '全选' }}</button>
        <button v-if="!trash" class="dock-btn" type="button" :disabled="!picked.length || !!checking" :aria-busy="quotaRefresh?.source === 'selected'"
          @click="refresh('selected', picked)">
          <AppIcon class="quota-refresh-icon" :name="quotaRefresh?.source === 'selected' ? 'spinner' : 'refresh'" :size="12" />{{ quotaRefresh?.source === 'selected' ? '正在刷新' : '刷新配额' }}
        </button>
        <button class="dock-btn" type="button" :disabled="!picked.length || !!checking" @click="ask('export', picked)"><AppIcon name="download" :size="12" />导出所选 JSON</button>
        <span class="dock-sep"></span>
        <button v-if="trash" class="dock-btn" type="button" :disabled="!picked.length || !!checking" @click="mutate('restore', picked)"><AppIcon name="undo" :size="12" />恢复选中</button>
        <button class="dock-btn danger" type="button" :disabled="!picked.length || !!checking" @click="ask(trash ? 'delete' : 'recycle', picked)"><AppIcon name="trash" :size="12" />{{ trash ? '永久删除' : '删除选中' }}</button>
        <button class="dock-btn" type="button" @click="toggleMulti"><AppIcon name="check" :size="12" />完成</button>
      </div>
    </template>

    <CodexAccountConfirm v-if="pageActive && modal === 'switch' && switchRow" :title="switchTitle" :action="switchWsl ? '应用到 WSL' : '切换'"
      :busy="!!checking" :disabled="switchWsl && !switchTarget" :stage="checking" :error="error" @close="closeModal" @confirm="applySwitch">
      <p class="confirm-copy">{{ switchWsl ? '将此账号应用到 WSL' : '将 Windows 账号切换为' }} <b>{{ switchRow.email }}</b>。</p>
      <div v-if="switchWsl" class="switch-scopes">
        <div class="switch-scope">
          <span>发行版</span>
          <OptionSelect :model-value="switchTarget" :options="switchOptions" aria-label="WSL 发行版"
            :disabled="!!checking" match-width @update:model-value="switchTarget = String($event)" />
        </div>
        <p v-if="statuses[switchTarget]?.email" class="switch-scope"><span>当前账号</span><span>{{ statuses[switchTarget].email }}</span></p>
      </div>
      <p class="switch-note warn"><AppIcon name="alert" :size="12" /><span>确认后将自动{{ switchWsl ? '退出所选发行版当前用户的' : '结束当前 Windows 登录会话中的' }} AGY 进程。正在执行的任务会中断，请先保存工作。</span></p>
    </CodexAccountConfirm>

    <Teleport to="body">
      <ConfirmDialog :dialog="confirmDialog" @confirm="applyConfirmation" @cancel="confirm = undefined" />
      <Transition name="dialog">
        <div v-if="showAdd" class="dialog-overlay" @click.self="closeModal">
          <section ref="dialogElement" class="dialog auth-dialog" role="dialog" aria-modal="true" :aria-label="authTitle" :aria-busy="!!checking"
            tabindex="-1" @keydown.tab="trapFocus">
            <header class="dialog-header">
              <h3>{{ authTitle }}</h3>
              <button class="dialog-close" type="button" aria-label="关闭" @click="closeModal"><AppIcon name="x" :size="16" /></button>
            </header>
            <template v-if="modal === 'edit'">
              <div class="dialog-body auth-content">
                <div class="form-group"><label for="agy-name">名称</label><input id="agy-name" v-model="editName" maxlength="80" /></div>
                <div class="form-group"><label for="agy-note">备注</label><textarea id="agy-note" v-model="editNote" maxlength="500" rows="2" /></div>
                <div class="form-group"><label for="agy-tags">标签（逗号分隔）</label><input id="agy-tags" v-model="editTags" /></div>
                <p v-if="error" class="dialog-err" role="alert">{{ error }}</p>
              </div>
              <footer class="dialog-footer">
                <button class="btn-secondary" type="button" @click="closeModal">取消</button>
                <button class="btn-primary" type="button" :disabled="!!checking" @click="saveEdit">保存</button>
              </footer>
            </template>
            <template v-else>
            <div v-if="!reauth" class="auth-tabs modal-tabs" role="tablist" aria-label="账号添加方式">
              <button v-for="tab in (['local', 'json'] as const)" :id="`agy-auth-${tab}`" :key="tab" type="button" role="tab"
                :aria-selected="method === tab" aria-controls="agy-auth-content" :disabled="!!checking" @click="method = tab">
                {{ tab === 'local' ? '本机登录' : '导入凭据' }}
              </button>
            </div>
            <div id="agy-auth-content" class="dialog-body auth-content" role="tabpanel" :aria-labelledby="`agy-auth-${method}`">
              <div v-if="method === 'local'" class="form-group">
                <label for="agy-local-runtime">读取登录的环境</label>
                <OptionSelect id="agy-local-runtime" :model-value="localTarget" :options="targets"
                  :disabled="!!checking" :menu-width="200" @update:model-value="localTarget = String($event)" />
                <p class="lead">{{ reauth ? `请在浏览器授权 ${reauth.email}。` : `可导入 ${localLabel} 的当前登录，或在浏览器授权新账号。` }}</p>
              </div>
              <div v-else class="form-group">
                <label for="agy-auth-json-input">账号 JSON</label><textarea id="agy-auth-json-input" v-model="jsonInput" class="account-json-input" :disabled="!!checking" rows="4" spellcheck="false" placeholder="粘贴账号 JSON 或选择文件" />
              </div>
              <p v-if="checking" class="login-state" role="status"><span class="chip">{{ checking }}</span></p>
              <p v-if="error" class="dialog-err" role="alert">{{ error }}</p>
            </div>
            <footer class="dialog-footer">
              <button class="btn-secondary" type="button" @click="closeModal">取消</button>
              <button v-if="method === 'local'" class="btn-primary" type="button" :disabled="!!checking" @click="openAgyLogin">授权新账号</button>
              <button v-else class="btn-secondary" type="button" :disabled="!!checking" @click="addAccount('json', true)">选择 JSON 文件</button>
              <button :class="method === 'local' ? 'btn-secondary' : 'btn-primary'" type="button"
                :disabled="!!checking || (method === 'json' && !jsonInput.trim())"
                @click="addAccount(method)">{{ method === 'local' ? '导入当前登录' : '导入账号' }}</button>
            </footer>
            </template>
          </section>
        </div>
      </Transition>
    </Teleport>
  </div>
</template>

<style scoped src="../components/shared/account-workspace.css"></style>
<style scoped src="../components/shared/account-trash.css"></style>
<style scoped src="../components/shared/account-auth-tabs.css"></style>
<style scoped src="../components/shared/account-auth-dialog.css"></style>
<style scoped src="../components/shared/account-credentials-input.css"></style>

<style scoped>
.agy-error { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 0 0 10px; color: var(--danger); font-size: var(--text-xs); overflow-wrap: anywhere; }
.agy-error .btn-secondary { display: inline-flex; align-items: center; gap: 5px; height: 24px; min-height: 24px; padding: 0 9px; font-size: var(--text-xs); }
.agy-search-mode { padding-inline: 7px; white-space: nowrap; cursor: pointer; }
.agy-runtime-error { margin: 0; color: var(--text-secondary); font-size: var(--text-xs); overflow-wrap: anywhere; }
.agy-detail-toggle { display: inline-flex; gap: 4px; align-items: center; }
.agy-detail-toggle .is-open { transform: rotate(180deg); }
.agy-quota-groups { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 240px), 1fr)); gap: 16px; }
.agy-quota-groups h3 { margin: 0 0 5px; font-size: var(--text-xs); font-weight: var(--weight-semibold); }
.thr-tabs .thr-tab { cursor: default; }
.auth-dialog .dialog-footer { flex-wrap: wrap; }
.switch-scope :deep(.select) { min-width: 0; max-width: 100%; }
#agy-local-runtime { margin-bottom: 8px; }
@media (max-width: 760px) {
  .agy-page .batch-dock { flex-wrap: wrap; gap: 4px; }
}
</style>
