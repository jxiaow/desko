import { matchesFields, searchTerms } from '../../utils/search'
import type { WebFileEntry } from './webFiles'

export type SortOrder = 'name' | 'name-desc' | 'size-desc' | 'size'
const byName = new Intl.Collator('zh-CN', { numeric: true, sensitivity: 'base' })

export function sortedEntries(entries: WebFileEntry[], order: SortOrder) {
  return [...entries].sort((a, b) => {
    if (a.directory !== b.directory) return a.directory ? -1 : 1
    if (!a.directory && a.size !== b.size) {
      if (order === 'size-desc') return b.size - a.size
      if (order === 'size') return a.size - b.size
    }
    return byName.compare(a.name, b.name) * (order === 'name-desc' ? -1 : 1)
  })
}

export function filterEntries(entries: WebFileEntry[], query: string) {
  const terms = searchTerms(query)
  return terms.length ? entries.filter(entry => matchesFields(terms, entry.name)) : entries
}

export function sizeText(bytes: number) {
  if (!Number.isFinite(bytes) || bytes < 0) return ''
  if (bytes < 1024) return `${bytes} B`
  const units = ['KB', 'MB', 'GB', 'TB', 'PB']
  let value = bytes / 1024
  let i = 0
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024
    i++
  }
  return `${value.toFixed(1)} ${units[i]}`
}
