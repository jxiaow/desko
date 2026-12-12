import { expect, test, type Page } from '@playwright/test'
import { bootUnlocked } from '../helpers'
import { webApp } from '../web-helpers'

const row = (page: Page, email: string) => page.locator(`.acc-row[data-email="${email}"]`)
const hero = (page: Page) => page.locator('.hero-deck')
async function preview(page: Page, email: string) {
  await row(page, email).locator('.acc-preview').click()
  await expect(hero(page)).toContainText(email)
  return hero(page)
}
const seed = {
  settings: { codex_enabled: 'true', codex_quota_auto_refresh_minutes: '0' },
  codex: { accounts: [
    { email: 'free@example.invalid', plan_type: 'free', hourly: 64, quota: { hourly_window_minutes: 10080, hourly_window_present: true, weekly_window_present: false } },
    { email: 'plus@example.invalid', plan_type: 'plus', hourly: 80, weekly: 35, quota: { hourly_window_minutes: 300, weekly_window_minutes: 10080, hourly_window_present: true, weekly_window_present: true } },
    { email: 'business@example.invalid', plan_type: 'business', quota: { hourly_window_present: false, weekly_window_present: false, raw_data: { spend_control: { individual_limit: { limit: '25000', used: '8000', remaining: '17000', remaining_percent: 68 } } } } },
    { email: 'empty@example.invalid', quota: { hourly_window_present: false, weekly_window_present: false } },
  ] },
}

test('各会员按接口实际窗口展示，不存在的窗口不显示 100%，Credits 使用真实总量', async ({ page }) => {
  await bootUnlocked(page, seed, '/codex')
  const free = row(page, 'free@example.invalid')
  await expect(free.locator('.q')).toHaveCount(1)
  await expect(free.locator('.q-tag')).toHaveText('周额度')
  await expect(free.getByRole('meter')).toHaveAttribute('aria-valuenow', '64')
  const plus = row(page, 'plus@example.invalid')
  await expect(plus.locator('.q-tag')).toHaveText(['5 小时额度', '周额度'])
  await expect(plus.locator('.q-when')).toHaveCount(2)
  const business = row(page, 'business@example.invalid')
  await expect(business.locator('.q')).toHaveCount(0)
  const businessHero = await preview(page, 'business@example.invalid')
  await expect(businessHero.locator('.credit-number')).toHaveText('17,000')
  await expect(businessHero.locator('.credit-total')).toHaveText('/ 总额度 25,000')
  await expect(businessHero.locator('.q-num')).toHaveText('68%')
  const empty = row(page, 'empty@example.invalid')
  await expect(empty.getByRole('meter')).toHaveCount(0)
  await expect(empty.locator('.q-when')).toHaveText('暂无配额')
})

test('不存在的窗口不会参与额度筛选和排序，按月 Credits 参与比较', async ({ page }) => {
  await bootUnlocked(page, seed, '/codex')
  await page.getByRole('button', { name: '账号排序', exact: true }).click()
  await page.getByRole('menuitemradio', { name: '可用配额优先', exact: true }).click()
  await expect(page.locator('.acc-row').first()).toHaveAttribute('data-email', 'business@example.invalid')
  await expect(page.locator('.acc-row').last()).toHaveAttribute('data-email', 'empty@example.invalid')
  await page.getByRole('button', { name: /^低配额/ }).click()
  await expect(page.locator('.acc-row')).toHaveCount(0)
})

test('周额度耗尽明确提示主窗口不可用，Pro 子档位使用不同标识', async ({ page }) => {
  await bootUnlocked(page, { settings: seed.settings, codex: { accounts: [
    { email: 'pro@example.invalid', plan_type: 'pro', hourly: 70, weekly: 0 },
    { email: 'lite@example.invalid', plan_type: 'prolite' },
    { email: 'max@example.invalid', plan_type: 'promax' },
  ] } }, '/codex')
  const pro = row(page, 'pro@example.invalid')
  await expect(pro.locator('.q-num')).toHaveText(['0%', '0%'])
  await expect(pro.locator('.blocked')).toHaveAttribute('title', '周额度用尽，暂不可用')
  await expect(hero(page).locator('.blocked')).toContainText('周额度用尽，暂不可用')
  await expect(pro.locator('.tier')).toHaveClass(/plan-pro$/)
  await expect(row(page, 'lite@example.invalid').locator('.tier')).toHaveText('PRO 100')
  await expect(row(page, 'max@example.invalid').locator('.tier')).toHaveText('PRO 500')
})

test('额外模型额度、零 Credits、仅余额和未提供额度的 API 账号不会丢失或冒充会员额度', async ({ page }) => {
  await bootUnlocked(page, { settings: seed.settings, codex: { accounts: [
    { email: 'spark@example.invalid', plan_type: 'pro', quota: { raw_data: { additional_rate_limits: [{ limit_name: 'Codex Spark', rate_limit: { primary_window: { used_percent: 35, limit_window_seconds: 18000, reset_at: 1801000000 } } }] } } },
    { email: 'zero@example.invalid', plan_type: 'business', quota: { hourly_window_present: false, weekly_window_present: false, raw_data: { spend_control: { individual_limit: { limit: 100, remaining: 0 } } } } },
    { email: 'balance@example.invalid', quota: { hourly_window_present: false, weekly_window_present: false, raw_data: { credits: { balance: '42' } } } },
    { email: 'api@example.invalid', auth_mode: 'apikey' as const, quota: null },
  ] } }, '/codex')
  await expect(row(page, 'spark@example.invalid').locator('[data-window="additional:0:primary"]')).toHaveCount(0)
  await expect(hero(page).locator('[data-window="additional:0:primary"] .q-num')).toHaveText('65%')
  await expect((await preview(page, 'zero@example.invalid')).locator('.credit-number')).toHaveText('0')
  const balance = await preview(page, 'balance@example.invalid')
  await expect(balance.locator('.credit-number')).toHaveText('42')
  await expect(balance.getByRole('meter')).toHaveCount(0)
  const api = row(page, 'api@example.invalid')
  await expect(api.locator('.tier')).toHaveText('API Key')
  await expect(api.locator('.acc-quota')).toContainText('按供应商计费')
  await expect(api.getByRole('meter')).toHaveCount(0)
})

test('800px 窗口下实际额度与批量操作仍可用', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 900 })
  await bootUnlocked(page, seed, '/codex')
  await page.getByRole('button', { name: '选择', exact: true }).click()
  await row(page, 'free@example.invalid').getByRole('button', { name: '选择 free@example.invalid', exact: true }).click()
  await expect(page.locator('.dock-count')).toHaveText('已选 1 条')
  expect(await page.locator('.content-inner').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  await page.getByRole('button', { name: '退出选择', exact: true }).click()
  await expect((await preview(page, 'business@example.invalid')).locator('.credit-number')).toHaveText('17,000')
})

test('重置日期直接显示本地时间，月额度与额外模型一致，用户 ID 不出现在卡片中', async ({ page }) => {
  await page.clock.setFixedTime(new Date('2026-10-14T04:00:00Z'))
  const reset = Date.parse('2026-10-14T05:30:00Z') / 1000
  await bootUnlocked(page, { settings: seed.settings, codex: { accounts: [
    { email: 'time@example.invalid', account_name: '时间测试', user_id: 'synthetic-user-id', hourly: 80, weekly: 60, quota: { hourly_reset_time: reset, weekly_reset_time: null, raw_data: {
      additional_rate_limits: [{ limit_name: 'Codex Spark', rate_limit: { primary_window: { used_percent: 35, limit_window_seconds: 18000, reset_at: reset } } }],
    } } },
    { email: 'monthly@example.invalid', plan_type: 'business', quota: { hourly_window_present: false, weekly_window_present: false, raw_data: {
      spend_control: { individual_limit: { limit: 100, remaining: 70, reset_at: reset } },
    } } },
  ] } }, '/codex')
  const localTime = await page.evaluate(timestamp => {
    const date = new Date(timestamp * 1000)
    const pad = (value: number) => String(value).padStart(2, '0')
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`
  }, reset)
  const times = page.locator('.acc-row .q-reset-at')
  await expect(times).toHaveText([`${localTime.slice(-5)} 重置`])
  await expect(hero(page).locator('[data-window="additional:0:primary"] .q-reset-at')).toContainText(localTime.slice(5))
  await expect((await preview(page, 'monthly@example.invalid')).locator('.credits .q-reset-at')).toContainText(localTime.slice(5))
  await expect(times.first()).toHaveAttribute('title', new RegExp(`重置 ${localTime}`))
  await expect(times.first()).toHaveAttribute('datetime', '2026-10-14T05:30:00.000Z')
  const account = row(page, 'time@example.invalid')
  await expect(account.locator('[data-window="weekly"] .q-when')).toHaveText('尚未提供重置时间')
  await expect(account).not.toContainText('用户 ID')
  await expect(account).not.toContainText('synthetic-user-id')
})

test('可重置次数随首个实际额度显示，只有周窗口或月 Credits 时仍保留', async ({ page }) => {
  await bootUnlocked(page, { settings: seed.settings, codex: { accounts: [
    { email: 'weekly-only@example.invalid', plan_type: 'free', quota: {
      hourly_window_present: false, weekly_window_present: true, weekly_window_minutes: 10080, reset_credits_available: 1,
    } },
    { email: 'monthly-only@example.invalid', plan_type: 'business', quota: {
      hourly_window_present: false, weekly_window_present: false, reset_credits_available: 2,
      raw_data: { spend_control: { individual_limit: { limit: 100, remaining: 70 } } },
    } },
  ] } }, '/codex')
  const weekly = row(page, 'weekly-only@example.invalid')
  await expect(weekly.locator('.q-when > span')).toHaveAttribute('title', /可重置 1 次/)
  await expect(hero(page).locator('.weekly-window .q-top .reset-credits')).toHaveText('可重置 1 次')
  await expect((await preview(page, 'monthly-only@example.invalid')).locator('.credits .reset-credits')).toHaveText('可重置 2 次')
})

const heroSeed = {
  settings: { codex_enabled: 'true', codex_quota_auto_refresh_minutes: '0' },
  codex: { accounts: [
    {
      email: 'current@example.invalid', current: true, hourly: 80, weekly: 60, plan_type: 'plus',
      subscription_until: '2026-12-18T14:30:00',
      quota: {
        hourly_reset_time: new Date('2026-12-04T15:14:00').getTime() / 1000,
        weekly_reset_time: new Date('2026-12-08T09:00:00').getTime() / 1000,
      },
    },
    { email: 'backup@example.invalid', hourly: 40, weekly: 12, plan_type: 'pro', subscription_until: '2026-12-07T12:00:00', quota: { weekly_reset_time: new Date('2026-12-09T18:37:00').getTime() / 1000 } },
    { email: 'expired@example.invalid', hourly: 100, weekly: 20, plan_type: 'plus', subscription_until: '2026-11-28T12:00:00' },
  ] },
}

test('桌面五列显示实时额度并支持键盘切换预览账号', async ({ page }) => {
  await page.setViewportSize({ width: 1040, height: 670 })
  await page.clock.setFixedTime(new Date('2026-12-04T12:02:00'))
  await bootUnlocked(page, heroSeed, '/codex')
  const hero = page.getByRole('region', { name: '实时额度仪表' })
  await expect(hero).toContainText('当前激活账号')
  await expect(hero).toContainText('current@example.invalid')
  await expect(hero.locator('.acc-preview-expiry')).toHaveText('12-18 到期 · 剩 14 天')
  await expect(hero.locator('.acc-preview-expiry')).toHaveAttribute('title', /2026-12-18 14:30/)
  await expect(hero.locator('[data-window="hourly"] .q-reset-at')).toHaveText('15:14 重置（3h 12m 后）')
  await expect(hero.locator('[data-window="weekly"] .q-reset-at')).toHaveText('12-08 09:00 重置（3 天后）')
  await expect(page.locator('.cx-account-head > span')).toHaveText(['账号', '订阅 / 到期', '5H 额度', '7D 额度', '操作'])
  await expect(page.locator('.cx-account-head')).toBeVisible()
  await expect(row(page, 'current@example.invalid').locator('.q-reset-at')).toHaveText(['15:14 重置', '12-08 重置'])
  await expect(row(page, 'expired@example.invalid').locator('.acc-subscription-time.expired')).toHaveText('已过期 6 天')
  const backup = page.locator('.acc-row[data-email="backup@example.invalid"]')
  await backup.getByRole('button', { name: 'backup@example.invalid' }).press('Enter')
  await expect(hero).toContainText('预览账号')
  await expect(hero.locator('.weekly-window .q-reset-at')).toContainText('12-09 18:37 重置')
  await expect(hero.locator('.acc-preview-expiry.expiring')).toHaveText('12-07 到期 · 剩 3 天')
  await expect(hero.getByRole('meter').first()).toHaveAttribute('aria-valuenow', '40')
  await expect(page.locator('.acc-row.is-current')).toHaveAttribute('data-email', 'current@example.invalid')
})

test('手机 Web 账号卡展示双额度重置、到期和账号操作', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.clock.setFixedTime(new Date('2026-12-04T12:02:00'))
  const app = await webApp(page, heroSeed, '/codex')
  await app.login('.codex-content')
  const backup = page.locator('.acc-row[data-email="backup@example.invalid"]')
  await expect(page.locator('.cx-account-head')).toBeHidden()
  const current = row(page, 'current@example.invalid')
  await expect(current.locator('.q-reset-at')).toHaveText(['15:14 重置', '12-08 重置'])
  await expect(current.locator('.acc-subscription-time')).toHaveText('12-18 · 剩 14 天')
  await expect(backup.getByRole('button', { name: '切换', exact: true })).toBeVisible()
  await expect(backup.getByRole('button', { name: '更多操作' })).toBeVisible()
  await expect.poll(() => backup.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
})
