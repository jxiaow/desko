import { test, expect, type Locator } from '@playwright/test'
import { bootUnlocked, openNoteEditor } from '../helpers'
import type { E2EConfig } from '../mocks/backend'

const seed: E2EConfig = {
  settings: { mfa_enabled: 'true', codex_enabled: 'true', background_atmosphere: 'false' },
  notes: [{ title: '布局检查', content_html: '<p>保持阅读列、工具栏与交互状态清晰。</p>' }],
  entries: Array.from({ length: 6 }, (_, i) => ({ name: `收藏 ${i}`, url: `https://example.invalid/${i}`, password: 'demo', category: '工作' })),
  fileShortcuts: [{ name: '项目', path: 'C:/demo', shortcut_type: 'folder' }],
  mfaTokens: [{ issuer: 'GitHub', label: 'demo@example.invalid' }],
  codex: { accounts: [{ email: 'demo@example.invalid', current: true }, { email: 'other@example.invalid' }] },
}

async function bounds(locator: Locator) {
  const box = await locator.boundingBox()
  expect(box).not.toBeNull()
  return box!
}

for (const width of [1040, 1920]) {
  test(`${width}px 侧栏开关可往返切换，工作区随轨道宽度变化`, async ({ page }) => {
    await page.setViewportSize({ width, height: 720 })
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await bootUnlocked(page, seed, '/notes')
    const toggle = page.getByRole('button', { name: '收起侧栏', exact: true })
    await expect(toggle).toHaveAttribute('aria-expanded', 'true')
    await expect(toggle.locator('svg[data-icon="sidebarOpen"]')).toHaveAttribute('width', '16')
    const before = await bounds(toggle)
    const expanded = (await bounds(page.locator('.workspace-main'))).width
    await expect(page.locator('.sidebar')).toHaveCSS('width', '204px')
    await toggle.click()
    const collapsedButton = page.getByRole('button', { name: '展开侧栏', exact: true })
    await expect(collapsedButton).toHaveAttribute('aria-expanded', 'false')
    await expect(collapsedButton.locator('svg[data-icon="sidebarClosed"]')).toHaveAttribute('width', '16')
    const collapsed = await bounds(collapsedButton)
    expect(collapsed.x).toBe(before.x)
    expect({ y: collapsed.y, width: collapsed.width, height: collapsed.height }).toEqual({ y: before.y, width: before.width, height: before.height })
    await expect.poll(async () => (await bounds(page.locator('.workspace-main'))).width).toBeGreaterThan(expanded)
    await page.mouse.click(collapsed.x + collapsed.width / 2, collapsed.y + collapsed.height / 2)
    await expect(page.getByRole('button', { name: '收起侧栏', exact: true })).toBeVisible()
    await expect.poll(async () => (await bounds(page.locator('.workspace-main'))).width).toBe(expanded)
    expect(await page.evaluate(() => window.getSelection()?.toString() ?? '')).toBe('')
  })
}

for (const width of [800, 1040, 1920]) {
  test(`${width}px 标题栏贯穿窗口，模块工具栏与内容齐边且没有横向溢出`, async ({ page }) => {
    await page.setViewportSize({ width, height: 720 })
    await bootUnlocked(page, seed)
    const toolbar = page.locator('#workspace-page-toolbar')
    const titlebar = await bounds(page.locator('.titlebar-outer'))
    expect(titlebar).toMatchObject({ x: 0, y: 0, height: 38, width })
    for (const [route, selector] of [
      ['notes', '.notes-split'], ['entries', '.entries-split'], ['files', '.shortcut-list'],
      ['mfa', '.mfa-card'], ['codex', '.acc-row'],
    ]) {
      await page.locator(`a.nav-item[href="/${route}"]`).click()
      const content = await bounds(page.locator(selector).first())
      const surface = await bounds(page.locator('.workspace-surface'))
      const rail = await bounds(page.locator('.sidebar'))
      expect(surface.x).toBe(rail.x + rail.width)
      expect(surface.x + surface.width).toBe(width)
      expect(surface.y).toBe(38)
      expect(surface.y + surface.height).toBe(720)
      await expect(page.locator('.workspace-surface')).toHaveCSS('border-radius', '10px 0px 0px')
      expect(content.x).toBeGreaterThanOrEqual(surface.x)
      expect(content.x + content.width).toBeLessThanOrEqual(width + 1)
      expect(content.y).toBeGreaterThanOrEqual(surface.y)
      expect(await toolbar.evaluate(el => el.scrollWidth - el.clientWidth), route).toBeLessThanOrEqual(1)
      expect(await page.locator('.workspace-main').evaluate(el => el.scrollWidth - el.clientWidth), route).toBeLessThanOrEqual(1)
      await expect(page.locator('.workspace-directory')).toBeHidden()
    }
  })
}

for (const theme of ['paper', 'ink']) {
  test(`${theme} 列表保持细分隔线，悬停、选中和键盘焦点都有反馈`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await bootUnlocked(page, { ...seed, settings: { ...seed.settings, theme, fileshare_enabled: 'true' }, fileshare: { running: true, shareDirs: ['C:/demo/share'] } })
    const memo = page.locator('.memo').first()
    await expect(memo).toHaveCSS('border-bottom-width', '1px')
    await expect(memo).toHaveCSS('box-shadow', 'none')
    const frame = await bounds(memo)
    await memo.hover()
    expect(await bounds(memo)).toEqual(frame)
    await memo.click()
    await expect(memo).toHaveClass(/note-current/)
    await expect(page.getByRole('region', { name: '预览笔记' })).toBeVisible()
    const editor = await openNoteEditor(memo)
    await expect(editor.locator('.ProseMirror')).toBeFocused()
    await expect(editor.locator('.fs-foot')).toHaveCSS('height', '36px')

    for (const [route, selector] of [['entries', '.entry-card'], ['mfa', '.mfa-card .card-copy-target']]) {
      await page.locator(`a.nav-item[href="/${route}"]`).click()
      const control = page.locator(selector).first()
      const before = await bounds(control)
      await control.hover()
      expect(await bounds(control)).toEqual(before)
      await page.keyboard.press('Tab')
      await control.focus()
      await expect(control).toBeFocused()
      await expect(control).not.toHaveCSS('outline-style', 'none')
    }
    await page.locator('a.nav-item[href="/fileshare"]').click()
    await expect(page.locator('.send-panel')).toHaveCSS('box-shadow', 'none')
    await expect(page.locator('.connection-panel')).toHaveCSS('box-shadow', 'none')
  })
}

test('800px Codex 长标签和排序不会溢出，筛选与账号操作仍可使用', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 })
  const tag = '研发团队测试环境专用账号'
  await bootUnlocked(page, {
    ...seed,
    codex: { accounts: [{ email: 'demo@example.invalid', tags: [tag], current: true }, { email: 'other@example.invalid' }] },
  }, '/codex')
  await page.getByRole('button', { name: '账号排序', exact: true }).click()
  await page.getByRole('menuitemradio').filter({ hasText: tag }).click()
  await page.getByRole('button', { name: '账号排序', exact: true }).click()
  await page.getByRole('menuitemradio', { name: '可用配额优先', exact: true }).click()
  await expect(page.getByRole('button', { name: '账号排序', exact: true })).toHaveCSS('white-space', 'nowrap')
  const pane = await bounds(page.locator('.workspace-main'))
  for (const button of await page.locator('#workspace-page-toolbar button').all()) {
    const box = await bounds(button)
    expect(box.x).toBeGreaterThanOrEqual(pane.x + 16)
    expect(box.x + box.width).toBeLessThanOrEqual(pane.x + pane.width - 16)
  }
  expect(await page.locator('.content-inner').evaluate(element => element.scrollWidth <= element.clientWidth)).toBe(true)
  await page.getByRole('button', { name: '账号排序', exact: true }).click()
  await page.getByRole('menuitemradio', { name: '全部标签', exact: true }).click()
  await page.evaluate(() => window.dispatchEvent(new CustomEvent('desko:web-access-status', {
    detail: { running: true, lan: true, port: 8420 },
  })))
  await expect(page.locator('.web-running')).toBeVisible()
  await expect.poll(async () => {
    const actions = await bounds(page.locator('#workspace-page-toolbar .page-actions'))
    // 页级动作住在内容区页头，不再和标题栏的窗口按钮抢同一条带子；
    // 越界只可能发生在内容面里，所以量的是「不出内容面」而不是「不压窗口按钮」。
    return actions.x + actions.width <= pane.x + pane.width - 16 && actions.y >= 34
  }).toBe(true)
  await page.getByRole('button', { name: '添加账号', exact: true }).click()
  await expect(page.locator('.dialog:visible h3')).toContainText('添加 Codex 账号')
})

/** Codex 页头只有一排：页签在左，搜索与页级动作在右，三段的顺序与间距都得站着。
    动作带（.cx-band-controls）自身是 inline-size 容器、内在宽度算成 0，一旦页头退回 nowrap，
    它会带着件儿从右缘向左溢出、直接压在页签上（见 4df44b0 的回归）；搜索若被拖进溢出的那一段，
    同样会盖住页签。 */
for (const width of [800, 1040, 1440]) {
  test(`${width}px Codex 账号页页签、搜索与页级动作同排且互不交叠`, async ({ page }) => {
    await page.setViewportSize({ width, height: 720 })
    await bootUnlocked(page, seed, '/codex')
    const tabs = await bounds(page.locator('.cx-header-tabs'))
    const search = await bounds(page.locator('#codex-view-filters'))
    const actions = await bounds(page.locator('#workspace-page-toolbar .page-actions'))
    // 三段同排：搜索与动作组都落在页签那一行的高度里
    for (const box of [search, actions]) {
      expect(box.y).toBeGreaterThanOrEqual(tabs.y - 1)
      expect(box.y + box.height).toBeLessThanOrEqual(tabs.y + tabs.height + 1)
    }
    // 横向顺序：页签 < 搜索 < 动作，两两不交叠
    expect(search.x).toBeGreaterThanOrEqual(tabs.x + tabs.width)
    expect(search.x + search.width).toBeLessThanOrEqual(actions.x)
    for (const button of await page.locator('#workspace-page-toolbar .page-actions > *').all()) {
      expect((await bounds(button)).x).toBeGreaterThanOrEqual(search.x + search.width)
    }
    // 页头不再为搜索单独长出第二排：一条 56px 带子装下全部
    const head = await bounds(page.locator('.workspace-head'))
    expect(head.height).toBeLessThanOrEqual(56)
  })
}
