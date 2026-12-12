import { noteMeta } from '../../stores/notes'
import type { Entry, FileShortcut, Note } from '../../types'
import type { IconName } from '../../utils/icons'
import { normalizeSearch } from '../../utils/search'

export type RecordModule = 'notes' | 'entries' | 'files' | 'mfa' | 'fileshare' | 'codex' | 'antigravity'
export interface WorkspaceHit {
  module: RecordModule
  kind: '笔记' | '收藏' | '文件' | '目录' | '归档' | '已加密' | '验证码' | '传输' | 'Codex 账号' | 'Codex 会话' | 'AGY 账号' | 'AGY 会话'
  session?: boolean
  id: string
  title: string
  caption: string
  icon: IconName
}

interface Sources {
  notes?: Note[]
  entries?: Entry[]
  files?: FileShortcut[]
  scoped?: boolean
  web: boolean
}

function hostname(url: string | null) {
  if (!url) return ''
  try {
    const parsed = new URL(url.includes('://') ? url : 'https://' + url)
    return /^https?:$/.test(parsed.protocol) ? parsed.hostname : ''
  } catch { return '' }
}

// 保留原文，只截取命中处附近的短片段。归一化改变长度时也不解析或拼接 HTML。
function excerpt(text: string, normalized: string, terms: string[]) {
  const term = terms.find(word => normalized.includes(word))
  const index = term ? normalized.indexOf(term) : 0
  const start = Math.max(0, Math.min(index, text.length - 24) - 12)
  return (start ? '…' : '') + text.slice(start, start + 92).replace(/\s+/g, ' ').trim()
}

interface SearchRow extends Omit<WorkspaceHit, 'caption'> {
  name: string
  text: string
  searchable: string
}

/** 一次打开期间复用这些字段，避免每次按键都解析网址、归一化名称。 */
export function indexWorkspace(sources: Sources) {
  const rows: SearchRow[] = []
  for (const note of sources.notes ?? []) {
    if (!sources.scoped && (note.encrypted || note.archived)) continue
    const meta = note.encrypted ? undefined : noteMeta(note)
    rows.push({ module: 'notes', kind: note.encrypted ? '已加密' : note.archived ? '归档' : '笔记',
      icon: note.encrypted ? 'lock' : 'navNotes', id: note.id, title: note.title,
      name: normalizeSearch(note.title), text: meta?.text ?? '', searchable: meta?.searchable ?? '' })
  }
  for (const entry of sources.entries ?? []) {
    // 指定收藏范围后可按更多字段查找，摘要仍只显示公开字段。
    const fields = [hostname(entry.url), entry.category || '未分类', ...(entry.paths ?? []).map(p => p.label)].filter(Boolean)
    const text = fields.join(' · ')
    const searchable = sources.scoped ? [text, entry.username, entry.notes, entry.url,
      ...(entry.paths ?? []).flatMap(p => [p.path, p.notes])].join(' ') : text
    rows.push({ module: 'entries', kind: '收藏', icon: 'globe', id: entry.id,
      title: entry.name, name: normalizeSearch(entry.name), text, searchable: normalizeSearch(searchable) })
  }
  for (const file of sources.files ?? []) {
    const text = sources.web ? '' : file.path
    const folder = file.shortcut_type === 'folder'
    rows.push({ module: 'files', kind: folder ? '目录' : '文件', icon: folder ? 'folder' : 'file',
      id: file.id, title: file.name, name: normalizeSearch(file.name), text,
      searchable: normalizeSearch(sources.scoped && !sources.web ? text + ' ' + (file.notes || '') : text) })
  }
  return rows
}

/** 按名称完整、前缀、包含、其他字段命中分组，组内保持原顺序。 */
export function searchWorkspace(terms: string[], rows: SearchRow[]): WorkspaceHit[] {
  if (!terms.length) return []
  const groups: WorkspaceHit[][] = [[], [], [], []]
  const phrase = terms.join(' ')
  for (const row of rows) {
    const { id, icon, module, kind, title, name, text, searchable } = row
    const rest = terms.filter(term => !name.includes(term))
    if (!rest.every(term => searchable.includes(term))) continue
    const rank = rest.length ? 3 : name === phrase ? 0 : name.startsWith(phrase) ? 1 : 2
    let caption = excerpt(text, searchable, rest)
    if (module === 'notes' && (caption === title || caption.startsWith(title + ' '))) {
      caption = caption.slice(title.length).trimStart()
    }
    groups[rank].push({ id, icon, module, kind, title: title || caption || '未命名笔记', caption: title ? caption : '' })
  }
  return groups.flat()
}
