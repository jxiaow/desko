<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import type { CodexSessionRecord, CodexSessionTokenStats } from '../../services/api/codex'
import { codexApi } from '../../services/api/codex'
import { errText } from '../../services/api/backup'
import {
  loadSessionTokens,
  loadSessions,
  matchesSessionEnvironment,
  moveSessionToTrash,
  moveSessionsToTrash,
  sessionDirectoryFilter,
  sessionEnvironmentFilter,
  sessionEnvironmentOptions,
  sessionOpenId,
  sessionQuery,
  sessionSearchMode,
  sessionTokens,
  sessionTokensLoaded,
  sessionTokensPending,
  sessionTokensError,
  sessions,
  sessionsBusy,
  sessionsError,
  sessionsLoaded,
} from '../../services/codexState'
import { useConfirmStore } from '../../stores/confirm'
import { useToastStore } from '../../stores/toast'
import AppIcon from '../shared/AppIcon.vue'
import OptionSelect from '../shared/OptionSelect.vue'
import PopoverMenu from '../shared/PopoverMenu.vue'
import CodexSessionDetail from './CodexSessionDetail.vue'
import CodexUsageNotes from './CodexUsageNotes.vue'
import CodexLoadingSkeleton from './CodexLoadingSkeleton.vue'
import { formatTokenCount as compact, formatUsageCost, formatUsageCostDetail } from '../../utils/codexUsage'
import { isWebRuntime } from '../../services/runtime'
import { invoke } from '../../services/transport'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { usePageAutoRefresh } from '../../composables/usePageAutoRefresh'
import { useCopyFeedback } from '../../composables/useCopyFeedback'
import { writeClipboardText } from '../../utils/clipboard'

const props = defineProps<{ locateSessionId?: string }>()
const emit = defineEmits<{ located: [] }>()

const toastStore = useToastStore()
const confirmStore = useConfirmStore()
let active = true
const webRuntime = isWebRuntime()
const viewElement = ref<HTMLElement | null>(null)
const previewDismissed = ref(false)
const wideSessionView = ref(false)
watch(viewElement, (element, _, onCleanup) => {
  if (webRuntime || !element || typeof ResizeObserver === 'undefined') return
  const updateWidth = (width: number) => { wideSessionView.value = window.innerWidth > 760 && width >= 500 }
  updateWidth(element.getBoundingClientRect().width)
  const observer = new ResizeObserver(([entry]) => updateWidth(entry.contentRect.width))
  observer.observe(element)
  onCleanup(() => observer.disconnect())
}, { flush: 'post' })
const sessionFile = ref<{ title: string; content: string } | null>(null)
const fileDialog = ref<HTMLElement | null>(null)
const { trapFocus: trapFileFocus } = useDialogFocus(fileDialog, { when: () => !!sessionFile.value })
useEscapeClose(() => { sessionFile.value = null }, () => sessionFile.value !== null)
async function readSessionFile(session: CodexSessionRecord) {
  await runOnSession(session.sessionId, async () => {
    try {
      const content = await invoke<string>('web_codex_read_session', { sessionId: session.sessionId })
      if (active) sessionFile.value = { title: titleText(session), content }
    } catch (e) { if (active) toastStore.showToast(errText(e), 'error') }
  })
}
function downloadSessionFile() {
  if (!sessionFile.value) return
  const url = URL.createObjectURL(new Blob([sessionFile.value.content], { type: 'application/x-ndjson' }))
  const link = document.createElement('a')
  link.href = url
  link.download = 'codex-session.jsonl'
  link.click()
  setTimeout(() => URL.revokeObjectURL(url), 60_000)
}

/** 返回页面保留筛选与选中会话；刷新不改变列表布局。 */
let locationReady = false
let locationHandled = false
async function locateRequestedSession() {
  const id = props.locateSessionId
  if (!active || !locationReady || locationHandled || !id || sessionsBusy.value || sessionsError.value) return
  locationHandled = true
  const target = sessions.value.find(session => session.sessionId === id)
  if (target) {
    if (!matchesSessionEnvironment(target, sessionEnvironmentFilter.value)) sessionEnvironmentFilter.value = ''
    sessionDirectoryFilter.value = null
    await nextTick()
    if (!active) return
    sessionOpenId.value = id
    await nextTick()
    if (!active) return
    const row = Array.from(document.querySelectorAll<HTMLButtonElement>('.sess-row')).find(row => row.dataset.sid === id)
    row?.focus({ preventScroll: true })
    row?.scrollIntoView({ block: 'nearest' })
  } else {
    previewDismissed.value = true
    sessionOpenId.value = ''
    toastStore.showToast('这条会话已不在当前本地目录中', 'error')
  }
  emit('located')
}
onMounted(async () => {
  void invoke<string>('get_setting', { key: 'codex_session_windows_temp_dir' })
    .then(value => { if (active && typeof value === 'string') windowsTempRoot.value = value })
    .catch(() => {})
  await loadSessions({ background: sessionsLoaded.value })
  locationReady = true
  void locateRequestedSession()
})
watch(() => props.locateSessionId, id => {
  if (!id) return
  locationHandled = false
  void locateRequestedSession()
}, { flush: 'post' })
watch([sessionsBusy, sessions, sessionsError], () => { void locateRequestedSession() }, { flush: 'post' })
usePageAutoRefresh(() => loadSessions({ background: true }), () => sessionsBusy.value || sessionTokensPending.value.size > 0 || !!busyId.value || debounce !== null)

/** token 合计：known 用来区分「一条都没取到」与「真的没有用量」 */
interface TokenSum {
  input: number
  cached: number
  cacheWrite: number
  output: number
  reasoning: number
  total: number
  known: number
  requests: number
  cost: number | null
}

const emptySum = (): TokenSum => ({
  input: 0,
  cached: 0,
  cacheWrite: 0,
  output: 0,
  reasoning: 0,
  total: 0,
  known: 0,
  requests: 0,
  cost: 0,
})

function addSum(acc: TokenSum, t: CodexSessionTokenStats): void {
  acc.input += t.inputTokens
  acc.cached += t.cachedInputTokens
  acc.cacheWrite += t.cacheWriteInputTokens
  acc.output += t.outputTokens
  acc.reasoning += t.reasoningOutputTokens
  acc.total += t.totalTokens
  acc.known += 1
  acc.requests += t.requestCount
  acc.cost = acc.cost != null && t.estimatedCostUsd != null ? acc.cost + t.estimatedCostUsd : null
}

const TEMP_DIRECTORY_GROUP = '[temporary]'
const PROJECT_DIRECTORIES = '[projects]'
const windowsTempRoot = ref('')
function isTempDirectory(cwd: string): boolean {
  const path = cwd.trim().replaceAll('\\', '/').replace(/^\/\/(?:wsl\.localhost|wsl\$)\/[^/]+/i, '')
  if (/^[a-z]:\//i.test(path) || path.startsWith('//')) {
    const normalized = path.toLowerCase().replace(/\/+$/, '')
    const root = windowsTempRoot.value.replaceAll('\\', '/').toLowerCase().replace(/\/+$/, '')
    if (root && (normalized === root || normalized.startsWith(root + '/'))) return true
    return /^[a-z]:\/(?:users\/[^/]+\/appdata\/local|windows)\/temp(?:\/|$)/i.test(normalized)
  }
  return /^(?:\/private)?\/(?:var\/)?tmp(?:\/|$)/.test(path)
}

const environmentOptions = computed(() => [
  { value: '', label: '全部环境' },
  ...sessionEnvironmentOptions.value.map(value => ({ value, label: value })),
])
const environmentSessions = computed(() => sessions.value.filter(session =>
  matchesSessionEnvironment(session, sessionEnvironmentFilter.value)))

const groups = computed(() => {
  const byCwd = new Map<
    string,
    { key: string; name: string; cwd: string; items: CodexSessionRecord[]; recent: number }
  >()
  for (const s of environmentSessions.value) {
    const key = isTempDirectory(s.cwd) ? TEMP_DIRECTORY_GROUP : s.cwd.trim() || '∅'
    let g = byCwd.get(key)
    if (!g) {
      g = { key, name: groupName(s), cwd: s.cwd.trim(), items: [], recent: 0 }
      byCwd.set(key, g)
    }
    g.items.push(s)
    g.recent = Math.max(g.recent, s.updatedAt ?? 0)
  }
  return [...byCwd.values()].sort((a, b) => b.recent - a.recent)
})

/** 分组标题优先官方项目名，缺失时回退目录末段——与官方客户端的侧栏同一读法 */
function groupName(s: CodexSessionRecord): string {
  if (isTempDirectory(s.cwd)) return '临时目录'
  const named = (s.projectName || '').trim()
  if (named) return named
  const seg = s.cwd.replace(/[\\/]+$/, '').split(/[\\/]/).filter(Boolean)
  return seg.length ? seg[seg.length - 1] : '未知目录'
}

const notesAnchor = ref<HTMLElement | null>(null)
const directoryAnchor = ref<HTMLElement | null>(null)
const directoryOptions = computed(() => {
  const options = [{ value: '*', label: '全部目录', name: '全部', count: environmentSessions.value.length }, ...groups.value.map(g => ({
    value: g.key, name: g.name, count: g.items.length, label: g.key === TEMP_DIRECTORY_GROUP ? g.name : `${g.name} — ${g.cwd || '未知目录'}`,
  }))]
  const temporary = groups.value.find(group => group.key === TEMP_DIRECTORY_GROUP)
  if (temporary || sessionDirectoryFilter.value === PROJECT_DIRECTORIES) {
    options.splice(1, 0, { value: PROJECT_DIRECTORIES, label: '排除临时目录', name: '排除临时目录', count: environmentSessions.value.length - (temporary?.items.length ?? 0) })
  }
  const chosen = sessionDirectoryFilter.value
  if (chosen !== null && !options.some(option => option.value === chosen)) {
    const name = chosen === TEMP_DIRECTORY_GROUP ? '临时目录' : chosen === '∅' ? '未知目录' : chosen
    options.push({ value: chosen, label: name, name, count: 0 })
  }
  return options
})
const chosenDirectory = computed(() => directoryOptions.value.find(option => option.value === (sessionDirectoryFilter.value ?? '*')))
function pickDirectory(value: string) {
  directoryAnchor.value?.focus()
  directoryAnchor.value = null
  setDirectory(value)
}
const scopedGroups = computed(() => sessionDirectoryFilter.value === null
  ? groups.value : groups.value.filter(group => sessionDirectoryFilter.value === PROJECT_DIRECTORIES
    ? group.key !== TEMP_DIRECTORY_GROUP : group.key === sessionDirectoryFilter.value))
const visibleSessions = computed(() => scopedGroups.value.flatMap(group => group.items)
  .sort((a, b) => (b.updatedAt ?? 0) - (a.updatedAt ?? 0)))
const allSum = computed(() => {
  const acc = emptySum()
  for (const session of visibleSessions.value) {
    const stats = sessionTokens.value[session.sessionId]
    if (stats) addSum(acc, stats)
    else if (sessionTokensLoaded.value.has(session.sessionId)) acc.known += 1
  }
  return acc
})

const SESSION_BATCH_SIZE = 80
const renderedCount = ref(SESSION_BATCH_SIZE)
const renderedSessions = computed(() => visibleSessions.value.slice(0, renderedCount.value))
const loadMoreButton = ref<HTMLButtonElement | null>(null)
function loadMoreSessions() {
  renderedCount.value = Math.min(renderedCount.value + SESSION_BATCH_SIZE, visibleSessions.value.length)
}
watch(loadMoreButton, (button, _, onCleanup) => {
  if (!button) return
  const observer = new IntersectionObserver(entries => {
    if (entries.some(entry => entry.isIntersecting)) loadMoreSessions()
  })
  observer.observe(button)
  onCleanup(() => observer.disconnect())
}, { flush: 'post' })

const selected = computed(() => {
  const opened = visibleSessions.value.find(session => session.sessionId === sessionOpenId.value)
  return opened ?? (wideSessionView.value && !previewDismissed.value ? visibleSessions.value[0] ?? null : null)
})
watch([selected, visibleSessions], ([session, list]) => {
  if (session) renderedCount.value = Math.max(renderedCount.value, list.indexOf(session) + 1)
})
watch(() => selected.value?.sessionId, id => {
  if (!webRuntime || !id) return
  const back = viewElement.value?.querySelector<HTMLButtonElement>('.sess-mobile-back')
  if (back?.getClientRects().length) back.focus({ preventScroll: true })
}, { flush: 'post' })
function setDirectory(value: string | number) {
  sessionDirectoryFilter.value = value === '*' ? null : String(value)
}
function setEnvironment(value: string | number) {
  sessionEnvironmentFilter.value = String(value)
  sessionDirectoryFilter.value = null
}
watch([sessionEnvironmentFilter, sessionDirectoryFilter], () => {
  renderedCount.value = SESSION_BATCH_SIZE
  sessionOpenId.value = ''
})
function selectSession(session: CodexSessionRecord) {
  if (selected.value?.sessionId === session.sessionId) { void closeDetail(); return }
  sessionOpenId.value = session.sessionId
  void loadSessionTokens([session.sessionId])
}
async function closeDetail() {
  const id = selected.value?.sessionId
  previewDismissed.value = true
  sessionOpenId.value = ''
  await nextTick()
  if (!active) return
  Array.from(document.querySelectorAll<HTMLButtonElement>('.sess-row')).find(row => row.dataset.sid === id)?.focus({ preventScroll: true })
}
useEscapeClose(() => { void closeDetail() }, () => !!selected.value && !sessionFile.value)
watch(sessions, () => {
  if (sessionOpenId.value && !sessions.value.some(s => s.sessionId === sessionOpenId.value)) sessionOpenId.value = ''
})
function trashCurrentDirectory() {
  if (sessionDirectoryFilter.value !== null) void askTrashDirectory(sessionDirectoryFilter.value === '∅' ? '' : sessionDirectoryFilter.value)
}
const canTrashCurrentDirectory = computed(() => {
  const directory = sessionDirectoryFilter.value
  return directory !== null && directory !== TEMP_DIRECTORY_GROUP && directory !== PROJECT_DIRECTORIES
    && (!sessionEnvironmentFilter.value || sessionEnvironmentFilter.value === '本机')
})

const kindLabel = (kind: string) => (kind === 'subagent' ? '子代理' : kind === 'external' ? '外部' : '')

const titleText = (s: CodexSessionRecord) => {
  const title = s.title.trim()
  return !title || title === s.sessionId ? '未命名会话' : title
}
const isWsl = (s: CodexSessionRecord) => s.locations?.some(location => location.wsl) ?? false

const pad = (n: number) => String(n).padStart(2, '0')

/** 上次使用只到分：秒级抖动在这一档没有信息量 */
function whenText(sec: number | null | undefined): string {
  if (!sec) return ''
  const d = new Date(sec * 1000)
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}

const statsOf = (id: string) => sessionTokens.value[id]
const tokensBusy = computed(() => sessionTokensPending.value.size > 0)
const tokensRead = (id: string) => !!statsOf(id) || sessionTokensLoaded.value.has(id)

/** 官方把每轮重发的上下文全记进 inputTokens；减掉缓存命中得到未命中缓存的输入，并不等同于用户新写的内容 */
const netInput = (t: NonNullable<ReturnType<typeof statsOf>>) => Math.max(t.inputTokens - t.cachedInputTokens, 0)
const num = (v: number) => v.toLocaleString()

/** 明细同样换算单位，完整计数放在数字提示里用于核对。 */
function tokenFacts(id: string): Array<[string, number]> {
  const t = statsOf(id)
  if (!t) return []
  return [
    ['净输入', netInput(t)],
    ['缓存命中', t.cachedInputTokens],
    ['缓存写入', t.cacheWriteInputTokens],
    ['输出', t.outputTokens],
    ['其中推理', t.reasoningOutputTokens],
    ['累计用量', t.totalTokens],
  ]
}

const sumReady = computed(() => allSum.value.known === visibleSessions.value.length)
const sumCompositionText = computed(() => {
  const a = allSum.value
  return `净输入 ${compact(a.input - a.cached)} · 输出 ${compact(a.output)} · 缓存命中 ${compact(a.cached)}`
})
const sumText = computed(() => {
  const a = allSum.value
  return `累计 ${compact(a.total)} tokens（${sumCompositionText.value}）· ${num(a.requests)} 次请求 · 估算金额 ${formatUsageCost(a.cost)}`
})

let debounce: ReturnType<typeof setTimeout> | null = null
// 空关键词的标题/正文模式查询完全相同；只在有效查询发生变化时刷新。
watch(() => {
  const query = sessionQuery.value.trim()
  return query ? JSON.stringify([sessionSearchMode.value, query]) : ''
}, () => {
  renderedCount.value = SESSION_BATCH_SIZE
  sessionOpenId.value = ''
  if (debounce) clearTimeout(debounce)
  debounce = setTimeout(() => {
    debounce = null
    void loadSessions()
  }, 300)
})
onUnmounted(() => {
  active = false
  if (debounce) clearTimeout(debounce)
})

/** 删除与开文件都是重 I/O 的官方目录动作：一次只允许一条在飞 */
const busyId = ref('')

async function runOnSession(id: string, fn: () => Promise<void>) {
  if (!active || busyId.value) return
  busyId.value = id
  try {
    await fn()
  } finally {
    busyId.value = ''
  }
}

/** 确认框与列表使用同一标题，便于核对要删除的会话。 */
function rowLabel(s: CodexSessionRecord): string {
  return titleText(s)
}

function askTrash(s: CodexSessionRecord) {
  confirmStore.showConfirm(
    '移到回收站',
    `将「${rowLabel(s)}」移入回收站？可恢复。运行中的 Codex 需重启后同步列表。`,
    () => {
      void runOnSession(s.sessionId, async () => {
        try {
          const message = await moveSessionToTrash(s.sessionId)
          if (!active) return
          toastStore.showToast(message)
          if (sessionOpenId.value === s.sessionId) sessionOpenId.value = ''
        } catch (e) {
          if (active) toastStore.showToast(errText(e), 'error')
        }
      })
    },
  )
}

async function askTrashDirectory(cwd: string) {
  const environment = sessionEnvironmentFilter.value
  await runOnSession('directory:' + cwd, async () => {
    try {
      // 搜索只影响展示；目录操作先读取完整列表，并在确认中明确数量和路径。
      const records = await codexApi.listSessions()
      if (!active) return
      const ids = records.filter(s => s.cwd.trim() === cwd.trim() && !isWsl(s)
        && matchesSessionEnvironment(s, environment)).map(s => s.sessionId)
      if (!ids.length) { toastStore.showToast('此目录没有可移入回收站的会话'); return }
      confirmStore.showConfirm('将目录会话移到回收站',
        `将「${cwd || '未知目录'}」下的 ${ids.length} 条会话移入回收站？包含搜索未显示的会话，可从回收站恢复。不会删除项目文件。`,
        () => { void runOnSession('directory:' + cwd, async () => {
          try {
            const message = await moveSessionsToTrash(ids)
            if (!active) return
            if (ids.includes(sessionOpenId.value)) sessionOpenId.value = ''
            toastStore.showToast(message)
          } catch (e) { if (active) toastStore.showToast(errText(e), 'error') }
        }) })
    } catch (e) { if (active) toastStore.showToast(errText(e), 'error') }
  })
}

function openVia(fn: (id: string) => Promise<void>, id: string, failText: string) {
  void runOnSession(id, async () => {
    try {
      await fn(id)
    } catch (e) {
      if (active) toastStore.showToast(errText(e) || failText, 'error')
    }
  })
}

const { copied, showCopied } = useCopyFeedback()
async function copySessionValue(value: string, label: string, key = `list:${value}`) {
  try {
    await writeClipboardText(value)
    if (active) {
      showCopied(key)
      toastStore.showToast(`${label}已复制`)
    }
  } catch (error) {
    if (active) toastStore.showToast(errText(error), 'error')
  }
}

function onListKeydown(e: KeyboardEvent) {
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
  const list = visibleSessions.value
  if (!list.length) return
  e.preventDefault()
  const idx = list.findIndex(s => s.sessionId === sessionOpenId.value)
  const nextIdx = e.key === 'ArrowDown'
    ? (idx < 0 ? 0 : Math.min(idx + 1, list.length - 1))
    : (idx <= 0 ? 0 : idx - 1)
  const target = list[nextIdx]
  if (!target) return
  sessionOpenId.value = target.sessionId
  void loadSessionTokens([target.sessionId])
  void nextTick(() => {
    const row = Array.from(document.querySelectorAll<HTMLButtonElement>('.sess-row')).find(r => r.dataset.sid === target.sessionId)
    row?.focus({ preventScroll: true })
    row?.scrollIntoView({ block: 'nearest' })
  })
}
</script>

<template>
  <div ref="viewElement" class="sess-view" :aria-busy="sessionsBusy || tokensBusy">
    <CodexLoadingSkeleton v-if="sessionsBusy && !sessions.length && !sessionEnvironmentFilter && sessionDirectoryFilter === null" variant="sessions" />

    <div v-else-if="sessionsError && !sessions.length && !sessionEnvironmentFilter && sessionDirectoryFilter === null" class="empty-state module-empty-state">
      <div class="empty-icon"><AppIcon name="alert" :size="24" /></div>
      <h1 class="empty-title">读不到官方会话目录</h1>
      <div class="empty-desc" :title="sessionsError">{{ sessionsError }}</div>
      <button class="action-btn primary" type="button" @click="loadSessions()">重试</button>
    </div>

    <div v-else-if="!sessions.length && !sessionEnvironmentFilter && sessionDirectoryFilter === null" class="empty-state module-empty-state">
      <div class="empty-icon"><AppIcon name="navCodex" :size="24" /></div>
      <h1 class="empty-title">
        {{ sessionQuery.trim() ? (sessionSearchMode === 'content' ? '没有正文匹配的会话' : '没有标题匹配的会话') : '官方 Codex 还没有会话记录' }}
      </h1>
      <div class="empty-desc">
        {{ sessionQuery.trim() ? '更换关键词或清空搜索。' : '在 Codex 中开始一次对话，会话记录会自动显示在这里。' }}
      </div>
      <div v-if="sessionQuery.trim()" class="empty-actions"><button class="btn-secondary" type="button" @click="sessionQuery = ''">清空会话搜索</button></div>
    </div>

    <div v-else class="sess-page">
      <p v-if="sessionsError && groups.length" class="page-note" role="status">刷新失败，显示上次结果：{{ sessionsError }}</p>
      <p v-if="sessionTokensError" class="page-note token-error" role="status">
        用量读取失败，已有读数保留。<button type="button" class="action-btn" :disabled="tokensBusy" @click="loadSessionTokens(sessions.map(s => s.sessionId), true)">重试统计</button>
      </p>

      <div class="sess-browser" :class="{ 'has-detail': !!selected }">
        <div class="sess-list-pane">
          <div v-if="sessionsLoaded || sessionEnvironmentFilter || sessionDirectoryFilter !== null" class="sess-filters">
            <OptionSelect :model-value="sessionEnvironmentFilter" :options="environmentOptions" aria-label="会话环境"
              :title="sessionEnvironmentFilter || '全部环境'"
              :menu-width="200" @update:model-value="setEnvironment" />
            <div class="sess-directory-bar">
              <button class="select sess-directory-select" type="button" aria-label="目录筛选" aria-haspopup="menu"
                :aria-expanded="!!directoryAnchor" :class="{ active: sessionDirectoryFilter !== null }" :title="chosenDirectory?.label"
                @click="directoryAnchor = directoryAnchor ? null : $event.currentTarget as HTMLElement">
                <span>目录：{{ chosenDirectory?.name }}</span><AppIcon name="chevDown" :size="11" />
              </button>
              <button v-if="canTrashCurrentDirectory" class="btn-secondary directory-menu-button danger" type="button" :disabled="!!busyId" @click="trashCurrentDirectory">清空此目录</button>
              <PopoverMenu v-if="directoryAnchor" :anchor="directoryAnchor" :width="300" :max-height="320" align="start" @close="directoryAnchor = null">
                <button v-for="option in directoryOptions" :key="option.value" class="pop-item sess-directory-option" type="button"
                  role="menuitemradio" :aria-label="option.label" :title="option.label" :aria-checked="chosenDirectory?.value === option.value"
                  @click="pickDirectory(option.value)">
                  <span>{{ option.label }}</span><small aria-hidden="true">{{ chosenDirectory?.value === option.value ? '✓ ' : '' }}{{ option.count }}</small>
                </button>
              </PopoverMenu>
            </div>
          </div>
          <header class="sess-topbar" :title="sumReady ? sumText : undefined">
            <div class="sess-summary-strip">
              <div class="sess-summary-values">
                <span class="sess-summary-group">
                  <span>{{ visibleSessions.length }} 条会话</span>
                  <span aria-hidden="true">·</span>
                  <span v-if="sumReady" class="hero-num" :title="`${num(allSum.total)} Token`">{{ compact(allSum.total) }} Token</span>
                  <span v-else class="hero-placeholder" aria-hidden="true"></span>
                </span>
                <span v-if="sumReady" class="sess-summary-group">
                  <span :title="formatUsageCostDetail(allSum.cost)">{{ formatUsageCost(allSum.cost) }}</span>
                  <span aria-hidden="true">·</span>
                  <span>{{ num(allSum.requests) }} 次请求</span>
                </span>
                <span v-if="tokensBusy" class="hero-pending" role="status">{{ sumReady ? '更新中…' : '读取中…' }}</span>
              </div>
              <button class="sess-info-btn" type="button" aria-label="统计说明" title="统计说明" :aria-expanded="!!notesAnchor" @click="notesAnchor = notesAnchor ? null : $event.currentTarget as HTMLElement">
                <AppIcon name="info" :size="14" />
              </button>
            </div>
            <PopoverMenu v-if="notesAnchor" :anchor="notesAnchor" :width="340" @close="notesAnchor = null">
              <div class="sess-notes-pop">
                <CodexUsageNotes scope="sessions" embedded />
              </div>
            </PopoverMenu>
          </header>
          <div class="sess-list" @keydown="onListKeydown">
            <article v-for="s in renderedSessions" :key="s.sessionId" class="sess-item session-list-entry" :class="{ 'is-selected': selected?.sessionId === s.sessionId }">
              <button class="sess-row session-list-row" type="button"
                :data-sid="s.sessionId" :aria-expanded="selected?.sessionId === s.sessionId" :aria-controls="`session-detail-${s.sessionId}`" :aria-label="`${titleText(s)}${isWsl(s) ? '，WSL' : ''}，${selected?.sessionId === s.sessionId ? '收起详情' : '查看详情'}`" @click="selectSession(s)">
                <span class="sess-title session-list-title" :title="titleText(s)">{{ titleText(s) }}</span>
                <span class="sess-meta session-list-meta">
                  <span class="session-list-project" :title="s.cwd || '未知目录'">{{ groupName(s) }}</span>
                  <span v-if="s.updatedAt" class="session-list-time">{{ whenText(s.updatedAt) }}</span>
                  <span v-if="isWsl(s) || kindLabel(s.sessionKind)" class="session-list-tags">
                    <span v-if="isWsl(s)" class="sess-source">WSL</span>
                    <span v-if="kindLabel(s.sessionKind)" class="sess-kind">{{ kindLabel(s.sessionKind) }}</span>
                  </span>
                  <span v-if="statsOf(s.sessionId)" class="session-list-token" :title="`${num(statsOf(s.sessionId)!.totalTokens)} Token · ${formatUsageCostDetail(statsOf(s.sessionId)!.estimatedCostUsd)}`">
                    {{ compact(statsOf(s.sessionId)!.totalTokens) }} Token
                  </span>
                  <span v-else-if="!tokensRead(s.sessionId) && tokensBusy" class="row-placeholder session-list-token" aria-hidden="true"></span>
                  <span v-else class="session-list-token" aria-label="暂无用量">—</span>
                </span>
              </button>
              <div class="sess-row-quick" aria-label="快捷操作">
                <button class="sess-quick-btn" type="button" title="复制会话 ID" aria-label="复制会话 ID"  :class="{ 'copy-confirmed': copied === `list:${s.sessionId}` }" @click.stop="copySessionValue(s.sessionId, '会话 ID')">
                  <template v-if="copied === `list:${s.sessionId}`">✓ 已复制</template>
                  <AppIcon v-else name="copy" :size="13" />
                </button>
                <button v-if="!isWsl(s)" class="sess-quick-btn danger" type="button" title="移到回收站" aria-label="移到回收站" :disabled="!!busyId" @click.stop="askTrash(s)">
                  <AppIcon name="trash" :size="13" />
                </button>
              </div>
            </article>
            <button v-if="renderedCount < visibleSessions.length" ref="loadMoreButton" class="action-btn sess-load-more" type="button" @click="loadMoreSessions">加载更多会话</button>
            <CodexLoadingSkeleton v-if="sessionsBusy && !groups.length" variant="sessions" />
            <div v-else-if="sessionsError && !groups.length" class="rcard directory-empty">
              <p>读不到官方会话目录：{{ sessionsError }}</p>
              <button class="action-btn" type="button" @click="loadSessions()">重试</button>
            </div>
            <div v-else-if="!visibleSessions.length" class="rcard directory-empty">
              <p>{{ sessionDirectoryFilter === null ? '当前环境没有匹配的会话' : '当前目录没有匹配的会话' }}</p>
              <button v-if="sessionDirectoryFilter !== null" class="action-btn" type="button" @click="setDirectory('*')">查看全部目录</button>
              <button v-else-if="sessionEnvironmentFilter" class="action-btn" type="button" @click="setEnvironment('')">查看全部环境</button>
              <button v-if="sessionQuery.trim() && !groups.length" class="action-btn" type="button" @click="sessionQuery = ''">清空会话搜索</button>
            </div>
          </div>
        </div>

        <aside class="sess-detail-pane" :class="{ 'is-empty': !selected }">
          <CodexSessionDetail v-if="selected" :id="`session-detail-${selected.sessionId}`" :session="selected" :title="titleText(selected)" :updated-label="whenText(selected.updatedAt)"
            :stats="statsOf(selected.sessionId)" :facts="tokenFacts(selected.sessionId)" :ready="tokensRead(selected.sessionId)" :loading="tokensBusy"
            :busy="!!busyId" :web-runtime="webRuntime" :can-trash="!isWsl(selected)" :copied="copied" @copy="copySessionValue"
            @location="openVia(codexApi.openSessionLocation, selected.sessionId, '打开位置失败')"
            @file="webRuntime ? readSessionFile(selected) : openVia(codexApi.openSessionRollout, selected.sessionId, '打开会话文件失败')"
            @trash="askTrash(selected)" @close="closeDetail()" />
          <div v-else class="detail-empty-state sess-detail-placeholder">
            <div class="detail-empty-icon"><AppIcon name="navCodex" :size="20" /></div>
            <p class="detail-empty-title">选择左侧会话查看详情</p>
            <p v-if="sumReady" class="detail-empty-desc sess-placeholder-sub">{{ sumCompositionText }}</p>
            <p v-else-if="!tokensBusy" class="detail-empty-desc sess-placeholder-sub">部分用量未读取</p>
          </div>
        </aside>
      </div>
    </div>

    <Teleport to="body"><div v-if="sessionFile" class="dialog-overlay" @click.self="sessionFile = null">
      <section ref="fileDialog" class="dialog session-file-dialog" role="dialog" aria-modal="true" aria-label="会话文件" tabindex="-1" @keydown.tab="trapFileFocus">
        <header class="dialog-header"><h3>{{ sessionFile.title }}</h3><button class="dialog-close" type="button" aria-label="关闭会话文件" @click="sessionFile = null"><AppIcon name="x" :size="16" /></button></header>
        <div class="dialog-body"><pre>{{ sessionFile.content }}</pre></div>
        <footer class="dialog-footer"><button class="btn-secondary" type="button" @click="downloadSessionFile">下载 JSONL</button><button class="btn-primary" type="button" @click="sessionFile = null">关闭</button></footer>
      </section>
    </div></Teleport>
  </div>
</template>

<style scoped src="../shared/session-list-row.css"></style>
<style scoped>
.sess-view { display: flex; flex: 1; min-height: 0; flex-direction: column; container: codex-sessions / inline-size; }
.sess-view { font-family: var(--font-ui); letter-spacing: normal; }
.sess-view .empty-title { margin: 0; }
.session-file-dialog { width: min(800px, calc(100vw - 32px)); max-height: calc(100dvh - 32px); display: flex; flex-direction: column; }
.session-file-dialog .dialog-body { overflow: auto; }
.session-file-dialog pre { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; font-size: var(--text-xs); }
.page-note { font-size: var(--text-xs); }
.sess-page {
  display: flex;
  flex: 1;
  min-height: 0;
  flex-direction: column;
}
.sess-topbar { flex-shrink: 0; min-height: 28px; padding: 4px 12px; border-bottom: 1px solid var(--border); }
.sess-filters { display: grid; grid-template-columns: repeat(2, minmax(0, 136px)); align-items: start; gap: 6px; min-width: 0; padding: 8px 12px; border-bottom: 1px solid var(--border); }
.sess-filters :deep(.opt-trigger), .sess-directory-select { width: 100%; min-width: 0; }
.sess-directory-bar { display: grid; gap: 6px; min-width: 0; }
.sess-directory-select { display: inline-flex; align-items: center; justify-content: space-between; gap: 6px; padding-inline: 10px; }
.sess-directory-select svg { opacity: 0.55; }
.sess-directory-select span, .sess-directory-option span { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sess-directory-option { justify-content: space-between; }
.sess-directory-option[aria-checked="true"], .sess-directory-select.active { color: var(--text-brand); border-color: var(--accent-border); }
.sess-directory-option small, .sess-directory-select svg { flex-shrink: 0; }
.directory-menu-button { justify-self: end; height: 22px; padding-inline: 7px; white-space: nowrap; color: var(--danger); }
.sess-quick-btn.copy-confirmed { width: auto; white-space: nowrap; padding-inline: 4px; }
.sess-load-more { display: block; margin: 12px auto; }
.sess-summary-strip {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}
.sess-summary-values { display: flex; flex: 1; flex-wrap: wrap; gap: 1px 9px; min-width: 0; }
.sess-summary-group { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 4px; }
.sess-summary-group > span { white-space: nowrap; }
.sess-info-btn { flex-shrink: 0; }
.hero-num {
  font-weight: 500;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
}
.hero-pending { font-size: var(--text-xs); color: var(--text-muted); }
.hero-placeholder, .row-placeholder { display: inline-block; background: var(--border); border-radius: 4px; animation: skeleton-pulse 1.5s ease-in-out infinite; }
.hero-placeholder { width: 52px; height: 14px; vertical-align: middle; }
.row-placeholder { width: 64px; height: 12px; }
.token-error { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
@media (prefers-reduced-motion: reduce) { .hero-placeholder, .row-placeholder { animation: none; } }

.sess-info-btn {
  display: inline-grid;
  place-items: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 140ms ease, color 140ms ease;
}
.sess-info-btn:hover { background: var(--bg-hover, var(--hover)); color: var(--text); }
.sess-notes-pop { padding: 4px; }
.sess-notes-pop :deep(.usage-notes) { padding: 6px 10px; font-size: var(--text-description); }

.sess-browser {
  flex-shrink: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  background: var(--stage-bg);
  overflow: hidden;
}
.sess-list-pane { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
.sess-detail-pane.is-empty { display: none; }
.sess-detail-pane {
  min-width: 0;
  order: -1;
  border-bottom: 1px solid var(--border-subtle);
}
.sess-detail-pane :deep(.sess-detail) {
  border: 0 !important;
  border-radius: 0 !important;
  box-shadow: none !important;
  background: transparent !important;
}

@media (min-width: 761px) {
  @container codex-sessions (min-width: 500px) {
    .sess-browser {
      grid-template-columns: 300px minmax(0, 1fr);
      align-items: stretch;
      flex: 1;
      min-height: 0;
    }
    .sess-list {
      flex: 1 1 auto;
      min-height: 0;
      overflow-y: auto;
      overscroll-behavior: contain;
      align-content: start;
    }
    .sess-detail-pane, .sess-detail-pane.is-empty {
      order: 0;
      height: 100%;
      min-height: 0;
      border-bottom: 0;
      border-left: 1px solid var(--border-subtle);
      display: flex;
      flex-direction: column;
    }
    .sess-detail-pane :deep(.sess-detail) {
      height: 100%;
      display: flex;
      flex-direction: column;
    }
    .sess-detail-pane :deep(.sess-card) {
      overflow-y: auto;
      overscroll-behavior: contain;
      min-height: 0;
    }
  }
}
@media (min-width: 761px) and (max-width: 900px) {
  @container codex-sessions (min-width: 500px) {
    .sess-browser { grid-template-columns: 236px minmax(0, 1fr); }
    .sess-summary-strip:has(.hero-placeholder) { min-height: calc(2lh + 1px); }
  }
}
@container codex-sessions (500px <= width < 700px) {
  .sess-browser { grid-template-columns: 236px minmax(0, 1fr); }
  .sess-summary-strip:has(.hero-placeholder) { min-height: calc(2lh + 1px); }
}
@media (max-width: 760px) {
  :global(.app-root.web-runtime .sess-browser.has-detail .sess-detail-pane) {
    position: fixed;
    inset: 0;
    z-index: 65;
    background: var(--stage-bg);
    border: 0;
  }
}
.sess-detail-placeholder { flex: 1; }
.sess-placeholder-sub { font-variant-numeric: tabular-nums; }

.sess-list {
  min-width: 0;
  min-height: 0;
  display: grid;
  gap: 0;
  overflow-x: hidden;
  overflow-y: auto;
}
.sess-row { background: transparent; }
.sess-item:hover .session-list-tags,
.sess-item:has(:focus-visible) .session-list-tags {
  visibility: hidden;
}
.sess-row-quick {
  position: absolute;
  inset-inline-start: 9px;
  bottom: 0;
  display: inline-flex;
  align-items: center;
  gap: 2px;
  opacity: 0;
  pointer-events: none;
  transition: opacity 120ms ease;
}
.sess-item:hover .sess-row-quick,
.sess-item:has(:focus-visible) .sess-row-quick {
  opacity: 1;
  pointer-events: auto;
}
.sess-quick-btn {
  display: inline-grid;
  place-items: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 120ms ease, color 120ms ease;
}
.sess-quick-btn:hover:not(:disabled) {
  background: var(--bg-hover, var(--hover));
  color: var(--text);
}
.sess-quick-btn.danger:hover:not(:disabled) {
  background: var(--danger-soft);
  color: var(--danger);
}
.directory-empty { padding: 24px; font-size: var(--text-sm); color: var(--text-secondary); text-align: center; }
.sess-list :deep(.skeleton-sessions-split) { grid-template-columns: minmax(0, 1fr); }
.sess-list :deep(.skeleton-dir-bar),
.sess-list :deep(.skeleton-strip),
.sess-list :deep(.skeleton-sessions-detail) { display: none; }
</style>
