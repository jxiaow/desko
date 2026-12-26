/** 从 Windows/POSIX 路径中提取末级目录名。 */
export function directoryBaseName(path: string): string {
  const parts = path.trim().split(/[\\/]+/).filter(Boolean)
  return parts[parts.length - 1] || path.trim() || '未知目录'
}

/** 提取「上级目录/末级目录」，用于同名目录消歧。 */
export function directoryParentAndBase(path: string): string {
  const parts = path.trim().split(/[\\/]+/).filter(Boolean)
  if (parts.length >= 2) return `${parts[parts.length - 2]}/${parts[parts.length - 1]}`
  return parts[0] || path.trim() || '未知目录'
}

/** 为一组目录路径生成紧凑显示名；末级重名时自动补一级父目录。 */
export function buildDirectoryShortNames(paths: Iterable<string>): Map<string, string> {
  const unique = [...new Set([...paths].filter(Boolean))]
  const counts = new Map<string, number>()
  for (const path of unique) {
    const base = directoryBaseName(path).toLowerCase()
    counts.set(base, (counts.get(base) ?? 0) + 1)
  }
  const result = new Map<string, string>()
  for (const path of unique) {
    const base = directoryBaseName(path)
    result.set(path, (counts.get(base.toLowerCase()) ?? 0) > 1 ? directoryParentAndBase(path) : base)
  }
  return result
}

/** 环境名称的紧凑读法（用于分段与面包屑）。 */
export function shortEnvironmentLabel(label: string): string {
  if (label === 'Windows 原生') return 'Windows'
  if (label.startsWith('WSL · ')) return label.slice(6)
  return label
}
