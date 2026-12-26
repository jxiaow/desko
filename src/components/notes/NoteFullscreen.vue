<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { isWebRuntime } from '../../services/runtime'
import { openLinkFromClick } from '../../utils/openExternal'
import { NoteEditor } from './asyncNoteEditor'
import NoteToolbar from './NoteToolbar.vue'
import NoteDocumentTools, { type NoteHeading } from './NoteDocumentTools.vue'
import { noteDocumentStyle } from '../../services/noteTypography'
import { useToastStore } from '../../stores/toast'
import { toggleNoteTask } from '../../utils/toggleNoteTask'
import NoteAttachments from './NoteAttachments.vue'
import NoteMoreMenu from './NoteMoreMenu.vue'
import NoteScrollTop from './NoteScrollTop.vue'
import AppIcon from '../shared/AppIcon.vue'
import OptionSelect from '../shared/OptionSelect.vue'
import { formatAbsTime, stripTagsFromHtml, htmlToText, wordCount } from '../../utils/format'
import { noteDisplay, markNoteRhythm } from '../../utils/noteDisplay'
import { sanitizeNoteHtml } from '../../utils/sanitizeNoteHtml'
import { attachmentSrc, collectAttachmentNames, openNoteAttachment, resolveAssetHtml, unreferencedAttachments, type SaveImage } from '../../services/attachmentSrc'
import type { NoteExportFormat } from '../../utils/noteExport'
import type { Note, Attachment } from '../../types'
import { noteMeta, type NoteSaveState } from '../../stores/notes'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { noteTaskItems, noteTaskLabel, readNoteTaskHtml } from '../../utils/noteTasks'
import { createNoteReminderBadge, noteReminderBadge } from '../../utils/noteReminderBadge'
import type { NoteReminder } from '../../services/noteReminders'
import type { NoteEditorSelection } from '../../utils/noteEditorSelection'

const props = withDefaults(defineProps<{
  /** null 表示这是一条还没发布的小记（从胶囊输入进入全屏） */
  note: Note | null
  initialHtml: string
  attachments?: Attachment[]
  saveState?: NoteSaveState
  /** view = 只读浏览已存的小记；edit = 书写面 */
  mode?: 'edit' | 'view'
  /** 全屏书写面把剪贴板图片落盘的回调 */
  saveImage?: SaveImage
  inline?: boolean
  redesign?: boolean
  externalActions?: boolean
  publishing?: boolean
  copied?: boolean
  reminders?: NoteReminder[]
  initialSelection?: NoteEditorSelection
}>(), {
  attachments: () => [],
  saveState: '',
  mode: 'edit',
})

const emit = defineEmits<{
  update: [html: string]
  close: []
  back: []
  done: []
  discard: []
  publish: []
  edit: []
  addImage: []
  togglePin: []
  toggleStar: []
  toggleArchive: []
  copy: []
  copyMarkdown: []
  delete: []
  export: [format?: NoteExportFormat]
  encrypt: []
  relock: []
  removeLock: []
  removeAttachment: [attachmentId: string]
  tagClick: [tag: string]
  fullscreen: []
  remind: [task: number | string]
}>()

// The title uses the existing first-heading representation so notes, drafts,
// encryption and exports share the same document and storage format.
const initialDocument = document.createElement('template')
const separateTitle = props.redesign && props.mode === 'edit' && props.initialSelection?.titleInHeading !== false
if (separateTitle) initialDocument.innerHTML = sanitizeNoteHtml(props.initialHtml)
const firstHeading = initialDocument.content.firstElementChild
const hasHeading = separateTitle && noteDisplay(initialDocument.innerHTML).hideFirstBlock
const originalTitle = hasHeading ? firstHeading?.textContent?.trim() ?? '' : ''
const originalTitleHtml = hasHeading ? firstHeading?.outerHTML ?? '' : ''
if (hasHeading) firstHeading?.remove()
const title = ref(originalTitle)
const html = ref(hasHeading ? initialDocument.innerHTML : props.initialHtml)
const titleInput = ref<HTMLInputElement | null>(null)
const commandButton = ref<HTMLButtonElement | null>(null)
const editingHtml = computed(() => {
  if (!props.redesign || !title.value.trim()) return html.value
  if (title.value.trim() === originalTitle) return originalTitleHtml + html.value
  const heading = document.createElement('h1')
  heading.textContent = title.value.trim()
  return heading.outerHTML + html.value
})
const editorRef = ref<InstanceType<typeof NoteEditor> | null>(null)
const compactWebQuery = isWebRuntime() && typeof window.matchMedia === 'function' ? window.matchMedia('(max-width: 760px)') : null
const compactWeb = ref(compactWebQuery?.matches ?? false)
const syncHeader = (event: MediaQueryListEvent) => { compactWeb.value = event.matches }
onMounted(() => compactWebQuery?.addEventListener('change', syncHeader))
onBeforeUnmount(() => compactWebQuery?.removeEventListener('change', syncHeader))
const scrollRef = ref<HTMLElement | null>(null)

const toast = useToastStore()
const viewMode = computed(() => props.mode === 'view')
const surfaceLabel = computed(() => {
  const noun = props.redesign ? '笔记' : '小记'
  if (viewMode.value) return props.inline ? `预览${noun}` : `全屏查看${noun}`
  if (props.note) return props.inline ? `编辑${noun}` : `全屏编辑${noun}`
  return props.redesign ? '新建笔记' : '写一条小记'
})
/** 查看态直接跟库里的正文走，不走编辑草稿的本地快照 */
const contentHtml = computed(() =>
  viewMode.value ? props.note?.content_html ?? '' : editingHtml.value)
const displayHtml = computed(() => {
  const html = markNoteRhythm(
    resolveAssetHtml(stripTagsFromHtml(sanitizeNoteHtml(contentHtml.value))),
    !isWebRuntime(),
  )
  if (!props.reminders?.length || !viewMode.value || !html.includes('data-type="taskItem"')) return html
  const body = readNoteTaskHtml(html)
  const byTask = new Map(props.reminders.map(item => [item.taskId, item]))
  for (const [index, item] of noteTaskItems(body).entries()) {
    const reminder = byTask.get(item.dataset.taskId ?? '')
    if (!reminder || (item.dataset.checked === 'true' && reminder.rule === 'once')) continue
    const label = noteTaskLabel(item)
    const button = createNoteReminderBadge(noteReminderBadge(reminder, label || '待办事项'))
    button.dataset.remindTask = String(index)
    const container = item.querySelector(':scope > div > p, :scope > p') ?? item
    container.append(button)
  }
  return body.innerHTML
})
const display = computed(() => noteDisplay(displayHtml.value))
const noteTags = computed(() => noteMeta(contentHtml.value).tags)
const edited = computed(() => !!props.note && props.note.updated_at - props.note.created_at > 60_000)

const text = computed(() => htmlToText(contentHtml.value))

const tocItems = computed<NoteHeading[]>(() => {
  const raw = viewMode.value ? displayHtml.value : html.value
  if (!raw || !/<h[1-3]\b/i.test(raw)) return []
  const doc = new DOMParser().parseFromString(raw, 'text/html')
  const nodes = Array.from(doc.body.querySelectorAll('h1, h2, h3'))
  const skipFirst = viewMode.value && display.value.hideFirstBlock
  const items: NoteHeading[] = []
  nodes.forEach((node, idx) => {
    if (skipFirst && idx === 0) return
    const label = node.textContent?.trim()
    if (!label) return
    items.push({ index: idx, level: Number(node.tagName[1]) || 1, text: label })
  })
  return items
})
function jumpToHeading(item: NoteHeading) {
  const root = scrollRef.value
  if (!root) return
  const selector = viewMode.value ? '.fs-view h1, .fs-view h2, .fs-view h3' : '.ProseMirror h1, .ProseMirror h2, .ProseMirror h3'
  const target = root.querySelectorAll(selector)[item.index]
  if (!(target instanceof HTMLElement)) return
  if (viewMode.value) {
    target.tabIndex = -1
    target.focus({ preventScroll: true })
  } else {
    editorRef.value?.focusHeading(target)
  }
  target.scrollIntoView({ block: 'start' })
}
function onReadClick(event: MouseEvent) {
  const target = event.target
  const reminder = target instanceof Element ? target.closest<HTMLElement>('[data-remind-task]') : null
  if (reminder) {
    emit('remind', Number(reminder.dataset.remindTask))
    return
  }
  const attachment = target instanceof Element ? target.closest('[data-note-file][src]') : null
  const src = attachment?.getAttribute('src')
  if (src) {
    openFile(src)
    return
  }
  openLinkFromClick(event)
}

function openFile(src: string) {
  void openNoteAttachment(src).catch(error => toast.showToast(String(error), 'error'))
}

function onReadKey(event: KeyboardEvent) {
  if (event.key !== 'Enter' && event.key !== ' ') return
  const target = event.target
  if (!(target instanceof HTMLElement) || !target.matches('[data-note-file][role="button"]')) return
  event.preventDefault()
  target.click()
}

function onTaskChange(event: Event) {
  const target = event.target
  if (!(target instanceof HTMLInputElement) || target.type !== 'checkbox' || !props.note) return
  const boxes = Array.from((event.currentTarget as HTMLElement).querySelectorAll('input[type="checkbox"]'))
  const updated = toggleNoteTask(props.note.content_html, boxes.indexOf(target))
  if (updated !== null) emit('update', updated)
}
// 只有图的小记也算有内容：正文引用了附件就不空
const empty = computed(() => !text.value.trim() && !collectAttachmentNames(contentHtml.value).length)
const visibleAtts = computed(() => unreferencedAttachments(contentHtml.value, props.attachments))
const saveText = { '': '', saving: '保存中…', saved: '已保存' } as const

const onUpdate = (value: string) => {
  html.value = value
  emit('update', editingHtml.value)
}

watch(title, () => emit('update', editingHtml.value), { flush: 'sync' })

// 首次拖图可能比编辑器加载更快，操作只排在当前书写面，卸载后丢弃。
type EditorAction = (editor: InstanceType<typeof NoteEditor>) => void
const pendingActions: EditorAction[] = []
function withEditor(action: EditorAction) {
  if (editorRef.value) action(editorRef.value)
  else if (!viewMode.value) pendingActions.push(action)
}
watch(editorRef, editor => {
  if (editor) for (const action of pendingActions.splice(0)) action(editor)
}, { flush: 'post' })
const insertTag = () => withEditor(editor => editor.insertText(' #'))
const insertImage = (src: string) => withEditor(editor => editor.insertImage(src))
const insertFile = (src: string, name: string) => withEditor(editor => editor.insertFile(src, name))
/** 全屏面既写已存的小记也写草稿，note 为空就是草稿 */
const saveImageToSurface = async (source: File | string) =>
  (await props.saveImage?.(source, props.note?.id ?? null)) ?? null

/** 编辑器把 canUndo/canRedo 挂在暴露的 ref 上，这里包一层只读给底栏那两颗钮 */
const canUndo = computed(() => !!editorRef.value?.canUndo)
const canRedo = computed(() => !!editorRef.value?.canRedo)

const focusFullscreen = () => surfaceRef.value?.querySelector<HTMLButtonElement>('.note-make-full')?.focus({ preventScroll: true })

async function focusTask(taskId: string | number) {
  await nextTick()
  const root = surfaceRef.value
  if (!root) return
  const items = noteTaskItems(root)
  if (typeof taskId === 'number') {
    const task = items[taskId]
    if (!task) return
    task.tabIndex = -1
    task.focus({ preventScroll: true })
    task.scrollIntoView({ block: 'center' })
    return
  }
  const task = items.find(item => item.dataset.taskId === taskId)
  task?.scrollIntoView({ block: 'nearest' })
  task?.querySelector<HTMLButtonElement>('.note-task-reminder')?.focus({ preventScroll: true })
}

function captureSelection(): NoteEditorSelection | undefined {
  const input = titleInput.value
  const titleInHeading = props.redesign ? !!title.value.trim() : undefined
  if (input && input === document.activeElement && input.selectionStart !== null && input.selectionEnd !== null) {
    return { titleInHeading, title: { start: input.selectionStart, end: input.selectionEnd, direction: input.selectionDirection ?? 'none' } }
  }
  const body = editorRef.value?.captureSelection()
  return body ? { body, titleInHeading } : undefined
}

const quickStyles = [
  { id: 'taskList', icon: 'checkall', label: '切换待办列表' },
  { id: 'codeBlock', icon: 'code', label: '切换代码块' },
] as const

let styleSelection: NoteEditorSelection['body']
function rememberStyleSelection() {
  styleSelection = editorRef.value?.captureSelection()
}
function changeStyle(value: string | number) {
  editorRef.value?.setBlockStyle(String(value), styleSelection)
  styleSelection = undefined
}

defineExpose({ insertImage, insertFile, focusFullscreen, focusTask, captureSelection })

const onPrimary = () => {
  if (props.note) {
    if (props.redesign && !props.inline) emit('done')
    else emit('close')
  } else if (!empty.value && !props.publishing) emit('publish')
}

function editOnDoubleClick(event: MouseEvent) {
  if ((props.inline || props.redesign) && !(event.target as HTMLElement).closest('a, button, input, label, [data-note-file]')) emit('edit')
}

function onTitleEnter(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return
  event.preventDefault()
  if (event.ctrlKey || event.metaKey) onPrimary()
  else withEditor(editor => editor.focusEnd())
}

// 和目录、确认框共用关闭栈：Escape 只关闭最上层。
useEscapeClose(() => emit('close'), undefined, { afterTarget: true })

const surfaceRef = ref<HTMLElement | null>(null)
onMounted(() => {
  if (!viewMode.value) {
    const title = props.initialSelection?.title
    const input = titleInput.value
    if (input && (title || (props.redesign && !props.note && props.inline && !props.initialSelection))) {
      input.focus({ preventScroll: true })
      if (title) input.setSelectionRange(title.start, title.end, title.direction)
      return
    }
  }
  if (viewMode.value && !surfaceRef.value?.contains(document.activeElement)) {
    surfaceRef.value?.focus({ preventScroll: true })
  }
})

function trapFocus(event: KeyboardEvent) {
  if (props.inline || event.defaultPrevented) return
  const controls = Array.from(surfaceRef.value?.querySelectorAll<HTMLElement>(
    'button, a[href], input, textarea, select, [tabindex], [contenteditable="true"]',
  ) ?? []).filter(el => el.tabIndex >= 0 && !el.matches(':disabled') && el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden')
  const at = controls.indexOf(document.activeElement as HTMLElement)
  event.preventDefault()
  if (!controls.length) surfaceRef.value?.focus()
  else {
    const next = at < 0 ? (event.shiftKey ? controls.length - 1 : 0) : (at + (event.shiftKey ? -1 : 1) + controls.length) % controls.length
    controls[next].focus()
  }
}
</script>

<template>
  <section ref="surfaceRef" class="fs" :style="props.redesign ? noteDocumentStyle : undefined" :class="{ 'fs-inline': props.inline, 'fs-mobile': compactWeb, 'note-surface': props.redesign, 'note-immersive': props.redesign && !props.inline, 'note-external-actions': props.redesign && props.inline && props.externalActions, 'note-preview-inline': props.redesign && props.inline && viewMode }" :role="props.inline ? 'region' : 'dialog'" :aria-modal="props.inline ? undefined : 'true'" tabindex="-1" :aria-label="surfaceLabel" @keydown.tab="trapFocus">
    <header v-if="props.redesign" class="fs-head note-surface-head">
      <button class="fs-exit note-mobile-back" type="button" @click="emit('back')">‹ 返回</button>
      <strong class="note-mobile-title">{{ props.note ? viewMode ? '笔记详情' : '编辑笔记' : '新建笔记' }}</strong>
      <div class="inline-note-title inline-note-meta">
        <time :title="props.note ? `创建于 ${formatAbsTime(props.note.created_at)} · 更新于 ${formatAbsTime(props.note.updated_at)}` : undefined">{{ props.note ? formatAbsTime(edited ? props.note.updated_at : props.note.created_at) : '刚刚' }}</time>
        <span v-if="viewMode && text.trim()" class="inline-note-words">{{ wordCount(text) }} 字</span>
        <button v-for="tag in noteTags" :key="tag" class="inline-note-tag" type="button"
          :aria-label="`按 #${tag} 筛选`" @click="emit('tagClick', tag)">#{{ tag }}</button>
        <span v-if="!viewMode" class="note-mode-mark">{{ props.note ? '编辑中' : '新建草稿' }}</span>
      </div>
      <NoteDocumentTools v-if="!compactWeb" :headings="tocItems" @jump="jumpToHeading" />
      <button class="bar-btn primary" type="button" :disabled="!props.note && (empty || props.publishing)" @click="viewMode ? emit('edit') : onPrimary()">
        {{ viewMode ? '编辑' : props.note ? '完成' : '保存笔记' }}
      </button>
      <div class="note-desktop-actions" :class="{ 'is-draft': !props.note }">
        <button v-if="viewMode" class="bar-btn note-copy" type="button" title="复制正文" aria-label="复制正文"
          :class="{ 'copy-confirmed': props.copied }" @click="emit('copy')">{{ props.copied ? '✓ 已复制' : '复制' }}</button>
        <button v-if="viewMode && props.note" class="bar-btn note-copy-md" type="button" title="复制为 Markdown" aria-label="复制为 Markdown" @click="emit('copyMarkdown')">MD</button>
        <button v-if="props.note?.encrypted" class="bar-btn note-relock" type="button" title="重新锁定笔记" aria-label="重新锁定笔记" @click="emit('relock')">
          <AppIcon name="lock" :size="13" />
        </button>
        <button v-if="!props.note" class="bar-btn" type="button" @click="emit('discard')">取消</button>
        <button class="bar-btn note-make-full" type="button" :title="props.inline ? '全屏' : '退出全屏 (Esc)'" @mousedown.prevent @click="emit('fullscreen')">{{ props.inline ? '全屏' : '退出全屏' }}</button>
        <button v-if="viewMode && props.inline" class="bar-btn" type="button" aria-label="关闭预览" @click="emit('back')">✕</button>
        <NoteMoreMenu v-if="!viewMode && props.note" variant="bar" :note="props.note" list-row
          @copy-markdown="emit('copyMarkdown')"
          @toggle-pin="emit('togglePin')" @toggle-star="emit('toggleStar')" @toggle-archive="emit('toggleArchive')"
          @export="emit('export', $event)" @encrypt="emit('encrypt')" @relock="emit('relock')"
          @remove-lock="emit('removeLock')" @delete="emit('delete')" />
      </div>
    </header>
    <header v-else class="fs-head" :class="{ 'fs-reading-head': viewMode }">
      <button class="fs-exit" type="button" :title="props.inline ? '返回小记列表 (Esc)' : '退出全屏 (Esc)'" :aria-label="props.inline ? '返回' : compactWeb ? '返回' : '退出全屏'" @click="emit('close')">
        <template v-if="props.inline && !compactWeb"><AppIcon name="x" :size="12" /></template>
        <template v-else>
          <span v-if="compactWeb" aria-hidden="true">‹</span>
          <AppIcon v-else name="min" :size="13" />
          <span>{{ compactWeb ? '返回' : '退出全屏' }}</span>
        </template>
      </button>
      <strong v-if="compactWeb" class="inline-note-title">
        {{ viewMode ? display.title || props.note?.title || '小记' : props.note ? '编辑小记' : '写一条小记' }}
      </strong>
      <div v-if="props.inline && !compactWeb" class="inline-note-title inline-note-meta">
        <span v-if="props.note" :title="`创建于 ${formatAbsTime(props.note.created_at)}`">{{ formatAbsTime(props.note.created_at) }}</span>
        <button v-for="tag in noteTags.slice(0, 2)" :key="tag" class="inline-note-tag" type="button" :aria-label="`按 #${tag} 筛选`" @click="emit('tagClick', tag)">#{{ tag }}</button>
      </div>
      <span v-if="!viewMode && !compactWeb && !props.inline" class="save-hint" :class="props.saveState">
        {{ saveText[props.saveState] || (props.note ? '自动保存' : '未保存') }}<template v-if="props.note"> · {{ wordCount(text) }} 字</template>
      </span>

      <!-- 小记级动作只有首栏这一个住址：读写两态同一组按钮，主按钮只换字 -->
      <button v-if="props.inline && !compactWeb" class="bar-btn bar-icon note-make-full" type="button" title="全屏" aria-label="全屏" @click="emit('fullscreen')">
        <span>全屏</span>
      </button>
      <template v-if="props.note">
        <button
          v-if="!compactWeb"
          class="bar-btn bar-icon"
          type="button"
          :class="{ on: props.note.pinned }"
          :title="props.note.pinned ? '取消置顶' : '置顶'"
          :aria-label="props.note.pinned ? '取消置顶' : '置顶'"
          @click="emit('togglePin')"
        >
          <AppIcon :name="props.note.pinned ? 'unpin' : 'pin'" :size="13" />
        </button>
        <button v-if="!compactWeb" class="bar-btn bar-icon" type="button" title="复制正文" aria-label="复制正文" :class="{ 'copy-confirmed': props.copied }" @click="emit('copy')">
          <template v-if="props.copied">✓ 已复制</template>
          <span v-else-if="props.inline">复制</span>
          <AppIcon v-else name="copy" :size="13" />
        </button>
        <NoteMoreMenu
          v-if="!compactWeb"
          variant="bar"
          :note="props.note"
          @toggle-star="emit('toggleStar')"
          @toggle-archive="emit('toggleArchive')"
          @export="emit('export', $event)"
          @encrypt="emit('encrypt')"
          @relock="emit('relock')"
          @remove-lock="emit('removeLock')"
          @delete="emit('delete')"
        />
        <button v-if="viewMode" class="bar-btn primary" type="button" :title="props.inline ? '编辑小记' : '进入全屏编辑'" aria-label="编辑" @click="emit('edit')">
          <AppIcon name="edit" :size="13" /><span>编辑</span>
        </button>
        <button v-else class="bar-btn primary" type="button" title="完成编辑（自动保存）" aria-label="完成" @click="onPrimary">
          <AppIcon name="check" :size="13" /><span>完成</span>
        </button>
      </template>
      <!-- 新小记还没有可操作的小记对象：首栏只放提交，底栏只放写作工具 -->
      <template v-else-if="!viewMode">
        <button v-if="!empty && !compactWeb" class="bar-btn" type="button" title="放弃这条小记" aria-label="放弃" @click="emit('discard')">
          <AppIcon name="x" :size="13" /><span>放弃</span>
        </button>
        <button class="bar-btn primary" type="button" title="保存这条小记" aria-label="保存" :disabled="empty" @click="onPrimary">
          <AppIcon name="check" :size="13" /><span>保存</span>
        </button>
      </template>
    </header>

    <div v-if="!viewMode && props.redesign" class="note-editor-bar">
      <div class="fs-foot-inner">
        <NoteToolbar
          writing-bar :note="props.note" :show-fullscreen="false" :show-state-actions="false" :show-primary="false"
          show-history :can-undo="canUndo" :can-redo="canRedo"
          @add-image="emit('addImage')" @insert-tag="insertTag" @undo="editorRef?.undo()" @redo="editorRef?.redo()"
        >
          <template #commands>
            <OptionSelect class="note-style-select" aria-label="段落样式" :disabled="!editorRef"
              :model-value="editorRef?.blockStyle ?? 'paragraph'" :options="editorRef?.blockStyleOptions ?? []"
              :menu-width="156" @mousedown.prevent @open="rememberStyleSelection" @update:model-value="changeStyle" />
            <button v-for="style in quickStyles" :key="style.id" class="eb note-quick-style" type="button"
              :aria-label="style.label" :title="style.label" :aria-pressed="editorRef?.blockStyle === style.id" :disabled="!editorRef"
              @mousedown.prevent @click="editorRef?.toggleQuickStyle(style.id)">
              <AppIcon :name="style.icon" :size="15" />
            </button>
            <button class="eb" type="button" aria-label="插入或编辑链接" title="插入或编辑链接"
              :disabled="!editorRef || editorRef.blockStyle === 'codeBlock'" @mousedown.prevent @click="editorRef?.startLinkEdit()">
              <AppIcon name="link" :size="14" />
            </button>
            <button ref="commandButton" class="eb fs-command" type="button" :disabled="!editorRef" aria-label="插入块" title="插入块"
              @mousedown.prevent @click="editorRef?.openCommands(commandButton)">
              <AppIcon name="plus" :size="13" /><span>插入块</span>
            </button>
          </template>
          <template #hint><span></span></template>
        </NoteToolbar>
      </div>
    </div>
    <div ref="scrollRef" class="fs-scroll">
      <div class="fs-inner" :class="viewMode ? 'fs-doc' : 'fs-col'">
        <h2 v-if="viewMode && display.title && props.inline && (props.redesign || !compactWeb)" class="inline-doc-title">{{ display.title }}</h2>
        <h1 v-else-if="viewMode && display.title && !props.inline" class="fs-title">{{ display.title }}</h1>
        <!-- 元信息只在阅读态占一行；书写面第一行直接是正文，元信息并进底栏 -->
        <div v-if="viewMode && (compactWeb || (!props.inline && !props.redesign))" class="fs-meta">
          <div class="fs-meta-info">
            <span>{{ props.note ? `创建于 ${formatAbsTime(props.note.created_at)}` : '新小记' }}</span>
            <template v-if="edited && props.note">
              <span class="dotsep"></span>
              <span :title="`更新于 ${formatAbsTime(props.note.updated_at)}`">已编辑</span>
            </template>
            <span class="dotsep"></span>
            <span>{{ wordCount(text) }} 字</span>
          </div>
          <NoteDocumentTools v-if="compactWeb && props.redesign" :headings="tocItems" @jump="jumpToHeading" />
          <div v-if="compactWeb && props.note" class="fs-mobile-more">
            <NoteMoreMenu
              variant="bar"
              :note="props.note"
              :surface-actions="props.inline ? 'preview' : 'fullscreen'"
              :copied="props.copied"
              @view="emit('fullscreen')"
              @copy="emit('copy')"
              @toggle-pin="emit('togglePin')"
              @toggle-star="emit('toggleStar')"
              @toggle-archive="emit('toggleArchive')"
              @export="emit('export', $event)"
              @encrypt="emit('encrypt')"
              @relock="emit('relock')"
              @remove-lock="emit('removeLock')"
              @delete="emit('delete')"
            />
          </div>
        </div>

        <div v-if="viewMode" class="fs-view note-doc" :class="{ promoted: display.hideFirstBlock }" v-html="displayHtml" @click="onReadClick" @keydown="onReadKey" @change="onTaskChange" @dblclick="editOnDoubleClick" />
        <template v-else>
          <input v-if="props.redesign" ref="titleInput" class="note-title-input" type="text" v-model="title"
            placeholder="输入笔记标题..." aria-label="笔记标题"
            @keydown.enter="onTitleEnter" />
          <NoteEditor
            ref="editorRef"
            variant="full"
            :tab-indents="!props.inline"
            :initial-selection="props.initialSelection?.body"
            :focus-on-create="!props.initialSelection?.title && (!!props.initialSelection?.body || !(props.redesign && !props.note && props.inline))"
            :block-controls="props.redesign"
            :reminders="props.reminders"
            @remind="emit('remind', $event)"
            :default-image-width="props.inline ? '30%' : undefined"
            :initial-content="html"
            :save-image="saveImageToSurface"
            :placeholder="props.redesign ? '开始写作，输入 / 唤起命令菜单，支持 Markdown、待办与粘贴图片...' : props.note ? '' : '此刻的想法…'"
            @update="onUpdate"
            @submit="onPrimary"
            @escape="emit('close')"
          />
        </template>

        <template v-if="props.redesign">
          <div v-for="attachment in visibleAtts" :key="attachment.id" class="note-file-block note-doc">
            <img v-if="attachment.mime_type.startsWith('image/')" :src="attachmentSrc(attachment.file_path)" :alt="attachment.file_name" />
            <button v-else-if="!isWebRuntime()" type="button" class="note-legacy-file" @click="openFile(attachmentSrc(attachment.file_path))">
              <AppIcon name="clip" :size="13" />{{ attachment.file_name }}
            </button>
            <span v-else>{{ attachment.file_name }}</span>
            <button v-if="!viewMode" type="button" class="note-legacy-remove" aria-label="删除附件" @click="emit('removeAttachment', attachment.id)">
              <AppIcon name="x" :size="12" />
            </button>
          </div>
        </template>
        <NoteAttachments v-else-if="visibleAtts.length" class="note-doc-attachments" :attachments="visibleAtts" @remove="emit('removeAttachment', $event)" />
        <div v-if="viewMode && (props.redesign ? compactWeb && noteTags.length : props.inline && !compactWeb ? noteTags.length > 2 : noteTags.length)" class="fs-tags">
          <button v-for="tag in props.inline && !compactWeb ? noteTags.slice(2) : noteTags" :key="tag" class="tag-pill" type="button" :title="`按 #${tag} 筛选`" @click="emit('tagClick', tag)">#{{ tag }}</button>
        </div>
      </div>
    </div>

    <div class="fs-scroll-actions" :class="{ reading: viewMode }">
      <NoteScrollTop :target="scrollRef" />
    </div>
    <footer v-if="!viewMode && props.redesign" class="fs-foot note-editor-status">
      <div class="fs-foot-inner">
        <NoteDocumentTools v-if="compactWeb" :headings="tocItems" @jump="jumpToHeading" />
        <button v-if="compactWeb && !props.note && !empty" class="eb" type="button" @click="emit('discard')">放弃</button>
        <span class="fs-save-status" :class="props.saveState">
          {{ props.saveState === 'saved' ? '已自动保存' : saveText[props.saveState] || (props.note ? '自动保存' : '草稿') }} · {{ wordCount(text) }} 字
        </span>
      </div>
    </footer>
    <footer v-else-if="!viewMode" class="fs-foot">
      <div class="fs-foot-inner">
        <NoteToolbar
          :dense="props.inline"
          :note="props.note"
          :save-state="props.saveState"
          :show-fullscreen="false"
          :show-state-actions="false"
          :show-primary="false"
          :cancel-label="compactWeb && !props.note && !empty ? '放弃' : ''"
          @cancel="emit('discard')"
          show-history
          :can-undo="canUndo"
          :can-redo="canRedo"
          @add-image="emit('addImage')"
          @insert-tag="insertTag"
          @undo="editorRef?.undo()"
          @redo="editorRef?.redo()"
        >
          <template #commands>
            <button ref="commandButton" class="eb fs-command" type="button" :disabled="!editorRef" aria-label="打开编辑命令" @mousedown.prevent @click="editorRef?.openCommands()">/ 命令</button>
          </template>
          <template #hint>
            <span v-if="props.inline || compactWeb" class="fs-save-status" :class="props.saveState">
              {{ saveText[props.saveState] || (props.note ? '自动保存' : '未保存') }} · {{ wordCount(text) }} 字
            </span>
            <span v-else
              class="fs-hint"
              :title="`完整快捷语法：# / ## / ### 空格 标题\n- 或 + 空格 无序列表 · 1. 空格 有序列表\n&gt; 空格 引用 · \`\`\` 空格 代码块\n[] 或 [x] 空格 任务 · --- 分割线\n**粗** *斜* ~~删~~ \`码\``"
            ><span class="kbd">/</span> 命令 · <span class="kbd">Ctrl</span>+<span class="kbd">Enter</span></span>
          </template>
        </NoteToolbar>
      </div>
    </footer>
  </section>
</template>

<style scoped>
.fs-view :deep(li[data-type="taskItem"]:focus) {
  outline: 2px solid var(--accent);
  outline-offset: 3px;
  border-radius: var(--radius-sm);
  background: var(--accent-soft);
}
.fs.fs-inline { position: relative; flex: 1; min-width: 0; min-height: 0; }
.fs-inline:not(.note-surface) .fs-head { min-height: 44px; padding: 14px 28px 0; gap: 5px; }
.fs-inline:not(.fs-mobile, .note-surface) .fs-exit { order: 6; margin: 0; min-width: 25px; justify-content: center; }
.fs-inline:not(.fs-mobile, .note-surface) .fs-head :is(.bar-btn, .fs-exit) { height: 24px; min-height: 24px; }
.fs-inline:not(.fs-mobile, .note-surface) .fs-head .bar-btn.primary { order: 1; }
.fs-inline:not(.fs-mobile, .note-surface) :is(.note-make-full, .fs-head [aria-label="复制正文"]) {
  width: auto; padding-inline: 8px; border: 1px solid var(--border); background: var(--surface);
}
.fs-inline:not(.fs-mobile, .note-surface) .fs-head [aria-label="复制正文"] { order: 2; }
.fs-inline:not(.fs-mobile, .note-surface) .note-make-full { order: 3; }
.fs-inline:not(.fs-mobile, .note-surface) .fs-head :is([aria-label="置顶"], [aria-label="取消置顶"], [aria-label="更多操作"]) { order: 4; }
.inline-note-meta { display: flex; gap: 8px; align-items: center; font-family: var(--font-ui); font-size: 12px; font-variant-numeric: tabular-nums; color: var(--text-3); }
.inline-note-words { padding: 1px 6px; border-radius: 99px; background: var(--fill); color: var(--text-muted); font-size: 11px; white-space: nowrap; }
.inline-note-tag { padding: 2px 6px; border: 0; border-radius: 5px; background: var(--accent-soft); color: var(--text-brand); font: inherit; font-size: 11.5px; cursor: pointer; white-space: nowrap; transition: background-color 140ms ease; }
.inline-note-tag:hover { background: color-mix(in srgb, var(--accent) 18%, transparent); }
.fs-inline:not(.fs-mobile, .note-surface) .fs-scroll { padding-inline: 21px; }
.fs-inline:not(.fs-mobile, .note-surface) .fs-inner { padding-block-start: 16px; }
.fs-inline:not(.note-surface) .fs-doc .fs-view { font-size: 14.5px; line-height: 1.78; }
.fs-inline:not(.note-surface) .inline-doc-title { margin-bottom: 14px; font-size: 20px; }
.fs-inline .fs-head button { white-space: nowrap; }
.fs-inline:not(.note-surface) .fs-head .bar-btn.primary {
  background: var(--btn-primary-bg);
  color: var(--btn-primary-text);
}
.inline-doc-title {
  margin: 0 0 8px;
  color: var(--text);
  font-size: 20px;
  font-weight: 650;
  letter-spacing: -0.01em;
  overflow-wrap: anywhere;
}
.inline-note-title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.fs-inline .fs-col, .fs-inline .fs-doc { width: 100%; max-width: 100%; padding-inline: 0; }
.fs-inline .fs-foot { min-height: 36px; height: 36px; padding: 0 16px; border: 0; }
.fs-head .copy-confirmed { width: auto; padding-inline: 5px; white-space: nowrap; }
.note-doc-attachments { margin-block: 8px; }
.fs-inline:not(.note-surface) .fs-foot-inner { max-width: none; }
.fs-inline .fs-scroll-actions { bottom: 44px; }
.fs-command { white-space: nowrap; }
.fs-mobile .fs-head {
  display: grid;
  grid-template-columns: minmax(60px, 1fr) minmax(0, 2fr) minmax(60px, 1fr);
  gap: 4px;
  padding-inline: 14px;
}
.fs-mobile .inline-note-title { text-align: center; }
.fs-mobile .fs-head .fs-exit,
.fs-mobile .fs-head .bar-btn.primary { background: transparent; border-color: transparent; color: var(--text-brand); padding-inline: 0; }
.fs-mobile .fs-head .bar-btn.primary { justify-self: end; }
.fs-mobile .fs-head .bar-btn.primary svg { display: none; }
.fs-save-status { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-family: var(--font-mono); font-size: var(--text-xs); color: var(--text-muted); }
@media (max-width: 760px) {
  .fs-inline .fs-head { padding-inline: 10px; gap: 4px; }
  .fs-inline .fs-head .save-hint { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
}

.fs {
  position: absolute;
  inset: 0;
  z-index: 150;
  display: flex;
  flex-direction: column;
  /* 阅读与书写共用一条列宽：窗口只改左右留白，不改行长 */
  --note-measure: 720px;
  /* 阅读与书写都落在纯净稿纸上 */
  background: var(--stage-bg, var(--bg-surface));
}
.fs-col {
  width: 100%;
  /* 与阅读列同一个公式：书写看到多少字一行，提交后就是多少字一行 */
  max-width: var(--note-measure);
  margin: 0 auto;
  padding-inline: 0;
}
.fs-head {
  min-height: 44px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: 6px var(--workspace-gutter, var(--space-5));
}
.fs-head :deep(button) { line-height: 1; }
.fs-head :deep(button > svg) { display: block; flex-shrink: 0; }
.fs-head button > span { display: block; line-height: 1; }
/* 退出与阅读动作使用 macOS 风格的精致圆角按钮，默认透明通透 */
.fs-exit {
  height: 26px;
  padding: 0 8px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  border: 1px solid transparent;
  background: transparent;
  border-radius: 6px;
  color: var(--text-secondary);
  font-size: var(--text-xs);
  cursor: pointer;
  box-shadow: none;
  transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast);
  font-family: inherit;
  flex-shrink: 0;
}
.fs-exit:hover { color: var(--text); background: rgba(0, 0, 0, 0.05); border-color: rgba(0, 0, 0, 0.04); }
:global(:root[data-base="dark"]) .fs-exit:hover { background: rgba(255, 255, 255, 0.08); border-color: rgba(255, 255, 255, 0.06); }
/* 状态字跟着退出钮走左组，原先孤悬右端像另一条栏 */
.fs-head .save-hint { margin-right: auto; padding-left: var(--space-1); }
/* 阅读态没有可保存的东西，不再报「只读浏览」：省下的 auto 外边距交给退出钮，
   动作组照旧贴右缘 */
.fs-reading-head .fs-exit { margin-right: auto; }

.fs-title {
  margin-bottom: 10px;
  font-size: 24px;
  line-height: 1.4;
  font-weight: 650;
  letter-spacing: -0.015em;
  color: var(--text);
  overflow-wrap: anywhere;
}
.fs-meta {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 12px;
  line-height: 18px;
  font-variant-numeric: tabular-nums;
  color: var(--text-3);
  padding-bottom: 14px;
  margin-bottom: 20px;
  border-bottom: 1px solid var(--border-subtle, var(--border));
}
.fs-meta-info { display: flex; align-items: center; gap: 0 8px; flex-wrap: wrap; }
.fs-meta .dotsep { width: 2px; height: 2px; border-radius: 50%; background: currentColor; opacity: 0.38; }

/* 水平留白两态一致：阅读与书写之间只换内容，不换列位，否则切一次眼就得重找行首。
   both-edges 让滚动条槽两侧对称，居中列和底栏共用同一条中线。 */
.fs-scroll { flex: 1; overflow-y: auto; scrollbar-gutter: stable both-edges; min-height: 0; padding-inline: var(--workspace-gutter, var(--space-5)); }
.fs-scroll-actions { position: relative; flex-shrink: 0; }
.fs-inner { padding-block: 36px; }

/* 阅读列直接落在工作区画布上，用行长和留白组织内容；上下留白沿用 .fs-inner */
.fs-doc {
  width: 100%;
  max-width: var(--note-measure);
  margin: 0 auto;
}

.fs-tags { display: flex; flex-wrap: wrap; gap: var(--space-1); margin-top: var(--space-4); }
.tag-pill {
  height: 20px;
  padding: 0 8px;
  border: none;
  border-radius: var(--radius-pill);
  background: var(--fill);
  color: var(--text-secondary);
  font-size: var(--text-xs);
  font-family: inherit;
  cursor: pointer;
  white-space: nowrap;
  transition: background-color var(--transition-fast), color var(--transition-fast);
}
.tag-pill:hover { background: var(--accent-soft); color: var(--accent); }

/* 阅读态首段已提升为标题时，正文从下一段开始。 */
.fs-view.promoted :deep(> :first-child) { display: none; }
.fs-view.promoted :deep(> :first-child + *) { margin-top: 0; }
.fs-mobile-more { margin-inline-start: auto; }

/* 底栏不铺色、不画顶线：书写面上只允许纸这一种底色，按钮自身的面与描边负责读出边界 */
.fs-foot {
  flex-shrink: 0;
  display: flex;
  overflow: hidden;
  scrollbar-gutter: stable both-edges;
  padding: 10px var(--workspace-gutter, var(--space-5)) 16px;
  border-top: 1px solid var(--border);
  background: var(--stage-bg, var(--bg-surface));
}
/* 工具列与正文同宽同中线：按钮左缘就是正文左缘 */
.fs-foot-inner {
  width: 100%;
  max-width: var(--note-measure);
  margin: 0 auto;
  display: flex;
  align-items: center;
}
.fs-foot :deep(.note-toolbar) { gap: 6px; }
.fs-foot :deep(.ib) {
  width: 28px;
  height: 28px;
  border-radius: 6px;
  color: var(--text-secondary);
  transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast);
}
.fs-foot :deep(.ib):hover {
  background: var(--hover);
  color: var(--text);
}
.fs-foot :deep(.eb) {
  height: 28px;
  padding: 0 10px;
  border-radius: 6px;
}

/* 首栏操作按钮：macOS 原生工具栏规范，默认透明 */
.fs-head .bar-btn {
  height: 26px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  font-size: var(--text-xs);
  border: 1px solid transparent;
  background: transparent;
  border-radius: 6px;
  color: var(--text-secondary);
  cursor: pointer;
  box-shadow: none;
  transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast);
}
.fs-head .bar-btn:hover:not(:disabled) {
  background: rgba(0, 0, 0, 0.05);
  color: var(--text);
  border-color: rgba(0, 0, 0, 0.04);
}
:global(:root[data-base="dark"]) .fs-head .bar-btn:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.08);
  border-color: rgba(255, 255, 255, 0.06);
}
.fs-head .bar-btn.bar-icon,
.fs-head :deep(.bar-btn.more) {
  width: 26px;
  height: 26px;
  min-width: 26px;
  padding: 0;
  margin-inline: 2px;
  border-radius: 6px;
}
.fs-head .bar-btn.primary {
  height: 26px;
  margin-left: 4px;
  background: var(--btn-primary-bg, var(--accent));
  border-color: transparent;
  color: var(--btn-primary-text, var(--accent-on));
  font-weight: 500;
  padding: 0 10px;
}
.fs-head .bar-btn.on {
  background: var(--accent-soft);
  color: var(--accent);
  border-color: var(--accent);
  font-weight: 500;
}
.fs-head .bar-btn.on:hover:not(:disabled) {
  background: color-mix(in srgb, var(--accent) 20%, transparent);
  color: var(--accent);
}
.fs-head .bar-btn.primary:hover:not(:disabled) {
  background: var(--bg-workspace-primary-hover, var(--accent-hover));
  color: var(--btn-primary-text, var(--accent-on));
}
.fs-head .bar-btn.primary:disabled {
  opacity: 0.45;
  cursor: not-allowed;
  box-shadow: none;
}
@media (max-width: 640px) {
  .fs-head { gap: var(--space-1); }
  .fs-head .save-hint { display: none; }
  .fs-head .fs-exit { margin-right: auto; }
}

.fs-hint {
  font-size: var(--text-2xs);
  color: var(--text-muted);
  white-space: nowrap;
  padding: 0 var(--space-1);
}

.note-surface {
  --notes-gutter: 28px;
  --note-measure: 780px;
  --note-text-size: 15px;
  --note-leading: 1.85;
  --note-code-wrap: pre-wrap;
  --note-mono: var(--font-mono);
}
.note-surface.note-immersive { --notes-gutter: 56px; }
.note-surface .note-surface-head {
  min-height: 42px;
  padding: 14px var(--notes-gutter) 0;
  gap: 5px;
  flex-wrap: wrap;
}
.note-immersive .note-surface-head { padding-top: 20px; }
.note-surface .inline-note-meta { flex: 1 1 120px; overflow: auto; scrollbar-width: none; }
.note-surface .inline-note-meta > * { flex: none; }
.note-mode-mark { color: var(--warn); font-family: var(--font-ui, inherit); }
.note-surface .note-mobile-back, .note-surface .note-mobile-title { display: none; }
.note-desktop-actions { display: flex; align-items: center; gap: 5px; }
.note-surface .note-surface-head:has(.is-draft) > .primary { order: 1; }
.note-surface .note-surface-head :is(.bar-btn, .note-make-full) { order: 0; height: 26px; min-height: 26px; margin: 0; white-space: nowrap; border-radius: var(--radius-sm); }
.note-surface .fs-save-status { font-family: var(--note-mono); }
.note-surface .note-desktop-actions .bar-btn {
  padding: 0 8px; border: 1px solid var(--border); background: var(--surface); color: var(--text-2);
}
@media (min-width: 761px) {
  .note-surface.note-external-actions .note-surface-head {
    min-height: 30px;
    padding-top: 14px;
  }
  .note-surface.note-external-actions .note-surface-head > .bar-btn.primary,
  .note-surface.note-external-actions .note-surface-head .note-desktop-actions {
    display: none;
  }
  .note-surface.note-preview-inline .note-surface-head > .bar-btn.primary {
    background: transparent;
    border: 1px solid var(--border);
    color: var(--text-1);
    font-weight: 500;
  }
  .note-surface.note-preview-inline .note-surface-head > .bar-btn.primary:hover:not(:disabled) {
    background: var(--hover-bg);
    border-color: var(--border-strong, var(--border));
    color: var(--text-1);
  }
  .note-surface.note-preview-inline .note-desktop-actions .bar-btn {
    background: transparent;
    border-color: transparent;
    color: var(--text-2);
  }
  .note-surface.note-preview-inline .note-desktop-actions .bar-btn:hover:not(:disabled) {
    background: var(--hover-bg);
    border-color: var(--border);
    color: var(--text-1);
  }
}
.note-surface .note-desktop-actions .note-copy.copy-confirmed { color: var(--ok); background: var(--accent-soft); }
.note-surface .fs-scroll { padding-inline: var(--notes-gutter); scrollbar-gutter: auto; }
.note-surface .fs-inner { max-width: var(--note-measure); padding-block: 8px 18px; }
.note-surface .fs-doc { min-height: 100%; display: flex; flex-direction: column; }
.note-surface .fs-doc .fs-view { flex: 1; }
.note-surface .fs-inner :deep(.note-doc) {
  font-size: var(--note-text-size);
  line-height: var(--note-leading);
  letter-spacing: .01em;
  overflow-wrap: anywhere;
}
.note-surface .fs-inner :deep(:is(h1, h2, h3)) { scroll-margin-top: 16px; }
.note-surface .fs-view :deep(:is(h1, h2, h3)[tabindex="-1"]:focus) { color: var(--text-brand); outline: none; }
.note-surface .fs-doc :is(.fs-title, .inline-doc-title), .note-title-input {
  font-size: calc(clamp(21px, 2vw, 25px) + var(--note-text-size) - 15px); line-height: 1.45; font-weight: 650; letter-spacing: -.02em;
}
.note-surface .fs-doc :is(.fs-title, .inline-doc-title) { margin: 0 0 16px; }
.note-title-input {
  display: block; width: 100%; padding: 0; margin: 0 0 8px;
  border: 0; border-radius: 0; background: transparent; color: var(--text-1); box-shadow: none;
}
.note-file-block { display: flex; align-items: flex-start; gap: 6px; margin-block: 8px; }
.note-file-block img { display: block; max-width: min(100%, 360px); height: auto; }
.note-legacy-file, .note-legacy-remove { display: inline-flex; align-items: center; gap: 5px; color: var(--text-2); }
.note-title-input::placeholder { color: var(--text-3); }
.note-surface .fs-col { min-height: 100%; display: flex; flex-direction: column; }
.note-surface .fs-col :deep(.note-editor) { flex: 1; display: flex; flex-direction: column; }
.note-surface .fs-col :deep(.note-editor > div:has(> .ProseMirror)) { flex: 1; display: flex; flex-direction: column; }
.note-surface .fs-col :deep(.ProseMirror) {
  flex: 1; min-height: 120px; padding: 0;
}
.note-surface .note-editor-bar {
  flex: none;
  min-height: 36px;
  padding: 3px var(--notes-gutter);
  border-block: 1px solid var(--border);
  background: var(--stage-bg, var(--bg-surface));
  container-type: inline-size;
}
.note-surface .note-editor-bar :deep(.note-toolbar) { flex-wrap: wrap; }
.note-surface .note-editor-bar :deep(.toolbar-flex) { display: none; }
.note-surface .note-editor-bar :deep(.note-style-select) { height: 26px; font-size: var(--text-xs); }
.note-surface .note-editor-status {
  box-sizing: border-box; flex: 0 0 36px; height: 36px; min-height: 36px;
  padding: 0 var(--notes-gutter); border: 0; scrollbar-gutter: auto;
}
.note-editor-status .fs-save-status { margin-inline-start: auto; }
@container (max-width: 365px) {
  .note-surface .note-editor-bar .note-quick-style { display: none; }
}
@container (max-width: 520px) {
  .note-surface .note-editor-bar :deep(.eb:has(svg) > span) { display: none; }
}
.note-surface .note-editor-bar :deep(.note-toolbar) { gap: 2px; }
.note-surface .note-editor-bar :deep(.eb) {
  height: 24px; min-height: 24px; padding: 0 7px; border: 0; border-radius: var(--radius-xs);
  background: transparent; box-shadow: none; font-size: var(--text-xs); white-space: nowrap;
}
.note-surface .note-editor-bar :deep(.eb:hover:not(:disabled)) { background: var(--hover-bg); color: var(--text-1); }
.note-surface .note-editor-bar .note-quick-style[aria-pressed="true"] { color: var(--text-brand); background: var(--accent-soft); }
.note-surface .fs-scroll-actions { bottom: 42px; }
.fs .fs-scroll-actions.reading { bottom: 0; }
@media (max-width: 760px) {
  .note-surface, .note-surface.note-immersive { --notes-gutter: 24px; }
  .note-surface .note-surface-head {
    display: grid;
    grid-template-columns: minmax(72px, 1fr) minmax(0, 2fr) minmax(72px, 1fr);
    height: 48px; min-height: 48px; padding: 0 14px; border-bottom: 1px solid var(--border);
  }
  .note-surface .note-surface-head :is(.inline-note-meta, .note-desktop-actions) { display: none; }
  .note-surface .note-mobile-back, .note-surface .note-mobile-title { display: block; white-space: nowrap; }
  .note-surface .note-mobile-back { padding: 0; color: var(--accent); text-align: left; }
  .note-surface .note-mobile-title { text-align: center; font-size: 14px; }
  .note-surface .note-surface-head .bar-btn.primary {
    justify-self: end; min-height: 32px; padding: 0; color: var(--accent); background: transparent;
  }
  .note-surface .fs-inner { padding-top: 14px; }
  .note-surface .fs-meta { margin-bottom: 8px; gap: 4px; padding-bottom: 6px; }
  .note-surface .fs-meta-info { gap: 0 4px; font-size: 11px; }
  .note-surface .fs-meta .note-doc-tools { margin-inline-start: auto; }
  .note-surface .fs-meta .fs-mobile-more { margin-inline-start: 0; }
  .note-surface .note-surface-head .note-doc-tools { display: none; }
  .note-surface .fs-inner:is(.fs-col, .fs-doc) { padding-inline: 0; }
  .note-surface .fs-scroll { padding-inline: 18px; }
  .note-surface .note-editor-bar :deep(.eb) { padding-inline: 4px; }
  .note-surface .note-editor-bar :deep(.eb:has(svg) > span) { display: none; }
}
</style>
