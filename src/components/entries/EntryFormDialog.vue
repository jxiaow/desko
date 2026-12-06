<script setup lang="ts">
import { computed, ref } from 'vue'
import type { Entry } from '../../types'
import EntryFields from './EntryFields.vue'
import { useEscapeClose } from '../../composables/useEscapeClose'

const props = defineProps<{ categories: string[]; entry: Entry | null }>()
const emit = defineEmits<{ close: []; saved: [id: string]; busy: [busy: boolean]; draft: [name: string] }>()
const title = computed(() => props.entry ? '编辑网址收藏' : '新增网址收藏')
const fields = ref<InstanceType<typeof EntryFields> | null>(null)
const busy = ref(false)
const close = () => { if (!busy.value) emit('close') }
const save = () => { if (!busy.value) void fields.value?.save() }
const dirty = computed(() => fields.value?.dirty === true)
useEscapeClose(() => { if (!dirty.value) close() }, undefined, { afterTarget: true })
defineExpose({ dirty })

function reportBusy(value: boolean) {
  busy.value = value
  emit('busy', value)
}
</script>

<template>
  <section class="entry-form-dialog entry-editor" :aria-label="title" :aria-busy="busy"
    @keydown.ctrl.enter.prevent="save" @keydown.meta.enter.prevent="save">
    <header class="entry-mobile-nav">
      <button class="entry-editor-back" type="button" aria-label="返回" :disabled="busy" @click="close">‹ 返回</button>
      <strong>{{ title }}</strong>
      <button class="entry-editor-save" type="button" :disabled="busy" @click="save">{{ busy ? '保存中…' : '保存' }}</button>
    </header>
    <div class="entry-editor-body">
      <h2 class="entry-editor-title">{{ title }}<span v-if="entry"> · {{ entry.name }}</span></h2>
      <EntryFields ref="fields" :entry="entry" :categories="categories"
        @saved="emit('saved', $event)" @busy="reportBusy" @draft="emit('draft', $event)" />
    </div>
    <footer class="entry-editor-foot">
      <button class="btn-secondary" type="button" :disabled="busy" @click="close">取消</button>
      <button class="btn-primary" type="button" :disabled="busy" @click="save">{{ busy ? '正在保存…' : '保存条目' }}</button>
    </footer>
  </section>
</template>

<style scoped>
.entry-editor { flex: 1; display: flex; flex-direction: column; min-height: 0; }
.entry-editor-title { margin: 0 0 14px; padding-bottom: 12px; border-bottom: 1px solid var(--border); font-size: var(--text-lg); font-weight: var(--weight-semibold); overflow-wrap: anywhere; }
.entry-editor-body { flex: 1; min-height: 0; overflow-y: auto; padding: 22px 28px; }
.entry-editor-body > * { width: 100%; max-width: 780px; }
.entry-editor-foot { display: flex; justify-content: flex-end; gap: 8px; padding: 10px 28px; border-top: 1px solid var(--border); background: var(--stage-bg); flex-shrink: 0; }
.entry-editor-foot button { height: 30px; min-height: 30px; padding-inline: 14px; min-width: 0; font-size: var(--text-xs); border-radius: var(--radius-sm); white-space: nowrap; }
@media (max-width: 760px) {
  .entry-editor-body { padding: 14px; }
  .entry-editor-title, .entry-editor-foot { display: none; }
}
</style>
