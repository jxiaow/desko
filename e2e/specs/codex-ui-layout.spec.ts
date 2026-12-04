import { expect, test } from '@playwright/test'
import { bootUnlocked } from '../helpers'
import { webApp } from '../web-helpers'

const sessionId = '019a12fe-1324-7123-8213-3291052e3500'
const config = {
  settings: { codex_enabled: 'true', codex_quota_auto_refresh_minutes: '0' },
  codex: { sessions: [
    { sessionId, title: '检查会话列表与用量统计在手机和桌面窗口中的可读性', cwd: 'C:/Code/desko', projectName: 'desko', daysAgo: 0, hoursAgo: 1, input: 1230000, cached: 980000, output: 92000, model: 'gpt-5.4', turns: 27 },
    { sessionId: 'second', title: '修复窗口布局', cwd: 'C:/Code/desko', projectName: 'desko', daysAgo: 0, hoursAgo: 2, input: 180000, cached: 120000, output: 22000, model: 'gpt-5.4-mini', turns: 6 },
  ] },
}

for (const width of [1040, 1440]) {
  test(`${width}px 今日用量首屏能读到模型首行，图表刻度不随宽度缩放`, async ({ page }) => {
    await page.setViewportSize({ width, height: 670 })
    await page.clock.setFixedTime(new Date('2026-10-23T10:00:00Z'))
    await bootUnlocked(page, config, '/codex')
    await page.getByRole('button', { name: '用量', exact: true }).click()
    await expect(page.locator('.usg-model-row').first()).toBeInViewport({ ratio: 1 })
    const axisSize = await page.locator('.hour-x').first().evaluate(el => parseFloat(getComputedStyle(el).fontSize) * (el as SVGTextElement).getScreenCTM()!.a)
    expect(axisSize).toBeGreaterThanOrEqual(11)
    await expect(page.getByRole('heading', { level: 1 })).toHaveCount(1)
    expect(await page.locator('.content-inner').evaluate(el => el.scrollWidth > el.clientWidth)).toBe(false)
  })
}

test('手机 Web 会话标题独占正文行，刻度可读且每日明细无需横向查表', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.clock.setFixedTime(new Date('2026-10-23T10:00:00Z'))
  const app = await webApp(page, config, '/codex')
  await app.login('.content-inner')
  await page.getByRole('button', { name: '会话', exact: true }).click()
  const row = page.locator(`.sess-row[data-sid="${sessionId}"]`)
  await expect(row).toBeVisible()
  const title = await row.locator('.sess-title').boundingBox()
  const meta = await row.locator('.sess-meta').boundingBox()
  expect(title!.width).toBeGreaterThan(260)
  expect(meta!.y).toBeGreaterThanOrEqual(title!.y + title!.height)
  await row.click()
  const detail = page.getByRole('region', { name: '会话详情', exact: true })
  await expect(detail.getByRole('button', { name: /返回/ })).toBeFocused()
  await detail.getByRole('button', { name: '会话更多操作' }).click()
  await expect(page.getByRole('button', { name: '查看会话文件', exact: true })).toBeVisible()
  await page.keyboard.press('Escape')
  const bounds = await detail.boundingBox()
  expect(bounds).toMatchObject({ x: 0, y: 0, width: 390, height: 844 })
  await detail.getByRole('button', { name: /返回/ }).click()
  await expect(row).toBeFocused()
  await page.getByRole('button', { name: '用量', exact: true }).click()
  await expect(page.locator('.hour-x').first()).toBeVisible()
  const axisSize = await page.locator('.hour-x').first().evaluate(el => parseFloat(getComputedStyle(el).fontSize) * (el as SVGTextElement).getScreenCTM()!.a)
  expect(axisSize).toBeGreaterThanOrEqual(11)
  await page.getByRole('button', { name: '近 7 天', exact: true }).click()
  await page.getByRole('tab', { name: /每日明细/ }).click()
  await expect(page.locator('.usg-daily-body')).toBeVisible()
  expect(await page.locator('.usg-daily-body .usg-table-scroll').evaluate(el => el.scrollWidth > el.clientWidth)).toBe(false)
  expect(app.errors).toEqual([])
})

test('默认和窄桌面窗口保持紧凑五列以及固定操作列', async ({ page }) => {
  await page.setViewportSize({ width: 1040, height: 670 })
  const quota = { hourly_reset_time: 1801000000, weekly_reset_time: 1801100000 }
  await bootUnlocked(page, {
    settings: config.settings,
    codex: { accounts: [{ email: 'compact@example.invalid', account_name: '业务账号', hourly: 80, weekly: 66, quota }] },
  }, '/codex')
  const row = page.locator('.acc-row')
  for (const width of [1040, 900, 899, 800]) {
    await page.setViewportSize({ width, height: 670 })
    await expect(row.locator('.acc-acts')).toHaveCSS('width', '112px')
    await expect(row).toHaveCSS('border-top-left-radius', '0px')
    await expect(row).toHaveCSS('box-shadow', 'none')
    await expect(page.locator('.cx-account-head')).toBeVisible()
    expect((await row.boundingBox())?.height).toBeLessThanOrEqual(55)
  }
})

test('搜索无匹配结果时仍可操作已选目录', async ({ page }) => {
  await bootUnlocked(page, config, '/codex')
  await page.getByRole('button', { name: '会话', exact: true }).click()
  const directory = page.getByRole('button', { name: '目录筛选', exact: true })
  await directory.click()
  await page.getByRole('menuitemradio', { name: /C:\/Code\/desko/ }).click()
  await page.getByRole('textbox', { name: '搜索会话标题' }).fill('不存在的标题')
  await expect(page.getByText('当前目录没有匹配的会话', { exact: true })).toBeVisible()
  await expect(directory).toBeVisible()
  await expect(page.getByRole('button', { name: '清空此目录', exact: true })).toBeVisible()
  await page.getByRole('button', { name: '清空会话搜索', exact: true }).click()
  await expect(page.locator('.sess-row')).toHaveCount(2)
})

test('模型明细可复制完整会话 ID', async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (value: string) => { (window as any).__copiedUsageSessionId = value } } })
  })
  await page.clock.setFixedTime(new Date('2026-10-23T10:00:00Z'))
  await bootUnlocked(page, config, '/codex')
  await page.getByRole('button', { name: '用量', exact: true }).click()
  await page.locator('.usg-model-row[data-model="gpt-5.4"]').click()
  const copy = page.getByRole('button', { name: `复制会话 ID：${sessionId}`, exact: true })
  await expect(copy).toBeVisible()
  await copy.click()
  await expect.poll(() => page.evaluate(() => (window as any).__copiedUsageSessionId)).toBe(sessionId)
})
