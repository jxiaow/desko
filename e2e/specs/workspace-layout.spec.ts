import { test, expect, type Page } from '@playwright/test'
import { bootUnlocked, e2e, openNoteDraft, tipButton, E2E_PASSWORD } from '../helpers'
import type { E2EConfig } from '../mocks/backend'

const seed: E2EConfig = {
  settings: Object.fromEntries(['notes', 'entries', 'files', 'mfa', 'fileshare', 'tunnel', 'bypass', 'codex'].map(id => [`${id}_enabled`, 'true'])),
  notes: [
    { title: '待办', pinned: true, content_html: '<p>发布清单 #工作</p><ul data-type="taskList"><li data-type="taskItem" data-checked="false"><label><input type="checkbox"><span></span></label><div><p>检查布局</p></div></li></ul>' },
    { title: '记录', content_html: '<p>普通记录 #生活</p>' },
    { title: '旧记录', archived: true, content_html: '<p>归档记录</p>' },
  ],
  entries: ['开发', '邮箱', '办公', '金融', '设备'].map((category, i) => ({ name: `收藏 ${i + 1}`, url: `https://example.com/${i}`, password: 'demo', category })),
  fileShortcuts: [{ name: '项目目录', path: 'C:/demo', shortcut_type: 'folder' }],
  mfaTokens: [{ issuer: 'GitHub', label: 'demo@example.com', secret: 'JBSWY3DPEHPK3PXP' }],
  codex: {
    accounts: [{ email: 'demo@e2e.dev', current: true }],
    sessions: [{ sessionId: 'layout', title: '布局验证', cwd: 'C:\\demo', projectName: 'demo', model: 'gpt-5.4', daysAgo: 0, input: 1000, output: 100 }],
  },
}

async function boot(page: Page, config: E2EConfig = seed) {
  await bootUnlocked(page, config, '/')
  await expect(page.locator('html')).toHaveAttribute('data-layout', 'workspace')
  await expect(page.locator('.workspace-main')).toBeVisible()
  await expect(page.locator('.workspace-directory')).toBeHidden()
}

const navigate = (page: Page, label: string) => page.getByRole('navigation', { name: '模块导航' }).getByRole('link', { name: label, exact: true }).click()

test('桌面默认启用宽导航，外观和侧栏状态可持久化', async ({ page, context }) => {
  await boot(page, { ...seed, settings: { ...seed.settings, theme: 'midnight', accent: 'forest', background_atmosphere: 'true' } })
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await expect(page.locator('html')).toHaveAttribute('data-accent', 'olive')
  await expect(page.locator('.workspace-directory')).toBeHidden()
  await expect(page.locator('.titlebar-outer .sidebar-toggle')).toHaveAttribute('aria-expanded', 'true')
  const expanded = (await page.locator('.workspace-main').boundingBox())!.width
  await page.getByRole('button', { name: '收起侧栏', exact: true }).click()
  await expect(page.locator('.sidebar')).toHaveCSS('width', '56px')
  await expect.poll(async () => (await page.locator('.workspace-main').boundingBox())!.width).toBeGreaterThan(expanded)
  await expect.poll(async () => (await e2e.snapshot(page)).settings.sidebar_collapsed).toBe('true')
  await tipButton(page, '设置').click()
  await page.getByRole('radio', { name: '靛', exact: true }).click()
  await expect.poll(async () => (await e2e.snapshot(page)).settings.accent).toBe('indigo')
  const saved = (await e2e.snapshot(page)).settings
  const restarted = await context.newPage()
  await boot(restarted, { ...seed, settings: saved })
  await expect(restarted.locator('html')).toHaveAttribute('data-theme', 'dark')
  await expect(restarted.locator('html')).toHaveAttribute('data-accent', 'indigo')
  await expect(restarted.locator('.app-root')).toHaveClass(/sidebar-collapsed/)
  await expect(restarted.locator('.sidebar')).toHaveCSS('width', '56px')
  await restarted.getByRole('button', { name: '展开侧栏', exact: true }).click()
  await expect(restarted.locator('.sidebar')).toHaveCSS('width', '204px')
  await restarted.close()
})

for (const width of [800, 1280]) {
  test(`${width}px 的全部现有模块可进入，目录和外层按钮不溢出`, async ({ page }) => {
    await page.setViewportSize({ width, height: 720 })
    const errors: string[] = []
    page.on('pageerror', error => errors.push(error.message))
    page.on('console', msg => { if (msg.type() === 'warning' && msg.text().includes('[Vue warn]')) errors.push(msg.text()) })
    await boot(page)
    for (const label of ['笔记', '网址收藏', '文件快捷', '验证码', '局域网传输', '内网穿透', '网络选路', 'Codex']) {
      await navigate(page, label)
      if (label === 'Codex') await expect(page.locator('.workspace-main .cx-header-tabs')).toBeVisible()
      else await expect(page.locator('.workspace-page-title')).toContainText(label)
      await expect(page.locator('.workspace-directory')).toBeHidden()
      await expect(page.locator('#workspace-directory-toggle')).toHaveCount(0)
      const overflow = await page.locator('.workspace-main').evaluate(el => el.scrollWidth > el.clientWidth)
      expect(overflow, label).toBe(false)
      if (label === '笔记') {
        // 视图页签整条搬进页头，和本页主动作同排；正文前不再另起一条 42px 工作栏。
        await expect(page.locator('#workspace-page-toolbar .notes-segments')).toBeVisible()
        await expect(page.locator('.notes-segments')).toHaveCount(1)
        const workbar = (await page.locator('.notes-segments').boundingBox())!
        expect(workbar.height).toBe(28)
        expect(workbar.width).toBeLessThanOrEqual(width - (width < 900 ? 56 : 204) - 24)
      }
      const surface = (await page.locator('.workspace-surface').boundingBox())!
      expect(width - (surface.x + surface.width), `${label} 的内容面顶到窗口右缘`).toBe(0)
    }
    for (const button of [tipButton(page, '最小化'), tipButton(page, '最大化'), tipButton(page, '关闭')]) {
      const r = await button.boundingBox()
      expect(r!.y + r!.height).toBeLessThanOrEqual(38)
      expect(r!.x + r!.width).toBeLessThanOrEqual(width)
    }
    await expect(page.locator('.titlebar .titlebar-lock')).toHaveCount(0)
    await expect(page.locator('.sidebar-foot .foot-item')).toHaveCount(2)
    await expect(page.locator('.sidebar-foot').getByRole('button', { name: '锁定', exact: true })).toBeVisible()
    const settings = (await tipButton(page, '设置').boundingBox())!
    expect(settings.y).toBeGreaterThanOrEqual(38)
    expect(settings.y + settings.height).toBeLessThanOrEqual(720)
    expect(settings.x + settings.width).toBeLessThanOrEqual(width < 900 ? 56 : 204)
    if (width < 900) {
      // 最小桌面窗回到图标轨，把宽度让给搜索和页内动作。
      await expect(page.locator('.sidebar')).toHaveCSS('width', '56px')
      await expect(page.locator('.sidebar .nav-text').first()).toBeHidden()
      await expect(page.locator('.titlebar-outer .sidebar-toggle')).toBeHidden()
      expect(parseFloat(await page.locator('.sidebar-nav .nav-item').first().evaluate((el) => getComputedStyle(el).width))).toBe(44)
    } else {
      // 展开态：204px 侧栏展示模块名称和分组。
      expect(parseFloat(await page.locator('.sidebar-nav .nav-item').first().evaluate((el) => getComputedStyle(el).width))).toBeGreaterThan(120)
      await expect(page.locator('.sidebar-group-title').first()).toBeVisible()
      await expect(page.locator('.sidebar .nav-text').first()).toBeVisible()
      await expect(page.locator('.titlebar-outer .titlebar-wordmark')).toBeVisible()
    }
    await expect(page.locator('.sidebar .sidebar-toggle')).toHaveCount(0)
    await expect(page.locator('.workspace-page-heading')).toHaveCount(0)
    expect((await page.locator('.workspace-surface').boundingBox())!.y).toBe(38)
    expect(errors).toEqual([])
  })
}

test('页级工作栏筛选小记时保留草稿，Todo 勾选与归档仍可保存', async ({ page }) => {
  await boot(page)
  const workbar = page.locator('.notes-segments')
  await workbar.getByRole('button', { name: /^置顶/ }).click()
  await expect(page.locator('.memo')).toHaveCount(1)
  await page.locator('.memo').press('Enter')
  await page.locator('.fs-view input[type=checkbox]').check()
  await expect.poll(async () => (await e2e.snapshot(page)).notes[0].content_html).toContain('data-checked="true"')
  const editor = (await openNoteDraft(page)).locator('.ProseMirror')
  await editor.fill('布局预览草稿')
  await workbar.getByRole('button', { name: /^全部/ }).click()
  await expect(editor).toHaveText('布局预览草稿')
  await editor.press('Control+Enter')
  await expect.poll(async () => (await e2e.snapshot(page)).notes.length).toBe(4)
  await expect(page.locator('.memo')).toHaveCount(3)
  await workbar.getByRole('button', { name: /^归档/ }).click()
  await expect(page.getByRole('region', { name: '新建笔记' })).toHaveCount(0)
  await expect(page.locator('.memo')).toHaveCount(1)
})

test('收藏分类在页级工作栏可选，搜索与详情仍可操作', async ({ page }) => {
  await boot(page)
  await navigate(page, '网址收藏')
  const category = page.getByRole('button', { name: '收藏分类', exact: true })
  await category.press('Enter')
  await page.getByRole('menuitemradio', { name: /^设备/ }).click()
  await expect(category).toContainText('设备')
  await expect(page.locator('.entry-card')).toHaveCount(1)
  await expect(page.locator('.entry-card')).toContainText('收藏 5')
  await page.locator('.entry-card').click()
  const detail = page.getByRole('region', { name: '条目详情：收藏 5' })
  await expect(detail).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(detail).toHaveCount(0)
  await category.click()
  await page.getByRole('menuitemradio', { name: /^全部/ }).click()
  await expect(page.locator('.entry-card')).toHaveCount(5)
  await page.keyboard.press('Control+k')
  await expect(page.getByPlaceholder('搜索标题、网址、用户名')).toBeFocused()
  await page.keyboard.insertText('收藏 2')
  await expect(page.locator('.entry-card')).toHaveCount(1)
  await page.locator('.entry-card').focus()
  await page.keyboard.press('c')
  await expect(page.locator('.toast')).toBeVisible()
  const viewport = page.viewportSize()!
  await expect.poll(async () => {
    const toast = (await page.locator('.toast').boundingBox())!
    return [Math.round(viewport.width - toast.x - toast.width), Math.round(viewport.height - toast.y - toast.height)]
  }).toEqual([16, 16])
})

test('Codex 横向页签切换会话、用量、回收站，保留模型明细和手动刷新', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 })
  await boot(page)
  await navigate(page, 'Codex')
  const views = page.getByRole('navigation', { name: 'Codex 视图' })
  await views.getByRole('button', { name: '会话', exact: true }).click()
  const session = page.locator('.sess-row')
  await expect(session).toHaveAttribute('aria-expanded', 'true')
  await session.click()
  await expect(session).toHaveAttribute('aria-expanded', 'false')
  await session.click()
  await expect(session).toHaveAttribute('aria-expanded', 'true')
  await views.getByRole('button', { name: '用量', exact: true }).click()
  await expect(page.getByRole('region', { name: '今日用量', exact: true })).toBeVisible()
  await page.locator('.usg-model-row[data-model="gpt-5.4"]').click()
  await expect(page.getByRole('region', { name: 'gpt-5.4 会话用量', exact: true })).toContainText('布局验证')
  const before = await e2e.count(page, 'codex_query_session_usage')
  await page.locator('.cx-band-controls .cx-refresh').click()
  await expect.poll(() => e2e.count(page, 'codex_query_session_usage')).toBeGreaterThan(before)
  await views.getByRole('button', { name: '回收站', exact: true }).click()
  await expect(views.getByRole('button', { name: '回收站', exact: true })).toHaveAttribute('aria-pressed', 'true')
  await views.getByRole('button', { name: '账号', exact: true }).click()
  await expect(views.getByRole('button', { name: '账号', exact: true })).toHaveAttribute('aria-pressed', 'true')
  await expect(page.locator('.workspace-directory')).toBeHidden()
  await expect(views).toBeVisible()
  expect((await views.boundingBox())!.width).toBeGreaterThan((await views.boundingBox())!.height)
})

test('800px 最小桌面窗自动使用图标轨，页级筛选不挤压布局', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 })
  await boot(page)
  await expect(page.locator('.workspace-directory')).toBeHidden()
  // 800 窗：图标轨 56，内容面通栏（浮片退役，四周不留窗框内距）= 744。
  expect((await page.locator('.workspace-surface').boundingBox())!.width).toBe(744)
  await expect(page.locator('.sidebar')).toHaveCSS('width', '56px')
  await expect(page.locator('.titlebar-outer .sidebar-toggle')).toBeHidden()
  await navigate(page, '网址收藏')
  const category = page.getByRole('button', { name: '收藏分类', exact: true })
  await expect(category).toBeVisible()
  const cards = page.locator('.entry-card')
  await expect(cards).toHaveCount(5)
  const first = (await cards.first().boundingBox())!
  const second = (await cards.nth(1).boundingBox())!
  expect(second.x).toBe(first.x)
  expect(second.y).toBeGreaterThan(first.y)
  await category.click()
  await page.getByRole('menuitemradio', { name: /^设备/ }).click()
  await expect(cards).toHaveCount(1)
  await navigate(page, 'Codex')
  expect((await page.locator('.workspace-surface').boundingBox())!.width).toBe(744)
})

test('收藏双栏在宽窄窗切换及侧栏收起后保持在工作区内', async ({ page }) => {
  await boot(page)
  await navigate(page, '网址收藏')
  await page.locator('.entry-card').first().click()
  const pane = page.locator('.entries-detail-pane')
  const list = page.locator('.entries-list-pane')
  const toolbar = page.locator('#workspace-page-toolbar')
  for (const [width, height] of [[1280, 720], [800, 600], [1440, 900]]) {
    await page.setViewportSize({ width, height })
    await expect(pane).toBeVisible()
    await expect(list).toHaveCSS('width', width === 800 ? '220px' : '280px')
    const [left, right] = await Promise.all([list.boundingBox(), pane.boundingBox()])
    expect(left!.x + left!.width).toBeLessThanOrEqual(right!.x + 1)
    expect(right!.x + right!.width).toBeLessThanOrEqual(width)
    expect(await toolbar.evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1)
  }
  const collapse = page.getByRole('button', { name: '收起侧栏', exact: true })
  await expect(page.locator('.sidebar')).toHaveCSS('width', '204px')
  const before = (await list.boundingBox())!.x
  await collapse.click()
  await expect.poll(async () => (await list.boundingBox())!.x).toBeLessThan(before)
  await expect(pane).toBeVisible()
  await expect(page.locator('.workspace-directory')).toBeHidden()
})

for (const theme of ['paper', 'ink']) {
  test(`${theme} 下目录收起时外壳和工作区保持各自表面`, async ({ page }) => {
    await boot(page, { ...seed, settings: { ...seed.settings, theme, accent: 'plum', background_atmosphere: 'true' } })
    // 比较稳态材质，不采样切换强调色时的过渡帧。
    await page.addStyleTag({ content: 'html.theme-anim,html.theme-anim *{transition:none!important}' })
    const background = (selector: string) => page.locator(selector).evaluate(el => {
      const cs = getComputedStyle(el)
      return { image: cs.backgroundImage, color: cs.backgroundColor }
    })
    await expect(page.locator('.workspace-directory')).toBeHidden()
    // 外壳与工作区的表面由主题令牌控制。
    const workspace = await background('.app-root')
    expect(workspace.image).toMatch(/gradient/)
    const sheet = await background('.workspace-surface')
    const selectedRow = page.locator('.memo.note-current')
    await expect(selectedRow).toBeVisible()
    const card = await background('.memo.note-current')
    const selection = await selectedRow.evaluate(element => {
      const probe = document.createElement('span')
      probe.style.background = 'var(--workspace-list-selected)'
      element.append(probe)
      const color = getComputedStyle(probe).backgroundColor
      probe.remove()
      return color
    })
    expect(sheet.image).toBe('none')
    expect(sheet.color).not.toBe('rgba(0, 0, 0, 0)')
    expect(card.image).toBe('none')
    expect(card.color).toBe(selection)
    const band = await background('#workspace-page-toolbar .page-bar')
    expect(band.image).toBe('none')
    expect(band.color).toBe('rgba(0, 0, 0, 0)')
    await tipButton(page, '设置').click()
    const dialog = page.locator('.settings-dialog')
    await dialog.getByRole('radio', { name: '橙', exact: true }).click()
    await expect(page.locator('html')).toHaveAttribute('data-accent', 'clay')
    await expect(page.locator('html')).not.toHaveClass(/theme-anim/)
    expect(await background('.app-root')).toEqual(workspace)
    expect(await background('.workspace-surface')).toEqual(sheet)
    await expect(dialog.getByRole('switch', { name: '背景氛围' })).toHaveCount(0)
    await page.keyboard.press('Escape')
    await page.locator('.notes-segments').getByRole('button', { name: /^置顶/ }).click()
    await expect(page.locator('.memo')).toHaveCount(1)
  })
}

test('外观双卡和十二色单选保持独立选择', async ({ page }) => {
  await boot(page, { ...seed, settings: { ...seed.settings, theme: 'paper', accent: 'celadon', background_atmosphere: 'true' } })
  await tipButton(page, '设置').click()
  const dialog = page.locator('.settings-dialog')
  const light = dialog.getByRole('button', { name: '瓷白浅色' })
  await expect(dialog.getByRole('radio')).toHaveCount(12)
  for (const [name, id] of [['橙', 'clay'], ['玫瑰', 'rose'], ['琥珀', 'amber'], ['靛', 'indigo'], ['砖红', 'brick'], ['橄榄', 'olive'], ['青', 'teal'], ['砂', 'sand']]) {
    const accent = dialog.getByRole('radio', { name, exact: true })
    await accent.click()
    await expect(accent).toBeChecked()
    await expect(light).toHaveAttribute('aria-pressed', 'true')
    await expect.poll(async () => (await e2e.snapshot(page)).settings.accent).toBe(id)
  }
  await expect(dialog.getByRole('switch', { name: '背景氛围' })).toHaveCount(0)
})

test('外层设置、主题、窗口按钮和锁定恢复均可操作', async ({ page }) => {
  await boot(page)
  await tipButton(page, '设置').click()
  await expect(page.locator('.settings-dialog')).toBeVisible()
  await page.getByRole('button', { name: '曜石深色', exact: true }).click()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await page.keyboard.press('Escape')
  await expect(page.locator('.settings-dialog')).toHaveCount(0)
  await tipButton(page, '最大化').click()
  await expect.poll(() => e2e.count(page, 'window:toggleMaximize')).toBe(1)
  await tipButton(page, '还原').click()
  await tipButton(page, '最小化').click()
  await expect.poll(() => e2e.count(page, 'window:minimize')).toBe(1)
  await e2e.emitEvent(page, 'window-focus', false)
  await e2e.emitEvent(page, 'window-focus', true)
  await tipButton(page, '关闭').click()
  await expect.poll(() => e2e.count(page, 'window:close')).toBe(1)
  await e2e.emitEvent(page, 'window-focus', false)
  await e2e.emitEvent(page, 'window-focus', true)
  await page.locator('.sidebar-foot').getByRole('button', { name: '锁定', exact: true }).click()
  await expect(page.locator('.unlock-input')).toBeVisible()
  await expect(page.getByRole('button', { name: '锁定', exact: true })).toHaveCount(0)
  await expect(page.locator('#workspace-directory-content')).toHaveCount(0)
  await page.locator('.unlock-input').fill(E2E_PASSWORD)
  await page.locator('.unlock-btn').click()
  await expect(page.locator('.workspace-directory')).toBeHidden()
  await expect(page.locator('#workspace-directory-content > *')).toHaveCount(1)
})
