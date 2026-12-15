import { expect, it } from 'vitest'
import { selectionImpact, cacheFolder, groupsFor, priorityDrive, suggestedIndices } from './advice'

it('prioritizes actual alert deficits then free fraction', () => {
  const drives: Record<string,[number,number]> = { C:[100e9,30e9], D:[500e9,40e9] }
  expect(priorityDrive(drives, {})).toBe('D')
  expect(priorityDrive(drives, { C:50 })).toBe('C')
  expect(priorityDrive({}, {})).toBe('')
})

it('preserves full cache paths and directory boundaries', () => {
  const prefix = cacheFolder('Rust · C:\\Dev · project\\target')
  expect('C:\\Dev · project\\target\\index'.startsWith(prefix)).toBe(true)
  expect('C:\\Dev · project\\target2\\index'.startsWith(prefix)).toBe(false)
})

it('stops at the remaining deficit, excludes custom rules and keeps original indices', () => {
  const rows = ['规则 · 临时文件','临时文件','Rust 增量缓存','临时文件'].map((kind,i) =>
    ({kind, path:String(i), index:9-i, bytes:10-i}))
  expect(groupsFor(rows)[0]).toEqual({kind:'临时文件', count:2, bytes:16})
  expect(suggestedIndices(rows,[8],8)).toEqual([7])
  expect(suggestedIndices(rows,[],0)).toEqual([8,7,6])
})

it('only explains the risks of the actual selection, including files outside the active filter', () => {
  const item = { path:'x', bytes:1, kind:'临时文件' }
  expect(selectionImpact([item])).toBe('')
  expect(selectionImpact([item,{ ...item, kind:'规则 · 旧日志' }])).toContain('1 个自定义')
  expect(selectionImpact([{ ...item, kind:'Rust 增量缓存' }])).toContain('编译')
})

it('does not include dependencies, dumps or custom rules in quick selections', () => {
  const rows = ['Rust 依赖中间文件','应用崩溃转储','Edge 网页缓存','Chrome 网页缓存','规则 · 旧日志'].map((kind,index) =>
    ({kind, path:String(index), index, bytes:10}))
  expect(suggestedIndices(rows,[],0)).toEqual([2,3])
  expect(selectionImpact(rows)).toContain('1 个自定义')
  expect(selectionImpact(rows)).toContain('故障记录')
})
