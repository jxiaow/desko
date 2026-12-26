<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { save } from '@tauri-apps/plugin-dialog'
import { agyAction, agySessionKey, agyTarget, agyTotal, type AgyHistory, type AgyMessages, type AgySession } from '../../services/api/antigravity'
import { errText } from '../../services/api/backup'
import { useToastStore } from '../../stores/toast'
import { formatTokenCount } from '../../utils/codexUsage'
import { writeClipboardText } from '../../utils/clipboard'
import CodexLoadingSkeleton from '../codex/CodexLoadingSkeleton.vue'
import AppIcon from '../shared/AppIcon.vue'
import AgyMessage from './AgyMessage.vue'
import ScopePicker, { type ScopeDirectoryOption } from '../shared/ScopePicker.vue'
import { buildDirectoryShortNames, shortEnvironmentLabel } from '../../utils/scopeDirectory'

const props = defineProps<{ report?: AgyHistory; pending: boolean; failure: string; query: string; searchBody: boolean; locate: string }>()
const emit = defineEmits<{ retry: []; located: [] }>()
const project = ref('')
const source = ref('')
const selectedKey = ref('')
const maximum = ref(100)
const matches = ref<Set<string>>()
const searching = ref(false)
const searchError = ref('')
const messages = ref<AgyMessages['messages']>([])
const next = ref<number | null>(0)
const messageError = ref('')
const reading = ref(false)
const exporting = ref(false)
const toast = useToastStore()

const key = (row: AgySession) => agySessionKey(row.source, row.id)
const title = (row: AgySession) => {
  const text = row.title.trim()
  return text && text !== row.id ? text : '未命名会话'
}
const projectName = (path: string) => path.split(/[\\/]+/).filter(Boolean).pop() || '未知目录'
const time = (stamp: number) => new Date(stamp * 1000).toLocaleString('zh-CN', { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' })
const all = computed(() => props.report?.sessions ?? [])
const sources = computed(() => [...new Set(all.value.map(row => row.source))]
  .sort((a, b) => Number(b === 'Windows') - Number(a === 'Windows') || a.localeCompare(b)))
const environmentOptions = computed(() =>
  sources.value.map(value => {
    const label = value === 'Windows' ? 'Windows 原生' : `WSL · ${value}`
    return { value, label, shortLabel: shortEnvironmentLabel(label) }
  }))
const directoryOptions = computed<ScopeDirectoryOption[]>(() => {
  const byScope = new Map<string, { env: string; dir: string; count: number; recent: number }>()
  for (const row of all.value) {
    if (source.value && row.source !== source.value) continue
    if (!row.project) continue
    const mapKey = `${row.source}::${row.project}`
    const existing = byScope.get(mapKey)
    if (existing) {
      existing.count += 1
      existing.recent = Math.max(existing.recent, row.updatedAt)
    } else {
      byScope.set(mapKey, { env: row.source, dir: row.project, count: 1, recent: row.updatedAt })
    }
  }
  const items = [...byScope.values()]
  const shortNames = buildDirectoryShortNames(items.map(item => item.dir))
  return items
    .sort((a, b) => b.recent - a.recent || a.dir.localeCompare(b.dir))
    .map(item => {
      const envLabel = item.env === 'Windows' ? 'Windows 原生' : `WSL · ${item.env}`
      return {
        value: item.dir,
        name: shortNames.get(item.dir) || projectName(item.dir),
        path: item.dir,
        environment: item.env,
        envLabel: shortEnvironmentLabel(envLabel),
        metric: `${item.count} 条`,
      }
    })
})
const projects = computed(() => [...new Set(directoryOptions.value.map(item => item.value))])
const scopedSessionCount = computed(() => all.value.filter(row => !source.value || row.source === source.value).length)
const normalized = computed(() => props.query.trim().toLowerCase())
const rows = computed(() => all.value.filter(row =>
  (!project.value || row.project === project.value) && (!source.value || row.source === source.value)
  && (!normalized.value || (props.searchBody ? matches.value?.has(key(row)) : [title(row), row.id].some(value => value.toLowerCase().includes(normalized.value))))
))
const selected = computed(() => all.value.find(row => key(row) === selectedKey.value))
const total = computed(() => rows.value.reduce((sum, row) => sum + agyTotal(row.tokens), 0))

function setEnvironment(value: string | number) {
  source.value = String(value)
  project.value = ''
  if (source.value && selected.value?.source !== source.value) selectedKey.value = ''
}

function applySessionScope(payload: { environment: string; directory: string }) {
  source.value = payload.environment
  project.value = payload.directory
  if (source.value && selected.value?.source !== source.value) selectedKey.value = ''
}

watch([normalized, () => props.searchBody, () => props.report], ([query, body], [previousQuery, previousBody], onCleanup) => {
  if (query !== previousQuery || body !== previousBody) matches.value = undefined
  searching.value = false
  searchError.value = ''
  if (!query || !body) return
  let active = true
  searching.value = true
  const timer = setTimeout(async () => {
    try {
      const result = await agyAction<AgyHistory>('history', { query })
      if (active) {
        matches.value = new Set(result.matches.map(([env, id]) => agySessionKey(env, id)))
        searchError.value = result.errors.join(' · ')
      }
    } catch (error) {
      if (active) searchError.value = errText(error)
    } finally {
      if (active) searching.value = false
    }
  }, 350)
  onCleanup(() => { active = false; clearTimeout(timer) })
}, { immediate: true })
watch([normalized, source, project], () => { maximum.value = 100 }, { flush: 'sync' })
watch(sources, values => { if (source.value && !values.includes(source.value)) setEnvironment('') })
watch(projects, values => { if (project.value && !values.includes(project.value)) project.value = '' })
watch([all, () => props.locate], ([records, locate]) => {
  const index = records.findIndex(row => key(row) === locate)
  if (locate && index >= 0) {
    const record = records[index]
    if (source.value && source.value !== record.source) setEnvironment(record.source)
    if (project.value && project.value !== record.project) project.value = ''
    maximum.value = Math.max(maximum.value, index + 1)
    selectedKey.value = locate
    emit('located')
  }
}, { immediate: true })

let generation = 0
watch([selectedKey, () => props.report], () => {
  generation++
  messages.value = []
  next.value = 0
  messageError.value = ''
  reading.value = false
  if (selected.value?.hasTranscript) void read()
}, { immediate: true })
onUnmounted(() => { generation++ })
async function read() {
  const row = selected.value
  if (!row || next.value === null || reading.value) return
  const epoch = generation
  reading.value = true
  messageError.value = ''
  try {
    const page = await agyAction<AgyMessages>('messages', { id: row.id, target: agyTarget(row.source === 'Windows' ? '' : row.source), offset: next.value })
    if (epoch === generation) {
      messages.value = [...messages.value, ...page.messages]
      next.value = page.next
    }
  } catch (error) {
    if (epoch === generation) messageError.value = errText(error)
  } finally {
    if (epoch === generation) reading.value = false
  }
}
async function copy(value: string, label: string) {
  try {
    await writeClipboardText(value)
    toast.showToast(`已复制${label}`)
  } catch (error) { toast.showToast(errText(error), 'error') }
}
async function exportTranscript(row: AgySession) {
  if (exporting.value) return
  exporting.value = true
  try {
    const path = await save({ defaultPath: `agy-session-${row.id}.jsonl`, filters: [{ name: 'JSONL', extensions: ['jsonl'] }] })
    if (!path) return
    await agyAction('exportSession', { id: row.id, target: agyTarget(row.source === 'Windows' ? '' : row.source), path })
    toast.showToast('已导出会话记录')
  } catch (error) { toast.showToast(errText(error), 'error') }
  finally { exporting.value = false }
}
</script>

<template>
  <section class="sess-view agy-sessions" :aria-busy="pending || searching">
    <CodexLoadingSkeleton v-if="!report && !failure" variant="sessions" />
    <div v-else-if="!report" class="empty-state module-empty-state">
      <div class="empty-icon"><AppIcon name="alert" :size="24" /></div>
      <div class="empty-title">读不到会话</div>
      <p class="empty-desc">{{ failure }}</p>
      <button class="action-btn" type="button" @click="emit('retry')">重试</button>
    </div>
    <div v-else class="agy-session-browser" :class="{ 'has-detail': selected }">
      <div class="agy-list-pane">
        <div class="agy-session-filters">
          <ScopePicker
            :environment="source"
            :directory="project"
            :environments="environmentOptions"
            :directories="directoryOptions"
            :all-metric="`${scopedSessionCount} 条`"
            aria-label="会话筛选范围"
            full-width
            @change="applySessionScope"
          />
        </div>
        <p class="agy-session-summary" role="status">{{ searching ? '正在搜索正文…' : `${rows.length} 条会话 · ${formatTokenCount(total)} Token` }}</p>
        <p v-if="failure || searchError || report.errors.length" class="agy-session-summary" role="alert">{{ failure || searchError || report.errors.join(' · ') }}</p>
        <div class="agy-session-list">
          <button v-for="row in rows.slice(0, maximum)" :key="key(row)" class="session-list-entry session-list-row" type="button"
            :aria-pressed="key(row) === selectedKey" @click="selectedKey = key(row)">
            <span class="session-list-title" :title="title(row)">{{ title(row) }}</span>
            <span class="session-list-meta">
              <span class="session-list-project" :title="row.project || '未知目录'">{{ projectName(row.project) }}</span>
              <span class="session-list-time">{{ time(row.updatedAt) }}</span>
              <span v-if="row.source !== 'Windows'" class="session-list-tags" :title="`WSL · ${row.source}`">WSL</span>
              <span v-if="row.tokens.requests" class="session-list-token" :title="`${agyTotal(row.tokens).toLocaleString('zh-CN')} Token`">
                {{ formatTokenCount(agyTotal(row.tokens)) }} Token
              </span>
              <span v-else class="session-list-token" aria-label="暂无用量">—</span>
            </span>
          </button>
          <p v-if="!rows.length && !searching" class="agy-session-summary">{{ all.length ? '没有匹配的会话' : '还没有 AGY 会话' }}</p>
          <button v-if="rows.length > maximum" class="action-btn agy-more" type="button" @click="maximum += 100">加载更多会话</button>
        </div>
      </div>
      <section v-if="selected" :key="selectedKey" class="agy-session-detail" aria-label="会话详情" :aria-busy="reading">
        <header class="agy-session-detail-head">
          <div class="agy-session-heading">
            <h2 :title="title(selected)">{{ title(selected) }}</h2>
            <button class="ib" type="button" aria-label="关闭会话详情" @click="selectedKey = ''"><AppIcon name="x" :size="15" /></button>
          </div>
          <p :title="selected.project">{{ selected.source === 'Windows' ? 'Windows 原生' : `WSL · ${selected.source}` }} · {{ selected.project || '未知目录' }}</p>
          <div class="agy-session-actions">
            <button class="action-btn" type="button" @click="copy(selected.id, '会话 ID')">复制会话 ID</button>
            <button v-if="selected.hasTranscript" class="action-btn" type="button" :disabled="exporting" @click="exportTranscript(selected)">导出 JSONL</button>
            <button class="action-btn" type="button" @click="copy(`agy --conversation ${selected.id}`, '恢复命令')">复制恢复命令</button>
          </div>
        </header>
        <div class="agy-message-list">
          <dl v-if="selected.tokens.requests" class="agy-session-counts">
            <div><dt>净输入</dt><dd>{{ formatTokenCount(selected.tokens.fresh) }}</dd></div>
            <div><dt>缓存读取</dt><dd>{{ formatTokenCount(selected.tokens.cached) }}</dd></div>
            <div><dt>输出</dt><dd>{{ formatTokenCount(selected.tokens.output) }}</dd></div>
            <div><dt>请求</dt><dd>{{ selected.tokens.requests }}</dd></div>
          </dl>
          <p v-if="!selected.hasTranscript || (!reading && next === null && !messages.length)" class="agy-session-summary">这条会话没有可读取的本地正文。</p>
          <AgyMessage v-for="(message, index) in messages" :key="index" :message="message"
            :timestamp="message.at ? time(message.at) : ''" @copy="copy" />
          <p v-if="messageError" class="agy-session-summary" role="alert">{{ messageError }}</p>
          <button v-if="selected.hasTranscript && next !== null" class="action-btn agy-more" type="button" :disabled="reading" @click="read">
            {{ reading ? '读取中…' : messageError ? '重试' : '加载更多消息' }}
          </button>
        </div>
      </section>
      <div v-else class="empty-state module-empty-state agy-session-placeholder">
        <div class="empty-icon"><AppIcon name="terminal" :size="24" /></div>
        <div class="empty-title">选择会话查看详情</div>
      </div>
    </div>
  </section>
</template>

<style scoped src="../shared/session-list-row.css"></style>
<style scoped>
.agy-sessions { display: flex; min-height: 0; flex: 1; flex-direction: column; }
.agy-session-browser { display: grid; grid-template-columns: minmax(236px, 32%) minmax(0, 1fr); grid-template-rows: minmax(0, 1fr); min-height: 0; flex: 1; }
.agy-list-pane, .agy-session-detail { display: flex; flex-direction: column; min-height: 0; min-width: 0; }
.agy-session-detail, .agy-session-placeholder { border-inline-start: 1px solid var(--border); min-width: 0; }
.agy-session-actions { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; min-width: 0; }
.agy-session-filters { padding: 8px 12px; border-bottom: 1px solid var(--border); }
.agy-session-summary { margin: 0; padding: 6px 12px; font-size: var(--text-xs); color: var(--text-secondary); overflow-wrap: anywhere; }
.agy-session-summary[role="alert"] { color: var(--warn); }
.agy-session-list, .agy-message-list { overflow: auto; min-height: 0; overscroll-behavior: contain; }
.agy-session-list { border-top: 1px solid var(--border-subtle); }
.agy-session-detail-head { flex: none; padding: 12px 16px; border-bottom: 1px solid var(--border); overflow-wrap: anywhere; }
.agy-session-heading { display: flex; gap: 8px; align-items: center; justify-content: space-between; }
.agy-session-detail-head h2 { font-size: var(--text-base); margin: 0; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; }
.agy-session-detail-head p { margin: 3px 0 10px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; color: var(--text-secondary); font-size: var(--text-xs); }
.agy-session-counts { display: flex; gap: 8px 18px; flex-wrap: wrap; margin: 0; padding: 10px 16px; border-bottom: 1px solid var(--border); }
.agy-session-counts div { display: flex; gap: 6px; font-size: var(--text-xs); }
.agy-session-counts dt { color: var(--text-secondary); }
.agy-session-counts dd { margin: 0; font-family: var(--font-mono); }
.agy-more { display: block; margin: 10px auto; }
@media (max-width: 760px) {
  .agy-session-browser { grid-template-columns: minmax(0, 1fr); }
  .agy-session-browser.has-detail .agy-list-pane, .agy-session-placeholder { display: none; }
  .agy-session-detail { border: 0; }
  .agy-session-detail-head { padding: 10px 14px; }
  .agy-session-actions .action-btn { padding-inline: 7px; }
  .agy-session-heading .ib { width: 32px; height: 32px; }
}
</style>
