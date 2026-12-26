import { disk, size, type DirectoryIndex, type GuestScan, type Preview, type TempFolder } from '../../services/api/disk'
import { isIgnored, quickKinds } from './advice'
import { isProtected } from './analysis'

export type Step = { title: string; detail: string; state: 'waiting' | 'active' | 'done' | 'warning' }
export type GuestChoice = { guest: GuestScan; scopes: string[]; trim: boolean; bytes: number }
export type FileProgress = { index: number; processed: number; bytes: number }

export function category(kind: string) {
  if (/^(Rust |Cargo |Python |Yarn |npm |Electron |Maven |本地构建|开发工具)/.test(kind)) return '开发环境缓存'
  if (/日志|报告|转储|诊断/.test(kind)) return '日志与诊断'
  if (kind.startsWith('规则 · ')) return '自定义规则'
  if (kind.includes('临时文件') || kind === '临时备份文件') return '系统临时文件'
  return '应用缓存'
}

export function reviewFolders(folders: TempFolder[], ignored: string[]) {
  return folders.filter(row => (row.installer || row.test) && !isProtected(row.path)
    && !isIgnored(row.path, ignored) && !ignored.some(path => isIgnored(path, [row.path])))
}

export function coveredPaths(folders: TempFolder[]) {
  const paths = new Set(folders.map(folder => folder.path.toLowerCase()))
  return (path: string) => {
    if (!paths.size) return false
    const lower = path.toLowerCase()
    for (let i = lower.indexOf('\\'); i >= 0; i = lower.indexOf('\\', i + 1)) {
      if (paths.has(lower.slice(0, i))) return true
    }
    return false
  }
}

export const keyFor = (name: string, action: string) => JSON.stringify([name, action])
export function guestChoices(guests: GuestScan[], keys: string[]): GuestChoice[] {
  return guests.map(guest => {
    const rows = guest.report?.root ? [] : guest.report?.rows.filter(row =>
      row.count && !row.stale && keys.includes(keyFor(guest.name, row.label))) ?? []
    return {
      guest, scopes: rows.map(row => row.label),
      bytes: rows.reduce((n, row) => n + row.bytes, 0),
      trim: guest.canTrim && keys.includes(keyFor(guest.name, 'trim')),
    }
  }).filter(g => g.trim || g.scopes.length)
}

export function guestWarning(choices: GuestChoice[]) {
  const lines = choices.flatMap(({guest, scopes, bytes, trim}) => [
    ...(scopes.length ? [guest.name + ' · 永久删除 ' + scopes.join('、') + ' 内的已识别缓存 ' + size(bytes)] : []),
    ...(trim ? [guest.name + ' · 深度压缩 ' + guest.path] : []),
  ])
  if (choices.some(g => g.trim)) lines.unshift('请先保存工作、备份数据并退出 Docker Desktop。将以 root 执行 sync、fstrim /，强制停止所选发行版后压缩。任务会中断，未保存的数据可能丢失。请勿启动 WSL 或关闭应用。')
  if (choices.some(g => g.scopes.length)) lines.push('检查和清理缓存可能会启动已停止的发行版。')
  return lines.join('\n')
}

export function fileSections<T extends {kind: string; bytes: number}>(rows: T[]) {
  const groups = new Map<string, T[]>()
  for (const row of rows) {
    const title = quickKinds.includes(row.kind) ? '推荐清理' : category(row.kind)
    if (!groups.has(title)) groups.set(title, [])
    groups.get(title)!.push(row)
  }
  return [...groups].map(([title, rows]) => ({ title, rows, bytes: rows.reduce((n, row) => n + row.bytes, 0) }))
    .sort((a,b) => Number(b.title === '推荐清理') - Number(a.title === '推荐清理') || b.bytes - a.bytes)
}

interface RunOptions {
  preview: Preview
  indices: number[]
  ticket?: string
  folders: TempFolder[]
  guests: GuestChoice[]
  update: (steps: Step[], file?: FileProgress & { total: number; kind: string }) => void
}

export async function runCleanup(options: RunOptions) {
  let current = options.preview
  let indices = options.indices
  const steps: Step[] = []
  const failures: {path:string; reason:string}[] = []
  const jobs: (() => Promise<void>)[] = []
  const summary: string[] = []
  let removedBytes = 0
  let skipped = 0
  let retryIndices: number[] = []
  function updateGuest(next: GuestScan) {
    current = { ...current, guests: current.guests?.map(g => g.name === next.name ? next : g) }
  }
  function job(title: string, run: (step: Step) => Promise<void>) {
    const step: Step = { title, detail: '', state: 'waiting' }
    steps.push(step)
    jobs.push(async () => {
      step.state = 'active'
      options.update(steps)
      try {
        await run(step)
        if (!step.detail) step.detail = '已完成'
        if (step.state === 'active') step.state = 'done'
      } catch (error) {
        step.state = 'warning'
        step.detail = String(error)
        failures.push({ path: title, reason: String(error) })
      }
      options.update(steps)
    })
  }
  // A native recycle ticket is valid only before the file cleanup rotates the
  // preview token. Rebind selected files by exact path in the returned index.
  if (options.ticket) job('回收临时目录', async step => {
    const paths = indices.map(i => current.items[i].path)
    const result = await disk<DirectoryIndex & { items: Preview['items']; error?: string }>('recycle',
      { token: current.token, ticket: options.ticket })
    current = { ...current, ...result }
    const ids = new Map(current.items.map((row,i) => [row.path, i]))
    indices = paths.flatMap(path => ids.has(path) ? [ids.get(path)!] : [])
    if (result.error) throw new Error(result.error)
    step.detail = options.folders.length + ' 个目录已移入回收站'
    summary.push(step.detail + '，仍占用磁盘空间。')
  })
  if (indices.length) job('Windows 缓存', async step => {
    if (!indices.length) throw new Error('所选文件已不在当前索引中')
    const token = current.token
    const total = indices.length
    let polling = false
    let active = true
    const timer = setInterval(async () => {
      if (polling) return
      polling = true
      try {
        const info = await disk<FileProgress | null>('cleanupProgress', {token})
        if (active && info) {
          const kind = current.items[info.index]?.kind ?? ''
          step.detail = kind + ' · ' + info.processed + ' / ' + total
          options.update(steps, {...info, total, kind})
        }
      } catch { /* Progress is optional. */ }
      finally { polling = false }
    }, 150)
    try {
      const { removed, skipped: missed, bytes, failures: errors, retryIndices: retry, ...pending } =
        await disk<DirectoryIndex & { items:Preview['items']; removed:number; skipped:number; bytes:number; failures:typeof failures; retryIndices:number[] }>('clean',{token, indices})
      current = { ...current, ...pending }
      retryIndices = retry
      for (const failure of errors) failures.push(failure)
      removedBytes = bytes
      skipped += missed
      if (missed) step.state = 'warning'
      step.detail = '已删除 ' + removed + ' 个文件（' + size(bytes) + '），跳过 ' + missed + ' 个。'
      summary.push(step.detail)
    } finally { active = false; clearInterval(timer) }
  })
  for (const {guest,scopes} of options.guests) {
    if (!scopes.length) continue
    job(guest.name + ' · Linux 缓存', async step => {
      const r = await disk<{removed:number; skipped:number; stale:number; guest:GuestScan}>('cleanGuest',{token:current.token,distro:guest.name,scopes})
      updateGuest(r.guest)
      skipped += r.skipped
      if (r.skipped || r.stale) step.state = 'warning'
      step.detail = '删除 ' + r.removed + ' 项，跳过 ' + r.skipped + ' 项'
      if (r.stale) step.detail += '，另有 ' + r.stale + ' 个范围已变化，请刷新结果'
    })
  }
  for (const {guest,trim} of options.guests) {
    if (!trim) continue
    job(guest.name + ' · 深度压缩', async step => {
      let active = true
      const timer = setInterval(async () => {
        try {
          const status = await disk<{step?:string}>('progress')
          if (active && status?.step) { step.detail = status.step; options.update(steps) }
        } catch { /* The command response is authoritative. */ }
      }, 500)
      try {
        const r = await disk<{before:number; after:number; guest:GuestScan}>('compactGuest',{token:current.token,distro:guest.name})
        updateGuest(r.guest)
        step.detail = size(r.before) + ' → ' + size(r.after) + (r.before > r.after ? ' · 回收 ' + size(r.before-r.after) : ' · 未释放额外空间')
      } catch (error) {
        const latest = current.guests?.find(g => g.name === guest.name)
        if (latest) updateGuest({...latest,canTrim:false,note:'压缩未完成，请刷新结果后再试。'})
        throw error
      } finally { active = false; clearInterval(timer) }
    })
  }
  for (const run of jobs) await run()
  return { preview: {...current,directoryOnly: !current.items.length && !current.guests?.length}, failures, steps, skipped,
    removedBytes, summary:summary.join(''), retryIndices }
}
