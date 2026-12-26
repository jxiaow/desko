<script setup lang="ts">
import { computed, ref } from 'vue'
import { size, type ManualItem, type TempFolder } from '../../services/api/disk'
import { isIgnored } from './advice'
import { isProtected } from './analysis'

const props = defineProps<{ folders: TempFolder[]; ignored: string[]; busy: boolean }>()
const emit = defineEmits<{
  reveal: [item: ManualItem]
  recycle: [items: ManualItem[]]
}>()
const picked = ref<number[]>([])
const folders = computed(() => props.folders.filter(row =>
  !isProtected(row.path) && !isIgnored(row.path, props.ignored)
  && !props.ignored.some(path => path.startsWith(row.path + '\\'))))
const selected = computed(() => folders.value.filter(row => picked.value.includes(row.id)))
const total = (rows: TempFolder[]) => size(rows.reduce((n, row) => n + row.bytes, 0))
const item = (row: TempFolder): ManualItem => ({
  target: { folder: row.id }, path: row.path, bytes: row.bytes,
})
</script>

<template>
  <details v-if="folders.length" class="temp-review">
    <summary>复核临时目录 · {{ folders.length }} 个 · {{ total(folders) }}</summary>
    <p>这些目录用途不明，请先定位并核对内容。仅列出闲置 48 小时、达到 64 MiB 的前 100 个目录，需单独确认整目录回收。</p>
    <div class="tools">
      <button v-if="selected.length" class="btn-secondary" :disabled="busy" @click="picked = []">清空目录选择</button>
      <button class="btn-secondary" :disabled="busy || !selected.length"
        @click="emit('recycle', selected.map(item))">检查并回收 {{ selected.length }} 个目录 · {{ total(selected) }}</button>
    </div>
    <div class="folders">
      <div class="folder" v-for="row in folders" :key="row.id">
        <label>
          <input type="checkbox" v-model="picked" :value="row.id" :disabled="busy || (picked.length >= 100 && !picked.includes(row.id))">
          <span>{{ row.path }}<small>用途待核对 · {{ row.count.toLocaleString() }} 个文件</small></span>
        </label>
        <strong>{{ size(row.bytes) }}</strong>
        <button class="btn-secondary" :disabled="busy" @click="emit('reveal', item(row))">定位</button>
      </div>
    </div>
  </details>
</template>

<style scoped>
.temp-review { margin:0 0 14px; background:var(--bg-surface); border:1px solid var(--border); border-radius:10px; padding:0 14px }
summary { cursor:pointer; color:var(--text-brand); padding:12px 0; font-weight:500 }
p, small { color:var(--text-secondary); line-height:1.6; font-size:var(--text-xs); margin:0 0 10px }
.tools, .folder, label { display:flex; align-items:center; gap:10px }
.tools { flex-wrap:wrap; margin-bottom:10px }
.folders { max-height:330px; overflow:auto }
.folder { padding:10px 0; border-top:1px solid var(--border-subtle) }
label { flex:1; min-width:0; cursor:pointer; overflow-wrap:anywhere }
input { accent-color:var(--accent); flex-shrink:0 }
small { display:block; margin:3px 0 0 }
</style>
