<script setup lang="ts">
import { writeClipboardText } from '../utils/clipboard'
import AppIcon from '../components/shared/AppIcon.vue'
import OptionSelect from "../components/shared/OptionSelect.vue"
import { diagnosis, isIgnored, explain, selectionImpact, cacheProjects, cacheFolder, groupsFor, priorityDrive, suggestedIndices } from '../components/disk/advice'
import { diskAlerts, refreshDiskMonitor } from '../services/diskMonitor'
import { computed, nextTick, watch, onBeforeUnmount, onMounted, ref, shallowRef, watchEffect } from 'vue'
import { useWorkspaceLayout, workspaceToolbarTarget } from '../components/layout/workspaceLayout'
import DiskActions from '../components/disk/DiskActions.vue'
import { isProtected } from '../components/disk/analysis'
import DiskAnalysis from '../components/disk/DiskAnalysis.vue'
import DiskHistoryPanel from '../components/disk/DiskHistoryPanel.vue'
import DiskWslPanel, { type WslLinuxReport, type WslOfflineCheck } from '../components/disk/DiskWslPanel.vue'
import CleanupMotion from '../components/disk/CleanupMotion.vue'
import CleanupStage, { type CleanupStatus, type CompactStatus } from '../components/disk/CleanupStage.vue'
import CleanupTree from '../components/disk/CleanupTree.vue'
import SmartExtras from '../components/disk/SmartExtras.vue'
import { coveredPaths, fileSections, guestChoices, guestWarning, reviewFolders, runCleanup, type Step } from '../components/disk/cleanupPlan'
import TempReview from '../components/disk/TempReview.vue'
import { openDiskRule, rulesRevision } from '../services/diskSettings'
import ConfirmDialog from '../components/shared/ConfirmDialog.vue'
import { usePageActive } from '../composables/usePageActive'
import { usePageHeadStore } from '../stores/pageHead'
import { disk, size, used, ranked, type ScanProgress, type ManualItem, type Snapshot, type DirectoryIndex, type Preview } from '../services/api/disk'

defineOptions({ name: 'disk' })
const active = usePageActive()
const workspace = useWorkspaceLayout()
const head = usePageHeadStore()
watchEffect(() => { if (active.value) head.setHead('磁盘空间') })
const historyOpen = ref(false)
const managerOpen = ref(false)
const managerVisible = computed(() => managerOpen.value && !historyOpen.value)
const manager = ref<HTMLElement>()
const queuePanel = ref<HTMLElement>()
const drives = ref<Record<string, [number, number]>>({})
const drive = ref('')
const history = shallowRef<Snapshot[]>([])
const preview = shallowRef<Preview>()
const selected = ref<number[]>([])
const busy = ref('')
const progress = shallowRef<ScanProgress>({ count:0, totals:{} })
const startStopped = ref(false)
const pickedFolders = ref<number[]>([])
const pickedActions = ref<string[]>([])
const smartFolders = computed(() => reviewFolders(preview.value?.tempFolders ?? [], ignored.value))
const otherFolders = computed(() => (preview.value?.tempFolders ?? []).filter(row => !row.test && !row.installer))
const selectedFolders = computed(() => {
  const ids = new Set(pickedFolders.value)
  return smartFolders.value.filter(row => ids.has(row.id))
})
const covered = computed(() => coveredPaths(selectedFolders.value))
const guests = computed(() => preview.value?.guests ?? [])
const chosenGuests = computed(() => guestChoices(guests.value, pickedActions.value))
const extraSelected = computed(() => !!(selectedFolders.value.length || chosenGuests.value.length))
const folderBytes = computed(() => selectedFolders.value.reduce((n,row) => n + row.bytes,0))
const linuxBytes = computed(() => chosenGuests.value.reduce((n,row) => n + row.bytes,0))
const trimCount = computed(() => chosenGuests.value.filter(g => g.trim).length)
const folderTicket = ref<string>()
const preflightSkips = ref<{path:string;reason:string}[]>([])
function clearSelection() {
  selected.value = []
  pickedFolders.value = []
  pickedActions.value = []
  folderTicket.value = undefined
  preflightSkips.value = []
}
const cancelling = ref(false)
const scanning = computed(() => busy.value === '扫描中')
const message = ref('')
const wsl = ref<{ total: number; used: number; free: number }>()
const distros = ref<Record<string, string>>({})
const distro = ref('')
const offline = shallowRef<WslOfflineCheck>()
const compactName = ref('')
const trimFirst = ref(false)
function requestCompact(name: string, trim: boolean) {
  trimFirst.value = trim
  compactName.value = name
}
const targetImage = computed(() => offline.value?.rows.find(row => row.name === compactName.value && (trimFirst.value ? row.canTrim : row.reason === null)))
const compactDialog = computed(() => ({
  show: !!compactName.value && active.value,
  title: trimFirst.value ? '停止所选发行版并深度压缩？' : '确认压缩离线虚拟磁盘？',
  message: compactName.value + ' · ' + targetImage.value?.path +
    (trimFirst.value
      ? '。请保存工作、备份重要数据并退出 Docker Desktop。将启动该发行版，以 root 执行 sync 和 fstrim /，随后强制停止该发行版。运行中的任务会中断，未保存的数据可能丢失。'
      : '。请先备份重要数据，确保发行版已停止。') +
    '压缩可能持续数分钟，期间请勿启动 WSL、退出 Desko 或关闭电脑。操作无法撤销。',
  actionLabel: trimFirst.value ? '已保存，停止并深度压缩' : '已备份，开始压缩',
}))
const limit = computed(() => diskAlerts.value.limits[drive.value] ?? 0)
const lowSpace = computed(() => diskAlerts.value.low.includes(drive.value))
const period = ref(7)
const baseline = ref(1)
const latest = computed(() => history.value[0])
const series = computed(() => history.value.filter(s => s.at >= Date.now() - period.value * 86400000).reverse())
const first = computed(() => series.value.length > 1 ? series.value[0] : undefined)
const delta = (n: number) => (n > 0 ? '+' : '') + size(n)
const time = (at: number) => new Date(at).toLocaleString('zh-CN', { hour12: false })
const items = computed(() => preview.value?.items ?? [])
const ignored = ref<string[]>([])
watch(covered, contains => {
  if (selectedFolders.value.length) selected.value = selected.value.filter(i => !contains(items.value[i].path))
})
const reportDays=ref(7)
const hasReports=computed(()=>items.value.some(item=>item.kind.endsWith('测试报告')))
function retainReports(days:number){
  reportDays.value=days
  const visible=new Set(visibleItems.value.map(item=>item.index))
  selected.value=selected.value.filter(index=>visible.has(index))
}
const visibleItems = computed(() => items.value.map((item,index) => ({...item,index}))
  .filter(item => (!item.kind.endsWith('测试报告') || (item.ageDays ?? 7)>=reportDays.value)
    && !isIgnored(item.path,ignored.value) && !covered.value(item.path)))
const cleanable = computed(() => visibleItems.value.reduce((n, item) => n + item.bytes, 0))
const totalSelected = computed(() => selected.value.reduce((n, i) => n + items.value[i].bytes, 0))
const hiddenSelected = computed(() => {
  const shown = new Set(filtered.value.map(item => item.index))
  return selected.value.filter(index => !shown.has(index)).length
})
const capacity = computed(() => drives.value[drive.value])

const expanded = ref<'cache' | 'wsl' | ''>('')
const hasWsl = computed(() => Object.keys(distros.value).length > 0 || Object.keys(latest.value?.wsl ?? {}).length > 0)
const imageBytes = computed(() => Object.values(latest.value?.wsl ?? {}).reduce((sum, n) => sum + n, 0))
const cacheSize = computed(() => caches.value.reduce((total, [,bytes]) => total + bytes, 0))
const category = ref('')
const caches = computed(() => ranked(preview.value?.caches ?? latest.value?.caches ?? {}))
const kinds = computed(() => [...new Set(caches.value.map(([path]) => path.split(' · ')[0]))])
const analysisVisit = ref(0)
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
  if (!project?.kind.startsWith('Rust ')) return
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
    expanded.value = 'cache'
  }
}
const largest = computed(() => preview.value?.large.find(([path])=>!isProtected(path) && !isIgnored(path,ignored.value)))
function inspect(file = '') {
  expanded.value = ''
  if (file) {
    analysisVisit.value++
    initialFile.value = file
  }
  managerOpen.value = true
  void nextTick(() => manager.value?.scrollIntoView({block:'start'}))
}
function review(kind = '', folder = '') {
  group.value = kind
  projectPaths.value = []
  scope.value = folder
  search.value = ''
  onlySelected.value = false
  if (kind || folder) void nextTick(()=>cleanupPanel.value?.scrollIntoView({block:'start'}))
}
function compare() {
  if (first.value) baseline.value = history.value.indexOf(first.value)
  historyOpen.value = true
  page.value?.scrollTo(0,0)
}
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
const sections = computed(() => fileSections(filtered.value))
const selectedSet = computed(() => new Set(selected.value))
function selectSection(rows: {index:number}[], enable: boolean) {
  const ids = new Set(selectedSet.value)
  for (const row of rows) enable ? ids.add(row.index) : ids.delete(row.index)
  selected.value = [...ids]
}
const recommended = computed(() => suggestedIndices(filtered.value,selected.value,0))
const quick = computed(() => deficit.value <= totalSelected.value ? [] :
  suggestedIndices(filtered.value, selected.value, deficit.value - totalSelected.value))
const selectedGroups = computed(() => groupsFor(selected.value.map(i => items.value[i])))
watch(selected, list => { if (!list.length) onlySelected.value = false }, { deep:true })
const selectedRisk = computed(() => selectionImpact(selected.value.map(i => items.value[i])))
const confirming = ref(false)
const cleanDialog = computed(() => {
  const lines: string[] = []
  if (chosenGuests.value.length) lines.push(guestWarning(chosenGuests.value))
  if (preflightSkips.value.length) lines.push('跳过未通过复核的 ' + preflightSkips.value.length + ' 个目录。' + preflightSkips.value[0].reason)
  if (selected.value.length) {
    lines.push('共 ' + selected.value.length + ' 个文件，合计 ' + size(totalSelected.value)
      + (hiddenSelected.value ? '，含当前筛选未显示的 ' + hiddenSelected.value + ' 项' : '')
      + '。永久删除，不会进入回收站，无法撤销。')
    lines.push(...selectedGroups.value.map(row => row.kind + ' · ' + row.count + ' 项 · ' + size(row.bytes)))
    if (scope.value) lines.push('当前范围 ' + scope.value)
    lines.push(selectedRisk.value)
  }
  if (selectedFolders.value.length) {
    lines.push('将 ' + selectedFolders.value.length + ' 个完整目录移入回收站（' + size(folderBytes.value) + '）。回收站仍占用空间。如系统提示永久删除，请取消。')
    lines.push(...selectedFolders.value.slice(0,5).map(row => row.path))
    if (selectedFolders.value.length > 5) lines.push('其余 ' + (selectedFolders.value.length - 5) + ' 个目录可在清单中展开核对。')
  }
  return {
    show: confirming.value && active.value,
    title: extraSelected.value ? '确认执行所选清理任务？' : '永久删除所选文件？',
    actionLabel: trimCount.value ? '已保存，清理并压缩' : extraSelected.value ? '确认清理' : '永久删除',
    message: lines.filter(Boolean).join('\n'),
  }
})
function askCleanup() {
  if (!preview.value || busy.value) return
  preflightSkips.value = []
  if (!selectedFolders.value.length) {
    confirming.value = true
    return
  }
  const token = preview.value.token
  const targets = selectedFolders.value.map(row => ({ folder:row.id }))
  return task('复核临时目录和占用状态', async () => {
    const plan = await disk<Plan & {skipped?: typeof preflightSkips.value}>('prepareRecycle',{token,targets,classified:true})
    if (!active.value || preview.value?.token !== token) return
    if (plan.skipped?.length) {
      preflightSkips.value = plan.skipped
      const accepted = new Set(plan.rows.map(row=>row.path))
      pickedFolders.value = selectedFolders.value.filter(row=>accepted.has(row.path)).map(row=>row.id)
      if (!extraSelected.value && !selected.value.length) {
        message.value = '所选目录均未通过复核。' + plan.skipped[0].reason
        return
      }
    }
    folderTicket.value = plan.ticket
    confirming.value = true
  })
}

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
function reset(keepDirectory = false) {
  confirming.value = false
  if (!keepDirectory) {
    managerOpen.value = false
    analysisVisit.value++
    initialFile.value = ''
  }
  cleanupStatus.value = undefined
  linux.value=undefined
  wsl.value=undefined
  linuxConfirm.value=false
  if (!keepDirectory) ignored.value = []
  failures.value = []
  retryIndices.value = []
  projectPaths.value = []
  pending.value = undefined
  queue.value = []
  preview.value = undefined
  clearSelection()
  expanded.value = ''
  offline.value = undefined
  category.value = group.value = scope.value = ''
  baseline.value = 1
  search.value = ''
  onlySelected.value = false
  compactName.value = ''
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
watch(rulesRevision, () => {
  reset()
  message.value = '规则已保存。请重新扫描以生成新的预览。'
})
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
  historyOpen.value = false
  return task('扫描中', async () => {
    reset()
    page.value?.scrollTo(0,0)
    progress.value = {count:0,totals:{}}
    cancelling.value = false
    let polling = false
    const interval = setInterval(async () => {
      if (polling || !active.value || cancelling.value) return
      polling = true
      try {
        const status = await disk<ScanProgress | number>('progress')
        if (timer === interval && scanning.value && status) {
          progress.value = typeof status === 'number' ? {count:status,totals:{}} : status
        }
      } catch { /* The scan request reports errors independently. */ }
      finally { polling = false }
    },250)
    timer = interval
    const result = await disk<Preview>('scan', { drive: drive.value, ...(startStopped.value ? {startStopped:true} : {}) })
    if (cancelling.value) return
    history.value = result.history
    preview.value = result
    selected.value = suggestedIndices(visibleItems.value,[],0)
    drives.value[drive.value] = [latest.value.total, latest.value.free]
  })
}
const queue = ref<ManualItem[]>([])
const failures = ref<{path:string; reason:string}[]>([])
const retryIndices = ref<number[]>([])
const visibleRetries = computed(() => {
  const retry = new Set(retryIndices.value)
  return visibleItems.value.filter(item => retry.has(item.index)).map(item => item.index)
})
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
    message.value = '已加入回收列表。可继续添加，或在本页上方检查并回收。'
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
      clearSelection()
      queue.value = []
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
const compactStatus = shallowRef<CompactStatus>()
const page = ref<HTMLElement>()
const stage = computed(() => scanning.value
  ? {drive:drive.value,processed:progress.value.count,progress:progress.value,cancelling:cancelling.value}
  : compactStatus.value ?? cleanupStatus.value)
const reviewing = computed(() => !!(items.value.length || smartFolders.value.length || guests.value.length))
const heroSize = computed(() => size(reviewing.value ? cleanable.value : capacity.value?.[1] ?? 0).split(' '))
function dismissResult() {
  if (compactStatus.value?.done) {
    compactStatus.value = undefined
    message.value = ''
    page.value?.scrollTo(0,0)
    return
  }
  if (cleanupStatus.value?.result) {
    const current = preview.value
    reset(true)
    preview.value = current
  }
  message.value = ''
  page.value?.scrollTo(0,0)
}
watch(active, visible => {
  if (visible) return
  confirming.value = false
  if (compactStatus.value?.done || cleanupStatus.value?.result) dismissResult()
  if (!busy.value) message.value=''
  pending.value=undefined
  linuxConfirm.value=false
  compactName.value=''
})
watch(historyOpen, () => { if (!busy.value) message.value='' })
function retryFailed(){
  preflightSkips.value = []
  selected.value = [...visibleRetries.value]
  confirming.value = selected.value.length > 0
}
function clean() {
  const previous = preview.value
  if (!confirming.value || !active.value || !previous || (!selected.value.length && !extraSelected.value) || busy.value) return
  const indices = [...selected.value]
  const folders = selectedFolders.value
  const guests = chosenGuests.value
  const ticket = folders.length ? folderTicket.value : undefined
  if (folders.length && !ticket) return
  const skips = preflightSkips.value
  const mixed = extraSelected.value || !!skips.length
  reset(true)
  const total = Math.max(1, indices.length)
  cleanupStatus.value = {total, processed:0, bytes:0, kind:''}
  page.value?.scrollTo(0,0)
  return task('清理中', async () => {
    const before = await freeNow()
    const update = (steps:Step[], file?:{total:number;processed:number;bytes:number;kind:string}) => {
      const current = steps.find(s => s.state === 'active')
      const processed = steps.filter(s => s.state === 'done' || s.state === 'warning').length
      cleanupStatus.value = {
        total:steps.length, processed, bytes:0, kind:current?.title ?? '',
        ...file, steps:mixed ? [...steps] : undefined, indeterminate: mixed && !file,
      }
    }
    const result = await runCleanup({ preview:previous, indices, folders, ticket, guests, update })
    preview.value = result.preview
    retryIndices.value = result.retryIndices
    failures.value = [...skips, ...result.failures]
    message.value = result.summary
    const after = await refreshCapacity(before)
    const change = before != null && after != null ? after-before : undefined
    cleanupStatus.value = {
      total, processed:total, bytes:result.removedBytes, kind:'',
      steps:mixed ? result.steps : undefined,
      result:{skipped:result.skipped,change,errors:skips.length + result.steps.filter(s=>s.state==='warning').length},
    }
    if (!active.value) dismissResult()
  })
}
// Advanced controls remain available for a separate manual check.
watch([managerVisible, drive], async ([visible], _, onCleanup) => {
  if (!visible) {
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
    const result = await disk<WslOfflineCheck>('probeWsl')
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
function inspectWsl() {
  managerOpen.value = true
  if (expanded.value !== 'wsl') toggleWsl()
  void nextTick(() => manager.value?.scrollIntoView({block:'start'}))
}
function compact() {
  const name = compactName.value
  if (!targetImage.value || !offline.value || busy.value) return
  const token = offline.value.token
  const trim = trimFirst.value
  compactName.value = ''
  offline.value = undefined
  return task('正在压缩，请勿关闭应用或启动 WSL', async () => {
    compactStatus.value = { distro: name, trim }
    try {
      const r = await disk<{ before: number; after: number }>('compact', { token, distro: name, ...(trim ? { trim } : {}) })
      compactStatus.value = { distro: name, trim, before: r.before, after: r.after, done: true }
      message.value = name + ' 压缩完成，磁盘占用从 ' + size(r.before) + ' 变为 ' + size(r.after) +
        (r.before > r.after ? '，释放 ' + size(r.before - r.after) + '。' : '。本次未释放额外空间，Linux 内部空闲空间不等于可压缩空间。')
      drives.value = await disk('drives')
      if (!active.value) dismissResult()
    } catch (error) {
      compactStatus.value = undefined
      throw error
    }
  })
}
function queryWsl() {
  return task('读取 WSL', async () => {
    wsl.value = undefined
    offline.value = undefined
    wsl.value = await disk('wsl', { distro: distro.value || null })
  })
}
const imageGap = computed(()=>{
  const path=distros.value[distro.value]
  const bytes=latest.value?.wsl[path]
  if (!bytes || !wsl.value) return undefined
  return Math.max(0,bytes-wsl.value.used)
})
const linux = shallowRef<WslLinuxReport>()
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
    if (!managerVisible.value || name!==distro.value) return
    const report=await disk<WslLinuxReport>('linuxCache',{distro:distro.value})
    if (managerVisible.value) linux.value=report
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
    const result=await disk<{removed:number;skipped:number;stale:number}>('cleanLinux',{token})
    message.value='Linux 已删除 '+result.removed+' 项，跳过 '+result.skipped+' 项。'+
      (result.stale ? result.stale+' 个范围已变化，请重新检查。' : '保存工作后，可选择深度压缩回收 Windows 空间。')
    try { wsl.value=await disk('wsl',{distro:distro.value}) } catch { message.value+=' 内部容量刷新失败。' }
    if (expanded.value === 'wsl') {
      try { offline.value=await disk<WslOfflineCheck>('probeWsl') }
      catch { message.value+=' 请点「重新检测」刷新压缩选项。' }
    }
  })
}
</script>

<template>
  <div ref="page" class="content-inner disk-page">
    <Teleport v-if="active" :to="workspaceToolbarTarget" :disabled="!workspace" defer>
      <div v-if="!stage" class="cx-band-controls bar-r">
        <button v-if="!historyOpen" class="btn-secondary" :disabled="!!busy" :aria-pressed="!managerOpen" @click="managerOpen=false; page?.scrollTo(0,0)">智能清理</button>
        <button v-if="!historyOpen" class="btn-secondary" :disabled="!!busy" :aria-pressed="managerOpen" @click="inspect()">空间分析</button>
        <button v-if="historyOpen" class="btn-secondary" @click="historyOpen=false">返回磁盘空间</button>
        <button v-else class="btn-secondary" :disabled="!!busy" @click="compare">历史记录</button>
        <button v-if="preview || historyOpen || !capacity" class="btn-secondary" :title="preview ? '重新扫描当前磁盘，重置勾选和回收列表' : undefined" :disabled="!!busy" @click="drive ? scan() : init()">{{ !drive ? '刷新磁盘' : preview ? '刷新结果' : latest ? '重新扫描' : '开始扫描' }}</button>
      </div>
    </Teleport>
    <CleanupStage v-if="stage" :status="stage" @cancel="cancel" :message="message" :failures="failures"
      :retryable="!!visibleRetries.length" @back="dismissResult" @browse="dismissResult(); inspect()" @retry="retryFailed"/>
    <template v-else>
    <div class="line controls">
      <OptionSelect aria-label="选择磁盘" :model-value="drive" :disabled="!!busy" :menu-width="240"
        :options="Object.keys(drives).map(value => ({value, label:value + ' · 可用 ' + size(drives[value][1])}))"
        @update:model-value="selectDrive"/>
      <span v-if="latest">{{ preview ? '本次扫描' : '上次扫描' }} {{ time(latest.at) }} · 跳过 {{ latest.skipped }} 项</span>
      <template v-if="drive && !historyOpen">
        <OptionSelect aria-label="统计周期" :model-value="period" @update:model-value="period = Number($event)"
          :options="[1,7,30].map(value => ({value,label:'近 ' + value + ' 天'}))"/>
        <label class="scan-choice" title="默认检查当前盘运行中的 WSL 发行版。勾选后，下次扫描也会启动已停止的发行版，扫描结束后保持运行。">
          <input type="checkbox" v-model="startStopped" :disabled="!!busy">扫描时启动已停止的 WSL
        </label>
      </template>
    </div>
    <p v-if="diskAlerts.error && (historyOpen || !capacity)" role="alert">提醒服务异常 · {{ diskAlerts.error }}</p>
    <p v-if="lowSpace && historyOpen" class="warning" role="alert">{{ drive }} 剩余空间低于 {{ limit }} GiB。可在清理预览中检查候选文件。</p>
    <div class="extras" v-if="!historyOpen && ignored.length">
      <button class="btn-secondary" @click="ignored=[]">恢复显示（{{ ignored.length }}）</button>
    </div>
    <p class="notice" ref="notice" v-if="busy || message" role="status">
      <span>{{ busy || message }}</span>
      <button v-if="!busy" class="btn-secondary" @click="message=''">关闭提示</button>
    </p>
    <section v-if="!historyOpen && capacity" ref="cleanupPanel" class="cleanup">
      <div class="cleanup-hero">
        <CleanupMotion v-if="active"/>
        <div>{{ reviewing ? 'Windows 可清理文件 · ' + visibleItems.length.toLocaleString() + ' 项' : drive+' 可用空间' }}</div>
        <div aria-live="polite" class="estimate">{{ heroSize[0] }} <span>{{ heroSize[1] }}</span></div>
        <div v-if="reviewing" class="forecast">
          <strong>已选预计释放 {{ size(totalSelected) }}</strong>
          <template v-if="selected.length">　{{ drive }} 可用空间 {{ size(capacity[1]) }} → {{ size(Math.min(capacity[0],capacity[1]+totalSelected)) }}</template>
          <template v-else-if="!extraSelected">　请在下方核对并勾选</template>
          <div class="additional" v-if="!extraSelected && (smartFolders.length || guests.length)">
            <span v-if="smartFolders.length">可复核 {{ smartFolders.length }} 个临时目录</span>
            <span v-if="guests.length">WSL · {{ guests.length }} 个发行版</span>
          </div>
          <div class="additional" v-if="extraSelected">
            <span v-if="selectedFolders.length">移至回收站 {{ selectedFolders.length }} 个目录 · {{ size(folderBytes) }}</span>
            <span v-if="linuxBytes">Linux 内部 {{ size(linuxBytes) }}</span>
            <span v-if="trimCount">深度压缩 {{ trimCount }} 个发行版</span>
          </div>
        </div>
        <div v-else class="forecast">{{ preview?.directoryOnly ? '目录已更新，可继续查看文件占用' : preview ? '没有符合文件清理规则的项目' : '扫描统计磁盘占用，查找可清理项目' }}</div>
        <small class="goal" v-if="reviewing && deficit">{{ deficit > totalSelected ? '距提醒线还差 ' + size(deficit-totalSelected) : '预计可达到提醒线' }}</small>
        <div class="clean-action">
          <button v-if="reviewing" class="btn-primary" :disabled="(!selected.length && !extraSelected) || !!busy" @click="askCleanup">立即清理</button>
          <button v-else-if="preview" class="btn-primary" @click="inspect()">查看目录</button>
          <button v-else class="btn-primary" :disabled="!!busy" @click="scan">{{ latest ? '重新扫描' : '开始扫描' }}</button>
        </div>
      </div>
      <div class="review-links" v-if="preview && ((imageBytes && !guests.length) || bigArchive)">
        <span>空间分析</span>
        <button v-if="imageBytes && !guests.length" class="btn-secondary" :disabled="!!busy" @click="inspectWsl">查看 WSL 占用 · {{ size(imageBytes) }}</button>
        <button v-if="bigArchive" class="btn-secondary" :disabled="!!busy" :title="bigArchive[0]" @click="inspect(bigArchive[0])">
          最大压缩包 · {{ bigArchive[0].split('\\').pop() }} · {{ size(bigArchive[1]) }}
        </button>
      </div>
      <div ref="queuePanel" v-if="queue.length" class="project">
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
          <input v-if="items.length" v-model="search" type="search" placeholder="筛选 Windows 文件" aria-label="搜索清理文件">

          <OptionSelect v-if="hasReports" aria-label="测试报告保留期限" :model-value="reportDays"
            :options="[7,30].map(value=>({value,label:'报告保留 '+value+' 天'}))" @update:model-value="retainReports(Number($event))" :menu-width="172"/>
          <label v-if="selected.length"><input v-model="onlySelected" type="checkbox" :disabled="!selected.length"> 只看已选</label>
          <small v-if="selected.length">已选 {{ selectedGroups.length }} 个类别 · {{ selected.length }} 个文件</small>
          <div class="actions">
            <button v-if="quick.length && quick.length < recommended.length" class="btn-secondary" :disabled="!!busy" @click="selected.push(...quick)">选至提醒线</button>
            <button v-if="recommended.length" class="btn-secondary" :disabled="!!busy" @click="selected.push(...recommended)">推荐选择</button>
            <button v-if="selected.length || extraSelected" class="btn-secondary" :disabled="!!busy" @click="clearSelection">取消全选</button>
          </div>
          <span v-if="scope || group">{{ scope || group }}</span>
          <button v-if="(scope || group || search) && !onlySelected && filtered.length" class="btn-secondary" :disabled="!!busy" @click="selected=[...new Set([...selected,...filtered.map(item=>item.index)])]">勾选当前范围</button>
          <button v-if="scope || group || search || onlySelected" class="btn-secondary" @click="review()">取消限定</button>
        </div>
        <p class="hint" v-if="scope || group || search || onlySelected">仅对筛选结果批量勾选。其他已选项仍会保留。</p>
        <p v-if="items.length >= 50000" class="warning">仅列出体积最大的 50,000 项，清理后可重新扫描。</p>
        <div v-if="hiddenSelected" class="outside">有 {{ hiddenSelected }} 个已选文件不在当前筛选范围，清理时会一起删除。
          <button class="btn-secondary" @click="review(); onlySelected = true">查看全部已选</button>
        </div>
        <div v-for="part in sections" :key="part.title" class="cleanup-group">
          <div class="heading">
            <h3><label class="select-part">
              <input type="checkbox" :aria-label="'选择整组 '+part.title"
                :checked="part.rows.every(r => selectedSet.has(r.index))"
                :indeterminate="part.rows.some(r => selectedSet.has(r.index)) && !part.rows.every(r => selectedSet.has(r.index))"
                @change="selectSection(part.rows, ($event.target as HTMLInputElement).checked)">
              {{ part.title }}
            </label></h3>
            <small>{{ part.rows.length.toLocaleString() }} 项 · {{ size(part.bytes) }}</small>
          </div>
          <CleanupTree :key="scope + group + !!search" v-model:selected="selected" :rows="part.rows" :searching="!!search.trim()"/>
        </div>
        <p v-if="!filtered.length && visibleItems.length">没有匹配的文件 <button class="btn-secondary" @click="review()">重置筛选</button></p>
        <small v-if="selected.length" class="risk">{{ selectedRisk }} 所选 Windows 缓存文件会永久删除，不进入回收站。</small>
        <SmartExtras v-model:chosen="pickedFolders" v-model:actions="pickedActions" :folders="smartFolders" :guests="guests"
          :busy="!!busy" @reveal="manualAction('reveal', $event)" />
        <div class="plan-footer" v-if="extraSelected">
          <span>文件 {{ selected.length }} 项 · 回收 {{ selectedFolders.length }} 个目录 · WSL {{ chosenGuests.length }} 个发行版</span>
          <button class="btn-primary" :disabled="!!busy" @click="askCleanup">确认所选任务</button>
        </div>
      </template>
      <TempReview v-if="otherFolders.length" :key="preview?.token" :folders="otherFolders"
        :ignored="ignored" :busy="!!busy" @reveal="manualAction('reveal', $event)" @recycle="prepare($event)" />
    </section>
    <div v-if="!historyOpen && capacity" class="capacity" :class="{ 'is-low': lowSpace }">
        <div class="meter">
          <strong>可用 {{ size(capacity[1]) }}</strong> / {{ size(capacity[0]) }}
          <div class="fill" :class="{ low: lowSpace }"><i :style="{width: (capacity[0] ? 100 - capacity[1] / capacity[0] * 100 : 0) + '%'}"/></div>
        </div>
        <small v-if="diskAlerts.error" class="limit-note error" role="alert" :title="diskAlerts.error">提醒服务异常 · {{ diskAlerts.error }}</small>
        <small v-else-if="lowSpace" class="limit-note low" role="alert">剩余空间低于 {{ limit }} GiB</small>
        <small v-else class="limit-note">{{ capacity[0] ? '已用 '+((1-capacity[1]/capacity[0])*100).toFixed(1)+'%' : '—' }}</small>
        <span class="net">近 {{ period }} 天变化 <strong>{{ first ? delta(used(latest) - used(first)) : '—' }}</strong></span>
        <span v-if="preview?.directoryOnly" class="accent">目录已更新</span>
        <button v-else-if="preview" class="metric-link" @click="review();cleanupPanel?.scrollIntoView()">可检查 <strong class="accent">{{ size(cleanable) }}</strong></button>
        <span v-else class="accent">待扫描</span>
      </div>
    <template v-if="!historyOpen && capacity">
      <section v-if="preview && !preview.directoryOnly && !scope && !group && (finding || !reviewing)" class="guide">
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
          <button class="btn-primary" @click="inspect(largest[0])">定位大文件</button>
        </template>
        <template v-else>
          <div><h3>未发现清理候选或大文件</h3>可以逐级打开目录，勾选普通文件或文件夹进行处理。</div>
        </template>
      </section>
      <div class="extras" v-if="caches.length">
        <button class="disclosure" :aria-expanded="expanded === 'cache'"
          @click="expanded = expanded === 'cache' ? '' : 'cache'">
          开发缓存 <span>{{ caches.length }} 个目录 · {{ size(cacheSize) }}</span>
          <AppIcon name="chevDown" :size="12"/>
        </button>
      </div>
      <section v-if="caches.length && expanded === 'cache'" aria-label="开发缓存详情">
        <div class="heading"><h3>开发缓存与测试报告 · 前 100 项</h3>
          <OptionSelect aria-label="缓存类型" :model-value="category" @update:model-value="category = String($event)"
            :options="['', ...kinds].map(value => ({value,label:value || '全部类型'}))" :menu-width="180"/>
        </div>
        <p>目录占用已计入磁盘统计。检查仅列出符合规则的文件，手动移除会处理整个所选目录。</p>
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
      <button ref="manager" class="manager-toggle" aria-label="空间管理" :aria-expanded="managerOpen"
        :disabled="!!busy" @click="managerOpen ? (managerOpen=false) : inspect()">
        <strong>空间管理</strong>
        <span>{{ preview ? preview.root.count.toLocaleString() + ' 个文件 · ' + preview.large.length.toLocaleString() + ' 个大文件' : '目录浏览与大文件' }}</span>
        <AppIcon name="chevDown" :size="16"/>
      </button>
    </template>
    <template v-if="managerVisible">
      <div class="extras" v-if="hasWsl || bigArchive || queue.length">
        <button class="btn-secondary" v-if="queue.length" @click="queuePanel?.scrollIntoView({block:'start'})">查看回收列表（{{ queue.length }}）</button>
        <button v-if="bigArchive" class="disclosure" @click="inspect(bigArchive[0])" :title="bigArchive[0]">检查压缩包 · {{ bigArchive[0].split('\\').pop() }} <span>{{ size(bigArchive[1]) }} · 可能是备份</span></button>
        <button v-if="hasWsl" class="disclosure" :aria-expanded="expanded === 'wsl'"
          :disabled="!!busy" @click="toggleWsl">
          WSL 虚拟磁盘 <span v-if="Object.keys(distros).length">{{ Object.keys(distros).length }} 个发行版</span>
          <AppIcon name="chevDown" :size="12"/>
        </button>
      </div>
      <p v-if="!preview">扫描后可浏览目录和大文件。</p>
      <DiskWslPanel
        v-if="hasWsl && expanded === 'wsl'"
        :drive="drive"
        :busy="!!busy"
        :has-latest="!!latest"
        :latest-wsl="latest?.wsl"
        :distros="distros"
        v-model:distro="distro"
        :wsl="wsl"
        :linux="linux"
        :linux-count="linuxCount"
        :image-gap="imageGap"
        :offline="offline"
        @query-wsl="queryWsl"
        @query-linux="queryLinux"
        @confirm-clean-linux="linuxConfirm = true"
        @copy-shutdown="copyShutdown"
        @probe-wsl="probeWsl"
        @compact="requestCompact"
      />
    </template>
    <DiskHistoryPanel
      v-if="historyOpen"
      :history="history"
      v-model:period="period"
      v-model:baseline="baseline"
    />
    </template>
    <KeepAlive v-if="preview || cleanupStatus" :key="drive" :max="1">
      <DiskAnalysis v-if="managerVisible && preview && !stage" :key="analysisVisit" @batch="prepare" :initial-file="initialFile"
        :drive="drive" :preview="preview" @rule="openDiskRule" :busy="!!busy" :ignored="ignored" @action="manualAction"/>
    </KeepAlive>
    <Teleport to="body"><ConfirmDialog :dialog="recycleDialog" @cancel="pending=undefined" @confirm="recycle"/></Teleport>
    <Teleport to="body"><ConfirmDialog :dialog="cleanDialog" @cancel="confirming=false" @confirm="clean"/></Teleport>
    <Teleport to="body"><ConfirmDialog :dialog="linuxDialog" @cancel="linuxConfirm=false" @confirm="cleanLinux"/></Teleport>
    <Teleport to="body"><ConfirmDialog :dialog="compactDialog" @cancel="compactName = ''" @confirm="compact"/></Teleport>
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
.guide, .heading { display:flex; align-items:center; gap:10px; flex-wrap:wrap; }
.heading { justify-content:space-between; margin-bottom:12px; }
.heading h3 { margin:0; }
.guide { border:1px solid color-mix(in srgb,var(--accent) 24%,var(--border)); background:linear-gradient(112deg,var(--accent-soft),var(--bg-surface)); padding:10px 14px; border-radius:10px; color:var(--text-secondary); line-height:1.5; }
.guide > div { flex:1 1 250px; overflow-wrap:anywhere; }
.guide h3 { margin:0 0 3px; color:var(--text); }
.rank { text-align:left; cursor:pointer; color:inherit; background:transparent; border:0; font:inherit; }
.cleanup { display:flex; flex-direction:column;  padding-bottom:0; }
.filters,.actions { display:flex; align-items:center; flex-wrap:wrap; gap:10px; }
.filters span { max-width:100%; overflow-wrap:anywhere; color:var(--text-secondary); }
section.cleanup {padding:0;background:none;border:0;max-width:1080px;margin:0 auto 14px}
.cleanup-hero {isolation:isolate;text-align:center;position:relative;padding:24px 16px 20px;margin-bottom:18px;border-radius:14px;border:1px solid var(--border-subtle);color:var(--text-secondary);background:radial-gradient(ellipse at center bottom,color-mix(in srgb,#4985df 13%, transparent),transparent 74%),var(--bg-surface);overflow:hidden}
.cleanup-hero :deep(canvas) {z-index:-1}
.review-links {display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin-bottom:14px;color:var(--text-secondary)}
.review-links button {max-width:100%;white-space:normal;overflow-wrap:anywhere;height:auto;min-height:32px}
.estimate {font-size:clamp(36px,5.2vh,50px);font-weight:650;letter-spacing:-1.2px;color:var(--text);line-height:1.25;margin:4px 0 6px;font-variant-numeric:tabular-nums}
.estimate span {font-size:18px;letter-spacing:0;font-weight:500;color:var(--text-secondary)}
.goal {display:inline-flex;align-items:center;margin-top:8px;padding:2px 10px;border-radius:var(--radius-pill);background:var(--accent-soft);color:var(--text-brand);font-size:var(--text-xs);line-height:1.5}
.forecast {font-size:var(--text-xs);color:var(--text-muted)}
.forecast strong {color:var(--text-brand);font-weight:600}
.clean-action {margin-top:16px}
.clean-action button {border-radius:22px;min-width:168px;padding:0 24px;height:38px;font-size:var(--text-base);box-shadow:0 3px 15px color-mix(in srgb,var(--accent) 18%,transparent)}
.clean-action button:disabled {background:var(--sunken);color:var(--text-secondary);opacity:1;box-shadow:none}
.cleanup-group {margin-bottom:14px}
.cleanup-group .heading {margin:0 1px 8px}
.cleanup .filters {gap:8px 12px}
.filters input[type=search] {width:210px;max-width:100%}
.actions {margin-left:auto}
.actions button {padding:5px 10px}
.disk-page .line.controls {margin:4px 0 12px;gap:10px}
.scan-choice,.additional,.plan-footer {display:flex;align-items:center;gap:8px;flex-wrap:wrap;font-size:var(--text-xs);color:var(--text-secondary)}
.scan-choice {cursor:pointer;margin-left:auto}
.select-part {display:flex;align-items:center;gap:12px;padding-left:14px;cursor:pointer}
.cleanup .risk {margin:0 0 16px}
.additional {margin-top:7px;justify-content:center;gap:6px 16px}
.plan-footer {justify-content:space-between;padding:12px 14px;border:1px solid var(--border);background:var(--bg-surface);border-radius:10px;margin-bottom:14px}
.bar-r [aria-pressed=true]{background:var(--accent-soft);color:var(--text-brand)}
@media(max-height:680px){.cleanup-hero{padding:16px 12px 14px;margin-bottom:14px}}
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
.limit-note { white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.limit-note.low { color:var(--warning); }
.limit-note.error { color:var(--danger); }
.fill { margin-top:8px; height:6px; border-radius:999px; overflow:hidden; background:var(--border); }
.fill i { display:block; height:100%; border-radius:999px; background:var(--accent); transition:width 220ms ease; }
.fill.low i { background:var(--warning); }
.cleanup .hint { font-size:var(--text-xs); margin:8px 0; }
.rank:enabled:hover span { color:var(--text-brand); }
.row strong { font-weight:500; }
code { user-select:text; background:var(--sunken); padding:2px 5px; border-radius:4px; }
.warning { padding: 10px 14px; border-radius: 8px; background: var(--accent-soft); color: var(--text); }
input[type="search"] { padding: 7px 10px; border: 1px solid var(--border); background: var(--input-bg); color: var(--text); border-radius: 6px; }
.disk-page { font-size: var(--text-sm); font-variant-numeric: tabular-nums; color: var(--text); }
.disk-page:has(> .stage) { scrollbar-gutter: stable both-edges; }
.line, .row, .rank { display: flex; align-items: center; gap: 10px; }
.manager-toggle {display:flex;align-items:center;gap:12px;width:100%;border:1px solid var(--border);border-radius:10px;background:var(--bg-surface);color:var(--text);padding:14px 16px;margin:0 0 12px;cursor:pointer;font:inherit;text-align:left;scroll-margin-top:8px}
.manager-toggle:hover {background:var(--hover)}
.manager-toggle strong {font-size:var(--text-base)}
.manager-toggle span {color:var(--text-secondary);flex:1}
.manager-toggle[aria-expanded=true] :deep(svg) {transform:rotate(180deg)}
.line { margin: 16px 0; justify-content: space-between; flex-wrap: wrap; color: var(--text-muted); }
.capacity {display:flex; align-items:center; gap:16px; padding:12px 16px; border-radius:10px; margin-bottom:12px; color:var(--text-secondary); background:var(--bg-surface); border:1px solid var(--border)}
.capacity.is-low {border-color:color-mix(in srgb,var(--warning) 42%,var(--border))}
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
  color:var(--text-secondary); background:var(--bg-surface); border:1px solid var(--border); font:inherit; cursor:pointer; }
.disclosure span { color:var(--text-muted); font-size:var(--text-xs); }
.disclosure:hover { background:var(--hover); }
.disclosure[aria-expanded=true] { background:var(--accent-soft); color:var(--text-brand); border-color:var(--accent); }
.disclosure[aria-expanded=true] :deep(svg) { transform:rotate(180deg); }
section { min-width: 0; padding: 16px; margin-bottom: 14px; border-radius: 10px; border: 1px solid var(--border); background: var(--bg-surface); }
p { color: var(--text-secondary); }
b { display: block; margin-top: 8px; font-size: var(--text-2xl); color: var(--text); }
.accent { color: var(--accent); }
h3 { font-size: var(--text-base); margin: 0 0 12px; }
.row + h3, p + h3 { margin-top: 20px; }
.row, .rank { min-height: 40px; padding: 9px 0; }
.row { border-bottom: 1px solid var(--border-subtle); }
.row span, .rank span { flex: 1; min-width: 0; user-select: text; overflow-wrap: anywhere; }
.rank span { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.rank meter { width: 30%; }
meter::-webkit-meter-optimum-value { background: var(--accent); }
label:hover { background: var(--hover); }
p { line-height: 1.7; margin: 12px 0; overflow-wrap: anywhere; }
@media (max-width: 940px) { .columns { grid-template-columns: 1fr; } }
</style>
