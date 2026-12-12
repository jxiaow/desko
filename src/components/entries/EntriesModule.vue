<script setup lang="ts">
import { useClipboard } from '../../composables/useClipboard'
import { computed, onMounted, onUnmounted, ref, watch, watchEffect } from 'vue'
import type { Entry, Tab } from '../../types'
import { splitUrlHostPath } from '../../utils/format'
import { isPageShortcutBlocked } from '../../utils/pageShortcuts'
import { useGridKeys } from '../../composables/useGridKeys'
import { usePageActive } from '../../composables/usePageActive'
import AppIcon from '../shared/AppIcon.vue'
import EmptyIllustration from '../shared/EmptyIllustration.vue'
import PopoverMenu from '../shared/PopoverMenu.vue'
import EntryBrandTile from './EntryBrandTile.vue'
import { usePageHeadStore } from '../../stores/pageHead'
import { useWorkspaceLayout, workspaceToolbarTarget } from '../layout/workspaceLayout'

const workspaceLayout = useWorkspaceLayout()
const pageActive = usePageActive()

const props = defineProps<{
  searchKeyword: string
  tabs: Tab[]
  activeTab: string
  loading: boolean
  /** 上一次加载的失败原因；非空时优先显示「加载失败 · 重试」而不是空态 */
  loadError?: string | null
  filteredEntries: Entry[]
  isBatchMode: boolean
  hasSelection: boolean
  selectedIds: Set<string>
  /** K：选了但被当前分类/搜索挡住的条数，只用于 dock 的 hover 披露 */
  hiddenSelected?: number
  selectedEntryId?: string | null
  detailOpen?: boolean
  newDraft?: boolean
  newDraftLabel?: string
  formBusy?: boolean
}>()

/** 批量钮的口径只等于屏幕上这一屏：筛选生效时钮名换成本屏方言，语义随之收窄 */
const filtersActive = computed(() => !!props.searchKeyword || props.activeTab !== 'all')
const firstEntry = computed(() => !props.loading && !props.loadError && !props.filteredEntries.length
  && !filtersActive.value && !props.detailOpen && !props.isBatchMode)

const emit = defineEmits<{
  'update:searchKeyword': [value: string]
  'update:activeTab': [value: string]
  openAdd: []
  togglePick: []
  exitBatch: []
  selectAll: []
  deselectAll: []
  batchDelete: []
  openDetail: [entry: Entry]
  toggleSelect: [id: string]
  retryLoad: []
}>()

/* ── Ctrl/Cmd+K 聚焦搜索：与小记页同一条快捷键，仅在本页可见时处理 ── */
const searchRef = ref<HTMLInputElement | null>(null)
const isMac = /Mac|iPhone|iPad/.test(navigator.platform)
const kbdHint = isMac ? '⌘K' : 'Ctrl+K'

const onGlobalKey = (e: KeyboardEvent) => {
  if (!pageActive.value || !searchRef.value?.getClientRects().length) return
  if (isPageShortcutBlocked(e)) return
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault()
    searchRef.value.focus()
    searchRef.value.select()
  }
}

const listPane = ref<HTMLElement | null>(null)
watch(() => props.newDraft, isDraft => {
  if (isDraft && listPane.value) listPane.value.scrollTop = 0
})

const moreOpen = ref(false)
const moreAnchor = ref<HTMLElement | null>(null)
const tabQuery = ref('')
const activeCategory = computed(() => props.tabs.find(tab => tab.id === props.activeTab))
const categoryOptions = computed(() => {
  const q = tabQuery.value.trim().toLowerCase()
  if (!q) return props.tabs
  return props.tabs.filter(t => t.name.toLowerCase().includes(q))
})

const toggleMore = (el: HTMLElement) => {
  if (moreOpen.value) { moreOpen.value = false; return }
  moreAnchor.value = el
  tabQuery.value = ''
  moreOpen.value = true
}

const pickTab = (id: string) => {
  emit('update:activeTab', id)
  moreOpen.value = false
}

/** 批量态下整张卡就是选择热区，非批量态才落到详情 */
const onCardClick = (item: Entry, isBatchMode: boolean) => {
  if (isBatchMode) emit('toggleSelect', item.id)
  else emit('openDetail', item)
}

onMounted(() => { window.addEventListener('keydown', onGlobalKey) })
const { copyToClipboard } = useClipboard()
function copyUrl(item: Entry) {
  if (item.url) void copyToClipboard(item.url, '网址')
}

/* 二维游走 + C 复制：列数按网格实测，Enter/Space 的开启动作留在卡片自身 */
const { onGridKeydown } = useGridKeys({
  cardSelector: '.entry-card',
  onCopy: (id) => {
    const item = props.filteredEntries.find(e => e.id === id)
    if (item) copyUrl(item)
  },
})

onUnmounted(() => {
  window.removeEventListener('keydown', onGlobalKey)
})

const pageHead = usePageHeadStore()
watchEffect(() => {
  if (pageActive.value) pageHead.setHead('网址收藏')
})
</script>

<template>
  <div class="content-inner entries-split" :class="{ 'entries-has-detail': detailOpen, 'entries-first-use': firstEntry, 'entries-standalone': !workspaceLayout }">
    <Teleport :to="workspaceToolbarTarget" :disabled="!workspaceLayout || !pageActive" defer>
    <div class="page-bar entries-workbar" :class="{ 'stage-bar': !workspaceLayout }">
      <h1 v-if="!workspaceLayout" class="stage-title">网址收藏</h1>
      <div class="search-box search-wrap" :title="`搜索标题、网址、用户名、分类、备注及子路径，空格分词（${kbdHint}）`">
        <span class="search-icon">
          <AppIcon name="search" :size="14" />
        </span>
        <input ref="searchRef" :value="searchKeyword" aria-label="搜索标题、网址、用户名" placeholder="搜索标题、网址、用户名" @input="emit('update:searchKeyword', ($event.target as HTMLInputElement).value)" />
        <button v-if="searchKeyword" class="search-clear" @click="emit('update:searchKeyword', '')" title="清除搜索" aria-label="清除搜索">
          <AppIcon name="x" :size="13" />
        </button>
      </div>
      <div class="page-actions">
        <button
          :disabled="formBusy || !isBatchMode && !filteredEntries.length"
          class="bar-btn"
          :class="{ active: isBatchMode }"
          type="button"
          :title="isBatchMode ? '完成选择' : '选择条目'"
          :aria-label="isBatchMode ? '完成选择' : '选择条目'"
          @click="emit('togglePick')"
        >
          {{ isBatchMode ? '完成' : '选择' }}
        </button>
        <button class="btn-primary" type="button" :disabled="formBusy" @click="emit('openAdd')">
          <AppIcon name="plus" :size="14" />新增条目
        </button>
      </div>
    </div>
    </Teleport>

    <PopoverMenu v-if="moreOpen && moreAnchor" :anchor="moreAnchor" align="start" :width="248" panel-class="tag-popover entries-tag-popover" @close="moreOpen = false">
      <div class="tab-pop">
        <div v-if="tabs.length > 7" class="search-box tab-pop-search">
          <AppIcon name="search" :size="13" />
          <input v-model="tabQuery" placeholder="搜索分类…" aria-label="搜索分类" />
        </div>
        <div class="tab-pop-list">
          <button
            v-for="t in categoryOptions"
            :key="t.id"
            class="pop-item tag-opt"
            :class="{ on: activeTab === t.id }"
            type="button"
            role="menuitemradio"
            :aria-checked="activeTab === t.id"
            @click="pickTab(t.id)"
          >
            <span class="tab-label">{{ t.name }}</span>
            <span class="tab-count-group"><span v-if="activeTab === t.id" aria-hidden="true">✓ </span><span class="tab-count">{{ t.count }}</span></span>
          </button>
          <div v-if="!categoryOptions.length" class="tab-pop-empty">无匹配分类</div>
        </div>
      </div>
    </PopoverMenu>

    <div ref="listPane" class="split-l entries-list-pane" :inert="formBusy">
      <div v-if="!firstEntry" class="entry-list-filter">
        <button class="btn-secondary" type="button" aria-label="收藏分类" :aria-expanded="moreOpen" aria-haspopup="menu"
          @click="toggleMore($event.currentTarget as HTMLElement)">
          <span>分类：{{ activeCategory?.name || '全部' }}</span><AppIcon name="chevDown" :size="12" />
        </button>
        <button v-if="activeTab !== 'all'" class="entry-filter-clear" type="button" aria-label="清除分类" @click="pickTab('all')">清除</button>
        <span v-else class="entry-filter-count">共 {{ filteredEntries.length }} 条</span>
      </div>
      <div v-if="newDraft" class="entry-draft-row">
        <span class="brand-tile draft-tile" aria-hidden="true">+</span>
        <div class="draft-copy">
          <strong>{{ newDraftLabel || '未命名新收藏' }}</strong>
          <small>正在右侧新建…</small>
        </div>
        <span class="draft-chip">草稿</span>
      </div>

    <div v-if="loading" class="card-grid">
      <div class="skeleton-card" v-for="n in 6" :key="n">
        <div class="row1">
          <span class="skeleton-slot"></span>
          <div class="skeleton-line name"></div>
        </div>
        <div class="row2">
          <div class="skeleton-line foot"></div>
        </div>
      </div>
    </div>

    <!-- 条目名称与地址共享两行，右侧显示分类。 -->
    <div v-else-if="filteredEntries.length" class="entry-list" @keydown="onGridKeydown">
      <article
        v-for="item in filteredEntries"
        :key="item.id"
        class="entry-card grid-card"
        :class="{ selected: selectedIds.has(item.id), batching: isBatchMode, 'entry-current': !newDraft && !isBatchMode && selectedEntryId === item.id }"
        :data-id="item.id"
        tabindex="0"
        role="button"
        :aria-label="`条目：${item.name}`"
        @click="onCardClick(item, isBatchMode)"
        @keydown.enter.self.prevent="onCardClick(item, isBatchMode)"
        @keydown.space.self.prevent="onCardClick(item, isBatchMode)"
      >
        <input v-if="isBatchMode" class="entry-check" type="checkbox" :checked="selectedIds.has(item.id)"
          :aria-label="`选择 ${item.name}`" @click.stop @change="emit('toggleSelect', item.id)" />

        <div class="row1">
          <EntryBrandTile v-if="!isBatchMode" :entry="item" />
          <span class="ec-name">{{ item.name }}</span>
          <span class="ec-cat">{{ item.category || '未分类' }}</span>
        </div>

        <!-- 副址与名称对齐。 -->
        <div class="row2">
          <span v-if="item.url" class="ec-domain" :title="item.url" @contextmenu.prevent="copyUrl(item)">
            <span class="u-host">{{ splitUrlHostPath(item.url).host }}</span><span v-if="splitUrlHostPath(item.url).path"
              class="u-path">{{ splitUrlHostPath(item.url).path }}</span>
          </span>
        </div>
      </article>
    </div>
    <div v-else-if="loadError" class="error-state">
      <div class="empty-icon">
        <AppIcon name="alert" :size="24" />
      </div>
      <div class="empty-title">加载失败</div>
      <div class="empty-desc">{{ loadError }}</div>
      <button class="btn-secondary retry-btn" @click="emit('retryLoad')">重试</button>
    </div>
    <div v-else class="empty-state module-empty-state" :class="{ 'is-filter': filtersActive }">
      <EmptyIllustration v-if="firstEntry" icon="navEntries" />
      <div v-else class="empty-icon"><AppIcon :name="filtersActive ? 'searchEmpty' : 'navEntries'" :size="24" /></div>
      <h2 class="empty-title">{{ filtersActive ? '未找到匹配结果' : '暂无条目' }}</h2>
      <p class="empty-desc">{{ filtersActive ? '换个关键词，或清除筛选查看全部收藏。' : '把常用网站收在一起，下次一键打开。' }}</p>
      <div class="empty-actions">
        <button v-if="filtersActive" class="btn-secondary" type="button" @click="emit('update:searchKeyword', ''); emit('update:activeTab', 'all')">查看全部收藏</button>
        <button v-else class="btn-primary" type="button" @click="emit('openAdd')"><AppIcon name="plus" :size="14" />收藏第一个网址</button>
      </div>
    </div>

    </div>

    <div class="split-r entries-detail-pane"><slot /></div>

    <div v-if="isBatchMode" class="batch-dock">
      <span class="dock-count" :data-tip="hiddenSelected ? `其中 ${hiddenSelected} 项不在当前筛选结果里` : undefined">已选 {{ selectedIds.size }} 项</span>
      <span v-if="!hasSelection" class="dock-hint">点收藏选择</span>
      <button class="dock-btn" type="button" :disabled="!filteredEntries.length" @click="emit('selectAll')">
        <AppIcon name="checkall" :size="12" />{{ filtersActive ? '全选筛选结果' : '全选' }}
      </button>
      <button class="dock-btn" type="button" :disabled="!selectedIds.size" @click="emit('deselectAll')">
        <AppIcon name="x" :size="12" />{{ filtersActive ? '取消本屏' : '取消全选' }}
      </button>
      <span class="dock-sep"></span>
      <button class="dock-btn danger" type="button" :disabled="!selectedIds.size" @click="emit('batchDelete')">
        <AppIcon name="trash" :size="12" />删除选中
      </button>
      <button class="dock-btn" type="button" @click="emit('exitBatch')">
        <AppIcon name="check" :size="12" />完成
      </button>
    </div>
  </div>

</template>

<style scoped>
.content-inner.entries-split { position: relative; display: grid; grid-template-columns: 280px minmax(0, 1fr); gap: 0; padding: 0; overflow: hidden; scrollbar-gutter: auto; min-width: 0; width: 100%; }
.entries-first-use .entries-list-pane { grid-column: 1 / -1; display: flex; flex-direction: column; border: 0; }
.entries-first-use .module-empty-state { flex: 1 0 auto; }
.entries-first-use .entries-detail-pane { display: none; }
.entries-list-pane { min-width: 0; min-height: 0; overflow: auto; border-right: 1px solid var(--border-subtle); }
.entry-list-filter { display: flex; align-items: center; gap: 10px; position: sticky; z-index: 2; top: 0; height: var(--list-filter-height); padding: 0 12px; margin-bottom: var(--list-inset); color: var(--text-muted); background: var(--stage-bg); border-bottom: 1px solid var(--border-subtle); }
.entry-list-filter button { min-height: var(--list-filter-control); height: var(--list-filter-control); padding-inline: 9px; font-size: var(--text-label); border-radius: 6px; min-width: 0; white-space: nowrap; }
.entry-list-filter .btn-secondary { background: var(--surface); border: 1px solid var(--border); }
.entry-list-filter button span { overflow: hidden; text-overflow: ellipsis; }
.entries-list-pane .entry-card {
  display: grid;
  grid-template-columns: 34px minmax(0, 1fr) auto;
  grid-template-rows: auto auto;
  column-gap: 12px;
  row-gap: 0;
  align-items: center;
  min-height: var(--entry-row-height);
  margin: var(--list-gap) var(--list-inset);
  width: auto;
  scroll-margin-block-start: calc(var(--list-filter-height) + var(--list-gap));
  padding: 8px 10px;
  border: 1px solid transparent;
  border-radius: var(--list-radius);
  box-shadow: none;
  background: transparent;
}
.entry-filter-count { color: var(--text-3); margin-inline-start: auto; white-space: nowrap; font-size: var(--text-xs); font-variant-numeric: tabular-nums; }
.entries-list-pane .entry-card .row1 { display: contents; }
.entries-split :deep(.brand-tile) {
  display: grid; place-items: center; flex: none;
  width: 34px; height: 34px; border-radius: 9px;
  background: var(--entry-brand-background, color-mix(in srgb, var(--entry-brand) 72%, #24292f));
  color: #fff; font: 700 12px/1 var(--font-ui);
  box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.25);
}
.entries-list-pane .entry-card .brand-tile, .entry-check { grid-area: 1 / 1 / span 2; }
.entry-check { justify-self: center; width: 16px; height: 16px; accent-color: var(--accent); cursor: pointer; }
.entries-list-pane .entry-card .ec-name { grid-area: 1 / 2; align-self: end; }
.entries-list-pane .entry-card .row2 { grid-area: 2 / 2; align-self: start; margin: 0; padding: 0; }
.entries-list-pane .entry-card .ec-cat {
  grid-area: 1 / 3 / span 2;
  display: block;
  height: 22px;
  margin: 0;
  padding: 0 8px;
  line-height: 22px;
  border-radius: var(--radius-xs);
  background: var(--chip-bg);
  color: var(--text-muted);
  font-size: var(--text-xs);
  max-width: 80px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  transition: color var(--transition);
}
.entries-list-pane .entry-card.entry-current .ec-name { color: var(--text-brand); font-weight: 600; }
.entries-list-pane .entry-card.entry-current { border-color: color-mix(in srgb, var(--accent) 22%, transparent); }

.entries-list-pane .entry-card .ec-domain .u-host { color: inherit; }
.entries-list-pane .entry-card:not(.selected):not(.entry-current):hover { background-color: var(--hover); }
.entries-list-pane .entry-card.entry-current, .entry-draft-row { background: var(--selected-bg); }
.entries-list-pane .entry-card.selected { background: var(--accent-soft); box-shadow: inset 2px 0 var(--accent); }
.entry-draft-row { display: flex; align-items: center; gap: 12px; min-height: 57px; padding: 10px 12px; border-bottom: 1px solid var(--border); }
.entry-draft-row .draft-tile { background: var(--accent); color: var(--accent-on); }
.draft-copy { flex: 1; min-width: 0; }
.draft-copy strong, .draft-copy small { display: block; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.draft-copy strong, .draft-chip { color: var(--text-brand); }
.draft-copy small { font-size: var(--text-xs); color: var(--text-muted); }
.draft-chip { padding: 2px 8px; border-radius: var(--radius-xs); background: var(--accent-soft); font-size: var(--text-xs); }
.entry-filter-clear { margin-inline-start: auto; padding-inline: 0; border: 0; background: none; color: var(--text-brand); cursor: pointer; }
.entry-list-filter [aria-expanded="true"], .entry-list-filter:has(.entry-filter-clear) > button:first-child { color: var(--text-brand); border-color: var(--accent-border); }
:global(.popover.entries-tag-popover) { padding: 8px; border-radius: 10px; border-color: var(--border-hi); background: var(--surface-2); }
.entries-detail-pane { min-width: 0; min-height: 0; display: flex; flex-direction: column; }
.entries-split :deep(.entry-mobile-nav) { display: none; }
.entries-split .batch-dock { position: absolute; left: 50%; bottom: 14px; width: max-content; max-width: calc(100% - 16px); flex-wrap: wrap; justify-content: center; }
.entries-split:has(.batch-dock) .entries-list-pane { padding-bottom: var(--dock-clearance, 96px); }
:global(.workspace-head:has(.entries-workbar)) { padding-inline: 18px; }
.entries-workbar.page-bar { display: flex; flex: 1; justify-content: flex-end; gap: 8px; height: auto; min-height: var(--workspace-button-height, 28px); padding: 0; pointer-events: auto; }
.entries-split.entries-standalone { grid-template-rows: auto minmax(0, 1fr); }
.entries-workbar.stage-bar { grid-column: 1 / -1; flex: none; padding: 6px 18px; border-bottom: 1px solid var(--border); min-height: 44px; }
.entries-workbar .stage-title { margin: 0 auto 0 0; font-size: var(--text-base); }
#workspace-page-toolbar .entries-workbar .search-wrap, .entries-workbar .search-wrap {
  width: 184px; height: var(--workspace-button-height, 28px); min-height: var(--workspace-button-height, 28px); min-width: 0; padding-inline: 8px;
  border-radius: var(--radius-sm); margin-inline-end: 0; gap: 6px;
  background: var(--input-bg); border-color: var(--border);
}
#workspace-page-toolbar .entries-workbar .search-wrap:focus-within, .entries-workbar .search-wrap:focus-within { border-color: var(--accent); box-shadow: var(--focus-ring); }
.entries-workbar .search-wrap input { font-size: var(--text-xs); }
.entries-workbar .page-actions { display: flex; gap: 8px; }
.entries-workbar .page-actions :is(.bar-btn, .btn-primary) {
  width: auto; height: var(--workspace-button-height, 28px); min-height: var(--workspace-button-height, 28px); padding-inline: 10px;
  border-radius: var(--radius-sm); font-size: var(--text-xs); white-space: nowrap;
}
.entries-workbar .page-actions .bar-btn { background: var(--surface); border: 1px solid var(--border); }
.entries-workbar .page-actions .bar-btn:hover { border-color: var(--border-hi); color: var(--text); }
@media (max-width: 800px) {
  .content-inner.entries-split { grid-template-columns: 220px minmax(0, 1fr); }
}
@media (max-width: 760px) {
  .content-inner.entries-split { display: flex; flex-direction: column; }
  .entries-has-detail .entries-workbar { display: none; }
  .entries-split :deep(.entry-mobile-nav) {
    flex: none; display: grid; grid-template-columns: 72px minmax(0, 1fr) 72px; align-items: center;
    height: calc(48px + env(safe-area-inset-top)); padding: env(safe-area-inset-top) 14px 0;
    background: var(--stage-bg); border-bottom: 1px solid var(--border); gap: 4px;
  }
  .entries-split :deep(.entry-mobile-nav strong) { text-align: center; font-size: 14px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .entries-split :deep(.entry-mobile-nav button) { justify-self: start; height: 40px; padding: 0; border: 0; background: transparent; color: var(--accent); font: inherit; cursor: pointer; }
  .entries-split :deep(.entry-mobile-nav button:last-child) { justify-self: end; }

  .entries-workbar.page-bar { gap: 6px; width: 100%; }
  #workspace-page-toolbar .entries-workbar .search-wrap, .entries-workbar .search-wrap { flex: 1; min-height: var(--workspace-button-height, 40px); height: var(--workspace-button-height, 40px); border-radius: var(--radius-md); }
  :global(.app-root.web-runtime .workspace-head:has(.entries-workbar)) { padding-inline: 14px; }
  .entries-workbar.stage-bar { flex-wrap: wrap; }
  .entries-workbar .stage-title { flex-basis: 100%; font-size: var(--text-xl); }
  .entries-workbar .page-actions :is(.bar-btn, .btn-primary) { height: var(--workspace-button-height, 40px); min-height: var(--workspace-button-height, 40px); border-radius: var(--radius-md); }
  .entries-split:has(.batch-dock) .entries-list-pane { padding-bottom: 118px; }
  .entries-list-pane, .entries-detail-pane { flex: 1; }
  .entries-list-pane { border-right: 0; }
  .entries-list-pane .entry-card, .entry-draft-row { padding: 10px 12px; }
  .entries-split:not(.entries-has-detail) .entries-detail-pane, .entries-has-detail .entries-list-pane { display: none; }
  :global(.workspace-main:has(.entries-has-detail) .workspace-head),
  :global(.app-root:has(.entries-has-detail) .titlebar-outer),
  :global(.app-root:has(.entries-has-detail) .sidebar) { display: none; }
  :global(.app-root:has(.entries-has-detail) .workspace-surface) { border: 0; border-radius: 0; }
}

.tab-count { display: inline-block; background: none; color: var(--text-muted); font-size: var(--text-xs); padding: 0; margin-left: 4px; font-weight: 500; line-height: 14px; }

/* 分类浮层的选项列表独立滚动。 */
.tab-pop { width: 100%; display: flex; flex-direction: column; gap: var(--space-1); }
.tab-pop-search {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 26px;
  padding: 0 8px;
  color: var(--text-muted);
  background: var(--bg-mono-chip);
  border-radius: var(--radius-tag);
}
.tab-pop-search input {
  flex: 1;
  min-width: 0;
  border: none;
  background: none;
  padding: 0;
  outline: none;
  font-family: inherit;
  font-size: var(--text-sm);
  color: var(--text);
}
.tab-pop-list { max-height: 192px; overflow-y: auto; scrollbar-gutter: stable; }
.tab-pop-list .tag-opt { height: 28px; padding-inline: 9px; border-radius: 6px; font-size: var(--text-label); justify-content: space-between; }
.tab-pop-list .tag-opt + .tag-opt { margin-top: 6px; }
.tab-label { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tab-count-group { flex: none; }
.tab-pop-list .pop-item.on { background: var(--accent-soft); color: var(--accent); font-weight: 600; }
.tab-pop-empty { padding: var(--space-2) 8px; font-size: var(--text-sm); color: var(--text-muted); text-align: center; }

/* 卡皮、双行壳（.row1/.row2）、24px 档、右下动作浮岛与勾选全在 global.css 的 .grid-card 一节；
   这里只留收藏卡自己的字档与配色 */
.entry-card.selected .ec-name,
.entry-card.selected .ec-cat { color: var(--text-brand); }

/* 名字：14px，字重跟随卡片角色；分类点靠右 */
.ec-name {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--text-base);
  font-weight: 500;
  letter-spacing: normal;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  transition: color var(--transition);
}
/* 副址行使用等宽 12px，整条地址可在详情查看。 */
.ec-domain {
  flex: 0 1 auto;
  min-width: 0;
  font: var(--text-xs)/1.35 var(--font-mono);
  color: var(--text-3);
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
/* .empty-state/.empty-icon/.empty-title/.empty-desc 走 global.css 的统一规范，
   此处不再重复声明，避免局部副本和全局定义漂移 */

.entries-list-pane .card-grid { grid-template-columns: minmax(0, 1fr); gap: 0; margin: 0; padding: 0; }
.entries-list-pane .skeleton-card { min-height: 57px; padding: 10px 12px; gap: 4px; border: 0; border-bottom: 1px solid var(--border-subtle); border-radius: 0; }
.entries-list-pane .skeleton-line { max-width: 100%; }
.skeleton-line.name { width: 132px; }
.skeleton-line.foot { width: 168px; }

</style>
