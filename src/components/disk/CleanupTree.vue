<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { size, type Candidate } from '../../services/api/disk'
import { explain, quickKinds } from './advice'
import AppIcon from '../shared/AppIcon.vue'

type Entry = Candidate & { index: number }
const props = defineProps<{
  rows: Entry[]
  selected: number[]
  folderLevel?: boolean
  searching?: boolean
}>()
const emit = defineEmits<{ 'update:selected': [indices: number[]] }>()
const checked = computed(() => new Set(props.selected))
const expanded = ref(new Set<string>())
const limits = ref(new Map<string, number>())
const maxGroups = ref(50)
const filename = (path:string) => path.slice(path.lastIndexOf('\\') + 1)
const groups = computed(() => {
  const map = new Map<string, { name:string; files:Entry[]; bytes:number; count:number }>()
  for (const item of props.rows) {
    const name = props.folderLevel ? item.path.slice(0,item.path.lastIndexOf('\\')+1) || '当前目录' : item.kind
    const group = map.get(name) ?? { name, files:[], bytes:0, count:0 }
    group.files.push(item)
    group.bytes += item.bytes
    if (checked.value.has(item.index)) group.count++
    map.set(name,group)
  }
  const priority = (name:string) => props.folderLevel || quickKinds.includes(name) ? 0 : 1
  return [...map.values()].sort((a,b) => priority(a.name)-priority(b.name) || b.bytes-a.bytes)
})
function toggle(name:string) {
  if (!expanded.value.delete(name)) expanded.value.add(name)
}
function select(files:Entry[], enabled:boolean) {
  const next = new Set(checked.value)
  for (const file of files) {
    if (enabled) next.add(file.index)
    else next.delete(file.index)
  }
  emit('update:selected', [...next])
}
// For a unique search hit, reveal the file immediately.
watch(() => props.rows, rows => {
  if (props.searching && rows.length === 1 && groups.value[0]) expanded.value.add(groups.value[0].name)
}, { immediate:true })
</script>

<template>
  <div :class="folderLevel ? 'folders' : 'categories'">
    <div v-for="g in groups.slice(0,maxGroups)" :key="g.name" class="branch">
      <div class="summary" :class="{ picked:g.count > 0 }">
        <input type="checkbox" :aria-label="'选择' + (folderLevel ? '目录 ' : '类别 ') + g.name"
          :checked="g.count === g.files.length" :indeterminate="g.count > 0 && g.count < g.files.length"
          @change="select(g.files,g.count !== g.files.length)">
        <button :aria-expanded="expanded.has(g.name)" :aria-label="'查看明细 ' + g.name" @click="toggle(g.name)">
          <span class="description">
            <strong>{{ g.name }}</strong>
            <template v-if="!folderLevel">
              <span class="tag" :class="{ recommended:quickKinds.includes(g.name) }">{{ quickKinds.includes(g.name) ? '推荐' : '请核对' }}</span>
              <small>{{ explain(g.name) }}</small>
            </template>
          </span>
          <span class="count">{{ g.count ? g.count + ' / ' : '' }}{{ g.files.length }} 项</span>
          <b>{{ size(g.bytes) }}</b>
          <AppIcon class="arrow" name="chevDown" :size="13"/>
        </button>
      </div>
      <template v-if="expanded.has(g.name)">
        <CleanupTree v-if="!folderLevel" folder-level :rows="g.files" :selected="selected" :searching="searching"
          @update:selected="emit('update:selected',$event)"/>
        <div v-else class="files">
          <label v-for="file in g.files.slice(0,limits.get(g.name) ?? 50)" :key="file.index" :title="file.path">
            <input type="checkbox" :aria-label="filename(file.path)" :checked="checked.has(file.index)" @change="select([file],!checked.has(file.index))">
            <span>{{ filename(file.path) }}</span>{{ size(file.bytes) }}
          </label>
          <button v-if="g.files.length > (limits.get(g.name) ?? 50)" class="btn-secondary"
            @click="limits.set(g.name,(limits.get(g.name) ?? 50)+50)">显示更多文件</button>
        </div>
      </template>
    </div>
    <button v-if="groups.length > maxGroups" class="btn-secondary" @click="maxGroups+=50">显示更多目录</button>
  </div>
</template>

<style scoped>
.categories { border:1px solid var(--border); border-radius:10px; overflow:hidden }
.branch + .branch,.folders,.files { border-top:1px solid var(--border-subtle) }
.summary,.summary button,label { display:flex; align-items:center; gap:12px }
.summary { padding:0 14px }
.summary button { flex:1; min-width:0; cursor:pointer; background:none; border:0; color:inherit; text-align:left; font:inherit; padding:12px 0 }
.description,label span { flex:1; min-width:0; overflow-wrap:anywhere }
small { display:block; color:var(--text-secondary); line-height:1.55; margin-top:5px }
.tag { margin-left:8px; padding:2px 6px; border-radius:5px; background:var(--warning-soft); color:var(--warning); font-size:var(--text-xs) }
.recommended { color:var(--text-brand); background:var(--accent-soft) }
.count,.arrow { color:var(--text-muted); flex-shrink:0 }
b { min-width:90px; text-align:right; font-weight:600 }
[aria-expanded=true] .arrow { transform:rotate(180deg) }
.folders { background:var(--sunken); padding-left:28px }
.folders strong { font-weight:500 }
.folders button { padding-block:10px }
.files { padding:4px 16px 4px 42px; color:var(--text-secondary) }
label { padding:8px 0; cursor:pointer }
.summary:hover,label:hover { background:var(--hover) }
.picked { background:var(--accent-soft) }
input,button { scroll-margin-bottom:160px; }
input { accent-color:var(--accent); cursor:pointer; flex-shrink:0; margin:0; width:15px; height:15px }
@media(max-width:900px){.summary button { flex-wrap:wrap; gap:8px }.description{flex-basis:100%}.count {margin-right:auto}.folders{padding-left:14px}.files{padding-left:28px}}
</style>
