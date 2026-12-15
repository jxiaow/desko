import { expect, test } from '@playwright/test'
import { bootUnlocked } from '../helpers'

test.use({ userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/132.0.0.0' })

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
          {name:'Ubuntu',path:'D:\\Linux\\Ubuntu\\ext4.vhdx',reason:checks === 1 ? '虚拟磁盘正被占用' : null}
        ]}
        case 'compact': return { before: 5e10, after: 4e10 }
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
        case 'prepareRecycle': return {ticket:'ticket1',rows:[{path:large[3][0],files:1,bytes:400e6}]}
        case 'clean': if (args.request.token === 'once') return { removed:0,skipped:1,bytes:0,token:'retry',
          failures:[{path:'C:\\Temp\\b.tmp',reason:'文件正在使用'}],retry:[{path:'C:\\Temp\\b.tmp',kind:'临时文件',bytes:512}] }
          return { removed: 1, skipped: 0, bytes: 512 }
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
  const layout = () => page.locator('.disk-page .guide').boundingBox()
  const before = await layout()
  await choose('剩余空间提醒','低于 100 GiB')
  await page.waitForFunction(() => !!(window as any).finishReminder)
  const saving = await layout()
  const scanEnabled = await page.getByRole('button',{name:'开始扫描'}).isEnabled()
  await page.evaluate(() => (window as any).finishReminder())
  await expect(page.getByText(/剩余空间低于 100/)).toBeVisible()
  const warned = await layout()
  await choose('剩余空间提醒','关闭')
  await expect(page.getByText(/剩余空间低于 100/)).toHaveCount(0)
  expect([saving, warned, await layout()]).toEqual([before, before, before])
  expect(scanEnabled).toBe(true)
  await click('选择磁盘')
  await page.getByRole('menuitemradio').first().click()
  await click('开始扫描')
  await expect(page.getByText(/增长最多/)).toBeVisible()
  await page.screenshot({ path: test.info().outputPath("overview.png") })
  for (const [width,height] of [[800,600],[1040,670],[1280,720]]) {
    await page.setViewportSize({width,height})
    const view = page.locator('.disk-page')
    await expect.poll(() => view.evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1)
    // Let the responsive sidebar finish resizing before measuring the reminder interaction.
    await page.evaluate(async () => {
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
      await Promise.allSettled(document.getAnimations().filter(a => a instanceof CSSTransition).map(a => a.finished))
    })
    const position = await layout()
    await choose('剩余空间提醒','低于 5 GiB')
    await expect(page.getByLabel('剩余空间提醒')).toHaveText('低于 5 GiB')
    expect(await layout()).toEqual(position)
    await choose('剩余空间提醒','低于 50 GiB')
    await expect(page.getByRole('alert').filter({hasText:'模拟保存失败'})).toBeVisible()
    await expect(page.getByLabel('剩余空间提醒')).toHaveText('低于 5 GiB')
    expect(await layout()).toEqual(position)
    await choose('剩余空间提醒','低于 100 GiB')
    await expect(page.getByText(/剩余空间低于 100/)).toBeVisible()
    expect(await layout()).toEqual(position)
    await page.screenshot({ path:test.info().outputPath('limit'+width+'.png') })
    await choose('剩余空间提醒','关闭')
    await expect(page.getByLabel('剩余空间提醒')).toHaveText('关闭')
    expect(await layout()).toEqual(position)
    await page.screenshot({ path:test.info().outputPath('width'+width+'.png') })
  }
  await click('统计周期')
  await page.getByRole('menuitemradio',{name:'近 7 天'}).waitFor()
  await page.screenshot({ path:test.info().outputPath('menu.png') })
  await page.keyboard.press('End')
  await page.keyboard.press('Enter')
  await expect(page.getByLabel('统计周期')).toHaveText('近 30 天')
  await choose('剩余空间提醒','低于 100 GiB')
  await click('检查该目录')
  await click('推荐选择')
  await expect(page.getByText(/预计可达到提醒线/)).toBeVisible()
  await click('取消全选')
  await click('概览')
  await choose('剩余空间提醒','关闭')
  await click('检查该目录')
  await expect(page.getByLabel('选择类别 临时文件')).toHaveCount(0)
  await click('取消限定')
  await expect(page.getByLabel(/libdemo/)).toHaveCount(0)
  const temp = page.getByLabel('选择类别 临时文件')
  await temp.check()
  await expect(page.getByText(/已选 1 个类别 · 63 个文件/)).toBeVisible()
  await click('查看明细 临时文件')
  const folder = page.getByLabel('选择目录 C:\\Temp\\Batch\\')
  await folder.uncheck()
  await expect(page.getByText(/已选 1 个类别 · 2 个文件/)).toBeVisible()
  await folder.check()
  await click('查看明细 C:\\Temp\\Batch\\')
  await click('显示更多文件')
  await expect(page.getByRole('button',{name:'立即清理'})).toBeInViewport({ratio:1})
  await page.getByLabel('cache-0.tmp',{exact:true}).uncheck()
  await expect(page.getByText(/已选 1 个类别 · 62 个文件/)).toBeVisible()
  expect(await temp.evaluate((e:HTMLInputElement) => e.indeterminate)).toBe(true)
  await click('查看明细 临时文件')
  await click('取消全选')
  await page.getByLabel('选择类别 Rust 依赖中间文件').check()
  await expect(page.getByText(/已选 1 个类别 · 1 个文件/)).toBeVisible()
  await click('取消全选')
  await click('推荐选择')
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
  await click('概览')
  await click('对比这段时间')
  await expect(page.getByText(/C:\\Dev 变化最大/)).toBeVisible()
  await page.screenshot({path:test.info().outputPath('history.png')})
  await click('选择对比快照')
  await page.getByRole('menuitemradio').first().click()
  await click('概览')
  await page.getByRole('button',{name:/^C:\\Dev/}).click()
  await expect(page.getByRole('navigation',{name:'目录路径'})).toContainText('Dev')
  await page.getByRole('navigation',{name:'目录路径'}).getByRole('button').first().click()
  await click('最小文件大小')
  await page.getByRole('menuitemradio').first().click()
  await expect(page.getByText(/archive\.zip/)).toBeVisible()
  await page.screenshot({ path: test.info().outputPath('analysis.png') })
  await choose('最小文件大小','≥ 1.00 GiB')
  await expect(page.getByRole('button',{name:'全部 2',exact:true})).toBeVisible()
  await page.getByLabel('搜索大文件').fill('not-found')
  await expect(page.getByText(/没有匹配的文件/)).toBeVisible()
  await click('清除筛选')
  await page.getByRole('button', { name: /压缩包 ·/ }).click()
  await expect(page.getByText(/build\.pdb/)).toHaveCount(0)
  await page.getByRole('group', { name: '磁盘占用矩形树图' }).getByRole('button', { name: /Dev/ }).click()
  await expect(page.getByText(/build\.pdb/)).toBeVisible()
  await expect(page.getByText(/archive\.zip/)).toHaveCount(0)
  await page.getByRole('group', { name: '目录列表' }).getByRole('button', { name: /Tests/ }).click()
  await page.getByLabel('搜索大文件').fill('run')
  await click('概览')
  await click('空间分析')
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
  await click('空间分析')
  await expect(page.getByText(/build\.pdb/)).toHaveCount(0)
  await page.getByRole('navigation', {name: '目录路径'}).getByRole('button').first().click()
  await expect(page.getByText(/archive\.zip/)).toBeVisible()
  expect((await calls()).filter((c: any) => c.action === 'scan')).toHaveLength(1)
  await page.getByRole('group', { name: '目录列表' }).getByRole('button', { name: /Dev/ }).click()
  await click('为此目录新建规则')
  await expect(page.getByLabel('目标目录')).toHaveValue('C:\\Dev')
  await click('取消')
  await click('空间分析')
  await page.getByRole('button', {name:/^开发缓存/}).click()
  await page.locator('.disk-page').evaluate(e=>e.scrollTop=0)
  await page.screenshot({path:test.info().outputPath('projects.png')})
  await click('检查项目 9.13 GiB')
  await click('勾选当前范围')
  await expect(page.getByText(/已选 2 个类别 · 3 个文件/)).toBeVisible()
  await click('取消全选')
  await click('空间分析')
  await choose('缓存类型','Rust 增量缓存')
  await expect(page.getByText(/MoxuBuild/)).toBeVisible()
  await page.screenshot({path:test.info().outputPath('cache.png')})
  await click('检查 8.38 GiB')
  await expect(page.getByLabel(/a.tmp/)).toHaveCount(0)
  await click('取消限定')
  await click('空间分析')
  await page.getByRole('button', {name:/^WSL 虚拟磁盘/}).click()
  expect((await calls()).some((c:any) => c.action === 'wsl')).toBe(false)
  await expect(page.getByText('虚拟磁盘正被占用')).toBeVisible()
  await expect(page.getByText('压缩虚拟磁盘')).toHaveCount(0)
  await page.screenshot({path:test.info().outputPath('blocked.png')})
  await click('重新检测')
  await expect(page.getByText('压缩虚拟磁盘')).toBeVisible()
  await choose('WSL 发行版','Ubuntu')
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
  await expect(page.getByText(/Ubuntu 压缩完成/)).toBeVisible()
  expect(await calls()).toContainEqual({ action: 'compact', token: 'offline-2', distro: 'Ubuntu' })
  await expect(page.getByText('压缩虚拟磁盘')).toHaveCount(0)
  await click('读取内部空间')
  await expect(page.getByText(/总计 300 B/)).toBeVisible()
  expect(await calls()).toContainEqual({ action: 'wsl', distro: 'Ubuntu' })
  await expect(page.getByText('压缩虚拟磁盘')).toHaveCount(0)
  await click('重新检测')
  await expect(page.getByText('压缩虚拟磁盘')).toBeVisible()
  expect((await calls()).filter((c:any) => c.action === 'scan')).toHaveLength(1)
  await click('历史记录')
  await expect(page.getByText(/净变化/)).toBeVisible()
  await click('智能清理')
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
  await click('永久删除')
  await expect(page.getByText('文件正在使用')).toBeVisible()
  await click('重试失败项')
  await click('永久删除')
  expect(await calls()).toContainEqual({ action:'clean', indices:[0],token:'retry' })
  await expect(page.getByText(/已删除 1 个/)).toBeVisible()
  expect(await calls()).toContainEqual({ action: 'clean', indices: [1], token: 'once' })
  await expect(page.getByText(/请先扫描/)).toBeVisible()
  await page.locator('summary').filter({hasText:'自定义清理规则'}).click()
  await click('新建规则')
  await choose('文件类型','日志 .log')
  await page.getByLabel('规则名称').fill('构建日志')
  await page.getByLabel('目标目录').fill('C:\\Dev\\Tests')
  await page.getByLabel('包含子目录').check()
  await page.screenshot({ path: test.info().outputPath('rules.png') })
  await click('保存规则')
  await expect(page.getByText(/规则已保存/)).toBeVisible()
  await click('概览')
  await click('智能清理')
  await page.locator('summary').filter({hasText:'自定义清理规则'}).click()
  await expect(page.getByText('构建日志')).toBeVisible()
  await click('编辑')
  await page.getByLabel('未修改天数').fill('60')
  await click('保存规则')
  await expect(page.getByText(/60 天/)).toBeVisible()
  await page.getByLabel('启用', {exact:true}).uncheck()
  await click('移除')
  await click('确认移除')
  await expect(page.getByText('构建日志')).toHaveCount(0)
  expect((await calls()).filter((c: any) => c.action === 'clean')).toHaveLength(2)
})

test('ordinary drives have four tabs and no unrelated prompts', async ({page}) => {
  await bootUnlocked(page, { settings: {disk_enabled:'true'} }, '/notes')
  await page.evaluate(async () => {
    const path = '/e2e/mocks/backend.ts'
    const backend = (await import(/* @vite-ignore */ path)).getBackend()
    const invoke = backend.invoke.bind(backend)
    const now = Date.now()
    let scanned = false
    backend.invoke = async (command:string,args:any) => {
      if (command !== 'disk_action') return invoke(command,args)
      const snap = {at:now, total:500e9, free:150e9, folders:{'C:\\Users':250e9,'C:\\Windows':90e9},
        caches:scanned ? {'Node.js · C:\\Users\\test\\node_modules':800e6} : {}, wsl:{}, files:[], skipped:0}
      switch (args.request.action) {
        case 'drives': return {'C:\\':[snap.total,snap.free]}
        case 'history': return [snap]
        case 'distros': return {}
        case 'scan':
          scanned = true
          return {root:{total:340e9,count:183200,direct:0,children:[
            {id:1,name:'Users',bytes:250e9,count:120000},{id:2,name:'Windows',bytes:90e9,count:63200}
          ]},history:[snap,{...snap,at:now-86400000,
            caches:{'Node.js · C:\\Users\\test\\node_modules':200e6}}],large:[],items:[],token:'scan'}
        default: throw new Error('Unrequested action ' + args.request.action)
      }
    }
  })
  await page.getByRole('link',{name:'磁盘空间'}).click()
  const tabs = page.getByRole('navigation',{name:'磁盘空间视图'})
  await expect(tabs.getByRole('button')).toHaveText(['概览','空间分析','智能清理','历史记录'])
  await page.getByRole('button',{name:'重新扫描'}).click()
  await expect(page.getByText('未发现清理候选或大文件')).toBeVisible()
  await expect(page.locator('.disk-page')).not.toContainText(/开发缓存|WSL/)
  await tabs.getByText('空间分析').click()
  await expect(page.getByRole('group',{name:'目录列表'})).toBeVisible()
  await expect(page.locator('.disk-page')).not.toContainText(/开发缓存|WSL/)
  await page.screenshot({path:test.info().outputPath('ordinary.png')})
  await tabs.getByText('概览').click()
  await page.getByRole('button',{name:'重新扫描'}).click()
  await expect(page.getByText('对比这段时间')).toBeVisible()
  await expect(page.locator('.disk-page')).not.toContainText(/开发缓存|Node.js|WSL/)
  await tabs.getByText('空间分析').click()
  await expect(page.getByRole('button',{name:/^开发缓存/})).toBeVisible()
  await expect(page.locator('.disk-page')).not.toContainText('WSL')
  await tabs.getByText('历史记录').click()
  await expect(page.getByText(/Node\.js/)).toBeVisible()
})
