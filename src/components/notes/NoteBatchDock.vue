<script setup lang="ts">
import { ref, watch } from 'vue'
import AppIcon from '../shared/AppIcon.vue'
import PopoverMenu from '../shared/PopoverMenu.vue'

const props = defineProps<{
  workspaceLayout: boolean
  webRuntime: boolean
  selectedCount: number
  hiddenSelected: number
  hasSelection: boolean
  filteredCount: number
  hasActiveFilters: boolean
  isArchivedView: boolean
  isMerging: boolean
  exportBusy: boolean
  exportAllCount: number
}>()

const emit = defineEmits<{
  'select-all': []
  'clear-selection': []
  'export-selected': []
  'export-all': []
  merge: []
  'set-archived': [archived: boolean]
  'set-pinned': [pinned: boolean]
  'set-starred': [starred: boolean]
  delete: []
  done: []
}>()

const moreAnchor = ref<HTMLButtonElement | null>(null)
const moreOpen = ref(false)

watch(
  () => props.hasSelection,
  (selected) => {
    if (!selected) moreOpen.value = false
  },
)
</script>

<template>
  <div class="batch-dock" :class="{ 'note-batch-dock': workspaceLayout }">
    <span
      class="dock-count"
      :data-tip="hiddenSelected ? `其中 ${hiddenSelected} 条不在当前筛选结果里` : undefined"
    >
      已选 {{ selectedCount }} 条
    </span>
    <span v-if="!hasSelection" class="dock-hint">点小记选择</span>
    <button
      class="dock-btn dock-secondary"
      type="button"
      :disabled="!filteredCount"
      @click="emit('select-all')"
    >
      <AppIcon name="checkall" :size="12" />{{ hasActiveFilters ? '全选筛选结果' : '全选' }}
    </button>
    <button
      class="dock-btn dock-secondary"
      type="button"
      :disabled="!selectedCount"
      @click="emit('clear-selection')"
    >
      <AppIcon name="x" :size="12" />{{ hasActiveFilters ? '取消本屏' : '取消全选' }}
    </button>
    <span class="dock-sep"></span>
    <button
      v-if="!webRuntime"
      class="dock-btn"
      type="button"
      :disabled="!selectedCount || exportBusy"
      @click="emit('export-selected')"
    >
      <AppIcon name="download" :size="12" />导出
    </button>
    <button
      v-if="!isArchivedView"
      class="dock-btn dock-merge"
      type="button"
      :disabled="selectedCount < 2 || isMerging"
      @click="emit('merge')"
    >
      合并
    </button>
    <button
      v-if="isArchivedView"
      class="dock-btn"
      type="button"
      :disabled="!hasSelection"
      @click="emit('set-archived', false)"
    >
      <AppIcon name="unarchive" :size="12" />取消归档
    </button>
    <button
      v-else
      class="dock-btn"
      type="button"
      :disabled="!hasSelection"
      @click="emit('set-archived', true)"
    >
      <AppIcon name="archive" :size="12" />归档
    </button>
    <button
      v-if="!isArchivedView || (workspaceLayout && !webRuntime && exportAllCount)"
      ref="moreAnchor"
      class="dock-btn dock-secondary"
      type="button"
      :disabled="!hasSelection && (webRuntime || !exportAllCount)"
      aria-haspopup="menu"
      :aria-expanded="moreOpen"
      @click="moreOpen = !moreOpen"
    >
      更多<AppIcon name="chevDown" :size="12" />
    </button>
    <PopoverMenu v-if="moreOpen" :anchor="moreAnchor" :width="148" @close="moreOpen = false">
      <button
        v-if="workspaceLayout && !webRuntime && exportAllCount"
        class="pop-item"
        type="button"
        @click="moreOpen = false; emit('export-all')"
      >
        导出全部笔记
      </button>
      <button
        v-if="!isArchivedView"
        class="pop-item"
        type="button"
        :disabled="!hasSelection"
        @click="moreOpen = false; emit('set-pinned', true)"
      >
        <AppIcon name="pin" :size="14" />置顶
      </button>
      <button
        v-if="!isArchivedView"
        class="pop-item"
        type="button"
        :disabled="!hasSelection"
        @click="moreOpen = false; emit('set-pinned', false)"
      >
        <AppIcon name="unpin" :size="14" />取消置顶
      </button>
      <button
        v-if="!isArchivedView"
        class="pop-item"
        type="button"
        :disabled="!hasSelection"
        @click="moreOpen = false; emit('set-starred', true)"
      >
        <AppIcon name="star" :size="14" />收藏
      </button>
      <button
        v-if="!isArchivedView"
        class="pop-item"
        type="button"
        :disabled="!hasSelection"
        @click="moreOpen = false; emit('set-starred', false)"
      >
        <AppIcon name="star" :size="14" />取消收藏
      </button>
    </PopoverMenu>
    <span class="dock-sep"></span>
    <button class="dock-btn danger" type="button" :disabled="!selectedCount" @click="emit('delete')">
      <AppIcon name="trash" :size="12" />删除
    </button>
    <button class="dock-btn dock-done" type="button" @click="emit('done')">
      <AppIcon name="check" :size="12" />完成
    </button>
  </div>
</template>

<style scoped>
.note-batch-dock .dock-hint { display: none; }
.note-batch-dock .dock-count { color: var(--text-1); }
.note-batch-dock .dock-btn { border: 1px solid var(--border); background: var(--surface); }
.note-batch-dock .dock-btn:not(:disabled) { cursor: pointer; }
.note-batch-dock .dock-btn.danger { background: var(--danger-bg); }
.note-batch-dock .dock-btn.dock-done { background: var(--btn-primary-bg); color: var(--btn-primary-text); }
@media (max-width: 760px) {
  .note-batch-dock .dock-btn { padding-inline: 6px; }
  .note-batch-dock :is(.dock-btn svg, .dock-sep) { display: none; }
}
</style>
