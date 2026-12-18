<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { usePageActive } from '../../composables/usePageActive'
import { NoteEditor } from './asyncNoteEditor'
import NoteToolbar from './NoteToolbar.vue'
import { toggleNoteTask } from '../../utils/toggleNoteTask'
import NoteAttachments from './NoteAttachments.vue'
import NoteMoreMenu from './NoteMoreMenu.vue'
import AppIcon from '../shared/AppIcon.vue'
import { htmlToText, formatAbsTime, formatRelativeTime, stripTagsFromHtml } from '../../utils/format'
import { noteDisplay } from '../../utils/noteDisplay'
import { noteKind } from '../../utils/noteKind'
import { sanitizeNoteHtml } from '../../utils/sanitizeNoteHtml'
import { collectAttachmentNames, resolveAssetHtml, unreferencedAttachments, type SaveImage } from '../../services/attachmentSrc'
import type { Note, Attachment } from '../../types'
import { noteMeta, type NoteSaveState } from '../../stores/notes'
import { isWebRuntime } from '../../services/runtime'
import { openLinkFromClick } from '../../utils/openExternal'
import type { NoteExportFormat } from '../../utils/noteExport'
import type { NoteReminder } from '../../services/noteReminders'

const pageActive = usePageActive()
const props = withDefaults(defineProps<{
  listRow?: boolean
  reminders?: NoteReminder[]
  note: Note
  editing?: boolean
  isBatchMode?: boolean
  isSelected?: boolean
  attachments?: Attachment[]
  saveState?: NoteSaveState
  /** 加密小记在本会话是否已解锁（明文在手） */
  unlocked?: boolean
  /** 当前生效的标签筛选，用于把命中的胶囊点亮 */
  activeTags?: Set<string>
  /** 本卡渲染在归档视图里：动作排换成「取消归档」，书写类动作照旧 */
  archivedView?: boolean
  exportDisabled?: boolean
  copied?: boolean
  /** 就地编辑时把剪贴板里的图片落盘到这张小记 */
  saveImage?: SaveImage
}>(), {
  editing: false,
  isBatchMode: false,
  isSelected: false,
  attachments: () => [],
  saveState: '',
  unlocked: false,
  activeTags: () => new Set<string>(),
  archivedView: false,
  exportDisabled: false,
})

const noteReminderCount = computed(() => props.reminders?.length ?? 0)
const noteOverdueCount = computed(() => props.reminders?.filter(item => item.pendingAt !== null).length ?? 0)

const emit = defineEmits<{
  open: []
  update: [html: string]
  close: []
  fullscreen: []
  fullscreenView: []
  view: []
  encrypt: []
  unlock: []
  relock: []
  removeLock: []
  addImage: []
  togglePin: []
  toggleStar: []
  toggleArchive: []
  copy: []
  copyMarkdown: []
  delete: []
  select: []
  tagClick: [tag: string]
  removeAttachment: [attachmentId: string]
  export: [format?: NoteExportFormat]
}>()

const draft = ref(props.note.content_html)
const editorRef = ref<InstanceType<typeof NoteEditor> | null>(null)
const rootEl = ref<HTMLElement | null>(null)
const moreMenu = ref<InstanceType<typeof NoteMoreMenu> | null>(null)
const bodyEl = ref<HTMLElement | null>(null)

/** 截断容差：只藏掉这么多像素就不算截断，别为一行空隙把上限压到块边界 */
const CLAMP_TOL = 8

/**
 * 整行截断：--memo-max-h 只是预算，真正的上限取最后一个完整子块的下边界，
 * 砍在 max-height 上的半行没法靠渐隐遮罩藏掉。
 */
const applyClamp = async () => {
  await nextTick()
  const el = bodyEl.value
  if (!el || !pageActive.value || !el.clientWidth) return
  if (document.fonts?.status === 'loading') {
    await document.fonts.ready
    if (bodyEl.value !== el || !pageActive.value || !el.clientWidth) return
  }

  const style = getComputedStyle(el)
  const budget = parseFloat(style.getPropertyValue('--memo-max-h')) || Number.MAX_SAFE_INTEGER
  const lineH = parseFloat(style.lineHeight) || 23
  const kids = Array.from(el.children) as HTMLElement[]
  let cut = 0
  let cutIndex = -1
  for (let i = 0; i < kids.length; i++) {
    const bottom = kids[i].offsetTop + kids[i].offsetHeight
    if (bottom > budget + 1) break
    cut = bottom
    cutIndex = i
  }
  // 孤行标题：最后一块正好是标题、后面还有正文，收起来就剩个头贴在截断线上
  const last = kids[cutIndex]
  if (cutIndex >= 0 && cutIndex < kids.length - 1 && /^H[1-4]$/.test(last?.tagName ?? '')) {
    const prev = kids[cutIndex - 1]
    cut = prev ? prev.offsetTop + prev.offsetHeight : 0
  }
  // 首块就超预算时按整行切，至少露得出开头
  if (cut === 0) cut = Math.max(1, Math.floor(budget / lineH)) * lineH

  // 单行无标题小记的动作留位可能比正文高。整块仍在预算内时无需渐隐。
  if (el.scrollHeight > budget + 1 && el.scrollHeight > cut + CLAMP_TOL) {
    el.style.maxHeight = `${Math.round(cut)}px`
    el.dataset.clamped = ''
  } else {
    el.style.maxHeight = ''
    delete el.dataset.clamped
  }
}

const onResize = () => applyClamp()

/* 截断跟的是**容器**宽度，不是窗口宽度：收起侧栏、开合目录面板只改容器的宽，
   window 的 resize 一声不响，上一轮算出的 cut 就原样留着——
   那个数在新宽度下不再落在块边界上，正好切进某个段落的行间，最后一行只剩上半截。
   所以这里盯 bodyEl 自己的宽度：宽没变就不重算（高度是我自己改的，不能自激）。 */
let clampRo: ResizeObserver | null = null
let lastBodyWidth = -1

const observeClampWidth = (el: HTMLElement | null) => {
  clampRo?.disconnect()
  clampRo = null
  lastBodyWidth = -1
  if (!el || typeof ResizeObserver === 'undefined') return
  clampRo = new ResizeObserver((entries) => {
    const w = Math.round(entries[0]?.contentRect.width ?? 0)
    if (w === lastBodyWidth) return
    lastBodyWidth = w
    void applyClamp()
  })
  clampRo.observe(el)
}

onMounted(() => window.addEventListener('resize', onResize))
onBeforeUnmount(() => {
  window.removeEventListener('resize', onResize)
  clampRo?.disconnect()
})

// 只读正文在编辑态会整个卸掉，回来时是一个新元素，组件本身不会重新挂载
watch(bodyEl, el => { observeClampWidth(el); void applyClamp() })
watch(pageActive, visible => { if (visible) void applyClamp() })

// 就地编辑开始的那一刻才取快照：全屏层可能已把这行正文改过并落库
watch(() => props.editing, (on) => {
  if (on) draft.value = props.note.content_html
})

// 库里存的是 attachments/<名>，只显示层临时换成本机 asset URL
const bodyHtml = computed(() => resolveAssetHtml(stripTagsFromHtml(sanitizeNoteHtml(props.note.content_html))))

/** 正文已引用的图片不再进附件条；编辑中按草稿过滤，保存前就不该闪出第二个 */
const visibleAtts = computed(() =>
  unreferencedAttachments(props.editing ? draft.value : props.note.content_html, props.attachments))

watch(() => props.note.content_html, applyClamp)

const openEditor = () => emit('open')

/**
 * 只读卡片上的勾选框是真控件，点下去必须落库。
 * 改的是模型 HTML（不是页面上那个 input）：浏览器的默认勾选先 preventDefault 掉，
 * 状态一律由 content_html 重新渲染出来，否则存不上却已经亮给用户看了。
 */
const toggleTask = (e: MouseEvent, box: HTMLInputElement) => {
  e.preventDefault()
  const rendered = Array.from(bodyEl.value?.querySelectorAll('input[type="checkbox"]') ?? [])
  const index = rendered.indexOf(box)
  if (index < 0) return

  const html = toggleNoteTask(props.note.content_html, index)
  if (html !== null) emit('update', html)
}

/** 加密且明文不在手：整张卡退化成一个锁标识 */
const locked = computed(() => props.note.encrypted && !props.unlocked)

/**
 * 只有明确设置标题格式的首块才显示为标题行；普通段落、引用和自动摘要都不充当标题。
 * 列表 / 任务 / 图片等结构始终保留在正文。
 * 藏用 display:none 而非删节点：toggleTask 靠「渲染序 == 库序」对位，删了会错位。
 */
const display = computed(() => noteDisplay(locked.value ? '' : bodyHtml.value))
const promote = computed(() => display.value.hideFirstBlock)
const voiceFirst = computed(() => display.value.voiceFirst)
const titleText = computed(() => display.value.title || props.note.title || '未命名')
const edited = computed(() => props.note.updated_at - props.note.created_at > 60_000)

/**
 * 卡面按内容类型长骨架（docs/design/notes 之外的新一层）。
 * 只做派生：.memo-body 的 v-html 一棵节点都不改——toggleTask 靠「渲染序 == 库序」
 * 对位落库、applyClamp 靠顶层块边界截断、openLinkFromClick 与图片 asset URL 都挂在上面。
 * 分类结果只驱动 data-kind 上的 :deep() 造型和卡底 meta，不产生第二套正文 DOM。
 */
const kindInfo = computed(() => noteKind(locked.value ? '' : bodyHtml.value))
const kind = computed(() => kindInfo.value.kind)
const KIND_LABEL: Record<string, string> = {
  link: '链接', command: '命令', task: '待办', code: '代码', image: '图片', text: '小记',
}
const kindLabel = computed(() => KIND_LABEL[kind.value] ?? '')
/** 卡底那条 meta 轴上，只有这类内容才多给一个读数 */
const kindStat = computed(() => {
  const k = kindInfo.value
  if (k.kind === 'text') return k.chars ? `${k.chars} 字` : ''
  if (k.kind === 'task' && k.total) return `${k.done}/${k.total}`
  if (k.kind === 'link') return k.host ?? ''
  return ''
})
/** 相对时间只是扫读用的短标签，绝对时刻常驻在 title 里（未编辑的卡也要查得到） */
const timeTitle = computed(() =>
  `创建于 ${formatAbsTime(props.note.created_at)}${edited.value ? ` · 更新于 ${formatAbsTime(props.note.updated_at)}` : ''}`)

/** 摘要跳过已提升为标题的首段。 */
const rowExcerpt = computed(() => {
  if (locked.value) return '内容已加密锁定 · 点击输入笔记口令解锁'
  const fragment = new DOMParser().parseFromString(bodyHtml.value, 'text/html').body
  if (display.value.hideFirstBlock) fragment.firstElementChild?.remove()
  return htmlToText(fragment.innerHTML).replace(/\s+/g, ' ').trim()
})
const rowStats = computed(() => {
  if (locked.value) return ''
  const tasks = kindInfo.value
  const attachments = collectAttachmentNames(bodyHtml.value).length + visibleAtts.value.length
  return [
    tasks.kind === 'task' && tasks.total ? `☑ ${tasks.done}/${tasks.total}` : '',
    attachments ? `${attachments} 附件` : '',
  ].filter(Boolean).join(' · ')
})
const noteTags = computed(() => (locked.value ? [] : noteMeta(props.note).tags))

/** 卡是摘要，全文在阅读层：点正文/标题、按 Enter 都是读这条。 */
const openContextMenu = (event: MouseEvent) => {
  if (props.isBatchMode || !moreMenu.value) return
  const target = event.target
  if (target instanceof Element && target.closest('a, input, button')) return
  event.preventDefault()
  rootEl.value?.focus({ preventScroll: true })
  moreMenu.value.openMenu(event)
}

const openView = () => {
  // 阅读层关掉后把焦点交还这张卡，而不是被卸载的 DOM 节点
  rootEl.value?.focus({ preventScroll: true })
  emit('view')
}

/* 头部条不吃正文点击（时间/附件/操作按钮区），但批量态下整卡都是选择热区。 */
const onHeadClick = (e: MouseEvent) => {
  e.stopPropagation()
  if (props.isBatchMode) emit('select')
  else if (!locked.value) openView()
}

const onBodyClick = (e: MouseEvent) => {
  if (props.isBatchMode) {
    e.preventDefault()
    emit('select')
    return
  }
  if (locked.value) {
    rootEl.value?.focus({ preventScroll: true })
    emit('unlock')
    return
  }
  const box = (e.target as HTMLElement).closest<HTMLInputElement>('input[type="checkbox"]')
  if (box) {
    toggleTask(e, box)
    return
  }
  // 正文里的链接是内容不是入口：点开交给本机浏览器，别顺路把卡片切到阅读层
  if (openLinkFromClick(e)) return
  // 拖选文字是在读卡面摘要，不该被顺手推进阅读层
  const selection = window.getSelection()
  if (selection && !selection.isCollapsed) return
  openView()
}

const onKeydown = (e: KeyboardEvent) => {
  if (e.target !== e.currentTarget || (e.key !== 'Enter' && e.key !== ' ')) return
  e.preventDefault()
  if (props.isBatchMode) emit('select')
  else if (locked.value) emit('unlock')
  else openView()
}

const onUpdate = (value: string) => {
  draft.value = value
  emit('update', value)
}

const insertTag = () => editorRef.value?.insertText(' #')
const insertImage = (src: string) => editorRef.value?.insertImage(src)
const insertFile = (src: string, name: string) => editorRef.value?.insertFile(src, name)
/** 就地编辑写的就是这张卡，落盘时替编辑器把目标报上 */
const saveImageToNote = async (source: File | string) => (await props.saveImage?.(source, props.note.id)) ?? null
const canUndo = computed(() => !!editorRef.value?.canUndo)
const canRedo = computed(() => !!editorRef.value?.canRedo)

// 暴露出去的实例只剩这两个键：props 不在代理上，外面要认哪张卡只能靠 noteId
defineExpose({ insertImage, insertFile, noteId: computed(() => props.note.id) })
</script>

<template>
  <article
    v-if="!props.editing"
    ref="rootEl"
    class="memo"
    :class="{ 'note-list-row t-row': props.listRow, pinned: props.note.pinned, batchable: props.isBatchMode, 'is-sel': props.isSelected, locked, 'without-title': !display.title }"
    :data-kind="locked ? 'locked' : kind"
    tabindex="0"
    role="button"
    :aria-pressed="props.isBatchMode ? props.isSelected : undefined"
    :aria-label="props.isBatchMode ? `选择${props.listRow ? '笔记' : '小记'}：${titleText}` : locked ? `已加密${props.listRow ? '笔记' : '小记'}${props.note.title ? '：' + props.note.title : ''}（${formatRelativeTime(props.note.created_at)}，点击解锁）` : `${props.listRow ? '笔记' : '小记'}：${titleText}（Enter 阅读）`"
    @click="onBodyClick"
    @contextmenu="openContextMenu"
    @keydown="onKeydown"
  >
    <input v-if="props.listRow && props.isBatchMode" class="note-row-checkbox" type="checkbox"
      :checked="props.isSelected" :aria-label="`选择笔记：${titleText}`" @click.stop @change="emit('select')" />
    <template v-if="props.listRow">
      <div class="note-row-title">
        <AppIcon v-if="props.note.pinned" class="note-row-pin" name="pin" :size="12" title="置顶" />
        <AppIcon v-if="locked" name="lock" :size="13" />
        <strong>{{ locked ? props.note.title || '已加密笔记' : titleText }}</strong>
        <AppIcon v-if="props.note.starred" name="star" :size="12" filled />
        <time :title="timeTitle">{{ formatRelativeTime(props.note.created_at) }}</time>
      </div>
      <div class="note-row-meta">
        <p class="note-row-excerpt">{{ rowExcerpt || (rowStats ? '' : '暂无正文') }}</p>
        <div v-if="rowStats || noteReminderCount" class="note-row-indicators">
          <span v-if="noteReminderCount" class="note-reminder-counter" :data-state="noteOverdueCount ? 'due' : 'scheduled'"
            :title="noteOverdueCount ? `${noteOverdueCount} 条提醒已到期` : `${noteReminderCount} 条提醒`">
            <AppIcon name="bell" :size="12" />
            {{ noteOverdueCount ? `${noteOverdueCount} 到期` : `${noteReminderCount} 提醒` }}
          </span>
          <span v-if="rowStats">{{ rowStats }}</span>
        </div>
      </div>
    </template>
    <span v-else class="memo-check" :class="{ checked: props.isSelected }" aria-hidden="true" @click.stop="emit('select')">
      <AppIcon v-if="props.isSelected" name="check" :size="12" />
    </span>

    <div v-if="!props.listRow" class="memo-head" @click="onHeadClick">
      <div class="head-left-group">
        <span v-if="props.note.pinned" class="memo-pin" aria-hidden="true"></span>
        <span v-if="display.title" class="memo-title">{{ display.title }}</span>
      </div>
      <span v-if="!locked" class="memo-state">
        <span v-if="props.note.starred" class="state-star" title="已收藏"><AppIcon name="star" :size="12" filled /></span>
      </span>
    </div>

    <!-- hover 显形的动作排：常用五颗，其余进 ⋯（时间在排后让位，实底不吃正文） -->
    <span v-if="!props.isBatchMode" class="memo-acts" @click.stop>
      <template v-if="locked">
        <button v-if="!props.listRow" class="ib" type="button" title="解锁" aria-label="解锁" @click.stop="emit('unlock')">
          <AppIcon name="unlock" :size="14" />
        </button>
        <NoteMoreMenu v-if="props.listRow || !isWebRuntime()" ref="moreMenu" :list-row="props.listRow" sealed
          :note="props.note" :export-disabled="props.exportDisabled"
          @toggle-pin="emit('togglePin')" @toggle-star="emit('toggleStar')" @toggle-archive="emit('toggleArchive')"
          @delete="emit('delete')" @export="emit('export', $event)" @unlock="emit('unlock')" />
      </template>
      <template v-else>
        <button v-if="!props.listRow" class="ib memo-edit memo-desktop-action" type="button" title="编辑" aria-label="编辑" @click.stop="openEditor">
          <AppIcon name="edit" :size="14" />
        </button>
        <button
          v-if="!props.listRow && !props.archivedView"
          class="ib memo-desktop-action"
          type="button"
          :class="{ on: props.note.pinned }"
          :title="props.note.pinned ? '取消置顶' : '置顶'"
          :aria-label="props.note.pinned ? '取消置顶' : '置顶'"
          @click.stop="emit('togglePin')"
        >
          <AppIcon name="pin" :size="14" />
        </button>
        <button
          v-else-if="!props.listRow"
          class="ib memo-desktop-action"
          type="button"
          title="取消归档，放回「全部」"
          aria-label="取消归档"
          @click.stop="emit('toggleArchive')"
        >
          <AppIcon name="unarchive" :size="14" />
        </button>
        <button v-if="!props.listRow" class="ib" type="button" title="复制正文" aria-label="复制正文" :class="{ 'copy-confirmed': props.copied }" @click.stop="emit('copy')">
          <template v-if="props.copied">✓ 已复制</template>
          <AppIcon v-else name="copy" :size="14" />
        </button>
        <NoteMoreMenu
          ref="moreMenu"
          :note="props.note"
          :list-row="props.listRow"
          :mobile-actions="isWebRuntime()"
          :copied="props.copied"
          @copy="emit('copy')"
          @copy-markdown="emit('copyMarkdown')"
          :archived-view="props.archivedView"
          :export-disabled="props.exportDisabled"
          @toggle-pin="emit('togglePin')"
          @view="emit('fullscreenView')"
          @edit="openEditor"
          @toggle-star="emit('toggleStar')"
          @toggle-archive="emit('toggleArchive')"
          @export="emit('export', $event)"
          @encrypt="emit('encrypt')"
          @relock="emit('relock')"
          @remove-lock="emit('removeLock')"
          @delete="emit('delete')"
        />
      </template>
    </span>

    <div v-if="!props.listRow && locked" class="memo-locked" :class="{ 'has-title': props.note.title }">
      <span class="lock-disc"><AppIcon name="lock" :size="16" /></span>
      <span class="lock-meta">
        <span class="locked-title">{{ props.note.title || '已加密小记' }}</span>
        <span class="locked-hint">已加密 · 点击解锁</span>
      </span>
      <span v-if="props.note.starred" class="memo-state">
        <span class="state-star" title="已收藏"><AppIcon name="star" :size="12" filled /></span>
      </span>
      <span class="memo-time" :title="timeTitle">{{ formatRelativeTime(props.note.created_at) }}<template v-if="edited"> · 已编辑</template></span>
    </div>
    <template v-else-if="!props.listRow">
      <div
        ref="bodyEl"
        class="memo-body"
        :class="{ promoted: promote, 'voice-first': voiceFirst }"
        v-html="bodyHtml"
        @load.capture="applyClamp"
      />
    </template>

    <!-- 卡底 meta 轴 (对齐 Featherlight 原型 card-tail，左侧标签，右侧读数与时间) -->
    <div v-if="!props.listRow && !locked" class="memo-foot" @click="onHeadClick">
      <span v-if="noteTags.length" class="memo-tags">
        <button
          v-for="t in noteTags"
          :key="t"
          class="tag-pill"
          :class="{ on: props.activeTags.has(t) }"
          type="button"
          :disabled="props.isBatchMode"
          :title="props.activeTags.has(t) ? `取消按 #${t} 筛选` : `按 #${t} 筛选`"
          :aria-pressed="props.activeTags.has(t)"
          @click.stop="emit('tagClick', t)"
        >#{{ t }}</button>
      </span>
      <span class="memo-foot-sp"></span>
      <span v-if="kindLabel" class="memo-kind">{{ kindLabel }}</span>
      <span v-if="kindStat" class="memo-stat">{{ kindStat }}</span>
      <span v-if="visibleAtts.length" class="memo-att" :title="`${visibleAtts.length} 个附件`">
        <AppIcon name="clip" :size="12" />
        {{ visibleAtts.length }}
      </span>
      <span class="memo-time" :title="timeTitle">{{ formatRelativeTime(props.note.created_at) }}<template v-if="edited"> · 已编辑</template></span>
    </div>
  </article>

  <article v-else class="memo editing">
    <div class="edit-bar">
      <span class="memo-time" :title="timeTitle">{{ formatRelativeTime(props.note.created_at) }}<template v-if="edited"> · 已编辑</template></span>
      <NoteToolbar
        dense
        :show-state-actions="false"
        :note="props.note"
        :save-state="props.saveState"
        primary-label="退出编辑"
        show-history
        :can-undo="canUndo"
        :can-redo="canRedo"
        @add-image="emit('addImage')"
        @insert-tag="insertTag"
        @fullscreen="emit('fullscreen')"
        @toggle-pin="emit('togglePin')"
        @toggle-star="emit('toggleStar')"
        @delete="emit('delete')"
        @undo="editorRef?.undo()"
        @redo="editorRef?.redo()"
        @primary="emit('close')"
      />
    </div>
    <NoteEditor
      ref="editorRef"
      variant="card"
      :initial-content="draft"
      :save-image="saveImageToNote"
      placeholder="此刻的想法…"
      @update="onUpdate"
      @submit="emit('close')"
    />
    <div v-if="visibleAtts.length" class="edit-atts">
      <NoteAttachments :attachments="visibleAtts" @remove="emit('removeAttachment', $event)" />
    </div>
  </article>
</template>

<style scoped>
.note-list-row.memo:not(.editing) {
  display: block;
  position: relative;
  padding: 11px 14px;
  cursor: pointer;
}
.note-row-title, .note-row-meta { display: flex; align-items: center; gap: 5px; }
.note-row-title strong, .note-row-excerpt { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.note-row-title strong { font-size: 13.5px; line-height: 20px; font-weight: 550; letter-spacing: 0.005em; color: var(--text-1); }
.note-list-row.note-current .note-row-title strong { color: var(--text-brand); font-weight: 600; }
.note-row-title svg { flex: none; color: var(--text-3); }
.note-row-title .note-row-pin { color: var(--text-brand); }
.note-row-title time { flex: none; margin-left: auto; color: color-mix(in srgb, var(--text-3) 78%, transparent); font-size: 11.5px; font-variant-numeric: tabular-nums; }
.note-row-meta { margin-top: 3px; color: var(--text-3); font-size: 11.5px; }
.note-row-excerpt { flex: 1; margin: 0; color: var(--text-3); font-size: 12.5px; line-height: 18px; }
.note-row-indicators { display: flex; align-items: center; gap: 6px; flex: none; }
.note-row-checkbox { position: absolute; left: 12px; top: 50%; transform: translateY(-50%); margin: 0; accent-color: var(--accent); }
.note-list-row.memo .memo-acts {
  position: absolute; inset: max(5px, calc(var(--list-row-padding) - 6px)) 10px auto auto;
  background: transparent; transition: none;
}
@media (hover: hover) and (pointer: fine) {
  .memo.note-list-row:not(.batchable):is(:hover, :focus-within, :has([aria-expanded="true"])) .note-row-title time { visibility: hidden; }
  .memo.note-list-row:has([aria-expanded="true"]) .memo-acts { opacity: 1; pointer-events: auto; }
}
@media (hover: none), (pointer: coarse) {
  .memo.note-list-row:not(.batchable) .note-row-title, .memo.note-list-row:not(.batchable) .note-row-meta { padding-right: 36px; }
  .note-list-row.memo .memo-acts { opacity: 1; pointer-events: auto; inset: 50% 4px auto auto; transform: translateY(-50%); }
  .note-list-row.memo .memo-acts :deep(.note-row-more) { width: 42px; height: 44px; }
}

.memo-acts .copy-confirmed { width: auto; padding-inline: 5px; white-space: nowrap; }
.memo {
  --memo-title-color: var(--text);
  position: relative;
  background: var(--bg-card, var(--bg-surface));
  /* 实体纸片卡片：轻盈发丝边 + 物理景深投影 */
  border: 1px solid var(--border-card);
  border-radius: 10px;
  padding: 16px 20px 14px;
  box-shadow: var(--shadow-card-rest);
  container-type: inline-size;
  container-name: slip;
  transition: box-shadow 180ms var(--ease-out, ease), border-color 180ms var(--ease-out, ease), background-color 180ms var(--ease-out, ease);
  cursor: pointer;
}
/* 浅色卡片标题用柔和深灰，层次仍由字号与字重承担。 */
:global(:root[data-base="light"]) .memo {
  --memo-title-color: var(--text);
}
.memo:hover {
  box-shadow: var(--shadow-card-hover);
  border-color: var(--card-line-hover);
}
/* 置顶卡片：左侧 2.5px 强调色竖线标识 */
.memo.pinned:not(.note-list-row) {
  background: var(--bg-card, var(--bg-surface));
  border-left: 2.5px solid var(--accent);
  padding-left: 18.5px;
}
/* 置顶不再给卡面描一道强调色边：置顶已经有「置顶」分组标题说，同一列里两张不同的
   边框色只会让人以为"这张是选中的"。而且它的权重压过了 hover（两者同权、它在后），
   置顶卡反而少了悬停反馈。 */
.memo.editing { border-color: var(--accent); box-shadow: none; }
.memo:focus-visible { border-color: var(--accent); box-shadow: none; }

/* 置顶不再往卡面加任何装饰：「置顶」分组标题 + 卡内小图钉已经说清。
   文房工匠方案里的纸胶带做过两版（纯色矩形 / 两端渐隐），真机上 42×10 的淡色块
   两种底色都读成一枚不明污渍，且会压在下方的时间文字上，已删，勿再加回。 */

.memo-body {
  position: relative;
  max-height: var(--memo-max-h);
  overflow: hidden;
  font-size: 14px;
  line-height: 1.7;
  color: var(--text-secondary);
  word-break: break-word;
  cursor: pointer;
}
.memo-body :deep(p) {
  margin: 0;
  font-weight: 400;
  color: var(--text-secondary);
}
.memo-body :deep(p + p) {
  margin-top: 6px;
}
/* 截断卡：末行往下压一档渐隐，说「下面还有内容」。
   遮罩作用在文字本身（mask 而非叠一层底色渐变），纸墨两底与任何卡面令牌都不用配色；
   末端降到 8% 不透明度，让截断处更明显地淡出；只影响最后 20px 的正文。 */
.memo-body[data-clamped] {
  -webkit-mask-image: linear-gradient(to bottom, #000 calc(100% - 20px), rgba(0, 0, 0, 0.08) 100%);
  mask-image: linear-gradient(to bottom, #000 calc(100% - 20px), rgba(0, 0, 0, 0.08) 100%);
}
/* 首块已提升为标题行：正文里藏掉它避免重复。用 display:none 而非删节点，
   保住 toggleTask「渲染序 == 库序」的 checkbox 对位 */
.memo-body.promoted :deep(> :first-child) { display: none; }
/* 被藏掉的标题块的邻接段距不该把三行预算挤掉一行 */
.memo-body.promoted :deep(> :first-child + *) { margin-top: 0; }
/* 只有首段为短标题且后面跟着第二段时，才将首段升为标题字阶；单段短笔记保持舒适正文字阶，不整张大加粗 */
.memo-body.voice-first:has(> :nth-child(2)) :deep(> :first-child) {
  font-size: 15px;
  line-height: 22px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--memo-title-color);
  margin-bottom: 6px;
}

/* 加密锁标识：整张卡退化成一条封条——锁徽 + 标题/提示 + 时间，一行读完。
   时间挪进这一行：原先它自己占一条 24px 的标题行，下面再放一条 44px 的锁行，
   满宽的卡里两行都只有右端/左端各自一个元素，中间是一大片空的，读起来像卡没渲染完。
   斜纹也一并去掉：900px 宽的极淡斜纹在屏幕上更像脏印，锁徽和文案已经说明这条要口令。 */
.memo.locked { cursor: pointer; }
.memo.locked .memo-head { display: none; }
.memo-locked {
  display: flex;
  align-items: center;
  gap: var(--space-3);
  min-height: 44px;
  cursor: pointer;
  user-select: none;
}
.lock-disc {
  width: 34px;
  height: 34px;
  flex-shrink: 0;
  border-radius: var(--radius);
  background: var(--warning-soft);
  color: var(--warning);
  display: flex;
  align-items: center;
  justify-content: center;
}
/* 标题与提示纵向成一段，和普通卡「标题行 + 正文首行」同一节奏 */
.lock-meta { display: flex; flex-direction: column; gap: 2px; min-width: 0; flex: 1 1 auto; }
/* 锁着也认得出是哪条：只有真标题（h1–h3）会留明文，其余只剩提示语 */
.locked-title { color: var(--memo-title-color); font-size: var(--text-md); font-weight: 600; line-height: 24px; letter-spacing: normal; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.locked-hint { font-size: var(--text-sm); line-height: 19px; color: var(--text-muted); }
/* 没有明文标题的老条目只剩这一句，它是整张卡唯一的字，不该按副标题的 13px 排 */
.memo-locked:not(.has-title) .locked-hint { font-size: var(--text-base); color: var(--text-secondary); }
.memo-locked .memo-time { margin-left: auto; }
/* 有标题时时间落在标题那一行（普通卡的时间也在标题行）；只有提示语时跟它居中对齐 */
.memo-locked.has-title .memo-time { align-self: flex-start; margin-top: 3px; }
/* 只给正文顶层块加间距，理由同 NoteEditor：* + * 会把任务项的正文压到勾选框下面。
   4px 而不是 8：三行预算（66px）里要挤得下「标题 + 两行正文」 */
.memo-body :deep(> * + *) { margin-top: var(--space-1); }
.memo-body :deep(* + h1), .memo-body :deep(* + h2), .memo-body :deep(* + h3) { margin-top: var(--space-4); }
.memo-body :deep(h1) { font-size: var(--text-xl); font-weight: 600; letter-spacing: normal; line-height: 28px; }
.memo-body :deep(h2) { font-size: var(--text-lg); font-weight: 600; letter-spacing: normal; line-height: 26px; }
.memo-body :deep(h3) { font-size: var(--text-md); font-weight: 600; line-height: 24px; }
.memo-body :deep(strong) { font-weight: 600; color: var(--text); }
.memo-body :deep(ul), .memo-body :deep(ol) { padding-left: var(--space-5); }
.memo-body :deep(li) { margin: 2px 0; }
.memo-body :deep(li::marker) { color: var(--text-faint); }
.memo-body :deep(blockquote) { border-left: 2px solid color-mix(in srgb, var(--accent) 45%, transparent); padding: 3px 0 3px 12px; font-size: 13px; line-height: 1.65; color: var(--text-muted); }
.memo-body :deep(code) { font-family: var(--font-mono); font-size: var(--text-xs); background: var(--code-bg); border-radius: 4px; padding: 1.5px 6px; color: var(--accent-active); }
.memo-body :deep(pre) { font-family: var(--font-mono); font-size: var(--text-sm); line-height: 21px; color: var(--code-fg); background: var(--code-bg); border: 1px solid var(--code-bd); border-radius: 8px; padding: var(--space-2) var(--space-3); overflow-x: auto; }
.memo-body :deep(pre code) { background: none; border: none; padding: 0; color: inherit; }
.memo-body :deep(ul[data-type='taskList']) { list-style: none; padding-left: 0; display: flex; flex-direction: column; gap: 7px; }
.memo-body :deep(ul[data-type='taskList'] li) { display: flex; align-items: center; gap: 9px; font-size: 14px; color: var(--text-secondary); cursor: pointer; }
.memo-body :deep(ul[data-type='taskList'] li > div) { flex: 1 1 auto; min-width: 0; }
.memo-body :deep(ul[data-type='taskList'] input[type="checkbox"]) {
  appearance: none;
  -webkit-appearance: none;
  width: 16px;
  height: 16px;
  border-radius: 4px;
  border: 1.5px solid var(--text-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  margin: 0;
  transition: all 0.24s cubic-bezier(0.16, 1, 0.3, 1);
  position: relative;
  flex-shrink: 0;
}
.memo-body :deep(ul[data-type='taskList'] input[type="checkbox"]:checked) {
  background: var(--accent);
  border-color: var(--accent);
}
.memo-body :deep(ul[data-type='taskList'] input[type="checkbox"]:checked::after) {
  content: '✓';
  color: #ffffff;
  font-size: 11px;
  font-weight: 700;
  position: absolute;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%);
}
.memo-body :deep(ul[data-type='taskList'] li[data-checked="true"]) {
  text-decoration: line-through;
  color: var(--text-faint);
}
/* 正文分隔线不吃 --border（chrome 发丝档，纸底实测 1.15:1 等于没画），从字色反推 */
.memo-body :deep(hr) { border: none; border-top: 1px solid color-mix(in srgb, var(--text) 26%, transparent); margin: var(--space-3) 0; }
.memo-body :deep(img[data-note-image]) { display: block; max-width: 100%; max-height: 34vh; object-fit: contain; border-radius: var(--radius); }

/* ---------- 按内容类型长骨架 ----------
   只改 .memo-body 里已有元素的呈现，v-html 一棵节点都不动：
   toggleTask 靠「渲染序 == 库序」对位落库、applyClamp 靠顶层块下边界截断，
   重写 DOM 会把这两件事一起打穿。结构化读数（域名 / 进度 / 字数）放卡底 meta，不塞回正文。 */
/* 三行预算（66px）只够文字卡：任务清单、代码块、配图各有第二条内容块，
   66px 会把整块砍掉，只剩标题 + meta，分类就白分了。按类型放宽预算，
   applyClamp 读取实际生效的 --memo-max-h，按对应预算重算整行截断。 */
.memo[data-kind="task"] .memo-body { --memo-max-h: 180px; }
.memo[data-kind="code"] .memo-body { --memo-max-h: 180px; }
.memo[data-kind="image"] .memo-body { --memo-max-h: 160px; }
/* 链接 / 命令：等宽现代轻底芯片 */
.memo[data-kind="link"] .memo-body :deep(> :first-child) {
  font-family: var(--font-mono);
  font-size: 13px;
  font-weight: 500;
  line-height: 18px;
  color: var(--accent);
  background: var(--accent-soft);
  border: 1px solid color-mix(in srgb, var(--accent) 20%, transparent);
  border-radius: 6px;
  padding: 6px 10px;
  word-break: break-all;
  display: inline-block;
  max-width: 100%;
}
.memo[data-kind="command"] .memo-body :deep(> :first-child) {
  font-family: var(--font-mono);
  font-size: 13px;
  font-weight: 500;
  line-height: 18px;
  color: var(--text);
  background: var(--code-bg);
  border: 1px solid var(--code-bd);
  border-radius: 6px;
  padding: 6px 10px;
  word-break: break-all;
  display: inline-block;
  max-width: 100%;
}
.memo[data-kind="link"] .memo-body :deep(> :first-child)::after {
  content: '↗';
  margin-left: 6px;
  color: var(--accent);
}
/* 任务：清单左侧钉一条极细线，和正文段落分开；完成数写在 meta 行 */
.memo[data-kind="task"] .memo-body :deep(ul[data-type='taskList']) {
  border-left: 2px solid var(--accent-light);
  padding-left: var(--space-3);
  margin-top: 2px;
}
/* 代码：pre 等宽浅槽，圆角与柔和微边 */
.memo[data-kind="code"] .memo-body :deep(pre) {
  background: rgba(0, 0, 0, 0.025);
  border: 1px solid rgba(0, 0, 0, 0.04);
  border-radius: 8px;
  padding: 8px 12px;
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text);
  line-height: 1.5;
  border-left: none;
}
:global(:root[data-base="dark"]) .memo[data-kind="code"] .memo-body :deep(pre) {
  background: rgba(0, 0, 0, 0.25);
  border-color: rgba(255, 255, 255, 0.06);
}
/* 配图：收成一张小图，不让它吃掉三行预算。
   仍保持 display:block 撑开父块——浮动会让父块塌掉，applyClamp 的块边界就算错了。 */
.memo[data-kind="image"] .memo-body :deep(img) {
  max-height: 70px;
  width: auto;
  max-width: 120px;
  object-fit: cover;
}

/* 标题行：标题(粗) + 收藏标；时间已下沉到卡底 meta */
/* 行高与正文首行对齐：正文是 14px / line-height 22，首行中心距顶 11；
   这里取 22 高、下距 0，时间与标题的中心同样落在 11——
   20 + 3 的旧值会把时间顶高 2px，单行小记看着像时间悬在正文之外。 */
.memo-head {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 2px;
  min-height: 22px;
  cursor: pointer;
}
.head-left-group {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 1;
  min-width: 0;
}
.memo-title {
  flex: 1;
  min-width: 0;
  font-size: 15px;
  line-height: 22px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--memo-title-color);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.memo-time { font-size: var(--text-xs); line-height: 18px; color: var(--text-meta); flex-shrink: 0; }
.memo-pin {
  display: inline-block;
  flex: 0 0 auto;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--accent);
}
.memo.batchable .memo-tags { pointer-events: none; }
/* 卡底 meta 轴：左侧标签，右侧读数与时间，去除虚线切割 */
.memo-foot {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 12px;
  padding-top: 0;
  border-top: none;
  min-height: 18px;
  font-size: 12px;
  color: var(--text-faint);
  font-variant-numeric: tabular-nums;
}
.memo-foot-sp { flex: 1; min-width: 8px; }
.memo-kind {
  font-size: 11px;
  line-height: 16px;
  font-weight: 400;
  padding: 2px 7px;
  border-radius: 5px;
  background: var(--bg-sunken, rgba(15, 23, 42, 0.042));
  color: var(--text-muted);
  flex-shrink: 0;
}
.memo-stat { font-size: 12px; line-height: 18px; color: var(--text-muted); flex-shrink: 0; font-variant-numeric: tabular-nums; }
.memo-att { display: inline-flex; align-items: center; gap: 3px; font-size: 12px; line-height: 18px; color: var(--text-muted); flex-shrink: 0; }
.memo-time { font-size: 12px; line-height: 18px; color: var(--text-muted); flex-shrink: 0; }
.memo-tags { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 6px; min-width: 0; }
.tag-pill {
  height: 20px;
  display: inline-flex;
  align-items: center;
  padding: 2px 7px;
  border-radius: 5px;
  background: var(--bg-sunken, rgba(15, 23, 42, 0.042));
  border: none;
  color: var(--text-muted);
  font-size: 11px;
  line-height: 1;
  font-family: inherit;
  cursor: pointer;
  white-space: nowrap;
  transition: background-color var(--transition-fast), color var(--transition-fast);
}
:global(:root[data-base="dark"]) .tag-pill {
  background: rgba(255, 255, 255, 0.05);
}
.tag-pill:hover {
  background: rgba(0, 0, 0, 0.06);
  color: var(--text);
}
:global(:root[data-base="dark"]) .tag-pill:hover {
  background: rgba(255, 255, 255, 0.1);
}
.tag-pill.on {
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
}
/* 状态标让位：悬停后动作排压住卡头右端，留着就是叠字。
   时间已下沉到卡底 meta 行，不在这条规则里。 */
.memo-state { display: inline-flex; align-items: center; gap: var(--space-1); transition: opacity var(--transition); }
.memo:not(.batchable):hover .memo-state, .memo:not(.batchable):focus-within .memo-state { opacity: 0; }
.state-star { color: var(--warning); display: inline-flex; }
/* 动作排：轻量无框悬停图标组（与标题行齐平，不再套厚重磨砂盒） */
.memo-acts {
  position: absolute;
  right: 16px;
  top: 14px;
  z-index: 15;
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 0;
  border-radius: 6px;
  background: var(--bg-card, var(--bg-surface));
  border: 0;
  box-shadow: none;
  opacity: 0;
  pointer-events: none;
  transition: opacity 150ms var(--ease-out, ease);
}
.memo.locked:not(.note-list-row) .memo-acts { top: 20px; }
.memo:hover .memo-acts, .memo:focus-within .memo-acts {
  opacity: 1;
  pointer-events: auto;
}
.memo-acts .ib {
  width: 24px;
  height: 24px;
  border-radius: 5px;
  color: var(--text-muted);
  transition: background-color 120ms, color 120ms;
}
.memo-acts .ib:hover {
  background: var(--bg-hover, var(--hover-chrome));
  color: var(--text);
}
/* 图标尺寸交给 AppIcon 的 :size：它按渲染尺寸反算描边，全窗实笔恒为 1.5px。
   早先这里写 :size="14" 再用 CSS 拉到 16，svg 被放大 14%，描边跟着变成 1.71px——
   五颗悬停钮比旁边同为 16px 的图标都重一点，正是"看着不齐"的来源。 */

.memo-check {
  position: absolute;
  left: var(--space-1);
  top: 18px;
  width: 16px;
  height: 16px;
  border: 1.5px solid var(--border-strong);
  border-radius: 4px;
  background: var(--bg-surface);
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  color: var(--accent-on);
  transition: background-color var(--transition), border-color var(--transition);
  /* 勾选即进：位置常留不位移。钮只在光标压到它时瞬时显形（与收藏页同款），
     逛卡时不见钮，不会隐形吞点击，也不会悬停就一片勾选框像批量态 */
  opacity: 0;
}
.memo-check:hover,
.memo:focus-visible .memo-check,
.memo.batchable .memo-check { opacity: 1; }
.memo-check:hover { border-color: var(--accent); }
.memo-check.checked { background: var(--accent); border-color: var(--accent); }
.memo.is-sel {
  /* 选中只换线 + 淡底，和 .grid-card.selected 同一套语言：不叠实环、不抬影、不上移 */
  border-color: var(--accent);
  background: var(--accent-soft);
}
/* 小记标题在独立标题行，选中时跟着上主色 */
.memo.is-sel .memo-title { color: var(--text-brand); }

/* 无标题时正文直接起笔，动作排仍在右上角；只让正文开头避让控件。 */
.memo.without-title { --memo-controls-width: 160px; }
.memo.without-title .memo-head {
  position: absolute;
  top: 15px;
  right: var(--space-5);
  width: var(--memo-controls-width);
  margin: 0;
}
.memo.without-title .memo-body::before {
  content: '';
  float: right;
  width: var(--memo-controls-width);
  height: 30px;
}
.memo.without-title .memo-body :deep(> img:first-child),
.memo.without-title .memo-body :deep(> :first-child img) {
  max-width: calc(100% - var(--memo-controls-width));
}

/* 宽窗把「页宽」和「行长」解耦：卡面照旧铺满，正文列收在 720（≈48 个汉字/行）。
   解耦点定在卡宽 962：正文右缘 24+720=744，右上控件盒左缘 卡宽−180=782，两不相撞。
   但容器查询量的是内容盒不是边框盒，本卡左右内边距 24+20 加两条边 2 共 46，所以阈值写
   962−46=916。书写面那条闸门量的是自己（内边距挂在 .ProseMirror 上，内容盒=卡宽−2），
   960 就等价于卡宽 962——两边必须按同一个卡宽翻转，否则 962~1006 这段里读写两列错位。
   默认 1040 窗口卡宽实测 709，整块不激活，走上面的让位浮动块，页面零变化。
   用容器查询而不是 @media：侧栏收起/开合目录只改容器宽，视口宽不是判据。 */
@container slip (min-width: 916px) {
  .memo-body,
  .memo-foot,
  .memo-locked { max-width: 100%; }
  .memo-head { justify-content: flex-start; }
  .memo-title { flex: 0 1 auto; max-width: 100%; }
  .memo-state { margin-left: auto; }
  /* 文字列不再伸到控件底下，让位块退场；否则首行白白少 160px，读起来一长一短 */
  .memo.without-title .memo-head { width: auto; }
  .memo.without-title .memo-body::before { width: 0; }
  .memo.without-title .memo-body :deep(> img:first-child),
  .memo.without-title .memo-body :deep(> :first-child img) { max-width: 100%; }
}

.edit-atts { margin-top: var(--space-3); }
/* 动作条挪到卡顶：与只读态右上动作排同一位置语言，分隔线跟着翻成下沿虚线。
   编辑条只管写作：左=时间+撤销/重做+插入工具，右=保存状态+全屏+退出编辑（CSS order 只在卡顶生效） */
.edit-bar {
  display: flex;
  align-items: center;
  gap: var(--space-1);
  flex-wrap: wrap;
  margin-bottom: var(--space-3);
  padding-bottom: var(--space-2);
  border-bottom: 1px solid var(--border);
}
.edit-bar :deep(.toolbar-flex) { order: 3; }
.edit-bar :deep(.tb-fs) { order: 5; }
.edit-bar :deep(.note-toolbar .primary) { order: 6; }
</style>
