<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { enabledModules, moduleFlags } from '../../modules/state'
import { FIXED_TAB_LABELS, type ModuleId, type SettingsTabId } from '../../modules/registry'
import { isWebRuntime } from '../../services/runtime'
import { appearance, chooseTheme, polarityOf } from '../../services/theme'
import { chooseDensity, density } from '../../services/density'
import { setSidebarCollapsed, sidebarCollapsed } from '../../services/sidebar'
import { aiOverviewVisible, refreshAiOverview } from '../../services/aiOverview'
import { hudEnabled, saveHudEnabled } from '../../services/codexHud'
import { useToastStore } from '../../stores/toast'
import { useNotesStore } from '../../stores/notes'
import { useEntriesStore } from '../../stores/entries'
import { useFileShortcutsStore } from '../../stores/fileShortcuts'
import { useSearchSources } from './searchSources'
import type { ListFilter, SearchMode } from '../../composables/useListFilter'
import MatchText from './MatchText.vue'
import { indexWorkspace, searchWorkspace, type WorkspaceHit, type RecordModule } from './workspaceSearch'
import { matchesFields, searchTerms } from '../../utils/search'
import type { IconName } from '../../utils/icons'
import AppIcon from '../shared/AppIcon.vue'

const props = defineProps<{ filter?: ListFilter; current: boolean }>()
const emit = defineEmits<{ close: []; lock: []; settings: [tab: SettingsTabId]; reminders: []; record: [module: RecordModule, id: string, session?: boolean] }>()
type CommandId = 'lock' | 'toggle-theme' | 'toggle-density' | 'toggle-sidebar' | 'refresh-ai' | 'toggle-hud'
const route = useRoute()
const router = useRouter()
const toast = useToastStore()
const panel = ref<HTMLElement | null>(null)
const search = ref<HTMLInputElement | null>(null)
const query = ref(props.current ? props.filter?.query ?? '' : '')
const notes = useNotesStore()
const entries = useEntriesStore()
const files = useFileShortcutsStore()
const scopeLabels = { all: '全部', actions: '功能', notes: '笔记', entries: '收藏', files: '文件',
  mfa: '验证码', fileshare: '传输', codex: 'Codex', antigravity: 'AGY' } as const
type Scope = keyof typeof scopeLabels
const scope = ref<Scope>(props.current && props.filter ? props.filter.module : 'all')
const mode = ref<SearchMode>(props.current ? props.filter?.mode ?? 'account' : 'account')
const modes = { account: '账号', title: '会话标题', content: '会话正文' } as const
const canFilter = computed(() => props.filter && scope.value === props.filter.module
  && (!props.filter.mode || (props.filter.mode === 'account') === (mode.value === 'account')))
function applyFilter() {
  if (!canFilter.value) return
  props.filter?.apply(query.value.trim(), mode.value)
  emit('close')
}
const scopes = computed(() => (Object.keys(scopeLabels) as Scope[]).filter(
  key => key === 'all' || key === 'actions' || enabledModules.value.some(m => m.id === key),
))
watch(scopes, list => { if (!list.includes(scope.value)) scope.value = 'all' })
function selectScope(key: Scope) {
  if (key !== scope.value) mode.value = props.filter?.module === key ? props.filter.mode ?? 'account' : 'account'
  scope.value = key
  search.value?.focus()
}
const { hits, pending, failed } = useSearchSources(query, scope, mode, scopes)
const terms = computed(() => searchTerms(query.value))
const active = ref(0)
const web = isWebRuntime()
const { trapFocus } = useDialogFocus(panel, { initialFocus: 'input' })
useEscapeClose(() => emit('close'))

type Destination = {
  title: string
  icon: IconName
  keywords?: string
} & (
  | { kind: '模块'; id: ModuleId }
  | { kind: '设置'; id: SettingsTabId }
  | { kind: '笔记'; id: 'reminders' }
  | { kind: '命令'; id: CommandId }
)

const destinations = computed(() => {
  const items: Destination[] = []
  for (const m of enabledModules.value) {
    const alias = m.id === 'notes' ? '小记' : m.id === 'mfa' ? 'otp 双重验证' : ''
    items.push({ kind: '模块', id: m.id, title: m.title, icon: m.icon, keywords: alias + ' ' + m.brief })
  }
  if (!web && enabledModules.value.some(m => m.id === 'notes')) {
    items.push({ kind: '笔记', id: 'reminders', title: '待办提醒', icon: 'bell', keywords: '小记 任务' })
  }
  const isDark = polarityOf(appearance.theme) === 'dark'
  items.push({
    kind: '命令',
    id: 'toggle-theme',
    title: isDark ? '切换为浅色主题' : '切换为深色主题',
    icon: 'palette',
    keywords: 'theme dark light 夜间 日间 暗黑 明亮 外观',
  })
  items.push({
    kind: '命令',
    id: 'toggle-density',
    title: density.value === 'compact' ? '切换为舒适密度' : '切换为紧凑密度',
    icon: 'adjustments',
    keywords: 'density compact comfortable 紧凑 舒适 间距 布局',
  })
  if (!web && enabledModules.value.length) {
    items.push({
      kind: '命令',
      id: 'toggle-sidebar',
      title: sidebarCollapsed.value ? '展开侧边栏' : '收起侧边栏',
      icon: sidebarCollapsed.value ? 'sidebarClosed' : 'sidebarOpen',
      keywords: 'sidebar 侧栏 导航 折叠',
    })
  }
  if (!web && aiOverviewVisible.value) {
    items.push({
      kind: '命令',
      id: 'refresh-ai',
      title: '刷新 AI 用量与配额',
      icon: 'sync',
      keywords: 'ai codex agy antigravity quota token 配额 刷新',
    })
  }
  if (!web && moduleFlags.codex) {
    items.push({
      kind: '命令',
      id: 'toggle-hud',
      title: hudEnabled.value ? '隐藏 Codex 桌面挂件' : '显示 Codex 桌面挂件',
      icon: 'panel',
      keywords: 'hud widget 挂件 浮窗 桌面',
    })
  }
  items.push({
    kind: '命令',
    id: 'lock',
    title: web ? '退出浏览器访问' : '锁定 Desko',
    icon: 'lock',
    keywords: 'lock 锁屏 锁定 退出',
  })
  for (const id of Object.keys(FIXED_TAB_LABELS) as (keyof typeof FIXED_TAB_LABELS)[]) {
    if (web && id !== 'appearance' && id !== 'modules') continue
    items.push({ kind: '设置', id, title: FIXED_TAB_LABELS[id], icon: 'gear' })
  }
  for (const m of enabledModules.value) {
    if (!m.settings || (web && !['notes', 'fileshare', 'codex'].includes(m.id))) continue
    items.push({ kind: '设置', id: m.id, title: m.settings.label, icon: m.settings.icon })
  }
  return items
})

type Result = Destination | WorkspaceHit
const index = computed(() => {
  const included = (key: RecordModule) => scopes.value.includes(key) && (scope.value === 'all' || scope.value === key)
  return indexWorkspace({
    notes: included('notes') ? notes.notes : undefined,
    entries: included('entries') ? entries.entries : undefined,
    files: included('files') ? files.shortcuts : undefined,
    web, scoped: scope.value !== 'all',
  })
})
const matches = computed<Result[]>(() => {
  const words = terms.value
  const actions = scope.value === 'all' || scope.value === 'actions' ? destinations.value : []
  if (!words.length) return actions
  const links = actions.filter(item => matchesFields(words, item.title, item.kind, item.id, item.keywords))
  if (scope.value === 'actions') return links
  const records = searchWorkspace(words, index.value)
  return [...links, ...records, ...hits.value]
})

const pageSize = 30
const limit = ref(pageSize)
const results = computed(() => matches.value.slice(0, limit.value))
watch([query, scope, mode], () => { active.value = 0; limit.value = pageSize })
watch(matches, list => { if (active.value >= list.length) active.value = 0 })
function showMore() {
  active.value = results.value.length
  limit.value += pageSize
  search.value?.focus({ preventScroll: true })
}

watch([active, results], () => {
  panel.value?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' })
}, { flush: 'post' })

function runCommand(id: CommandId) {
  if (id === 'lock') {
    emit('lock')
    return
  }
  if (id === 'toggle-theme') {
    const nextDark = polarityOf(appearance.theme) !== 'dark'
    chooseTheme(nextDark ? 'ink' : 'paper')
    toast.showToast(nextDark ? '已切换为深色主题' : '已切换为浅色主题', 'success')
    return
  }
  if (id === 'toggle-density') {
    const next = density.value === 'compact' ? 'comfortable' : 'compact'
    chooseDensity(next)
    toast.showToast(next === 'compact' ? '已切换为紧凑密度' : '已切换为舒适密度', 'success')
    return
  }
  if (id === 'toggle-sidebar') {
    void setSidebarCollapsed(!sidebarCollapsed.value)
    return
  }
  if (id === 'refresh-ai') {
    void refreshAiOverview(true)
    toast.showToast('正在刷新 AI 用量与配额', 'info')
    return
  }
  if (id === 'toggle-hud') {
    const next = !hudEnabled.value
    void saveHudEnabled(next)
    toast.showToast(next ? '已开启桌面挂件' : '已隐藏桌面挂件', 'success')
  }
}

function open(item: Result) {
  emit('close')
  if ('module' in item) emit('record', item.module, item.id, item.session)
  else if (item.kind === '命令') runCommand(item.id)
  else if (item.kind === '设置') emit('settings', item.id)
  else if (item.kind === '笔记') emit('reminders')
  else void router.push({ name: item.id }).catch(() => toast.showToast('无法打开模块，请稍后重试', 'error'))
}

function navigate(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return
  if (event.key === 'Enter' && (event.ctrlKey || event.metaKey) && canFilter.value) {
    event.preventDefault()
    applyFilter()
    return
  }
  if (!results.value.length) return
  if (event.key === 'Enter') {
    event.preventDefault()
    if (!event.repeat) open(results.value[active.value])
  } else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
    event.preventDefault()
    const count = results.value.length
    if (event.key === 'ArrowDown' && active.value === count - 1 && count < matches.value.length) return showMore()
    active.value = (active.value + (event.key === 'ArrowUp' ? -1 : 1) + count) % count
  }
}
</script>

<template>
  <div class="dialog-overlay quick-overlay" @click.self="emit('close')">
    <section ref="panel" class="dialog quick-nav" role="dialog" aria-label="全局搜索" aria-modal="true" tabindex="-1" @keydown.tab="trapFocus">
      <header>
        <AppIcon name="search" :size="18" />
        <input ref="search" v-model="query" role="combobox" aria-autocomplete="list" aria-expanded="true"
          aria-label="查找模块或设置、笔记、收藏、文件、账号和会话" aria-controls="quick-results" autocomplete="off" spellcheck="false"
          :aria-activedescendant="results.length ? 'quick-item-' + active : undefined"
          :placeholder="scope === 'all' ? '搜索功能和已启用模块中的内容' : '搜索' + scopeLabels[scope]" @keydown="navigate" />
        <button class="dialog-close" type="button" aria-label="关闭" @click="emit('close')"><AppIcon name="x" /></button>
      </header>
      <div class="quick-scopes" role="group" aria-label="搜索范围">
        <button v-for="key in scopes" :key="key" type="button" :aria-pressed="scope === key"
          @mousedown.prevent @click="selectScope(key)">{{ scopeLabels[key] }}</button>
        <small v-if="terms.length && matches.length" role="status">{{ matches.length }} 项</small>
      </div>
      <div v-if="scope === 'codex' || scope === 'antigravity'" class="quick-scopes" role="group" aria-label="匹配字段">
        <button v-for="(label, key) in modes" :key="key" type="button" :aria-pressed="mode === key"
          @mousedown.prevent @click="mode = key; search?.focus()">{{ label }}</button>
      </div>
      <div id="quick-results" role="listbox" aria-label="可前往的位置">
        <div v-for="(item, i) in results" :id="'quick-item-' + i" :key="item.kind + ':' + item.id"
          role="option" :aria-selected="active === i" @mousedown.prevent @click="open(item)">
          <AppIcon :name="item.icon" />
          <div class="quick-text">
            <span><MatchText :text="item.title" :terms="terms" /></span>
            <small v-if="'caption' in item && item.caption"><MatchText :text="item.caption" :terms="terms" /></small>
          </div>
          <small>{{ item.kind === '模块' && item.id === route.name ? '当前模块' : item.kind }}</small>
        </div>
      </div>
      <button v-if="matches.length > results.length" type="button" class="quick-more" @click="showMore">
        显示更多（还有 {{ matches.length - results.length }} 项）
      </button>
      <small v-if="pending || failed.length" class="quick-status" role="status">{{ pending ? '正在查找…' : failed.map(key => scopeLabels[key]).join('、') + ' 加载失败，请重试' }}</small>
      <button v-if="canFilter && (terms.length || filter?.query)" class="quick-filter" type="button"
        aria-keyshortcuts="Control+Enter Meta+Enter" @click="applyFilter">
        {{ terms.length ? '筛选当前列表' : '清除当前筛选' }}
      </button>
      <p v-if="!pending && !failed.length && !results.length" role="status">{{ terms.length ? '没有匹配项，试试其他关键词或搜索范围' : '输入关键词搜索' + scopeLabels[scope] }}</p>
      <footer><span>↑ ↓ 选择</span><span>Enter 前往</span><span>Esc 关闭</span></footer>
    </section>
  </div>
</template>

<style scoped>
.quick-overlay { align-items: flex-start; padding-top: min(14vh, 100px); }
.dialog.quick-nav { width: 600px; max-width: calc(100vw - 24px); max-height: min(80dvh, 540px); background: var(--stage-bg); }
.quick-nav header, .quick-nav footer, .quick-nav [role="option"] { display: flex; align-items: center; gap: 12px; }
.quick-nav header { flex: none; padding: 10px 14px 10px 18px; border-bottom: 1px solid var(--border); color: var(--text-muted); }
.quick-nav input { min-width: 0; flex: 1; height: 34px; outline: none; border: none; background: transparent; color: var(--text); font: inherit; font-size: 16px; }
.quick-nav input::placeholder { color: var(--text-muted); }
.quick-nav input:focus { box-shadow: none; }
.quick-nav header:focus-within { border-color: var(--accent); color: var(--accent); }
.quick-status { padding: 6px 18px; }
.quick-filter { flex: none; margin: 4px 12px 10px; padding: 9px 14px; border: 0; border-radius: 7px; cursor: pointer; color: var(--text-brand); background: var(--accent-soft); }
.quick-scopes { flex-wrap: wrap; flex: none; display: flex; align-items: center; gap: 4px; padding: 9px 12px 4px; }
.quick-scopes button, .quick-more { padding: 6px 9px; background: none; border: none; color: var(--text-secondary); font: inherit; font-size: var(--text-sm); cursor: pointer; border-radius: var(--radius-md); }
.quick-scopes button:hover, .quick-more:hover { background: var(--hover); }
.quick-scopes button[aria-pressed="true"] { color: var(--accent); background: var(--accent-soft); font-weight: 600; }
.quick-scopes small { margin-left: auto; padding-right: 6px; white-space: nowrap; }
.quick-more { color: var(--accent); margin: 0 6px 6px; }
.quick-nav [role="listbox"] { padding: 6px; overflow-y: auto; overscroll-behavior: contain; }
.quick-nav [role="option"] { cursor: pointer; padding: 0 12px; min-height: 40px; border-radius: var(--radius-md); font-size: var(--text-sm); color: var(--text); }
.quick-nav [role="option"]:hover { background: var(--hover); }
.quick-nav [aria-selected="true"] { background: var(--hover-chrome); box-shadow: inset 3px 0 var(--accent); }
.quick-nav [aria-selected="true"] > svg { color: var(--accent); }
.quick-nav small, .quick-nav footer { color: var(--text-muted); font-size: var(--text-xs); }
.quick-nav [role="option"] > small { flex: none; margin-inline-start: auto; }
.quick-nav [role="option"] > svg { flex: none; }
.quick-text { min-width: 0; padding: 7px 0; line-height: 1.5; }
.quick-text > * { display: block; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.quick-nav footer { padding: 10px 18px; border-top: 1px solid var(--border); gap: 18px; }
.quick-nav p { padding: 20px 12px 36px; text-align: center; color: var(--text-muted); }
@media (max-width: 760px) {
  .quick-overlay { padding-top: max(12px, env(safe-area-inset-top)); }
  .quick-nav [role="option"] { min-height: 46px; }
  .quick-nav footer, .quick-scopes small { display: none; }
  .quick-scopes { padding-inline: 8px; }
  .quick-scopes button { padding: 8px 7px; }
}
</style>
