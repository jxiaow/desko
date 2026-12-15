import { filterList } from '../search'
import { expect, test } from '@playwright/test'
import { bootUnlocked, e2e } from '../helpers'

test('Antigravity matches the Codex account layout and switches only the selected environment', async ({ page }) => {
  await page.setViewportSize({ width: 1040, height: 670 })
  await bootUnlocked(page, {
    settings: {
      antigravity_enabled: 'true', antigravity_quota_settings: '{"interval":0}',
      codex_enabled: 'true', codex_quota_auto_refresh_minutes: '0',
    },
    codex: { accounts: [
      { email: 'casey@example.com', plan_type: 'plus', hourly: 68, weekly: 60, current: true },
      { email: 'sam@example.com', plan_type: 'plus', hourly: 68, weekly: 76 },
    ] },
  }, '/codex')
  const geometry = () => page.locator('.content-inner:has(.hero-deck)').evaluate(el => {
    const rect = (selector: string) => document.querySelector(selector)!.getBoundingClientRect()
    const style = (selector: string) => getComputedStyle(el.querySelector(selector)!)
    return {
      actions: Array.from(document.querySelectorAll('#workspace-page-toolbar .page-actions button'), button => {
        const { x, y, width, height } = button.getBoundingClientRect()
        return { x, y, width, height }
      }),
      searchCount: document.querySelectorAll('#workspace-page-toolbar input').length,
      hero: { left: rect('.hero-deck').left, top: rect('.hero-deck').top, padding: style('.hero-deck').padding, radius: style('.hero-deck').borderRadius, background: style('.hero-deck').backgroundColor },
      columns: style('.cx-account-head').gridTemplateColumns,
      rowHeight: rect('.cx-account-list .acc-row').height,
    }
  })
  async function capture(name: string) {
    const path = test.info().outputPath(`${name}.png`)
    await page.screenshot({ path, animations: 'disabled' })
    await test.info().attach(name, { path, contentType: 'image/png' })
  }
  await expect(page.locator('.cx-account-list .acc-row')).toHaveCount(2)
  const codex = await geometry()
  await capture('codex-account-reference')
  await page.evaluate(async () => {
    const modulePath = '/e2e/mocks/backend.ts'
    const backend = (await import(/* @vite-ignore */ modulePath)).getBackend()
    const invoke = backend.invoke.bind(backend)
    const logins: Record<string, string> = { windows: 'casey@example.com', Ubuntu: 'sam@example.com' }
    const accounts = Object.entries(logins).map(([id, email]) => ({
      id, email, deleted: false, quota: {
        updatedAt: Date.now(),
        groups: ['Gemini Models', 'Claude and GPT models'].map(name => ({ name, buckets: [
          { id: 'hourly', window: '5h', remaining: 0.68, resetTime: new Date(Date.now() + 60 * 60 * 1000).toISOString() },
          { id: 'weekly', window: 'weekly', remaining: id === 'windows' ? 0 : 0.76,
            resetTime: new Date(Date.now() + 7 * 86400 * 1000).toISOString() },
        ] })),
      },
    }))
    const records = [
      { id: '12345678-0000-0000-0000-000000000000', source: 'Windows', title: 'Windows history', project: 'C:/Code/desktop', tokens: { fresh: 80, cached: 20, output: 10, requests: 1 } },
      { id: '12345678-0000-0000-0000-000000000001', source: 'Ubuntu', title: 'WSL history', project: '/home/dev/wsl', tokens: { fresh: 10, cached: 100, output: 15, requests: 2 } },
      { id: '12345678-0000-0000-0000-000000000002', source: 'Ubuntu', title: 'WSL tools history', project: '/home/dev/tools', tokens: { fresh: 40, cached: 20, output: 5, requests: 1 } },
    ].map(row => ({ ...row, updatedAt: Math.floor(Date.now() / 1000), hasTranscript: true }))
    let quotaAttempts = 0
    let historyRequests = 0
    backend.invoke = async (command: string, args: any) => {
      if (command !== 'antigravity_action') return invoke(command, args)
      const request = args.request
      const target = request.target?.kind === 'wsl' ? request.target.distro : 'windows'
      if (request.action === 'history') {
        await (window as any).__agyHistoryGate
        const sessions = request.query ? [] : ++historyRequests > 1 ? records.slice(0, 2) : records
        return {
          sessions, usage: sessions.map(row => ({ ...row, at: row.updatedAt, model: row.project.endsWith('/tools') ? 'gemini-flash' : 'gemini-4-neon' })),
          matches: request.query === 'searchable request' ? [['Ubuntu', records[1].id]] : [], errors: [],
        }
      }
      if (request.action === 'messages') return {
        messages: [{ role: 'user', content: 'Searchable request', at: records[1].updatedAt },
          ...(historyRequests > 2 ? [{ role: 'assistant', content: 'New transcript entry', at: records[1].updatedAt }] : [])],
        next: null,
      }
      if (request.action === 'updateAccount') {
        Object.assign(accounts.find(account => account.id === request.id)!, { name: request.name, note: request.note, tags: request.tags })
        return accounts.map(account => ({ ...account }))
      }
      if (request.action === 'list') return { accounts: structuredClone(accounts), targets: { distros: ['Ubuntu', 'Stopped'], runningDistros: ['Ubuntu'] } }
      if (request.action === 'status') {
        if (target === 'Stopped') (window as any).__agyProbedStopped = true
        return { version: '1.5.28', email: logins[target], signedIn: true }
      }
      if (request.action === 'openLogin') {
        (window as any).__agyLoginTarget = target
        return { loginId: 'isolated-login' }
      }
      if (request.action === 'loginStatus') return { ready: Boolean((window as any).__agyLoginReady) }
      if (request.action === 'importLocal') {
        (window as any).__agyImportedLogin = { target, loginId: request.loginId }
        return { accounts: structuredClone(accounts), importedIds: ['Ubuntu'] }
      }
      if (request.action === 'switch') {
        if ('launch' in request) throw new Error('Switch must not request a launch')
        logins[target] = accounts.find(account => account.id === request.id)!.email
        return { email: logins[target] }
      }
      if (request.action === 'recycle' || request.action === 'restore') {
        for (const account of accounts) {
          if (request.ids.includes(account.id)) account.deleted = request.action === 'recycle'
        }
        return accounts.map(account => ({ ...account }))
      }
      if (request.action === 'importJson') {
        const row = JSON.parse(request.content)
        accounts.push({ id: 'imported', email: row.email, deleted: false, quota: { updatedAt: 0, groups: [] } })
        return { accounts: structuredClone(accounts), importedIds: ['imported'] }
      }
      if (request.action === 'quota') {
        await (window as any).__agyQuotaGate
        const account = accounts.find(account => account.id === request.id)!
        if (request.background) {
          account.quota.groups[0].buckets[0].remaining = 0.19
          return structuredClone(accounts)
        }
        if ((window as any).__agyCaptureImportedQuota) {
          ((window as any).__agyImportedQuotas ??= []).push({ id: request.id, target })
          if (request.id === 'imported') {
            account.quota = structuredClone(accounts[0].quota)
            account.quota.groups[0].buckets[0].remaining = 0.75
            account.quota.groups[1].buckets[0].remaining = 0.75
          }
          return structuredClone(accounts)
        }
        if (++quotaAttempts === 2) throw new Error('AGY 与 Google 的连接中断')
        Object.assign(account.quota, { source: 'google' })
        return structuredClone(accounts)
      }
      throw new Error('Unexpected AGY request')
    }
  })
  await page.getByRole('link', { name: 'Antigravity', exact: true }).click()
  const active = page.getByRole('region', { name: '账号预览' })
  const heading = active.getByRole('heading', { level: 2 })
  await expect(heading).toHaveText('casey@example.com')
  await expect(page.locator('.cx-account-list .acc-row')).toHaveCount(2)
  await expect(page.getByRole('button', { name: '添加账号' })).toBeEnabled()
  expect(await page.evaluate(() => Boolean((window as any).__agyProbedStopped))).toBe(false)
  expect(await geometry()).toEqual(codex)
  await expect(page.getByRole('button', { name: /启动 AGY/ })).toHaveCount(0)
  await capture('antigravity-account-aligned')
  await expect(active.getByRole('button', { name: 'WSL 发行版' })).toHaveCount(0)
  const casey = page.locator('article', { hasText: 'casey@example.com' })
  const sam = page.locator('article', { hasText: 'sam@example.com' })
  const more = casey.getByRole('button', { name: 'casey@example.com的更多操作' })
  const rowAction = casey.locator('.acc-more')
  const toolbarRefresh = page.locator('.cx-band-controls .bar-btn[aria-busy]')
  const holdQuota = () => page.evaluate(() => {
    const state = window as any
    state.__agyQuotaGate = new Promise<void>(resolve => { state.__agyReleaseQuota = resolve })
  })
  const releaseQuota = () => page.evaluate(() => (window as any).__agyReleaseQuota())
  await expect(sam.getByText('WSL', { exact: true })).toBeVisible()
  await expect(casey.getByText('当前', { exact: true })).toBeVisible()
  await expect(casey.getByText('0%', { exact: true })).toBeVisible()
  await sam.getByRole('button', { name: 'sam@example.com', exact: true }).click()
  await expect(heading).toHaveText('sam@example.com')
  await expect(active).toContainText('预览账号')
  await casey.getByRole('button', { name: 'casey@example.com', exact: true }).click()
  await holdQuota()
  await more.click()
  await page.getByRole('menuitem', { name: '刷新配额' }).click()
  await expect(rowAction).toHaveAttribute('aria-busy', 'true')
  await expect(rowAction.locator('.quota-refresh-icon')).toHaveCSS('animation-duration', '0.65s')
  await expect(rowAction.locator('.quota-refresh-icon')).toHaveAttribute('data-icon', 'spinner')
  const centerDrift = await rowAction.locator('.quota-refresh-icon').evaluate(icon => {
    const animation = icon.getAnimations()[0]
    animation.pause()
    const centers = [0, 100, 200, 300, 400, 500, 600].map(time => {
      animation.currentTime = time
      const box = icon.getBoundingClientRect()
      return [box.left + box.width / 2, box.top + box.height / 2]
    })
    animation.play()
    return Math.max(...centers.map(([x, y]) => Math.hypot(x - centers[0][0], y - centers[0][1])))
  })
  expect(centerDrift).toBeLessThan(0.5)
  await expect(toolbarRefresh).toHaveAttribute('aria-busy', 'false')
  await expect(page.locator('.agy-page .switch-line')).toHaveCount(0)
  await expect(casey.getByText('0%', { exact: true })).toBeVisible()
  await releaseQuota()
  await expect(active.getByText('Google 备用接口')).toBeVisible()
  await expect(more).toBeEnabled()

  await page.emulateMedia({ reducedMotion: 'reduce' })
  await holdQuota()
  await more.click()
  await page.getByRole('menuitem', { name: '刷新配额' }).click()
  await expect(rowAction).toHaveAttribute('aria-busy', 'true')
  await expect(rowAction.locator('.quota-refresh-icon')).toHaveCSS('animation-name', 'none')
  await releaseQuota()
  await expect(page.locator('.agy-page > [role="alert"]')).toContainText('AGY 与 Google 的连接中断')
  await expect(more).toBeEnabled()
  await expect(casey.getByText('0%', { exact: true })).toBeVisible()
  await page.emulateMedia({ reducedMotion: 'no-preference' })

  await toolbarRefresh.click()
  await expect(toolbarRefresh).toHaveText('正在刷新')
  await expect(toolbarRefresh.locator('.quota-refresh-icon')).toHaveCSS('animation-duration', '0.65s')
  await expect(toolbarRefresh).toHaveText('刷新配额')

  await page.getByRole('button', { name: '选择', exact: true }).click()
  await casey.getByRole('button', { name: '选择 casey@example.com' }).click()
  const dockRefresh = page.locator('.batch-dock .dock-btn[aria-busy]')
  await holdQuota()
  await dockRefresh.click()
  await expect(dockRefresh).toHaveText('正在刷新')
  await expect(dockRefresh.locator('.quota-refresh-icon')).toHaveCSS('animation-duration', '0.65s')
  await expect(rowAction).toHaveAttribute('aria-busy', 'false')
  await releaseQuota()
  await expect(dockRefresh).toBeEnabled()
  await page.locator('.batch-dock').getByRole('button', { name: '完成', exact: true }).click()

  await more.click()
  await page.getByRole('menuitem', { name: '在 WSL 中使用' }).click()
  const wsl = page.getByRole('dialog', { name: '在 WSL 中使用' })
  const distro = wsl.getByRole('button', { name: 'WSL 发行版' })
  await expect(distro).toHaveText('Ubuntu')
  await distro.click()
  await expect(page.getByRole('menuitemradio', { name: 'Ubuntu', exact: true, checked: true })).toBeFocused()
  await capture('antigravity-wsl-menu')
  await page.keyboard.press('Escape')
  await expect(page.getByRole('menuitemradio')).toHaveCount(0)
  await expect(distro).toBeFocused()
  await expect(wsl).toBeVisible()
  await expect(wsl).toContainText('自动退出所选发行版当前用户的 AGY 进程')
  await wsl.getByRole('button', { name: '应用到 WSL' }).click()
  await expect(casey.getByText('WSL', { exact: true })).toBeVisible()
  await expect(casey.getByText('当前', { exact: true })).toBeVisible()
  await expect(sam.getByText('WSL', { exact: true })).toHaveCount(0)

  await sam.getByRole('button', { name: '切换账号', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '切换账号' })
  await expect(dialog.getByRole('button', { name: 'WSL 发行版' })).toHaveCount(0)
  await expect(dialog).toContainText('自动结束当前 Windows 登录会话中的 AGY 进程')
  await expect(dialog.getByText(/启动/)).toHaveCount(0)
  await dialog.getByRole('button', { name: '切换', exact: true }).click()
  await expect(heading).toHaveText('sam@example.com')
  await expect(sam.getByText('当前', { exact: true })).toBeVisible()
  await expect(casey.getByText('WSL', { exact: true })).toBeVisible()
  expect(await e2e.count(page, 'switch_codex_account')).toBe(0)

  await more.click()
  await page.getByRole('menuitem', { name: '名称与备注' }).click()
  const edit = page.getByRole('dialog', { name: '名称与备注' })
  await edit.getByLabel('名称', { exact: true }).fill('研发账号')
  await edit.getByLabel('备注').fill('日常使用')
  await edit.getByLabel('标签（逗号分隔）').fill('研发')
  await edit.getByRole('button', { name: '保存' }).click()
  await expect(casey.getByText('日常使用')).toBeVisible()

  await casey.getByRole('button', { name: 'casey@example.com', exact: true }).click()
  await expect(active.locator('.cx-hero-quota .q-reset-at').first()).toContainText(/\d{2}:\d{2} 重置/)
  await active.getByRole('button', { name: '模型组配额' }).click()
  await expect(active.getByRole('heading', { name: 'Gemini Models' })).toBeVisible()
  const expanded = active.locator('#agy-quota-details')
  await expect(expanded.locator('time')).toHaveCount(4)
  for (const width of [1040, 800, 390]) {
    await page.setViewportSize({ width, height: 670 })
    const timesFit = await expanded.locator('.q').evaluateAll(cards => cards.every(card => {
      const bounds = card.getBoundingClientRect()
      const rects = [...card.querySelectorAll('.q-reset-at, .q-reset-relative')].map(node => node.getBoundingClientRect())
      return rects.every(rect => rect.left >= bounds.left - 1 && rect.right <= bounds.right + 1 && rect.bottom <= bounds.bottom + 1)
        && rects[0].bottom <= rects[1].top + 1
    }))
    expect(timesFit).toBe(true)
  }
  await page.setViewportSize({ width: 1040, height: 670 })
  await capture('antigravity-quota-details')
  await expect(active.locator('.cx-hero-quota .q-reset-at').first()).toContainText(/\d{2}:\d{2} 重置/)
  await active.getByRole('button', { name: '模型组配额' }).click()

  for (const width of [1440, 768, 390]) {
    await page.setViewportSize({ width, height: 900 })
    await expect(active).toBeVisible()
    const overflow = await page.locator('.agy-page').evaluate(element => element.scrollWidth - element.clientWidth)
    expect(overflow).toBeLessThanOrEqual(1)
    if (width === 390) {
      await expect(page.locator('.cx-account-head')).toBeHidden()
      await expect(casey.locator('.acc-main')).toHaveCSS('grid-area', 'identity')
      await expect(casey.locator('.acc-quota')).toHaveCSS('grid-area', 'quota')
      await expect(casey.getByRole('button', { name: 'casey@example.com', exact: true })).toBeVisible()
    }
    await capture(`antigravity-${width}`)
  }

  await page.setViewportSize({ width: 1040, height: 670 })
  await page.getByRole('button', { name: '添加账号', exact: true }).click()
  const add = page.getByRole('dialog', { name: '添加 Antigravity 账号' })
  await expect(add).toHaveCSS('height', '360px')
  await expect(add.getByRole('tab', { name: '本机登录' })).toHaveAttribute('aria-selected', 'true')
  const runtime = add.getByRole('button', { name: '读取登录的环境' })
  await runtime.click()
  await page.getByRole('menuitemradio', { name: 'WSL · Ubuntu', exact: true }).click()
  await expect(runtime).toHaveText('WSL · Ubuntu')
  await add.getByRole('button', { name: '授权新账号' }).click()
  await expect.poll(() => page.evaluate(() => (window as any).__agyLoginTarget)).toBe('Ubuntu')
  await expect(add.getByRole('status')).toHaveText('等待浏览器授权…')
  expect(await page.evaluate(() => (window as any).__agyImportedLogin)).toBeUndefined()
  await page.evaluate(() => {
    const state = window as any
    state.__agyCaptureImportedQuota = true
    state.__agyLoginReady = true
  })
  await expect.poll(() => page.evaluate(() => (window as any).__agyImportedLogin)).toEqual({ target: 'Ubuntu', loginId: 'isolated-login' })
  await expect(add).toBeHidden()
  await expect.poll(() => page.evaluate(() => (window as any).__agyImportedQuotas)).toEqual([{ id: 'Ubuntu', target: 'Ubuntu' }])
  await page.getByRole('button', { name: '添加账号', exact: true }).click()
  await add.getByRole('tab', { name: '导入凭据' }).click()
  await add.getByLabel('账号 JSON').fill('{"email":"extra@example.com"}')
  await add.getByRole('button', { name: '导入账号' }).click()
  await expect(page.locator('article', { hasText: 'extra@example.com' })).toContainText('75%')
  await expect.poll(() => page.evaluate(() => (window as any).__agyImportedQuotas)).toEqual([
    { id: 'Ubuntu', target: 'Ubuntu' }, { id: 'imported', target: 'windows' },
  ])
  await page.evaluate(() => { (window as any).__agyCaptureImportedQuota = false })
  await expect(add).toHaveCount(0)
  await filterList(page, 'example.com')
  await page.getByRole('button', { name: '选择', exact: true }).click()
  await page.getByRole('button', { name: '全选筛选结果' }).click()
  await expect(page.getByText('已选 3 条')).toBeVisible()
  await page.getByRole('button', { name: '导出所选 JSON' }).click()
  const exportDialog = page.getByRole('dialog', { name: '导出账号' })
  await expect(exportDialog).toContainText('3 个账号')
  await exportDialog.getByRole('button', { name: '取消' }).click()
  await page.getByRole('button', { name: '删除选中', exact: true }).click()
  await page.getByRole('dialog', { name: '移入回收站' }).getByRole('button', { name: '移入回收站' }).click()
  await expect(page.getByText('还没有 Antigravity 账号')).toBeVisible()
  await page.getByRole('button', { name: '回收站', exact: true }).click()
  await page.getByRole('button', { name: '选择', exact: true }).click()
  await page.getByRole('button', { name: '全选', exact: true }).click()
  await page.getByRole('button', { name: '恢复选中' }).click()
  await expect(page.getByText('回收站是空的')).toBeVisible()
  await page.getByRole('button', { name: '账号', exact: true }).click()
  await expect(page.locator('.agy-page .cx-account-list article')).toHaveCount(3)

  await page.evaluate(() => {
    const state = window as any
    state.__agyHistoryGate = new Promise<void>(resolve => { state.__agyReleaseHistory = resolve })
  })
  await page.getByRole('button', { name: '会话', exact: true }).click()
  await expect(page.getByRole('status', { name: '正在读取会话' }).locator('.skeleton-project')).toHaveCount(3)
  await page.getByRole('button', { name: '用量', exact: true }).click()
  const usageSkeleton = page.getByRole('status', { name: '正在统计用量' })
  await expect(usageSkeleton.locator('.skeleton-summary')).toBeVisible()
  await expect(usageSkeleton.locator('.skeleton-chart')).toBeVisible()
  await page.getByRole('button', { name: '会话', exact: true }).click()
  await page.evaluate(() => (window as any).__agyReleaseHistory())
  const windowsSession = page.getByRole('button', { name: /Windows history/ })
  await expect(windowsSession).toBeVisible()
  await expect(windowsSession.locator('.session-list-title')).toHaveCSS('font-size', '13px')
  await expect(windowsSession.locator('.session-list-token')).toHaveText('110 Token')
  const sessionSource = page.getByRole('button', { name: '会话环境' })
  const sessionProject = page.getByRole('button', { name: '项目目录' })
  for (const width of [800, 1040]) {
    await page.setViewportSize({ width, height: 670 })
    await expect.poll(async () => {
      const [environment, directory] = await Promise.all([sessionSource.boundingBox(), sessionProject.boundingBox()])
      return environment !== null && directory !== null
        && directory.y === environment.y
        && Math.abs(directory.width - environment.width) < 1
        && directory.x >= environment.x + environment.width
    }).toBe(true)
  }
  await capture('antigravity-session-environment')
  await sessionSource.click()
  await page.getByRole('menuitemradio', { name: 'WSL · Ubuntu', exact: true }).click()
  await sessionProject.click()
  await page.getByRole('menuitemradio', { name: 'wsl', exact: true }).click()
  await expect(page.getByRole('button', { name: /Windows history|WSL tools history/ })).toHaveCount(0)
  await sessionSource.click()
  await page.getByRole('menuitemradio', { name: '全部环境', exact: true }).click()
  await expect(sessionProject).toHaveText('全部目录')
  await filterList(page, 'Searchable request', '会话正文')
  await expect(page.getByRole('button', { name: /Windows history/ })).toHaveCount(0)
  await page.getByRole('button', { name: /WSL history/ }).click()
  await expect(page.getByRole('region', { name: '会话详情' })).toContainText('Searchable request')
  await filterList(page, '')
  await expect(windowsSession).toBeVisible()
  await page.mouse.move(5, 5)
  await capture('antigravity-session-list')
  await page.getByRole('button', { name: '用量', exact: true }).click()
  const usage = page.getByRole('region', { name: '用量汇总' })
  const environment = usage.getByRole('button', { name: '用量环境' })
  const directory = usage.getByRole('button', { name: '用量目录' })
  const environmentBox = (await environment.boundingBox())!
  const directoryBox = (await directory.boundingBox())!
  expect(directoryBox).toMatchObject({ x: environmentBox.x, width: environmentBox.width })
  expect(directoryBox.y).toBeGreaterThanOrEqual(environmentBox.y + environmentBox.height)
  await capture('antigravity-usage-filter-column')
  await expect(usage).toContainText('300')
  await expect(directory).toBeDisabled()
  await environment.click()
  await page.getByRole('menuitemradio', { name: 'Windows 原生', exact: true }).click()
  await directory.click()
  await expect(page.getByRole('menuitemradio')).toHaveText(['全部目录', 'C:/Code/desktop'])
  await page.getByRole('menuitemradio', { name: 'C:/Code/desktop', exact: true }).click()
  await expect(usage).toContainText('110')
  await environment.click()
  await page.getByRole('menuitemradio', { name: 'WSL · Ubuntu', exact: true }).click()
  await expect(directory).toHaveText('全部目录')
  await expect(usage).toContainText('190')
  await directory.click()
  await page.getByRole('menuitemradio', { name: '/home/dev/tools', exact: true }).click()
  await expect(usage).toContainText('65')
  await expect(page.getByRole('button', { name: /gemini-4-neon/ })).toHaveCount(0)
  await page.getByRole('button', { name: '重新统计' }).click()
  await expect(directory).toHaveText('全部目录')
  await directory.click()
  await expect(page.getByRole('menuitemradio')).toHaveText(['全部目录', '/home/dev/wsl'])
  await page.getByRole('menuitemradio', { name: '/home/dev/wsl', exact: true }).click()
  await expect(usage).toContainText('125')
  await page.getByRole('button', { name: '分享图片' }).click()
  const poster = page.getByRole('dialog', { name: '分享' })
  await expect(poster.getByRole('img')).toBeVisible()
  await expect(poster.locator('img')).toBeVisible({ timeout: 15_000 })
  await expect(poster.locator('#usage-share-summary')).toContainText('WSL · Ubuntu · wsl')
  await expect(poster.getByText('展示估算金额')).toHaveCount(0)
  await poster.getByRole('button', { name: '关闭' }).click()
  await page.getByRole('button', { name: /gemini-4-neon/ }).click()
  await page.getByRole('button', { name: /WSL history/ }).click()
  await expect(page.getByRole('region', { name: '会话详情' })).toContainText('Searchable request')
  await page.getByRole('button', { name: '刷新', exact: true }).click()
  await expect(page.getByRole('region', { name: '会话详情' })).toContainText('New transcript entry')
  await page.evaluate(async () => {
    const apiPath = '/src/services/api/antigravity.ts'
    const { agyAction } = await import(apiPath)
    await agyAction('quota', { id: 'windows', target: { kind: 'windows' }, background: true })
  })
  await page.getByRole('button', { name: '账号', exact: true }).click()
  await expect(page.getByRole('region', { name: '账号预览' })).toContainText('19%')

  await page.getByRole('button', { name: '设置', exact: true }).click()
  await page.locator('.settings-dialog').getByRole('button', { name: 'Antigravity', exact: true }).click()
  const threshold = page.getByRole('button', { name: 'AGY 低额度预警' })
  await threshold.click()
  await page.getByRole('menuitemradio', { name: '剩余 30%' }).click()
  await expect(threshold).toHaveText('剩余 30%')
  expect(JSON.parse((await e2e.snapshot(page)).settings.antigravity_quota_settings)).toEqual({ interval: 0, threshold: 30 })
})
