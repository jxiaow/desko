import { test, expect } from '@playwright/test'
import { bootUnlocked, openNoteDraft } from '../helpers'
import { webApp } from '../web-helpers'

const cases = [
  { route: 'entries', action: '收藏第一个网址', dialog: '新增网址收藏' },
  { route: 'files', action: '添加第一条', dialog: '添加快捷方式' },
  { route: 'mfa', action: '添加第一条', dialog: '添加验证码' },
  { route: 'codex', action: '添加第一个账号', dialog: '添加 Codex 账号' },
]
for (const width of [800, 1280]) {
  for (const item of cases) {
    test(`${width}px ${item.route} 空页面入口可用且布局完整`, async ({ page }) => {
      await page.setViewportSize({ width, height: 800 })
      await page.emulateMedia({ reducedMotion: 'reduce' })
      await bootUnlocked(page, { settings: { mfa_enabled: 'true', codex_enabled: 'true' } }, `/${item.route}`)
      const empty = page.locator(item.route === 'files' ? '.files-module .state-box' : item.route === 'mfa' ? '.mfa-empty-state' : '.module-empty-state')
      await expect(empty).toBeVisible()
      if (item.route === 'files') await expect(page.locator('#workspace-page-toolbar .files-stage-bar')).toBeVisible()
      else await expect(page.locator('#workspace-page-toolbar .page-bar, #workspace-page-toolbar .cx-band-controls')).toHaveCount(0)
      if (item.route === 'mfa') {
        await expect(page.locator('.workspace-page-count')).toHaveText('0 个令牌')
        await expect(page.locator('.stage-bar').getByRole('button', { name: '添加验证码' })).toBeVisible()
      } else {
        await expect(page.locator('.workspace-page-count')).toHaveCount(0)
      }
      await expect(empty).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
      await expect(empty.getByRole('button', { name: item.action, exact: true })).toBeInViewport()
      expect(await empty.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      await page.screenshot({ path: `.tmp/empty-design/${item.route}-${width}.png`, animations: 'disabled' })
      await empty.getByRole('button', { name: item.action, exact: true }).click()
      const surface = item.route === 'entries'
        ? page.getByRole('region', { name: item.dialog, exact: true })
        : page.getByRole('dialog').first()
      await expect(surface).toBeVisible()
      if (item.route !== 'codex') await expect(surface).toContainText(item.dialog)
    })
  }
}
test('Codex 各空页说明正确，切换页签保持正常背景', async ({ page }) => {
  await bootUnlocked(page, { settings: { codex_enabled: 'true' } }, '/codex')
  for (const [tab, title] of [['会话', '官方 Codex 还没有会话记录'], ['回收站', '回收站是空的']]) {
    await page.getByRole('button', { name: tab, exact: true }).click()
    await expect(page.locator('.module-empty-state .empty-title')).toHaveText(title)
    await page.screenshot({ path: `.tmp/empty-design/codex-${tab}.png`, animations: 'disabled' })
  }
})

test('Web 窄屏空小记仍可直接书写，发布后恢复页头工具', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  const app = await webApp(page, { notes: [] })
  await app.login()
  await expect(page.locator('.notes-empty-state')).toBeVisible()
  await expect(page.getByRole('heading', { name: '笔记', exact: true })).toBeVisible()
  const draft = await openNoteDraft(page)
  const editor = draft.locator('.ProseMirror')
  await expect(page.getByRole('navigation', { name: '底部导航' })).toBeHidden()
  const [toolbar, editorBox] = await Promise.all([draft.locator('.fs-head').boundingBox(), editor.boundingBox()])
  expect(editorBox!.y).toBeGreaterThanOrEqual(toolbar!.y + toolbar!.height)
  await editor.fill('窄屏第一条小记')
  await page.getByRole('button', { name: '保存笔记', exact: true }).click()
  await page.getByRole('region', { name: '预览笔记' }).getByRole('button', { name: '‹ 返回', exact: true }).click()
  await expect(page.locator('.memo')).toContainText('窄屏第一条小记')
  await expect(page.locator('#workspace-page-toolbar .search-box')).toHaveCount(0)
  expect(app.errors).toEqual([])
})

test('Web 窄屏 Codex 空页的页签与标题同排，切换时保持位置', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  const app = await webApp(page, { settings: { codex_enabled: 'true' } }, '/codex')
  await app.login('.module-empty-state')
  const tabs = page.getByRole('navigation', { name: 'Codex 视图' })
  const [title, initialTabs] = await Promise.all([page.locator('.workspace-page-title').boundingBox(), tabs.boundingBox()])
  expect(initialTabs!.x).toBeGreaterThanOrEqual(title!.x + title!.width)
  expect(initialTabs!.y).toBeLessThan(title!.y + title!.height)
  expect(initialTabs!.y + initialTabs!.height).toBeGreaterThan(title!.y)
  await tabs.getByRole('button', { name: '用量', exact: true }).click()
  await expect(page.locator('.usg-view .empty-title')).toHaveText('还没有用量记录')
  expect((await tabs.boundingBox())!.y).toBe(initialTabs!.y)
  expect(app.errors).toEqual([])
})
