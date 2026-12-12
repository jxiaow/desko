<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, watchEffect } from 'vue'
import { open as dialogOpen } from '@tauri-apps/plugin-dialog'
import { fileShortcutsApi as api } from '../../services/api/fileShortcuts'
import type { FileShortcut } from '../../types'
import { useToastStore } from '../../stores/toast'
import { useConfirmStore } from '../../stores/confirm'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { useGridKeys } from '../../composables/useGridKeys'
import EmptyIllustration from '../shared/EmptyIllustration.vue'
import AppIcon from '../shared/AppIcon.vue'
import { usePageHeadStore } from '../../stores/pageHead'
import { onOpenRecord } from '../../composables/useRecordNavigation'
import { usePageActive } from '../../composables/usePageActive'
import { useWorkspaceLayout, workspaceToolbarTarget } from '../layout/workspaceLayout'
import { isWebRuntime } from '../../services/runtime'
import { writeClipboardText } from '../../utils/clipboard'
import { isPageShortcutBlocked } from '../../utils/pageShortcuts'
import { downloadWebFile } from './webFiles'
import WebFilesDialog from './WebFilesDialog.vue'

const pageActive = usePageActive()
const workspaceLayout = useWorkspaceLayout()

const props = defineProps<{
  searchKeyword: string
  loading: boolean
  /** 上一次加载的失败原因；非空时显示「加载失败 · 重试」而不是空态 */
  loadError?: string | null
  filteredShortcuts: FileShortcut[]
  totalShortcuts: number
}>()

const toastStore = useToastStore()
const confirmStore = useConfirmStore()
const webRuntime = isWebRuntime()
const filters = [
  { value: 'all', label: '全部' },
  { value: 'folder', label: '目录' },
  { value: 'file', label: '文件' },
] as const
const typeFilter = ref<(typeof filters)[number]['value']>('all')
const visibleShortcuts = computed(() => props.filteredShortcuts.filter(
  shortcut => typeFilter.value === 'all' || shortcut.shortcut_type === typeFilter.value,
))
const hasFilters = computed(() => !!props.searchKeyword || typeFilter.value !== 'all')

const browsingShortcut = ref<FileShortcut | null>(null)

const emit = defineEmits<{
  'update:searchKeyword': [value: string]
  addShortcut: [name: string, path: string, type: 'file' | 'folder', notes: string]
  updateShortcut: [id: string, name: string, path: string, type: 'file' | 'folder', notes: string]
  removeShortcut: [id: string]
  retryLoad: []
}>()

const showAddDialog = ref(false)
const editingId = ref<string | null>(null)
const emptyForm = () => ({ name: '', path: '', type: 'file' as FileShortcut['shortcut_type'], notes: '' })
const addForm = ref(emptyForm())
const dialogTitle = computed(() => editingId.value ? '编辑快捷方式' : '添加快捷方式')

const contextMenu = ref<{ x: number; y: number; shortcut: FileShortcut; trigger: HTMLElement } | null>(null)
const ctxPanel = ref<HTMLElement | null>(null)

const clearFilters = () => {
  typeFilter.value = 'all'
  emit('update:searchKeyword', '')
}

onOpenRecord('files', async id => {
  if (!visibleShortcuts.value.some(item => item.id === id)) clearFilters()
  await nextTick()
  if (!pageActive.value) return
  const row = document.querySelector<HTMLElement>(`.shortcut-row[data-id="${CSS.escape(id)}"]`)
  row?.focus({ preventScroll: true })
  row?.scrollIntoView({ block: 'nearest' })
})

const pickFile = async () => {
  try {
    const selected = await dialogOpen({
      multiple: false,
      directory: false,
    })
    if (selected && typeof selected === 'string') {
      addForm.value.path = selected
      const parts = selected.replace(/\\/g, '/').split('/')
      addForm.value.name = parts[parts.length - 1] || selected
      addForm.value.type = 'file'
    }
  } catch (e) {
    console.error('Failed to pick file:', e)
    toastStore.showToast('选择文件失败', 'error')
  }
}

const pickFolder = async () => {
  try {
    const selected = await dialogOpen({
      multiple: false,
      directory: true,
    })
    if (selected && typeof selected === 'string') {
      addForm.value.path = selected
      const parts = selected.replace(/\\/g, '/').split('/')
      const filtered = parts.filter(Boolean)
      addForm.value.name = filtered[filtered.length - 1] || selected
      addForm.value.type = 'folder'
    }
  } catch (e) {
    console.error('Failed to pick folder:', e)
    toastStore.showToast('选择文件夹失败', 'error')
  }
}

const onPathInput = () => {
  const path = addForm.value.path.trim()
  if (!path) return
  const normalized = path.replace(/\\/g, '/')
  const parts = normalized.split('/')
  const name = parts[parts.length - 1] || ''
  if (!addForm.value.name || addForm.value.name === addForm.value.path) {
    addForm.value.name = name
  }
  // Auto detect type based on extension or trailing slash
  if (normalized.endsWith('/') || !name.includes('.')) {
    addForm.value.type = 'folder'
  } else {
    addForm.value.type = 'file'
  }
}

const pastePath = async () => {
  try {
    const text = (await navigator.clipboard.readText()).trim()
    if (!text) {
      toastStore.showToast('剪贴板为空')
      return
    }
    addForm.value.path = text
    onPathInput()
  } catch {
    toastStore.showToast('读取剪贴板失败', 'error')
  }
}

const openEdit = (shortcut: FileShortcut) => {
  addForm.value = { name: shortcut.name, path: shortcut.path, type: shortcut.shortcut_type, notes: shortcut.notes ?? '' }
  editingId.value = shortcut.id
  showAddDialog.value = true
}

const doAdd = () => {
  if (!addForm.value.name.trim() || !addForm.value.path.trim()) {
    toastStore.showToast('请填写名称和路径', 'error')
    return
  }
  if (editingId.value) {
    emit('updateShortcut', editingId.value, addForm.value.name, addForm.value.path, addForm.value.type, addForm.value.notes)
  } else {
    emit('addShortcut', addForm.value.name, addForm.value.path, addForm.value.type, addForm.value.notes)
  }
  closeDialog()
}

const closeDialog = () => {
  showAddDialog.value = false
  editingId.value = null
  addForm.value = emptyForm()
}

useEscapeClose(closeDialog, () => showAddDialog.value)
const shortcutDialog = ref<HTMLElement | null>(null)
const { trapFocus } = useDialogFocus(shortcutDialog, {
  when: () => showAddDialog.value,
  initialFocus: '[name=path]',
})

const openShortcut = async (shortcut: FileShortcut) => {
  try {
    if (webRuntime) {
      if (shortcut.shortcut_type === 'folder') {
        browsingShortcut.value = shortcut
      } else {
        await downloadWebFile(shortcut.id, '', shortcut.name)
      }
      return
    }
    await api.openFile(shortcut.path)
  } catch (cause) {
    toastStore.showToast(webRuntime && cause instanceof Error ? cause.message : '无法打开，文件可能不存在', 'error')
  }
}

const fitContextMenu = () => {
  const menu = contextMenu.value
  const panel = ctxPanel.value
  if (!menu || !panel) return
  const { width, height } = panel.getBoundingClientRect()
  menu.x = Math.max(8, Math.min(menu.x, document.documentElement.clientWidth - width - 8))
  menu.y = Math.max(8, Math.min(menu.y, window.innerHeight - height - 8))
}

const closeContextMenu = (restoreFocus = false) => {
  const trigger = contextMenu.value?.trigger
  contextMenu.value = null
  if (restoreFocus) trigger?.focus({ preventScroll: true })
}

const openContextMenu = async (event: MouseEvent, shortcut: FileShortcut, fromButton = false) => {
  if (webRuntime) return
  event.preventDefault()
  const trigger = event.currentTarget as HTMLElement
  if (fromButton && contextMenu.value?.trigger === trigger) {
    closeContextMenu(true)
    return
  }
  const rect = trigger.getBoundingClientRect()
  const useAnchor = fromButton || (!event.clientX && !event.clientY)
  const menu = {
    x: fromButton ? rect.right - 176 : useAnchor ? rect.left : event.clientX,
    y: useAnchor ? rect.bottom + 4 : event.clientY,
    shortcut,
    trigger,
  }
  contextMenu.value = menu
  await nextTick()
  if (contextMenu.value?.trigger !== trigger) return
  fitContextMenu()
  ctxPanel.value?.querySelector('button')?.focus({ preventScroll: true })
}

const dismissContextMenu = (event: MouseEvent) => {
  if (event.target instanceof Node && !ctxPanel.value?.contains(event.target)) closeContextMenu()
}

useEscapeClose(() => closeContextMenu(true), () => !!contextMenu.value)
watch([visibleShortcuts, pageActive], () => closeContextMenu())

const runOnMenu = (fn: (shortcut: FileShortcut) => void) => {
  const shortcut = contextMenu.value?.shortcut
  closeContextMenu(true)
  if (shortcut) fn(shortcut)
}

const onMenuKeydown = (event: KeyboardEvent) => {
  if (event.key === 'Tab') {
    closeContextMenu(true)
    return
  }
  if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return
  const items = Array.from(ctxPanel.value?.querySelectorAll('button') ?? [])
  if (!items.length) return
  event.preventDefault()
  const index = items.findIndex(item => item === document.activeElement)
  const next = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1
    : (index + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length
  items[next].focus({ preventScroll: true })
}

const confirmDelete = (shortcut: FileShortcut) => {
  confirmStore.showConfirm('删除快捷方式', `「${shortcut.name}」将被移除，本机文件不受影响。`, () => {
    emit('removeShortcut', shortcut.id)
    toastStore.showToast('已删除')
  })
}

const revealShortcut = async (shortcut: FileShortcut) => {
  try {
    await api.revealFileShortcut(shortcut.path)
  } catch {
    toastStore.showToast('无法打开所在目录', 'error')
  }
}

const openInTerminal = async (shortcut: FileShortcut) => {
  try {
    await api.openTerminal(shortcut.path)
  } catch (e: any) {
    const msg = typeof e === 'string' ? e : e?.message
    toastStore.showToast(msg || '无法打开终端', 'error')
  }
}

/* 复制 morph：成功后钮面短暂翻成对勾做回执，toast 照旧 */
const copiedId = ref<string | null>(null)
let copiedTimer: number | undefined
const copyPathToClipboard = async (shortcut: FileShortcut) => {
  try {
    await writeClipboardText(shortcut.path)
    toastStore.showToast('地址已复制')
    copiedId.value = shortcut.id
    if (copiedTimer) window.clearTimeout(copiedTimer)
    copiedTimer = window.setTimeout(() => { copiedId.value = null }, 1400)
  } catch {
    toastStore.showToast('复制失败', 'error')
  }
}

const getFileExt = (path: string) => {
  const file = path.split(/[\\/]/).pop() ?? ''
  const dot = file.lastIndexOf('.')
  return dot > 0 ? file.slice(dot + 1).toLowerCase() : ''
}

/* 二维游走 + C 复制路径：列数按网格实测，Enter/Space 的开启动作留在卡片自身 */
const { onGridKeydown } = useGridKeys({
  cardSelector: '.shortcut-row',
  onCopy: (id) => {
    if (webRuntime) return
    const shortcut = visibleShortcuts.value.find(s => s.id === id)
    if (shortcut) void copyPathToClipboard(shortcut)
  },
})

/* ── Ctrl/Cmd+K 聚焦搜索：与收藏/小记页同一条快捷键，仅在本页可见时处理 ── */
const searchRef = ref<HTMLInputElement | null>(null)
const isMac = /Mac|iPhone|iPad/.test(navigator.platform)
const kbdHint = computed(() => (isMac ? '⌘K' : 'Ctrl K'))

const onGlobalKey = (e: KeyboardEvent) => {
  if (!pageActive.value) return
  if (e.defaultPrevented || e.isComposing) return
  /* Ctrl/Cmd+Enter：弹窗开着即为保存，优先于其它键位 */
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
    if (showAddDialog.value && e.target instanceof Element && e.target.closest('.shortcut-dialog')) {
      e.preventDefault()
      const pathInput = e.target instanceof HTMLInputElement && e.target.name === 'path' ? e.target : null
      pathInput?.blur()
      doAdd()
      if (showAddDialog.value) pathInput?.focus()
    }
    return
  }
  if (isPageShortcutBlocked(e)) return
  if (searchRef.value && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault()
    searchRef.value.focus()
    searchRef.value.select()
  }
}

onMounted(() => {
  document.addEventListener('click', dismissContextMenu)
  window.addEventListener('resize', fitContextMenu)
  window.addEventListener('keydown', onGlobalKey)
})

onBeforeUnmount(() => {
  window.clearTimeout(copiedTimer)
  document.removeEventListener('click', dismissContextMenu)
  window.removeEventListener('resize', fitContextMenu)
  window.removeEventListener('keydown', onGlobalKey)
})

const pageHead = usePageHeadStore()
watchEffect(() => {
  if (pageActive.value) pageHead.setHead('文件快捷', visibleShortcuts.value.length ? `${visibleShortcuts.value.length} 项` : '')
})
</script>

<template>
  <div class="files-module">
    <Teleport :to="workspaceToolbarTarget" :disabled="!workspaceLayout || !pageActive" defer>
      <div class="stage-bar files-stage-bar">
        <div class="bar-l">
          <h1 class="stage-title">文件快捷</h1>
          <div class="seg" role="group" aria-label="快捷方式类型">
            <button
              v-for="filter in filters"
              :key="filter.value"
              type="button"
              :class="{ active: typeFilter === filter.value }"
              :aria-pressed="typeFilter === filter.value"
              @click="typeFilter = filter.value"
            >{{ filter.label }}</button>
          </div>
        </div>
        <div class="bar-r">
          <div class="search-wrap">
            <AppIcon name="search" :size="14" />
            <input
              ref="searchRef"
              :value="searchKeyword"
              :title="webRuntime ? '按名称搜索，空格分词' : '搜索名称、路径和备注，空格分词'"
              :placeholder="webRuntime ? '搜索名称' : '搜索名称、路径'"
              :aria-label="webRuntime ? '搜索名称' : '搜索名称、路径'"
              @input="emit('update:searchKeyword', ($event.target as HTMLInputElement).value)"
            />
            <kbd v-if="!searchKeyword" class="search-kbd">{{ kbdHint }}</kbd>
            <button v-if="searchKeyword" type="button" title="清除搜索" aria-label="清除搜索" @click="emit('update:searchKeyword', '')">
              <AppIcon name="x" :size="13" />
            </button>
          </div>
          <button v-if="!webRuntime" class="btn btn-primary" type="button" @click="showAddDialog = true">
            <AppIcon name="plus" :size="14" />添加快捷方式
          </button>
        </div>
      </div>
    </Teleport>

    <div v-if="loading" class="scroll-body" role="status" aria-label="正在加载文件快捷方式">
      <div class="panel skeleton-panel" aria-hidden="true">
        <div class="skel"></div>
        <div v-for="n in 3" :key="n" class="skel skeleton-row"></div>
      </div>
    </div>

    <div v-else-if="loadError || !visibleShortcuts.length" class="state-box">
      <div v-if="loadError" class="state-inner" role="alert">
        <h2 class="empty-title state-error">读取文件快捷方式失败</h2>
        <p>{{ loadError }}</p>
        <button class="btn btn-primary" type="button" @click="emit('retryLoad')">重试</button>
      </div>
      <div v-else-if="hasFilters && (totalShortcuts || searchKeyword)" class="state-inner">
        <h2 class="empty-title">未找到匹配结果</h2>
        <p>尝试更换关键词或清除当前筛选。</p>
        <button class="btn btn-ghost" type="button" @click="clearFilters">清除筛选</button>
      </div>
      <div v-else class="state-inner">
        <EmptyIllustration icon="folderOpen" />
        <h2 class="empty-title">还没有文件快捷方式</h2>
        <p>{{ webRuntime ? '请在桌面端添加文件快捷方式，之后可在这里访问。' : '添加常用文件或目录，随时打开或复制路径。' }}</p>
        <button v-if="!webRuntime" class="btn btn-primary" type="button" @click="showAddDialog = true">
          <AppIcon name="plus" :size="14" />添加第一条
        </button>
      </div>
    </div>

    <div v-else class="scroll-body" @scroll="closeContextMenu()">
      <div class="panel shortcut-list" :class="{ 'browser-list': webRuntime }" @keydown="onGridKeydown">
        <div v-if="!webRuntime" class="t-head" aria-hidden="true">
          <span>名称（右键更多操作）</span><span>本地路径</span><span>快捷操作</span>
        </div>
        <div
          v-for="shortcut in visibleShortcuts"
          :key="shortcut.id"
          class="t-row shortcut-row"
          :data-id="shortcut.id"
          role="button"
          tabindex="0"
          :aria-label="webRuntime ? `${shortcut.shortcut_type === 'folder' ? '浏览' : '下载'} ${shortcut.name}` : `打开 ${shortcut.name}`"
          @click="openShortcut(shortcut)"
          @keydown.enter.self.prevent="openShortcut(shortcut)"
          @keydown.space.self.prevent="openShortcut(shortcut)"
          @contextmenu="openContextMenu($event, shortcut)"
        >
          <div class="row-identity">
            <span v-if="shortcut.shortcut_type === 'folder'" class="avatar folder-avatar" aria-label="目录"><AppIcon name="folder" :size="18" /></span>
            <span v-else class="avatar file-avatar" :data-ext="getFileExt(webRuntime ? shortcut.name : shortcut.path)" :title="getFileExt(webRuntime ? shortcut.name : shortcut.path).toUpperCase()">
              {{ getFileExt(webRuntime ? shortcut.name : shortcut.path).toUpperCase() || 'FILE' }}
            </span>
            <span class="row-name" :title="shortcut.name">{{ shortcut.name }}</span>
          </div>
          <AppIcon v-if="webRuntime" class="browser-action" :name="shortcut.shortcut_type === 'folder' ? 'chevRight' : 'download'" :size="16" />
          <span v-else class="mono shortcut-path" :title="shortcut.path">{{ shortcut.path }}</span>
          <div v-if="!webRuntime" class="row-acts" @click.stop>
            <button class="btn btn-ghost" type="button" @click="openShortcut(shortcut)">打开</button>
            <button
              class="btn btn-ghost copy-button"
              :class="{ copied: copiedId === shortcut.id }"
              type="button"
              :title="copiedId === shortcut.id ? '已复制' : '复制地址 (C)'"
              @click="copyPathToClipboard(shortcut)"
            >{{ copiedId === shortcut.id ? '✓ 已复制' : '复制' }}</button>
            <button class="btn btn-ghost" type="button" title="在终端中打开" @click="openInTerminal(shortcut)">终端</button>
            <button
              class="btn btn-ghost"
              type="button"
              title="更多操作"
              aria-label="更多操作"
              aria-haspopup="menu"
              :aria-expanded="contextMenu?.shortcut.id === shortcut.id"
              @click="openContextMenu($event, shortcut, true)"
            >···</button>
          </div>
        </div>
      </div>
    </div>

    <Teleport to="body">
      <Transition name="dialog">
        <div v-if="!webRuntime && showAddDialog" class="dialog-overlay files-overlay" @mousedown.self.prevent>
          <div
            ref="shortcutDialog"
            class="modal shortcut-dialog"
            role="dialog"
            aria-modal="true"
            :aria-label="dialogTitle"
            tabindex="-1"
            @keydown.tab="trapFocus"
          >
            <div class="modal-head">
              <h3>{{ dialogTitle }}</h3>
              <button class="modal-close" type="button" title="关闭" aria-label="关闭" @click="closeDialog">
                <AppIcon name="x" :size="16" />
              </button>
            </div>
            <div class="modal-body">
              <div>
                <label class="field-lbl" for="shortcut-path">本地路径 *</label>
                <input id="shortcut-path" v-model="addForm.path" name="path" class="input mono" placeholder="文件或文件夹路径" @change="onPathInput" />
                <div class="path-actions">
                  <button class="btn btn-ghost" type="button" @click="pastePath">从剪贴板粘贴</button>
                  <button class="btn btn-ghost" type="button" @click="pickFile">选择文件</button>
                  <button class="btn btn-ghost" type="button" @click="pickFolder">选择文件夹</button>
                </div>
              </div>
              <div class="form-identity">
                <div>
                  <label class="field-lbl" for="shortcut-name">显示名称 *</label>
                  <input id="shortcut-name" v-model="addForm.name" class="input" placeholder="快捷方式名称" />
                </div>
                <div>
                  <span class="field-lbl" id="shortcut-type-label">类型</span>
                  <div class="seg" role="group" aria-labelledby="shortcut-type-label">
                    <button type="button" :class="{ active: addForm.type === 'folder' }" :aria-pressed="addForm.type === 'folder'" @click="addForm.type = 'folder'">文件夹</button>
                    <button type="button" :class="{ active: addForm.type === 'file' }" :aria-pressed="addForm.type === 'file'" @click="addForm.type = 'file'">文件</button>
                  </div>
                </div>
              </div>
              <div>
                <label class="field-lbl" for="shortcut-notes">备注</label>
                <textarea id="shortcut-notes" v-model="addForm.notes" class="input notes-input" rows="2"></textarea>
              </div>
            </div>
            <div class="modal-foot">
              <button class="btn btn-ghost" type="button" @click="closeDialog">取消</button>
              <button class="btn btn-primary" type="button" @click="doAdd">保存</button>
            </div>
          </div>
        </div>
      </Transition>

      <div
        v-if="!webRuntime && contextMenu"
        ref="ctxPanel"
        role="menu"
        aria-label="快捷方式操作"
        class="ctx-menu shortcut-context"
        :style="{ top: contextMenu.y + 'px', left: contextMenu.x + 'px' }"
        @keydown="onMenuKeydown"
      >
        <button type="button" role="menuitem" @click="runOnMenu(openShortcut)">打开</button>
        <button type="button" role="menuitem" @click="runOnMenu(revealShortcut)">在资源管理器定位</button>
        <button type="button" role="menuitem" @click="runOnMenu(openInTerminal)">在终端中打开</button>
        <button type="button" role="menuitem" :class="{ copied: copiedId === contextMenu.shortcut.id }" @click="copyPathToClipboard(contextMenu.shortcut)">
          {{ copiedId === contextMenu.shortcut.id ? '✓ 已复制' : '复制路径' }}
        </button>
        <button type="button" role="menuitem" @click="runOnMenu(openEdit)">编辑</button>
        <div class="ctx-sep" role="separator"></div>
        <button class="danger" type="button" role="menuitem" @click="runOnMenu(confirmDelete)">删除快捷方式</button>
      </div>
    </Teleport>

    <WebFilesDialog v-if="browsingShortcut" :shortcut="browsingShortcut" @close="browsingShortcut = null" />
  </div>
</template>

<style scoped>
/* The files toolbar supplies its own title and keeps the workspace toolbar slot. */
:global(.workspace-head:has(.files-stage-bar)) { padding: 0; border-bottom: 0; }
:global(#workspace-page-toolbar:has(> .files-stage-bar)) { padding: 0; }
:global(#workspace-page-toolbar:has(> .files-stage-bar) > .workspace-page-identity) { display: none; }
:global(.app-root.web-runtime .workspace-main > .workspace-head:has(.files-stage-bar)) { padding-block: 0; }

.files-module {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}

.files-stage-bar {
  display: flex;
  flex: 0 0 100%;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
  min-height: var(--stage-header-height);
  padding: 6px 18px;
  border-bottom: 1px solid var(--border);
  pointer-events: auto;
}
.files-module > .files-stage-bar { flex: 0 0 auto; }
.bar-l, .bar-r { display: flex; align-items: center; gap: 8px; min-width: 0; }
.stage-title { font-size: var(--stage-title-size); font-weight: 650; letter-spacing: -0.01em; margin: 0; white-space: nowrap; }
.seg { flex-shrink: 0; }
.seg button { white-space: nowrap; }
.search-wrap {
  display: flex;
  flex: 1;
  align-items: center;
  gap: 6px;
  min-width: 0;
  height: var(--workspace-button-height, 28px);
  padding: 0 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--input-bg);
  color: var(--text-3);
  transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
}
@media (min-width: 761px) {
  .search-wrap { max-width: 232px; }
}
.search-wrap:focus-within { border-color: var(--accent); box-shadow: var(--focus-ring); }
.search-wrap > svg, .search-wrap > button { flex-shrink: 0; }
.search-wrap > button { display: grid; place-items: center; padding: 0; color: inherit; }
.search-wrap > button, .modal-close, .ctx-menu button { border: 0; background: transparent; cursor: pointer; }
.search-wrap input {
  width: 148px;
  min-width: 0;
  padding: 0;
  border: 0;
  outline: none;
  background: transparent;
  color: var(--text-1);
  font-size: var(--text-xs);
}
.search-kbd { position: static; margin: 0; font-size: 10px; white-space: nowrap; }

.btn {
  display: inline-flex;
  flex: 0 0 auto;
  align-items: center;
  justify-content: center;
  gap: 5px;
  height: var(--workspace-button-height, 28px);
  padding: 0 10px;
  border-radius: var(--radius-sm);
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
  white-space: nowrap;
}
.btn-primary { background: var(--btn-primary-bg); color: var(--btn-primary-text); font-weight: 600; }

.scroll-body { flex: 1; min-height: 0; overflow-y: auto; scrollbar-gutter: stable; padding: 16px 18px 28px; }
.panel {
  container: file-list / inline-size;
  overflow: hidden;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--surface);
  box-shadow: var(--rim);
}
.t-head, .t-row {
  display: grid;
  grid-template-columns: minmax(0, 1.3fr) minmax(0, 2fr) 196px;
  align-items: center;
  gap: 12px;
  padding-inline: 16px;
}
.t-head {
  height: 34px;
  border-bottom: 1px solid var(--border);
  background: var(--head-bg);
  color: var(--text-3);
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
}
.t-head > :last-child { text-align: right; }
.t-row { min-height: var(--table-row-height); padding-block: 7px; border-bottom: 1px solid var(--border); cursor: pointer; }
.t-row:last-child { border-bottom: 0; }
.t-row:hover { background: var(--hover-bg); }
.t-row:focus { outline: 2px solid var(--accent); outline-offset: -2px; }
.browser-list .t-row { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; }
.browser-action { color: var(--text-muted); }
.row-identity { display: flex; align-items: center; gap: 10px; min-width: 0; }
.avatar {
  display: block;
  flex: 0 0 30px;
  width: 30px;
  height: 30px;
  overflow: hidden;
  text-align: center;
  text-overflow: ellipsis;
  white-space: nowrap;
  border-radius: 8px;
  background: var(--chip-bg);
  color: var(--text-2);
  font: 600 11px/30px var(--font-mono);
}
.folder-avatar { display: grid; place-items: center; background: var(--accent-soft); color: var(--text-brand); }
.file-avatar { font-size: 10px; }
.file-avatar[data-ext="pdf"] { background: var(--danger-bg); color: var(--danger); }
.file-avatar:is([data-ext="xlsx"], [data-ext="xls"], [data-ext="csv"]) { background: var(--accent-soft); color: var(--text-brand); }
.file-avatar:is([data-ext="doc"], [data-ext="docx"], [data-ext="md"]) { background: color-mix(in srgb, var(--usage-fresh) 12%, transparent); color: color-mix(in srgb, var(--usage-fresh) 65%, var(--text)); }
.row-name, .shortcut-path { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.row-name { font-weight: 500; color: var(--text-1); }
.mono { font-family: var(--font-mono), var(--font-ui); font-variant-numeric: tabular-nums; }
.mono::placeholder { font-family: var(--font-ui); }
.shortcut-path { font-size: var(--text-sm); color: var(--text-muted); }
.row-acts { display: flex; justify-content: flex-end; gap: 4px; }
.row-acts .btn { height: 28px; padding-inline: 8px; }
.shortcut-list .row-acts .btn-ghost { background: none; border-color: transparent; }
.shortcut-list .row-acts .btn-ghost:hover, .shortcut-list .row-acts .btn-ghost[aria-expanded="true"] { background: var(--surface); border-color: var(--border-hi); }
.shortcut-list .row-acts .btn-ghost:first-child { color: var(--text-brand); }
.copy-button { min-width: 60px; }
.copied { color: var(--success); }
@container file-list (max-width: 510px) {
  .t-head { display: none; }
  .t-row { display: flex; flex-direction: column; align-items: stretch; gap: 6px; padding: 12px 14px; }
}

.state-box { flex: 1; display: grid; place-items: center; padding: 32px; overflow: auto; text-align: center; }
.state-inner { display: flex; flex-direction: column; align-items: center; gap: 10px; max-width: 340px; min-width: 0; }
.state-inner p { color: var(--text-2); overflow-wrap: anywhere; }
.empty-title { margin: 0; font-size: var(--text-lg); font-weight: var(--weight-semibold); color: var(--text-1); }
.state-error { color: var(--danger); }
.skeleton-panel { display: flex; flex-direction: column; gap: 12px; padding: 18px; }
.skel { width: 32%; height: 14px; border-radius: 5px; background: var(--chip-bg); animation: files-skeleton 1.1s infinite alternate; }
.skeleton-row { width: 100%; height: 38px; }
.skeleton-row:last-child { width: 70%; }
@keyframes files-skeleton { from { opacity: 0.4; } to { opacity: 0.85; } }
@media (prefers-reduced-motion: reduce) { .skel { animation: none; } }

.files-overlay { background: var(--overlay); }
.shortcut-dialog { background: var(--stage-bg); border-color: var(--border-hi); }
.shortcut-dialog .modal-head { justify-content: space-between; height: 48px; }
.modal-head h3 { margin: 0; font-size: var(--text-base); font-weight: var(--weight-semibold); }
.modal-close { display: grid; place-items: center; width: 28px; height: 28px; color: var(--text-2); border-radius: var(--radius-sm); }
.modal-close:hover { background: var(--hover-bg); color: var(--text-1); }
.field-lbl { display: block; margin-bottom: 5px; color: var(--text-2); font-size: var(--text-xs); font-weight: var(--weight-medium); }
.shortcut-dialog .input {
  width: 100%;
  height: 32px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--input-bg);
  color: var(--text-1);
  font-size: var(--text-sm);
  transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
}
.shortcut-dialog .input:focus { border-color: var(--accent); box-shadow: var(--focus-ring); }
.shortcut-dialog .notes-input { height: auto; min-height: 54px; padding-block: 6px; resize: vertical; }
.path-actions { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 8px; }
.form-identity { display: grid; grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr); gap: 10px; align-items: end; }
.shortcut-dialog .form-identity .seg { display: grid; grid-template-columns: 1fr 1fr; width: 100%; }
.shortcut-dialog .modal-foot .btn { height: 30px; padding-inline: 14px; border-radius: var(--radius-sm); font-size: var(--text-xs); }

.ctx-menu {
  position: fixed;
  z-index: 90;
  display: flex;
  flex-direction: column;
  gap: 2px;
  width: min(176px, calc(100vw - 16px));
  max-height: calc(100dvh - 16px);
  overflow: auto;
  padding: 5px;
  border: 1px solid var(--border-hi);
  border-radius: var(--radius-lg);
  background: var(--surface-2);
  box-shadow: var(--shadow-pop);
}
.ctx-menu button { flex-shrink: 0; min-height: 28px; padding: 4px 8px; border-radius: var(--radius-sm); color: var(--text-2); text-align: left; font-size: var(--text-xs); }
.ctx-menu button:hover, .ctx-menu button:focus-visible { background: var(--hover-bg); color: var(--text-1); }
.ctx-menu button.copied, .row-acts .copied { color: var(--success); }
.ctx-menu button.danger { color: var(--danger); }
.ctx-sep { flex: 0 0 1px; margin: 3px 4px; background: var(--border); }

@media (max-width: 760px) {
  .files-stage-bar { padding: 12px 14px 10px; flex-direction: column; align-items: stretch; }
  .bar-l { justify-content: space-between; }
  .stage-title { font-size: var(--text-xl); font-weight: 700; }
  .search-wrap, .bar-r .btn, .state-inner .btn, .path-actions .btn { height: var(--workspace-button-height, 40px); border-radius: var(--radius-md); }
  .search-wrap input { width: 100%; font-size: 16px; }
  .search-kbd { display: none; }
  .scroll-body { padding: 12px 14px 24px; scrollbar-gutter: auto; }
  .t-head { display: none; }
  .t-row { display: flex; flex-direction: column; align-items: stretch; gap: 6px; padding: 12px 14px; }
  .row-acts { flex-wrap: wrap; }
  .row-acts .btn { height: 32px; border-radius: 8px; }
  .shortcut-dialog { width: 100%; max-width: 100%; height: 100%; max-height: 100%; border: 0; border-radius: 0; }
  .form-identity { grid-template-columns: 1fr; }
}
</style>
