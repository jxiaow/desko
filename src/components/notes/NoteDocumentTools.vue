<script setup lang="ts">
import { ref } from 'vue'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { fontRange, lineHeights, measures, noteTypography as prefs, resetNoteTypography } from '../../services/noteTypography'
import PopoverMenu from '../shared/PopoverMenu.vue'
import AppIcon from '../shared/AppIcon.vue'

export interface NoteHeading { index: number; level: number; text: string }
defineProps<{ headings: NoteHeading[] }>()
const emit = defineEmits<{ jump: [item: NoteHeading] }>()
const menu = ref<'toc' | 'style' | null>(null)
const tocButton = ref<HTMLButtonElement | null>(null)
const styleButton = ref<HTMLButtonElement | null>(null)
const panel = ref<HTMLElement | null>(null)
const { trapFocus } = useDialogFocus(panel, {
  when: () => !!menu.value, initialFocus: '.note-toc-item, [aria-label="减小字号"]',
})

function jump(item: NoteHeading) {
  menu.value = null
  emit('jump', item)
}
</script>

<template>
  <div class="note-doc-tools">
    <button v-if="headings.length >= 2" ref="tocButton" type="button" aria-label="目录大纲" title="目录大纲"
      :aria-expanded="menu === 'toc'" aria-haspopup="dialog" @click="menu = menu === 'toc' ? null : 'toc'">
      <AppIcon name="bulletlist" :size="14" />目录
    </button>
    <button ref="styleButton" class="note-type-btn" type="button" title="笔记排版" aria-label="笔记排版"
      :aria-expanded="menu === 'style'" aria-haspopup="dialog" @click="menu = menu === 'style' ? null : 'style'">Aa</button>
    <PopoverMenu v-if="menu" :anchor="menu === 'toc' ? tocButton : styleButton" :width="282" :max-height="396"
      role="dialog" :aria-label="menu === 'toc' ? '笔记目录大纲' : '笔记排版'" @close="menu = null">
      <div ref="panel" tabindex="-1" @keydown.tab="trapFocus">
        <div v-if="menu === 'toc'" class="note-toc-list">
          <button v-for="item in headings" :key="item.index" type="button" class="note-toc-item"
            :data-level="item.level" :title="item.text" @click="jump(item)">{{ item.text }}</button>
        </div>
        <div v-else class="note-type-panel">
          <header><strong>笔记排版</strong><button type="button" @click="resetNoteTypography">恢复默认</button></header>
          <div class="type-row" role="group" aria-label="正文字号">
            <span>字号</span>
            <div class="type-choices">
              <button type="button" aria-label="减小字号" :disabled="prefs.size <= fontRange.min" @click="prefs.size--">−</button>
              <output>{{ prefs.size }} px</output>
              <button type="button" aria-label="增大字号" :disabled="prefs.size >= fontRange.max" @click="prefs.size++">＋</button>
            </div>
          </div>
          <div class="type-row" role="group" aria-label="行距">
            <span>行距</span>
            <div class="type-choices">
              <button v-for="opt in lineHeights" :key="opt.value" type="button" :aria-pressed="prefs.height === opt.value"
                @click="prefs.height = opt.value">{{ opt.label }}</button>
            </div>
          </div>
          <div class="type-row type-width" role="group" aria-label="正文宽度">
            <span>宽度</span>
            <div class="type-choices">
              <button v-for="opt in measures" :key="opt.value" type="button" :aria-pressed="prefs.measure === opt.value"
                @click="prefs.measure = opt.value">{{ opt.label }}</button>
            </div>
          </div>
          <label class="type-wrap"><input v-model="prefs.wrapCode" type="checkbox">代码块自动换行</label>
          <small>仅在当前设备的阅读和编辑界面生效</small>
        </div>
      </div>
    </PopoverMenu>
  </div>
</template>

<style scoped>
.note-doc-tools { display: flex; flex: none; gap: 3px; }
.note-doc-tools > button, .note-toc-item, .note-type-panel button {
  background: transparent; color: var(--text-secondary); font: inherit; font-size: var(--text-xs);
  border: 0; border-radius: var(--radius-sm); cursor: pointer;
}
.note-doc-tools > button { display: inline-flex; align-items: center; gap: 4px; height: 26px; padding: 0 7px; }
.note-doc-tools > .note-type-btn { font-size: 15px; font-weight: 600; letter-spacing: -.04em; }
.note-doc-tools > button:is(:hover, [aria-expanded="true"]), .note-toc-item:hover,
.note-type-panel button:hover:not(:disabled) { color: var(--text); background: var(--hover-bg); }
.note-toc-list { display: grid; gap: 2px; }
.note-toc-item { min-width: 0; padding: 7px 10px; text-align: left; white-space: nowrap; text-overflow: ellipsis; overflow: hidden; }
.note-toc-item[data-level="1"] { color: var(--text); font-weight: var(--weight-semibold); }
.note-toc-item[data-level="2"] { padding-inline-start: 18px; }
.note-toc-item[data-level="3"] { padding-inline-start: 32px; }
.note-type-panel { display: grid; gap: 10px; padding: 8px 10px; font-size: var(--text-sm); color: var(--text); }
.note-type-panel header, .type-row { display: flex; align-items: center; justify-content: space-between; }
.note-type-panel header button { color: var(--text-brand); padding: 4px; }
.type-choices { display: grid; grid-template-columns: repeat(3, 1fr); width: 190px; gap: 2px; padding: 2px; border-radius: var(--radius-md); background: var(--seg-bg); }
.type-choices :is(button, output) { min-height: 28px; display: grid; place-items: center; font-variant-numeric: tabular-nums; }
.type-choices button[aria-pressed="true"] { color: var(--text-1); background: var(--surface-2); box-shadow: var(--rim); font-weight: var(--weight-semibold); }
.type-choices button:not([aria-pressed]) { font-size: 17px; }
.type-choices button:disabled { opacity: .45; cursor: default; }
.type-wrap { display: flex; align-items: center; gap: 7px; min-height: 28px; cursor: pointer; }
.type-wrap input { accent-color: var(--accent); }
.note-type-panel small { font-size: var(--text-xs); color: var(--text-secondary); }
@media (max-width: 760px) {
  .note-doc-tools > button { min-height: 36px; }
  .type-width { display: none; }
  .type-choices button, .type-wrap, .note-toc-item { min-height: 40px; }
}
</style>
