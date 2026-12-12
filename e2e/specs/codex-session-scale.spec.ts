import { filterList } from '../search'
import { test, expect } from '@playwright/test'
import { bootUnlocked } from '../helpers'

test('会话列表分批渲染，统计和搜索仍覆盖全部会话', async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 600 })
  await bootUnlocked(page, {
    settings: { codex_enabled: 'true' },
    codex: {
      accounts: [{ email: 'demo@example.invalid' }],
      sessions: Array.from({ length: 3200 }, (_, i) => ({
        sessionId: `perf-${i}`, title: `Session ${String(i).padStart(4, '0')}`, cwd: `C:/Projects/${i % 14}`,
        input: 10_000_000, output: 5_000_000, model: 'gpt-5.4',
      })),
    },
  }, '/codex')
  await page.getByRole('button', { name: '会话', exact: true }).click()
  await expect(page.locator('.hero-num')).toHaveAttribute('title', '48,000,000,000 Token')
  await expect(page.locator('.sess-row')).toHaveCount(80)
  const summary = page.locator('.sess-summary-strip')
  await expect(summary).toContainText('3200 条')
  await expect.poll(() => summary.evaluate(el => {
    const list = el.closest('.sess-list-pane')!.querySelector('.sess-list')!
    return list.getBoundingClientRect().top - el.getBoundingClientRect().bottom
  })).toBeGreaterThanOrEqual(0)

  await page.getByRole('button', { name: '加载更多会话' }).scrollIntoViewIfNeeded()
  await expect(page.locator('.sess-row')).toHaveCount(160)

  await filterList(page, 'Session 0000')
  await expect(page.locator('.sess-row')).toHaveCount(1)
  await expect(page.locator('.sess-title')).toHaveText('Session 0000')
})
