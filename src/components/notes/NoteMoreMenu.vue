<script setup lang="ts">
import { ref } from 'vue'
import AppIcon from '../shared/AppIcon.vue'
import PopoverMenu from '../shared/PopoverMenu.vue'
import { NOTE_EXPORT_FORMATS, type NoteExportFormat } from '../../utils/noteExport'
import { isWebRuntime } from '../../services/runtime'
import type { Note } from '../../types'

const props = withDefaults(defineProps<{
  listRow?: boolean
  note: Note
  /** ib = 卡头 26px 图标钮，bar = 全屏首栏 32px 图标钮 */
  variant?: 'ib' | 'bar'
  /** 本卡渲染在归档视图里：排上占了「取消归档」，置顶搬回菜单 */
  archivedView?: boolean
  exportDisabled?: boolean
  /** 没解锁的加密条：对密文只有导出有意义，入口本身就是导出钮 */
  sealed?: boolean
  mobileActions?: boolean
  surfaceActions?: 'preview' | 'fullscreen'
  copied?: boolean
}>(), {
  variant: 'ib',
  archivedView: false,
  exportDisabled: false,
  sealed: false,
  mobileActions: false,
})

const emit = defineEmits<{
  togglePin: []
  toggleStar: []
  toggleArchive: []
  export: [format?: NoteExportFormat]
  encrypt: []
  relock: []
  removeLock: []
  delete: []
  view: []
  edit: []
  copy: []
  copyMarkdown: []
  unlock: []
}>()

const trigger = ref<HTMLElement | null>(null)
const menuOpen = ref(false)
const exportOpen = ref(false)
const contextPoint = ref<{ x: number; y: number } | null>(null)

const toggleMain = () => {
  contextPoint.value = null
  menuOpen.value = !menuOpen.value
  exportOpen.value = false
}
const toggleExport = () => {
  exportOpen.value = !exportOpen.value
  menuOpen.value = false
}

function openMenu(event: MouseEvent) {
  const anchor = event.type === 'click' ? trigger.value?.getBoundingClientRect() : null
  contextPoint.value = anchor ? { x: anchor.right, y: anchor.bottom + 4 } : { x: event.clientX, y: event.clientY }
  exportOpen.value = false
  menuOpen.value = true
}

defineExpose({ openMenu })

/** 菜单项一律先收面再派发：动作可能把整张卡换掉（归档、删除），留着浮层就是悬空锚点 */
const exec = (action: () => void) => {
  if (document.activeElement?.closest('.note-context-menu')) trigger.value?.focus({ preventScroll: true })
  menuOpen.value = false
  exportOpen.value = false
  contextPoint.value = null
  action()
}
</script>

<template>
  <button
    ref="trigger"
    :class="[props.variant === 'bar' ? 'bar-btn' : 'ib', 'more', { 'note-row-more': props.listRow && props.variant === 'ib' }]"
    type="button"
    :title="props.sealed && !props.listRow ? '导出' : '更多操作'"
    :aria-label="props.sealed && !props.listRow ? '导出' : '更多操作'"
    :aria-expanded="menuOpen || exportOpen"
    :disabled="props.sealed && !props.listRow && props.exportDisabled"
    @click.stop="props.listRow ? (menuOpen ? menuOpen = false : openMenu($event)) : props.sealed ? (contextPoint = null, toggleExport()) : toggleMain()"
  >
    <AppIcon :name="props.sealed && !props.listRow ? 'download' : 'dots'" :size="props.variant === 'bar' ? 13 : 14" />
  </button>

  <PopoverMenu v-if="exportOpen" :anchor="trigger" :point="contextPoint" :width="184" :panel-class="props.listRow ? 'ctx-menu note-context-menu' : undefined" @close="exportOpen = false">
    <div class="export-menu-title" :title="`导出「${props.note.title || '笔记'}」`">导出「{{ props.note.title || '笔记' }}」</div>
    <button
      v-for="item in NOTE_EXPORT_FORMATS"
      :key="item.id"
      class="pop-item"
      type="button"
      role="menuitem"
      :aria-label="`${item.label} (.${item.extension})`"
      @click.stop="exec(() => emit('export', item.id))"
    >
      <AppIcon name="download" :size="14" />{{ item.label }}<span class="export-menu-extension">.{{ item.extension }}</span>
    </button>
    <span class="pop-sep"></span>
    <div class="export-menu-hint">图片附件随文件导出</div>
  </PopoverMenu>

  <PopoverMenu v-else-if="menuOpen" :anchor="trigger" :point="contextPoint" :width="props.listRow ? 176 : 152" :clamp-point="props.listRow" :panel-class="props.listRow ? 'ctx-menu note-context-menu' : undefined" @close="menuOpen = false">
    <template v-if="props.listRow">
      <button class="pop-item note-menu-option" type="button" @click="exec(() => emit('togglePin'))">{{ props.note.pinned ? '取消置顶' : '置顶' }}</button>
      <button class="pop-item note-menu-option" type="button" @click="exec(() => emit('toggleStar'))">{{ props.note.starred ? '取消收藏' : '收藏' }}</button>
      <template v-if="props.variant === 'ib'">
        <button class="pop-item note-menu-option" type="button" :disabled="props.sealed" :class="{ 'copy-confirmed': props.copied }" @click="emit('copy')">
          {{ props.copied ? '✓ 已复制' : '复制正文' }}
        </button>
        <button class="pop-item note-menu-option" type="button" :disabled="props.sealed" @click="exec(() => emit('copyMarkdown'))">
          复制为 Markdown
        </button>
        <button class="pop-item note-menu-option" type="button" :disabled="props.sealed" @click="exec(() => emit('view'))">全屏查看</button>
      </template>
      <button v-else class="pop-item note-menu-option" type="button" :disabled="props.sealed" @click="exec(() => emit('copyMarkdown'))">
        复制为 Markdown
      </button>
      <span class="note-menu-separator"></span>
      <button v-if="!isWebRuntime()" class="pop-item note-menu-option" type="button" :disabled="props.exportDisabled" @click="exec(() => emit('export'))">
        导出为…
      </button>
      <button v-if="props.sealed" class="pop-item note-menu-option" type="button" @click="exec(() => emit('unlock'))">解锁笔记</button>
      <button v-else-if="!props.note.encrypted" class="pop-item note-menu-option" type="button" @click="exec(() => emit('encrypt'))">加密笔记</button>
      <template v-else>
        <button class="pop-item note-menu-option" type="button" @click="exec(() => emit('relock'))">重新锁定</button>
        <button class="pop-item note-menu-option" type="button" @click="exec(() => emit('removeLock'))">解除加密</button>
      </template>
      <button class="pop-item note-menu-option" type="button" @click="exec(() => emit('toggleArchive'))">{{ props.note.archived ? '取消归档' : '归档' }}</button>
      <span class="note-menu-separator"></span>
      <button class="pop-item note-menu-option danger" type="button" @click="exec(() => emit('delete'))">删除</button>
    </template>
    <template v-else-if="props.sealed">
      <button class="pop-item" type="button" @click="exec(() => emit('unlock'))"><AppIcon name="unlock" :size="14" />解锁笔记</button>
      <button v-if="!isWebRuntime()" class="pop-item" type="button" :disabled="props.exportDisabled" @click.stop="toggleExport()"><AppIcon name="download" :size="14" />导出</button>
    </template>
    <template v-else>
    <template v-if="contextPoint || props.surfaceActions">
      <button v-if="contextPoint || props.surfaceActions === 'preview'" class="pop-item" type="button" @click="exec(() => emit('view'))"><AppIcon name="eye" :size="14" />全屏查看</button>
      <button v-if="!props.archivedView" class="pop-item" type="button" @click="exec(() => emit('togglePin'))"><AppIcon name="pin" :size="14" />{{ props.note.pinned ? '取消置顶' : '置顶' }}</button>
      <button v-if="props.variant === 'ib' || props.surfaceActions" class="pop-item" type="button" :class="{ 'copy-confirmed': props.copied }" @click="emit('copy')"><AppIcon :name="props.copied ? 'check' : 'copy'" :size="14" />{{ props.copied ? '✓ 已复制' : '复制正文' }}</button>
      <button v-if="props.variant === 'ib' || props.surfaceActions" class="pop-item" type="button" @click="exec(() => emit('copyMarkdown'))"><AppIcon name="copy" :size="14" />复制为 Markdown</button>
    </template>
    <template v-else-if="props.mobileActions">
      <button class="pop-item note-mobile-action" type="button" aria-label="全屏查看" @click="exec(() => emit('view'))"><AppIcon name="eye" :size="14" />全屏查看</button>
      <button class="pop-item note-mobile-action" type="button" @click="exec(() => emit('edit'))"><AppIcon name="edit" :size="14" />编辑</button>
      <button v-if="!props.archivedView" class="pop-item note-mobile-action" type="button" @click="exec(() => emit('togglePin'))"><AppIcon :name="props.note.pinned ? 'unpin' : 'pin'" :size="14" />{{ props.note.pinned ? '取消置顶' : '置顶' }}</button>
    </template>
    <button class="pop-item" type="button" @click="exec(() => emit('toggleStar'))">
      <AppIcon name="star" :size="14" :filled="props.note.starred" />{{ props.note.starred ? '取消收藏' : '收藏' }}
    </button>
    <!-- 排上占了哪颗开关，菜单就只补另一颗：同一动作不留两个入口 -->
    <button v-if="props.archivedView" class="pop-item" type="button" @click="exec(() => emit('togglePin'))">
      <AppIcon :name="props.note.pinned ? 'unpin' : 'pin'" :size="14" />{{ props.note.pinned ? '取消置顶' : '置顶' }}
    </button>
    <button v-else-if="!props.note.archived" class="pop-item" type="button" @click="exec(() => emit('toggleArchive'))">
      <AppIcon name="archive" :size="14" />归档
    </button>
    <button v-else class="pop-item" type="button" @click="exec(() => emit('toggleArchive'))">
      <AppIcon name="unarchive" :size="14" />取消归档
    </button>
    <span class="pop-sep"></span>
    <button v-if="!isWebRuntime()" class="pop-item" type="button" :disabled="props.exportDisabled" @click.stop="toggleExport()">
      <AppIcon name="download" :size="14" />导出<span class="pop-caret"><AppIcon name="chevRight" :size="12" /></span>
    </button>
    <button v-if="!props.note.encrypted" class="pop-item" type="button" @click="exec(() => emit('encrypt'))">
      <AppIcon name="lock" :size="14" />加密
    </button>
    <template v-else>
      <button class="pop-item" type="button" @click="exec(() => emit('relock'))">
        <AppIcon name="lock" :size="14" />重新锁定
      </button>
      <button class="pop-item" type="button" @click="exec(() => emit('removeLock'))">
        <AppIcon name="lockOff" :size="14" />解除加密
      </button>
    </template>
    <span class="pop-sep"></span>
    <button class="pop-item danger" type="button" @click="exec(() => emit('delete'))">
      <AppIcon name="trash" :size="14" />删除
    </button>
    </template>
  </PopoverMenu>
</template>

<style scoped>
:global(.popover.note-context-menu) {
  display: flex; flex-direction: column; gap: 2px;
  padding: 5px; border-radius: var(--radius-lg); max-height: calc(100dvh - 16px); overflow-y: auto;
  background: var(--surface-2); border: 1px solid var(--border-hi);
  box-shadow: 0 16px 40px rgba(0,0,0,.52), var(--rim);
  backdrop-filter: none; -webkit-backdrop-filter: none;
}

.ctx-menu .note-menu-option {
  display: flex; align-items: center; flex: 0 0 28px; padding: 0 9px; border: 0; border-radius: 6px;
  background: transparent; color: var(--text-2); font-size: 12px; text-align: left;
}
.ctx-menu .note-menu-option:not(:disabled), .ib.more.note-row-more { cursor: pointer; }
.ctx-menu .note-menu-option:hover:not(:disabled) { background: var(--hover-bg); color: var(--text-1); }
.ctx-menu .note-menu-option.danger, .ctx-menu .note-menu-option.danger:hover { color: var(--danger); }
.note-menu-separator { flex: 0 0 1px; background: var(--border); margin: 3px 4px; }
.ib.more.note-row-more {
  width: 24px; height: 24px; min-width: 24px; min-height: 24px; padding: 0;
  border-radius: 6px; color: var(--text-3);
}
.ib.more.note-row-more:hover,
.ib.more.note-row-more[aria-expanded="true"] {
  background: var(--hover-chrome); color: var(--text-1, var(--text));
}
.note-mobile-action { display: none; }
@media (max-width: 760px), (hover: none) and (max-width: 1024px) {
  .note-mobile-action { display: flex; min-height: 44px; }
}
/* 钮在别的组件里（本组件是多根，宿主 scoped 规则进不来），尺寸自己按宿主档位补齐 */
.ib.more { width: 24px; height: 24px; border-radius: 5px; }
.bar-btn.more { height: 26px; min-width: 26px; padding: 0; border-radius: 6px; }
.pop-caret { margin-left: auto; color: var(--text-faint); display: inline-flex; }
.export-menu-title { padding: 6px 10px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--text-xs); color: var(--text-muted); }
.export-menu-extension { margin-left: auto; font-size: var(--text-xs); color: var(--text-faint); }
.export-menu-hint { padding: 4px 10px 6px; font-size: var(--text-xs); color: var(--text-muted); }
</style>
