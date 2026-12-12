import { test, expect } from '@playwright/test'
import { bootUnlocked, openNoteDraft, tipButton } from '../helpers'

const settings = { codex_enabled: 'true', workspace_directory_open: '{"notes":true,"entries":true}', workspace_directory_pinned: '{"notes":true,"entries":true}' }
const content = {
  notes: [{ title: '可检索的小记', content_html: '<p>可检索的小记 #工作</p>' }],
  entries: [{ name: '可检索的收藏', url: 'https://example.invalid', category: '工作' }],
  fileShortcuts: [{ name: '可检索的文件', path: 'C:/demo', shortcut_type: 'folder' as const }],
}

for (const route of ['notes', 'entries', 'files']) {
  test(`${route} 空库：保留工作台工具`, async ({ page }) => {
    await bootUnlocked(page, { settings })
    await page.locator(`a.nav-item[href="/${route}"]`).click()
    await expect(page.locator(route === 'files' ? '.files-module .state-box' : '.empty-state')).toBeVisible()
    await expect(page.locator(route === 'files' ? '.files-stage-bar .stage-title' : '.workspace-page-title')).toBeVisible()
    if (route === 'notes') await expect(page.locator('.notes-stage-tools')).toBeVisible()
    else if (route === 'entries') {
      await expect(page.locator('.entries-workbar')).toBeVisible()
      await expect(page.getByRole('button', { name: '新增条目', exact: true })).toBeEnabled()
      await expect(page.getByRole('button', { name: '选择条目', exact: true })).toBeDisabled()
    } else await expect(page.locator('#workspace-page-toolbar .files-stage-bar')).toBeVisible()
    await expect(page.locator('.workspace-page-count')).toHaveCount(0)
    await expect(page.locator('#workspace-directory-toggle')).toHaveCount(0)
    await expect(page.locator('.workspace-directory')).toBeHidden()
  })

  test(`${route} 搜索无结果时仍能清除条件找回内容`, async ({ page }) => {
    await bootUnlocked(page, { settings, ...content })
    await page.locator(`a.nav-item[href="/${route}"]`).click()
    const rows = page.locator(route === 'notes' ? '.memo' : route === 'entries' ? '.entry-card' : '.shortcut-row')
    await expect(rows).toHaveCount(1)
    const input = page.locator(route === 'files' ? '.files-stage-bar .search-wrap input' : '#workspace-page-toolbar .search-box input')
    await input.fill('没有匹配的关键字')
    await expect(page.locator(route === 'files' ? '.files-module .state-box' : '.empty-state')).toBeVisible()
    await expect(input).toBeVisible()
    if (route === 'notes') {
      await expect(page.getByRole('button', { name: '选择', exact: true })).toBeVisible()
      await page.getByRole('button', { name: '清空搜索', exact: true }).click()
    } else {
      if (route === 'entries') await expect(page.getByRole('button', { name: '选择条目', exact: true })).toBeDisabled()
      await tipButton(page.locator('#workspace-page-toolbar'), '清除搜索').click()
    }
    await expect(rows).toHaveCount(1)
    await expect(input).toHaveValue('')
  })
}

test('创建第一条、删除最后一条笔记时，工作台工具栏仍可用', async ({ page }) => {
  await bootUnlocked(page, { settings })
  const draft = (await openNoteDraft(page)).locator('.ProseMirror')
  await draft.fill('第一条小记')
  await draft.press('Control+Enter')
  const memo = page.locator('.memo')
  await expect(memo).toHaveCount(1)
  await expect(page.locator('#workspace-page-toolbar .search-box')).toBeVisible()
  await expect(page.locator('.notes-segments')).toBeVisible()
  await expect(page.locator('.workspace-directory')).toBeHidden()
  await page.locator('#workspace-page-toolbar .search-box input').fill('第一条')
  await page.getByRole('button', { name: '选择', exact: true }).click()
  await memo.click()
  await page.locator('.batch-dock').getByRole('button', { name: '删除', exact: true }).click()
  await page.locator('.confirm-dialog .btn-danger').click()
  await expect(memo).toHaveCount(0)
  await expect(page.locator('.batch-dock')).toHaveCount(0)
  await expect(page.locator('.notes-stage-tools').getByRole('button', { name: '新建笔记', exact: true })).toBeVisible()
  await expect(page.locator('.workspace-page-title')).toBeVisible()
  await expect(page.locator('#workspace-page-toolbar .search-box')).toBeVisible()
  await expect(page.locator('.notes-segments')).toBeVisible()
  await expect(page.locator('.workspace-directory')).toBeHidden()
})

for (const route of ['entries', 'files']) {
  test(`${route} 从搜索结果删除最后一条后，回到首条内容入口`, async ({ page }) => {
    await bootUnlocked(page, { settings, ...content }, `/${route}`)
    await page.locator(route === 'files' ? '.files-stage-bar .search-wrap input' : '#workspace-page-toolbar .search-box input').fill('可检索')
    if (route === 'entries') {
      await page.getByRole('button', { name: '选择条目', exact: true }).click()
      await page.locator('.entry-card').click()
      await page.getByRole('button', { name: '删除选中', exact: true }).click()
    } else {
      const row = page.locator('.shortcut-row')
      await row.hover()
      await tipButton(row, '更多操作').click()
      await page.getByRole('menuitem', { name: '删除快捷方式' }).click()
    }
    await page.locator('.confirm-dialog .btn-danger').click()
    await expect(page.locator(route === 'files' ? '.files-stage-bar .stage-title' : '.workspace-page-title')).toBeVisible()
    await expect(page.locator('.batch-dock')).toHaveCount(0)
    await expect(page.getByRole('button', { name: route === 'entries' ? '收藏第一个网址' : '添加第一条', exact: true })).toBeVisible()
  })
}

test('Codex 空列表可搜索和刷新，隐藏额外筛选，禁用无数据的操作', async ({ page }) => {
  await bootUnlocked(page, { settings })
  await page.locator('a.nav-item[href="/codex"]').click()
  await expect(page.locator('.empty-state')).toBeVisible()
  await expect(page.locator('.account-filters')).toHaveCount(0)
  await expect(page.getByRole('textbox', { name: '搜索 Codex 账号' })).toBeVisible()
  await expect(page.getByRole('button', { name: '刷新配额', exact: true })).toBeDisabled()
  await expect(page.getByRole('button', { name: '添加第一个账号' })).toBeEnabled()
  await expect(page.locator('.workspace-page-count')).toHaveCount(0)
  await page.getByRole('button', { name: '会话', exact: true }).click()
  await expect(page.locator('.empty-state')).toBeVisible()
  await expect(page.locator('.session-search-mode')).toHaveText('标题')
  await expect(page.getByRole('textbox', { name: '搜索会话标题' })).toBeVisible()
  await expect(page.locator('.workspace-page-count')).toHaveCount(0)
  await expect(page.getByRole('button', { name: '刷新', exact: true })).toBeVisible()
  await page.getByRole('button', { name: '用量', exact: true }).click()
  await expect(page.locator('.usg-view .empty-title')).toHaveText('还没有用量记录')
  await expect(page.locator('.usg-sum, .usage-chart-stage, .usg-foot')).toHaveCount(0)
  await expect(page.locator('.usage-ranges')).toHaveCount(0)
  await expect(page.getByRole('button', { name: '分享', exact: true })).toBeDisabled()
  await expect(page.getByRole('button', { name: '重新统计', exact: true })).toBeVisible()
})

test('空回收站仅首次扫描显示骨架，再次刷新始终保留空态', async ({ page }) => {
  let apiUrl = ''
  page.on('request', request => { if (new URL(request.url()).pathname === '/src/services/api/codex.ts') apiUrl = request.url() })
  await bootUnlocked(page, { settings })
  await page.locator('a.nav-item[href="/codex"]').click()
  await expect(page.getByRole('button', { name: '回收站', exact: true })).toBeVisible()
  expect(apiUrl).not.toBe('')
  await page.evaluate(async url => {
    const { codexApi } = await import(/* @vite-ignore */ url)
    const releases: Array<() => void> = []
    for (const method of ['listTrash', 'listRecycled']) {
      const original = codexApi[method]
      codexApi[method] = () => new Promise((resolve, reject) => {
        releases.push(() => original().then(resolve, reject))
      })
    }
    ;(window as any).__finishTrashScan = () => releases.splice(0).forEach(release => release())
  }, apiUrl)
  await page.getByRole('button', { name: '回收站', exact: true }).click()
  await expect(page.locator('.thr-view')).toHaveAttribute('aria-busy', 'true')
  await expect(page.locator('.thr-sk')).toHaveCount(3)
  await page.evaluate(() => (window as any).__finishTrashScan())
  await expect(page.locator('.empty-title')).toHaveText('回收站是空的')
  await expect(page.locator('.workspace-page-count')).toHaveCount(0)
  await expect(page.locator('.thr-view')).toHaveAttribute('aria-busy', 'false')
  await page.getByRole('button', { name: '刷新', exact: true }).click()
  await expect(page.locator('.thr-view')).toHaveAttribute('aria-busy', 'true')
  await expect(page.locator('.empty-title')).toHaveText('回收站是空的')
  await expect(page.locator('.thr-sk')).toHaveCount(0)
  await expect(page.getByRole('button', { name: '刷新', exact: true })).toBeDisabled()
  await page.evaluate(() => (window as any).__finishTrashScan())
  await expect(page.locator('.thr-view')).toHaveAttribute('aria-busy', 'false')
  await expect(page.getByRole('button', { name: '刷新', exact: true })).toBeEnabled()
  await expect(page.locator('.empty-title')).toHaveText('回收站是空的')
})

for (const theme of ['paper', 'ink']) {
  test(`${theme} 小记从空列表到首条记录保持相同背景`, async ({ page }) => {
    await bootUnlocked(page, { settings: { theme, background_atmosphere: 'true' } }, '/notes')
    await expect(page.locator('.notes-empty-state')).toBeVisible()
    const paint = () => page.evaluate(() => ['.app-root', '.sidebar', '.workspace-surface'].map(selector => {
      const style = getComputedStyle(document.querySelector(selector)!)
      return { color: style.backgroundColor, image: style.backgroundImage }
    }))
    const empty = await paint()
    expect(empty[2].color).not.toBe('rgba(0, 0, 0, 0)')
    expect(empty[0].image).toContain('linear-gradient')
    expect(empty[2].image).toBe('none')
    const draft = (await openNoteDraft(page)).locator('.ProseMirror')
    await draft.fill('背景连续性检查')
    await draft.press('Control+Enter')
    await expect(page.locator('.memo')).toHaveCount(1)
    expect(await paint()).toEqual(empty)
    await page.locator('.memo').hover()
    await tipButton(page.locator('.memo'), '更多操作').click()
    await page.locator('.popover .pop-item').filter({ hasText: '删除' }).click()
    await page.locator('.confirm-dialog .btn-danger').click()
    await expect(page.locator('.notes-empty-state')).toBeVisible()
    expect(await paint()).toEqual(empty)
  })
}
