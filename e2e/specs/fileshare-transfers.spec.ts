import { test, expect } from '@playwright/test'
import { bootUnlocked, e2e } from '../helpers'
import { webApp } from '../web-helpers'

const state = {
  settings: { fileshare_enabled: 'true', theme: 'paper' },
  fileshare: {
    running: true,
    hasPassword: true,
    shareDirs: ['C:/Work/收件箱'],
    messages: [
      { id: 'a', dir: 'app', kind: 'file', name: '设计评审纪要与交付清单-修订版-v03.pdf', share: 0, size: 2000000, sizeText: '2 MB', time: '11:45' },
      { id: 'b', dir: 'web', kind: 'text', text: 'https://example.org/design', time: '11:40' },
      { id: 'c', dir: 'web', kind: 'file', name: '移动端截图.png', share: 0, size: 1954000, sizeText: '1.9 MB', time: '11:32' },
      { id: 'd', dir: 'app', kind: 'text', text: '看一下手机版的显示效果。', time: '11:30' },
    ],
  },
}

test('桌面对话视图可暂存拖入文件、移除单项并与文字一起提交', async ({ page }) => {
  await page.setViewportSize({ width: 1180, height: 820 })
  await bootUnlocked(page, state, '/fileshare')
  await page.getByRole('button', { name: '切换到对话视图' }).click()
  await expect(page.locator('.conversation .msg')).toHaveCount(4)
  await expect(page.locator('.mtext a')).toHaveAttribute('href', 'https://example.org/design')
  await page.getByLabel('先确认').check()
  await expect.poll(() => e2e.hasListener(page, 'tauri://drag-drop')).toBe(true)
  await e2e.emitEvent(page, 'tauri://drag-drop', { type: 'drop', paths: ['D:/图片/周报.xlsx', 'D:/图片/备份.zip'] })
  await expect(page.locator('.pending-list button')).toHaveCount(2)
  await page.getByRole('button', { name: '移除 备份.zip' }).click()
  await page.locator('#lan-message').fill('这是本周更新的表格。')
  expect(await e2e.count(page, 'fileshare_import_files')).toBe(0)
  await page.mouse.move(0, 0)
  await page.screenshot({ path: '.tmp/fileshare-implementation/conversation.png' })
  await page.locator('#lan-message').press('Control+Enter')
  await expect(page.locator('.pending-list')).toHaveCount(0)
  await expect(page.locator('.msg').last()).toContainText('这是本周更新的表格。')
  expect((await e2e.snapshot(page)).fileshare.imported).toEqual(['周报.xlsx'])
  await page.getByRole('button', { name: '切换到列表视图' }).click()
  await expect(page.locator('.stream .msg')).toHaveCount(6)
  await page.screenshot({ path: '.tmp/fileshare-implementation/list.png' })
})

test('混合结果只重试失败文件，成功文件不会重复共享', async ({ page }) => {
  await bootUnlocked(page, state, '/fileshare')
  await expect.poll(() => e2e.hasListener(page, 'tauri://drag-drop')).toBe(true)
  await e2e.emitEvent(page, 'tauri://drag-drop', { type: 'drop', paths: ['D:/big.zip', 'D:/正常.txt'] })
  await page.getByRole('button', { name: '重试失败项' }).click()
  await expect.poll(() => e2e.count(page, 'fileshare_import_files')).toBe(3)
  expect((await e2e.snapshot(page)).fileshare.imported).toEqual(['正常.txt'])
  await page.getByRole('button', { name: '清除失败列表' }).click()
  await expect(page.locator('.transfer-errors')).toHaveCount(0)
})

test('Web 工作区粘贴后可以确认上传并预览，移除只删记录', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  const app = await webApp(page, state, '/fileshare')
  await app.login('.lan-page')
  await page.locator('#lan-message').evaluate(area => {
    const clipboardData = new DataTransfer()
    clipboardData.items.add(new File(['测试'], '粘贴的文件.txt'))
    area.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }))
  })
  await expect(page.locator('.pending-list')).toContainText('粘贴的文件.txt')
  await expect(page.locator('.msg')).toHaveCount(4)
  await page.getByRole('button', { name: '发送', exact: true }).click()
  await page.route('**/api/share-download/*', route => route.fulfill({ body: '测试预览', contentType: 'application/octet-stream' }))
  await page.getByRole('button', { name: '预览 粘贴的文件.txt' }).click()
  await expect(page.locator('.transfer-detail pre')).toHaveText('测试预览')
  await page.keyboard.press('Escape')
  await page.locator('.msg .mact').first().click()
  await expect(page.locator('.transfer-detail')).toContainText('文件仍保留在共享目录中')
  await page.getByRole('button', { name: '移除记录' }).click()
  await expect(page.locator('.msg')).toHaveCount(4)
  expect(app.invocations).not.toContain('fileshare_preview')
})
