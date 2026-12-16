<script setup lang="ts">
import { isIgnored } from './advice'
import DiskActions from './DiskActions.vue'
import OptionSelect from "../shared/OptionSelect.vue"
import { computed, onMounted, ref, shallowRef, watch } from 'vue'
import { disk, ranked, size, type ManualItem, type Branch, type Preview } from '../../services/api/disk'
import { fileType, isProtected, libraryRoot } from './analysis'

const emit = defineEmits<{ batch:[items:ManualItem[], permanent:boolean]; action: [name:string,item:ManualItem]; rule: [folder: string] }>()
const props = defineProps<{ busy:boolean; ignored:string[]; drive: string; preview: Preview; initialFolder?: string; initialFile?: string }>()
const trail = ref<{ id: number; name: string }[]>([{ id: 0, name: props.drive }])
const current = shallowRef<Branch | undefined>(props.preview.root)
const loading = ref(false)
const error = ref('')
const query = ref(props.initialFile ?? '')
const filter = ref('')
const minimum = ref(100)
const limit = ref(50)
type Row = ManualItem & { name:string; folder?:number; kind:string; unreadable?:boolean }
const large = ref(!!props.initialFile)
const showProtected = ref(false)
const direct = shallowRef<[string, number, boolean][]>([])
const selected = ref<string[]>([])
const total = computed(() => current.value?.total ?? 0)
const folderId = computed(() => trail.value[trail.value.length-1].id)
const basename = (path:string) => path.slice(path.lastIndexOf('\\')+1)
function visible(path:string, locked=false) {
  return !isIgnored(path, props.ignored) && (showProtected.value || !(locked || isProtected(path)))
}
const prefix = computed(() => props.drive + trail.value.slice(1).map(t => t.name + '\\').join(''))
const local = computed(() => {
  const rows:Row[] = []
  for (const child of current.value?.children ?? []) {
    const path = prefix.value + child.name
    if (!visible(path,child.unreadable)) continue
    rows.push({...child,path,folder:child.id,target:{folder:child.id},
      protected: child.unreadable || libraryRoot(path) || isProtected(path),
      kind:child.unreadable ? '无法读取' : '目录 · '+child.count.toLocaleString()+' 个文件'})
  }
  direct.value.forEach(([path,bytes,locked], index) => {
    if (visible(path,locked)) rows.push({path,bytes,name:basename(path),kind:fileType(path),
      protected:locked || isProtected(path),target:{file:[folderId.value,index]}})
  })
  return rows.sort((a,b) => b.bytes-a.bytes)
})
const data = computed(() => props.preview.large
  .map(([path, bytes], index):Row => ({ path, bytes, kind:fileType(path),name:basename(path),
    protected:isProtected(path),target:{large:index} }))
  .filter(file => file.path.startsWith(prefix.value) && visible(file.path)))
function forward(name:string,item:ManualItem) { emit('action',name,item) }
const matching = computed(() => {
  const needle = query.value.toLowerCase().trim()
  return data.value.filter(file => file.bytes >= minimum.value * 1024 ** 2 &&
    file.path.toLowerCase().includes(needle))
})
const summary = computed(() => {
  const totals: Record<string, number> = {}
  for (const file of matching.value) totals[file.kind] = (totals[file.kind] ?? 0) + file.bytes
  return ranked(totals)
})
const files = computed(() => filter.value ? matching.value.filter(file => file.kind === filter.value) : matching.value)
function clearFilters() {
  filter.value = query.value = ''
  minimum.value = 100
}
const results = computed(() => large.value ? files.value : local.value)
const rows = computed(() => results.value.slice(0,limit.value))
const eligible = computed(() => rows.value.filter(row => !row.protected))
const picked = computed(() => eligible.value.filter(row => selected.value.includes(row.path)))
const all = computed(() => eligible.value.slice(0,100).map(row => row.path))
const locked = computed(() => props.busy || loading.value)
watch([results,large,showProtected], () => { selected.value=[]; limit.value=50 })
let navigation = 0
async function navigate(next:typeof trail.value, refresh=false) {
  if (loading.value && !refresh) return
  const request = ++navigation
  const {token,root} = props.preview
  loading.value=true
  error.value=''
  selected.value=[]
  try {
    let id=next[next.length-1].id
    let branch=root
    while (id !== 0) {
      try {
        branch=await disk<Branch>('branch',{token,id})
        break
      } catch (e) {
        // An ancestor may have been removed from the queue in the other tab.
        if (!refresh || !String(e).includes('找不到目录')) throw e
        next=next.slice(0,-1)
        id=next[next.length-1].id
      }
    }
    if (request !== navigation) return
    if (id !== folderId.value) clearFilters()
    current.value=branch
    trail.value=next
    direct.value=[]
    const files=await disk<[string,number,boolean][]>('files',{token,id})
    if (request === navigation) direct.value=files
  } catch(e) { if (request === navigation) error.value=String(e) }
  finally { if (request === navigation) loading.value=false }
}
watch(()=>props.preview.token,()=>{
  direct.value=[]
  current.value=undefined
  void navigate(trail.value,true)
})
onMounted(() => {
  const row=current.value?.children.find(child => props.drive + child.name === props.initialFolder)
  void navigate(row ? [...trail.value,{id:row.id,name:row.name}] : trail.value)
})
</script>
<template>
  <section class="analysis" :aria-busy="loading">
    <header>
      <nav aria-label="目录路径">
        <button v-for="(crumb,i) in trail" :key="crumb.id" :aria-label="crumb.name" :disabled="locked || i===trail.length-1"
          @click="navigate(trail.slice(0,i+1))">{{ crumb.name }}</button>
      </nav>
      <span>{{ size(total) }}</span>
      <button v-if="trail.length>1" class="btn-secondary" :disabled="locked" @click="emit('rule',prefix.slice(0,-1))">为此目录新建规则</button>
    </header>
    <div class="chips">
      <button :aria-pressed="!large" @click="large=false">本层内容</button>
      <button :aria-pressed="large" @click="large=true">大文件 · 含子目录</button>
      <label><input type="checkbox" v-model="showProtected"> 显示受保护项</label>
    </div>
    <template v-if="large">
    <header class="search">
      <input v-model="query" type="search" aria-label="搜索大文件" placeholder="搜索文件名或路径">
      <OptionSelect aria-label="最小文件大小" :model-value="minimum" @update:model-value="minimum = Number($event)"
        :options="[100,500,1024,5120,10240].map(value => ({value, label:'≥ ' + size(value * 1024 ** 2)}))" :menu-width="168"/>
    </header>
    <div class="chips" role="group" aria-label="大文件分类">
      <button :aria-pressed="!filter" @click="filter=''">全部 {{ matching.length }}</button>
      <button v-if="filter && !summary.some(([k]) => k === filter)" aria-pressed="true" @click="filter=''">{{ filter }} · 0 项 ×</button>
      <button v-for="[kind, bytes] in summary" :key="kind" :aria-pressed="filter === kind" @click="filter=kind">{{ kind }} · {{ size(bytes) }}</button>
    </div>
    <p>{{ files.length ? '匹配 ' + files.length + ' 项 · ' + size(files.reduce((s,f) => s + f.bytes,0)) : data.length ? '没有匹配的文件，请调整筛选条件。' : '此目录下没有扫描到 ≥ 100 MiB 的文件。' }}
      <button v-if="query || filter || minimum !== 100" class="clear" @click="clearFilters">清除筛选</button></p>
    </template>
    <p v-if="error" role="alert">{{ error }} <button class="btn-secondary" :disabled="locked" @click="navigate(trail)">重试</button></p>
    <p v-if="loading" role="status">正在读取目录…</p>
    <p v-else-if="!large && !rows.length && !error">没有可显示的项目，可尝试显示受保护项。</p>
    <div v-if="rows.length" role="group" aria-label="目录列表">
      <div class="tools">
        <label><input type="checkbox" :disabled="locked || !all.length" :checked="!!all.length && all.every(path=>selected.includes(path))"
          :indeterminate="!!picked.length && !all.every(path=>selected.includes(path))" @change="selected=all.every(path=>selected.includes(path)) ? [] : all">
          {{ picked.length ? '已选 '+picked.length+' 项 · '+size(picked.reduce((s,r)=>s+r.bytes,0)) : eligible.length>100 ? '选择前 100 项' : '选择本页可操作项' }}</label>
        <button class="btn-secondary" :disabled="locked || !picked.length" @click="emit('batch',picked,false)">移入回收站</button>
        <button class="btn-secondary danger" :disabled="locked || !picked.length" @click="emit('batch',picked,true)">永久删除</button>
      </div>
      <div class="list">
        <div v-for="row in rows" :key="row.path" class="entry" :class="{picked:selected.includes(row.path)}">
          <input type="checkbox" v-model="selected" :value="row.path" :aria-label="'选择 '+row.name"
            :disabled="locked || row.protected || (picked.length>=100 && !selected.includes(row.path))">
          <div class="identity" :title="row.path">
            <button v-if="row.folder && !row.unreadable" :disabled="locked" :aria-label="row.name"
              @click="navigate([...trail,{id:row.folder,name:row.name}])">{{ row.name }} ›</button>
            <strong v-else>{{ row.name }}</strong>
            <small>{{ row.kind }}{{ row.protected ? ' · 受保护' : '' }}{{ large ? ' · '+row.path.slice(0,-row.name.length) : '' }}</small>
          </div>
          <div class="bar"><i :style="{width:Math.min(100,100*row.bytes/(total||1))+'%'}"/></div>
          <span>{{ size(row.bytes) }}</span>
          <DiskActions :item="row" :busy="locked" @action="forward"/>
        </div>
        <button class="btn-secondary" v-if="results.length>limit" @click="limit+=50">显示更多</button>
      </div>
    </div>
  </section>
</template>
<style scoped>
.analysis { background:var(--panel-bg); border:1px solid var(--border); border-radius:10px; padding:16px; margin-bottom:14px; min-width:0 }
header,nav,.chips,.identity button { display:flex; align-items:center; gap:10px }
header,.chips,nav { flex-wrap:wrap }
nav { margin:0 auto 0 0; font-size:var(--text-base) }
button:where(:not(.opt-trigger,.btn-secondary,.danger)) { background:transparent; color:inherit; font:inherit; border:0; cursor:pointer; border-radius:6px }
button:disabled { cursor:default; opacity:1 }
nav button { color:var(--accent); padding:4px }
nav button:last-child { font-weight:600; color:var(--text) }
nav button + button::before { content:'›'; margin-right:12px; color:var(--text-muted) }
button.clear { color:var(--text-brand); padding:4px 8px }
button.clear:hover { background:var(--hover) }
nav button { max-width:100%; overflow-wrap:anywhere }
small,p { font-size:var(--text-xs); color:var(--text-muted) }
p { margin:10px 0 0; line-height:1.7 }
input[type=search],.chips button { border:1px solid var(--border); background:var(--panel-bg); padding:6px 9px }
.chips { margin-top:12px; gap:6px }
.chips button[aria-pressed=true] { color:var(--accent); background:var(--accent-soft); border-color:var(--accent-light) }
.search,.tools { margin-top:12px }
.chips label,.tools label { display:flex; align-items:center; gap:7px }
.chips label { margin-left:auto }
.tools label { margin-right:auto }
.tools,.entry { display:flex; align-items:center; gap:12px; padding:10px 6px; border-bottom:1px solid var(--border) }
.tools { flex-wrap:wrap }
input[type=checkbox] { accent-color:var(--accent); margin:0 }
.list { max-height:52vh; overflow:auto }
.identity { flex:1; min-width:0; overflow-wrap:anywhere }
.identity button { padding:0; text-align:left; color:var(--accent); font-weight:600; overflow-wrap:anywhere }
.identity small { display:block; margin-top:4px }
.entry:hover { background:var(--hover) }
.picked { background:var(--accent-soft) }
.entry span { min-width:82px; text-align:right; font-variant-numeric:tabular-nums }
.bar { width:18%; height:5px; background:var(--border); border-radius:4px }
.bar i { display:block; height:100%; background:var(--accent); border-radius:inherit }
.danger:enabled { color:var(--danger,#e46565) }
@media(max-width:720px){ .bar { display:none } .entry { gap:7px } }
</style>
