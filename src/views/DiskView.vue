<script setup lang="ts">
import AppIcon from '../components/shared/AppIcon.vue'
import OptionSelect from "../components/shared/OptionSelect.vue"
import { isIgnored, explain, selectionImpact, builtin, cacheProjects, cacheFolder, groupsFor, priorityDrive, suggestedIndices } from '../components/disk/advice'
import { diskAlerts, refreshDiskMonitor } from '../services/diskMonitor'
import { computed, watch, onBeforeUnmount, onMounted, ref, shallowRef, watchEffect } from 'vue'
import { useWorkspaceLayout, workspaceToolbarTarget } from '../components/layout/workspaceLayout'
import DiskActions from '../components/disk/DiskActions.vue'
import DiskAnalysis from '../components/disk/DiskAnalysis.vue'
import CleanupTree from '../components/disk/CleanupTree.vue'
import CleanupRules from '../components/disk/CleanupRules.vue'
import ConfirmDialog from '../components/shared/ConfirmDialog.vue'
import { usePageActive } from '../composables/usePageActive'
import { usePageHeadStore } from '../stores/pageHead'
import { disk, size, used, ranked, changes, type ManualItem, type Snapshot, type Preview } from '../services/api/disk'

defineOptions({ name: 'disk' })
const active = usePageActive()
const workspace = useWorkspaceLayout()
const head = usePageHeadStore()
watchEffect(() => { if (active.value) head.setHead('磁盘空间') })
const tabs = ['概览', '空间分析', '智能清理', '历史记录']
const tab = ref('概览')
const ruleFolder = ref('')
watch(tab, value => { if (value !== '智能清理') ruleFolder.value = '' })
function createRule(folder: string) {
  ruleFolder.value = folder
  tab.value = '智能清理'
}
const drives = ref<Record<string, [number, number]>>({})
const drive = ref('')
const history = shallowRef<Snapshot[]>([])
const preview = shallowRef<Preview>()
const selected = ref<number[]>([])
const confirming = ref(false)
const busy = ref('')
const progress = ref(0)
const message = ref('')
const wsl = ref<{ total: number; used: number; free: number }>()
const distros = ref<Record<string, string>>({})
const distro = ref('')
interface OfflineCheck {
  token: string
  rows: {name:string; path:string; reason:string | null}[]
}
const offline = shallowRef<OfflineCheck>()
const compactName = ref('')
const targetImage = computed(() => offline.value?.rows.find(row => row.name === compactName.value && row.reason === null))
const compactDialog = computed(() => ({
  show: !!compactName.value && active.value,
  title: '确认压缩离线虚拟磁盘？',
  message: compactName.value + ' · ' + targetImage.value?.path +
    '。请先备份重要数据，确保发行版已停止。压缩可能持续数分钟，期间请勿启动 WSL、退出 Desko 或关闭电脑。操作无法撤销。',
  actionLabel: '已备份，开始压缩',
}))
const limit = computed(() => diskAlerts.value.limits[drive.value] ?? 0)
const savingLimit = ref(false)
const lowSpace = computed(() => diskAlerts.value.low.includes(drive.value))
async function setLimit(value: number | string) {
  if (savingLimit.value) return
  savingLimit.value = true
  try {
    await refreshDiskMonitor([drive.value, Number(value)])
  } finally {
    savingLimit.value = false
  }
}
const period = ref(7)
const baseline = ref(1)
const latest = computed(() => history.value[0])
const prior = computed(() => history.value[baseline.value])
const series = computed(() => history.value.filter(s => s.at >= Date.now() - period.value * 86400000).reverse())
const first = computed(() => series.value.length > 1 ? series.value[0] : undefined)
const delta = (n: number) => (n > 0 ? '+' : '') + size(n)
const time = (at: number) => new Date(at).toLocaleString('zh-CN', { hour12: false })
const points = computed(() => {
  const values = series.value.map(used)
  const low = Math.min(...values)
  const range = Math.max(...values) - low
  return values.map((value, i) => [(series.value[i].at - series.value[0].at) * 900 / Math.max(1, latest.value.at - series.value[0].at), range ? 102 - (value - low) * 92 / range : 56])
})
const items = computed(() => preview.value?.items ?? [])
const ignored = ref<string[]>([])
const visibleItems = computed(() => items.value.map((item,index) => ({...item,index}))
  .filter(item => !isIgnored(item.path,ignored.value)))
const cleanable = computed(() => visibleItems.value.reduce((n, item) => n + item.bytes, 0))
const totalSelected = computed(() => selected.value.reduce((n, i) => n + items.value[i].bytes, 0))
const hiddenSelected = computed(() => {
  const shown = new Set(filtered.value.map(item => item.index))
  return selected.value.filter(index => !shown.has(index)).length
})
const capacity = computed(() => drives.value[drive.value])
const folders = computed(() => latest.value ? ranked(latest.value.folders) : [])
const growth = computed(() => first.value ? changes(latest.value, first.value, 'caches').filter(r => r[1] >= 1024 ** 3) : [])
const expanded = ref<'cache' | 'wsl' | ''>('')
const hasWsl = computed(() => Object.keys(distros.value).length > 0 || Object.keys(latest.value?.wsl ?? {}).length > 0)
const cacheSize = computed(() => caches.value.reduce((total, [,bytes]) => total + bytes, 0))
const category = ref('')
const caches = computed(() => latest.value ? ranked(latest.value.caches) : [])
const kinds = computed(() => [...new Set(caches.value.map(([path]) => path.split(' · ')[0]))])
const analysisVisit = ref(0)
const currentChanges = computed(() => prior.value ? {
  folders: changes(latest.value, prior.value, 'folders'),
  caches: changes(latest.value, prior.value, 'caches'),
} : { folders: [], caches: [] })
const biggestChange = computed(() => [...currentChanges.value.folders].sort((a,b) => Math.abs(b[1])-Math.abs(a[1]))[0])
const initialFolder = ref('')
const initialFile = ref('')
const group = ref('')
const scope = ref('')
const groups = computed(() => groupsFor(visibleItems.value))
const suggested = computed(() => groups.value.find(g => builtin(g.kind)) ?? groups.value[0])
const deficit = computed(() => Math.max(0, limit.value * 1024 ** 3 - (capacity.value?.[1] ?? 0)))
const matching = computed(() => {
  const prefix = cacheFolder(growth.value[0]?.[0] ?? '')
  return prefix ? visibleItems.value.filter(item => item.path.startsWith(prefix) && builtin(item.kind)) : []
})
const cacheCandidates = computed(() => {
  const totals = new Map<string, number>()
  for (const [label] of caches.value) {
    const prefix = cacheFolder(label)
    if (!prefix) continue
    const bytes = visibleItems.value.reduce((n, r) => r.path.startsWith(prefix) ? n + r.bytes : n, 0)
    if (bytes) totals.set(label, bytes)
  }
  return totals
})
function openCache(label: string) {
  if (cacheCandidates.value.has(label)) review('', cacheFolder(label))
  else {
    category.value = label.split(' · ')[0]
    tab.value = '空间分析'
    expanded.value = 'cache'
  }
}
const largest = computed(() => preview.value?.large[0])
function inspect(path = '', file = '') {
  expanded.value = ''
  analysisVisit.value++
  initialFolder.value = path
  initialFile.value = file
  tab.value = '空间分析'
}
function review(kind = '', folder = '') {
  group.value = kind
  projectPaths.value = []
  scope.value = folder
  search.value = ''
  onlySelected.value = false
  tab.value = '智能清理'
}
function compare() {
  if (first.value) baseline.value = history.value.indexOf(first.value)
  tab.value = '历史记录'
}
watch(tab, name => {
  if (name !== '空间分析') initialFolder.value = initialFile.value = ''
})
const search = ref('')
const onlySelected = ref(false)
const ordered = computed(() => [...visibleItems.value]
  .sort((a, b) => b.bytes - a.bytes))
const filtered = computed(() => {
  const needle = search.value.trim().toLowerCase()
  const checked = onlySelected.value ? new Set(selected.value) : undefined
  return ordered.value
    .filter(item => (!group.value || item.kind === group.value) && item.path.startsWith(scope.value) &&
      (!projectPaths.value.length || projectPaths.value.some(path => item.path.startsWith(path))) &&
      (!checked || checked.has(item.index)) &&
      (item.path.toLowerCase().includes(needle) || item.kind.toLowerCase().includes(needle)))
})
const recommended = computed(() => suggestedIndices(filtered.value,selected.value,0))
const quick = computed(() => deficit.value <= totalSelected.value ? [] :
  suggestedIndices(filtered.value, selected.value, deficit.value - totalSelected.value))
const selectedGroups = computed(() => groupsFor(selected.value.map(i => items.value[i])))
watch(selected, list => { if (!list.length) onlySelected.value = false }, { deep:true })
const selectedRisk = computed(() => selectionImpact(selected.value.map(i => items.value[i])))
const dialog = computed(() => ({
  show: confirming.value && active.value, title: '永久删除所选文件？', actionLabel: '永久删除',
  message: '已选 ' + selectedGroups.value.length + ' 个类别，共 ' + selected.value.length + ' 个文件，合计 ' + size(totalSelected.value) + (hiddenSelected.value ? '，含当前筛选未显示的 ' + hiddenSelected.value + ' 项' : '') + '。不会进入回收站。' + selectedRisk.value
}))

let timer: ReturnType<typeof setInterval> | undefined
async function task(label: string, fn: () => Promise<void>) {
  if (busy.value) return
  busy.value = label
  message.value = ''
  try { await fn() } catch (error) { message.value = String(error) }
  finally { clearInterval(timer); busy.value = '' }
}
function reset() {
  ignored.value = []
  failures.value = []
  projectPaths.value = []
  pending.value = undefined
  queue.value = []
  preview.value = undefined
  selected.value = []
  expanded.value = ''
  offline.value = undefined
  category.value = group.value = scope.value = initialFolder.value = initialFile.value = ''
  baseline.value = 1
  search.value = ''
  onlySelected.value = false
  compactName.value = ''
  confirming.value = false
}
async function readHistory() {
  reset()
  history.value = []
  history.value = await disk<Snapshot[]>('history', { drive: drive.value })
}
function rulesSaved() {
  reset()
  message.value = '规则已保存。请重新扫描以生成新的预览。'
}
function init() {
  return task('读取磁盘', async () => {
    drives.value = await disk('drives')
    drive.value = priorityDrive(drives.value, diskAlerts.value.limits)
    if (drive.value) await readHistory()
    else message.value = '未找到可用的本地磁盘'
  })
}
onMounted(init)
function cancel() { void disk('cancel').catch(e => { message.value = String(e) }) }
onBeforeUnmount(() => {
  clearInterval(timer)
  if (busy.value === '扫描中') cancel()
})
function scan() {
  return task('扫描中', async () => {
    reset()
    progress.value = 0
    timer = setInterval(() => { void disk<number>('progress').then(n => { progress.value = n }).catch(() => {}) }, 700)
    const result = await disk<Preview>('scan', { drive: drive.value })
    history.value = result.history
    preview.value = result
    drives.value[drive.value] = [latest.value.total, latest.value.free]
  })
}
const queue = ref<ManualItem[]>([])
const failures = ref<{path:string; reason:string}[]>([])
const projects = computed(() => cacheProjects(caches.value.filter(([key]) =>
  (!category.value || key.startsWith(category.value+' · ')) &&
  !isIgnored(cacheFolder(key).slice(0,-1),ignored.value)),cacheCandidates.value))
const projectPaths = ref<string[]>([])
function reviewProject(root:string, rows:{path:string}[]) {
  review('', root)
  projectPaths.value = rows.map(row => row.path+'\\')
}
type Plan = {ticket:string; rows:{path:string; files:number; bytes:number}[]}
const pending = shallowRef<Plan>()
const recycleDialog = computed(() => {
  const rows = pending.value?.rows ?? []
  return {
    show:active.value && !!pending.value, title:'移入回收站？', actionLabel:'移入回收站',
    message:'共 '+rows.reduce((n,row) => n+row.files,0)+' 个文件，含所选目录的全部内容。回收站仍占用空间。如 Windows 提示永久删除，请取消。操作后需重新扫描。\n\n'+
      rows.map(row => row.path+' · '+size(row.bytes)).join('\n')
  }
})
const notice = ref<HTMLElement>()
watch(message, value => { if (value) notice.value?.scrollIntoView({block:'nearest'}) }, {flush:'post'})
function manualAction(name:string,item:ManualItem) {
  if (!preview.value || busy.value) return
  const token = preview.value.token
  if (name === 'reveal') return task('打开所在位置',async () => { await disk('reveal',{token,target:item.target}) })
  if (name === 'recycle') return prepare([item])
  if (name === 'ignore') {
    ignored.value.push(item.path)
    queue.value = queue.value.filter(row => !isIgnored(row.path,ignored.value) && !isIgnored(item.path,[row.path]))
    selected.value = selected.value.filter(index => !isIgnored(items.value[index].path,ignored.value))
    message.value = '本次忽略此路径及其内容，磁盘占用统计保持不变。'
  } else if (name === 'queue') {
    if (!queue.value.some(row => row.path === item.path)) queue.value.push(item)
    message.value = '已加入回收列表。可继续添加，或前往智能清理检查。'
  }
}
function prepare(rows:ManualItem[]) {
  if (rows.some(row => ignored.value.some(path => isIgnored(path,[row.path])))) {
    message.value = '目录内含已忽略的项目。请改选子目录，或先恢复显示。'
    return
  }
  return task('检查文件占用和保护范围',async () => {
    pending.value = await disk<Plan>('prepareRecycle',{token:preview.value?.token,targets:rows.map(row => row.target)})
  })
}
async function refreshCapacity() {
  const before = capacity.value?.[1]
  try {
    drives.value = await disk('drives')
    if (before != null && capacity.value) message.value += ' 可用空间变化 '+delta(capacity.value[1]-before)+'。'
    if (limit.value) await refreshDiskMonitor()
  } catch { message.value += ' 未能刷新磁盘容量。' }
}
function recycle() {
  if (!pending.value || !preview.value || busy.value) return
  const args = {token:preview.value.token,ticket:pending.value.ticket}
  reset()
  return task('正在移入回收站',async () => {
    try {
      await disk('recycle',args)
      message.value = '已完成回收操作。回收站中的文件仍占用磁盘空间。'
    } catch (e) { message.value = String(e) }
    message.value += ' 请重新扫描。'
    await refreshCapacity()
  })
}
function clean() {
  const previous = preview.value
  if (!previous || !selected.value.length || !confirming.value || busy.value) return
  const args = { token: previous.token, indices: [...selected.value] }
  reset()
  return task('清理中', async () => {
    const r = await disk<{ removed:number; skipped:number; bytes:number; failures:typeof failures.value; retry:Preview['items']; token:string }>('clean', args)
    if (r.retry?.length) {
      failures.value = r.failures
      preview.value = {...previous, items:r.retry,token:r.token}
    }
    message.value = '已删除 ' + r.removed + ' 个文件（' + size(r.bytes) + '），跳过 ' + r.skipped + ' 个。请重新扫描以更新快照。'
    await refreshCapacity()
  })
}
// Enumerate registrations only. Starting a distro requires a separate explicit action.
watch([tab, drive], async ([name], _, onCleanup) => {
  if (name !== '空间分析') {
    if (expanded.value === 'wsl') expanded.value = ''
    offline.value = undefined
    return
  }
  let stale = false
  onCleanup(() => { stale = true })
  try {
    const registered = await disk<Record<string, string>>('distros')
    if (stale) return
    distros.value = registered
    if (!Object.prototype.hasOwnProperty.call(registered, distro.value)) distro.value = ''
    if (!hasWsl.value && expanded.value === 'wsl') expanded.value = ''
  } catch (error) {
    if (!stale) {
      distros.value = {}
      message.value = String(error)
    }
  }
})
watch(distro, () => { wsl.value = undefined })
function probeWsl() {
  return task('检测虚拟磁盘', async () => {
    offline.value = undefined
    const result = await disk<OfflineCheck>('probeWsl')
    if (expanded.value !== 'wsl') return
    offline.value = result
    distros.value = Object.fromEntries(result.rows.map(row => [row.name, row.path]))
    if (!Object.prototype.hasOwnProperty.call(distros.value,distro.value)) distro.value = ''
    if (!result.rows.length) message.value = '未发现当前账户注册的 WSL 2 虚拟磁盘。请用 wsl -l -v 核对发行版和版本。'
  })
}
function toggleWsl() {
  expanded.value = expanded.value === 'wsl' ? '' : 'wsl'
  if (expanded.value === 'wsl') void probeWsl()
}
function compact() {
  const name = compactName.value
  if (!targetImage.value || !offline.value || busy.value) return
  const token = offline.value.token
  compactName.value = ''
  offline.value = undefined
  return task('正在压缩，请勿关闭应用或启动 WSL', async () => {
    const r = await disk<{ before: number; after: number }>('compact', { token, distro: name })
    message.value = name + ' 压缩完成，磁盘占用从 ' + size(r.before) + ' 变为 ' + size(r.after) +
      (r.before > r.after ? '，释放 ' + size(r.before - r.after) + '。' : '。本次未释放额外空间，Linux 内部空闲空间不等于可压缩空间。')
    drives.value = await disk('drives')
  })
}
function queryWsl() {
  return task('读取 WSL', async () => {
    wsl.value = undefined
    offline.value = undefined
    wsl.value = await disk('wsl', { distro: distro.value || null })
  })
}
</script>

<template>
  <div class="content-inner disk-page">
    <Teleport v-if="active" :to="workspaceToolbarTarget" :disabled="!workspace" defer>
      <nav class="disk-tabs cx-header-tabs" aria-label="磁盘空间视图">
        <button v-for="name in tabs" :key="name" :aria-pressed="tab === name" @click="tab = name">{{ name }}</button>
      </nav>
      <div class="cx-band-controls bar-r">
        <button v-if="busy === '扫描中'" class="btn-secondary" @click="cancel">取消扫描</button>
        <button v-else class="btn-secondary" :disabled="!!busy" @click="drive ? scan() : init()">{{ drive ? (latest ? '重新扫描' : '开始扫描') : '刷新磁盘' }}</button>
      </div>
    </Teleport>
    <div class="line controls">
      <OptionSelect aria-label="选择磁盘" :model-value="drive" :disabled="!!busy" :menu-width="240"
        :options="Object.keys(drives).map(value => ({value, label:value + ' · 可用 ' + size(drives[value][1])}))"
        @update:model-value="drive = String($event); task('读取快照', readHistory)"/>
      <span v-if="latest">上次扫描 {{ time(latest.at) }} · 跳过 {{ latest.skipped }} 项</span>
      <template v-if="drive && tab === '概览'">
        <div class="setting" title="解锁期间每 5 分钟检查容量，低于设定值时提醒一次。">剩余空间提醒
          <OptionSelect aria-label="剩余空间提醒" :model-value="limit" :disabled="!!busy || savingLimit" :aria-busy="savingLimit" @update:model-value="setLimit"
            :options="[0,5,10,20,50,100].map(value => ({value,label:value ? '低于 ' + value + ' GiB' : '关闭'}))" :menu-width="162"/>
        </div>
        <OptionSelect aria-label="统计周期" :model-value="period" @update:model-value="period = Number($event)"
          :options="[1,7,30].map(value => ({value,label:'近 ' + value + ' 天'}))"/>
      </template>
    </div>
    <p v-if="diskAlerts.error && (tab !== '概览' || !capacity)" role="alert">提醒服务异常 · {{ diskAlerts.error }}</p>
    <p v-if="lowSpace && tab !== '概览'" class="warning" role="alert">{{ drive }} 剩余空间低于 {{ limit }} GiB。可在清理预览中检查候选文件。</p>
    <div class="extras" v-if="(tab === '空间分析' && queue.length) || ignored.length">
      <button class="btn-secondary" v-if="queue.length && tab === '空间分析'" @click="tab='智能清理'">查看回收列表（{{ queue.length }}）</button>
      <button class="btn-secondary" v-if="ignored.length" @click="ignored=[]">恢复显示（{{ ignored.length }}）</button>
    </div>
    <p ref="notice" v-if="busy || message" role="status">{{ busy || message }} {{ busy === '扫描中' ? '已检查 ' + progress.toLocaleString() + ' 项' : '' }}</p>
    <template v-if="tab === '概览' && capacity">
      <div class="metrics">
        <section>已用空间 · {{ capacity[0] ? ((1 - capacity[1] / capacity[0]) * 100).toFixed(1) + '%' : '—' }}<b>{{ size(capacity[0] - capacity[1]) }}</b>
          <div class="fill"><i :style="{width: (capacity[0] ? 100 - capacity[1] / capacity[0] * 100 : 0) + '%'}"/></div></section>
        <section :title="'共 ' + size(capacity[0])">剩余空间<b>{{ size(capacity[1]) }}</b>
          <small v-if="diskAlerts.error" class="limit-note error" role="alert" :title="diskAlerts.error">提醒服务异常 · {{ diskAlerts.error }}</small>
          <small v-else-if="lowSpace" class="limit-note low" role="alert" title="可在智能清理中检查候选文件">剩余空间低于 {{ limit }} GiB</small>
          <small v-else class="limit-note">共 {{ size(capacity[0]) }}</small>
        </section>
        <section><button class="metric-link" @click="review()">预计可清理 ↗<b class="accent">{{ preview ? size(cleanable) : '待扫描' }}</b></button></section>
        <section>已用空间变化<b>{{ first ? delta(used(latest) - used(first)) : '—' }}</b><small>{{ first ? '近 ' + period + ' 天内首尾两次扫描' : '需在所选时段扫描两次' }}</small></section>
      </div>
      <section class="guide">
        <template v-if="!preview">
          <div><h3>{{ busy === '扫描中' ? '正在分析磁盘' : latest ? '更新快照，检查可清理文件' : '先找出占用空间最多的目录' }}</h3>
            扫描只读取文件属性。完成后可查看目录占比、大文件和清理建议。</div>
          <button class="btn-primary" :disabled="!!busy" @click="scan">分析 {{ drive }}</button>
        </template>
        <template v-else-if="matching.length">
          <div><h3>{{ growth[0][0].split(' · ')[0] }}增长最多 · {{ delta(growth[0][1]) }}</h3>
            {{ cacheFolder(growth[0][0]) }} 中仅有 {{ matching.length }} 项符合内置清理规则，预计可释放 {{ size(matching.reduce((n,r) => n+r.bytes,0)) }}。</div>
          <button class="btn-primary" @click="review('',cacheFolder(growth[0][0]))">检查该目录</button>
        </template>
        <template v-else-if="suggested">
          <div><h3>{{ suggested.kind === 'Rust 增量缓存' ? '可检查的清理项目' : '优先检查' + suggested.kind }} · {{ size(suggested.bytes) }}</h3>
            共 {{ suggested.count }} 项。{{ builtin(suggested.kind) ? '这是占用最大的内置清理类别，请在预览中核对文件。' : '自定义规则命中的文件需要逐项核对。' }}</div>
          <button class="btn-primary" @click="review(suggested.kind)">检查此类文件</button>
        </template>
        <template v-else-if="largest">
          <div><h3>未发现清理候选 · 最大文件 {{ size(largest[1]) }}</h3>{{ largest[0] }} 仅供分析，请先确认用途。</div>
          <button class="btn-primary" @click="inspect('',largest[0])">定位大文件</button>
        </template>
        <template v-else>
          <div><h3>未发现清理候选或大文件</h3>可以从目录占比查看空间分布。</div>
          <button class="btn-secondary" @click="inspect()">查看目录</button>
        </template>
      </section>
      <div v-if="latest" class="columns" :class="{ single: !growth.length }">
        <section>
          <div class="heading"><h3>占用最多的目录</h3><button class="btn-secondary" @click="inspect()">空间分布</button></div>
          <button v-for="[path,bytes] in folders.slice(0,4)" :key="path" class="rank"
            :disabled="!preview?.root.children.some(c => !c.unreadable && drive + c.name === path)" @click="inspect(path)">
            <span :title="path">{{ path }}</span><meter aria-hidden="true" :value="bytes" :max="folders[0][1] || 1"/>{{ size(bytes) }}
          </button>
          <p v-if="!folders.length">未记录到目录大小。</p>
        </section>
        <section v-if="growth.length">
          <div class="heading"><h3>增长明显的开发缓存</h3>
            <button class="btn-secondary" @click="compare">查看变化</button>
          </div>
          <button v-for="[path,bytes] in growth.slice(0,4)" :key="path" class="rank" @click="openCache(path)">
            <span :title="path">{{ path }}</span>{{ delta(bytes) }}
          </button>
          <small>仅显示增长至少 1 GiB 的目录，增长量不代表可清理空间。</small>
        </section>
      </div>
      <section v-if="latest">
        <div class="heading"><h3>已用空间趋势</h3>
          <button v-if="first" class="btn-secondary" @click="compare">对比这段时间</button>
        </div>
        <template v-if="first">
          <div class="line"><span>{{ time(first.at) }} · {{ size(used(first)) }}</span><span>{{ time(latest.at) }} · {{ size(used(latest)) }}</span></div>
          <svg viewBox="0 0 900 112" role="img" aria-label="按扫描时间显示已用空间">
            <polyline :points="points.map(p => p.join(',')).join(' ')" fill="none" stroke="currentColor" stroke-width="2"/>
            <circle v-for="([x,y], i) in points" :key="i" :cx="x" :cy="y" r="4" fill="currentColor"><title>{{ time(series[i].at) }} · {{ size(used(series[i])) }}</title></circle>
          </svg>
        </template>
        <p v-else>此时间段至少需要两次扫描才能比较空间变化。快照仅保存在本机。</p>
      </section>
    </template>
    <section v-else-if="tab === '智能清理'" class="cleanup" :class="{ populated:items.length }">
      <div v-if="queue.length" class="project">
        <div class="heading"><h3>待回收 · {{ queue.length }} 项</h3>
          <button class="btn-secondary" :disabled="!!busy" @click="prepare(queue)">检查并回收</button>
        </div>
        <p>与下方永久删除分开处理。完成任一操作或重新扫描后，列表和勾选都会重置。</p>
        <div class="scroll-rows"><div class="row" v-for="(item,i) in queue" :key="item.path">
          <span>{{ item.path }}</span>{{ size(item.bytes) }}
          <button class="btn-secondary" :disabled="!!busy" @click="queue.splice(i,1)">移出列表</button>
        </div></div>
      </div>
      <div v-if="failures.length" class="project">
        <div class="heading"><h3>未删除 · 仅保留失败项</h3>
          <button class="btn-secondary" :disabled="!!busy" @click="selected=visibleItems.map(item=>item.index); confirming=true">重试失败项</button>
        </div>
        <div class="scroll-rows"><div class="row" v-for="item in failures" :key="item.path"><span>{{ item.path }}<small>{{ item.reason }}</small></span></div></div>
      </div>
      <details :open="!!ruleFolder" class="rules-toggle">
        <summary>自定义清理规则</summary>
        <CleanupRules :initial-folder="ruleFolder" :busy="!!busy" @saved="rulesSaved" @saving="busy = $event ? '保存规则' : ''"/>
      </details>
      <div class="heading cleanup-title"><h3>清理预览 · {{ visibleItems.length }} 项</h3>
        <button v-if="!preview" class="btn-primary" :disabled="!!busy || !drive" @click="scan">扫描并生成预览</button>
      </div>
      <template v-if="items.length">
        <div class="filters">
          <input v-model="search" type="search" placeholder="搜索类别、目录或文件名" aria-label="搜索清理文件">
          <label><input v-model="onlySelected" type="checkbox" :disabled="!selected.length"> 只看已选</label>
          <span v-if="scope || group">{{ scope || group }}</span>
          <button v-if="scope && filtered.length" class="btn-secondary" :disabled="!!busy" @click="selected=[...new Set([...selected,...filtered.map(item=>item.index)])]">勾选当前范围</button>
          <button v-if="scope || group || search || onlySelected" class="btn-secondary" @click="review()">取消限定</button>
        </div>
        <p class="hint">{{ search || group || scope || onlySelected ? '仅对筛选结果批量勾选。' : '勾选类别可选择该类全部文件，展开后可按目录或单个文件调整。' }}推荐选择仅追加标有「推荐」的项目。</p>
        <p v-if="items.length >= 5000" class="warning">仅列出体积最大的 5,000 项，清理后可重新扫描。</p>
        <CleanupTree v-if="filtered.length" :key="scope + group + !!search" v-model:selected="selected" :rows="filtered" :searching="!!search.trim()"/>
        <p v-else>没有匹配的文件 <button class="btn-secondary" @click="review()">重置筛选</button></p>
        <p class="hint">确认后永久删除，不进入回收站。已变化、占用中或有多个硬链接的文件将跳过。</p>
        <footer class="cleanup-dock">
          <div v-if="hiddenSelected" class="outside">有 {{ hiddenSelected }} 个已选文件不在当前筛选范围，确认时会一起删除。
            <button class="btn-secondary" @click="review(); onlySelected = true">查看全部已选</button>
          </div>
          <div class="totals" aria-live="polite">
            <strong>已选 {{ selectedGroups.length }} 个类别 · {{ selected.length }} 个文件</strong>
            <span>预计释放 <strong class="accent">{{ size(totalSelected) }}</strong></span>
            <small v-if="capacity">预计剩余 {{ size(Math.min(capacity[0],capacity[1] + totalSelected)) }}
              <template v-if="deficit"> · {{ deficit > totalSelected ? '距提醒线还差 ' + size(deficit-totalSelected) : '预计可达到提醒线' }}</template>
            </small>
          </div>
          <div class="actions">
            <button v-if="quick.length && quick.length < recommended.length" class="btn-secondary" :disabled="!!busy" @click="selected.push(...quick)">选至提醒线</button>
            <button class="btn-secondary" :disabled="!recommended.length || !!busy" @click="selected.push(...recommended)">推荐选择</button>
            <button class="btn-secondary" :disabled="!selected.length" @click="selected = []">取消全选</button>
            <button class="btn-primary" :disabled="!selected.length || !!busy" @click="confirming = true">立即清理</button>
          </div>
          <small v-if="selectedRisk" class="risk">{{ selectedRisk }}</small>
        </footer>
      </template>
      <p v-if="!items.length">{{ preview ? '未发现符合条件的文件。' : '请先扫描磁盘以生成本次清理预览。' }}</p>
    </section>
    <template v-else-if="tab === '空间分析'">
      <div v-if="caches.length || hasWsl" class="extras">
        <button v-if="caches.length" class="disclosure" :aria-expanded="expanded === 'cache'"
          @click="expanded = expanded === 'cache' ? '' : 'cache'">
          开发缓存 <span>{{ caches.length }} 个目录 · {{ size(cacheSize) }}</span>
          <AppIcon name="chevDown" :size="12"/>
        </button>
        <button v-if="hasWsl" class="disclosure" :aria-expanded="expanded === 'wsl'"
          :disabled="!!busy" @click="toggleWsl">
          WSL 虚拟磁盘 <span v-if="Object.keys(distros).length">{{ Object.keys(distros).length }} 个发行版</span>
          <AppIcon name="chevDown" :size="12"/>
        </button>
      </div>
      <section v-if="caches.length && expanded === 'cache'" aria-label="开发缓存详情">
        <div class="heading"><h3>开发缓存与测试报告 · 前 100 项</h3>
          <OptionSelect aria-label="缓存类型" :model-value="category" @update:model-value="category = String($event)"
            :options="['', ...kinds].map(value => ({value,label:value || '全部类型'}))" :menu-width="180"/>
        </div>
        <p>目录占用已计入下方统计。检查仅列出符合规则的文件，手动回收会处理整个所选目录。</p>
        <article v-for="project in projects" :key="project.root" class="project">
          <div class="heading"><strong>{{ project.root }}</strong>{{ size(project.bytes) }}
            <button v-if="project.available && project.rows.length > 1" class="btn-secondary"
              @click="reviewProject(project.root,project.rows)">检查项目 {{ size(project.available) }}</button>
          </div>
          <small>{{ explain(project.kind) }}</small>
          <div v-for="row in project.rows" :key="row.label" class="row">
            <span :title="row.path">{{ row.name }} · {{ size(row.bytes) }}</span>
            <button v-if="row.available" class="btn-secondary" @click="openCache(row.label)">检查 {{ size(row.available) }}</button>
            <small v-else>{{ preview ? '本次预览无匹配文件' : '重新扫描后可操作' }}</small>
            <DiskActions v-if="preview" :busy="!!busy" :item="{target:{cache:row.label},path:row.path,bytes:row.bytes}" @action="manualAction"/>
          </div>
        </article>
      </section>
      <section v-if="hasWsl && expanded === 'wsl'" aria-label="WSL 详情" class="wsl-panel">
        <div class="wsl-block">
          <h3>虚拟磁盘 · {{ drive }}</h3>
          <div v-for="(bytes, path) in latest?.wsl" :key="path" class="row"><span>{{ path }}</span>{{ size(bytes) }}</div>
          <p v-if="!latest || !Object.keys(latest.wsl).length">{{ latest ? '未检测到 ext4.vhdx。' : '扫描后显示 ext4.vhdx 文件。' }}</p>
        </div>
        <div class="wsl-block offline">
          <div class="heading"><h3>离线压缩 · 所有本地磁盘</h3>
            <button class="btn-secondary" :disabled="!!busy" @click="probeWsl">重新检测</button>
          </div>
          <p>先备份并保存工作，退出 Docker Desktop 等使用 WSL 的应用。在终端执行 <code>wsl --shutdown</code> 会停止所有发行版。停止后点「重新检测」，无需重扫整盘。</p>
          <div v-for="row in offline?.rows" :key="row.name" class="row cache-row">
            <span><strong>{{ row.name }}</strong> · {{ row.path }}
              <small v-if="row.reason">{{ row.reason }}</small>
            </span>
            <button v-if="row.reason === null" class="btn-secondary" :disabled="!!busy" @click="compactName = row.name">压缩虚拟磁盘</button>
          </div>
          <p v-if="!offline && !busy">请在停止 WSL 后重新检测磁盘状态。</p>
        </div>
        <div class="wsl-block">
          <div class="heading"><h3>Linux 根分区</h3>
            <OptionSelect :model-value="distro" @update:model-value="distro = String($event)" :disabled="!!busy" aria-label="WSL 发行版"
              :options="['', ...Object.keys(distros)].map(value => ({value,label:value || '默认发行版'}))" :menu-width="220"/>
            <button class="btn-secondary" :disabled="!!busy" @click="queryWsl">读取内部空间</button>
          </div>
          <p>查询可能启动所选发行版，之后需停止 WSL 并重新检测。Linux 内部可用空间不能直接换算为 Windows 可回收空间。</p>
          <p v-if="wsl">总计 {{ size(wsl.total) }} · 已用 {{ size(wsl.used) }} · 可用 {{ size(wsl.free) }}</p>
        </div>
      </section>
      <p v-if="!latest">扫描所选磁盘后可查看目录和大文件。</p>
    </template>
    <p v-else-if="!latest">点击「开始扫描」生成首份磁盘快照。扫描只读取文件属性，不删除文件。</p>
    <section v-else-if="tab === '历史记录'">
      <h3>与最新快照对比 · 每盘保留最近 90 次扫描</h3>
      <template v-if="prior">
        <OptionSelect aria-label="选择对比快照" :model-value="baseline" @update:model-value="baseline = Number($event)"
          :options="history.slice(1).map((s,i) => ({value:i+1,label:time(s.at) + ' · ' + size(used(s))}))" :menu-width="302"/>
        <div class="guide history">
          <div><h3>已用空间净变化 {{ delta(used(latest) - used(prior)) }}</h3>
            {{ time(prior.at) }} 至 {{ time(latest.at) }}
            <div v-if="biggestChange">可比较的目录中，{{ biggestChange[0] }} 变化最大，{{ biggestChange[1] > 0 ? '增加' : '减少' }} {{ size(Math.abs(biggestChange[1])) }}。</div>
          </div>
        </div>
        <p>仅比较两次都记录的路径。<template v-if="currentChanges.caches.length">缓存已计入所在目录，请勿重复相加。</template></p>
        <template v-for="key in (currentChanges.caches.length ? ['folders','caches'] as const : ['folders'] as const)" :key="key">
          <h3>{{ key === 'folders' ? '目录变化' : '缓存变化' }}</h3>
          <div v-for="[path, bytes] in currentChanges[key]" :key="path" class="row"><span>{{ path }}</span><small>{{ size(prior[key][path]) }} → {{ size(latest[key][path]) }}</small><strong>{{ delta(bytes) }}</strong></div>
          <p v-if="!currentChanges[key].length">无可比较的变化</p>
        </template>
      </template>
      <p v-else>再次扫描后可对比两次快照。</p>
    </section>
    <KeepAlive v-if="latest" :key="preview?.token ?? drive" :max="1">
      <DiskAnalysis v-if="tab === '空间分析'" :key="analysisVisit" :initial-folder="initialFolder" :initial-file="initialFile"
        :drive="drive" :snapshot="latest" :preview="preview" @rule="createRule" :busy="!!busy" :ignored="ignored" @action="manualAction"/>
    </KeepAlive>
    <Teleport to="body"><ConfirmDialog :dialog="recycleDialog" @cancel="pending=undefined" @confirm="recycle"/></Teleport>
    <Teleport to="body"><ConfirmDialog :dialog="compactDialog" @cancel="compactName = ''" @confirm="compact"/></Teleport>
    <Teleport to="body"><ConfirmDialog :dialog="dialog" @cancel="confirming = false" @confirm="clean"/></Teleport>
  </div>
</template>

<style scoped>
.project { margin:12px 0; background:var(--sunken); padding:14px; border-radius:9px; overflow-wrap:anywhere }
.project .heading strong { flex:1; min-width:0 }
.project .row:last-child { border:0; padding-bottom:0 }
.scroll-rows { max-height:200px; overflow:auto }
details { margin-bottom:16px; }
summary { cursor:pointer; color:var(--text-brand); padding:6px 0; }
.guide, .heading, .setting { display:flex; align-items:center; gap:10px; flex-wrap:wrap; }
.heading { justify-content:space-between; margin-bottom:12px; }
.heading h3 { margin:0; }
.guide { border:1px solid color-mix(in srgb,var(--accent) 24%,var(--border)); background:linear-gradient(112deg,var(--accent-soft),var(--panel-bg)); padding:16px 20px; border-radius:10px; color:var(--text-secondary); line-height:1.65; }
.guide > div { flex:1 1 250px; overflow-wrap:anywhere; }
.guide h3 { margin:0 0 3px; color:var(--text); }
.rank { text-align:left; cursor:pointer; color:inherit; background:transparent; border:0; font:inherit; }
.wsl-panel { display:grid; grid-template-columns:minmax(0,1fr); gap:22px; padding:22px; }
.wsl-block { display:grid; grid-template-columns:minmax(0,1fr); gap:12px; }
.wsl-block :is(.heading,h3,p) { margin:0; }
.wsl-block .heading { justify-content:flex-start; }
.wsl-block .heading h3 { margin-right:auto; }
.wsl-block .row { padding:10px 12px; background:var(--sunken); border:0; border-radius:8px; }
.offline { padding:18px; border:1px solid var(--border); border-radius:10px; }
.offline code { display:inline-block; }
.offline .row small { color:var(--warning); }
.cleanup { display:flex; flex-direction:column; min-height:calc(100% - 74px); padding-bottom:0; }
.filters,.cleanup-dock,.actions,.totals { display:flex; align-items:center; flex-wrap:wrap; gap:10px; }
.filters span { max-width:100%; overflow-wrap:anywhere; color:var(--text-secondary); }
.filters input[type=search] { width:240px; max-width:100%; }
.cleanup.populated { position:relative; }
.populated .rules-toggle { margin-bottom:0; }
.populated .rules-toggle summary { position:absolute; top:12px; right:16px; }
.populated .rules-toggle[open] { margin-top:30px; }
.populated .rules-toggle[open] + .cleanup-title { position:absolute; top:16px; left:16px; }
.cleanup-dock { position:sticky; bottom:-22px; margin:auto -16px 0; padding:14px 16px; background:var(--panel-bg);
  border-top:1px solid var(--border); border-radius:0 0 10px 10px; box-shadow:0 -6px 16px rgb(0 0 0 / 5%); }
.totals { flex:1 1 260px; gap:4px 14px; }
.totals small,.outside,.risk { flex-basis:100%; }
.outside { color:var(--warning); }
.totals .accent { font-size:var(--text-base); }
.rank { width:100%; }
.rank:disabled { cursor:default; }
.rank:enabled:hover { background:var(--hover); }
input[type=checkbox] { accent-color:var(--accent); }
.metric-link { background:none; text-align:left; font:inherit; color:inherit; cursor:pointer; border:0; padding:0; width:100%; }
.metric-link:hover { color:var(--accent); }
small { color:var(--text-muted); font-size:var(--text-xs); line-height:1.6; }
.row small,.metrics small { display:block; margin-top:4px; }
.setting :deep(.opt-trigger) { width:132px; }
.limit-note { white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.limit-note.low { color:var(--warning); }
.limit-note.error { color:var(--danger); }
.fill { margin-top:12px; height:5px; border-radius:4px; overflow:hidden; background:var(--border); }
.fill i { display:block; height:100%; background:var(--accent); }
.history { margin-top:14px; }
.cleanup .hint { font-size:var(--text-xs); margin:8px 0; }
.rank:enabled:hover span { color:var(--text-brand); }
.row strong { font-weight:500; }
code { user-select:text; background:var(--sunken); padding:2px 5px; border-radius:4px; }
.warning { padding: 10px 14px; border-radius: 8px; background: var(--accent-soft); color: var(--text); }
input[type="search"] { padding: 7px 10px; border: 1px solid var(--border); background: var(--panel-bg); color: var(--text); border-radius: 6px; }
.disk-page { font-size: var(--text-sm); font-variant-numeric: tabular-nums; color: var(--text); }
.disk-tabs, .line, .row, .rank { display: flex; align-items: center; gap: 10px; }
.disk-tabs { pointer-events: auto; background: var(--sunken); border: 1px solid var(--border); border-radius: 8px; padding: 2px; gap: 2px; overflow-x: auto; }
.disk-tabs button { border: 0; background: transparent; cursor: pointer; color: var(--text-secondary); padding: 6px 10px; border-radius: 6px; white-space: nowrap; font-size: var(--text-sm); }
.disk-tabs button[aria-pressed=true] { color: var(--text); background: var(--panel-bg); box-shadow: 0 0 0 1px var(--border); }
button[aria-pressed=true] { font-weight: 600; }
.line { margin: 16px 0; justify-content: space-between; flex-wrap: wrap; color: var(--text-muted); }
.metrics, .columns { display: grid; gap: 14px; grid-template-columns: repeat(2,minmax(0,1fr)); }
.metrics { grid-template-columns: repeat(4,minmax(0,1fr)); }
@media(max-width:960px) { .controls > span { order:1; flex-basis:100%; } }
@media(max-width:960px) { .metrics { grid-template-columns: repeat(2,minmax(0,1fr)); gap:0 10px; } }
.columns.single { grid-template-columns:minmax(0,1fr); }
.extras { display:flex; flex-wrap:wrap; gap:8px; margin-bottom:12px; }
.disclosure { display:inline-flex; align-items:center; gap:8px; padding:7px 10px; border-radius:var(--radius-sm);
  color:var(--text-secondary); background:var(--panel-bg); border:1px solid var(--border); font:inherit; cursor:pointer; }
.disclosure span { color:var(--text-muted); font-size:var(--text-xs); }
.disclosure:hover { background:var(--hover); }
.disclosure[aria-expanded=true] { background:var(--accent-soft); color:var(--text-brand); border-color:var(--accent); }
.disclosure[aria-expanded=true] :deep(svg) { transform:rotate(180deg); }
section { min-width: 0; padding: 16px; margin-bottom: 14px; border-radius: 10px; border: 1px solid var(--border); background: var(--panel-bg); }
.metrics section, p { color: var(--text-secondary); }
b { display: block; margin-top: 8px; font-size: var(--text-2xl); color: var(--text); }
.accent, svg[role=img] { color: var(--accent); }
svg[role=img] { display: block; width: 98%; margin: 16px auto; overflow: visible; }
h3 { font-size: var(--text-base); margin: 0 0 12px; }
.row + h3, p + h3 { margin-top: 20px; }
.row, .rank { min-height: 40px; padding: 9px 0; }
.cache-row { flex-wrap:wrap; }
.cache-row span { flex-basis:180px; }
.row { border-bottom: 1px solid var(--border-subtle); }
.row span, .rank span { flex: 1; min-width: 0; user-select: text; overflow-wrap: anywhere; }
.rank span { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.rank meter { width: 30%; }
meter::-webkit-meter-optimum-value { background: var(--accent); }
label:hover, .disk-tabs button:hover { background: var(--hover); }
p { line-height: 1.7; margin: 12px 0; overflow-wrap: anywhere; }
@media (max-width: 940px) { .columns { grid-template-columns: 1fr; } }
</style>
