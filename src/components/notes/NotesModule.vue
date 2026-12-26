<script setup lang="ts">
import { isTauriRuntime, isWebRuntime } from '../../services/runtime'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { pickBrowserImage } from '../../services/browserImage'
import { computed, nextTick, onBeforeUnmount, onDeactivated, onMounted, ref, watch, watchEffect } from 'vue'
import { storeToRefs } from 'pinia'
import { useNotesStore } from '../../stores/notes'
import { useToastStore } from '../../stores/toast'
import { useClipboard } from '../../composables/useClipboard'
import { onOpenRecord } from '../../composables/useRecordNavigation'
import { usePageActive } from '../../composables/usePageActive'
import NoteBatchDock from './NoteBatchDock.vue'
import NoteCard from './NoteCard.vue'
import NoteComposer from './NoteComposer.vue'
import NoteFullscreen from './NoteFullscreen.vue'
import { useCopyFeedback } from '../../composables/useCopyFeedback'
import NoteLockDialog from './NoteLockDialog.vue'
import NoteExportController from './NoteExportController.vue'
import NoteMoreMenu from './NoteMoreMenu.vue'
import NoteTasksDialog from './NoteTasksDialog.vue'
import NoteReminderDialog, { type ReminderRow } from './NoteReminderDialog.vue'
import EmptyIllustration from '../shared/EmptyIllustration.vue'
import AppliedFilter from '../shared/AppliedFilter.vue'
import AppIcon from '../shared/AppIcon.vue'
import PopoverMenu from '../shared/PopoverMenu.vue'
import { formatAbsTime, htmlToLinkText, htmlToText } from '../../utils/format'
import { noteDisplay } from '../../utils/noteDisplay'
import { sanitizeNoteHtml } from '../../utils/sanitizeNoteHtml'
import { isPageShortcutBlocked } from '../../utils/pageShortcuts'
import { attachmentSrc, collectAttachmentNames, srcOf, type SaveImage } from '../../services/attachmentSrc'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { listen } from '@tauri-apps/api/event'
import type { IconName } from '../../utils/icons'
import type { Note } from '../../types'
import { noteMeta, type NoteView } from '../../stores/notes'
import { usePageHeadStore } from '../../stores/pageHead'
import { noteToMarkdown, type NoteExportFormat } from '../../utils/noteExport'
import { NOTE_TEMPLATES, type NoteTemplate } from '../../utils/noteTemplates'
import { useWorkspaceLayout, workspaceToolbarTarget, workspaceSurfaceTarget } from '../layout/workspaceLayout'
import { noteRemindersApi, REMINDERS_CHANGED, showRemindersRequest, type NoteReminder, type RepeatRule } from '../../services/noteReminders'
import { noteTaskItems, noteTaskLabel, readNoteTaskHtml } from '../../utils/noteTasks'
import type { NoteEditorSelection } from '../../utils/noteEditorSelection'

const workspaceLayout = useWorkspaceLayout()
const pageActive = usePageActive()

const VIEWS: { key: NoteView; label: string; icon: IconName }[] = [
  { key: 'all', label: '全部', icon: 'all' },
  { key: 'pinned', label: '置顶', icon: 'pin' },
  { key: 'starred', label: '收藏', icon: 'star' },
  { key: 'archived', label: '归档', icon: 'archive' },
]
const RAIL_FALLBACK_ROOM = 900

const notesStore = useNotesStore()

const toastStore = useToastStore()
const { copyRichToClipboard } = useClipboard()
const {
  notes, notesLoading, notesLoadError, noteSearchKeyword, noteView, noteSort, noteDirectEdit, activeTags, hasActiveFilters,
  noteRailCollapsed, noteRailPinned, noteDraftHtml: draftHtml, composerSaveState,
  isBatchMode, hasNoteSelection, selectedNoteIds, hiddenSelectedNotes, isMergingNotes, noteAttachments, noteSaveState, notePlains, noteKey,
  tagCounts, viewCounts, filteredNotes, archivedNotes, archiveSummary,
} = storeToRefs(notesStore)

const SORT_OPTIONS = [
  { key: 'updated', label: '最近修改' },
  { key: 'created', label: '创建时间' },
  { key: 'title', label: '标题排序' },
] as const
const sortLabel = computed(() => SORT_OPTIONS.find(o => o.key === noteSort.value)?.label ?? '最近修改')
const sortMenuOpen = ref(false)
const sortTrigger = ref<HTMLButtonElement | null>(null)
const templateMenuOpen = ref(false)
const templateTrigger = ref<HTMLButtonElement | null>(null)

function createFromTemplate(tpl: NoteTemplate) {
  templateMenuOpen.value = false
  exitNoteBatch()
  if (draftEmpty.value) draftHtml.value = tpl.html()
  else toastStore.showToast('已打开未发布的草稿。请先保存或放弃草稿，再使用模板。', 'info')
  void showCanvas('new', 'edit')
}
const {
  fetchNotes, findNote, publishNote, saveNoteContent, flushNoteSave, clearFilters, toggleTagFilter,
  doDeleteNote, togglePin, toggleStar, setArchived, batchSetArchived, unarchiveAllFiltered,
  lockNote, setupNoteKey, unlockNoteDomain, recoverNoteDomain, relockNote, removeNoteLock, relockNoteDomain,
  toggleSelectNote, selectAllNotes, clearSelection, toggleNotePick, exitNoteBatch,
  batchDelete, mergeSelectedNotes, batchSetPinned, batchSetStarred,  loadAttachments, uploadAttachment, deleteAttachment, stageImage,
} = notesStore

const pageEl = ref<HTMLElement | null>(null)
const streamEl = ref<HTMLElement | null>(null)
const railEl = ref<HTMLElement | null>(null)
const railToggleEl = ref<HTMLButtonElement | null>(null)
const stageFullEl = ref<HTMLButtonElement | null>(null)
const moreTagsOpen = ref(false)
const tagTrigger = ref<HTMLButtonElement | null>(null)
const moreTagsAnchor = ref<HTMLElement | null>(null)
const tagQuery = ref('')

const composerRef = ref<InstanceType<typeof NoteComposer> | null>(null)
const fsRef = ref<InstanceType<typeof NoteFullscreen> | null>(null)
const cardRefs = ref<InstanceType<typeof NoteCard>[]>([])

/** 任何时刻只有一个书写面：草稿正文、就地展开的 note id、全屏层目标与其模式 */
const editingId = ref<string | null>(null)
const fsTarget = ref<'new' | string | null>(null)
const fsMode = ref<'edit' | 'view'>('edit')
const canvasTarget = ref<string | null>(null)
const canvasMode = ref<'edit' | 'view'>('view')
const canvasRef = ref<InstanceType<typeof NoteFullscreen> | null>(null)
const canvasSelection = ref<NoteEditorSelection>()
const fullscreenSelection = ref<NoteEditorSelection>()
const unlockInput = ref<HTMLInputElement | null>(null)
const notePassphrase = ref('')
const confirmPassphrase = ref('')
const settingCanvasPassphrase = computed(() => !noteKey.value.is_set)
const canSubmitCanvasPassphrase = computed(() => !!notePassphrase.value && (
  !settingCanvasPassphrase.value || ([...notePassphrase.value].length >= 8 && notePassphrase.value === confirmPassphrase.value)
))
const unlockError = ref('')
const unlockBusy = ref(false)
let canvasReturnFocus: HTMLElement | null = null
let fullscreenReturnFocus: HTMLElement | null = null
/** 全库小记口令弹窗：mode 决定要输什么，thenLock 是口令到手后要补做的那次加密 */
const keyDialog = ref<{ mode: 'setup' | 'unlock' | 'change'; thenLock?: string } | null>(null)
const exportRequest = ref<{ ids: string[]; scopeLabel: string; format?: NoteExportFormat; hidden?: number } | null>(null)
const exportAllCount = computed(() => notes.value.filter(note => note.archived === (noteView.value === 'archived')).length)
/** hidden：点了「导出」这一刻攒在 S 里、但不在本屏的条数，结果 toast 要说清口径 */
const exportNotes = (ids: string[], scopeLabel: string, format?: NoteExportFormat, hidden = 0) => {
  if (!exportRequest.value && ids.length) exportRequest.value = { ids, scopeLabel, format, hidden }
}
const exportNote = (note: Note, format?: NoteExportFormat) => exportNotes([note.id], note.title.trim() || '未命名笔记', format)
const exportAll = () => exportNotes(notes.value.filter(note => note.archived === (noteView.value === 'archived')).map(note => note.id), noteView.value === 'archived' ? '全部归档笔记' : '全部未归档笔记')

/** 便签流：置顶与未置顶分栏，采用轻盈舒适单列连续流 */
const noteGroups = computed(() => [
  { label: '置顶', pinned: true, notes: filteredNotes.value.filter(note => note.pinned) },
  { label: '普通', pinned: false, notes: filteredNotes.value.filter(note => !note.pinned) },
])

const requestRemoveLock = async (id: string) => {
  const err = await removeNoteLock(id)
  if (err) toastStore.showToast(err, 'error')
}

const applyLock = async (id: string) => {
  const err = await lockNote(id)
  if (err) toastStore.showToast(err, 'error')
}

/** 加密一条：口令不在手就先要口令，设好当场把这条补上 */
const requestEncrypt = (id: string) => {
  if (noteKey.value.is_open) return applyLock(id)
  keyDialog.value = { mode: noteKey.value.is_set ? 'unlock' : 'setup', thenLock: id }
}

const requestOpenNote = (id: string) => {
  if (workspaceLayout) return showCanvas(id, 'view')
  keyDialog.value = { mode: noteKey.value.is_set ? 'unlock' : 'setup' }
}

const onKeyDialogDone = async () => {
  const pending = keyDialog.value?.thenLock
  keyDialog.value = null
  if (pending) await applyLock(pending)
}

const toggleNoteDomain = () => {
  if (noteKey.value.is_open) void relockNoteDomain()
  else keyDialog.value = { mode: noteKey.value.is_set ? 'unlock' : 'setup' }
}

const railRoom = ref(true)
/** 窄窗口下用户手动叫出来的浮层侧栏。放不下的时候开关也不能消失，否则侧栏就再也回不来了 */
const railFloatingOpen = ref(false)

/** 侧栏真正在流内可见 = 放得下 且 用户没收起 */
const showFilters = computed(() => notes.value.length > 0 || hasActiveFilters.value)
const railOpen = computed(() => showFilters.value && railRoom.value && !noteRailCollapsed.value)
const railOverlay = computed(() => !workspaceLayout && showFilters.value && !railRoom.value && railFloatingOpen.value)
const railVisible = computed(() => !workspaceLayout && showFilters.value && (railOpen.value || railOverlay.value))
const closeRail = () => {
  noteRailCollapsed.value = true
  railFloatingOpen.value = false
}
const toggleRail = () => {
  if (railVisible.value) return closeRail()
  noteRailCollapsed.value = false
  railFloatingOpen.value = !railRoom.value
}
/** 收侧栏会抽走一整列宽（--rail-w）：按下去就收，同一次点击的 mousedown/mouseup 会落到不同元素上，
    行尾那颗动作钮（以及它下面的卡头）就成了被吞掉的第一击。改在 click 之后收，钮自己先吃完这次点击 */
const onRailOutsideClick = (event: MouseEvent) => {
  if (!pageActive.value) return
  if (workspaceLayout || !railVisible.value || noteRailPinned.value || !(event.target instanceof Node)) return
  if (railEl.value?.contains(event.target) || railToggleEl.value?.contains(event.target)) return
  closeRail()
}
const selectView = async (view: NoteView) => {
  if (workspaceLayout && view !== noteView.value) {
    try { await flushNoteSave() } catch { return }
  }
  if (view !== noteView.value && (view === 'archived' || noteView.value === 'archived')) activeTags.value = new Set()
  noteView.value = view
  if (isWebRuntime() && railOverlay.value && !noteRailPinned.value) closeRail()
}
watch(railRoom, (room) => {
  if (room) railFloatingOpen.value = false
  else if (noteRailPinned.value && !noteRailCollapsed.value) railFloatingOpen.value = true
})

const draftText = computed(() => htmlToText(draftHtml.value))
const draftPreview = computed(() => {
  const html = sanitizeNoteHtml(draftHtml.value)
  const { title, hideFirstBlock } = noteDisplay(html)
  const body = new DOMParser().parseFromString(html, 'text/html').body
  if (hideFirstBlock) body.firstElementChild?.remove()
  const summary = htmlToText(body.innerHTML).trim()
  return {
    title: title || summary.split('\n')[0] || '未命名新笔记',
    summary: summary.replace(/\s+/g, ' ') || collectAttachmentNames(body.innerHTML).join(' · '),
  }
})
const draftEmpty = computed(() => !draftText.value.trim() && !collectAttachmentNames(draftHtml.value).length)
/** 归档视图只读不回书写面：书写框收掉，页栏搜索改口径 */
const isArchivedView = computed(() => noteView.value === 'archived')
/** 标签筛选固定收成页头一枚下拉入口：这一排还要装四枚视图页签、搜索和工具钮，
 *  摊开的标签条在默认 1040 窗只剩十几像素，永远只能露出半枚 chip——半截列表比下拉更糟。
 *  入口计数写已选枚数（没选时写总数），谁在筛一眼可见；挑哪几枚在面板里勾。 */
const tagsGroupShown = computed(() => !isArchivedView.value && tagCounts.value.length > 0)
const tagEntryCount = computed(() => activeTags.value.size || tagCounts.value.length)
const visibleTagCounts = computed(() => {
  if (!workspaceLayout || !isArchivedView.value) return tagCounts.value
  const counts = new Map<string, number>()
  for (const note of archivedNotes.value) {
    for (const tag of noteMeta(note).tags) counts.set(tag, (counts.get(tag) ?? 0) + 1)
  }
  return [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
})
const matchesAllTags = computed(() => '全部'.includes(tagQuery.value.trim()))
const filteredTagCounts = computed(() => {
  const query = tagQuery.value.trim().toLowerCase()
  return visibleTagCounts.value.filter(([tag]) => tag.toLowerCase().includes(query))
})
function chooseTag(tag?: string) {
  if (tag) toggleTagFilter(tag)
  else activeTags.value = new Set()
  if (!workspaceLayout) return
  closeMoreTags()
  moreTagsAnchor.value?.focus()
}
const toggleMoreTags = (el: HTMLElement) => {
  if (moreTagsOpen.value) { closeMoreTags(); return }
  moreTagsAnchor.value = el
  tagQuery.value = ''
  moreTagsOpen.value = true
}
function closeMoreTags() {
  if (tagSearch.value?.closest('.tag-popover')?.contains(document.activeElement)) moreTagsAnchor.value?.focus()
  moreTagsOpen.value = false
}
/** 顶栏那个总数跟着视图走：归档行不该计进「全部」的条数里 */
const headTotal = computed(() => (isArchivedView.value ? viewCounts.value.archived : viewCounts.value.all))
/** 空态分「没搜到」还是「这个视图本来就空」：光切视图不算无果，各视图自己说清内容从哪来 */
const hasQueryFilter = computed(() => !!noteSearchKeyword.value.trim() || activeTags.value.size > 0)
const emptyState = computed<{ icon: IconName; title: string; desc: string }>(() => {
  if (hasQueryFilter.value) return { icon: 'searchEmpty', title: '未找到匹配的笔记', desc: '试试清空筛选或其他关键词' }
  if (isArchivedView.value) return { icon: 'archive', title: '还没有归档的笔记', desc: '在笔记菜单中选择「归档」' }
  if (noteView.value === 'pinned') return { icon: 'pin', title: '还没有置顶的笔记', desc: '在笔记菜单中选择「置顶」' }
  if (noteView.value === 'starred') return { icon: 'star', title: '还没有收藏的笔记', desc: '在笔记菜单中选择「收藏」' }
  return { icon: 'navNotes', title: '还没有笔记', desc: '在上方写第一条' }
})
const fsNote = computed(() => fsTarget.value ? findNote(fsTarget.value) : null)
const fsAccessLost = computed(() => !!fsTarget.value && fsTarget.value !== 'new'
  && (!fsNote.value || (fsNote.value.encrypted && notePlains.value[fsNote.value.id] == null)))
const shownCanvasTarget = canvasTarget
const firstNote = computed(() => workspaceLayout && !showFilters.value && !notesLoading.value && !notesLoadError.value
  && !canvasTarget.value && !isBatchMode.value && noteView.value === 'all')
const canvasNote = computed(() => canvasTarget.value ? findNote(canvasTarget.value) : null)
const tasksOpen = ref(false)
const remindersEnabled = isTauriRuntime()
const reminders = ref<NoteReminder[]>([])
const remindersOpen = ref(false)
const reminderLoading = ref(false)
const reminderBusy = ref(false)
const reminderError = ref('')
const editReminder = ref<{ noteId: string; index: number; taskId?: string; label: string; checked: boolean; reminder?: NoteReminder }>()
let reminderRevision = 0
let stopReminderListener: (() => void) | undefined

const emptyReminders: NoteReminder[] = []
const remindersByNote = computed(() => {
  const grouped = new Map<string, NoteReminder[]>()
  for (const reminder of reminders.value) {
    const rows = grouped.get(reminder.noteId)
    if (rows) rows.push(reminder)
    else grouped.set(reminder.noteId, [reminder])
  }
  return grouped
})
function remindersFor(note: Note | null) {
  if (!remindersEnabled || !note) return undefined
  return remindersByNote.value.get(note.id) ?? emptyReminders
}
const reminderRows = computed<ReminderRow[]>(() => {
  if (!remindersOpen.value) return []
  const tasks = new Map<string, Map<string, HTMLElement>>()
  return reminders.value.flatMap(reminder => {
    const note = findNote(reminder.noteId)
    if (!note) return []
    const locked = note.encrypted && notePlains.value[note.id] == null
    if (!tasks.has(note.id) && !locked) {
      const items = noteTaskItems(readNoteTaskHtml(note.content_html))
      tasks.set(note.id, new Map(items.map(item => [item.dataset.taskId ?? '', item])))
    }
    const item = tasks.get(note.id)?.get(reminder.taskId)
    if (!locked && (!item || (item.dataset.checked === 'true' && reminder.rule === 'once'))) return []
    return [{
      ...reminder,
      label: item ? noteTaskLabel(item) || '待办事项' : '已加密待办',
      noteLabel: note.title || (locked ? '已加密笔记' : '未命名笔记'),
    }]
  })
})
const activeReminders = computed(() => reminders.value.filter(item => findNote(item.noteId)))
const overdueReminderCount = computed(() => activeReminders.value.filter(item => item.pendingAt !== null).length)

async function refreshReminders(reportError = remindersOpen.value) {
  const revision = ++reminderRevision
  reminderLoading.value = true
  try {
    const rows = await noteRemindersApi.list()
    if (revision === reminderRevision) reminders.value = rows ?? []
  } catch (error) {
    if (revision === reminderRevision && reportError) reminderError.value = String(error)
  } finally {
    if (revision === reminderRevision) reminderLoading.value = false
  }
}
watch([notes, noteSaveState], ([, state]) => {
  if (remindersEnabled && state !== 'saving') void refreshReminders(false)
})
function showReminderList() {
  if (!remindersEnabled || remindersOpen.value || reminderBusy.value) return
  tasksOpen.value = false
  editReminder.value = undefined
  reminderError.value = ''
  remindersOpen.value = true
  void refreshReminders(true)
}
watch([pageActive, showRemindersRequest], ([activePage, requested]) => {
  if (activePage && requested && remindersEnabled) {
    showRemindersRequest.value = false
    showReminderList()
  }
}, { immediate: true })

function showTaskReminder(note: Note | null, task: number | string) {
  if (!remindersEnabled || !note) return
  const items = noteTaskItems(readNoteTaskHtml(note.content_html))
  const index = typeof task === 'number' ? task : items.findIndex(item => item.dataset.taskId === task)
  const item = items[index]
  if (!item) return
  const taskId = item.dataset.taskId
  const label = noteTaskLabel(item)
  const reminder = remindersFor(note)?.find(reminder => reminder.taskId === taskId)
  if (!label && !reminder) return
  reminderError.value = ''
  editReminder.value = {
    noteId: note.id, index, taskId, label: label || '待办事项',
    checked: item.dataset.checked === 'true',
    reminder,
  }
}
function closeReminderDialog() {
  if (reminderBusy.value) return
  editReminder.value = undefined
  remindersOpen.value = false
  reminderError.value = ''
}
async function changeReminder(action: () => Promise<void>, close = false) {
  if (reminderBusy.value) return
  reminderBusy.value = true
  reminderError.value = ''
  try {
    await action()
    await refreshReminders()
    if (close) editReminder.value = undefined
  } catch (error) {
    reminderError.value = String(error)
  } finally {
    reminderBusy.value = false
  }
}
function saveReminder(anchor: string, rule: RepeatRule) {
  const edit = editReminder.value
  if (!edit) return
  void changeReminder(async () => {
    const note = findNote(edit.noteId)
    if (!note) throw new Error('笔记已移除')
    const body = readNoteTaskHtml(note.content_html)
    const items = noteTaskItems(body)
    const item = edit.taskId ? items.find(task => task.dataset.taskId === edit.taskId) : items[edit.index]
    if (!item || (!edit.taskId && noteTaskLabel(item) !== edit.label)) throw new Error('待办已更改，请重新打开提醒设置')
    if (!item.dataset.taskId) {
      item.dataset.taskId = crypto.randomUUID()
      edit.taskId = item.dataset.taskId
      saveNoteContent(note.id, body.innerHTML)
    }
    await flushNoteSave()
    await noteRemindersApi.save(note.id, item.dataset.taskId, anchor, rule)
  }, true)
}
function removeReminder() {
  const edit = editReminder.value
  if (edit?.taskId) {
    const taskId = edit.taskId
    void changeReminder(() => noteRemindersApi.remove(edit.noteId, taskId), true)
  }
}
function completeReminder(row: ReminderRow) {
  const pendingAt = row.pendingAt
  if (pendingAt !== null) void changeReminder(() => noteRemindersApi.complete(row.noteId, row.taskId, pendingAt))
}
async function locateReminder(row: ReminderRow) {
  try { await flushNoteSave() } catch { return }
  const note = findNote(row.noteId)
  if (!note) return
  closeReminderDialog()
  if (workspaceLayout && fsTarget.value) await closeFullscreen()
  await selectNoteView(note)
  await nextTick()
  await (workspaceLayout ? canvasRef.value : fsRef.value)?.focusTask(row.taskId)
}
const compactNotes = typeof window.matchMedia === 'function' ? window.matchMedia('(max-width: 760px)') : null
const tagSearch = ref<HTMLInputElement | null>(null)
const draftPublishing = ref(false)
const tagLabel = computed(() => {
  if (!activeTags.value.size) return '全部'
  if (activeTags.value.size === 1) return '#' + [...activeTags.value][0]
  return `已选 ${activeTags.value.size} 个`
})
watch(moreTagsOpen, open => { if (open) tagSearch.value?.focus() }, { flush: 'post' })
const canvasLocked = computed(() => !!canvasNote.value?.encrypted && notePlains.value[canvasNote.value.id] == null)
const canvasEditing = computed(() =>
  workspaceLayout && !!shownCanvasTarget.value && canvasMode.value === 'edit' && !canvasLocked.value
)

watch([canvasTarget, canvasLocked], ([, locked]) => {
  notePassphrase.value = ''
  confirmPassphrase.value = ''
  unlockError.value = ''
  if (locked) unlockInput.value?.focus({ preventScroll: true })
}, { flush: 'post' })

async function unlockCanvas(recover = false) {
  const note = canvasNote.value
  if (!note || unlockBusy.value) return
  if (!recover && !canSubmitCanvasPassphrase.value) return
  unlockBusy.value = true
  unlockError.value = ''
  try {
    const error = recover ? await recoverNoteDomain()
      : settingCanvasPassphrase.value ? await setupNoteKey(notePassphrase.value)
      : await unlockNoteDomain(notePassphrase.value)
    if (canvasTarget.value === note.id && error) unlockError.value = error
  } finally {
    unlockBusy.value = false
    notePassphrase.value = ''
    confirmPassphrase.value = ''
    if (unlockError.value && canvasTarget.value === note.id) {
      await nextTick()
      unlockInput.value?.focus({ preventScroll: true })
    }
  }
}

async function showCanvas(target: string, mode: 'edit' | 'view') {
  try { await flushNoteSave() } catch { return }
  if (target !== canvasTarget.value) {
    canvasReturnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null
  }
  if (mode !== canvasMode.value || target !== canvasTarget.value) canvasSelection.value = undefined
  canvasMode.value = mode
  canvasTarget.value = target
  if (target !== 'new') void loadAttachments(target)
  else if (streamEl.value && !compactNotes?.matches) streamEl.value.scrollTop = 0
}

async function closeCanvas(returnToList = false) {
  try { await flushNoteSave() } catch { return }
  canvasSelection.value = undefined
  if (!returnToList && canvasMode.value === 'edit' && canvasNote.value && !canvasLocked.value) {
    canvasMode.value = 'view'
    return
  }
  canvasMode.value = 'view'
  canvasTarget.value = null
  await nextTick()
  const focusTarget = canvasReturnFocus?.getClientRects().length ? canvasReturnFocus : tagTrigger.value
  focusTarget?.focus({ preventScroll: true })
  canvasReturnFocus = null
}

useEscapeClose(() => void closeCanvas(), () => canvasLocked.value && !fsTarget.value, { afterTarget: true })

async function selectNoteView(note: Note) {
  if (workspaceLayout) {
    const unlocked = !note.encrypted || notePlains.value[note.id] != null
    await showCanvas(note.id, noteDirectEdit.value && unlocked ? 'edit' : 'view')
  } else {
    await openFullscreen(note.id, 'view')
  }
}

onOpenRecord('notes', id => openNoteRecord(id))

async function openNoteRecord(id: string, taskIndex?: number) {
  if (isBatchMode.value) {
    toastStore.showToast('请先退出批量选择，再打开笔记', 'info')
    return
  }
  if (fsTarget.value) await closeFullscreen()
  if (fsTarget.value || !pageActive.value) return
  const note = findNote(id)
  if (!note) return
  if (taskIndex === undefined) await selectNoteView(note)
  else {
    // 任务定位进入阅读态，避免等待延迟加载的编辑器，也不会改动原文。
    await showCanvas(note.id, 'view')
    if (canvasTarget.value !== id || !pageActive.value) return
    tasksOpen.value = false
  }
  if (!pageActive.value || (canvasTarget.value !== id && fsTarget.value !== id)) return
  if (!filteredNotes.value.some(item => item.id === id)) {
    clearFilters()
    if (note.archived) noteView.value = 'archived'
  }
  await nextTick()
  const card = cardRefs.value.find(card => card.noteId === id)?.$el
  if (card instanceof HTMLElement && card.isConnected) {
    card.scrollIntoView({ block: 'nearest' })
    if (workspaceLayout) canvasReturnFocus = card
  }
  if (taskIndex !== undefined) await canvasRef.value?.focusTask(taskIndex)
}

function updateCanvas(html: string) {
  if (canvasTarget.value === 'new') draftHtml.value = html
  else if (canvasNote.value && !canvasLocked.value) saveNoteContent(canvasNote.value.id, html)
}

/** 侧栏脚注：全库口径，不受筛选影响，和顶栏那条「筛后 / 总数」分开表意 */
const railSummary = computed(() => {
  const lockedN = notes.value.filter((n) => n.encrypted).length
  const archivedN = archivedNotes.value.length
  return `共 ${notes.value.length} 条小记`
    + (lockedN ? ` · ${lockedN} 条已加密` : '')
    + (archivedN ? ` · ${archivedN} 条归档` : '')
})

/** 落库成功后清空书写面，光标回到顶部输入框 */
const afterPublish = async (published: string) => {
  if (draftHtml.value === published) draftHtml.value = ''
  fsTarget.value = null
  await nextTick()
  composerRef.value?.focus()
}

const publishDraft = async () => {
  if (draftPublishing.value) return
  draftPublishing.value = true
  try {
    const html = draftHtml.value
    const note = await publishNote(html, true)
    if (!note) return
    await afterPublish(html)
    if (workspaceLayout) {
      if (isArchivedView.value) noteView.value = 'all'
      await showCanvas(note.id, 'view')
    }
  } finally {
    draftPublishing.value = false
  }
}

const openCard = (note: Note) => {
  if (fsTarget.value) return
  if (workspaceLayout) { void showCanvas(note.id, 'edit'); return }
  // 锁着的没有明文，编辑无从谈起
  if (note.encrypted && notePlains.value[note.id] == null) return
  editingId.value = note.id
  loadAttachments(note.id)
}
const closeCard = async () => {
  await flushNoteSave()
  editingId.value = null
}
// 页栏与卡片勾选共用保存边界；保存失败时保留编辑面，不进入批量操作。
const toggleBatchMode = async () => {
  if (isBatchMode.value) { exitNoteBatch(); return }
  try { await closeCard() } catch { return }
  canvasTarget.value = null
  toggleNotePick()
}
const selectNote = async (id: string) => {
  if (editingId.value) {
    try { await closeCard() } catch { return }
  }
  toggleSelectNote(id)
}
const openFullscreen = async (target: 'new' | string, mode: 'edit' | 'view' = 'edit', fromCanvas = false) => {
  if (workspaceLayout && !fromCanvas) {
    if (compactNotes?.matches) return showCanvas(target, mode)
    try { await flushNoteSave() } catch { return }
    canvasTarget.value = target
    canvasMode.value = mode
  }
  const selection = fromCanvas && mode === 'edit' ? canvasRef.value?.captureSelection() : undefined
  const focused = document.activeElement
  fullscreenReturnFocus = !fromCanvas && focused instanceof HTMLElement && focused !== document.body ? focused : null
  try { await flushNoteSave() } catch { return }
  if (target !== 'new') void loadAttachments(target)
  editingId.value = null
  fullscreenSelection.value = selection
  fsMode.value = mode
  fsTarget.value = target
}
const closeFullscreen = async () => {
  if (!fsTarget.value) return
  try { await flushNoteSave() } catch { return }
  const wasNew = fsTarget.value === 'new'
  const returnsToEditor = workspaceLayout && fsTarget.value === canvasTarget.value && fsMode.value === 'edit' && canvasMode.value === 'edit'
  const selection = returnsToEditor ? fsRef.value?.captureSelection() : undefined
  canvasSelection.value = selection
  fullscreenSelection.value = undefined
  fsTarget.value = null
  // 预览画布重新挂载后，再恢复触发按钮的焦点。
  await nextTick()
  if (fsTarget.value) return
  if (selection && !canvasLocked.value) {
    fullscreenReturnFocus = null
    return
  }
  if (canvasLocked.value) unlockInput.value?.focus({ preventScroll: true })
  else if (wasNew && !workspaceLayout) composerRef.value?.focus()
  else {
    fullscreenReturnFocus?.focus({ preventScroll: true })
    if (!fullscreenReturnFocus || document.activeElement !== fullscreenReturnFocus) {
      if (canvasEditing.value && stageFullEl.value?.getClientRects().length) {
        stageFullEl.value.focus({ preventScroll: true })
      } else {
        canvasRef.value?.focusFullscreen()
      }
    }
  }
  fullscreenReturnFocus = null
}
async function finishFullscreenEdit() {
  try { await flushNoteSave() } catch { return }
  fullscreenSelection.value = undefined
  canvasSelection.value = undefined
  fsMode.value = 'view'
  if (workspaceLayout) canvasMode.value = 'view'
}
const filterFullscreenTag = async (tag: string) => {
  await closeFullscreen()
  toggleTagFilter(tag)
}
/** 放弃只针对尚未发布的内容；已有小记的修改通过编辑器历史回退。 */
const discardFullscreen = () => {
  if (fsTarget.value !== 'new') return
  draftHtml.value = ''
  fsTarget.value = null
  if (workspaceLayout) void closeCanvas(true)
}

const onFsUpdate = (html: string) => {
  if (fsTarget.value === 'new') draftHtml.value = html
  else if (typeof fsTarget.value === 'string') saveNoteContent(fsTarget.value, html)
}

let active = true

const pickImagePath = async (): Promise<string | File | null> => {
  try {
    if (isWebRuntime()) return await pickBrowserImage()
    const { open } = await import('@tauri-apps/plugin-dialog')
    const selected = await open({ multiple: false, title: '插入图片或文件' })
    return typeof selected === 'string' ? selected : null
  } catch (e: any) {
    toastStore.showToast('选择文件失败：' + e.message, 'error')
    return null
  }
}

/** 一张图的三条来路（选图按钮、Ctrl+V、拖进来的文件）都收口到这一颗：落盘 → 正文该用的 src */
const saveImage: SaveImage = async (source, noteId) => {
  // 页面已经收掉就不能再落盘：迟到的选图/拖放会写进下一段会话
  if (!active) return null
  const att = noteId ? await uploadAttachment(noteId, source) : await stageImage(source)
  if (!active || !att?.mime_type.startsWith('image/')) return null
  return attachmentSrc(att.file_path)
}

/** 图落好盘，补进当前那张书写面：全屏优先，其次就地展开的卡，最后胶囊草稿 */
const applyImage = (target: 'new' | string, src: string) => {
  if (fsTarget.value === target) fsRef.value?.insertImage(src)
  else if (canvasTarget.value === target && canvasMode.value === 'edit') canvasRef.value?.insertImage(src)
  else if (target === 'new') composerRef.value?.insertImage(src)
  else cardRefs.value?.find((c) => c.noteId === target)?.insertImage(src)
}

/** 现在该往哪张面写：全屏 → 就地展开的卡 → 胶囊草稿；归档视图里没有书写面 */
const imageTarget = (): 'new' | string | null => {
  if (fsTarget.value) return fsTarget.value
  if (editingId.value) return editingId.value
  if (canvasTarget.value && canvasMode.value === 'edit' && !canvasLocked.value) return canvasTarget.value
  return isArchivedView.value ? null : 'new'
}

async function addMedia(target: string) {
  const path = await pickImagePath()
  if (!path || !active) return
  const attachment = target === 'new' ? await stageImage(path) : await uploadAttachment(target, path)
  if (!attachment || !active) return
  if (attachment.mime_type.startsWith('image/')) {
    applyImage(target, attachmentSrc(attachment.file_path))
    return
  }
  const surface = fsTarget.value === target ? fsRef.value
    : canvasTarget.value === target && canvasMode.value === 'edit' ? canvasRef.value
    : target === 'new' ? composerRef.value : cardRefs.value?.find(card => card.noteId === target)
  surface?.insertFile(srcOf(attachment.file_path), attachment.file_name)
}
const addImageToNote = (id: string) => addMedia(id)

/** 上下键只搬焦点：焦点落到哪张卡，:focus-visible 的微环就长在哪张卡上 */
const onStreamKeydown = (event: KeyboardEvent) => {
  if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return
  const from = event.target instanceof HTMLElement ? event.target : null
  if (!from || from.closest('input, textarea, [contenteditable="true"]')) return
  const cards = Array.from((event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('.memo:not(.editing)'))
  const at = cards.indexOf(from.closest('.memo') as HTMLElement)
  if (at < 0) return
  event.preventDefault()
  cards[at + (event.key === 'ArrowDown' ? 1 : -1)]?.focus()
}

const addImageToDraft = () => addMedia('new')

const IMAGE_EXT = /\.(png|jpe?g|gif|webp|bmp)$/i

/** 拖进小记页只收图片：别的文件该走局域网传输那条。
 *  桌面侧路径来自窗口级原生事件（HTML5 的 dataTransfer 在这里给不出真实路径），
 *  只有浏览器那侧才拿得到 File，走 DOM 事件 */
const dropImages = async (sources: (File | string)[]) => {
  const images = sources.filter((source) =>
    typeof source === 'string' ? IMAGE_EXT.test(source) : source.type.startsWith('image/'))
  if (!images.length) return
  const target = imageTarget()
  if (!target) {
    toastStore.showToast('归档视图里不能写，先退出归档', 'error')
    return
  }
  if (target === 'new' && workspaceLayout && !fsTarget.value && canvasTarget.value !== 'new') {
    await showCanvas('new', 'edit')
    if (canvasTarget.value !== 'new') return
  }
  for (const source of images) {
    const src = await saveImage(source, target === 'new' ? null : target)
    if (src) applyImage(target, src)
  }
}

const onDomDragOver = (event: DragEvent) => { if (isWebRuntime()) event.preventDefault() }
const onDomDrop = (event: DragEvent) => {
  if (!isWebRuntime()) return
  event.preventDefault()
  void dropImages(Array.from(event.dataTransfer?.files ?? []))
}

const { copied, showCopied } = useCopyFeedback()
async function copyNote(note: Note, surface = 'list') {
  if (await copyRichToClipboard(note.content_html, htmlToLinkText(note.content_html), workspaceLayout ? undefined : '小记')) {
    showCopied(`${surface}:${note.id}`)
  }
}

async function copyNoteMarkdown(note: Note) {
  try {
    const md = noteToMarkdown(note)
    await navigator.clipboard.writeText(md)
    toastStore.showToast('已复制为 Markdown')
  } catch {
    toastStore.showToast('复制失败', 'error')
  }
}

const onKeyDown = (e: KeyboardEvent) => {
  if (!pageActive.value) return
  if (isPageShortcutBlocked(e)) return
  const modifier = e.ctrlKey || e.metaKey
  const inEditable = e.target instanceof Element && !!e.target.closest('input, textarea, [contenteditable="true"]')
  const key = e.key.toLowerCase()

  if (modifier && !e.altKey && key === 'n' && workspaceLayout && !fsTarget.value) {
    e.preventDefault()
    exitNoteBatch()
    void showCanvas('new', 'edit')
    return
  }
  if (modifier && !e.altKey && key === 'f' && workspaceLayout && !fsTarget.value) {
    const input = document.querySelector<HTMLInputElement>('#workspace-page-toolbar input[type="search"], #workspace-page-toolbar input[placeholder*="搜索"], .notes-stage-tools input')
    if (input) {
      e.preventDefault()
      input.focus()
      input.select()
      return
    }
  }
  if (modifier && !e.altKey && key === 'e' && workspaceLayout && !fsTarget.value && canvasNote.value && !canvasLocked.value) {
    e.preventDefault()
    if (canvasMode.value === 'edit') void closeCanvas()
    else void showCanvas(canvasNote.value.id, 'edit')
    return
  }
  if (!modifier && !e.altKey && !inEditable && !fsTarget.value && workspaceLayout && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
    const list = filteredNotes.value
    if (list.length) {
      e.preventDefault()
      const curIdx = list.findIndex(n => n.id === canvasTarget.value)
      const nextIdx = curIdx < 0
        ? (e.key === 'ArrowDown' ? 0 : list.length - 1)
        : Math.max(0, Math.min(list.length - 1, curIdx + (e.key === 'ArrowDown' ? 1 : -1)))
      const target = list[nextIdx]
      if (target && target.id !== canvasTarget.value) {
        void selectNoteView(target)
        void nextTick(() => {
          const el = cardRefs.value.find(c => c.noteId === target.id)?.$el
          if (el instanceof HTMLElement) el.scrollIntoView({ block: 'nearest' })
        })
      }
      return
    }
  }
  if (modifier && !e.altKey && key === 'b' && workspaceLayout && isWebRuntime()) {
    const trigger = tagTrigger.value
    if (fsTarget.value || !trigger?.getClientRects().length || inEditable) return
    e.preventDefault()
    toggleMoreTags(trigger)
    return
  }
  if (e.key !== 'Escape' || fsTarget.value) return
  if (editingId.value) closeCard()
  else if (isBatchMode.value) exitNoteBatch()
  else if (!workspaceLayout && railVisible.value && !noteRailPinned.value) closeRail()
}

// 删除或锁回时，先卸载全屏编辑器，再恢复画布与焦点。
watch(fsAccessLost, lost => { if (lost) void closeFullscreen() })
watch(canvasNote, note => {
  if (canvasTarget.value && canvasTarget.value !== 'new' && !note) canvasTarget.value = null
})

let observer: ResizeObserver | null = null
let unlistenDrag: (() => void) | undefined
onMounted(() => {
  document.addEventListener('keydown', onKeyDown)
  if (remindersEnabled) {
    void listen(REMINDERS_CHANGED, () => { void refreshReminders() }).then(stop => {
      if (!active) { stop(); return }
      stopReminderListener = stop
      void refreshReminders()
    }).catch(() => { void refreshReminders() })
  }
  if (!workspaceLayout) document.addEventListener('click', onRailOutsideClick, true)
  if (!isWebRuntime()) {
    // 桌面侧拖进来的文件只有原生层知道路径，与局域网传输吃同一窗口级事件；
    // 落点坐标在这套事件里不可靠，所以只看"当前哪张书写面开着"
    void getCurrentWebview().onDragDropEvent((event) => {
      if (!pageActive.value) return
      if (event.payload.type === 'drop') void dropImages(event.payload.paths)
    }).then((unlisten) => {
      if (active) unlistenDrag = unlisten
      else unlisten()
    })
  }
  const root = pageEl.value
  if (!root || workspaceLayout) return
  const minRoom = parseFloat(
    getComputedStyle(document.documentElement).getPropertyValue('--rail-min-room'))
    || RAIL_FALLBACK_ROOM
  observer = new ResizeObserver((entries) => {
    if (!pageActive.value) return
    const next = entries[0].contentRect.width >= minRoom
    // 只在真正跨越阈值时改状态：回调里换实例会让 ResizeObserver 无限循环
    if (next !== railRoom.value) railRoom.value = next
  })
  observer.observe(root)
})
onDeactivated(() => { tasksOpen.value = false; void flushNoteSave().catch(() => {}) })
onBeforeUnmount(() => {
  active = false
  void flushNoteSave().catch(() => {})
  document.removeEventListener('keydown', onKeyDown)
  document.removeEventListener('click', onRailOutsideClick, true)
  unlistenDrag?.()
  stopReminderListener?.()
  reminderRevision++
  observer?.disconnect()
  observer = null
})

const pageHead = usePageHeadStore()
watchEffect(() => {
  if (!pageActive.value) return
  const filtered = isArchivedView.value ? hasQueryFilter.value : hasActiveFilters.value
  const total = filtered ? `${filteredNotes.value.length} / ${headTotal.value}` : `${headTotal.value}`
  // 条数跟着视图换口径，顶栏就得把视图名一起报出来，否则「0 条」看着像总数算错
  const view = noteView.value === 'all' ? '' : `${VIEWS.find(v => v.key === noteView.value)?.label} · `
  pageHead.setHead('笔记', !workspaceLayout && showFilters.value ? `${view}${total} 条` : '')
})
</script>

<template>
  <div ref="pageEl" class="notes-page" :class="{ 'rail-over': railOverlay, 'notes-split': workspaceLayout, 'notes-has-detail': !!canvasTarget, 'notes-first-use': firstNote }" @dragover="onDomDragOver" @drop="onDomDrop">
    <div v-if="workspaceLayout && isArchivedView" class="archive-bar note-archive-banner">
      <span>归档笔记不会出现在「全部」中，仍可搜索（共 {{ viewCounts.archived }} 条）</span>
      <button class="ab-btn" type="button" :disabled="!viewCounts.archived" @click="unarchiveAllFiltered(true)">全部取消归档</button>
    </div>
    <div class="notes-list-pane" :class="{ 'split-l': workspaceLayout }">
      <div v-if="workspaceLayout && !firstNote" class="note-list-filters">
        <button ref="tagTrigger" class="btn-secondary" type="button" :aria-label="`标签筛选，共 ${visibleTagCounts.length} 个标签`" :aria-expanded="moreTagsOpen"
          @click="toggleMoreTags($event.currentTarget as HTMLElement)">
          <span :class="{ on: activeTags.size }">{{ activeTags.size ? tagLabel : `标签 (${visibleTagCounts.length})` }}</span><AppIcon name="chevDown" :size="11" />
        </button>
        <button v-if="activeTags.size" type="button" class="bar-btn note-filter-tail" @click="activeTags = new Set()">清除</button>
        <button v-if="!canvasEditing && !isBatchMode" class="btn-secondary note-tasks-btn" type="button"
          title="查看所有笔记中的未完成待办" aria-haspopup="dialog" @click="tasksOpen = true">
          <AppIcon name="checkall" :size="13" />待办
        </button>
        <button ref="sortTrigger" class="btn-secondary note-sort-btn" type="button" :aria-label="`排序方式：${sortLabel}`" :aria-expanded="sortMenuOpen"
          @click="sortMenuOpen = !sortMenuOpen">
          <span>{{ sortLabel }}</span><AppIcon name="chevDown" :size="11" />
        </button>
      </div>
      <PopoverMenu v-if="sortMenuOpen && sortTrigger" :anchor="sortTrigger" align="end" :width="132" @close="sortMenuOpen = false">
        <button
          v-for="opt in SORT_OPTIONS"
          :key="opt.key"
          type="button"
          class="pop-item"
          :class="{ on: noteSort === opt.key }"
          @click="noteSort = opt.key; sortMenuOpen = false"
        >
          <span class="tag-pop-name">{{ opt.label }}</span>
          <AppIcon v-if="noteSort === opt.key" name="check" :size="13" />
        </button>
      </PopoverMenu>
      <PopoverMenu v-if="templateMenuOpen && templateTrigger" :anchor="templateTrigger" align="end" :width="216" @close="templateMenuOpen = false">
        <button
          v-for="tpl in NOTE_TEMPLATES"
          :key="tpl.id"
          type="button"
          class="template-pop-item"
          @click="createFromTemplate(tpl)"
        >
          <strong>{{ tpl.name }}</strong>
          <span>{{ tpl.desc }}</span>
        </button>
      </PopoverMenu>
      <div ref="streamEl" class="stream">
        <div class="stream-inner" @keydown="onStreamKeydown">
          <Teleport :to="workspaceToolbarTarget" :disabled="!workspaceLayout || !pageActive" defer>
          <div v-if="workspaceLayout" class="page-bar notes-stage-tools">
            <nav class="notes-segments seg" aria-label="笔记视图">
              <button v-for="view in VIEWS" :key="view.key" type="button" :class="{ active: noteView === view.key }"
                :aria-pressed="noteView === view.key" @click="selectView(view.key)">
                {{ view.label }} <span>{{ viewCounts[view.key] }}</span>
              </button>
            </nav>
            <div class="notes-stage-actions" :class="{ 'is-editing': canvasEditing }">
              <template v-if="canvasEditing">
                <template v-if="canvasTarget === 'new'">
                  <button class="bar-btn" type="button" @click="draftHtml = ''; closeCanvas()">取消</button>
                  <button ref="stageFullEl" class="bar-btn note-make-full" type="button" title="全屏" @mousedown.prevent @click="openFullscreen('new', 'edit', true)">全屏</button>
                  <button class="btn-primary note-stage-primary" type="button" :disabled="draftEmpty || draftPublishing" @click="publishDraft">保存笔记</button>
                </template>
                <template v-else-if="canvasNote">
                  <button v-if="canvasNote.encrypted" class="bar-btn note-stage-icon" type="button" title="重新锁定笔记" aria-label="重新锁定笔记" @click="relockNote(canvasNote.id)">
                    <AppIcon name="lock" :size="13" />
                  </button>
                  <button ref="stageFullEl" class="bar-btn note-make-full" type="button" title="全屏" @mousedown.prevent @click="openFullscreen(canvasNote.id, 'edit', true)">全屏</button>
                  <NoteMoreMenu variant="bar" :note="canvasNote" list-row
                    @copy-markdown="copyNoteMarkdown(canvasNote)"
                    @toggle-pin="togglePin(canvasNote)" @toggle-star="toggleStar(canvasNote)" @toggle-archive="setArchived(canvasNote, !canvasNote.archived)"
                    @export="exportNote(canvasNote, $event)" @encrypt="requestEncrypt(canvasNote.id)" @relock="relockNote(canvasNote.id)"
                    @remove-lock="requestRemoveLock(canvasNote.id)" @delete="doDeleteNote(canvasNote)" />
                  <button class="btn-primary note-stage-primary" type="button" @click="closeCanvas()">完成</button>
                </template>
              </template>
              <template v-else>
                <AppliedFilter module="notes" v-model="noteSearchKeyword" />
                <button v-if="remindersEnabled" class="bar-btn" type="button" @click="showReminderList">
                  <AppIcon name="bell" :size="14" />提醒
                  <span v-if="activeReminders.length" class="note-reminder-counter" :data-state="overdueReminderCount ? 'due' : 'scheduled'">
                    {{ overdueReminderCount ? `${overdueReminderCount} 到期` : activeReminders.length }}
                  </span>
                </button>
                <button class="bar-btn" type="button" :aria-pressed="isBatchMode" @click="toggleBatchMode">{{ isBatchMode ? '完成' : '选择' }}</button>
                <button class="bar-btn note-domain" type="button" :title="!noteKey.is_set ? '设置笔记口令，用于加密私密笔记' : noteKey.is_open ? '重新锁定全部加密笔记' : '输入口令解锁全部加密笔记'" :aria-label="!noteKey.is_set ? '设置笔记口令' : noteKey.is_open ? '锁定全部加密笔记' : '解锁全部加密笔记'" @click="toggleNoteDomain">
                  <AppIcon :name="noteKey.is_open ? 'unlock' : 'lock'" :size="13" />{{ !noteKey.is_set ? '加密口令' : noteKey.is_open ? '锁定加密' : '解锁加密' }}
                </button>
                <button ref="templateTrigger" class="bar-btn note-create-tpl" type="button" title="从常用模板快速新建笔记" :aria-expanded="templateMenuOpen" @click="templateMenuOpen = !templateMenuOpen">
                  模板<AppIcon name="chevDown" :size="11" />
                </button>
                <button class="btn-primary note-create" type="button" title="新建笔记 (Ctrl+N)" @click="exitNoteBatch(); showCanvas('new', 'edit')">
                  <AppIcon name="plus" :size="13" />新建笔记
                </button>
              </template>
            </div>
          </div>
          <div v-else-if="showFilters || (noteKey.is_set && !isArchivedView)" class="page-bar">
            <div class="page-lead">
              <div class="workspace-workbar notes-workbar" aria-label="小记视图">
                <nav class="workspace-workbar-tabs">
                  <button
                    v-for="v in VIEWS"
                    :key="v.key"
                    class="wb-tab pill-tab"
                    :class="{ active: noteView === v.key }"
                    type="button"
                    :aria-pressed="noteView === v.key"
                    @click="selectView(v.key)"
                  >
                    <span>{{ v.label }}</span>
                    <span class="wb-count pill-tag-count">{{ viewCounts[v.key] }}</span>
                  </button>
                </nav>
                <template v-if="tagsGroupShown && !workspaceLayout">
                  <span class="wb-divider" aria-hidden="true"></span>
                  <button
                    class="wb-tab wb-more pill-tab pill-tag-btn"
                    :class="{ active: activeTags.size > 0 }"
                    type="button"
                    :aria-label="`标签筛选，共 ${tagCounts.length} 个标签`"
                    :aria-expanded="moreTagsOpen"
                    @click="toggleMoreTags($event.currentTarget as HTMLElement)"
                  >
                    <span>标签</span>
                    <span class="wb-count pill-tag-count">{{ tagEntryCount }}</span>
                    <AppIcon name="chevDown" :size="10" />
                  </button>
                </template>
              </div>
            </div>
            <AppliedFilter module="notes" v-model="noteSearchKeyword" />
            <div class="page-actions">
              <button
                v-if="filteredNotes.length || isBatchMode"
                class="bar-btn"
                :class="{ active: isBatchMode }"
                type="button"
                :title="isBatchMode ? '完成选择' : '选择小记'"
                :aria-label="isBatchMode ? '完成选择' : '选择小记'"
                @click="toggleBatchMode"
              >
                <AppIcon name="checkall" :size="13" />
              </button>
              <button v-if="!isWebRuntime() && exportAllCount" class="bar-btn" type="button" :title="isArchivedView ? '导出全部归档' : '导出全部小记'" :aria-label="isArchivedView ? '导出全部归档' : '导出全部小记'" :disabled="!!exportRequest" @click="exportAll">
                <AppIcon name="download" :size="13" />
              </button>
              <!-- 口令只管加密小记，没加密过就不出现在顶栏；归档视图不做批量加解密 -->
              <template v-if="noteKey.is_set && !isArchivedView">
                <div class="bar-div"></div>
                <button
                  class="bar-btn"
                  :class="{ active: noteKey.is_open }"
                  type="button"
                  :title="noteKey.is_open ? '锁定全部加密小记' : '解锁全部加密小记'"
                  :aria-label="noteKey.is_open ? '锁定全部加密小记' : '解锁全部加密小记'"
                  @click="toggleNoteDomain"
                >
                  <AppIcon :name="noteKey.is_open ? 'lock' : 'unlock'" :size="13" />
                </button>
              </template>
              <button
                v-if="!workspaceLayout"
                ref="railToggleEl"
                class="bar-btn"
                :class="{ active: railVisible }"
                type="button"
                :title="railVisible ? '收起侧栏' : '展开侧栏'"
                :aria-label="railVisible ? '收起侧栏' : '展开侧栏'"
                @click="toggleRail"
              >
                <AppIcon name="panel" :size="13" />
              </button>
            </div>
          </div>
          </Teleport>

          <PopoverMenu v-if="moreTagsOpen && moreTagsAnchor" :anchor="moreTagsAnchor" align="start" panel-class="tag-popover" :width="248" @close="closeMoreTags">
            <div class="tag-pop">
              <div class="search-box flat tag-pop-search">
                <AppIcon name="search" :size="13" />
                <input ref="tagSearch" v-model="tagQuery" placeholder="搜索标签…" aria-label="搜索标签" />
              </div>
              <div class="tag-pop-list">
                <button v-if="matchesAllTags" type="button" class="pop-item"
                  :class="{ on: !activeTags.size }" :aria-pressed="!activeTags.size" @click="chooseTag()">
                  <span class="tag-pop-name">全部</span><span class="tag-pop-count">{{ viewCounts[noteView] }}</span>
                  <AppIcon v-if="!activeTags.size" name="check" :size="14" />
                </button>
                <button
                  v-for="[tag, count] in filteredTagCounts"
                  :key="tag"
                  class="pop-item"
                  :class="{ on: activeTags.has(tag) }"
                  type="button"
                  :aria-pressed="activeTags.has(tag)"
                  @click="chooseTag(tag)"
                >
                  <span class="tag-pop-name">#{{ tag }}</span>
                  <span class="tag-pop-count">{{ count }}</span>
                  <AppIcon v-if="activeTags.has(tag)" name="check" :size="14" />
                </button>
                <div v-if="!filteredTagCounts.length && (!matchesAllTags || !visibleTagCounts.length)" class="tag-pop-empty">无匹配标签</div>
              </div>
            </div>
          </PopoverMenu>

          <div v-if="!workspaceLayout && isArchivedView" class="archive-bar">
            <span class="ab-lead"><b>已归档</b> · 不出现在「全部」列表，可在本视图搜索</span>
            <span v-if="archiveSummary" class="ab-sub">{{ archiveSummary }}</span>
            <span class="ab-sp"></span>
            <button class="ab-btn" type="button" :disabled="!viewCounts.archived" @click="unarchiveAllFiltered()">
              <AppIcon name="unarchive" :size="14" />全部取消归档
            </button>
          </div>

          <NoteComposer
            v-if="!workspaceLayout && !isArchivedView && !isBatchMode"
            ref="composerRef"
            :html="draftHtml"
            :empty="draftEmpty"
            :save-state="composerSaveState"
            :save-image="saveImage"
            @update="draftHtml = $event"
            @publish="publishDraft"
            @add-image="addImageToDraft"
            @fullscreen="openFullscreen('new')"
          />

          <div v-if="workspaceLayout && canvasTarget === 'new'" class="note-draft-row">
            <div><strong :title="draftPreview.title">{{ draftPreview.title }}</strong><span>草稿</span></div>
            <p v-if="draftPreview.summary || draftEmpty">{{ draftPreview.summary || '正在右侧编辑新内容…' }}</p>
            <small>{{ composerSaveState === 'saved' ? '草稿已暂存' : composerSaveState === 'saving' ? '正在暂存…' : '未发布' }}</small>
          </div>

          <div v-if="notesLoading && !notes.length" class="slip-stream">
            <div v-for="n in 3" :key="n" class="memo-skeleton">
              <span class="sl sl-1"></span>
              <span class="sl sl-2"></span>
              <span class="sl sl-3"></span>
            </div>
          </div>

          <template v-else>
            <template v-for="group in noteGroups" :key="group.label">
              <div v-if="group.notes.length" class="slip-section">
                <div v-if="!workspaceLayout && group.pinned" class="slip-label">
                  <AppIcon name="pin" :size="12" />
                  <span>{{ group.label }}</span>
                  <span class="slip-label-count">{{ group.notes.length }}</span>
                </div>
                <div class="slip-stream">
                  <NoteCard
                    v-for="note in group.notes"
                    :key="note.id"
                    ref="cardRefs"
                    :note="note"
                    :list-row="workspaceLayout" :reminders="remindersFor(note)"
                    :class="{ 'note-current': shownCanvasTarget === note.id }"
                    :editing="editingId === note.id"
                    :save-image="saveImage"
                    :is-batch-mode="isBatchMode"
                    :is-selected="selectedNoteIds.has(note.id)"
                    :attachments="noteAttachments[note.id] ?? []"
                    :save-state="editingId === note.id ? noteSaveState : ''"
                    :unlocked="notePlains[note.id] != null"
                    :active-tags="activeTags"
                    :archived-view="isArchivedView"
                    :export-disabled="!!exportRequest"
                    @open="openCard(note)"
                    @update="saveNoteContent(note.id, $event)"
                    @close="closeCard"
                    @fullscreen="openFullscreen(note.id)"
                    @view="selectNoteView(note)"
                    @fullscreen-view="openFullscreen(note.id, 'view')"
                    @encrypt="requestEncrypt(note.id)"
                    @unlock="requestOpenNote(note.id)"
                    @relock="relockNote(note.id)"
                    @remove-lock="requestRemoveLock(note.id)"
                    @add-image="addImageToNote(note.id)"
                    @toggle-pin="togglePin(note)"
                    @toggle-star="toggleStar(note)"
                    @toggle-archive="setArchived(note, !note.archived)"
                    @export="exportNote(note, $event)"
                    :copied="copied === `list:${note.id}`"
                    @copy="copyNote(note)"
                    @copy-markdown="copyNoteMarkdown(note)"
                    @delete="doDeleteNote(note)"
                    @select="selectNote(note.id)"
                    @tag-click="toggleTagFilter($event)"
                    @remove-attachment="deleteAttachment(note.id, $event)"
                  />
                </div>
              </div>
            </template>
            <div v-if="!filteredNotes.length && notesLoadError" class="error-state">
              <div class="empty-icon">
                <AppIcon name="alert" :size="24" />
              </div>
              <div class="empty-title">加载失败</div>
              <div class="empty-desc">{{ notesLoadError }}</div>
              <button class="btn-secondary retry-btn" @click="fetchNotes()">重试</button>
            </div>

            <div v-else-if="firstNote" class="empty-state module-empty-state notes-empty-state">
              <EmptyIllustration icon="navNotes" />
              <h2 class="empty-title">还没有笔记</h2>
              <p class="empty-desc">记录想法、待办事项或会议内容，输入 # 添加标签。</p>
              <div class="empty-actions">
                <button class="btn-primary" type="button" @click="showCanvas('new', 'edit')">
                  <AppIcon name="plus" :size="15" />写下第一条笔记
                </button>
              </div>
            </div>

            <div v-else-if="!filteredNotes.length" class="empty-state notes-empty-state" :class="{ 'is-filter': hasQueryFilter }">
              <div class="empty-icon">
                <AppIcon :name="emptyState.icon" :size="24" />
              </div>
              <div class="empty-title">{{ emptyState.title }}</div>
              <div class="empty-desc">{{ workspaceLayout && !showFilters ? '写下第一条笔记。' : emptyState.desc }}</div>
              <!-- 空态明说「试试清空筛选」，清空入口却只长在导轨里——导轨在工作台布局下
                   是折起来的目录面板，用户得先去开一个面板才能执行一句话里提到的动作。
                   把动作放到句子下面，说到哪按到哪。 -->
              <button v-if="hasQueryFilter" class="btn-secondary empty-action" type="button" @click="clearFilters">清空筛选</button>

            </div>
          </template>
        </div>
      </div>
    </div>

    <section v-if="workspaceLayout && !firstNote" class="notes-canvas split-r" aria-label="笔记工作区">
      <div v-if="!shownCanvasTarget" class="detail-empty-state notes-canvas-empty">
        <EmptyIllustration icon="navNotes" />
        <h2 class="detail-empty-title">未选择笔记</h2>
        <p class="detail-empty-desc">从左侧选择一条笔记，或写下新的想法。</p>
        <div class="canvas-actions">
          <button class="btn-primary note-create" type="button" @click="exitNoteBatch(); showCanvas('new', 'edit')">
            <AppIcon name="plus" :size="15" />新建笔记
          </button>
        </div>
      </div>

      <div v-else-if="canvasLocked && canvasNote" class="notes-locked-view" role="region" aria-label="解锁笔记">
        <header class="notes-lock-head">
          <button class="bar-btn lock-mobile-back" type="button" @click="closeCanvas(true)">‹ 返回</button>
          <div class="lock-desktop-meta"><time>{{ formatAbsTime(canvasNote.created_at) }}</time><span>已加密</span></div>
          <strong>{{ canvasNote.title || '已加密笔记' }}</strong>
          <button class="bar-btn lock-desktop-close" type="button" aria-label="关闭解锁" @click="closeCanvas(true)">✕</button>
        </header>
        <form class="notes-unlock-form" @submit.prevent="unlockCanvas()">
          <p class="notes-unlock-hint"><AppIcon name="lock" :size="13" />
            {{ settingCanvasPassphrase ? '设置至少 8 位笔记口令以查看内容' : '此笔记已加密，输入口令以查看内容' }}
          </p>
          <div class="note-unlock-actions" :class="{ 'note-passphrase-setup': settingCanvasPassphrase }">
            <input ref="unlockInput" v-model="notePassphrase"
              class="input" type="password" placeholder="输入笔记口令..." aria-label="笔记口令" :autocomplete="settingCanvasPassphrase ? 'new-password' : 'off'" :disabled="unlockBusy" />
            <input v-if="settingCanvasPassphrase" v-model="confirmPassphrase" class="input" type="password"
              placeholder="再次输入笔记口令…" aria-label="确认笔记口令" autocomplete="new-password" :disabled="unlockBusy" />
            <button class="btn-primary note-unlock-submit" type="submit" :disabled="unlockBusy || !canSubmitCanvasPassphrase">
              {{ unlockBusy ? '解锁中…' : settingCanvasPassphrase ? '设置并解锁' : '解锁' }}
            </button>
          </div>
          <button v-if="noteKey.is_set" class="note-unlock-recovery" type="button" :disabled="unlockBusy" @click="unlockCanvas(true)">忘记口令？用主密码恢复</button>
          <p v-if="unlockError" class="dialog-err" role="alert">{{ unlockError }}</p>
        </form>
      </div>

      <NoteFullscreen v-else-if="!fsTarget" :key="`${shownCanvasTarget}:${canvasMode}`" ref="canvasRef" inline redesign :external-actions="canvasEditing" :publishing="draftPublishing"
        :note="canvasNote" :mode="canvasMode" :initial-html="canvasTarget === 'new' ? draftHtml : canvasNote?.content_html ?? ''"
        :initial-selection="canvasSelection" :reminders="remindersFor(canvasNote)" @remind="showTaskReminder(canvasNote, $event)"
        :save-image="saveImage" :attachments="canvasNote ? noteAttachments[canvasNote.id] ?? [] : []"
        :save-state="canvasNote ? noteSaveState : composerSaveState"
        @update="updateCanvas" @close="closeCanvas()" @back="closeCanvas(true)" @publish="publishDraft"
        @discard="draftHtml = ''; closeCanvas()" @edit="shownCanvasTarget && showCanvas(shownCanvasTarget, 'edit')"
        @fullscreen="shownCanvasTarget && openFullscreen(shownCanvasTarget, canvasMode, true)"
        @add-image="canvasNote ? addImageToNote(canvasNote.id) : addImageToDraft()"
        @toggle-pin="canvasNote && togglePin(canvasNote)" @toggle-star="canvasNote && toggleStar(canvasNote)"
        @toggle-archive="canvasNote && setArchived(canvasNote, !canvasNote.archived)" :copied="!!canvasNote && copied === `canvas:${canvasNote.id}`" @copy="canvasNote && copyNote(canvasNote, 'canvas')" @copy-markdown="canvasNote && copyNoteMarkdown(canvasNote)"
        @export="canvasNote && exportNote(canvasNote, $event)"
        @encrypt="canvasNote && requestEncrypt(canvasNote.id)" @relock="canvasNote && relockNote(canvasNote.id)"
        @remove-lock="canvasNote && requestRemoveLock(canvasNote.id)" @delete="canvasNote && doDeleteNote(canvasNote)"
        @remove-attachment="canvasNote && deleteAttachment(canvasNote.id, $event)" @tag-click="toggleTagFilter($event)"
      />
    </section>

    <aside v-if="railVisible" ref="railEl" class="rail" :class="{ overlay: railOverlay }">
      <div v-if="!workspaceLayout" class="rail-title rail-heading">
        <span>视图</span>
        <div v-if="!workspaceLayout" class="rail-heading-actions">
          <button class="ib" :class="{ on: noteRailPinned }" type="button" :title="noteRailPinned ? '取消固定侧栏' : '固定侧栏'" :aria-label="noteRailPinned ? '取消固定侧栏' : '固定侧栏'" :aria-pressed="noteRailPinned" @click="noteRailPinned = !noteRailPinned">
            <AppIcon :name="noteRailPinned ? 'unpin' : 'pin'" :size="16" />
          </button>
          <button v-if="railOverlay && isWebRuntime()" class="ib" type="button" aria-label="关闭小记筛选" @click="closeRail"><AppIcon name="x" :size="16" /></button>
        </div>
      </div>
      <button
        v-for="v in VIEWS"
        :key="v.key"
        class="rail-item"
        :class="{ active: noteView === v.key, 'directory-link': workspaceLayout }"
        type="button"
        :aria-pressed="noteView === v.key"
        @click="selectView(v.key)"
      >
        <AppIcon :name="v.icon" :size="16" />
        <span class="nm">{{ v.label }}</span>
        <span class="tab-count">{{ viewCounts[v.key] }}</span>
      </button>

      <div v-if="!workspaceLayout" class="rail-sep"></div>
      <div class="rail-title" :class="{ 'directory-section-heading': workspaceLayout }"><span>标签</span><span v-if="workspaceLayout" class="directory-count">{{ tagCounts.length }}</span><template v-else> · {{ tagCounts.length }}</template></div>
      <button
        v-for="[tag, count] in tagCounts"
        :key="tag"
        class="rail-item"
        :class="{ active: activeTags.has(tag), 'directory-link': workspaceLayout }"
        type="button"
        :aria-pressed="activeTags.has(tag)"
        @click="toggleTagFilter(tag)"
      >
        <AppIcon v-if="workspaceLayout" name="tag" :size="16" />
        <span class="nm">{{ workspaceLayout ? tag : `#${tag}` }}</span>
        <span class="tab-count">{{ count }}</span>
      </button>
      <div v-if="!tagCounts.length" class="rail-empty">还没有标签</div>

      <!-- 红字只留给真清得掉的关键词/标签；切视图是轨道自己的事，不该长得像删东西 -->
      <template v-if="hasQueryFilter">
        <div v-if="!workspaceLayout" class="rail-sep"></div>
        <button class="rail-item danger" :class="{ 'directory-link directory-reset': workspaceLayout }" type="button" @click="clearFilters">
          <AppIcon name="x" :size="16" />
          <span class="nm">清空筛选</span>
        </button>
      </template>

      <div class="rail-foot">{{ railSummary }}</div>
    </aside>

    <NoteBatchDock
      v-if="isBatchMode && !fsTarget"
      :workspace-layout="workspaceLayout"
      :web-runtime="isWebRuntime()"
      :selected-count="selectedNoteIds.size"
      :hidden-selected="hiddenSelectedNotes"
      :has-selection="hasNoteSelection"
      :filtered-count="filteredNotes.length"
      :has-active-filters="hasActiveFilters"
      :is-archived-view="isArchivedView"
      :is-merging="isMergingNotes"
      :export-busy="!!exportRequest"
      :export-all-count="exportAllCount"
      @select-all="selectAllNotes"
      @clear-selection="clearSelection"
      @export-selected="exportNotes([...selectedNoteIds], `已选 ${selectedNoteIds.size} 条笔记`, undefined, hiddenSelectedNotes)"
      @export-all="exportAll"
      @merge="mergeSelectedNotes"
      @set-archived="batchSetArchived"
      @set-pinned="batchSetPinned"
      @set-starred="batchSetStarred"
      @delete="batchDelete"
      @done="exitNoteBatch"
    />

    <Teleport :to="workspaceSurfaceTarget" :disabled="!workspaceLayout || !pageActive" defer>
    <NoteFullscreen
      v-if="fsTarget && !fsAccessLost"
      :key="`${fsTarget}:${fsMode}`"
      ref="fsRef"
      :redesign="workspaceLayout" :publishing="draftPublishing"
      :note="fsNote"
      :initial-selection="fullscreenSelection" :reminders="remindersFor(fsNote)" @remind="showTaskReminder(fsNote, $event)"
      :mode="fsMode"
      :save-image="saveImage"
      :initial-html="fsTarget === 'new' ? draftHtml : fsNote?.content_html ?? ''"
      :attachments="fsNote ? noteAttachments[fsNote.id] ?? [] : []"
      :save-state="fsNote ? noteSaveState : composerSaveState"
      @update="onFsUpdate"
      @close="closeFullscreen"
      @back="closeFullscreen"
      @fullscreen="closeFullscreen"
      @done="finishFullscreenEdit"
      @discard="discardFullscreen"
      @publish="publishDraft"
      @edit="fsMode = 'edit'"
      @add-image="fsNote ? addImageToNote(fsNote.id) : addImageToDraft()"
      @toggle-pin="fsNote && togglePin(fsNote)"
      @toggle-star="fsNote && toggleStar(fsNote)"
      @toggle-archive="fsNote && setArchived(fsNote, !fsNote.archived)"
      :copied="!!fsNote && copied === `full:${fsNote.id}`"
      @copy="fsNote && copyNote(fsNote, 'full')"
      @copy-markdown="fsNote && copyNoteMarkdown(fsNote)"
      @export="fsNote && exportNote(fsNote, $event)"
      @encrypt="fsNote && requestEncrypt(fsNote.id)"
      @relock="fsNote && relockNote(fsNote.id)"
      @remove-lock="fsNote && requestRemoveLock(fsNote.id)"
      @delete="fsNote && doDeleteNote(fsNote)"
      @remove-attachment="fsNote && deleteAttachment(fsNote.id, $event)"
      @tag-click="filterFullscreenTag"
    />
    </Teleport>
    <NoteTasksDialog v-if="tasksOpen && pageActive" :reminders="remindersByNote"
      @close="tasksOpen = false" @locate="openNoteRecord" />
    <NoteReminderDialog
      v-if="remindersOpen || editReminder"
      :edit="editReminder" :rows="reminderRows" :loading="reminderLoading" :busy="reminderBusy" :error="reminderError"
      @close="closeReminderDialog" @refresh="reminderError = ''; refreshReminders(true)"
      @save="saveReminder" @remove="removeReminder" @complete="completeReminder" @locate="locateReminder"
    />

    <NoteExportController v-if="exportRequest" :ids="exportRequest.ids" :format="exportRequest.format" :scope-label="exportRequest.scopeLabel" :hidden="exportRequest.hidden" @close="exportRequest = null" />

    <NoteLockDialog
      v-if="keyDialog"
      :mode="keyDialog.mode"
      @close="keyDialog = null"
      @done="onKeyDialogDone"
    />
  </div>
</template>

<style scoped>
.notes-page.notes-split { display: grid; grid-template-columns: var(--split-list-width, 280px) minmax(0, 1fr); --memo-max-h: 46px; }
.notes-list-pane { display: flex; flex: 1; flex-direction: column; min-width: 0; min-height: 0; }
.notes-split .split-l { border-right: 1px solid var(--border); }
.notes-split.notes-first-use .split-l { grid-column: 1 / -1; border-right: 0; }
.notes-first-use .stream-inner { min-height: 100%; display: flex; flex-direction: column; }
.notes-first-use .module-empty-state { flex: 1 0 auto; }
.notes-split .stream { min-height: 0; overflow-anchor: none; isolation: isolate; }
:global(.codex-layout .workspace-main .notes-split .stream-inner) { padding: 0 0 16px; }
.notes-split .slip-stream { gap: 0; margin: 0; padding: 0; }
.notes-split .slip-section { margin: 0; }
.note-list-filters {
  display: flex; flex: 0 0 var(--list-filter-height); align-items: center; gap: 6px; box-sizing: border-box;
  padding: 0 12px; background: var(--stage-bg); border-bottom: 1px solid var(--border);
}
.note-list-filters button { min-width: 0; margin: 0; min-height: var(--list-filter-control); white-space: nowrap; }
.note-filter-tail { margin-inline-start: auto; font-family: var(--font-ui); font-size: var(--text-xs); font-variant-numeric: tabular-nums; color: var(--text-3); }
.notes-canvas { min-width: 0; min-height: 0; display: flex; flex-direction: column; }
.notes-canvas-empty, .notes-unlock-form { flex: 1; min-height: 0; display: flex; flex-direction: column; justify-content: center; align-items: center; gap: 12px; padding: 16px; color: var(--text-muted); text-align: center; }
.notes-canvas-empty h2 { margin: 0; font-size: 18px; font-weight: 600; color: var(--text); }
.notes-locked-view { flex: 1; display: flex; flex-direction: column; min-width: 0; }
.notes-lock-head { min-height: 48px; display: flex; align-items: center; gap: 8px; padding: 8px 16px; border-bottom: 1px solid var(--border-subtle); }
.notes-lock-head strong { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.notes-lock-head button { white-space: nowrap; }
.notes-lock-mark, .notes-lock-time { font-size: var(--text-xs); color: var(--text-muted); }
.notes-unlock-hint { margin: 0; }
.note-unlock-actions { display: flex; gap: 6px; max-width: 100%; }
.note-unlock-actions input { min-width: 0; width: 220px; }
.note-unlock-actions button { white-space: nowrap; }
@media (max-width: 760px) {
  .notes-page.notes-split { display: flex; }
  .notes-split .split-l { border-right: 0; }
  .notes-split:not(.notes-has-detail) .notes-canvas, .notes-split.notes-has-detail .split-l { display: none; }
  .notes-canvas { flex: 1; }
  :global(.workspace-main:has(.notes-split.notes-has-detail) .workspace-head) { display: none; }
}

.notes-page {
  flex: 1;
  display: flex;
  min-height: 0;
  overflow: hidden;
  position: relative;
  /* 便签流：舒适阅读高度预算，自然展示 7-8 行正文，长篇才淡出截断 */
  --memo-max-h: 180px;
}
.rail-heading { display: flex; align-items: center; justify-content: space-between; }
.rail-heading-actions { display: flex; align-items: center; gap: var(--space-1); }

/* Featherlight 轻羽胶囊式视图工作栏 */
.notes-workbar {
  display: flex;
  align-items: center;
  gap: 3px;
  min-width: 0;
  height: 28px;
  min-height: 28px;
  margin: 0;
  border-bottom: 0;
}
.notes-workbar .workspace-workbar-tabs {
  display: flex;
  align-items: center;
  gap: 3px;
  flex: 0 0 auto;
}
.notes-workbar .wb-tab::after {
  display: none !important;
}
.pill-tab {
  border: none;
  background: transparent;
  height: 28px;
  padding: 5px 10px;
  border-radius: 7px;
  font-size: 13px;
  font-weight: 400;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 140ms var(--ease-out, ease), color 140ms var(--ease-out, ease);
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
}
.pill-tab:hover {
  color: var(--text);
  background: var(--bg-hover, rgba(15, 23, 42, 0.042));
}
:global(:root[data-base="dark"]) .pill-tab:hover {
  background: var(--bg-hover, rgba(255, 255, 255, 0.05));
}
.pill-tab.active {
  background: var(--bg-sunken, rgba(15, 23, 42, 0.042));
  color: var(--text);
  font-weight: 500;
  box-shadow: none;
}
:global(:root[data-base="dark"]) .pill-tab.active {
  background: var(--bg-sunken, rgba(255, 255, 255, 0.045));
  box-shadow: none;
}
.pill-tag-count {
  font-size: 11px;
  color: var(--text-faint);
  font-variant-numeric: tabular-nums;
}
.pill-tab.active .pill-tag-count {
  color: var(--text-muted);
}
.notes-workbar .wb-divider {
  width: 1px;
  height: 12px;
  margin: 0 2px;
  background: rgba(0, 0, 0, 0.08);
  flex-shrink: 0;
}
:global(:root[data-base="dark"]) .notes-workbar .wb-divider {
  background: rgba(255, 255, 255, 0.1);
}

.stream {
  flex: 1;
  min-width: 0;
  overflow-y: auto;
  scrollbar-gutter: stable;
  overflow-x: hidden;

}
/* 一行一张：正常窗口铺满，宽窗跟壳层同一条阅读列（--workspace-content-max），
   非工作台布局（Web / 手机）退回 --stream-max。
   顶部不留内边距：首行是吸顶的 .page-bar，呼吸在它自己栏内出。
   工具栏、书写框与小记共用居中阅读列，窄窗口保留最小内距。 */
.stream-inner {
  width: 100%;
  max-width: 960px;
  margin: 0 auto;
  padding: 0 var(--page-gutter) 22px;
}
/* 96px 净空只服务批选底栏；没开批选时不留死白 */
.notes-page:has(.batch-dock) .stream-inner { padding-bottom: var(--dock-clearance); }
/* 书写框与吸顶栏拉开一档间距（列表页首行同款） */
.stream-inner .composer { margin-top: var(--space-2); }
/* 工作台布局里首行不再是吸顶栏，视图页签已经并进页头，正文上面只剩页头那 12px 呼吸；
   再叠一档就成了第二条空带，所以这一档让给页头。 */
.workspace-main .stream-inner .composer { margin-top: 0; }

/* 「标签」面板：保持打开以支持连续多选，搜索与选中状态都在面板内完成。 */
.tag-pop { width: 100%; min-width: 0; display: flex; flex-direction: column; gap: var(--space-1); }
.tag-pop .search-box.tag-pop-search { display: flex; width: 100%; max-width: 100%; min-width: 0; align-items: center; gap: 6px; height: 30px; padding: 0 8px; }
.tag-pop-search input { flex: 1; min-width: 0; border: 0; background: none; padding: 0; outline: none; font: inherit; font-size: var(--text-sm); color: var(--text); }
.tag-pop-list { max-height: 220px; overflow-y: auto; scrollbar-gutter: stable; scrollbar-width: thin; }
.tag-pop-list .pop-item { display: flex; align-items: center; gap: 8px; }
.tag-pop-list .pop-item :deep(svg) { flex-shrink: 0; }
.tag-pop-list .pop-item.on { background: var(--accent-soft); color: var(--text-brand); font-weight: 600; }
.tag-pop-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tag-pop-count { flex-shrink: 0; color: var(--text-muted); font-size: var(--text-xs); font-variant-numeric: tabular-nums; }
.tag-pop-empty { padding: var(--space-2) 8px; color: var(--text-muted); font-size: var(--text-sm); text-align: center; }

/* ---------- 顶部工具条：吃 global.css 的 .page-bar 骨架（64px 吸顶画布），
   本页只有一处与全宽页不同：搜索框随流伸缩（上限 320）。
   栏内没有撑满剩余空间的左组，动作键得自己认领，否则全贴在搜索框右边、右端空一片 ---------- */
.page-bar .search-box { flex: 1; min-width: 80px; max-width: var(--page-search-max, 320px); }
/* 右段动作键之间的分组线收成分居的短细线——通高的竖线在 54px 页栏里像表格线。
   margin 归零：.page-bar 本身已有 8px gap，global 那条又自带 4px，两侧各叠成 12px，
   分组线两侧净距 25px、邻钮之间只有 8px，读起来像断成了两截。 */
.page-bar .bar-div { align-self: center; height: 16px; opacity: 0.55; margin: 0; }

/* ---------- 归档视图上下文条：一句话交代「这里的东西为什么不在全部里」+ 一次性恢复 ---------- */
.archive-bar {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-height: 38px;
  flex-wrap: wrap;
  row-gap: 4px;
  margin-bottom: var(--space-2);
  padding: 6px var(--space-3);
  background: var(--sunken);
  border: 1px solid var(--border);
  border-radius: var(--radius-card);
  font-size: var(--text-sm);
  color: var(--text-secondary);
}
.archive-bar .ab-lead b { font-weight: 600; color: var(--text); }
.archive-bar .ab-sub { font-size: var(--text-xs); color: var(--text-muted); }
.archive-bar .ab-sp { flex: 1; }
.archive-bar .ab-btn {
  height: 26px;
  padding: 0 10px;
  display: flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
  font-size: var(--text-xs);
  color: var(--text-secondary);
  background: transparent;
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  transition: all var(--transition-fast);
}
.archive-bar .ab-btn:hover:not(:disabled) { background: rgba(0, 0, 0, 0.05); color: var(--text); }
:global(:root[data-base="dark"]) .archive-bar .ab-btn:hover:not(:disabled) { background: rgba(255, 255, 255, 0.08); }
.archive-bar .ab-btn:disabled { color: var(--text-faint); }

/* ---------- 便签流：轻盈舒适单列连续流 (无界通透、告别拉伸变形) ---------- */
.slip-section {
  width: 100%;
}
.slip-stream {
  display: flex;
  flex-direction: column;
  gap: 16px;
  width: 100%;
  margin-top: 10px;
  padding-bottom: 8px;
}
.slip-stream .memo-skeleton {
  width: 100%;
}
/* 分组小标 */
.slip-label {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 22px;
  margin-top: 8px;
  margin-bottom: 0;
  padding-left: 2px;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-muted);
  letter-spacing: normal;
}
.slip-label.unpinned-label {
  margin-top: 16px;
  color: var(--text-muted);
}
.slip-label :deep(svg) { color: var(--accent); flex: 0 0 auto; }
.slip-label-count {
  font-weight: 400;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
  background: var(--bg-sunken, var(--fill));
  padding: 1px 6px;
  border-radius: 999px;
  font-size: 11px;
}
/* 空态里的动作：比书写条主钮小一档，和说明句同一条中轴 */
.empty-action {
  height: 30px;
  margin-top: var(--space-4);
  padding: 0 var(--space-4);
  font-size: var(--text-sm);
}

.memo-skeleton {
  background: var(--bg-surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-card);
  padding: var(--space-3) var(--space-4);
  animation: skeleton-pulse 1.5s ease-in-out infinite;
}
.sl { display: block; height: 12px; border-radius: 4px; background: var(--hover); }
.sl-1 { width: 72%; }
.sl-2 { width: 94%; margin-top: var(--space-2); }
.sl-3 { width: 40%; margin-top: var(--space-3); }

/* ---------- 右窄栏：纯导航，不是书写面 ---------- */
.rail {
  width: var(--rail-w);
  flex-shrink: 0;
  border-left: 1px solid var(--border-navigation);
  background: var(--bg-sidebar);
  overflow-y: auto;
  scrollbar-gutter: stable;
  padding: var(--space-4) var(--space-2) var(--space-4);
  display: flex;
  flex-direction: column;
}
.rail-title {
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--text-nav-label);
  letter-spacing: 0.02em;
  padding: 0 var(--space-2) var(--space-2);
}
.rail-item {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  height: 34px;
  padding: 0 var(--space-2);
  border: none;
  background: transparent;
  border-radius: var(--radius);
  font-size: var(--text-base);
  color: var(--text-secondary);
  cursor: pointer;
  transition: all var(--transition);
  text-align: left;
  font-family: inherit;
  flex-shrink: 0;
}
.rail-item:hover { background: var(--sidebar-hover); color: var(--text); }
/* 右栏激活态比左导航更安静：吃 chrome hover 灰、正文色、加粗，不染主色
   （左导航才是主色淡染行；两栏同为「选中」但层级不同，见 mock .rail-right a.on） */
.rail-item.active { background: var(--hover-chrome); color: var(--text); font-weight: 600; }
.rail-item.danger { color: var(--danger); }
.rail-item.danger:hover { background: var(--danger-soft); }
.rail-item .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

/* 窄窗口下侧栏浮在流的上方，而不是把书写流挤扁。
   通高从内容顶开始：与宽窗的停靠态同一口径，搜索行让到侧栏左沿（见 .rail-over .page-bar），
   「展开侧栏」那颗钮不会被盖住，开了关得掉 */
.rail.overlay {
  background: var(--bg-nav-overlay);
  background-attachment: var(--nav-overlay-background-attachment);
  position: absolute;
  top: 0;
  right: 0;
  bottom: 0;
  z-index: 40;
  box-shadow: var(--shadow-pop);
  border-left: 1px solid var(--border-navigation);
}
/* .page-bar 的右沿本来停在 .stream-inner 的内距处，侧栏左沿比它再往左 var(--page-gutter) */
.notes-page.rail-over .page-bar { padding-right: calc(var(--rail-w) - var(--page-gutter)); }
.rail-sep { height: 1px; flex-shrink: 0; background: var(--border); margin: var(--space-3) var(--space-2); }
.rail-empty { font-size: var(--text-sm); color: var(--text-nav-label); padding: 0 var(--space-2); }
.rail .tab-count { font-size: var(--text-xs); margin-left: 0; }

/* 全库摘要压在侧栏末位：上面的列表再短它也守着底，读的是这一栏的口径 */
.rail-foot {
  flex-shrink: 0;
  margin-top: auto;
  border-top: 1px solid var(--border);
  padding: var(--space-3) var(--space-2) 0;
  font-size: var(--text-xs);
  line-height: 1.5;
  color: var(--text-muted);
}

/* ---------- 批量底栏的骨架在 global.css，条目页共用同一套 ---------- */
.notes-page.notes-split {
  --note-mono: var(--font-mono);
  grid-template-rows: minmax(0, 1fr);
  grid-template-columns: var(--split-list-width, 280px) minmax(0, 1fr);
}
.notes-page.notes-split:has(.note-archive-banner) { grid-template-rows: auto minmax(0, 1fr); }
.notes-split .split-l { background: var(--stage-bg); }
.notes-split .stream { scrollbar-gutter: auto; padding-block: 0; }
.notes-split .slip-stream { gap: 0; margin-top: 0; padding: 0; }
.notes-split .slip-stream :deep(.memo.note-list-row) {
  display: block; min-height: 50px; padding: 10px 14px;
  border: 0; border-bottom: 1px solid var(--border-subtle, var(--border)); border-radius: 0;
  box-shadow: none; background: transparent; scroll-margin-block: 4px;
  transition: background-color 120ms ease;
}
.notes-split .slip-stream :deep(.memo.note-list-row.batchable) { padding-inline-start: 36px; }
.notes-split .slip-stream :deep(.memo.note-list-row:is(.note-current,.is-sel)) {
  background: var(--selected-bg);
  box-shadow: inset 2px 0 0 var(--accent);
}
.notes-split .slip-stream :deep(.memo.note-list-row:focus-visible) { outline: 2px solid var(--accent); outline-offset: -2px; }
.notes-split .slip-stream :deep(.memo.note-list-row:hover:not(.note-current):not(.is-sel)) { background: var(--hover-bg); }
.note-list-filters {
  display: flex; align-items: center; gap: 6px; padding: 8px 12px;
  border-bottom: 1px solid var(--border-subtle, var(--border));
}
.note-list-filters .btn-secondary {
  display: inline-flex; align-items: center; gap: 5px; height: 26px; padding: 0 9px; border-radius: 7px;
  background: var(--surface); border: 1px solid var(--border); font-size: var(--text-xs); color: var(--text-2);
  transition: border-color 140ms ease, background-color 140ms ease, color 140ms ease;
}
.note-list-filters .btn-secondary:hover { border-color: var(--border-hi, var(--border)); color: var(--text); }
.note-list-filters .btn-secondary:has(.on) { border-color: var(--accent-border); background: var(--accent-soft); color: var(--text-brand); }
.note-list-filters .btn-secondary span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.note-list-filters .btn-secondary svg, .note-filter-tail { flex: none; }
.note-list-filters .note-tasks-btn { flex: none; }
.note-list-filters .note-sort-btn { margin-inline-start: auto; }
@media (min-width: 761px) and (max-width: 1000px) {
  .note-list-filters { padding-inline: 8px; gap: 4px; }
  .note-list-filters .btn-secondary { padding-inline: 6px; gap: 3px; }
  .note-list-filters .note-tasks-btn svg { display: none; }
}
.note-filter-tail { white-space: nowrap; }
.tag-pop-list { max-height: 190px; display: flex; flex-direction: column; gap: 2px; }
.tag-pop-list .pop-item { flex: none; }

:global(.codex-layout .workspace-main:has(.notes-split) #workspace-page-toolbar) { padding: 6px 18px; }
:global(.codex-layout .workspace-main:has(.notes-split) .workspace-page-identity) { margin-inline-end: 10px; }
:global(#workspace-page-toolbar > .page-bar.notes-stage-tools) {
  height: auto; min-height: var(--workspace-button-height, 28px); justify-content: space-between; gap: 8px;
}
:global(#workspace-page-toolbar .page-bar.notes-stage-tools > .notes-segments:first-child) { margin-left: 0; }
.notes-segments, .notes-stage-actions { display: flex; min-width: 0; align-items: center; }
.notes-segments { flex: none; gap: 2px; padding: 2px; border-radius: var(--radius-md); background: var(--seg-bg); }
.notes-segments button {
  display: inline-flex; align-items: center; gap: 3px; height: 24px; padding: 0 9px;
  border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--text-2); font-size: var(--text-xs); white-space: nowrap; cursor: pointer;
  transition: background-color 140ms ease, color 140ms ease;
}
.notes-segments button:hover:not(.active) { color: var(--text-1); }
.notes-segments button.active { color: var(--text-1); background: var(--surface-2); font-weight: var(--weight-semibold); box-shadow: var(--rim); }
.notes-segments button span { font-variant-numeric: tabular-nums; }
.notes-stage-actions { gap: 8px; margin-inline-start: auto; }
.notes-stage-actions .bar-btn, .notes-stage-actions .note-stage-primary, .notes-split .note-create {
  display: inline-flex; align-items: center; gap: 5px; min-height: var(--workspace-button-height, 28px); height: var(--workspace-button-height, 28px);
  padding: 0 10px; border-radius: var(--radius-sm); white-space: nowrap; font-size: var(--text-xs); flex: none;
}
.notes-stage-actions .bar-btn,
.notes-stage-actions :deep(.bar-btn.more) {
  width: auto; background: var(--surface); border: 1px solid var(--border); color: var(--text-2);
}
.notes-stage-actions .bar-btn.note-stage-icon,
.notes-stage-actions :deep(.bar-btn.more) {
  width: var(--workspace-button-height, 28px); min-width: var(--workspace-button-height, 28px);
  height: var(--workspace-button-height, 28px); min-height: var(--workspace-button-height, 28px);
  justify-content: center; padding: 0; border-radius: var(--radius-sm);
}
.notes-stage-actions .bar-btn.note-create-tpl:hover,
.notes-stage-actions .bar-btn.note-domain:hover { border-color: var(--border-hi, var(--border)); color: var(--text); }
.template-pop-item {
  display: flex; flex-direction: column; align-items: flex-start; gap: 2px;
  width: 100%; padding: 7px 10px; border: 0; border-radius: 7px;
  background: transparent; text-align: left; cursor: pointer;
}
.template-pop-item:hover { background: var(--hover-bg); }
.template-pop-item strong { font-size: 12.5px; font-weight: 600; color: var(--text); }
.template-pop-item span { font-size: 11px; color: var(--text-muted); }
.notes-stage-actions .note-stage-primary,
.notes-split .note-create { padding: 0 12px; color: var(--btn-primary-text); background: var(--btn-primary-bg); }
.notes-stage-actions .note-stage-primary:hover:not(:disabled),
.notes-split .note-create:hover { background: var(--bg-workspace-primary-hover); }
.notes-stage-actions .note-stage-primary:disabled { opacity: 0.45; cursor: not-allowed; }

.notes-split .note-archive-banner {
  grid-column: 1 / -1; justify-content: space-between; margin: 0; padding: 8px 16px;
  border: 0; border-bottom: 1px solid var(--border); border-radius: 0; background: var(--head-bg); font-size: 12px;
}
.note-archive-banner .ab-btn { height: 22px; border-radius: 6px; }
.note-draft-row {
  padding: 11px 12px; border-left: 2px solid var(--accent); border-bottom: 1px solid var(--border);
  background: var(--selected-bg); font-size: 13px; color: var(--accent);
}
.note-draft-row div { display: flex; align-items: center; gap: 6px; }
.note-draft-row strong { min-width: 0; font-weight: 600; }
.note-draft-row :is(strong, p) { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.note-draft-row div span { flex: none; padding: 1px 6px; background: var(--accent-soft); border-radius: var(--radius-xs); font-size: var(--text-xs); }
.note-draft-row p { margin: 3px 0 0; font-size: var(--text-xs); color: var(--text-3); }
.note-draft-row small { display: block; margin-top: 6px; font: var(--text-xs) var(--note-mono); color: var(--text-3); }
.canvas-actions { display: flex; flex-wrap: wrap; justify-content: center; gap: 10px; margin-top: 8px; }
.canvas-actions button { min-height: 34px; padding-inline: 14px; border-radius: 8px; font-size: var(--text-sm); }
.notes-locked-view { min-height: 0; overflow-y: auto; }
.notes-locked-view .notes-lock-head {
  min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 4px 8px;
  padding: 18px 28px 0; border: 0;
}
.notes-lock-head strong { grid-row: 2; grid-column: 1 / -1; padding-block: 2px 4px; font-size: var(--text-xl); font-weight: var(--weight-semibold); letter-spacing: -.02em; }
.lock-desktop-meta { display: flex; align-items: center; gap: 8px; font: var(--text-xs) var(--note-mono); color: var(--text-3); }
.lock-desktop-meta span {
  display: inline-flex; align-items: center; height: 20px; padding-inline: 7px; border-radius: 5px;
  background: var(--accent-soft); color: var(--accent);
}
.notes-lock-head .lock-mobile-back { display: none; }
.notes-lock-head .lock-desktop-close {
  width: auto; height: 24px; min-height: 24px; padding: 0 8px; border-radius: 6px;
  background: var(--surface); border: 1px solid var(--border); color: var(--text-2);
}
.notes-unlock-form { gap: 12px; padding: 0 28px 54px; font-size: 12px; }
.notes-unlock-hint { display: flex; align-items: center; gap: 6px; font-size: 13px; color: var(--text-3); }
.note-unlock-actions { width: min(300px, 90%); align-items: center; }
.note-unlock-actions input, .note-unlock-actions button { height: 30px; min-height: 30px; }
.note-unlock-actions input {
  flex: 1; width: 0; padding: 0 9px; border-radius: 6px;
  background: var(--input-bg); border: 1px solid var(--border); color: var(--text); font-size: 12px; outline: none; box-shadow: none;
}
.note-unlock-actions input::placeholder { color: var(--text-muted); }
.note-unlock-actions input:focus { border-color: var(--accent); box-shadow: var(--focus-ring); }
.note-unlock-actions.note-passphrase-setup { flex-direction: column; }
.note-passphrase-setup input { flex: none; width: 100%; }
.note-unlock-actions .note-unlock-submit {
  flex: none; padding: 0 14px; margin-inline: auto; border-radius: 6px; font-size: 12px;
}
.note-unlock-recovery {
  height: 22px; padding: 0 7px; border: 0; border-radius: 5px;
  background: transparent; color: var(--text-3); font-size: 12px;
}
.note-unlock-recovery:hover:not(:disabled) { background: var(--hover-bg); color: var(--text-1); }

.notes-split .note-batch-dock {
  position: absolute; left: 50%; bottom: 14px; z-index: 15; width: max-content;
  max-width: calc(100% - 16px); justify-content: center; flex-wrap: wrap;
}
.note-batch-dock .dock-hint { display: none; }
.note-batch-dock .dock-count { color: var(--text-1); }
.note-batch-dock .dock-btn { border: 1px solid var(--border); background: var(--surface); }
.note-batch-dock .dock-btn:not(:disabled) { cursor: pointer; }
.note-batch-dock .dock-btn.danger { background: var(--danger-bg); }
.note-batch-dock .dock-btn.dock-done { background: var(--btn-primary-bg); color: var(--btn-primary-text); }
.notes-page.notes-split:has(.batch-dock) .stream-inner { padding-bottom: var(--dock-clearance, 96px); }

@media (max-width: 760px) {
  :global(.codex-layout .workspace-main:has(.notes-split) #workspace-page-toolbar) {
    display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 8px 12px; padding: 0 14px;
  }
  :global(.codex-layout .workspace-main:has(.notes-split) .workspace-head) { padding-block: 12px 10px; }
  :global(.codex-layout .workspace-main:has(.notes-split) .workspace-page-identity) { margin: 0; min-height: 28px; flex-basis: 100%; }
  :global(.codex-layout .workspace-main:has(.notes-split) .workspace-page-title) { font-size: var(--text-xl); font-weight: 700; }
  :global(#workspace-page-toolbar > .page-bar.notes-stage-tools) { display: contents; }
  .notes-segments { justify-self: end; max-width: 100%; overflow-x: auto; scrollbar-width: none; }
  .notes-stage-actions { grid-column: 1 / -1; width: 100%; gap: 6px; flex-wrap: wrap; }

  .notes-stage-actions .bar-btn, .notes-split .note-create { height: var(--workspace-button-height, 40px); min-height: var(--workspace-button-height, 40px); border-radius: var(--radius-md); }
  .notes-page.notes-split { flex-direction: column; }
  .notes-split.notes-has-detail .note-archive-banner { display: none; }
  .notes-split .slip-stream :deep(.memo.note-list-row) { padding-block: max(9px, calc(var(--list-row-padding) - 2px)); }
  .notes-locked-view .notes-lock-head {
    grid-template-columns: minmax(72px, 1fr) minmax(0, 2fr) minmax(72px, 1fr);
    min-height: 48px; padding: 0 14px; border-bottom: 1px solid var(--border);
  }
  .notes-lock-head strong { grid-row: 1; grid-column: 2; padding: 0; text-align: center; font-size: 14px; }
  .notes-unlock-form { padding-inline: 14px; }
  .notes-lock-head .lock-mobile-back {
    display: block; text-align: left; padding: 0; color: var(--accent); border: 0; background: none;
  }
  .notes-lock-head :is(.lock-desktop-meta, .lock-desktop-close) { display: none; }
  .notes-split .note-batch-dock { gap: 4px; padding: 6px 8px; }
  .note-batch-dock .dock-btn { padding-inline: 6px; }
  .note-batch-dock :is(.dock-btn svg, .dock-sep) { display: none; }
}
</style>
