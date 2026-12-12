import { test, expect } from '@playwright/test'
import { bootUnlocked, e2e } from '../helpers'
import { webApp } from '../web-helpers'

test('快速前往支持键盘、焦点归还、空结果和输入法，锁定时销毁查询', async ({ page }) => {
  const auth = await bootUnlocked(page, { settings: { mfa_enabled: 'true' } })
  const trigger = page.getByRole('button', { name: '快速前往' })
  const input = page.getByRole('combobox', { name: '查找模块或设置' })
  await trigger.click()
  await expect(input).toBeFocused()
  await page.keyboard.press('ArrowDown')
  await expect(page.getByRole('option', { selected: true })).toContainText('网址收藏')
  await input.fill('不存在的模块')
  await expect(page.getByRole('status')).toContainText('没有匹配项')
  await page.keyboard.press('Escape')
  await expect(trigger).toBeFocused()

  await page.keyboard.press('Control+/')
  await input.fill('ＭＦＡ 码')
  await input.dispatchEvent('keydown', { key: 'Enter', isComposing: true })
  await expect(input).toBeFocused()
  await input.press('Enter')
  await expect(page).toHaveURL(/\/mfa$/)
  await trigger.click()
  await input.fill('临时搜索')
  await e2e.emitEvent(page, 'tray-lock')
  await auth.expectUnlockPage()
  await page.keyboard.press('Control+/')
  await expect(input).toHaveCount(0)
  await auth.unlock('e2e-master-123')
  await trigger.click()
  await expect(input).toHaveValue('')
})

test('仅列出已启用模块，可直接打开对应设置且不抢弹窗焦点', async ({ page }) => {
  await bootUnlocked(page, { settings: { mfa_enabled: 'false' } })
  await page.keyboard.press('Control+/')
  const input = page.getByRole('combobox', { name: '查找模块或设置' })
  await expect(page.getByRole('option', { name: /验证码/ })).toHaveCount(0)
  await input.fill('设置 笔记')
  await input.press('Enter')
  await expect(page.locator('.settings-head h3')).toHaveText('笔记设置')
  await page.keyboard.press('Control+/')
  await expect(input).toHaveCount(0)
})

test('手机端从更多打开快速前往，隐藏桌面专属功能', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 700 })
  const app = await webApp(page)
  await app.login()
  await page.getByRole('button', { name: '更多', exact: true }).click()
  await page.getByRole('button', { name: '快速前往' }).click()
  const dialog = page.getByRole('dialog', { name: '快速前往' })
  await expect(dialog).toBeInViewport({ ratio: 1 })
  await expect(dialog.getByRole('option', { name: /备份|挂件|提醒|档案|安全与口令/ })).toHaveCount(0)
  await dialog.getByRole('option', { name: /验证码/ }).click()
  await expect(page.locator('.mfa-module')).toBeVisible()
  expect(app.errors).toEqual([])
})

test('跨模块查找并定位，收藏和文件不会自动打开，返回缓存页时解除遮挡结果的筛选', async ({ page }) => {
  await bootUnlocked(page, {
    notes: [{ title: '阿尔法项目', content_html: '<p>下周发布第２版</p>' }],
    entries: [
      { name: '其他收藏', password: 'pw' },
      { name: '阿尔法文档', url: 'https://docs.example.org/admin?secret=hidden', password: 'pw', category: '文档' },
    ],
    fileShortcuts: [
      { name: '阿尔法资料', path: 'D:/project/alpha', shortcut_type: 'folder' },
      { name: '草稿', path: 'D:/draft.txt', shortcut_type: 'file' },
    ],
  }, '/notes')
  const input = page.getByRole('combobox', { name: /查找模块/ })
  const panel = page.locator('.quick-nav')
  await page.keyboard.press('Control+/')
  await input.fill('阿尔法')
  await expect(panel.getByRole('option')).toHaveCount(3)
  await panel.getByRole('button', { name: '收藏' }).click()
  await expect(input).toBeFocused()
  await expect(panel.getByRole('option')).toHaveCount(1)
  await expect(panel).not.toContainText('hidden')
  await input.press('Enter')
  await expect(page.locator('.entry-detail')).toHaveAttribute('aria-label', '条目详情：阿尔法文档')
  await page.getByLabel('搜索标题、网址、用户名').fill('其他收藏')
  await page.keyboard.press('Control+/')
  await input.fill('阿尔法 第2版')
  await input.press('Enter')
  await expect(page.locator('.fs-view')).toContainText('下周发布')
  await page.keyboard.press('Control+/')
  await input.fill('project alpha')
  await input.press('Enter')
  await expect(page.locator('.shortcut-row').filter({ hasText: '阿尔法资料' })).toBeFocused()
  await page.locator('.files-stage-bar').getByRole('button', { name: '文件', exact: true }).click()
  await page.keyboard.press('Control+/')
  await input.fill('docs.example 文档')
  await input.press('Enter')
  await expect(page.getByLabel('搜索标题、网址、用户名')).toHaveValue('')
  await expect(page.locator('.entry-detail')).toHaveAttribute('aria-label', '条目详情：阿尔法文档')
  await page.keyboard.press('Control+/')
  await input.fill('阿尔法资料')
  await input.press('Enter')
  await expect(page.locator('.shortcut-row').filter({ hasText: '阿尔法资料' })).toBeFocused()
  expect(await e2e.count(page, 'open_file')).toBe(0)
  expect(page.url()).toMatch(/\/files$/)
})

test('全局搜索排除归档、加密和禁用模块，结果分批加载且同页可直接阅读', async ({ page }) => {
  await bootUnlocked(page, {
    settings: { files_enabled: 'false' },
    notes: [
      { title: '隐私词归档', content_html: '<p>隐私词</p>', archived: true },
      { title: '隐私词加密', content_html: '<p>隐私词</p>', encrypted: true },
      ...Array.from({ length: 32 }, (_, i) => ({ title: '季度总结' + i, content_html: '<p>季度回顾 ' + i + '</p>' })),
    ],
    entries: [{ name: '常用', url: 'https://example.com/隐私词', password: '隐私词', username: '隐私词', notes: '隐私词' }],
    fileShortcuts: [{ name: '隐私词', path: 'D:/a.txt', shortcut_type: 'file' }],
  }, '/notes')
  await page.keyboard.press('Control+/')
  const panel = page.locator('.quick-nav')
  const input = panel.getByRole('combobox')
  await expect(panel.getByRole('button', { name: '文件' })).toHaveCount(0)
  await input.fill('隐私词')
  await expect(panel.getByRole('option')).toHaveCount(0)
  await input.fill('季度')
  await expect(panel.getByRole('option')).toHaveCount(30)
  await panel.getByRole('button', { name: /显示更多/ }).click()
  await expect(panel.getByRole('option')).toHaveCount(32)
  await expect(input).toBeFocused()
  await input.fill('季度总结1')
  await input.press('Enter')
  await expect(page.locator('.fs-view')).toHaveText('季度回顾 1')
})

test('定位其他收藏仍需确认放弃未保存的修改，取消会保留草稿', async ({ page }) => {
  await bootUnlocked(page, { entries: [{ name: '资料主页', password: 'pw' }] }, '/entries')
  await page.getByRole('button', { name: '新增条目', exact: true }).click()
  const form = page.getByRole('region', { name: '新增网址收藏' })
  const name = form.getByLabel('名称', { exact: false })
  await name.fill('草稿名称')
  await page.keyboard.press('Control+/')
  const input = page.locator('.quick-nav input')
  await input.fill('资料主页')
  await input.press('Enter')
  const confirm = page.getByRole('dialog', { name: '放弃未保存的修改？' })
  await confirm.getByRole('button', { name: '取消' }).click()
  await expect(name).toHaveValue('草稿名称')
})

test('手机端只按快捷方式名称搜索，命中后不会自动访问文件', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 640 })
  const app = await webApp(page, { fileShortcuts: [
    { name: '预算 ２.pdf', path: 'C:/private/2.pdf', shortcut_type: 'file' },
  ] })
  let requests = 0
  page.on('request', req => { if (req.url().includes('/api/files/')) requests++ })
  await app.login()
  await page.getByRole('button', { name: '更多', exact: true }).click()
  await page.getByRole('button', { name: '快速前往' }).click()
  const panel = page.locator('.quick-nav')
  await panel.getByRole('button', { name: '文件' }).click()
  const input = panel.getByRole('combobox')
  await input.fill('private')
  await expect(panel.getByRole('option')).toHaveCount(0)
  await input.fill('预算 2')
  await expect(panel.locator('mark')).toHaveText(['预算', '２'])
  await expect(panel).not.toContainText('private')
  await panel.getByRole('option').click()
  await expect(page.locator('.shortcut-row')).toBeFocused()
  expect(requests).toBe(0)
  expect(app.errors).toEqual([])
})
