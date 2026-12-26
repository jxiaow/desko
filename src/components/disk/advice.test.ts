import { expect, it } from 'vitest'
import { diagnosis, isIgnored, cacheProjects, selectionImpact, cacheFolder, groupsFor, priorityDrive, suggestedIndices } from './advice'

it('keeps temporary backups manual even when the space deficit is large', () => {
  const rows = [{kind:'临时备份文件', path:'important.bak', index:0, bytes:512}]
  expect(suggestedIndices(rows,[],1024)).toEqual([])
  expect(selectionImpact(rows)).toContain('永久删除所选备份')
})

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
  expect(suggestedIndices(rows,[8],8)).toEqual([6])
  expect(suggestedIndices(rows,[],0)).toEqual([8,6])
})

it('only explains the risks of the actual selection, including files outside the active filter', () => {
  const item = { path:'x', bytes:1, kind:'临时文件' }
  expect(selectionImpact([item])).toBe('')
  expect(selectionImpact([item,{ ...item, kind:'规则 · 旧日志' }])).toContain('1 个自定义')
  expect(selectionImpact([{ ...item, kind:'Rust 增量缓存' }])).toContain('编译')
})

it('does not include dependencies, dumps or custom rules in quick selections', () => {
  const rows = ['Rust 依赖中间文件','应用崩溃转储','Edge 网页缓存','Chrome 网页缓存','规则 · 旧日志','Rust 近期构建文件','npm 下载缓存','DirectX 着色器缓存','npm 运行日志'].map((kind,index) =>
    ({kind, path:String(index), index, bytes:10}))
  expect(suggestedIndices(rows,[],0)).toEqual([2,3])
  expect(selectionImpact(rows)).toContain('1 个自定义')
  expect(selectionImpact(rows)).toContain('故障记录')
})

it('groups profiles by absolute target and separates occupied and reviewable bytes', () => {
  const a = 'Rust 构建产物 · C:\\Dev\\MoxuBuild\\target\\debug\\deps'
  const b = a.replace('debug','release')
  const c = a.replace('Dev','Test')
  const projects = cacheProjects([[a,40],[b,4],[c,7]],new Map([[a,20],[b,1]]))
  expect(projects.map(p => [p.bytes,p.available])).toEqual([[44,21],[7,0]])
})

it('excludes ignored paths and descendants but keeps similarly named siblings', () => {
  const ignored = ['C:\\Dev\\target']
  expect(isIgnored('C:\\Dev\\target',ignored)).toBe(true)
  expect(isIgnored('C:\\Dev\\target\\release\\deps',ignored)).toBe(true)
  expect(isIgnored('C:\\Dev\\target2',ignored)).toBe(false)
})

it('attributes growth to shared project paths and reports distinct library hashes',()=>{
  const root='C:\\Build\\MoxuBuild\\target\\'
  const deps='Rust 构建产物 · '+root+'debug\\deps'
  const inc='Rust 增量缓存 · '+root+'debug\\incremental'
  const other='Rust 构建产物 · '+root+'release\\deps'
  const files=['1','2','3','3'].map(hash=>({
    path:root+'debug\\deps\\libmoxu-'+hash.repeat(16)+'.rlib',kind:'Rust 近期构建文件',bytes:512,
  }))
  const result=diagnosis({[deps]:3e9,[inc]:2e9,[other]:15e9},{[deps]:2e9,[inc]:1e9},files)
  expect(result).toMatchObject({growth:2e9,title:'MoxuBuild',bytes:20e9,available:2048,repeat:{count:3,name:'moxu'}})
  expect(diagnosis({[other]:15e9},{[other]:1e9},[])).toBeUndefined()
})
it('never preselects recent outputs, logs or reports',()=>{
  const rows=['Rust 近期增量缓存','设备日志','本地构建记录','历史测试报告','测试报告'].map((kind,index)=>({kind,index,path:'x',bytes:1}))
  expect(suggestedIndices(rows,[],0)).toEqual([])
  expect(selectionImpact(rows)).toContain('编译')
  expect(selectionImpact(rows)).not.toContain('自定义')
})

it('offers sizeable Rust build selections on a first scan without claiming growth',()=>{
  const root='C:\\Dev\\MoxuBuild\\target\\debug\\deps'
  const item={kind:'Rust 近期构建文件',path:root+'\\libdemo-0123456789abcdef.rlib',bytes:2**30}
  expect(diagnosis({['Rust 构建产物 · '+root]:2**31},{},[item])).toMatchObject({title:'MoxuBuild',growth:0,buildBytes:2**30})
})

it('groups custom Cargo roots without preselecting extra findings',()=>{
  const root='C:\\Dev\\target\\core-service\\'
  const deps='Rust 构建产物 · '+root+'release\\deps'
  const inc='Rust 增量缓存 · '+root+'debug\\incremental'
  const rows=['Rust 增量构建产物','近期临时文件','桌面应用网页缓存','Rust 独立构建产物','Rust 共享增量缓存'].map((kind,index)=>({
    kind,index,bytes:2**30,path:index?'C:\\Temp\\other':root+'debug\\incremental\\unit\\s-id\\metadata.rmeta',
  }))
  expect(suggestedIndices(rows,[],0)).toEqual([])
  expect(selectionImpact(rows)).not.toContain('自定义')
  expect(diagnosis({[deps]:2**31,[inc]:2**30},{},rows)).toMatchObject({
    title:'core-service',root,available:2**30,bytes:3*2**30,
  })
})
