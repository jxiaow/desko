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
export const builtin = (kind: string) => quickKinds.includes(kind) || kind === 'Rust 依赖中间文件' || kind === '应用崩溃转储'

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
  'Rust 依赖中间文件': '只列出至少 24 小时未修改、带构建哈希的 .rlib 和 .rmeta。请停止构建并确认可重新编译，删除后构建会变慢。',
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
  const rust = rows.some(r => r.kind === 'Rust 增量缓存' || r.kind === 'Rust 依赖中间文件')
  const custom = rows.filter(r => !builtin(r.kind)).length
  return (custom ? '含 ' + custom + ' 个自定义规则文件，请确认无需保留。' : '') +
    (rust ? '删除 Rust 缓存后，下次编译可能变慢。' : '') +
    (rows.some(r => r.kind === '应用崩溃转储') ? '删除转储将丢失故障记录。' : '') +
    (rows.some(r => r.kind.endsWith(' 网页缓存')) ? '请先退出浏览器，网页资源可能需要重新下载。' : '')
}
