<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import type { LocalPath } from '../../types'
import AppIcon from '../shared/AppIcon.vue'

const props = defineProps<{ paths: LocalPath[]; loading: boolean }>()

const panel = ref<HTMLElement | null>(null)
let tempSeq = 0
const activePaths = computed(() => props.paths.filter(path => !path.isDeleted))

async function addPath(focus = true) {
  const id = `temp-${++tempSeq}`
  props.paths.push({ id, path: '', label: '', notes: '', isNew: true, isDeleted: false, dirty: false })
  if (focus) {
    await nextTick()
    panel.value?.querySelector<HTMLInputElement>(`[data-path-id="${id}"] input`)?.focus()
  }
}

function removePath(path: LocalPath) {
  if (path.isNew) props.paths.splice(props.paths.indexOf(path), 1)
  else path.isDeleted = true
}

if (!props.loading && !activePaths.value.length) void addPath(false)
</script>

<template>
  <section ref="panel" class="panel entry-paths-editor" aria-label="常用子路径">
    <header class="paths-header">
      <span>子路径（内联编辑）</span>
      <button class="btn-secondary path-button" type="button" :disabled="loading" @click="addPath()">+ 添加子路径</button>
    </header>
    <p v-if="loading" class="paths-loading" role="status">正在读取子路径…</p>
    <div v-else-if="activePaths.length" class="paths-body">
      <div v-for="(path, index) in activePaths" :key="path.id" class="path-row entry-path-edit" :data-path-id="path.id">
        <input v-model="path.label" placeholder="路径标签（如 Issues）" :aria-label="`路径 ${index + 1} 标签`" maxlength="20"
          @input="path.dirty = true" @keydown.enter.exact.prevent="addPath()" />
        <input v-model="path.path" class="url-mono" placeholder="/issues" :aria-label="`路径 ${index + 1} 地址`"
          @input="path.dirty = true" @keydown.enter.exact.prevent="addPath()" />
        <button class="path-button remove-path" type="button" title="删除路径" :aria-label="`删除路径 ${index + 1}`"
          @click="removePath(path)"><AppIcon name="x" :size="14" /></button>
      </div>
    </div>
  </section>
</template>

<style scoped>
.entry-paths-editor { min-width: 0; border: 1px solid var(--border); border-radius: 10px; background: var(--surface); box-shadow: var(--rim); }
.paths-header { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 9px 14px; font-size: var(--text-label); color: var(--text-secondary); }
.paths-loading { margin: 0; padding: 10px 14px; font-size: var(--text-description); color: var(--text-muted); }
.paths-body { display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; border-top: 1px solid var(--border); }
.path-row { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1.3fr) auto; gap: 8px; align-items: center; }
.path-row input {
  width: 100%; min-width: 0; height: 30px; padding: 0 10px; font-size: var(--text-xs);
  color: var(--text); background: var(--input-bg);
  border: 1px solid var(--border); border-radius: var(--radius-sm); outline: none;
  transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
}
.path-row input:focus { border-color: var(--accent); box-shadow: var(--focus-ring); }
.url-mono { font-family: var(--font-mono); }
.path-button { display: inline-flex; align-items: center; justify-content: center; height: 30px; min-height: 30px; padding-inline: 8px; border-radius: var(--radius-sm); white-space: nowrap; font-size: var(--text-xs); }
.paths-header .path-button { min-height: 24px; height: 24px; }
.remove-path { border: 1px solid transparent; background: var(--danger-soft); color: var(--danger); cursor: pointer; }
.remove-path:hover { border-color: var(--danger); }
@media (max-width: 760px) {
  .path-row { grid-template-columns: minmax(0, 1fr) auto; gap: 6px 8px; }
  .path-row input:first-child { grid-column: 1 / -1; }
  .path-row input, .path-row .path-button, .paths-header .path-button { min-height: 32px; }
}
</style>
