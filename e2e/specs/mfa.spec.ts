import { test, expect, Page } from '@playwright/test'
import { bootUnlocked, e2e, expectToast, openSettings, tipButton, visiblePane } from '../helpers'

const SEED = {
  // 验证码模块默认关，进页面 specs 得先把它打开
  settings: { mfa_enabled: 'true' },
  mfaTokens: [
    { issuer: 'GitHub', label: 'alice@example.com', secret: 'JBSWY3DPEHPK3PXP' },
    { issuer: 'Google', label: 'bob', digits: 8 },
  ],
}

function card(page: Page, issuer: string) {
  return page.locator('.mfa-card').filter({ has: page.locator(`.card-issuer:text-is("${issuer}")`) })
}

async function gotoMfa(page: Page, seed = SEED) {
  await bootUnlocked(page, seed, '/mfa')
  await expect(page.locator('.mfa-card')).toHaveCount(2)
}

test.describe('MFA 验证码', () => {
  test('开关默认关：没有侧栏入口，直达 /mfa 被带回小记页', async ({ page }) => {
    await bootUnlocked(page, {}, '/mfa')
    await expect(page).toHaveURL(/\/notes$/)
    await expect(page.locator('a.nav-item[href="/mfa"]')).toHaveCount(0)
    expect(await e2e.count(page, 'mfa_codes')).toBe(0)
  })

  test('设置里打开开关后侧栏立刻出现入口', async ({ page }) => {
    await bootUnlocked(page)
    await expect(page.locator('a.nav-item[href="/mfa"]')).toHaveCount(0)
    const dialog = await openSettings(page, 'modules')
    await visiblePane(dialog)
      .locator('.setting-item', { hasText: '验证码' })
      .locator('.switch-slider')
      .click()
    await expectToast(page, '验证码已开启')
    await dialog.locator('.dialog-close').click()
    await expect(page.locator('a.nav-item[href="/mfa"]')).toHaveCount(1)
  })

  test('导航进入后渲染 seed 令牌，码按位分组', async ({ page }) => {
    await bootUnlocked(page, SEED)
    await page.locator('a.nav-item[href="/mfa"]').click()
    await expect(page).toHaveURL(/\/mfa$/)
    // seed 时间倒序：Google（8 位）在前
    await expect(card(page, 'Google').locator('.card-code')).toHaveText('1234 5678')
    await expect(card(page, 'GitHub').locator('.card-code')).toHaveText('123 456')
    await expect(card(page, 'GitHub').locator('.card-label')).toHaveText('alice@example.com')
    await expect(card(page, 'GitHub').locator('.dot')).toHaveCSS('background-color', 'rgb(36, 41, 47)')
    await expect(card(page, 'GitHub').locator('.timer-text')).toHaveText(/\d+s/)
    expect(await e2e.count(page, 'mfa_codes')).toBeGreaterThanOrEqual(1)
  })

  test('进入过期警示后倒计时与进度同色，归零后刷新下一期', async ({ page }) => {
    await page.clock.install({ time: new Date('2026-12-04T10:00:18Z') })
    await page.clock.pauseAt(new Date('2026-12-04T10:00:19Z'))
    await gotoMfa(page)
    const token = card(page, 'GitHub')
    const timer = token.locator('.timer-text')
    const fill = token.locator('.mfa-progress-fill')
    await expect(timer).toHaveText('11s')
    await expect(token).not.toHaveClass(/expiring/)
    const border = await token.evaluate(el => getComputedStyle(el).borderColor)
    await page.clock.runFor(2_000)
    await expect(timer).toHaveText('9s')
    await expect(token).toHaveClass(/expiring/)
    await expect(token).not.toHaveCSS('border-color', border)
    await expect(fill).toHaveCSS('background-color', await timer.evaluate(el => getComputedStyle(el).color))
    await page.clock.runFor(9_000)
    await expect(timer).toHaveText('30s')
    await expect(token).not.toHaveClass(/expiring/)
    expect(await e2e.count(page, 'mfa_codes')).toBeGreaterThanOrEqual(2)
  })

  test('点击卡片复制验证码', async ({ page }) => {
    await page.addInitScript(() => {
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: {
          writeText: (t: string) => {
            ;(window as any).__COPIED__ = t
            return Promise.resolve()
          },
        },
      })
    })
    await gotoMfa(page)
    await card(page, 'GitHub').click()
    await expect.poll(() => page.evaluate(() => (window as any).__COPIED__)).toBe('123456')
    await expect(card(page, 'GitHub').locator('.card-copy')).toHaveText('已复制')
    await expectToast(page, '验证码已复制')
    await expect(card(page, 'GitHub').locator('.card-copy')).toHaveText('点击复制')
  })

  test('按服务名与账号筛选，清除无结果筛选后焦点回到搜索框', async ({ page }) => {
    await gotoMfa(page)
    const stage = page.locator('.stage-bar')
    const search = stage.getByRole('searchbox', { name: '按服务名或账号搜索' })
    await expect(stage.getByRole('heading', { name: '验证码', exact: true })).toBeVisible()
    await search.fill('  google  ')
    await expect(page.locator('.card-issuer')).toHaveText(['Google'])
    await search.fill('EXAMPLE.COM')
    await expect(page.locator('.card-issuer')).toHaveText(['GitHub'])
    await search.fill('missing')
    await expect(page.getByRole('heading', { name: '没有匹配的验证码' })).toBeVisible()
    await expect(stage.getByText('2 个令牌')).toBeVisible()
    await page.getByRole('button', { name: '清除筛选' }).click()
    await expect(search).toBeFocused()
    await expect(page.locator('.mfa-token')).toHaveCount(2)
  })

  test('otpauth 链接添加成功后列表刷新', async ({ page }) => {
    await gotoMfa(page)
    const trigger = page.getByRole('button', { name: '添加验证码', exact: true })
    await trigger.click()
    await expect(page.locator('.uri-box')).toBeFocused()
    await page.locator('.uri-box').fill(
      'otpauth://totp/Notion%3Acarol?secret=JBSWY3DPEHPK3PXP&issuer=Notion',
    )
    await page.getByRole('button', { name: '添加', exact: true }).click()
    await expectToast(page, '已添加')
    await expect(page.locator('.mfa-card')).toHaveCount(3)
    await expect(trigger).toBeFocused()
    const calls = await page.evaluate(() =>
      (window as any).__E2E__.invocations
        .filter((i: any) => i.cmd === 'mfa_add_uri')
        .map((i: any) => i.args.uri),
    )
    expect(calls).toHaveLength(1)
    expect(String(calls[0])).toContain('otpauth://totp/')
  })

  test('手输非法密钥：报后端文案且弹窗不关', async ({ page }) => {
    await gotoMfa(page)
    const trigger = page.getByRole('button', { name: '添加验证码', exact: true })
    await trigger.click()
    const dialog = page.getByRole('dialog', { name: '添加验证码' })
    await dialog.getByRole('tab', { name: '粘贴 otpauth URI' }).press('ArrowRight')
    await expect(dialog.getByRole('tab', { name: '手动输入密钥' })).toBeFocused()
    await dialog.getByLabel('账号标签').fill('dave')
    await dialog.getByLabel('Base32 密钥').fill('0000!!')
    await dialog.getByRole('button', { name: '添加', exact: true }).click()
    await expectToast(page, '密钥不是有效的 Base32 字符串')
    await expect(dialog).toBeVisible()
    expect(await e2e.count(page, 'mfa_codes')).toBeGreaterThanOrEqual(1)
    await page.keyboard.press('Escape')
    await expect(dialog).toBeHidden()
    await expect(trigger).toBeFocused()
  })

  test('删除走确认弹窗，确认后调 mfa_remove', async ({ page }) => {
    await gotoMfa(page)
    const gh = card(page, 'GitHub')
    const id = await page.evaluate(() =>
      (window as any).__E2E__.snapshot().mfa.find((t: any) => t.issuer === 'GitHub').id,
    )
    await gh.hover()
    const trigger = tipButton(gh, '删除')
    await trigger.click()
    await expect(page.locator('.confirm-dialog')).toBeVisible()
    await expect(page.locator('.confirm-dialog').getByRole('button', { name: '取消' })).toBeFocused()
    await page.keyboard.press('Escape')
    await expect(trigger).toBeFocused()
    expect(await e2e.count(page, 'mfa_remove')).toBe(0)
    await trigger.click()
    await page.locator('.confirm-dialog .btn-danger').click()
    await expect(page.locator('.mfa-card')).toHaveCount(1)
    const removed = await page.evaluate(() =>
      (window as any).__E2E__.invocations
        .filter((i: any) => i.cmd === 'mfa_remove')
        .map((i: any) => i.args.id),
    )
    expect(removed).toEqual([id])
  })

  test('识别图片按钮走文件选择并调 mfa_read_image', async ({ page }) => {
    await gotoMfa(page)
    await page.getByRole('button', { name: '添加验证码', exact: true }).click()
    await e2e.queueDialog(page, 'C:/e2e/qr.png')
    await page.getByRole('button', { name: '识别二维码图片' }).click()
    await expect
      .poll(() => e2e.count(page, 'mfa_read_image'))
      .toBe(1)
    const args = await page.evaluate(() =>
      (window as any).__E2E__.invocations
        .filter((i: any) => i.cmd === 'mfa_read_image')
        .map((i: any) => i.args.path),
    )
    expect(args).toEqual(['C:/e2e/qr.png'])
  })
})

test('验证码按服务和账号组合搜索，休眠跨过有效期后重新取码', async ({ page }) => {
  await page.clock.install({ time: new Date('2026-12-04T10:00:18Z') })
  await page.clock.pauseAt(new Date('2026-12-04T10:00:19Z'))
  await gotoMfa(page)
  await page.keyboard.press('Control+k')
  const search = page.getByRole('searchbox', { name: '按服务名或账号搜索' })
  await expect(search).toBeFocused()
  await search.fill('ＡＬＩＣＥ git')
  await expect(page.locator('.card-issuer')).toHaveText(['GitHub'])
  const before = await e2e.count(page, 'mfa_codes')
  await page.clock.fastForward(42_000)
  await expect.poll(() => e2e.count(page, 'mfa_codes')).toBeGreaterThan(before)
  await expect(page.locator('.timer-text')).toHaveText('29s')
})

test('刷新失败不显示或复制失效的验证码，重试成功后恢复', async ({ page }) => {
  await page.clock.install({ time: new Date('2026-12-04T10:00:18Z') })
  await page.clock.pauseAt(new Date('2026-12-04T10:00:19Z'))
  await gotoMfa(page)
  const token = card(page, 'GitHub')
  await page.evaluate(async () => {
    const path = '/src/services/api/mfa.ts'
    const { mfaApi } = await import(path)
    const codes = mfaApi.codes
    mfaApi.codes = async () => {
      mfaApi.codes = codes
      throw new Error('fixture unavailable')
    }
  })
  await page.clock.fastForward(11_000)
  await expect(token.locator('.card-copy-target')).toBeDisabled()
  await expect(token.locator('.card-code')).not.toContainText('123 456')
  await expect(token.locator('.card-copy')).toContainText('刷新失败')
  await page.clock.fastForward(5_000)
  await expect(token.locator('.card-copy-target')).toBeEnabled()
  await expect(token.locator('.card-code')).toHaveText('123 456')
})
