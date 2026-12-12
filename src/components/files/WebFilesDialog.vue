<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import type { FileShortcut } from '../../types'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { useToastStore } from '../../stores/toast'
import AppIcon from '../shared/AppIcon.vue'
import { downloadWebFile, readWebDirectory, type WebDirectory, type WebFileEntry } from './webFiles'
import { filterEntries, sizeText, sortedEntries, type SortOrder } from './directoryListing'

const props = defineProps<{ shortcut: FileShortcut }>()
const emit = defineEmits<{ close: [] }>()
const toastStore = useToastStore()
const panel = ref<HTMLElement | null>(null)
const body = ref<HTMLElement | null>(null)
const search = ref<HTMLInputElement | null>(null)
const { trapFocus } = useDialogFocus(panel)
const directory = shallowRef<WebDirectory | null>(null)
const requestedPath = ref('')
const loading = ref(false)
const error = ref('')
const downloading = ref<string | null>(null)
let pending: AbortController | undefined
const downloads = new AbortController()
const query = ref('')
const order = ref<SortOrder>('name')
const pageSize = 80
const limit = ref(pageSize)
const sorted = computed(() => sortedEntries(directory.value?.entries ?? [], order.value))
const matches = computed(() => filterEntries(sorted.value, query.value))
watch(matches, () => {
  limit.value = pageSize
  if (body.value) body.value.scrollTop = 0
})

const crumbs = computed(() => {
  let path = ''
  return requestedPath.value.split('/').filter(Boolean).map(name => {
    path = path ? `${path}/${name}` : name
    return { name, path }
  })
})
const parentPath = computed(() => crumbs.value[crumbs.value.length - 2]?.path ?? '')
watch(requestedPath, () => {
  panel.value?.querySelector('.current')?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
}, { flush: 'post' })

async function load(path: string) {
  pending?.abort()
  const request = new AbortController()
  pending = request
  if (path !== requestedPath.value) query.value = ''
  requestedPath.value = path
  loading.value = true
  error.value = ''
  directory.value = null
  const timer = window.setTimeout(() => request.abort(), 15000)
  try {
    const next = await readWebDirectory(props.shortcut.id, path, request.signal)
    if (pending === request) directory.value = next
  } catch (cause) {
    if (pending !== request) return
    error.value = request.signal.aborted ? '读取目录超时，请重试'
      : cause instanceof Error ? cause.message : '目录无法读取'
  } finally {
    window.clearTimeout(timer)
    if (pending === request) {
      pending = undefined
      loading.value = false
    }
  }
}

async function openEntry(entry: WebFileEntry) {
  if (entry.directory) return load(entry.path)
  if (downloading.value) return
  downloading.value = entry.path
  try {
    await downloadWebFile(props.shortcut.id, entry.path, entry.name, downloads.signal)
  } catch (cause) {
    if (!downloads.signal.aborted) toastStore.showToast(cause instanceof Error ? cause.message : '下载失败', 'error')
  } finally {
    downloading.value = null
  }
}

function focusSearch() {
  search.value?.focus()
  search.value?.select()
}
function onKey(event: KeyboardEvent) {
  if (event.isComposing || event.defaultPrevented || event.altKey) return
  if ((event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === 'f') {
    event.preventDefault()
    focusSearch()
  }
}
function clearQuery() {
  query.value = ''
  focusSearch()
}
async function showMore() {
  const first = limit.value
  limit.value += pageSize
  await nextTick()
  body.value?.querySelectorAll<HTMLElement>('.web-file-row')[first]?.focus()
}

useEscapeClose(() => emit('close'))
onMounted(() => { void load('') })
onBeforeUnmount(() => {
  pending?.abort()
  pending = undefined
  downloads.abort()
})
</script>

<template>
  <Transition name="dialog">
    <div class="dialog-overlay">
      <div ref="panel" class="dialog web-files-dialog" role="dialog" tabindex="-1" aria-modal="true" :aria-label="`浏览文件：${shortcut.name}`"
        @keydown.tab="trapFocus" @keydown="onKey">
        <div class="dialog-header">
          <AppIcon name="folderOpen" :size="18" />
          <h3>浏览文件</h3>
          <button class="dialog-close" type="button" title="关闭 (Esc)" aria-label="关闭浏览窗口" @click="emit('close')">
            <AppIcon name="x" :size="16" />
          </button>
        </div>
        <div class="web-files-path">
          <button class="browse-action up" type="button" aria-label="返回上级目录" title="返回上级目录"
            :disabled="!requestedPath" @click="load(parentPath)"><AppIcon name="arrowRight" /></button>
          <nav class="web-files-crumbs" aria-label="当前位置">
            <button type="button" :class="{ current: !requestedPath }" :title="shortcut.name" @click="load('')">{{ shortcut.name }}</button>
            <template v-for="crumb in crumbs" :key="crumb.path">
              <AppIcon name="chevRight" :size="12" />
              <button type="button" :class="{ current: requestedPath === crumb.path }" :title="crumb.name" @click="load(crumb.path)">{{ crumb.name }}</button>
            </template>
          </nav>
          <button class="browse-action" type="button" aria-label="刷新目录" title="刷新目录" @click="load(requestedPath)">
            <AppIcon name="refresh" />
          </button>
        </div>
        <div class="web-files-tools">
          <div class="directory-filter">
            <AppIcon name="search" :size="15" />
            <input ref="search" v-model="query" aria-label="筛选当前目录" placeholder="筛选当前目录" autocomplete="off" spellcheck="false" />
            <button v-if="query" class="browse-action" type="button" aria-label="清除筛选" @click="clearQuery"><AppIcon name="x" :size="14" /></button>
          </div>
          <select v-model="order" aria-label="排序方式">
            <option value="name">名称升序</option>
            <option value="name-desc">名称降序</option>
            <option value="size-desc">大文件优先</option>
            <option value="size">小文件优先</option>
          </select>
        </div>
        <div ref="body" class="dialog-body web-files-body" :aria-busy="loading">
          <div v-if="loading" class="web-files-state" role="status">正在读取目录…</div>
          <div v-else-if="error" class="web-files-state" role="alert">
            <span>{{ error }}</span>
            <button class="btn-secondary" type="button" @click="load(requestedPath)">重试</button>
          </div>
          <div v-else-if="!sorted.length" class="web-files-state">目录为空</div>
          <div v-else-if="!matches.length" class="web-files-state">
            <AppIcon name="searchEmpty" :size="24" />当前目录没有匹配项
            <button class="btn-secondary" type="button" @click="clearQuery">显示全部</button>
          </div>
          <div v-else class="web-files-list">
            <button v-for="entry in matches.slice(0, limit)" :key="entry.path" class="web-file-row" type="button"
              :disabled="!entry.directory && !!downloading" @click="openEntry(entry)">
              <AppIcon :name="entry.directory ? 'folder' : 'file'" :size="16" />
              <span class="web-file-name" :title="entry.name">{{ entry.name }}</span>
              <span class="web-file-size">{{ entry.directory ? '目录' : downloading === entry.path ? '准备下载…' : sizeText(entry.size) }}</span>
              <AppIcon :name="entry.directory ? 'chevRight' : 'download'" :size="14" />
            </button>
            <button v-if="matches.length > limit" class="web-file-more" type="button" @click="showMore">显示更多（还有 {{ matches.length - limit }} 项）</button>
          </div>
        </div>
        <div class="dialog-footer">
          <span v-if="directory" role="status">{{ query.trim() ? '匹配 ' + matches.length + ' / ' : '共 ' }}{{ sorted.length }} 项</span>
          <button class="btn-secondary" type="button" @click="emit('close')">关闭</button>
        </div>
      </div>
    </div>
  </Transition>
</template>

<style scoped>
.web-files-dialog { width: 580px; height: min(560px, 82dvh); max-width: calc(100vw - 24px); background: var(--stage-bg); }
.web-files-path, .web-files-tools, .directory-filter, .browse-action, .web-file-row, .web-files-crumbs { display: flex; align-items: center; gap: 8px; }
.web-files-path, .web-files-tools { flex: none; padding: 0 16px; }
.web-files-path { margin-block: 6px; }
.browse-action { border: none; border-radius: var(--radius-md); width: 32px; height: 32px; justify-content: center; flex: none; color: var(--text-secondary); background: none; cursor: pointer; }
.browse-action:disabled { opacity: 0.38; cursor: default; }
.browse-action:hover:not(:disabled), .web-file-row:hover:not(:disabled), .web-file-row:focus-visible, .web-file-more:hover { background: var(--hover); }
.up svg { transform: rotate(-90deg); }
.web-files-crumbs { flex: 1; min-width: 0; overflow-x: auto; white-space: nowrap; color: var(--text-muted); }
.web-files-crumbs svg { flex: none; }
.web-files-crumbs button { flex: none; max-width: min(180px, 46vw); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; border: 0; padding: 7px 0; background: none; color: var(--accent); cursor: pointer; font: inherit; font-size: var(--text-sm); }
.web-files-crumbs button.current { color: var(--text); font-weight: 600; }
.web-files-tools { padding-bottom: 12px; }
.directory-filter, .web-files-tools select { height: 36px; border-radius: var(--radius-md); border: 1px solid var(--border-strong); background: var(--surface); font: inherit; font-size: var(--text-sm); color: var(--text); }
.directory-filter { flex: 1; min-width: 0; color: var(--text-muted); padding-left: 10px; }
.directory-filter:focus-within { border-color: var(--accent); }
.directory-filter input:focus { box-shadow: none; }
.directory-filter input { flex: 1; min-width: 0; border: none; outline: none; padding: 0; background: transparent; font: inherit; color: var(--text); }
.web-files-tools select { width: auto; flex: none; padding-inline: 8px; cursor: pointer; }
.web-files-body { padding: 0 12px 8px 16px; overscroll-behavior: contain; }
.web-files-list { border-top: 1px solid var(--border); }
.web-file-row, .web-file-more { width: 100%; min-height: 44px; padding: 7px 4px; border: 0; border-bottom: 1px solid var(--border); background: none; color: var(--text-secondary); cursor: pointer; text-align: left; font: inherit; }
.web-file-more { text-align: center; color: var(--accent); }
.web-file-row:disabled { cursor: wait; opacity: 0.7; }
.web-file-name { flex: 1; min-width: 0; overflow-wrap: anywhere; font-size: var(--text-content); color: var(--text); }
.web-file-size, .dialog-footer span { flex: none; font-size: var(--text-xs); color: var(--text-muted); font-variant-numeric: tabular-nums; }
.dialog-footer span { margin-inline-end: auto; }
.web-files-state { display: flex; align-items: center; justify-content: center; flex-direction: column; gap: 12px; height: 100%; font-size: var(--text-sm); color: var(--text-muted); text-align: center; overflow-wrap: anywhere; }
@media (max-width: 480px) {
  .web-files-path, .web-files-tools { padding-inline: 10px; }
  .web-files-body { padding-inline: 10px 6px; }
  .web-files-tools select { padding-inline: 4px; }
  .directory-filter input { font-size: 16px; }
  .web-file-row { min-height: 48px; }
}
</style>
