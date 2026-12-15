<script setup lang="ts">
import { isIgnored } from './advice'
import DiskActions from './DiskActions.vue'
import OptionSelect from "../shared/OptionSelect.vue"
import { computed, onMounted, ref, shallowRef, watch } from 'vue'
import { disk, ranked, size, type ManualItem, type Branch, type Child, type Preview, type Snapshot } from '../../services/api/disk'
import { fileType, treemap } from './analysis'

const emit = defineEmits<{ action: [name:string,item:ManualItem]; rule: [folder: string] }>()
const folderLimit = ref(100)
const props = defineProps<{ busy:boolean; ignored:string[]; drive: string; snapshot: Snapshot; preview?: Preview; initialFolder?: string; initialFile?: string }>()
const trail = ref<{ id: number; name: string }[]>([{ id: 0, name: props.drive }])
const current = shallowRef(props.preview?.root)
const loading = ref(false)
const error = ref('')
const focus = ref<number>()
const query = ref(props.initialFile ?? '')
const filter = ref('')
const minimum = ref(100)
const limit = ref(50)
const folders = computed(() => {
  if (!current.value) return ranked(props.snapshot.folders).map(([name,bytes], index): Child => ({ id: -3-index, name, bytes, count: 0 }))
  const { children, direct } = current.value
  if (!direct) return children
  return [...children, { id: -1, name: '本层文件', bytes: direct, count: 0 }].sort((a,b) => b.bytes-a.bytes)
})
const total = computed(() => current.value?.total ?? folders.value.reduce((n,r) => n + r.bytes,0))
const tiles = computed(() => treemap(folders.value))
const prefix = computed(() => props.drive + trail.value.slice(1).map(t => t.name + '\\').join(''))
const data = computed(() => (props.preview?.large ?? props.snapshot.files)
  .map(([path, bytes], index) => ({ path, bytes, kind: fileType(path), index }))
  .filter(file => (trail.value.length === 1 || file.path.startsWith(prefix.value)) && !isIgnored(file.path, props.ignored)))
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
watch([query, filter, minimum], () => { limit.value = 50 })
const percent = (n: number) => (total.value ? 100 * n / total.value : 0).toFixed(1) + '%'
const colors = ['var(--accent)', '#427bca', '#8a65cb', '#b1792e', '#238f95', '#bf627d']
const indexColor = (i: number) => colors[i % colors.length]
function color(row: Child) {
  const i = tiles.value.findIndex(t => t.item.id === row.id)
  return i < 0 || row.id === -2 ? 'var(--text-muted)' : indexColor(i)
}
async function navigate(next: typeof trail.value) {
  if (!props.preview || loading.value) return
  loading.value = true
  error.value = ''
  try {
    const id = next[next.length-1].id
    current.value = id === 0 ? props.preview.root : await disk<Branch>('branch', { token: props.preview.token, id })
    folderLimit.value = 100
    trail.value = next
    clearFilters()
    focus.value = undefined
    limit.value = 50
  } catch (e) { error.value = String(e) }
  finally { loading.value = false }
}
function enter(row: Child) {
  if (row.id > 0 && !row.unreadable) void navigate([...trail.value, { id: row.id, name: row.name }])
}
onMounted(() => {
  const row = current.value?.children.find(child => props.drive + child.name === props.initialFolder)
  if (row) enter(row)
  if (props.initialFile) filePanel.value?.scrollIntoView({ block: 'nearest' })
})
const filePanel = ref<HTMLElement>()
</script>
<template>
  <section class="analysis" :aria-busy="loading">
    <header>
      <nav aria-label="目录路径">
        <button v-for="(crumb, i) in trail" :key="crumb.id" :disabled="loading || i === trail.length-1"
          @click="navigate(trail.slice(0,i+1))">{{ crumb.name }}</button>
      </nav>
      <DiskActions v-if="preview && trail.length > 1 && !isIgnored(prefix.slice(0,-1),ignored)" :busy="busy || loading"
        :item="{target:{folder:trail[trail.length-1].id},path:prefix.slice(0,-1),bytes:total}" @action="forward"/>
      <button v-if="trail.length > 1" class="btn-secondary" :disabled="loading" @click="emit('rule', prefix.slice(0,-1))">为此目录新建规则</button>
      <span>{{ size(total) }} <template v-if="current"> · {{ current.count.toLocaleString() }} 个文件</template></span>
    </header>
    <p v-if="loading" role="status">正在读取目录…</p>
    <p v-if="!current">历史快照仅保留根目录前 100 项和最大 50 个文件，重新扫描可逐级查看。</p>
    <p v-if="error" role="alert">{{ error }}</p>
    <div class="panes">
      <div class="map" role="group" aria-label="磁盘占用矩形树图">
        <button v-for="{item, x, y, w, h} in tiles" :key="item.id"
          :style="{ left:x+'%', top:y+'%', width:w+'%', height:h+'%', '--paint':color(item) }"
          :title="item.name + ' · ' + size(item.bytes) + ' · ' + percent(item.bytes)"
          :disabled="item.id < 0 || item.unreadable || loading" :class="{ lit: focus === item.id }"
          @focus="focus=item.id" @blur="focus=undefined" @mouseenter="focus=item.id" @mouseleave="focus=undefined" @click="enter(item)">
          <strong>{{ item.name }}</strong><span v-if="h > 16">{{ size(item.bytes) }}</span>
        </button>
        <p v-if="!tiles.length">暂无可统计的文件</p>
      </div>
      <div :key="prefix" class="list" role="group" aria-label="目录列表">
        <button v-for="row in folders.slice(0, folderLimit)" :key="row.id" :disabled="row.id < 0 || row.unreadable || loading"
          :class="{ lit:focus === row.id }" :title="row.name" @click="enter(row)"
          @focus="focus=row.id" @blur="focus=undefined" @mouseenter="focus=row.id" @mouseleave="focus=undefined">
          <i :style="{background:color(row)}"/><span>{{ row.name }}</span>
          <small>{{ row.unreadable ? '无法访问' : percent(row.bytes) }}</small>
          {{ size(row.bytes) }} <b>{{ row.id > 0 && !row.unreadable ? '›' : '' }}</b>
        </button>
        <button v-if="folders.length > folderLimit" @click="folderLimit+=100">显示更多目录（还剩 {{ folders.length-folderLimit }} 项）</button>
        <p v-if="!folders.length">没有子目录或非空文件</p>
      </div>
    </div>
    <p>面积按文件逻辑大小计算。点击目录下钻，点击上方路径返回。「本层文件」只统计当前目录直属文件。</p>
  </section>
  <section ref="filePanel" class="analysis">
    <header>
      <h3>大文件 · 含子目录</h3>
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
    <div class="file" v-for="file in files.slice(0, limit)" :key="file.path"><small>{{ file.kind }}</small><span :title="file.path"><strong>{{ file.path.slice(file.path.lastIndexOf('\\') + 1) }}</strong><small>{{ file.path.slice(0,file.path.lastIndexOf('\\') + 1) }}</small></span>{{ size(file.bytes) }}
      <DiskActions v-if="preview" :item="{target:{large:file.index},path:file.path,bytes:file.bytes}" :busy="busy" @action="forward"/>
    </div>
    <button v-if="files.length > limit" class="btn-secondary" @click="limit+=50">显示更多</button>
  </section>
</template>
<style scoped>
.analysis { background:var(--panel-bg); border:1px solid var(--border); border-radius:10px; padding:16px; margin-bottom:14px; min-width:0 }
header,nav,.chips,.file,.list button { display:flex; align-items:center; gap:10px }
header,.chips,nav { flex-wrap:wrap }
h3,nav { margin:0 auto 0 0; font-size:var(--text-base) }
button:where(:not(.opt-trigger,.btn-secondary)),input { background:transparent; color:inherit; font:inherit; border:0; cursor:pointer; border-radius:6px }
button:disabled { cursor:default; opacity:1 }
nav button { color:var(--accent); padding:4px }
nav button:last-child { font-weight:600; color:var(--text) }
nav button + button::before { content:'›'; margin-right:12px; color:var(--text-muted) }
.panes { display:grid; grid-template-columns: 1.45fr 1fr; gap:16px; margin:14px 0 }
.map,.list { height:288px; min-width:0; overflow:auto }
.map { position:relative; overflow:hidden; background:var(--sunken); border-radius:8px }
.map button { position:absolute; display:flex; flex-direction:column; justify-content:center; align-items:flex-start; gap:4px; text-align:left; border:2px solid var(--panel-bg); overflow:hidden; padding:0; background:color-mix(in srgb,var(--paint) 24%,var(--panel-bg)); box-shadow:inset 0 0 0 1px color-mix(in srgb,var(--paint) 50%,transparent) }
.map button.lit,.map button:focus-visible { background:color-mix(in srgb,var(--paint) 40%,var(--panel-bg)) }
.map strong,.map span { width:100%; padding:0 10px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis }
.list button,.file { width:100%; min-height:40px; border-bottom:1px solid var(--border-subtle); padding:8px 5px }
.list button.lit,.chips button:hover { background:var(--hover) }
.list span,.file span { flex:1; min-width:0; text-align:left; overflow-wrap:anywhere }
.file span { user-select:text }
.file span small { display:block; margin-top:3px }
.file > small { width:6em }
button.clear { color:var(--text-brand); padding:4px 8px }
button.clear:hover { background:var(--hover) }
nav button { max-width:100%; overflow-wrap:anywhere }
.list i { width:9px; height:9px; border-radius:3px }
.list b { width:8px }
small,p { font-size:var(--text-xs); color:var(--text-muted) }
p { margin:10px 0 0; line-height:1.7 }
input,.chips button { border:1px solid var(--border); background:var(--panel-bg); padding:6px 9px }
.chips { margin-top:12px; gap:6px }
.chips button[aria-pressed=true] { color:var(--accent); background:var(--accent-soft); border-color:var(--accent-light) }
@media(max-width:1020px){.panes{ grid-template-columns:1fr }.list{height:auto;max-height:220px}}
</style>
