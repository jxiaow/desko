/**
 * 档位字母：条目身份档（.grid-slot）在 favicon 到货前/抓不到时的兜底字面。
 *
 * 取**分类**首字，不是条目名首字——同一分类的卡片字母一致，这层字母就成了分组的可见线索；
 * 之前按条目名首字母 + 按分类哈希取纯色底，等于让一块读不出信息的颜色占着身份位。
 * 色彩已交还给 favicon / 扩展名，档面本身只吃字色淡染（见 global.css .grid-slot）。
 */
const UNGROUPED = '#'

export const avatarLetter = (category?: string | null): string => {
  const c = (category || '').trim()
  return c ? c[0].toUpperCase() : UNGROUPED
}

export function brandInitials(name: string): string {
  const words = name.trim().replace(/([a-z])([A-Z])/g, '$1 $2').split(/\s+/).filter(Boolean)
  if (words.length > 1) return words.slice(0, 2).map(word => word[0]).join('').toUpperCase()
  return Array.from(words[0] || '#').slice(0, 2).join('').toUpperCase()
}

export function accountInitials(email: string): string {
  const words = email.split('@')[0].split(/[._+-]+/).filter(Boolean)
  return (words.length > 1 ? words.slice(0, 2).map(word => word[0]).join('') : words[0]?.slice(0, 2) || '?').toUpperCase()
}

/** 按身份稳定分配已有分类色，列表排序和筛选不会改变颜色。 */
export function avatarHue(identity?: string | null): string {
  const value = (identity || '').trim()
  if (!value) return 'var(--text-faint)'
  let hash = 0
  for (const char of value) hash = (hash * 31 + char.codePointAt(0)!) >>> 0
  return `var(--cat-${hash % 6 + 1})`
}
