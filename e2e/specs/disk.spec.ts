import { expect, test, type Page } from '@playwright/test'
import { bootUnlocked } from '../helpers'

test.use({ userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/132.0.0.0' })

async function expectCenteredStage(page: Page) {
  const stage = page.locator('.disk-page .stage')
  await expect(stage.locator('canvas')).toBeInViewport({ratio: 1})
  const layout = await stage.evaluate(el => {
    const page = el.parentElement!.getBoundingClientRect()
    const center = page.x + page.width / 2
    const canvas = el.querySelector('canvas')!.getBoundingClientRect()
    const tasks = el.querySelector('.steps')?.getBoundingClientRect()
    const offsets = Array.from(el.querySelectorAll('canvas,.readout,h2,.buttons,.steps')).map(node => {
      const rect = node.getBoundingClientRect()
      return Math.abs(rect.x + rect.width / 2 - center)
    })
    return { offset: Math.max(...offsets), below: !tasks || tasks.top >= canvas.bottom }
  })
  expect(layout.offset).toBeLessThan(1)
  expect(layout.below).toBe(true)
}

test('disk preview needs a fresh scan and explicit confirmation', async ({ page }) => {
  await bootUnlocked(page, { settings: { disk_enabled: 'true' } }, '/notes')
  await page.evaluate(async () => {
    const path = '/e2e/mocks/backend.ts'
    const backend = (await import(/* @vite-ignore */ path)).getBackend()
    const invoke = backend.invoke.bind(backend)
    let rules: unknown[] = []
    let checks = 0
    const root = { total: 900e9, count: 182600, direct: 9e9, children:
      ['Users','Dev','Windows','Program Files','Downloads','Workspace','Tools'].map((name, i) =>
        ({ name, id: i+1, bytes: [362,274,97,82,42,27,7][i]*1e9, count: 2400 })) }
    const large = [['C:\\Downloads\\archive.zip', 3e9], ['C:\\Dev\\build.pdb', 1e9], ['C:\\Users\\ext4.vhdx', 72e9], ['C:\\Dev\\Tests\\run.log', 400e6]]
    const calls: unknown[] = []
    ;(window as any).diskCalls = calls
    backend.invoke = async (command: string, args: any) => {
      if (command !== 'disk_action') return invoke(command, args)
      calls.push(args.request)
      const snap = { at: Date.now(), total: 1e12, free: 1e11, folders: Object.fromEntries(root.children.map(c => ['C:\\'+c.name,c.bytes])),
        caches: { 'Rust 增量缓存 · C:\\Dev\\MoxuBuild\\target\\debug\\incremental': 5e10 }, files: [['archive.zip', 3e9]], wsl: { 'ext4.vhdx': 5e10 }, skipped: 3 }
      switch (args.request.action) {
        case 'drives': return { 'C:\\': [snap.total, snap.free] }
        case 'history': return []
        case 'monitor':
          if (calls.filter((c:any) => c.action === 'monitor').length === 1) {
            await new Promise<void>(resolve => { (window as any).finishReminder = resolve })
          }
          if (args.request.setting[1] === 50) throw new Error('模拟保存失败')
          return {limits:{'C:\\':args.request.setting[1]},low:args.request.setting[1] === 100 ? ['C:\\'] : []}
        case 'distros': return { Ubuntu: 'ext4.vhdx' }
        case 'probeWsl': return {token:'offline-'+(++checks),rows:[
          {name:'Ubuntu',path:'D:\\Linux\\Ubuntu\\ext4.vhdx',canTrim:true,reason:checks === 1 ? '虚拟磁盘正被占用' : null}
        ]}
        case 'compact': return { before: 5e10, after: 4e10 }
        case 'files': return args.request.id === 2 ? [
          ['C:\\Dev\\hidden.sys',81920,true],['C:\\Dev\\notes.txt',32768,false]
        ] : []
        case 'branch': return args.request.id === 2
          ? { total: 274e9, direct: 272e9, count: 2400, children: [{id: 23, name: 'Tests', bytes: 2e9, count: 12}] }
          : { total: 2e9, direct: 2e9, count: 12, children: [] }
        case 'rules': return rules
        case 'saveRules': rules = args.request.rules; return rules
        case 'scan': return { root, large, token: 'once', history: [0,9,26,21,38,43,51].map((n,i) => ({
          ...snap, folders:{...snap.folders, 'C:\\Dev':274e9-n*1e9}, at:snap.at-i*86400000, free:snap.free+n*1e9, caches: { [Object.keys(snap.caches)[0]]: 5e10 - n*7e8,
            'Rust 构建产物 · C:\\Dev\\MoxuBuild\\target\\release\\deps':4e9,
            'Rust 构建产物 · C:\\Dev\\MoxuBuild\\target\\debug\\build':1e9 }
        })),
          items: [
            { path:'C:\\Users\\Alex\\AppData\\Local\\Temp\\a.tmp', kind:'临时文件',bytes:922e6 },
            { path:'C:\\Users\\Alex\\AppData\\Local\\Temp\\b.tmp', kind:'临时文件',bytes:512 },
            { path:'C:\\Dev\\MoxuBuild\\target\\debug\\incremental\\core\\dep-graph.bin', kind:'Rust 增量缓存',bytes:6e9 },
            { path:'C:\\Dev\\MoxuBuild\\target\\debug\\incremental\\core\\query-cache.bin', kind:'Rust 增量缓存',bytes:3e9 },
            { path:'C:\\Dev\\MoxuBuild\\target\\release\\deps\\libdemo-123456789abcdef0.rlib',kind:'Rust 依赖中间文件',bytes:800e6 },
            { path:'C:\\Dev\\Logs\\build.log',kind:'规则 · 编译日志',bytes:2e9 },
            ...Array.from({length:61},(_,i) => ({path:'C:\\Temp\\Batch\\cache-'+i+'.tmp',kind:'临时文件',bytes:1000+i}))
          ] }
        case 'prepareRecycle': return args.request.permanent ? {ticket:'delete',rows:[
          {path:'C:\\Dev\\Tests',files:12,bytes:2e9},{path:'C:\\Dev\\notes.txt',files:1,bytes:32768}
        ]} : {ticket:'ticket1',rows:[{path:large[3][0],files:1,bytes:400e6}]}
        case 'clean': {
          const keep = {path:'C:\\Temp\\keep.tmp',kind:'临时文件',bytes:123}
          if (args.request.token === 'once') return { root,large,removed:0,skipped:1,bytes:0,token:'retry',
          failures:[{path:'C:\\Temp\\b.tmp',reason:'文件正在使用'}],retryIndices:[1],items:[keep,{path:'C:\\Temp\\b.tmp',kind:'临时文件',bytes:512}] }
          return { root,large,token:'after',items:[keep],retryIndices:[],failures:[],removed: 1, skipped: 0, bytes: 512 }
        }
        case 'linuxCache': return {token:'fixture',root:false,rows:[{label:'/var/tmp',total:300e9,count:42,bytes:200e9,skipped:2}]}
        case 'wsl': return { total: 300, used: 100, free: 200 }
      }
    }
  })
  await page.getByRole('link', { name: '磁盘空间' }).click()
  const click = (name: string) => page.getByRole('button', { name, exact: true }).click()
  const choose = async (label:string, name:string) => {
    await click(label)
    await page.getByRole('menuitemradio', { name, exact:true }).click()
  }
  const calls = () => page.evaluate(() => (window as any).diskCalls)
  await expect(page.getByText('待扫描')).toBeVisible()
  expect(await calls()).toEqual([{ action: 'drives' }, { action: 'history', drive: 'C:\\' }])
  const settings=page.getByRole('dialog',{name:'设置',exact:true})
  const openDiskSettings=async()=>{
    await click('设置')
    await settings.getByRole('button',{name:'磁盘空间',exact:true}).click()
    await expect(settings.getByRole('button',{name:'新建规则'})).toBeEnabled()
  }
  const closeSettings=async()=>{
    await settings.getByRole('button',{name:'关闭',exact:true}).click()
    await expect(settings).toHaveCount(0)
  }
  const reminder='C:\\ 剩余空间提醒'
  await expect(page.locator('.disk-page')).not.toContainText(/剩余空间提醒|自定义清理规则/)
  await openDiskSettings()
  await choose(reminder,'低于 100 GiB')
  await page.waitForFunction(() => !!(window as any).finishReminder)
  await expect(page.getByLabel(reminder)).toBeDisabled()
  await page.evaluate(() => (window as any).finishReminder())
  await expect(page.getByLabel(reminder)).toHaveText('低于 100 GiB')
  await choose(reminder,'低于 50 GiB')
  await expect(settings.getByRole('alert').filter({hasText:'模拟保存失败'})).toBeVisible()
  await expect(page.getByLabel(reminder)).toHaveText('低于 100 GiB')
  await choose(reminder,'关闭')
  await closeSettings()
  await expect(page.getByText(/剩余空间低于 100/)).toHaveCount(0)
  await click('选择磁盘')
  await page.getByRole('menuitemradio').first().click()
  await click('开始扫描')
  await expect(page.getByText(/增长最多/)).toBeVisible()
  await page.screenshot({ path: test.info().outputPath("overview.png") })
  for (const [width,height] of [[800,600],[1040,670],[1280,720]]) {
    await page.setViewportSize({width,height})
    const view = page.locator('.disk-page')
    await expect.poll(() => view.evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1)
    // Let the responsive sidebar finish resizing before measuring the action spacing.
    await page.evaluate(async () => {
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
      await Promise.allSettled(document.getAnimations().filter(a => a instanceof CSSTransition).map(a => a.finished))
    })
    const action = await page.getByRole('button',{name:'立即清理'}).boundingBox()
    const search = await page.getByLabel('搜索清理文件').boundingBox()
    expect(search!.y - action!.y - action!.height).toBeGreaterThanOrEqual(24)
    await expect(view).not.toContainText(/剩余空间提醒|自定义清理规则/)
    await page.screenshot({ path:test.info().outputPath('width'+width+'.png') })
  }
  await expect(page.getByLabel('选择整组 推荐清理')).toBeChecked()
  await expect(page.getByLabel('选择类别 Rust 增量缓存')).not.toBeChecked()
  await expect(page.getByLabel('选择类别 Rust 依赖中间文件')).not.toBeChecked()
  await click('取消全选')
  await click('统计周期')
  await page.getByRole('menuitemradio',{name:'近 7 天'}).waitFor()
  await page.screenshot({ path:test.info().outputPath('menu.png') })
  await page.keyboard.press('End')
  await page.keyboard.press('Enter')
  await expect(page.getByLabel('统计周期')).toHaveText('近 30 天')
  await openDiskSettings()
  await choose(reminder,'低于 100 GiB')
  await closeSettings()
  await expect(page.getByText(/剩余空间低于 100/)).toBeVisible()
  await click('检查该目录')
  await page.getByLabel('选择类别 Rust 增量缓存').check()
  await expect(page.getByText(/预计可达到提醒线/)).toBeVisible()
  await click('取消全选')
  await click('取消限定')
  await openDiskSettings()
  await choose(reminder,'关闭')
  await closeSettings()
  await click('检查该目录')
  await expect(page.getByLabel('选择整组 推荐清理')).toHaveCount(0)
  await click('取消限定')
  await expect(page.getByLabel(/libdemo/)).toHaveCount(0)
  const temp = page.getByLabel('选择整组 推荐清理')
  await temp.check()
  await expect(page.getByText(/已选 1 个类别 · 63 个文件/)).toBeVisible()
  await click('查看明细 临时文件')
  const folder = page.getByLabel('选择目录 C:\\Temp\\Batch\\')
  await folder.uncheck()
  await expect(page.getByText(/已选 1 个类别 · 2 个文件/)).toBeVisible()
  await folder.check()
  await click('查看明细 C:\\Temp\\Batch\\')
  await click('显示更多文件')
  await expect(page.getByRole('button',{name:'立即清理'})).not.toBeInViewport()
  await page.getByLabel('cache-0.tmp',{exact:true}).uncheck()
  await expect(page.getByText(/已选 1 个类别 · 62 个文件/)).toBeVisible()
  expect(await temp.evaluate((e:HTMLInputElement) => e.indeterminate)).toBe(true)
  await click('查看明细 临时文件')
  await click('取消全选')
  await page.getByLabel('选择类别 Rust 依赖中间文件').check()
  await expect(page.getByText(/已选 1 个类别 · 1 个文件/)).toBeVisible()
  await click('取消全选')
  await click('推荐选择')
  await expect(page.getByLabel('选择类别 Rust 增量缓存')).not.toBeChecked()
  await page.getByLabel('选择类别 Rust 增量缓存').check()
  await expect(page.getByLabel('选择类别 Rust 依赖中间文件')).not.toBeChecked()
  await expect(page.getByLabel('选择类别 规则 · 编译日志')).not.toBeChecked()
  await expect(page.getByText(/已选 2 个类别 · 65 个文件/)).toBeVisible()
  await page.locator('.disk-page').evaluate(e=>e.scrollTop=0)
  await page.screenshot({ path:test.info().outputPath('cleanup.png') })
  await page.setViewportSize({width:800,height:600})
  await expect(page.getByRole('button',{name:'立即清理'})).toBeInViewport({ratio:1})
  await expect.poll(() => page.locator('.cleanup').evaluate(el=>el.scrollWidth-el.clientWidth)).toBeLessThanOrEqual(1)
  await page.setViewportSize({width:1280,height:720})
  await page.getByLabel('选择类别 规则 · 编译日志').check()
  await page.getByLabel('搜索清理文件').fill('a.tmp')
  await click('立即清理')
  await expect(page.getByRole('dialog')).toContainText('1 个自定义规则文件')
  await expect(page.getByRole('dialog')).toContainText('未显示的 65 项')
  await page.getByRole('dialog').getByRole('button',{name:'取消',exact:true}).click()
  await click('取消全选')
  await page.getByLabel('搜索清理文件').fill('')
  await click('历史记录')
  await expect(page.getByText(/C:\\Dev 变化最大/)).toBeVisible()
  await page.screenshot({path:test.info().outputPath('history.png')})
  await click('选择对比快照')
  await page.getByRole('menuitemradio').first().click()
  await click('返回磁盘空间')
  await expect(page.getByRole('navigation',{name:'磁盘空间视图'})).toHaveCount(0)
  const manager=page.getByRole('button',{name:'空间管理',exact:true})
  await expect(manager).toHaveAttribute('aria-expanded','false')
  await manager.click()
  await expect(manager).toHaveAttribute('aria-expanded','true')
  const list=page.getByRole('group',{name:'目录列表'})
  const enter=(name:string)=>list.getByRole('button',{name,exact:true}).click()
  await expect(list).toBeVisible()
  const pageBody=page.locator('.disk-page')
  await pageBody.evaluate(el=>el.scrollTop=el.scrollHeight)
  await expect(page.getByRole('button',{name:'立即清理'})).not.toBeInViewport()
  await page.screenshot({path:test.info().outputPath('management.png')})
  await enter('Dev')
  await expect(list.getByText('hidden.sys')).toHaveCount(0)
  await page.getByLabel('显示受保护项').check()
  await expect(page.getByLabel('选择 hidden.sys')).toBeDisabled()
  await page.getByLabel('显示受保护项').uncheck()
  await page.getByLabel('选择 Tests').check()
  await page.getByLabel('选择 notes.txt').check()
  await page.screenshot({path:test.info().outputPath('selection.png')})
  await click('永久删除')
  await expect(page.getByRole('dialog')).toContainText('无法撤销')
  expect(await calls()).toContainEqual({action:'prepareRecycle',token:'once',permanent:true,targets:[{folder:23},{file:[2,1]}]})
  await page.getByRole('dialog').getByRole('button',{name:'取消',exact:true}).click()
  await page.getByRole('navigation',{name:'目录路径'}).getByRole('button').first().click()
  await expect(list.getByRole('button',{name:'永久删除'})).toBeDisabled()
  await click('大文件 · 含子目录')
  await click('最小文件大小')
  await page.getByRole('menuitemradio').first().click()
  await expect(list.getByText(/archive\.zip/)).toBeVisible()
  await page.screenshot({ path: test.info().outputPath('analysis.png') })
  await choose('最小文件大小','≥ 1.00 GiB')
  await expect(page.getByRole('button',{name:'全部 1',exact:true})).toBeVisible()
  await page.getByLabel('搜索大文件').fill('not-found')
  await expect(page.getByText(/没有匹配的文件/)).toBeVisible()
  await click('清除筛选')
  await page.getByRole('group',{name:'大文件分类'}).getByRole('button', { name: /压缩包 ·/ }).click()
  await expect(page.getByText(/build\.pdb/)).toHaveCount(0)
  await click('清除筛选')
  await click('本层内容')
  await enter('Dev')
  await click('大文件 · 含子目录')
  await expect(page.getByText(/build\.pdb/)).toBeVisible()
  await expect(list.getByText(/archive\.zip/)).toHaveCount(0)
  await click('本层内容')
  await enter('Tests')
  await click('大文件 · 含子目录')
  await page.getByLabel('搜索大文件').fill('run')
  await click('空间管理')
  await expect(list).toHaveCount(0)
  await click('空间管理')
  await expect(page.getByRole('navigation',{name:'目录路径'})).toContainText('Tests')
  await expect(page.getByLabel('搜索大文件')).toHaveValue('run')
  await expect(page.getByText(/run\.log/)).toBeVisible()
  await choose('操作 C:\\Dev\\Tests\\run.log','加入回收列表')
  await click('查看回收列表（1）')
  await click('检查并回收')
  await expect(page.getByRole('dialog')).toContainText('run.log')
  expect(await calls()).toContainEqual({action:'prepareRecycle',token:'once',targets:[{large:3}]})
  await page.screenshot({path:test.info().outputPath('recycle.png')})
  await page.getByRole('dialog').getByRole('button',{name:'取消',exact:true}).click()
  expect((await calls()).some((c:any)=>c.action === 'recycle')).toBe(false)
  await click('移出列表')
  await expect(page.getByText(/build\.pdb/)).toHaveCount(0)
  await page.getByRole('navigation', {name: '目录路径'}).getByRole('button').first().click()
  await expect(list.getByText(/archive\.zip/)).toBeVisible()
  expect((await calls()).filter((c: any) => c.action === 'scan')).toHaveLength(1)
  await click('本层内容')
  await enter('Dev')
  await click('为此目录新建规则')
  await expect(page.getByLabel('目标目录')).toHaveValue('C:\\Dev')
  await settings.getByRole('button',{name:'取消',exact:true}).click()
  await closeSettings()
  await expect(page.getByRole('navigation',{name:'目录路径'})).toContainText('Dev')
  await page.getByRole('button', {name:/^开发缓存/}).click()
  await page.locator('.disk-page').evaluate(e=>e.scrollTop=0)
  await page.screenshot({path:test.info().outputPath('projects.png')})
  await click('检查项目 9.13 GiB')
  await click('勾选当前范围')
  await expect(page.getByText(/已选 2 个类别 · 3 个文件/)).toBeVisible()
  await click('取消全选')
  await choose('缓存类型','Rust 增量缓存')
  await expect(page.getByRole('region',{name:'开发缓存详情'}).getByText(/MoxuBuild/)).toBeVisible()
  await page.screenshot({path:test.info().outputPath('cache.png')})
  await click('检查 8.38 GiB')
  await expect(page.getByLabel(/a.tmp/)).toHaveCount(0)
  await click('取消限定')
  await page.getByRole('button', {name:/^WSL 虚拟磁盘/}).click()
  expect((await calls()).some((c:any) => c.action === 'wsl')).toBe(false)
  await expect(page.getByText('虚拟磁盘正被占用')).toBeVisible()
  await click('深度压缩')
  await expect(page.getByRole('dialog')).toContainText('fstrim /')
  await expect(page.getByRole('dialog')).toContainText('未保存的数据可能丢失')
  await page.getByRole('dialog').getByRole('button',{name:'取消',exact:true}).click()
  expect((await calls()).some((c:any) => c.action === 'compact')).toBe(false)
  await expect(page.getByText('压缩虚拟磁盘')).toHaveCount(0)
  await page.screenshot({path:test.info().outputPath('blocked.png')})
  await click('重新检测')
  await expect(page.getByText('压缩虚拟磁盘')).toBeVisible()
  await expect(page.getByLabel('WSL 发行版')).toHaveText('Ubuntu')
  const blocks = await page.locator('.wsl-block').evaluateAll(nodes => nodes.map(n => n.getBoundingClientRect()))
  expect(blocks[1].top - blocks[0].bottom).toBeGreaterThanOrEqual(20)
  expect(blocks[2].top - blocks[1].bottom).toBeGreaterThanOrEqual(20)
  await page.locator('.disk-page').evaluate(e=>e.scrollTop=0)
  await page.screenshot({ path: test.info().outputPath('wsl.png') })
  await click('压缩虚拟磁盘')
  await page.getByRole('dialog').getByRole('button',{name:'取消',exact:true}).click()
  expect((await calls()).some((c: any) => c.action === 'compact')).toBe(false)
  await click('压缩虚拟磁盘')
  await click('已备份，开始压缩')
  await expect(page.getByRole('heading',{name:'虚拟磁盘压缩完成'})).toBeVisible()
  await expect(page.getByRole('status')).toContainText('Ubuntu · 46.57 GiB → 37.25 GiB')
  await click('返回磁盘空间')
  expect(await calls()).toContainEqual({ action: 'compact', token: 'offline-2', distro: 'Ubuntu' })
  await expect(page.getByText('压缩虚拟磁盘')).toHaveCount(0)
  await click('读取内部空间')
  await expect(page.getByText(/总计 300 B/)).toBeVisible()
  expect(await calls()).toContainEqual({ action: 'wsl', distro: 'Ubuntu' })
  await click('分析 Linux 缓存')
  await click('清理 Linux 缓存')
  await expect(page.getByRole('dialog')).toContainText('42 个文件')
  await page.getByRole('dialog').getByRole('button',{name:'取消',exact:true}).click()
  expect((await calls()).some((c:any)=>c.action==='cleanLinux')).toBe(false)
  await expect(page.getByText('压缩虚拟磁盘')).toHaveCount(0)
  await click('重新检测')
  await expect(page.getByText('压缩虚拟磁盘')).toBeVisible()
  expect((await calls()).filter((c:any) => c.action === 'scan')).toHaveLength(1)
  await click('深度压缩')
  await click('已保存，停止并深度压缩')
  await expect(page.getByRole('status')).toContainText('已执行 TRIM')
  expect(await calls()).toContainEqual({ action:'compact', token:'offline-3', distro:'Ubuntu', trim:true })
  await click('返回磁盘空间')
  await click('历史记录')
  await expect(page.getByText(/净变化/)).toBeVisible()
  await click('返回磁盘空间')
  await expect(page.getByText('立即清理')).toBeDisabled()
  await page.getByLabel('搜索清理文件').fill('b.tmp')
  await page.getByLabel(/b.tmp/).check()
  await page.getByLabel('搜索清理文件').fill('a.tmp')
  await expect(page.getByText(/1 个已选文件不在当前筛选范围/)).toBeVisible()
  await click('查看全部已选')
  await expect(page.getByLabel(/a.tmp/)).toHaveCount(0)
  await click('立即清理')
  await page.getByRole('dialog').getByRole('button',{name:'取消',exact:true}).click()
  expect((await calls()).some((c: any) => c.action === 'clean')).toBe(false)
  await click('立即清理')
  await expect(page.getByRole('dialog')).not.toContainText('Rust')
  await page.getByRole('dialog').getByRole('button',{name:'永久删除'}).click()
  await expect(page.getByText('文件正在使用')).toBeVisible()
  await click('重试失败项')
  await page.getByRole('dialog').getByRole('button',{name:'永久删除'}).click()
  expect(await calls()).toContainEqual({ action:'clean', indices:[1],token:'retry' })
  await expect(page.getByText(/已删除 1 个/)).toContainText('当前可用空间没有增加')
  expect(await calls()).toContainEqual({ action: 'clean', indices: [1], token: 'once' })
  await expect(page.getByRole('heading',{name:'清理完成'})).toBeVisible()
  await click('返回列表')
  await expect(page.getByLabel('选择整组 推荐清理')).toBeVisible()
  await expect(page.getByLabel('选择整组 推荐清理')).not.toBeChecked()
  await expect(page.getByRole('group',{name:'目录列表'})).toBeVisible()
  await expect.poll(calls).toContainEqual({action:'files',token:'after',id:2})
  await expect(page.getByRole('navigation',{name:'目录路径'})).toContainText('Dev')
  expect((await calls()).filter((c:any)=>c.action==='scan')).toHaveLength(1)
  await openDiskSettings()
  await click('新建规则')
  await choose('文件类型','日志 .log')
  await page.getByLabel('规则名称').fill('构建日志')
  await page.getByLabel('目标目录').fill('C:\\Dev\\Tests')
  await page.getByLabel('包含子目录').check()
  await page.screenshot({ path: test.info().outputPath('rules.png') })
  await click('保存规则')
  await expect(settings.getByText('构建日志')).toBeVisible()
  await closeSettings()
  await expect(page.locator('.disk-page')).toContainText('规则已保存')
  await openDiskSettings()
  await expect(page.getByText('构建日志')).toBeVisible()
  await page.screenshot({path:test.info().outputPath('disk-settings.png')})
  await click('编辑')
  await page.getByLabel('未修改天数').fill('60')
  await click('保存规则')
  await expect(page.getByText(/60 天/)).toBeVisible()
  await page.getByLabel('启用', {exact:true}).uncheck()
  await click('移除')
  await click('确认移除')
  await expect(settings.getByText('构建日志')).toHaveCount(0)
  await closeSettings()
  expect((await calls()).filter((c: any) => c.action === 'clean')).toHaveLength(2)
})

test('one scan serves cleanup and the expandable directory list', async ({page}) => {
  await bootUnlocked(page, { settings: {disk_enabled:'true'} }, '/notes')
  await page.evaluate(async () => {
    const path = '/e2e/mocks/backend.ts'
    const backend = (await import(/* @vite-ignore */ path)).getBackend()
    const invoke = backend.invoke.bind(backend)
    const now = Date.now()
    let scanned = false
    const requests: string[] = []
    ;(window as any).scanRequests = requests
    backend.invoke = async (command:string,args:any) => {
      if (command !== 'disk_action') return invoke(command,args)
      const snap = {at:now, total:500e9, free:150e9, folders:{'C:\\Users':250e9,'C:\\Windows':90e9},
        caches:scanned ? {'Node.js · C:\\Users\\test\\node_modules':800e6} : {}, wsl:{}, files:[], skipped:0}
      switch (args.request.action) {
        case 'drives': return {'C:\\':[snap.total,snap.free]}
        case 'history': return [snap]
        case 'distros': return {}
        case 'files':
          requests.push('files:'+args.request.token)
          return []
        case 'scan':
          requests.push('scan')
          scanned = true
          return {root:{total:340e9,count:183200,direct:0,children:[
            {id:1,name:'Users',bytes:250e9,count:120000},{id:2,name:'Windows',bytes:90e9,count:63200}
          ]},history:[snap,{...snap,at:now-86400000,
            caches:{'Node.js · C:\\Users\\test\\node_modules':200e6}}],large:[],items:[],token:'scan'+requests.length}
        default: throw new Error('Unrequested action ' + args.request.action)
      }
    }
  })
  await page.getByRole('link',{name:'磁盘空间'}).click()
  const manager=page.getByRole('button',{name:'空间管理',exact:true})
  await expect(manager).toHaveAttribute('aria-expanded','false')
  const hero=page.locator('.disk-page .cleanup-hero')
  const requests=()=>page.evaluate(()=>(window as any).scanRequests)
  await expect(hero).toContainText('可用空间')
  await expect(page.getByRole('button',{name:'重新扫描'})).toHaveCount(1)
  await expect(page.locator('.disk-page')).not.toContainText('扫描后管理文件')
  await page.getByRole('button',{name:'重新扫描'}).click()
  await expect(page.getByText('未发现清理候选或大文件')).toBeVisible()
  await expect(page.getByRole('button',{name:'查看目录'})).toBeVisible()
  await page.screenshot({path:test.info().outputPath('overview.png')})
  await expect(page.locator('.disk-page')).not.toContainText(/开发缓存|WSL 虚拟磁盘/)
  await page.getByRole('button',{name:'查看目录'}).click()
  await expect(page.getByRole('group',{name:'目录列表'})).toBeVisible()
  await expect(page.locator('.disk-page')).not.toContainText(/开发缓存|WSL 虚拟磁盘/)
  await expect(hero).toContainText('可用空间')
  await expect(page.getByRole('button',{name:'重新扫描'})).toHaveCount(0)
  await expect.poll(requests).toEqual(['scan','files:scan1'])
  await page.screenshot({path:test.info().outputPath('ordinary.png')})
  await page.getByRole('button',{name:'刷新结果'}).click()
  await expect(page.getByText('历史记录')).toBeVisible()
  await expect(manager).toHaveAttribute('aria-expanded','false')
  await manager.click()
  await expect(page.getByRole('button',{name:/^开发缓存/})).toBeVisible()
  await expect.poll(requests).toEqual(['scan','files:scan1','scan','files:scan3'])
  await expect(page.getByRole('group',{name:'目录列表'})).toBeVisible()
  await expect(page.getByRole('button',{name:'重新扫描'})).toHaveCount(0)
  await expect(page.locator('.disk-page')).not.toContainText('WSL 虚拟磁盘')
  await page.getByRole('button',{name:'历史记录'}).click()
  await expect(page.getByText(/Node\.js/)).toBeVisible()
})

test('manual review keeps large folders, WSL and file selections separate', async ({page})=>{
  await bootUnlocked(page,{settings:{disk_enabled:'true'}},'/notes')
  await page.evaluate(async()=>{
    const path='/e2e/mocks/backend.ts'
    const backend=(await import(/* @vite-ignore */ path)).getBackend()
    const invoke=backend.invoke.bind(backend)
    const gb=1024**3
    const temp='C:\\Users\\demo\\AppData\\Local\\Temp\\'
    const calls:any[]=[]
    ;(window as any).diskCalls=calls
    backend.invoke=async(command:string,args:any)=>{
      if(command!=='disk_action')return invoke(command,args)
      calls.push(args.request)
      switch(args.request.action){
        case 'drives':return {'C:\\':[952*gb,100*gb]}
        case 'history':return []
        case 'scan':return {
          root:{children:[],direct:0,count:4,total:20*gb},token:'preview',large:[['C:\\Files\\QtCompile.zip',3*gb]],
          history:[{at:Date.now(),total:952*gb,free:100*gb,caches:{},folders:{},files:[],wsl:{'ext4.vhdx':32*gb},skipped:0}],
          items:[{kind:'Rust 增量构建产物',path:'C:\\dev\\custom\\debug\\incremental\\crate\\s-test\\metadata.rmeta',bytes:12*gb}],
          tempFolders:[{id:3,path:temp+'install',count:32,bytes:2*gb,installer:true},
            {id:4,path:temp+'other',count:18,bytes:gb,installer:false},
            ...Array.from({length:101},(_,i)=>({id:i+5,path:temp+'playwright_chromiumdev_profile-'+String(i).padStart(6,'0'),count:0,bytes:0,installer:false,test:'Playwright'}))],
        }
        case 'prepareRecycle':return {ticket:'folder',rows:[{path:temp+'install',bytes:2*gb,files:32}]}
        case 'distros':return {Ubuntu:'ext4.vhdx'}
        case 'probeWsl':return {token:'offline',rows:[{name:'Ubuntu',path:'ext4.vhdx',reason:'正在使用'}]}
        case 'wsl':return {total:500*gb,free:480*gb,used:20*gb}
        case 'linuxCache':return {root:false,rows:[],projects:[{label:'~/dev/target',total:9*gb,incremental:4*gb}],
          tempFolders:[{label:'/var/tmp/old',total:2*gb,idleDays:9}]}
        default:throw Error('Unexpected '+args.request.action)
      }
    }
  })
  await page.getByRole('link',{name:'磁盘空间'}).click()
  const click=(name:string)=>page.getByRole('button',{name,exact:true}).click()
  await click('开始扫描')
  await expect(page.locator('.estimate')).toContainText('12.00 GiB')
  await expect(page.getByText('已选预计释放 0 B')).toBeVisible()
  await expect(page.getByRole('button',{name:'立即清理'})).toBeDisabled()
  await expect(page.getByRole('button',{name:/最大压缩包 · QtCompile/})).toBeVisible()
  await expect(page.getByText(/复核临时目录 · 1 个/)).toBeVisible()
  await page.getByLabel('选择类别 Playwright').check()
  await expect(page.getByText('移至回收站 101 个目录 · 0 B')).toBeVisible()
  await click('取消全选')
  await page.getByLabel('选择类别 VS 安装残留').check()
  await click('立即清理')
  await expect(page.getByRole('dialog')).toContainText('1 个完整目录移入回收站')
  await page.getByRole('dialog').getByRole('button',{name:'取消'}).click()
  const calls=()=>page.evaluate(()=>(window as any).diskCalls)
  expect(await calls()).toContainEqual({action:'prepareRecycle',token:'preview',targets:[{folder:3}],classified:true})
  await click('查看 WSL 占用 · 32.00 GiB')
  await expect(page.getByRole('button',{name:'分析 Linux 缓存'})).toBeEnabled()
  expect((await calls()).some((r:any)=>['wsl','linuxCache'].includes(r.action))).toBe(false)
  await click('分析 Linux 缓存')
  await expect(page.getByText(/其中增量缓存 4.00 GiB/)).toBeVisible()
  await expect(page.getByText('/var/tmp/old',{exact:false})).toBeVisible()
  await expect(page.getByRole('button',{name:'清理 Linux 缓存'})).toHaveCount(0)
  expect((await calls()).some((r:any)=>['clean','cleanLinux','recycle'].includes(r.action))).toBe(false)
})

test('one confirmation runs folder, file, Linux and compact tasks on the refreshed index',async({page})=>{
  await bootUnlocked(page,{settings:{disk_enabled:'true'}},'/notes')
  await page.evaluate(async()=>{
    const path='/e2e/mocks/backend.ts'
    const backend=(await import(/* @vite-ignore */ path)).getBackend()
    const invoke=backend.invoke.bind(backend)
    const gb=1024**3
    const dir='C:\\Users\\demo\\AppData\\Local\\Temp\\12345678.vsi'
    const file={kind:'临时文件',path:'C:\\Temp\\unrelated.tmp',bytes:gb}
    const snap={at:Date.now(),total:500*gb,free:40*gb,caches:{},folders:{},files:[],wsl:{},skipped:0}
    const ubuntu={name:'Ubuntu',path:'C:\\Ubuntu\\ext4.vhdx',bytes:36*gb,canTrim:true,
            report:{used:12*gb,root:false,rows:[{label:'/var/tmp',total:9*gb,count:31,bytes:7*gb,skipped:0},{label:'~/.cache',total:gb,count:4,bytes:gb,skipped:0}]}}
    const index={root:{children:[],direct:0,count:2,total:20*gb},large:[],tempFolders:[]}
    const calls:any[]=[]
    ;(window as any).diskCalls=calls
    backend.invoke=async(command:string,args:any)=>{
      if(command!=='disk_action')return invoke(command,args)
      const r=args.request
      calls.push(r)
      switch(r.action){
        case 'drives':return {'C:\\':[snap.total,snap.free]}
        case 'history':return []
        case 'scan':return {...index,token:'s',history:[snap],
          items:[{...file,path:dir+'\\data.tmp'},file],
          tempFolders:[{id:4,path:dir,installer:true,bytes:2*gb,count:32}],
          guests:[ubuntu,
            {name:'Debian',path:'C:\\Debian\\ext4.vhdx',bytes:2*gb,canTrim:true,note:'已停止，未启动检查'}]}
        case 'prepareRecycle':return {ticket:'ticket',rows:[{path:dir,bytes:2*gb,files:32}]}
        case 'recycle':return {...index,items:[file],token:'r',changed:true}
        case 'clean':return {...index,bytes:gb,token:'c',items:[],retryIndices:[],removed:1,skipped:0,failures:[]}
        case 'cleanGuest': {
          Object.assign(ubuntu.report.rows[0],{stale:true})
          return {removed:0,skipped:0,stale:1,guest:ubuntu}
        }
        case 'progress':return {step:'同步文件系统'}
        case 'compactGuest':return await new Promise(resolve=>{
          ;(window as any).finishTrim=()=>{snap.free+=10*gb;resolve({before:36*gb,after:27*gb,guest:{...ubuntu,canTrim:false,bytes:27*gb}})}
        })
        default:throw Error(r.action)
      }
    }
  })
  const click=(name:string)=>page.getByRole('button',{name,exact:true}).click()
  const calls=()=>page.evaluate(()=>(window as any).diskCalls)
  await page.getByRole('link',{name:'磁盘空间'}).click()
  await expect(page.getByLabel('扫描时启动已停止的 WSL')).not.toBeChecked()
  await click('开始扫描')
  await expect(page.getByText('已停止，未启动检查')).toBeVisible()
  await expect(page.getByLabel('Ubuntu 深度压缩')).not.toBeChecked()
  await page.getByLabel('选择类别 VS 安装残留').check()
  await page.getByLabel('选择 Ubuntu 全部任务（含深度压缩）').check()
  await expect(page.getByLabel('Ubuntu /var/tmp')).toBeChecked()
  await expect(page.getByLabel('Ubuntu 深度压缩')).toBeChecked()
  await page.getByLabel('Ubuntu ~/.cache').uncheck()
  await expect(page.getByText('已选预计释放 1.00 GiB')).toBeVisible()
  await page.screenshot({path:test.info().outputPath('unified.png')})
  await click('立即清理')
  const dialog=page.getByRole('dialog')
  await expect(dialog).toContainText('1 个文件')
  await expect(dialog).toContainText('回收站')
  await expect(dialog).toContainText('fstrim /')
  await expect(dialog).not.toContainText('Debian')
  await dialog.getByRole('button',{name:'取消'}).click()
  expect((await calls()).some((r:any)=>['clean','recycle','cleanGuest','compactGuest'].includes(r.action))).toBe(false)
  await click('立即清理')
  await click('已保存，清理并压缩')
  await expect(page.getByText('同步文件系统')).toBeVisible()
  await expectCenteredStage(page)
  await page.screenshot({path:test.info().outputPath('progress.png')})
  await page.evaluate(()=>(window as any).finishTrim())
  await expect(page.getByRole('heading',{name:'清理结束，部分任务未完成'})).toBeVisible()
  await expect(page.getByText('10.00 GiB',{exact:true})).toBeVisible()
  await expect(page.getByText(/回收 9.00 GiB/)).toBeVisible()
  await expectCenteredStage(page)
  await expect(page.getByRole('button',{name:'返回列表'})).toBeInViewport({ratio:1})
  await page.screenshot({path:test.info().outputPath('mixed-result.png'),animations:'disabled'})
  await page.setViewportSize({width:800,height:600})
  await expectCenteredStage(page)
  await expect(page.getByRole('button',{name:'返回列表'})).toBeInViewport({ratio:1})
  await page.screenshot({path:test.info().outputPath('mixed-small.png'),animations:'disabled'})
  expect((await calls()).filter((r:any)=>['clean','recycle','cleanGuest','compactGuest'].includes(r.action))).toEqual([
    {action:'recycle',token:'s',ticket:'ticket'},
    {action:'clean',token:'r',indices:[0]},
    {action:'cleanGuest',token:'c',distro:'Ubuntu',scopes:['/var/tmp']},
    {action:'compactGuest',token:'c',distro:'Ubuntu'},
  ])
  await click('返回列表')
  await expect(page.getByLabel('Ubuntu /var/tmp')).toBeDisabled()
  await expect(page.getByLabel('Ubuntu ~/.cache')).toBeEnabled()
  await expect(page.getByLabel('Ubuntu ~/.cache')).not.toBeChecked()
  await expect(page.getByLabel('Ubuntu 深度压缩')).toHaveCount(0)
  await expect(page.getByLabel('Debian 深度压缩')).toBeEnabled()
  await expect(page.getByLabel('选择类别 VS 安装残留')).toHaveCount(0)
})

test('rapid build growth, distinct hashes and report retention', async ({page})=>{
  await bootUnlocked(page,{settings:{disk_enabled:'true'}},'/notes')
  await page.evaluate(async()=>{
    const path='/e2e/mocks/backend.ts'
    const backend=(await import(/* @vite-ignore */ path)).getBackend()
    const invoke=backend.invoke.bind(backend)
    const gb=1024**3
    const root='C:\\Users\\demo\\AppData\\Local\\MoxuBuild\\target\\debug\\'
    const snapshot=(hours:number,inc:number,deps:number)=>({
      at:Date.now()-hours*3600000,total:952*gb,free:(118-inc-deps)*gb,
      caches:{['Rust 增量缓存 · '+root+'incremental']:inc*gb,['Rust 构建产物 · '+root+'deps']:deps*gb},
      folders:{},wsl:{},files:[],skipped:0
    })
    backend.invoke=async(command:string,args:any)=>{
      if(command!=='disk_action')return invoke(command,args)
      switch(args.request.action){
        case 'drives':return {'C:\\':[952*gb,16*gb]}
        case 'history':return []
        case 'scan':return {root:{children:[],direct:0,count:0,total:0},token:'fixture',large:[],
          history:[snapshot(0,60,42),snapshot(8,2,2),snapshot(16,24,19)],
          items:[
            ...Array.from({length:14},(_,i)=>({kind:'Rust 近期构建文件',path:root+'deps\\libmoxu-'+i.toString(16).repeat(16)+'.rlib',bytes:1.5*gb})),
            {kind:'Rust 近期增量缓存',path:root+'incremental\\moxu-11\\s-test\\dep-graph.bin',bytes:gb},
            ...[8,32].map(ageDays=>({kind:'历史测试报告',path:'C:\\Dev\\hmtest\\reports\\pc\\'+ageDays+'\\report.html',bytes:4096,ageDays}))
          ]}
        default:throw Error('Unexpected disk operation '+args.request.action)
      }
    }
  })
  await page.getByRole('link',{name:'磁盘空间'}).click()
  await page.getByRole('button',{name:'开始扫描'}).click()
  await expect(page.getByText(/14 种构建哈希/)).toBeVisible()
  await expect(page.getByText(/现已再次增长/)).toBeVisible()
  await expect(page.getByRole('button',{name:'推荐选择'})).toHaveCount(0)
  await page.screenshot({path:test.info().outputPath('diagnosis.png')})
  await page.getByRole('button',{name:'勾选构建缓存 22.00 GiB'}).click()
  await expect(page.getByText('已选 2 个类别 · 15 个文件')).toBeVisible()
  await page.getByRole('button',{name:'立即清理'}).click()
  const confirmation=page.getByRole('dialog')
  await expect(confirmation).toContainText('Rust 近期构建文件 · 14 项 · 21.00 GiB')
  await expect(confirmation).not.toContainText('测试报告')
  await confirmation.getByRole('button',{name:'取消'}).click()
  await page.getByRole('button',{name:'取消全选'}).click()
  await page.getByRole('button',{name:'取消限定'}).click()
  await page.getByLabel('选择类别 历史测试报告').check()
  await page.getByLabel('测试报告保留期限').click()
  await page.getByRole('menuitemradio',{name:'报告保留 30 天'}).click()
  await expect(page.getByText('已选 1 个类别 · 1 个文件')).toBeVisible()
  await page.getByRole('button',{name:'立即清理'}).click()
  await expect(page.getByRole('dialog')).toContainText('4.00 KiB')
  await page.getByRole('dialog').getByRole('button',{name:'取消'}).click()
})

for (const permanent of [true,false]) {
  test('manual operation retries busy file and confirms '+(permanent?'permanent deletion':'recycling'), async ({page})=>{
    await bootUnlocked(page,{settings:{disk_enabled:'true'}},'/notes')
    await page.evaluate(async ()=>{
      const path='/e2e/mocks/backend.ts'
      const backend=(await import(/* @vite-ignore */ path)).getBackend()
      const invoke=backend.invoke.bind(backend)
      const snap={at:Date.now(),total:500e9,free:150e9,folders:{},caches:{},wsl:{},files:[],skipped:0}
      let busy=true
      const directory=(updated:boolean)=>({children:[],direct:updated?4:12,count:updated?1:2,total:updated?4:12})
      const root=(updated:boolean)=>({...directory(updated),direct:0,children:[{id:1,name:'Work',count:updated?1:2,bytes:updated?4:12}]})
      ;(window as any).scans=0
      backend.invoke=async(command:string,args:any)=>{
        if(command!=='disk_action')return invoke(command,args)
        const request=args.request
        switch(request.action){
          case 'drives':return {'C:\\':[snap.total,snap.free]}
          case 'history':return []
          case 'distros':return {}
          case 'scan':
            ;(window as any).scans++
            return {root:root(false),token:'t',large:[],history:[snap],items:[]}
          case 'branch':return directory(request.token==='new')
          case 'files':
            if(!request.id)return []
            return request.token==='new'?[['C:\\Work\\keep.txt',4,false]]:
              [['C:\\Work\\example.txt',8,false],['C:\\Work\\keep.txt',4,false]]
          case 'prepareRecycle':
            if(busy){busy=false;throw Error('文件正在使用，请关闭相关应用后重试')}
            return {ticket:request.permanent?'delete':'bin',rows:[{path:'C:\\Work\\example.txt',bytes:8,files:1}]}
          case 'recycle':
            ;(window as any).lastOperation=request
            return {root:root(true),token:'new',items:[],large:[],caches:{},error:null,changed:true}
          default:throw Error('Unexpected operation '+request.action)
        }
      }
    })
    await page.getByRole('link',{name:'磁盘空间'}).click()
    const button=(name:string)=>page.getByRole('button',{name,exact:true})
    await button('开始扫描').click()
    await button('空间管理').click()
    await button('Work').click()
    await page.getByLabel('选择 example.txt').check()
    const label=permanent?'永久删除':'移入回收站'
    await button(label).click()
    await expect(page.getByText(/文件正在使用/)).toBeVisible()
    await expect(page.getByLabel('选择 example.txt')).toBeChecked()
    await button(label).click()
    const modal=page.getByRole('dialog')
    await expect(modal).toContainText(permanent?'无法撤销':'仍占用空间')
    await modal.getByRole('button',{name:label}).click()
    await expect(page.getByText(permanent?/已永久删除所选项目/:/已完成回收操作/)).toBeVisible()
    await expect(page.getByLabel('选择 keep.txt')).toBeVisible()
    await expect(page.getByLabel('选择 example.txt')).toHaveCount(0)
    await expect(page.locator('.analysis > header').first()).toContainText('4 B')
    await expect(button('Work')).toBeDisabled()
    if(permanent) await page.screenshot({path:test.info().outputPath('updated.png')})
    await expect(page.locator('.notice')).not.toContainText('重新扫描')
    await page.getByRole('navigation',{name:'目录路径'}).getByRole('button').first().click()
    await expect(page.getByRole('group',{name:'目录列表'})).toContainText('4 B')
    expect(await page.evaluate(()=>(window as any).scans)).toBe(1)
    expect(await page.evaluate(()=>(window as any).lastOperation)).toEqual({
      action:'recycle',ticket:permanent?'delete':'bin',token:'t',...(permanent?{permanent}: {})
    })
  })
}

test('cleanup uses native counters and measures free space independently of deleted bytes', async ({page})=>{
  await bootUnlocked(page,{settings:{disk_enabled:'true'}},'/notes')
  await page.setViewportSize({width:1040,height:690})
  await page.evaluate(async ()=>{
    const path='/e2e/mocks/backend.ts'
    const backend=(await import(/* @vite-ignore */ path)).getBackend()
    const invoke=backend.invoke.bind(backend)
    const gb=1024**3
    const snap={at:Date.now(),total:500*gb,free:23*gb,folders:{},caches:{},wsl:{},files:[],skipped:0}
    let finished=false
    backend.invoke=async(command:string,args:any)=>{
      if(command!=='disk_action')return invoke(command,args)
      const request=args.request
      switch(request.action){
        case 'history':return []
        case 'drives':return {'C:\\':[snap.total,snap.free+(finished?7*gb:0)]}
        case 'scan':return {token:'live',history:[snap],root:{children:[],count:1200,direct:0,total:0},large:[],
          items:Array.from({length:1200},(_,i)=>({path:'C:\\Temp\\'+i+'.tmp',bytes:gb/128,kind:i<600?'Rust 增量缓存':'临时文件'}))}
        case 'distros':return {}
        case 'files':
          if(request.token!=='updated') throw Error('unexpected index')
          return [['C:\\kept.log',128,false]]
        case 'cleanupProgress':
          if(request.token!=='live') throw Error('unexpected token')
          return {index:800,processed:800,bytes:800*gb/128}
        case 'clean':return await new Promise(resolve=>{
          (window as any).completeCleanup=()=>{
            finished=true
            resolve({removed:1200,skipped:0,bytes:1200*gb/128,token:'updated',failures:[],items:[],retryIndices:[],large:[],
              root:{children:[{id:1,name:'Documents',count:3,bytes:gb}],count:3,direct:0,total:gb}})

          }
        })
        default:throw Error('Unexpected action '+request.action)
      }
    }
  })
  const click=(name:string)=>page.getByRole('button',{name,exact:true}).click()
  await page.getByRole('link',{name:'磁盘空间'}).click()
  await click('开始扫描')
  await page.getByLabel('选择类别 Rust 增量缓存').check()
  await click('立即清理')
  await click('永久删除')
  const progress=page.getByRole('progressbar',{name:'清理进度'})
  await expect(progress).toHaveAttribute('aria-valuenow','800')
  await expect(page.getByText('正在清理临时文件')).toBeVisible()
  await expect(page.getByText('已清理 6.25 GiB')).toBeVisible()
  await expect(page.getByRole('button',{name:'空间管理'})).toHaveCount(0)
  await expectCenteredStage(page)
  await page.screenshot({path:test.info().outputPath('running.png')})
  await page.evaluate(()=>(window as any).completeCleanup())
  await expect(page.getByText('7.00 GiB',{exact:true})).toBeVisible()
  await expect(page.getByText(/已删除 1200 个文件/)).toContainText('9.38 GiB')
  await expect(page.getByRole('button',{name:'返回列表'})).toBeInViewport({ratio:1})
  await page.locator('.disk-page .stage.done').evaluate(async el=>{
    await Promise.all(el.getAnimations({subtree:true}).map(a=>a.finished))
  })
  await expectCenteredStage(page)
  await page.screenshot({path:test.info().outputPath('done.png')})
  await click('查看目录')
  await expect(page.getByText('kept.log',{exact:true})).toBeVisible()
  await expect(page.getByRole('button',{name:'重新扫描'})).toHaveCount(0)
  await page.screenshot({path:test.info().outputPath('managed.png')})
})

test('scan counts, cancellation and failed cleanup do not leave stale results',async({page})=>{
  await bootUnlocked(page,{settings:{disk_enabled:'true'}},'/notes')
  await page.setViewportSize({width:1040,height:690})
  await page.evaluate(async()=>{
    const path='/e2e/mocks/backend.ts'
    const backend=(await import(/* @vite-ignore */ path)).getBackend()
    const invoke=backend.invoke.bind(backend)
    const snap={at:Date.now(),total:500e9,free:50e9,folders:{},files:[],caches:{},wsl:{},skipped:0}
    const item={path:'C:\\Temp\\busy.tmp',kind:'临时文件',bytes:1048576}
    let scans=0
    let stop:()=>void
    backend.invoke=async(command:string,args:any)=>{
      if(command!=='disk_action')return invoke(command,args)
      switch(args.request.action){
        case 'drives':return {'C:\\':[snap.total,snap.free]}
        case 'history':return scans>1?[snap]:[]
        case 'progress':return {count:362496,totals:{'临时文件':2**30,'Rust 依赖中间文件':2**31},folders:3,guest:'Ubuntu'}
        case 'scan':
          if(++scans===1)await new Promise<void>((_,reject)=>{stop=()=>reject(new Error('扫描已取消'))})
          return {token:'session'+scans,items:[item],history:[snap],root:{children:[],count:1,total:item.bytes,direct:item.bytes},large:[]}
        case 'cancel':stop();return null
        case 'clean':return {root:{children:[],count:1,total:item.bytes,direct:item.bytes},large:[],removed:0,skipped:1,bytes:0,failures:[{path:item.path,reason:'文件正在使用'}],items:[item],retryIndices:[0],token:'retry'}
        default:throw Error('Unexpected action '+args.request.action)
      }
    }
  })
  const enter=()=>page.getByRole('link',{name:'磁盘空间'}).click()
  const click=(name:string)=>page.getByRole('button',{name,exact:true}).click()
  const hero=page.locator('.disk-page .cleanup-hero')
  const failed=page.getByText('文件正在使用')
  await enter()
  await expect(hero).toContainText('可用空间')
  await page.screenshot({path:test.info().outputPath('initial.png')})
  await click('开始扫描')
  const scan=page.getByRole('progressbar',{name:'扫描进度'})
  await expect(scan).toHaveAttribute('aria-valuetext','已检查 362496 项')
  await expect(scan).toContainText('3.00 GiB')
  await expect(page.getByLabel('任务进度')).toContainText('3 个目录')
  await expect(page.getByLabel('任务进度')).toContainText('Ubuntu')
  await expect(scan).not.toHaveAttribute('aria-valuenow',/.+/)
  for (const [width,height] of [[800,600],[1280,720],[1440,900],[1040,690]]) {
    await page.setViewportSize({width,height})
    await expectCenteredStage(page)
    await expect(page.getByRole('button',{name:'取消扫描'})).toBeInViewport({ratio:1})
    await expect.poll(()=>page.getByLabel('任务进度').evaluate(el=>el.scrollHeight-el.clientHeight)).toBe(0)
    await page.screenshot({path:test.info().outputPath('scanning-'+width+'.png')})
  }
  await click('取消扫描')
  await expect(scan).toHaveCount(0)
  await click('关闭提示')
  for(const leave of [false,true]){
    await click(leave?'刷新结果':'开始扫描')
    await click('立即清理')
    await click('永久删除')
    await expect(failed).toBeVisible()
    if(leave){
      await page.getByRole('link',{name:/笔记/}).first().click()
      await enter()
    }else await click('返回列表')
    await expect(hero).toContainText('可清理文件 · 1 项')
    await expect(failed).toHaveCount(0)
    await expect(page.getByRole('button',{name:'重试失败项'})).toHaveCount(0)
    await expect(page.getByRole('button',{name:'立即清理'})).toBeDisabled()
  }
  await page.screenshot({path:test.info().outputPath('returned.png')})
})

test('space management resumes a valid native index without scanning',async({page})=>{
  await bootUnlocked(page,{settings:{disk_enabled:'true'}},'/notes')
  await page.evaluate(async()=>{
    const path='/e2e/mocks/backend.ts'
    const backend=(await import(/* @vite-ignore */ path)).getBackend()
    const invoke=backend.invoke.bind(backend)
    const snap={at:Date.now(),total:500e9,free:50e9,folders:{},files:[],caches:{},wsl:{},skipped:0}
    backend.invoke=async(command:string,args:any)=>{
      if(command!=='disk_action')return invoke(command,args)
      switch(args.request.action){
        case 'drives':return {'C:\\':[snap.total,snap.free]}
        case 'history':return {token:'resumed',directoryOnly:true,history:[snap],items:[],
          root:{children:[],count:1,total:128,direct:128},large:[],caches:{}}
        case 'distros':return {}
        case 'files':if(args.request.token==='resumed')return [['C:\\notes.log',128,false]]
      }
      throw Error('Unexpected action '+args.request.action)
    }
  })
  await page.getByRole('link',{name:'磁盘空间'}).click()
  await page.getByRole('button',{name:'空间管理'}).click()
  await expect(page.getByText('notes.log',{exact:true})).toBeVisible()
  await expect(page.getByRole('button',{name:/重新扫描|开始扫描/})).toHaveCount(0)
})

test('partial manual deletion keeps the large file filter and retries with fresh indices',async({page})=>{
  await bootUnlocked(page,{settings:{disk_enabled:'true'}},'/notes')
  await page.evaluate(async()=>{
    const path='/e2e/mocks/backend.ts'
    const backend=(await import(/* @vite-ignore */ path)).getBackend()
    const invoke=backend.invoke.bind(backend)
    const snap={at:Date.now(),total:500e9,free:50e9,folders:{},files:[],caches:{},wsl:{},skipped:0}
    const size=2**30
    const index=(updated:boolean)=>({
      token:updated?'new':'old',items:[],caches:{},
      root:{children:[],count:updated?1:2,total:updated?size:2*size,direct:updated?size:2*size},
      large:(updated?['busy']:['gone','busy']).map(name=>['C:\\archive-'+name+'.zip',size])
    })
    backend.invoke=async(command:string,args:any)=>{
      if(command!=='disk_action')return invoke(command,args)
      const r=args.request
      switch(r.action){
        case 'drives':return {'C:\\':[snap.total,snap.free]}
        case 'history':return []
        case 'distros':return {}
        case 'files':return []
        case 'scan':return {...index(false),history:[snap]}
        case 'prepareRecycle':
          ;(window as any).prepared=r
          return {ticket:'once',rows:[{path:'archive',bytes:size,files:1}]}
        case 'recycle':return {...index(true),error:'文件正在使用',changed:true}
      }
      throw Error('Unexpected action '+r.action)
    }
  })
  const click=(name:string)=>page.getByRole('button',{name,exact:true}).click()
  await page.getByRole('link',{name:'磁盘空间'}).click()
  await click('开始扫描')
  await click('空间管理')
  await click('大文件 · 含子目录')
  await page.getByLabel('搜索大文件').fill('archive-')
  await page.getByLabel('选择 archive-gone.zip').check()
  await page.getByLabel('选择 archive-busy.zip').check()
  await click('永久删除')
  await page.getByRole('dialog').getByRole('button',{name:'永久删除'}).click()
  await expect(page.locator('.notice')).toContainText('部分项目已移除')
  await expect(page.getByLabel('搜索大文件')).toHaveValue('archive-')
  await expect(page.getByLabel('选择 archive-gone.zip')).toHaveCount(0)
  await expect(page.getByLabel('选择 archive-busy.zip')).not.toBeChecked()
  await expect(page.getByText(/匹配 1 项 · 1.00 GiB/)).toBeVisible()
  await page.getByLabel('选择 archive-busy.zip').check()
  await click('永久删除')
  await expect(page.getByRole('dialog')).toBeVisible()
  expect(await page.evaluate(()=>(window as any).prepared)).toMatchObject({token:'new',targets:[{large:0}]})
})
