import { test, expect } from '@playwright/test'
import { bootUnlocked } from '../helpers'

test('会话列表分批渲染，统计和搜索仍覆盖全部会话', async ({ page }) => {
  await bootUnlocked(page, {
    settings: { codex_enabled: 'true' },
    codex: {
      accounts: [{ email: 'demo@example.invalid' }],
      sessions: Array.from({ length: 3200 }, (_, i) => ({
        sessionId: `perf-${i}`, title: `Session ${String(i).padStart(4, '0')}`, cwd: `C:/Projects/${i % 14}`,
        input: 1000, output: 500,
      })),
    },
  }, '/codex')
  await page.getByRole('button', { name: '会话', exact: true }).click()
  await expect(page.locator('.hero-num')).toHaveAttribute('title', '4,800,000 Token')
  await expect(page.locator('.sess-row')).toHaveCount(80)
  await expect(page.locator('.sess-summary-strip')).toContainText('3200 条')

  await page.getByRole('button', { name: '加载更多会话' }).scrollIntoViewIfNeeded()
  await expect(page.locator('.sess-row')).toHaveCount(160)

  await page.getByRole('textbox', { name: '搜索会话标题' }).fill('Session 0000')
  await expect(page.locator('.sess-row')).toHaveCount(1)
  await expect(page.locator('.sess-title')).toHaveText('Session 0000')
})
