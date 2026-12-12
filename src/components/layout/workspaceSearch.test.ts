import { describe, expect, it } from 'vitest'
import { indexWorkspace, searchWorkspace } from './workspaceSearch'
import type { Entry, FileShortcut, Note } from '../../types'
import { searchTerms } from '../../utils/search'

const note: Note = { id: 'n1', title: '回顾', content_html: '<p>发布第２版</p>',
  encrypted: false, archived: false, pinned: false, starred: false,
  created_at: 1, updated_at: 1, archived_at: null, category: null }
const entry: Entry = { id: 'e1', name: '发布平台', category: '管理',
  url: 'https://private:private@example.org/private?private=private#private',
  username: 'private', notes: 'private', created_at: 1, updated_at: 1,
  paths: [{ id: 'p1', entry_id: 'e1', path: '/private', label: '审核', notes: 'private', created_at: 1 }] }
const file: FileShortcut = { id: 'f1', name: '发布', path: 'D:/private/1', shortcut_type: 'folder', created_at: 1 }
const all = { notes: [note], entries: [entry], files: [file], web: false }

describe('快速前往的内容搜索', () => {
  it('空查询不展示记录，按完整名称、前缀和正文命中排序', () => {
    expect(searchWorkspace([], indexWorkspace(all))).toEqual([])
    expect(searchWorkspace(['发布'], indexWorkspace(all)).map(hit => hit.id)).toEqual(['f1', 'e1', 'n1'])
    expect(searchWorkspace(searchTerms('回顾 第2'), indexWorkspace(all))[0].caption).toContain('第２版')
  })

  it('不读已解锁的加密正文或归档内容，编辑后能命中新摘要', () => {
    const edited = { ...note }
    const data = { web: false, notes: [edited, { ...note, encrypted: true }, { ...note, archived: true }] }
    expect(searchWorkspace(['发布'], indexWorkspace(data))).toHaveLength(1)
    edited.content_html = '<h1>回顾</h1><p>新摘要</p>'
    expect(searchWorkspace(['回顾'], indexWorkspace(data))[0].caption).toBe('新摘要')
    edited.content_html = '<p>' + '旧内容'.repeat(100) + '新进展 &amp; 计划</p>'
    expect(searchWorkspace(['发布'], indexWorkspace(data))).toHaveLength(0)
    const preview = searchWorkspace(['新进展'], indexWorkspace(data))[0].caption
    expect(preview).toContain('新进展 & 计划')
    expect(preview.length).toBeLessThan(100)
  })

  it('收藏跨字段搜索只使用名称、主机名、分类和路径标签，Web 文件只用名称', () => {
    const webData = { ...all, web: true }
    expect(searchWorkspace(['private'], indexWorkspace(webData))).toEqual([])
    const results = searchWorkspace(searchTerms('EXAMPLE.org 管理 审核'), indexWorkspace(webData))
    expect(results.map(hit => hit.id)).toEqual(['e1'])
    expect(JSON.stringify(results)).not.toContain('private')
    expect(searchWorkspace(['private'], indexWorkspace(all)).map(hit => hit.id)).toEqual(['f1'])
    expect(searchWorkspace(['发布'], indexWorkspace(webData)).find(hit => hit.module === 'files')?.caption).toBe('')
  })
})
