import type { Candidate } from '../../services/api/disk'

export function priorityDrive(drives: Record<string, [number, number]>, limits: Record<string, number>) {
  const score = (root: string) => {
    const [total, free] = drives[root]
    const gap = free - (limits[root] ?? 0) * 1024 ** 3
    return gap < 0 ? gap : total ? free / total : Infinity
  }
  return Object.keys(drives).sort((a,b) => score(a) - score(b))[0] ?? ''
}

export function groupsFor(items: Candidate[]) {
  const groups = new Map<string, { kind: string; count: number; bytes: number }>()
  for (const {kind, bytes} of items) {
    const group = groups.get(kind) ?? { kind, count: 0, bytes: 0 }
    group.bytes += bytes
    group.count++
    groups.set(kind, group)
  }
  return [...groups.values()].sort((a,b) => b.bytes - a.bytes)
}

export const quickKinds = ['Rust 增量缓存','临时文件','Chrome 网页缓存','Edge 网页缓存']
export const builtin = (kind: string) => quickKinds.includes(kind) || ['Rust 依赖中间文件','Rust 近期构建文件','应用崩溃转储','npm 下载缓存','npm 运行日志','DirectX 着色器缓存'].includes(kind)

// Only include files below this exact directory, even when paths contain the label delimiter.
export function cacheFolder(label: string) {
  const i = label.indexOf(' · ')
  return i < 0 ? '' : label.slice(i + 3) + '\\'
}

export function suggestedIndices(visible: (Candidate & {index:number})[], selected: number[], gap: number) {
  const checked = new Set(selected)
  const result: number[] = []
  for (const item of visible) {
    if (checked.has(item.index) || !quickKinds.includes(item.kind)) continue
    result.push(item.index)
    if (gap > 0 && (gap -= item.bytes) <= 0) break
  }
  return result
}

const impact: Record<string, string> = {
  '临时文件': '用户临时目录中至少 7 天未修改的 .tmp 文件。请先保存工作并关闭相关软件。',
  'Rust 增量缓存': '用于加快编译。删除旧索引后，下次构建可能更慢，编译器会重新生成索引。',
  'Rust 依赖中间文件': '只列出至少 24 小时未修改、带构建哈希的 .rlib 、.rmeta、.d 和 .pdb。请停止构建并确认可重新编译，删除后构建会变慢。',
  'Rust 近期构建文件': '24 小时内生成的依赖中间文件。请先停止构建，确认不再需要调试符号且可以重新编译。',
  'npm 运行日志': '至少 30 天未修改的 npm 调试日志。排查安装问题时请保留。',
  'npm 下载缓存': '至少 30 天未修改的下载内容。下次安装可能需要联网，离线构建请保留。',
  'DirectX 着色器缓存': '至少 7 天未修改。再次运行游戏时可能需要重新编译着色器，短暂出现卡顿。',
  '应用崩溃转储': '至少 30 天未修改的本地崩溃记录。排查故障可能需要，请逐项确认。',
  'Chrome 网页缓存': '至少 7 天未修改的网页与脚本缓存。请先退出 Chrome，下次访问可能需要重新下载。',
  'Edge 网页缓存': '至少 7 天未修改的网页与脚本缓存。请先退出 Edge，下次访问可能需要重新下载。',
  'Rust 构建产物': '包含依赖库和构建输出。删除后可能需要重新编译。',
  'Node.js': '项目使用的依赖包。删除后项目可能无法运行，需要重新安装依赖。',
  'Gradle': '可能包含依赖、构建缓存和本地配置。请保留配置，避免影响构建。',
  'HarmonyOS': '可能包含项目依赖和构建配置。删除后可能需要重新下载依赖。',
  '测试报告': '保存测试结果和排错记录。删除后可能无法还原当时的运行情况。',
}

export function explain(kind: string) {
  return impact[kind] ?? '自定义规则仅按路径和文件属性匹配。请逐项核对，删除后可能无法恢复。'
}

export function selectionImpact(rows: Candidate[]) {
  const rust = rows.some(r => r.kind === 'Rust 增量缓存' || r.kind === 'Rust 依赖中间文件' || r.kind === 'Rust 近期构建文件')
  const custom = rows.filter(r => !builtin(r.kind)).length
  return (custom ? '含 ' + custom + ' 个自定义规则文件，请确认无需保留。' : '') +
    (rows.some(r => r.path.toLowerCase().endsWith('.pdb')) ? '将丢失所选调试符号。' : '') +
    (rows.some(r => r.kind === 'npm 下载缓存') ? '再次安装可能需要联网。' : '') +
    (rust ? '删除 Rust 缓存后，下次编译可能变慢。' : '') +
    (rows.some(r => r.kind === '应用崩溃转储') ? '删除转储将丢失故障记录。' : '') +
    (rows.some(r => r.kind.endsWith(' 网页缓存')) ? '请先退出浏览器，网页资源可能需要重新下载。' : '')
}

export function cacheProjects(entries: [string, number][], totals: Map<string, number>) {
  type Row = { label:string; path:string; name:string; bytes:number; available:number }
  const projects = new Map<string,{root:string; kind:string; bytes:number; available:number; rows:Row[]}>()
  for (const [label,bytes] of entries) {
    const path = cacheFolder(label).slice(0,-1)
    const kind = label.split(' · ')[0]
    const match = path.match(/^(.*\\target\\)(debug|release)\\(deps|build|incremental)$/i)
    const root = match?.[1] ?? path + '\\'
    const project = projects.get(root) ?? {root,kind,bytes:0,available:0,rows:[] as Row[]}
    const available = totals.get(label) ?? 0
    project.bytes += bytes
    project.available += available
    project.rows.push({label,path,name:match ? match[2]+' · '+match[3] : kind,bytes,available})
    projects.set(root,project)
  }
  return [...projects.values()].sort((a,b) => b.bytes-a.bytes)
}

export function isIgnored(path:string, ignored:string[]) {
  return ignored.some(root => path === root || path.startsWith(root+'\\'))
}
