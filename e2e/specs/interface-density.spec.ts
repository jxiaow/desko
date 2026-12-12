import { expect, test } from '@playwright/test'
import { bootUnlocked, E2E_PASSWORD } from '../helpers'
import { webApp } from '../web-helpers'

const notes = [{ title: '界面草图', content_html: '<p>更新图标和配色。</p>' }]

test('桌面密度可用键盘切换，刷新后仍保留选择和紧凑布局', async ({ page }) => {
  await page.setViewportSize({ width: 1160, height: 740 })
  const auth = await bootUnlocked(page, { notes }, '/notes')
  const root = page.locator('html')
  const nav = page.locator('a.nav-item[href="/notes"]')
  const note = page.locator('.note-list-row').first()
  await expect(root).toHaveAttribute('data-density', 'comfortable')
  await expect(nav).toHaveCSS('height', '38px')
  await expect(page.locator('.workspace-head')).toHaveCSS('height', '54px')
  const rowHeight = await note.evaluate(el => el.getBoundingClientRect().height)
  await page.getByRole('button', { name: '搜索笔记', exact: true }).click()
  await expect(page.getByRole('textbox', { name: '搜索笔记', exact: true })).toBeFocused()
  await page.locator('.sidebar-foot [aria-label="设置"]').click()
  const controls = page.getByRole('group', { name: '界面密度' })
  await expect(controls.getByRole('button', { name: '舒适' })).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByRole('group', { name: '窗口材质' })).toBeInViewport({ ratio: 1 })
  const landscape = page.getByRole('switch', { name: '锁屏背景' })
  await landscape.press('Space')
  await expect(root).toHaveAttribute('data-atmosphere', 'off')
  await controls.getByRole('button', { name: '紧凑' }).press('Space')
  await expect(controls.getByRole('button', { name: '紧凑' })).toHaveAttribute('aria-pressed', 'true')
  await page.keyboard.press('Escape')
  await expect(nav).toHaveCSS('height', '32px')
  await expect(page.locator('.workspace-head')).toHaveCSS('height', '44px')
  expect(await note.evaluate(el => el.getBoundingClientRect().height)).toBeLessThan(rowHeight)
  await page.reload()
  await expect(root).toHaveAttribute('data-density', 'compact')
  await auth.unlock(E2E_PASSWORD)
  await expect(nav).toHaveCSS('height', '32px')
})

test('320px 手机的笔记操作、外观预览与密度设置在视口内', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 680 })
  const web = await webApp(page, { notes })
  await web.login()
  const toolbar = page.locator('.notes-stage-actions')
  await expect(toolbar.getByRole('button', { name: '新建笔记' })).toBeInViewport({ ratio: 1 })
  const note = page.locator('.note-list-row').first()
  const rowHeight = await note.evaluate(el => el.getBoundingClientRect().height)
  await page.getByRole('button', { name: '更多', exact: true }).click()
  await page.locator('.web-module-drawer').getByRole('button', { name: '设置', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '浏览器设置' })
  await dialog.getByRole('button', { name: '外观', exact: true }).click()
  for (const name of ['瓷白浅色', '曜石深色', '舒适', '紧凑']) {
    await expect(dialog.getByRole('button', { name, exact: true })).toBeInViewport({ ratio: 1 })
  }
  await dialog.getByRole('button', { name: '紧凑', exact: true }).click()
  await dialog.getByRole('button', { name: '完成', exact: true }).click()
  await expect(page.locator('html')).toHaveAttribute('data-density', 'compact')
  expect(await note.evaluate(el => el.getBoundingClientRect().height)).toBeLessThan(rowHeight)
  await expect(page.getByRole('navigation', { name: '底部导航' })).toBeInViewport({ ratio: 1 })
  expect(web.errors).toEqual([])
})

test('首次打开笔记和收藏只显示一个创建入口提示，点击后可编辑', async ({ page }) => {
  await bootUnlocked(page, { notes: [], entries: [] }, '/notes')
  await expect(page.getByText('未选择笔记', { exact: true })).toBeHidden()
  await page.getByRole('button', { name: '写下第一条笔记' }).click()
  await expect(page.getByRole('textbox', { name: '笔记标题' })).toBeFocused()
  await page.locator('.notes-stage-tools').getByRole('button', { name: '取消', exact: true }).click()
  await page.locator('a.nav-item[href="/entries"]').click()
  await expect(page.getByText('未选择条目', { exact: true })).toBeHidden()
  await page.getByRole('button', { name: '收藏第一个网址' }).click()
  await expect(page.getByRole('region', { name: '新增网址收藏' })).toBeVisible()
})

test('编辑器下载期间禁用插入命令，就绪后可以立即展开菜单', async ({ page }) => {
  let resume!: () => void
  const loaded = new Promise<void>(resolve => { resume = resolve })
  await page.route(/\/NoteEditor\.vue(?:\?.*)?$/, async route => {
    await loaded
    await route.continue()
  })
  try {
    await bootUnlocked(page, { notes }, '/notes')
    await page.locator('.notes-stage-tools').getByRole('button', { name: '新建笔记' }).click()
    const insert = page.getByRole('button', { name: '插入块', exact: true })
    await expect(insert).toBeDisabled()
    resume()
    await expect(insert).toBeEnabled({ timeout: 15_000 })
    await insert.click()
    await expect(page.locator('.slash-menu')).toBeVisible()
  } finally {
    resume()
  }
})

test('用量图在编码期间可预览，编码成功后才允许保存', async ({ page }) => {
  await page.addInitScript(() => {
    const encode = HTMLCanvasElement.prototype.toBlob
    HTMLCanvasElement.prototype.toBlob = function (callback, ...args) {
      window.addEventListener('finish-test-encoding', () => encode.call(this, callback, ...args), { once: true })
    }
  })
  await bootUnlocked(page, {
    settings: { codex_enabled: 'true' },
    codex: { sessions: [{ sessionId: 'usage', title: '草图', cwd: 'C:/demo', daysAgo: 0, input: 100, output: 50, turns: 1 }] },
  }, '/codex')
  await page.getByRole('button', { name: '用量', exact: true }).click()
  await page.getByRole('button', { name: '分享', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '分享', exact: true })
  const save = dialog.getByRole('button', { name: '保存图片' })
  const canvas = dialog.locator('canvas')
  await expect(canvas).toBeVisible()
  await expect(canvas).toHaveAttribute('width', '1200')
  await expect(save).toBeDisabled()
  await page.evaluate(() => window.dispatchEvent(new Event('finish-test-encoding')))
  await expect(save).toBeEnabled({ timeout: 15_000 })
  await expect(canvas).toBeHidden()
  await expect(dialog.locator('img')).toBeVisible()
})
