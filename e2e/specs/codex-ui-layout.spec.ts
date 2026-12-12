import { filterList } from '../search'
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

for (const [theme, width] of [['ink', 1040], ['paper', 800]] as const) {
  test(`${theme} 会话标题、目录、时间和用量在列表中分行对齐`, async ({ page }) => {
    await page.setViewportSize({ width, height: 670 })
    await page.clock.setFixedTime(new Date('2026-10-23T10:00:00Z'))
    const longProject = '很长的示例项目名称，用于检查目录截断时能否正常显示时间和 Token 用量'
    await bootUnlocked(page, {
      ...config,
      settings: { ...config.settings, theme },
      codex: { sessions: [{ ...config.codex.sessions[0], projectName: longProject }, config.codex.sessions[1]] },
    }, '/codex')
    await page.getByRole('button', { name: '会话', exact: true }).click()
    const row = page.locator(`.sess-row[data-sid="${sessionId}"]`)
    const title = row.locator('.session-list-title')
    const project = row.locator('.session-list-project')
    const time = row.locator('.session-list-time')
    const usage = row.locator('.session-list-token')
    await expect(title).toHaveCSS('font-size', '13px')
    await expect(title).toHaveCSS('font-weight', '500')
    await expect(project).toHaveCSS('font-size', '12px')
    const compactRow = page.locator('.sess-row[data-sid="second"]')
    expect((await compactRow.boundingBox())!.height).toBeLessThan(70)
    await expect(usage).toContainText('Token')
    await expect(usage).toHaveAttribute('title', /Token · 估算金额.*\$/)
    expect(await project.evaluate(el => el.scrollWidth > el.clientWidth)).toBe(true)
    expect(await time.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
    const [titleBox, projectBox, timeBox, usageBox] = await Promise.all([title, project, time, usage].map(el => el.boundingBox()))
    expect(projectBox!.y).toBeGreaterThanOrEqual(titleBox!.y + titleBox!.height)
    expect(projectBox!.y).toBe(timeBox!.y)
    expect(usageBox!.y).toBeGreaterThan(timeBox!.y)
    expect(usageBox!.x + usageBox!.width).toBeCloseTo(timeBox!.x + timeBox!.width)
    await row.hover()
    await expect(usage).toHaveCSS('visibility', 'visible')
    await page.mouse.move(5, 5)
    await page.screenshot({ path: test.info().outputPath('session-list.png'), animations: 'disabled' })
  })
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
  await page.setViewportSize({ width: 800, height: 670 })
  await bootUnlocked(page, config, '/codex')
  await page.getByRole('button', { name: '会话', exact: true }).click()
  const directory = page.getByRole('button', { name: '目录筛选', exact: true })
  await directory.click()
  await page.getByRole('menuitemradio', { name: /C:\/Code\/desko/ }).click()
  await filterList(page, '不存在的标题')
  await expect(page.getByText('当前目录没有匹配的会话', { exact: true })).toBeVisible()
  await expect(directory).toBeVisible()
  const clear = page.getByRole('button', { name: '清空此目录', exact: true })
  await expect(clear).toBeVisible()
  const directoryBox = (await directory.boundingBox())!
  const environment = page.getByRole('button', { name: '会话环境', exact: true })
  const environmentBox = (await environment.boundingBox())!
  expect(directoryBox).toMatchObject({ y: environmentBox.y, width: environmentBox.width })
  expect(directoryBox.x).toBeGreaterThanOrEqual(environmentBox.x + environmentBox.width)
  expect((await clear.boundingBox())!.y).toBeGreaterThanOrEqual(directoryBox.y + directoryBox.height)
  await page.getByRole('button', { name: '清空会话搜索', exact: true }).click()
  await expect(page.locator('.sess-row')).toHaveCount(2)
})

test('长目录菜单在锚点一侧限高，滚动时保持位置', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 500 })
  const sessions = Array.from({ length: 90 }, (_, index) => ({
    ...config.codex.sessions[0],
    sessionId: `project-${index}`,
    cwd: `C:/Code/project-${index}`,
    projectName: `project-${index}`,
  }))
  await bootUnlocked(page, { ...config, codex: { sessions } }, '/codex')
  await page.getByRole('button', { name: '会话', exact: true }).click()
  const directory = page.getByRole('button', { name: '目录筛选', exact: true })
  const menu = page.getByRole('menu').filter({ has: page.getByRole('menuitemradio', { name: '全部目录' }) })

  await directory.click()
  await expect(menu).toBeVisible()
  const upperAnchor = (await directory.boundingBox())!
  const below = (await menu.boundingBox())!
  expect(below.y).toBeCloseTo(upperAnchor.y + upperAnchor.height + 6)
  expect(below.height).toBe(320)
  expect(await menu.evaluate(el => el.scrollHeight > el.clientHeight)).toBe(true)
  await page.keyboard.press('Escape')

  await page.addStyleTag({ content: '.sess-filters { position: relative; z-index: 1; transform: translateY(190px); }' })
  await directory.click()
  await expect(menu).toBeVisible()
  const lowerAnchor = (await directory.boundingBox())!
  const above = (await menu.boundingBox())!
  expect(above.y).toBeGreaterThanOrEqual(8)
  expect(above.y + above.height).toBeCloseTo(lowerAnchor.y - 6)
  expect(above.height).toBeLessThan(320)
  await menu.evaluate(el => { el.scrollTop = el.scrollHeight })
  const last = menu.getByRole('menuitemradio').last()
  await expect(last).toBeInViewport({ ratio: 1 })
  expect(await menu.boundingBox()).toEqual(above)
  await last.click()
  await expect(menu).toHaveCount(0)
  await expect(page.locator('.sess-row')).toHaveCount(1)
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
