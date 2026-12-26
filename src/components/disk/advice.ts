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

export const quickKinds = [
  '临时文件',
  '临时诊断文件',
  'Chrome 网页缓存',
  'Edge 网页缓存',
  '编辑器缓存',
  'GPU 着色器缓存',
]
export const builtin = (kind: string) => Object.prototype.hasOwnProperty.call(impact,kind)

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

const extra:Record<string,string> = {
  'Rust 增量构建产物':'经构建目录和编译会话标识核对的对象文件、元数据或独立目录中的增量数据。请停止编译，确认可重建。',
  '近期临时文件':'临时目录顶层 2 至 7 天未修改的 .tmp 文件，请关闭相关程序后核对。',
  '桌面应用网页缓存':'至少 2 天未修改的 WebView2、Electron 网页及脚本缓存。建议退出相关应用，正在使用的文件会跳过。',
  'Rust 近期增量缓存':'最近 7 天的增量编译数据。先停止构建，确认可重新编译。下次构建会变慢。',
  'Rust 独立构建产物':'本地独立构建目录 deps 中带哈希的可执行文件、动态库和链接产物。请确认可重建，且无需保留测试程序。',
  'Rust 共享增量缓存':'独立构建目录内多个编译会话共享的对象文件，大小按硬链接数分摊。请停止构建并选中整组，缺少任一链接会跳过。',
  '设备日志':'至少 7 天前的设备运行记录。需要复现故障时请保留。',
  '历史测试报告':'至少 7 天前的自动化报告和截图。请确认无需归档，避免丢失测试证据。',
  '本地构建记录':'至少 7 天前的对象、构建日志与缓存。请先结束构建并确认可以重建。',
  '临时诊断文件':'临时目录中至少 7 天前的日志、转储和跟踪文件。排障时请保留。',
  '编辑器日志':'至少 7 天前的编辑器日志。排查扩展问题时请保留。',
  '编辑器缓存':'超过 1 天的编辑器网页、GPU 及 V8 字节码缓存。请先退出编辑器。',
  '开发工具日志':'至少 7 天前的 JetBrains 或 Gradle 日志。排查构建问题时请保留。',
  'Python 下载缓存':'至少 7 天前的 pip / uv 下载和 wheel 缓存。下次安装可能需要联网。',
  'Maven 下载记录':'至少 7 天前的依赖下载检查记录。下次构建可能重新检查仓库。',
  'GPU 着色器缓存':'超过 1 天的 NVIDIA / AMD 着色器缓存。再次运行图形应用或游戏时会重新编译。',
  'Cargo 包缓存':'至少 7 天前的 Cargo .crate 压缩包缓存。下次构建新依赖时可重新下载。',
  'Yarn 下载缓存':'至少 7 天前的 Yarn 离线包缓存。下次安装可能需要联网。',
  'Electron 下载缓存':'至少 7 天前的 Electron 二进制下载缓存。下次构建时可重新下载。',
}
const impact: Record<string, string> = {
  ...extra,
  '临时文件': '至少 7 天未修改的临时文件（.tmp/.chk/.cab/.msp），请先保存工作并关闭相关软件。',
  '临时备份文件': '临时目录中的 .bak 和 .old 可能是唯一备份。请确认不再需要后手动选择。',
  'Rust 增量缓存': '旧索引可重新生成，下次编译会变慢。',
  'Rust 依赖中间文件': '只列出至少 24 小时未修改、带构建哈希的 .rlib、.rmeta、.d 和 .pdb。请停止构建并确认可重新编译，删除后构建会变慢。',
  'Rust 近期构建文件': '24 小时内生成的依赖中间文件。请先停止构建，确认不再需要调试符号且可以重新编译。',
  'npm 运行日志': '至少 30 天未修改的 npm 调试日志。排查安装问题时请保留。',
  'npm 下载缓存': '至少 30 天未修改的下载内容。下次安装可能需要联网，离线构建请保留。',
  'DirectX 着色器缓存': '至少 7 天未修改。再次运行游戏时可能需要重新编译着色器，短暂出现卡顿。',
  '应用崩溃转储': '至少 30 天未修改的本地崩溃记录。排查故障可能需要，请逐项确认。',
  'Chrome 网页缓存': '超过 1 天未修改的网页、脚本与着色器缓存。请先退出 Chrome，下次访问可能需要重新下载。',
  'Edge 网页缓存': '超过 1 天未修改的网页、脚本与着色器缓存。请先退出 Edge，下次访问可能需要重新下载。',
  'Rust 构建产物': '包含依赖库和构建输出。删除后可能需要重新编译。',
  'Codex 工作树':'可能含未提交的修改，请从 Codex 核对任务并归档。已排除自动清理和手动回收。',
  'pnpm 存储':'多个项目可能共用这些依赖。请通过 pnpm 管理，避免直接删除。',
  'Node.js': '项目使用的依赖包。删除后项目可能无法运行，需要重新安装依赖。',
  'Gradle': '可能包含依赖、构建缓存和本地配置。请保留配置，避免影响构建。',
  'HarmonyOS': '可能包含项目依赖和构建配置。删除后可能需要重新下载依赖。',
  '测试报告': '保存测试结果和排错记录。预览仅包含至少 7 天前的报告、截图或日志，请确认已归档。',
}

export function explain(kind: string) {
  return impact[kind] ?? '自定义规则仅按路径和文件属性匹配。请逐项核对，删除后可能无法恢复。'
}

export function selectionImpact(rows: Candidate[]) {
  const rust = rows.some(r => r.kind.startsWith('Rust '))
  const custom = rows.filter(r => !builtin(r.kind)).length
  return (custom ? '含 ' + custom + ' 个自定义规则文件，请确认无需保留。' : '') +
    (rows.some(r => r.kind === '临时备份文件') ? '将永久删除所选备份，请确认无需恢复。' : '') +
    (rows.some(r => r.path.toLowerCase().endsWith('.pdb')) ? '将丢失所选调试符号。' : '') +
    (rows.some(r => r.kind === 'npm 下载缓存') ? '再次安装可能需要联网。' : '') +
    (rows.some(r => /日志|报告|诊断|构建记录/.test(r.kind)) ? '请确认无需保留排错记录和测试证据。' : '') +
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
    const match = kind.startsWith('Rust ') ? path.match(/^(.*\\)(debug|release)\\(deps|build|incremental)$/i) : null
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

// Compare only paths present in both top-100 lists. Missing rows have unknown size.
export function diagnosis(now:Record<string,number>,before:Record<string,number>,items:Candidate[]) {
  const projects=cacheProjects(Object.entries(now),new Map())
  return projects.map(project=>{
    const rows=project.rows.filter(r=>Object.prototype.hasOwnProperty.call(before,r.label))
    const growth=rows.reduce((n,r)=>n+r.bytes-before[r.label],0)
    const paths=project.rows.map(r=>r.path+'\\')
    const names=new Map<string,Set<string>>()
    let available=0
    let buildBytes=0
    for(const item of items){
      if(!item.path.startsWith(project.root) || !paths.some(path=>item.path.startsWith(path))) continue
      available+=item.bytes
      if(item.kind.startsWith("Rust ")) buildBytes+=item.bytes
      const match=item.path.match(/\\deps\\lib([^\\]+)-([0-9a-f]{16})\.rlib$/i)
      if(!match) continue
      const hashes=names.get(match[1]) ?? new Set<string>()
      hashes.add(match[2])
      names.set(match[1],hashes)
    }
    const repeat=[...names].filter(([,set])=>set.size>=3).sort((a,b)=>b[1].size-a[1].size)[0]
    const title=project.root.replace(/\\target\\$/i,'\\').split('\\').filter(Boolean).pop()
    return {...project,title,growth,available,buildBytes,repeat:repeat && {name:repeat[0],count:repeat[1].size}}
  }).filter(p=>p.available>0 && (p.growth>=1024**3 || p.repeat || p.buildBytes>=1024**3)).sort((a,b)=>b.growth-a.growth || b.available-a.available)[0]
}
