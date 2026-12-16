<script setup lang="ts">
import { writeClipboardText } from '../utils/clipboard'
import AppIcon from '../components/shared/AppIcon.vue'
import OptionSelect from "../components/shared/OptionSelect.vue"
import { diagnosis, isIgnored, explain, selectionImpact, quickKinds, cacheProjects, cacheFolder, groupsFor, priorityDrive, suggestedIndices } from '../components/disk/advice'
import { diskAlerts, refreshDiskMonitor } from '../services/diskMonitor'
import { computed, nextTick, watch, onBeforeUnmount, onMounted, ref, shallowRef, watchEffect } from 'vue'
import { useWorkspaceLayout, workspaceToolbarTarget } from '../components/layout/workspaceLayout'
import DiskActions from '../components/disk/DiskActions.vue'
import { isProtected } from '../components/disk/analysis'
import DiskAnalysis from '../components/disk/DiskAnalysis.vue'
import CleanupMotion from '../components/disk/CleanupMotion.vue'
import CleanupStage, {type CleanupStatus} from '../components/disk/CleanupStage.vue'
import CleanupTree from '../components/disk/CleanupTree.vue'
import CleanupRules from '../components/disk/CleanupRules.vue'
import ConfirmDialog from '../components/shared/ConfirmDialog.vue'
import { usePageActive } from '../composables/usePageActive'
import { usePageHeadStore } from '../stores/pageHead'
import { disk, size, used, ranked, changes, type ManualItem, type Snapshot, type DirectoryIndex, type Preview } from '../services/api/disk'

defineOptions({ name: 'disk' })
const active = usePageActive()
const workspace = useWorkspaceLayout()
const head = usePageHeadStore()
watchEffect(() => { if (active.value) head.setHead('磁盘空间') })
const tabs = ['智能清理', '空间管理']
const tab = ref('智能清理')
const rulesOpen = ref(false)
const ruleFolder = ref('')
watch(tab, value => { if (value !== '智能清理') { ruleFolder.value = ''; rulesOpen.value=false } })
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
const cancelling = ref(false)
const scanning = computed(() => busy.value === '扫描中')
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
const reportDays=ref(7)
const hasReports=computed(()=>items.value.some(item=>item.kind.endsWith('测试报告')))
function retainReports(days:number){
  reportDays.value=days
  const visible=new Set(visibleItems.value.map(item=>item.index))
  selected.value=selected.value.filter(index=>visible.has(index))
}
const visibleItems = computed(() => items.value.map((item,index) => ({...item,index}))
  .filter(item => (!item.kind.endsWith('测试报告') || (item.ageDays ?? 7)>=reportDays.value)
    && !isIgnored(item.path,ignored.value)))
const cleanable = computed(() => visibleItems.value.reduce((n, item) => n + item.bytes, 0))
const totalSelected = computed(() => selected.value.reduce((n, i) => n + items.value[i].bytes, 0))
const hiddenSelected = computed(() => {
  const shown = new Set(filtered.value.map(item => item.index))
  return selected.value.filter(index => !shown.has(index)).length
})
const capacity = computed(() => drives.value[drive.value])

const expanded = ref<'cache' | 'wsl' | ''>('')
const hasWsl = computed(() => Object.keys(distros.value).length > 0 || Object.keys(latest.value?.wsl ?? {}).length > 0)
const cacheSize = computed(() => caches.value.reduce((total, [,bytes]) => total + bytes, 0))
const category = ref('')
const caches = computed(() => ranked(preview.value?.caches ?? latest.value?.caches ?? {}))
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
const deficit = computed(() => Math.max(0, limit.value * 1024 ** 3 - (capacity.value?.[1] ?? 0)))
const finding = computed(() => {
  if (!latest.value) return
  return diagnosis(preview.value?.caches ?? latest.value.caches,history.value[1]?.caches ?? {},visibleItems.value)
})
const rebound = computed(()=>{
  const project=finding.value
  const previous=history.value[1]
  if (!project || !previous || project.growth<1024**3) return false
  const comparable=project.rows.filter(row=>previous.caches[row.label]!=null)
  return history.value.slice(2).some(snap=>previous.at-snap.at<=7*86400000 &&
    comparable.every(row=>snap.caches[row.label]!=null) &&
    comparable.reduce((n,row)=>n+snap.caches[row.label]-previous.caches[row.label],0)>=1024**3)
})
const buildChoice = computed(()=>{
  const project=finding.value
  if (!project || !project.root.toLowerCase().endsWith('\\target\\')) return
  const paths=project.rows.map(row=>row.path+'\\')
  const rows=visibleItems.value.filter(row=>row.kind.startsWith('Rust ') && paths.some(prefix=>row.path.startsWith(prefix)))
  if (!rows.length) return
  return {project,indices:rows.map(row=>row.index),bytes:rows.reduce((n,row)=>n+row.bytes,0)}
})
function chooseBuild(){
  const choice=buildChoice.value
  if(!choice || busy.value || selected.value.length) return
  reviewProject(choice.project.root,choice.project.rows)
  selected.value=choice.indices
  onlySelected.value=true
}
const interval = computed(()=>{
  const minutes=Math.max(1,Math.round((latest.value.at-history.value[1]?.at)/60000))
  return minutes<60 ? minutes+' 分钟' : Number((minutes/60).toFixed(1))+' 小时'
})
const bigArchive = computed(()=>preview.value?.large.find(([path])=>/\.(zip|7z|rar|tar|gz|iso)$/i.test(path) && !isProtected(path) && !isIgnored(path,ignored.value)))
const cleanupPanel = ref<HTMLElement>()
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
    tab.value = '空间管理'
    expanded.value = 'cache'
  }
}
const largest = computed(() => preview.value?.large.find(([path])=>!isProtected(path) && !isIgnored(path,ignored.value)))
function inspect(path = '', file = '') {
  expanded.value = ''
  analysisVisit.value++
  initialFolder.value = path
  initialFile.value = file
  tab.value = '空间管理'
}
function review(kind = '', folder = '') {
  group.value = kind
  projectPaths.value = []
  scope.value = folder
  search.value = ''
  onlySelected.value = false
  tab.value = '智能清理'
  if (kind || folder) void nextTick(()=>cleanupPanel.value?.scrollIntoView({block:'start'}))
}
function compare() {
  if (first.value) baseline.value = history.value.indexOf(first.value)
  tab.value = '历史记录'
}
watch(tab, name => {
  if (name !== '空间管理') initialFolder.value = initialFile.value = ''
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
const sections = computed(() => {
  const recommended = filtered.value.filter(row=>quickKinds.includes(row.kind))
  const review = filtered.value.filter(row=>!quickKinds.includes(row.kind))
  return [{title:'推荐清理',rows:recommended},{title:'需要你确认',rows:review}]
    .filter(section=>section.rows.length)
    .map(section=>({...section,bytes:section.rows.reduce((sum,row)=>sum+row.bytes,0)}))
})
const recommended = computed(() => suggestedIndices(filtered.value,selected.value,0))
const quick = computed(() => deficit.value <= totalSelected.value ? [] :
  suggestedIndices(filtered.value, selected.value, deficit.value - totalSelected.value))
const selectedGroups = computed(() => groupsFor(selected.value.map(i => items.value[i])))
watch(selected, list => { if (!list.length) onlySelected.value = false }, { deep:true })
const selectedRisk = computed(() => selectionImpact(selected.value.map(i => items.value[i])))
const dialog = computed(() => ({
  show: confirming.value && active.value, title: '永久删除所选文件？', actionLabel: '永久删除',
  message: '已选 ' + selectedGroups.value.length + ' 个类别，共 ' + selected.value.length + ' 个文件，合计 ' + size(totalSelected.value) + (hiddenSelected.value ? '，含当前筛选未显示的 ' + hiddenSelected.value + ' 项' : '') + '。不会进入回收站。\n\n' +
    selectedGroups.value.map(row=>row.kind+' · '+row.count+' 项 · '+size(row.bytes)).join('\n')+
    (scope.value ? '\n当前范围 '+scope.value : '') + '\n\n' + selectedRisk.value
}))

let timer: ReturnType<typeof setInterval> | undefined
async function task(label: string, fn: () => Promise<void>) {
  if (busy.value) return
  busy.value = label
  message.value = ''
  try { await fn() } catch (error) { message.value = String(error) }
  finally {
    clearInterval(timer)
    busy.value = ''
    if (!active.value) message.value=''
  }
}
function reset() {
  analysisVisit.value++
  cleanupStatus.value = undefined
  linux.value=undefined
  wsl.value=undefined
  linuxConfirm.value=false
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
function selectDrive(value: string | number) {
  if (busy.value || drive.value === String(value)) return
  drive.value = String(value)
  return task('读取快照', readHistory)
}
async function readHistory() {
  reset()
  history.value = []
  const saved = await disk<Snapshot[] | Preview>('history', { drive: drive.value })
  if (Array.isArray(saved)) history.value = saved
  else {
    history.value = saved.history
    preview.value = saved
  }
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
async function cancel() {
  if (!scanning.value || cancelling.value) return
  cancelling.value=true
  try { await disk('cancel') }
  catch (error) {
    if (scanning.value) {
      cancelling.value=false
      message.value=String(error)
    }
  }
}
onBeforeUnmount(() => {
  clearInterval(timer)
  if (busy.value === '扫描中') cancel()
})
function scan() {
  const fromCleanup = tab.value === '智能清理'
  return task('扫描中', async () => {
    reset()
    page.value?.scrollTo(0,0)
    progress.value = 0
    cancelling.value = false
    let polling = false
    const interval = setInterval(async () => {
      if (polling || !active.value || cancelling.value) return
      polling = true
      try {
        const n = await disk<number>('progress')
        if (timer === interval && scanning.value && Number.isFinite(n)) progress.value = Math.max(progress.value,n)
      } catch { /* The scan request reports errors independently. */ }
      finally { polling = false }
    },250)
    timer = interval
    const result = await disk<Preview>('scan', { drive: drive.value })
    if (cancelling.value) return
    history.value = result.history
    preview.value = result
    if (fromCleanup && tab.value==='智能清理') selected.value = suggestedIndices(visibleItems.value,[],0)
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
type Plan = {permanent:boolean; ticket:string; rows:{path:string; files:number; bytes:number}[]}
const pending = shallowRef<Plan>()
const recycleDialog = computed(() => {
  const rows = pending.value?.rows ?? []
  const permanent = pending.value?.permanent
  const actionLabel = permanent ? '永久删除' : '移入回收站'
  return {
    show:active.value && !!pending.value, title:actionLabel+'所选项目？', actionLabel,
    message:'共 '+rows.reduce((n,row) => n+row.files,0)+' 个文件，'+size(rows.reduce((n,row)=>n+row.bytes,0))+'，含所选目录的全部内容。'+
      (permanent ? '将绕过回收站，无法撤销。' : '回收站仍占用空间。如 Windows 提示永久删除，请取消。')+'\n\n'+
      rows.map(row => row.path+' · '+size(row.bytes)).join('\n')
  }
})
const notice = ref<HTMLElement>()
watch(message, value => { if (value) notice.value?.scrollIntoView({block:'nearest'}) }, {flush:'post'})
function manualAction(name:string,item:ManualItem) {
  if (!preview.value || busy.value) return
  const token = preview.value.token
  if (name === 'reveal') return task('打开所在位置',async () => { await disk('reveal',{token,target:item.target}) })
  if (name === 'recycle' || name === 'delete') return prepare([item], name === 'delete')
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
function prepare(rows:ManualItem[], permanent=false) {
  if (!preview.value || busy.value || !rows.length || rows.some(row=>row.protected)) return
  if (rows.some(row => ignored.value.some(path => isIgnored(path,[row.path])))) {
    message.value = '目录内含已忽略的项目。请改选子目录，或先恢复显示。'
    return
  }
  return task('检查文件占用和保护范围',async () => {
    const plan = await disk<Omit<Plan,'permanent'>>('prepareRecycle',{
      token:preview.value?.token,targets:rows.map(row => row.target),...(permanent ? {permanent} : {})
    })
    pending.value = {...plan,permanent}
  })
}
async function freeNow(){
  try { return (await disk<Record<string,[number,number]>>('drives'))[drive.value]?.[1] }
  catch { return undefined }
}
async function refreshCapacity(before:number|undefined) {
  try {
    drives.value = await disk('drives')
    if (before != null && capacity.value) {
      const after=capacity.value[1]
      message.value+=' 可用空间 '+size(before)+' → '+size(after)+'（'+delta(after-before)+'）。'
      if (after<=before && busy.value==='清理中') message.value+=' 当前可用空间没有增加，其他应用可能正在写入，或文件仍被占用。'
    }
    if (limit.value) await refreshDiskMonitor().catch(()=>{message.value+=' 未能更新剩余空间提醒。'})
    return capacity.value?.[1]
  } catch { message.value += ' 未能刷新磁盘容量。' }
}
function recycle() {
  if (!pending.value || !preview.value || busy.value) return
  const {permanent,ticket} = pending.value
  const previous = preview.value
  const args = {token:previous.token,ticket,...(permanent ? {permanent} : {})}
  pending.value = undefined
  return task(permanent ? '正在永久删除' : '正在移入回收站',async () => {
    const before=await freeNow()
    try {
      const result = await disk<DirectoryIndex & {
        items: Preview['items']; error: string | null; changed: boolean
      }>('recycle',args)
      // File indices and confirmation tickets belong to the previous token.
      selected.value = []
      queue.value = []
      confirming.value = false
      const {error, changed, ...index} = result
      preview.value = {...previous, ...index}
      message.value = error
        ? (changed ? '部分项目已移除，目录占用已更新。' : '') + error
        : permanent ? '已永久删除所选项目。' : '已完成回收操作。回收站中的文件仍占用磁盘空间。'
    } catch (e) { message.value = String(e) }
    await refreshCapacity(before)
  })
}
const cleanupStatus = shallowRef<CleanupStatus>()
const page = ref<HTMLElement>()
const stage = computed(() => scanning.value
  ? {drive:drive.value,processed:progress.value,cancelling:cancelling.value}
  : cleanupStatus.value)
const managing = computed(() => tab.value === '空间管理' && !!preview.value)
const reviewing = computed(() => tab.value === '智能清理' && items.value.length > 0)
const heroSize = computed(() => {
  const [total, free] = capacity.value ?? [0, 0]
  return size(managing.value ? total - free : reviewing.value ? totalSelected.value : free).split(' ')
})
function dismissResult() {
  if (cleanupStatus.value?.result) {
    const current = preview.value
    reset()
    if (current) preview.value = {...current, items: []}
  }
  message.value = ''
  page.value?.scrollTo(0,0)
}
watch(active, visible => {
  if (visible) return
  if (cleanupStatus.value?.result) dismissResult()
  if (!busy.value) message.value=''
  confirming.value=false
  pending.value=undefined
  linuxConfirm.value=false
  compactName.value=''
})
watch(tab, () => { if (!busy.value) message.value='' })
function retryFailed(){
  selected.value = visibleItems.value.map(item=>item.index)
  confirming.value = !!selected.value.length
}
function clean() {
  const previous = preview.value
  if (!previous || !selected.value.length || !confirming.value || busy.value) return
  const args = { token: previous.token, indices: [...selected.value] }
  reset()
  cleanupStatus.value = {total:args.indices.length, processed:0, bytes:0, kind:''}
  page.value?.scrollTo(0,0)
  return task('清理中', async () => {
    let polling = false
    let running = true
    try {
      const before = await freeNow()
      timer = setInterval(async () => {
        if (polling || !running) return
        polling = true
        try {
          const info = await disk<{processed:number;index:number;bytes:number}|null>('cleanupProgress',{token:args.token})
          if (running && info && cleanupStatus.value) {
            cleanupStatus.value = {total:args.indices.length,processed:info.processed,bytes:info.bytes,
              kind:previous.items[info.index]?.kind ?? ''}
          }
        } catch { /* Progress is optional. The clean response is authoritative. */ }
        finally { polling=false }
      },150)
      const r = await disk<DirectoryIndex & {removed:number;skipped:number;bytes:number;failures:typeof failures.value;retry:Preview['items']}>('clean',args)
      running=false
      clearInterval(timer)
      cleanupStatus.value = {total:args.indices.length,processed:args.indices.length,bytes:r.bytes,kind:''}
      failures.value = r.failures
      preview.value = {
        root:r.root, large:r.large, token:r.token, caches:r.caches, history:previous.history,
        items:r.retry, directoryOnly:true,
      }
      message.value = '已删除 '+r.removed+' 个文件（'+size(r.bytes)+'），跳过 '+r.skipped+' 个。'
      const after = await refreshCapacity(before)
      const change = before != null && after != null ? after-before : undefined
      cleanupStatus.value = {total:args.indices.length,processed:args.indices.length,bytes:r.bytes,kind:'',
        result:{skipped:r.skipped,change}}
      if (!active.value) dismissResult()
    } catch (error) {
      cleanupStatus.value=undefined
      throw error
    } finally { running=false }
  })
}
// Enumerate registrations only. Starting a distro requires a separate explicit action.
watch([tab, drive], async ([name], _, onCleanup) => {
  if (name !== '空间管理') {
    linux.value = undefined
    linuxConfirm.value = false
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
    if (!Object.prototype.hasOwnProperty.call(registered, distro.value)) distro.value = Object.keys(registered).length===1 ? Object.keys(registered)[0] : ''
    if (!hasWsl.value && expanded.value === 'wsl') expanded.value = ''
  } catch (error) {
    if (!stale) {
      distros.value = {}
      message.value = String(error)
    }
  }
})
watch(distro, () => { wsl.value = undefined; linux.value=undefined; linuxConfirm.value=false })
function probeWsl() {
  return task('检测虚拟磁盘', async () => {
    offline.value = undefined
    linux.value=undefined
    wsl.value=undefined
    const result = await disk<OfflineCheck>('probeWsl')
    if (expanded.value !== 'wsl') return
    offline.value = result
    distros.value = Object.fromEntries(result.rows.map(row => [row.name, row.path]))
    if (!Object.prototype.hasOwnProperty.call(distros.value,distro.value)) distro.value = result.rows.length===1 ? result.rows[0].name : ''
    if (!result.rows.length) message.value = '未发现当前账户注册的 WSL 2 虚拟磁盘。请用 wsl -l -v 核对发行版和版本。'
  })
}
async function copyShutdown(){
  try {
    await writeClipboardText('wsl --shutdown')
    message.value='已复制停止命令，尚未执行。保存所有 Linux 工作后，在 Windows 终端粘贴运行，再点「重新检测」。'
  } catch { message.value='复制失败，请在 Windows 终端手动输入 wsl --shutdown。' }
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
interface LinuxReport {
  token:string
  root:boolean
  rows:{label:string;total:number;count:number;bytes:number;skipped:number}[]
}
const imageGap = computed(()=>{
  const path=distros.value[distro.value]
  const bytes=latest.value?.wsl[path]
  if (!bytes || !wsl.value) return undefined
  return Math.max(0,bytes-wsl.value.used)
})
const linux = shallowRef<LinuxReport>()
const linuxConfirm = ref(false)
const linuxCount = computed(()=>linux.value?.rows.reduce((n,r)=>n+r.count,0) ?? 0)
const linuxDialog = computed(()=>({
  show:linuxConfirm.value && active.value, title:'永久删除 Linux 缓存？',actionLabel:'确认清理缓存',
  message:distro.value+' · 共 '+linuxCount.value+' 个文件。仅处理 /var/tmp 和 ~/.cache 中超过 7 天的 Rust 增量缓存及 pip 下载内容。请先停止编译。下次构建会变慢，安装依赖可能需要联网。不会进入回收站。'
}))
function queryLinux(){
  return task('检查 Linux 缓存',async()=>{
    offline.value=undefined
    linux.value=undefined
    const name=distro.value
    if (!wsl.value) {
      try { wsl.value=await disk('wsl',{distro:name}) } catch { /* Cache inspection can work without df. */ }
    }
    if (tab.value!=='空间管理' || name!==distro.value) return
    const report=await disk<LinuxReport>('linuxCache',{distro:distro.value})
    if (tab.value==='空间管理') linux.value=report
  })
}
function cleanLinux(){
  if (!linux.value || !linuxConfirm.value || busy.value) return
  const token=linux.value.token
  linuxConfirm.value=false
  linux.value=undefined
  offline.value=undefined
  wsl.value=undefined
  return task('清理 Linux 缓存',async()=>{
    const result=await disk<{removed:number;skipped:number}>('cleanLinux',{token})
    message.value='Linux 已删除 '+result.removed+' 项，跳过 '+result.skipped+' 项。Windows 需要在停止 WSL 后再检查是否适合压缩。'
    try { wsl.value=await disk('wsl',{distro:distro.value}) } catch { message.value+=' 内部容量刷新失败。' }
  })
}
function showWsl(){
  tab.value='空间管理'
  expanded.value='wsl'
  void probeWsl()
}
</script>

<template>
  <div ref="page" class="content-inner disk-page">
    <Teleport v-if="active" :to="workspaceToolbarTarget" :disabled="!workspace" defer>
      <nav class="disk-tabs cx-header-tabs" aria-label="磁盘空间视图">
        <button v-for="name in tabs" :key="name" :disabled="!!stage && !!busy" :aria-pressed="tab === name" @click="if(cleanupStatus) dismissResult(); tab = name">{{ name }}</button>
      </nav>
      <div v-if="!stage" class="cx-band-controls bar-r">
        <button class="btn-secondary" :aria-pressed="tab==='历史记录'" @click="compare">历史记录</button>
        <button v-if="preview || tab === '历史记录' || !capacity" class="btn-secondary" :title="preview ? '重新扫描当前磁盘，重置勾选和回收列表' : undefined" :disabled="!!busy" @click="drive ? scan() : init()">{{ !drive ? '刷新磁盘' : preview ? '刷新结果' : latest ? '重新扫描' : '开始扫描' }}</button>
      </div>
    </Teleport>
    <CleanupStage v-if="stage" :status="stage" @cancel="cancel" :message="message" :failures="failures"
      :retryable="!!failures.length && !!visibleItems.length" @back="dismissResult" @browse="dismissResult(); inspect()" @retry="retryFailed"/>
    <template v-else>
    <div class="line controls">
      <OptionSelect aria-label="选择磁盘" :model-value="drive" :disabled="!!busy" :menu-width="240"
        :options="Object.keys(drives).map(value => ({value, label:value + ' · 可用 ' + size(drives[value][1])}))"
        @update:model-value="selectDrive"/>
      <span v-if="latest">{{ preview ? '本次扫描' : '上次扫描' }} {{ time(latest.at) }} · 跳过 {{ latest.skipped }} 项</span>
      <template v-if="drive && tab !== '历史记录'">
        <div class="setting" title="解锁期间每 5 分钟检查容量，低于设定值时提醒一次。">剩余空间提醒
          <OptionSelect aria-label="剩余空间提醒" :model-value="limit" :disabled="!!busy || savingLimit" :aria-busy="savingLimit" @update:model-value="setLimit"
            :options="[0,5,10,20,50,100].map(value => ({value,label:value ? '低于 ' + value + ' GiB' : '关闭'}))" :menu-width="162"/>
        </div>
        <OptionSelect aria-label="统计周期" :model-value="period" @update:model-value="period = Number($event)"
          :options="[1,7,30].map(value => ({value,label:'近 ' + value + ' 天'}))"/>
      </template>
    </div>
    <p v-if="diskAlerts.error && (tab === '历史记录' || !capacity)" role="alert">提醒服务异常 · {{ diskAlerts.error }}</p>
    <p v-if="lowSpace && tab === '历史记录'" class="warning" role="alert">{{ drive }} 剩余空间低于 {{ limit }} GiB。可在清理预览中检查候选文件。</p>
    <div class="extras" v-if="(tab === '空间管理' && queue.length) || ignored.length">
      <button class="btn-secondary" v-if="queue.length && tab === '空间管理'" @click="tab='智能清理'">查看回收列表（{{ queue.length }}）</button>
      <button class="btn-secondary" v-if="ignored.length" @click="ignored=[]">恢复显示（{{ ignored.length }}）</button>
    </div>
    <p class="notice" ref="notice" v-if="busy || message" role="status">
      <span>{{ busy || message }}</span>
      <button v-if="!busy" class="btn-secondary" @click="message=''">关闭提示</button>
    </p>
    <section v-if="tab !== '历史记录' && capacity" ref="cleanupPanel" class="cleanup">
      <div class="cleanup-hero" :class="{ managed: managing }">
        <CleanupMotion v-if="active"/>
        <div>{{ managing ? drive+' 已用空间' : reviewing ? '预计可释放' : drive+' 可用空间' }}</div>
        <div aria-live="polite" class="estimate">{{ heroSize[0] }} <span>{{ heroSize[1] }}</span></div>
        <div v-if="managing && preview" class="forecast">已统计 {{ preview.root.count.toLocaleString() }} 个文件 · {{ preview.root.children.length }} 个一级目录</div>
        <div v-else-if="reviewing" class="forecast">{{ drive }} 可用空间　{{ size(capacity[1]) }}　→　<strong>{{ size(Math.min(capacity[0],capacity[1]+totalSelected)) }}</strong></div>
        <div v-else class="forecast">{{ preview?.directoryOnly ? '目录已更新，可继续查看文件占用' : preview ? '本次扫描未发现可清理项目' : '扫描统计磁盘占用，查找可清理项目' }}</div>
        <small class="goal" v-if="reviewing && deficit">{{ deficit > totalSelected ? '距提醒线还差 ' + size(deficit-totalSelected) : '预计可达到提醒线' }}</small>
      </div>
      <div v-if="!managing" class="clean-action">
        <button v-if="reviewing" class="btn-primary" :disabled="!selected.length || !!busy" @click="confirming = true">立即清理</button>
        <button v-else-if="preview" class="btn-primary" @click="inspect()">查看目录</button>
        <button v-else class="btn-primary" :disabled="!!busy" @click="scan">{{ latest ? '重新扫描' : '开始扫描' }}</button>
      </div>
      <div v-if="tab === '智能清理' && queue.length" class="project">
        <div class="heading"><h3>待回收 · {{ queue.length }} 项</h3>
          <button class="btn-secondary" :disabled="!!busy" @click="prepare(queue)">检查并回收</button>
        </div>
        <p>与下方永久删除分开处理。完成任一操作或重新扫描后，列表和勾选都会重置。</p>
        <div class="scroll-rows"><div class="row" v-for="(item,i) in queue" :key="item.path">
          <span>{{ item.path }}</span>{{ size(item.bytes) }}
          <button class="btn-secondary" :disabled="!!busy" @click="queue.splice(i,1)">移出列表</button>
        </div></div>
      </div>
      <template v-if="reviewing">
        <div class="filters">
          <input v-model="search" type="search" placeholder="搜索类别、目录或文件名" aria-label="搜索清理文件">

          <OptionSelect v-if="hasReports" aria-label="测试报告保留期限" :model-value="reportDays"
            :options="[7,30].map(value=>({value,label:'报告保留 '+value+' 天'}))" @update:model-value="retainReports(Number($event))" :menu-width="172"/>
          <label v-if="selected.length"><input v-model="onlySelected" type="checkbox" :disabled="!selected.length"> 只看已选</label>
          <small v-if="selected.length">已选 {{ selectedGroups.length }} 个类别 · {{ selected.length }} 个文件</small>
          <div class="actions">
            <button v-if="quick.length && quick.length < recommended.length" class="btn-secondary" :disabled="!!busy" @click="selected.push(...quick)">选至提醒线</button>
            <button v-if="recommended.length" class="btn-secondary" :disabled="!!busy" @click="selected.push(...recommended)">推荐选择</button>
            <button v-if="selected.length" class="btn-secondary" :disabled="!!busy" @click="selected = []">取消全选</button>
          </div>
          <span v-if="scope || group">{{ scope || group }}</span>
          <button v-if="(scope || group || search) && !onlySelected && filtered.length" class="btn-secondary" :disabled="!!busy" @click="selected=[...new Set([...selected,...filtered.map(item=>item.index)])]">勾选当前范围</button>
          <button v-if="scope || group || search || onlySelected" class="btn-secondary" @click="review()">取消限定</button>
        </div>
        <p class="hint" v-if="scope || group || search || onlySelected">仅对筛选结果批量勾选。其他已选项仍会保留。</p>
        <p v-if="items.length >= 50000" class="warning">仅列出体积最大的 50,000 项，清理后可重新扫描。</p>
        <div v-if="hiddenSelected" class="outside">有 {{ hiddenSelected }} 个已选文件不在当前筛选范围，确认时会一起删除。
          <button class="btn-secondary" @click="review(); onlySelected = true">查看全部已选</button>
        </div>
        <div v-for="part in sections" :key="part.title" class="cleanup-group">
          <div class="heading">
            <h3>{{ part.title }}</h3>
            <small>{{ part.rows.length.toLocaleString() }} 项 · {{ size(part.bytes) }}</small>
          </div>
          <CleanupTree :key="scope + group + !!search" v-model:selected="selected" :rows="part.rows" :searching="!!search.trim()"/>
        </div>
        <p v-if="!filtered.length">没有匹配的文件 <button class="btn-secondary" @click="review()">重置筛选</button></p>
        <small class="risk">{{ selectedRisk }} 确认后永久删除，不进入回收站。</small>
      </template>
    </section>
    <div v-if="tab !== '历史记录' && capacity" class="capacity">
        <div class="meter">
          <strong>可用 {{ size(capacity[1]) }}</strong> / {{ size(capacity[0]) }}
          <div class="fill"><i :style="{width: (capacity[0] ? 100 - capacity[1] / capacity[0] * 100 : 0) + '%'}"/></div>
        </div>
        <small v-if="diskAlerts.error" class="limit-note error" role="alert" :title="diskAlerts.error">提醒服务异常 · {{ diskAlerts.error }}</small>
        <small v-else-if="lowSpace" class="limit-note low" role="alert">剩余空间低于 {{ limit }} GiB</small>
        <small v-else class="limit-note">{{ capacity[0] ? '已用 '+((1-capacity[1]/capacity[0])*100).toFixed(1)+'%' : '—' }}</small>
        <span class="net">近 {{ period }} 天变化 <strong>{{ first ? delta(used(latest) - used(first)) : '—' }}</strong></span>
        <span v-if="preview?.directoryOnly" class="accent">目录已更新</span>
        <button v-else-if="preview" class="metric-link" @click="review();cleanupPanel?.scrollIntoView()">可检查 <strong class="accent">{{ size(cleanable) }}</strong></button>
        <span v-else class="accent">待扫描</span>
      </div>
    <template v-if="tab === '智能清理' && capacity">
      <section v-if="preview && !preview.directoryOnly && !scope && !group && (finding || !items.length)" class="guide">
        <template v-if="finding">
          <div :title="finding.root"><h3>{{ finding.title }} · {{ finding.growth >= 1024**3 ? interval+'内增长最多 '+delta(finding.growth) : finding.repeat ? '发现多份编译库' : '构建缓存可检查' }}</h3>

            <template v-if="rebound">此前占用曾下降，现已再次增长。</template>
            <template v-if="finding.repeat">{{ finding.repeat.name }} 有 {{ finding.repeat.count }} 种构建哈希，建议检查测试路径和编译参数。</template>
            <small v-if="buildChoice">请先停止编译。保留程序和源码，重编译会变慢，可能丢失调试符号。</small>
            <small v-if="!buildChoice" :title="finding.root">已识别目录占用 {{ size(finding.bytes) }} · 可检查 {{ size(finding.available) }}</small>
          </div>
          <button v-if="buildChoice && !selected.length && !scope && !search && !group" class="btn-primary" :disabled="!!busy" @click="chooseBuild">勾选构建缓存 {{ size(buildChoice.bytes) }}</button>
          <button class="btn-secondary" @click="reviewProject(finding.root,finding.rows)">检查该目录</button>
        </template>
        <template v-else-if="largest">
          <div><h3>未发现清理候选 · 最大文件 {{ size(largest[1]) }}</h3>{{ largest[0] }} 请先确认用途，再决定是否移除。</div>
          <button class="btn-primary" @click="inspect('',largest[0])">定位大文件</button>
        </template>
        <template v-else>
          <div><h3>未发现清理候选或大文件</h3>可以逐级打开目录，勾选普通文件或文件夹进行处理。</div>
        </template>
      </section>
      <div class="extras" v-if="preview && !scope && !group && (bigArchive || Object.keys(latest?.wsl ?? {}).length)">
        <button v-if="bigArchive" class="disclosure" @click="inspect('',bigArchive[0])" :title="bigArchive[0]">检查压缩包 · {{ bigArchive[0].split('\\').pop() }} <span>{{ size(bigArchive[1]) }} · 可能是备份</span></button>
        <button v-if="latest && Object.keys(latest.wsl).length" class="disclosure" @click="showWsl">管理 WSL <span>占用 {{ size(Object.values(latest.wsl).reduce((n,b)=>n+b,0)) }} · 单独处理</span></button>
      </div>

      <details :open="!!ruleFolder || rulesOpen" @toggle="rulesOpen=($event.target as HTMLDetailsElement).open" class="rules-toggle">
        <summary>自定义清理规则</summary>
        <CleanupRules v-if="rulesOpen || ruleFolder" :initial-folder="ruleFolder" :busy="!!busy" @saved="rulesSaved" @saving="busy = $event ? '保存规则' : ''"/>
      </details>
    </template>
    <template v-else-if="tab === '空间管理'">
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
        <p>目录占用已计入下方统计。检查仅列出符合规则的文件，手动移除会处理整个所选目录。</p>
        <article v-for="project in projects" :key="project.root" class="project">
          <div class="heading"><strong>{{ project.root }}</strong>{{ size(project.bytes) }}
            <button v-if="project.available && project.rows.length > 1" class="btn-secondary"
              @click="reviewProject(project.root,project.rows)">检查项目 {{ size(project.available) }}</button>
          </div>
          <small>{{ explain(project.kind) }}</small>
          <div v-for="row in project.rows" :key="row.label" class="row">
            <span :title="row.path">{{ row.name }} · {{ size(row.bytes) }}</span>
            <button v-if="row.available" class="btn-secondary" @click="openCache(row.label)">检查 {{ size(row.available) }}</button>
            <small v-else-if="!preview?.directoryOnly">{{ preview ? '本次预览无匹配文件' : '历史快照' }}</small>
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
        <div class="wsl-block">
          <div class="heading"><h3>1 · 检查 Linux 内部空间</h3>
            <OptionSelect :model-value="distro" @update:model-value="distro = String($event)" :disabled="!!busy" aria-label="WSL 发行版"
              :options="['', ...Object.keys(distros)].map(value => ({value,label:value || '默认发行版'}))" :menu-width="220"/>
            <button class="btn-secondary" :disabled="!!busy" @click="queryWsl">读取内部空间</button>
            <button class="btn-primary" :disabled="!!busy || !distro" @click="queryLinux">分析 Linux 缓存</button>
          </div>
          <small>{{ distro ? '将启动 '+distro : '请先选择发行版' }}。缓存分析需要 Python 3。若已停止 WSL，可跳过本步直接压缩。</small>
          <template v-if="linux">
            <div v-for="row in linux.rows" :key="row.label" class="row">
              <span>{{ row.label }} · {{ size(row.total) }}<small>可检查 {{ row.count }} 项 · {{ size(row.bytes) }} · 无法访问 {{ row.skipped }} 项</small></span>
            </div>
            <p v-if="linux.root">当前为 root 用户，只展示占用。</p>
            <p v-else-if="!linuxCount">没有符合条件的缓存。其他文件和近期构建会保留。</p>
            <p v-else>仅列出至少 7 天前的 Rust 增量数据与 pip 下载缓存，每个目录最多 50,000 项。Linux 删除量不计入 Windows 可释放空间。</p>
            <button v-if="linuxCount && !linux.root" class="btn-secondary" :disabled="!!busy" @click="linuxConfirm=true">清理 Linux 缓存</button>
          </template>
          <small v-if="imageGap != null">与上次扫描的虚拟磁盘占用相差 {{ size(imageGap) }}，含文件系统开销，实际回收量需压缩后确认。</small>
          <p v-if="wsl">总计 {{ size(wsl.total) }} · 已用 {{ size(wsl.used) }} · 可用 {{ size(wsl.free) }}</p>
        </div>
        <div class="wsl-block offline">
          <div class="heading"><h3>2 · 离线压缩</h3>
            <button class="btn-secondary" :disabled="!!busy" @click="copyShutdown">复制停止命令</button>
            <button class="btn-secondary" :disabled="!!busy" @click="probeWsl">重新检测</button>
          </div>
          <p>先备份并保存工作，退出 Docker Desktop。在终端执行 <code>wsl --shutdown</code> 会停止所有发行版。停止后点「重新检测」，无需重扫整盘。</p>
          <div v-for="row in offline?.rows" :key="row.name" class="row cache-row">
            <span><strong>{{ row.name }}</strong> · {{ row.path }}
              <small v-if="row.reason">{{ row.reason }}</small>
            </span>
            <button v-if="row.reason === null" class="btn-secondary" :disabled="!!busy" @click="compactName = row.name">压缩虚拟磁盘</button>
          </div>
          <p v-if="offline && !offline.rows.length">未找到当前用户注册的 WSL 2 虚拟磁盘。请用 <code>wsl -l -v</code> 检查发行版和版本。</p>
          <p v-if="!offline && !busy">请在停止 WSL 后重新检测磁盘状态。</p>
        </div>
      </section>
    </template>
    <p v-else-if="!latest">点击「开始扫描」生成首份磁盘快照。扫描只读取文件属性，不删除文件。</p>
    <template v-else-if="tab === '历史记录'">
      <section v-if="latest">
        <div class="heading"><h3>已用空间趋势</h3>
          <OptionSelect aria-label="历史周期" :model-value="period" @update:model-value="period=Number($event)"
            :options="[1,7,30].map(value=>({value,label:'近 '+value+' 天'}))"/>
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
    <section>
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
    </template>
    <KeepAlive v-if="preview" :key="drive" :max="1">
      <DiskAnalysis v-if="tab === '空间管理'" :key="analysisVisit" @batch="prepare" :initial-folder="initialFolder" :initial-file="initialFile"
        :drive="drive" :preview="preview" @rule="createRule" :busy="!!busy" :ignored="ignored" @action="manualAction"/>
    </KeepAlive>
    </template>
    <Teleport to="body"><ConfirmDialog :dialog="recycleDialog" @cancel="pending=undefined" @confirm="recycle"/></Teleport>
    <Teleport to="body"><ConfirmDialog :dialog="linuxDialog" @cancel="linuxConfirm=false" @confirm="cleanLinux"/></Teleport>
    <Teleport to="body"><ConfirmDialog :dialog="compactDialog" @cancel="compactName = ''" @confirm="compact"/></Teleport>
    <Teleport to="body"><ConfirmDialog :dialog="dialog" @cancel="confirming = false" @confirm="clean"/></Teleport>
  </div>
</template>

<style scoped>
.notice {display:flex;align-items:center;justify-content:space-between;gap:12px; background:var(--accent-soft); border-radius:8px; padding:10px 14px; line-height:1.7 }
.notice button {flex-shrink:0}
.guide > button {white-space:nowrap}

.guide small {display:block; margin-top:4px}
.extras .disclosure { max-width:100%; overflow-wrap:anywhere; text-align:left; flex-wrap:wrap }

.project { margin:12px 0; background:var(--sunken); padding:14px; border-radius:9px; overflow-wrap:anywhere }
.project .heading strong { flex:1; min-width:0 }
.project .row:last-child { border:0; padding-bottom:0 }
.scroll-rows { max-height:200px; overflow:auto }
details { margin-bottom:16px; }
summary { cursor:pointer; color:var(--text-brand); padding:6px 0; }
.guide, .heading, .setting { display:flex; align-items:center; gap:10px; flex-wrap:wrap; }
.heading { justify-content:space-between; margin-bottom:12px; }
.heading h3 { margin:0; }
.guide { border:1px solid color-mix(in srgb,var(--accent) 24%,var(--border)); background:linear-gradient(112deg,var(--accent-soft),var(--panel-bg)); padding:10px 14px; border-radius:10px; color:var(--text-secondary); line-height:1.5; }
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
.cleanup { display:flex; flex-direction:column;  padding-bottom:0; }
.filters,.actions { display:flex; align-items:center; flex-wrap:wrap; gap:10px; }
.filters span { max-width:100%; overflow-wrap:anywhere; color:var(--text-secondary); }
section.cleanup {padding:0;background:none;border:0;max-width:1080px;margin:0 auto 18px}
.cleanup-hero {isolation:isolate;text-align:center;position:relative;padding:16px 6px 56px;color:var(--text-secondary);background:radial-gradient(ellipse at center bottom,color-mix(in srgb,#4985df 14%, transparent),transparent 75%)}
.cleanup-hero.managed {padding-bottom:24px}
.cleanup-hero :deep(canvas) {z-index:-1}
.estimate {font-size:clamp(36px,5.5vh,52px);font-weight:650;letter-spacing:-1.4px;color:var(--text);line-height:1.35}
.estimate span {font-size:19px;letter-spacing:0;font-weight:500;color:var(--text-secondary)}
.goal {position:absolute;bottom:12px;right:0;max-width:30%;text-align:right}
.forecast strong {color:var(--text-brand)}
.clean-action {position:sticky;top:0;z-index:2;align-self:center;margin:-43px 0 28px}
.clean-action button {border-radius:22px;width:180px;height:38px;font-size:var(--text-base);box-shadow:0 3px 15px color-mix(in srgb,var(--accent) 18%,transparent)}
.clean-action button:disabled {background:var(--sunken);color:var(--text-secondary);opacity:1}
.cleanup-group {margin-bottom:15px}
.cleanup-group .heading {margin:0 1px 8px}
.cleanup .filters {gap:8px 12px}
.filters input[type=search] {width:190px;max-width:100%}
.actions {margin-left:auto}
.actions button {padding:5px 9px}
.cleanup-group :deep(button),.cleanup-group :deep(input) {scroll-margin-top:72px}
.disk-page .line.controls {margin:4px 0 8px}
@media(max-height:680px){.cleanup-hero{padding-top:4px}.clean-action{margin-bottom:24px}}
.outside { color:var(--warning); }
.totals .accent { font-size:var(--text-base); }
.rank { width:100%; }
.rank:disabled { cursor:default; }
.rank:enabled:hover { background:var(--hover); }
input[type=checkbox] { accent-color:var(--accent); }
.metric-link { background:none; text-align:left; font:inherit; color:inherit; cursor:pointer; border:0; padding:0; white-space:nowrap; }
.metric-link:hover { color:var(--accent); }
small { color:var(--text-muted); font-size:var(--text-xs); line-height:1.6; }
.row small { display:block; margin-top:4px; }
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
.capacity {display:flex; align-items:center; gap:16px; padding:11px 14px; border-radius:9px; margin-bottom:10px; color:var(--text-secondary); background:var(--panel-bg); border:1px solid var(--border)}
.capacity strong {color:var(--text); font-size:var(--text-base)}
.capacity .accent {color:var(--accent)}
.meter {flex:1; white-space:nowrap}
.meter .fill {margin-top:6px}
.limit-note {flex:0 1 146px; min-width:0}
.filters {margin-bottom:12px}
@media(max-width:960px) {
  .controls > span { display:none }
  .capacity .net {display:none}
  .capacity {gap:9px}
  .disk-page .line.controls {margin:10px 0}
}
.extras { display:flex; flex-wrap:wrap; gap:8px; margin-bottom:12px; }
.disclosure { display:inline-flex; align-items:center; gap:8px; padding:7px 10px; border-radius:var(--radius-sm);
  color:var(--text-secondary); background:var(--panel-bg); border:1px solid var(--border); font:inherit; cursor:pointer; }
.disclosure span { color:var(--text-muted); font-size:var(--text-xs); }
.disclosure:hover { background:var(--hover); }
.disclosure[aria-expanded=true] { background:var(--accent-soft); color:var(--text-brand); border-color:var(--accent); }
.disclosure[aria-expanded=true] :deep(svg) { transform:rotate(180deg); }
section { min-width: 0; padding: 16px; margin-bottom: 14px; border-radius: 10px; border: 1px solid var(--border); background: var(--panel-bg); }
p { color: var(--text-secondary); }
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
