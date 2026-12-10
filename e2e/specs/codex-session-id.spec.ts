import { expect, test } from '@playwright/test'
import { bootUnlocked } from '../helpers'

for (const width of [1040, 800]) {
  test(`${width}px 下无标题会话有可读名称，详情仍完整显示会话 ID`, async ({ page }) => {
    const sessionId = '0192ec3a-61d4-7b85-a423-123456789abc'
    await page.setViewportSize({ width, height: 800 })
    await bootUnlocked(page, {
      settings: { codex_enabled: 'true', codex_quota_auto_refresh_minutes: '0' },
      codex: {
        accounts: [{ email: 'id@example.invalid' }],
        sessions: [{ sessionId, title: sessionId, cwd: 'C:\\demo', projectName: '示例项目' }],
      },
    }, '/codex')
    await page.getByRole('button', { name: '会话', exact: true }).click()
    await expect(page.locator('.sess-row').first()).toBeVisible()
    const row = page.locator(`.sess-row[data-sid="${sessionId}"]`)
    await expect(row.locator('.sess-title')).toHaveText('未命名会话')
    if (await row.getAttribute('aria-expanded') !== 'true') await row.click()
    const value = page.locator('.sess-identity dd')
    await expect(value).toHaveText(sessionId)
    expect(await value.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
    expect(await page.locator('.content-inner').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  })
}

test('临时目录合并后可以单独查看或从列表排除', async ({ page }) => {
  await bootUnlocked(page, {
    settings: { codex_enabled: 'true', codex_quota_auto_refresh_minutes: '0', codex_session_windows_temp_dir: 'D:/CustomTemp' },
    codex: {
      sessions: [
        { sessionId: 'project', title: '普通会话', cwd: '/var/tmp-repo' },
        { sessionId: 'temp-a', title: '临时会话 A', cwd: '/var/tmp/run-a' },
        { sessionId: 'temp-b', title: '临时会话 B', cwd: '/private/tmp/run-b' },
        { sessionId: 'temp-win', title: 'Windows 临时会话', cwd: 'D:/CUSTOMTEMP/run-c' },
      ],
    },
  }, '/codex')
  await page.getByRole('button', { name: '会话', exact: true }).click()
  await expect(page.locator('.sess-row')).toHaveCount(4)
  const directory = page.getByRole('button', { name: '目录筛选' })
  await directory.click()
  await page.getByRole('menuitemradio', { name: '临时目录', exact: true }).click()
  await expect(page.locator('.sess-row')).toHaveCount(3)
  await expect(page.getByRole('button', { name: '清空此目录' })).toHaveCount(0)
  await directory.click()
  await page.getByRole('menuitemradio', { name: '排除临时目录', exact: true }).click()
  await expect(page.locator('.sess-row')).toHaveCount(1)
  await expect(page.locator('.sess-title')).toHaveText('普通会话')
})
