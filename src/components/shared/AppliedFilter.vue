<script setup lang="ts">
import { useListFilter, type SearchMode } from '../../composables/useListFilter'
import type { RecordModule } from '../layout/workspaceSearch'
import AppIcon from './AppIcon.vue'

const props = defineProps<{ module: RecordModule; mode?: SearchMode }>()
const query = defineModel<string>({ required: true })
const emit = defineEmits<{ mode: [mode: SearchMode] }>()
useListFilter(() => ({
  module: props.module, mode: props.mode, query: query.value,
  apply(value, mode) {
    if (mode) emit('mode', mode)
    query.value = value
  },
}))
</script>

<template>
  <button v-if="query" type="button" class="applied-filter" :title="'清除筛选 · ' + query" aria-label="清除关键词筛选" @click="query = ''">
    <span>{{ mode === 'content' ? '正文 · ' : '' }}{{ query }}</span><AppIcon name="x" :size="13" />
  </button>
</template>

<style scoped>
.applied-filter {
  display: inline-flex; align-items: center; gap: 5px; max-width: min(160px, 23vw); min-width: 0;
  height: var(--workspace-button-height, 32px); border: 0; border-radius: var(--radius-sm);
  padding-inline: 8px; background: var(--accent-soft); color: var(--text-brand); cursor: pointer;
}
.applied-filter span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.applied-filter svg { flex: none; }
</style>
