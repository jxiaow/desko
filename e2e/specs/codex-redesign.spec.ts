import { expect, test } from '@playwright/test'
import { bootUnlocked } from '../helpers'
import { webApp } from '../web-helpers'
import { WORKSPACE_ACCENTS } from '../../src/services/theme'

const now = new Date('2026-12-04T12:02:00')
const seed = {
  settings: { codex_enabled: 'true', codex_quota_auto_refresh_minutes: '0' },
  codex: {
    accounts: [
      {
        email: 'workspace.account@example.invalid', account_name: '开发工作区',
        plan_type: 'pro', tags: ['研发', '工作'], current: true, hourly: 82, weekly: 68,
        subscription_until: '2026-12-18T14:30:00',
        quota: {
          hourly_reset_time: new Date('2026-12-04T15:14:00').getTime() / 1000,
          weekly_reset_time: new Date('2026-12-08T09:00:00').getTime() / 1000,
          reset_credits_available: 2,
        },
      },
      { email: 'backup@example.invalid', plan_type: 'plus', hourly: 14, weekly: 42, reauth: true },
    ],
    sessions: [
      { sessionId: 'design', title: '核对 800 × 600 窗口中的会话详情', cwd: 'C:/Work/Desko', model: 'gpt-5.4', daysAgo: 0, hoursAgo: 1, input: 33000, cached: 11000, output: 4200 },
      { sessionId: 'layout', title: '检查移动端布局和长标题的显示', cwd: 'C:/Work/Other', daysAgo: 1, model: 'gpt-5.4', input: 6000, output: 1000 },
    ],
  },
}

for (const [width, height] of [[1040, 670], [800, 600], [390, 844]]) {
  for (const theme of ['paper', 'ink']) {
    test(`Codex 四个子页在 ${width} × ${height} · ${theme} 下覆盖 12 个强调色`, async ({ page }, testInfo) => {
      await page.setViewportSize({ width, height })
      await page.clock.setFixedTime(now)
      const config = { ...seed, settings: { ...seed.settings, theme } }
      if (width === 390) {
        const app = await webApp(page, config, '/codex')
        await app.login('.codex-content')
        // Web 首绘时尚未认证，从应用的外观入口切换测试底色。
        await page.evaluate(async theme => {
          const { chooseTheme } = await import('/src/services/theme.ts' as string)
          await chooseTheme(theme)
        }, theme)
      } else {
        await bootUnlocked(page, config, '/codex')
      }
      await expect(page.locator('html')).toHaveAttribute('data-base', theme === 'paper' ? 'light' : 'dark')
      const stage = page.locator('.workspace-head.stage-bar')
      const nav = stage.getByRole('navigation', { name: 'Codex 视图' })
      const checkToolbar = async (labels: string[], searchCount: number) => {
        await expect(stage.locator('.page-actions > button')).toHaveText(labels)
        await expect(stage.getByRole('textbox')).toHaveCount(searchCount)
      }
      await expect(stage.getByRole('heading', { name: 'Codex', exact: true })).toBeVisible()
      await expect(page.locator('.titlebar').getByRole('navigation', { name: 'Codex 视图' })).toHaveCount(0)
      await expect(nav.getByRole('button')).toHaveText(['账号', '会话', '用量', '回收站'])

      for (const [tab, actions, search, visible] of [
        ['账号', ['选择', '刷新配额', '添加账号'], 1, '.hero-deck'],
        ['会话', ['刷新'], 1, '.sess-list'],
        ['用量', ['重新统计', '分享图片'], 0, '.usg-overview'],
        ['回收站', ['刷新'], 0, '.thr-view'],
      ] as const) {
        await nav.getByRole('button', { name: tab, exact: true }).click()
        await expect(page.locator(visible)).toBeVisible()
        await checkToolbar([...actions], search)
        const palette = await page.evaluate((accents) => {
          const root = document.documentElement
          const stage = document.querySelector<HTMLElement>('.workspace-page-toolbar')!
          const content = document.querySelector<HTMLElement>('.codex-content')!
          const nav = stage.querySelector<HTMLElement>('.cx-tabs')!
          return accents.map(accent => {
            root.dataset.accent = accent
            const bar = stage.getBoundingClientRect()
            const controls = Array.from(stage.querySelectorAll<HTMLElement>('.cx-tabs button, .cx-band-controls button, .cx-band-controls input'))
              .filter(el => el.offsetWidth > 0)
            return {
              accent: getComputedStyle(root).getPropertyValue('--accent').trim(),
              fits: content.scrollWidth <= content.clientWidth + 1 && controls.every(el => {
                const rect = el.getBoundingClientRect()
                return rect.left >= bar.left - 1 && rect.right <= bar.right + 1 &&
                  (el.tagName === 'INPUT' || getComputedStyle(el).whiteSpace === 'nowrap')
              }),
              tabsFit: nav.scrollWidth <= nav.clientWidth + 1,
            }
          })
        }, WORKSPACE_ACCENTS.map(accent => accent.id))
        expect(new Set(palette.map(item => item.accent)).size).toBe(12)
        expect(palette.every(item => item.fits && item.tabsFit)).toBe(true)
        if (process.env.CODEX_SCREENSHOTS) await page.screenshot({ path: testInfo.outputPath(`${tab}.png`), animations: 'disabled' })
      }
    })
  }
}

test('800 × 600 窗口中十项账号菜单留出 8px 安全边距', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 })
  await bootUnlocked(page, {
    ...seed,
    codex: {
      ...seed.codex,
      switchUx: { wsl: { targets: [{ distro: 'Ubuntu', user: 'dev', email: seed.codex.accounts[0].email }] } },
    },
  }, '/codex')
  await expect(page.locator('.acc-row .badge.wsl')).toBeVisible()
  await page.locator('.acc-row .acc-more').first().click()
  const menu = page.locator('.codex-account-menu')
  await expect(menu.getByRole('button')).toHaveCount(10)
  const box = (await menu.boundingBox())!
  expect(box.x).toBeGreaterThanOrEqual(8)
  expect(box.y).toBeGreaterThanOrEqual(8)
  expect(box.x + box.width).toBeLessThanOrEqual(792)
  expect(box.y + box.height).toBeLessThanOrEqual(592)
})

for (const keepFiveHours of [true, false]) {
  const windowLabel = keepFiveHours ? '5 小时额度' : '7 天额度'
  test(`账号实测 100% → 47% 时，${windowLabel}实际画出下降`, async ({ page }, testInfo) => {
    await page.clock.setFixedTime(now)
    await bootUnlocked(page, {
      ...seed,
      codex: {
        ...seed.codex,
        accounts: [{ ...seed.codex.accounts[0], hourly: 100, weekly: 100 }],
      },
    }, '/codex')
    const chart = page.locator('.cx-quota-trend')
    await expect(chart).toHaveAttribute('aria-label', /^5 小时额度 100% · 首次读数/)
    await expect(chart.locator('circle')).toHaveCount(1)
    await expect(chart.locator('polyline')).toHaveCount(0)
    await page.evaluate(async keepFiveHours => {
      const { codexApi } = await import('/src/services/api/codex.ts' as string)
      const originalList = codexApi.list
      codexApi.list = async () => (await originalList()).map((account: { quota: unknown }) => ({
        ...account,
        quota: {
          ...(account.quota as object),
          hourly_window_present: keepFiveHours,
          weekly_window_present: true,
          hourly_percentage: 47,
          weekly_percentage: 47,
        },
      }))
    }, keepFiveHours)
    await page.getByRole('button', { name: '刷新配额', exact: true }).click()
    await expect(chart).toHaveAttribute('aria-label', new RegExp(`${windowLabel}趋势：100% → 47%`))
    await expect(page.locator('.cx-hero-reading > .mono')).toHaveText('47%')
    await expect(chart.locator('polygon')).toHaveCount(1)
    const points = (await chart.locator('polyline').getAttribute('points'))!.split(' ')
    expect(points).toHaveLength(2)
    expect(Number(points[0].split(',')[1])).toBeLessThan(Number(points[1].split(',')[1]))
    if (process.env.CODEX_SCREENSHOTS && keepFiveHours) {
      await page.getByRole('region', { name: '实时额度仪表' }).screenshot({
        path: testInfo.outputPath('trend-100-to-47.png'),
      })
    }
  })
}

test('没有 5 小时额度的账号绘制周额度，切换账号各自保留采样', async ({ page }) => {
  await page.clock.setFixedTime(now)
  await bootUnlocked(page, {
    ...seed,
    codex: {
      ...seed.codex,
      accounts: [
        ...seed.codex.accounts,
        {
          email: 'weekly@example.invalid', plan_type: 'prolite', hourly: 72,
          quota: { hourly_window_present: true, hourly_window_minutes: 10080, weekly_window_present: false },
        },
        { email: 'unavailable@example.invalid', quota: null },
      ],
    },
  }, '/codex')
  const hero = page.getByRole('region', { name: '实时额度仪表' })
  const chart = hero.locator('.cx-quota-trend')
  const select = (email: string) => page.getByRole('button', { name: email, exact: true }).click()
  await select('weekly@example.invalid')
  await expect(hero.locator('.cx-trend-label')).toHaveText('7 天额度 · 首次读数')
  await expect(chart).toHaveAttribute('aria-label', /^7 天额度 72% · 首次读数/)
  await page.getByRole('button', { name: '刷新配额', exact: true }).click()
  await expect(chart).toHaveAttribute('aria-label', /7 天额度趋势/)
  await select(seed.codex.accounts[0].email)
  await expect(chart).toHaveAttribute('aria-label', /5 小时额度趋势/)
  await select('weekly@example.invalid')
  await expect(chart).toHaveAttribute('aria-label', /7 天额度趋势/)
  await select('unavailable@example.invalid')
  await expect(chart).toHaveCount(0)
  await expect(hero.locator('.cx-trend-label')).toHaveText('暂无额度趋势')
})
