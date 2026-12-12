import { test, expect } from '@playwright/test'
import { bootUnlocked } from '../helpers'
import { webApp } from '../web-helpers'

for (const theme of ['paper', 'ink']) {
  test(`${theme} 验证码空列表与有数据时保持相同页面背景`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await bootUnlocked(page, { settings: { mfa_enabled: 'true', theme }, mfaTokens: [] }, '/mfa')
    await expect(page.locator('.mfa-empty-state')).toBeVisible()
    await expect(page.locator('.stage-bar')).toContainText('0 个令牌')
    const backgrounds = () => page.evaluate(() => ['.app-root', '.workspace-surface', '.titlebar'].map(selector => {
      const style = getComputedStyle(document.querySelector(selector)!)
      return { color: style.backgroundColor, image: style.backgroundImage }
    }))
    const empty = await backgrounds()
    await page.screenshot({ path: `.tmp/mfa-background/${theme}-empty.png` })
    await page.getByRole('button', { name: '添加第一条', exact: true }).click()
    await page.locator('.uri-box').fill('otpauth://totp/Example:demo?secret=JBSWY3DPEHPK3PXP&issuer=Example')
    await page.getByRole('dialog', { name: '添加验证码' }).getByRole('button', { name: '添加', exact: true }).click()
    await expect(page.locator('.mfa-card')).toHaveCount(1)
    await expect(page.locator('.mfa-empty-state')).toHaveCount(0)
    await expect(page.locator('.stage-bar')).toContainText('1 个令牌')
    await expect(page.getByRole('button', { name: '添加验证码', exact: true })).toBeFocused()
    expect(await backgrounds()).toEqual(empty)
  })
}

for (const [width, height, theme] of [[800, 600, 'paper'], [1040, 670, 'ink']] as const) {
  test(`${width}×${height} ${theme} 服务与账号分行，八位验证码不挤压倒计时`, async ({ page }) => {
    await page.setViewportSize({ width, height })
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await bootUnlocked(page, { settings: { mfa_enabled: 'true', theme }, mfaTokens: [
      { issuer: 'GitHub', label: 'alice@example.com' },
      { issuer: 'Google Workspace', label: 'work.account@example.com', digits: 8 },
      { issuer: 'Microsoft Azure', label: 'administrator@example.com' },
      { issuer: 'Cloudflare', label: 'team@example.com' },
      { issuer: 'Notion', label: 'personal@example.com' },
      { issuer: 'GitLab', label: 'developer@example.com' },
    ] }, '/mfa')
    await expect(page.locator('.mfa-card')).toHaveCount(6)
    for (const card of await page.locator('.mfa-card').all()) {
      const name = (await card.locator('.card-issuer').boundingBox())!
      const account = (await card.locator('.card-label').boundingBox())!
      const code = (await card.locator('.card-code').boundingBox())!
      const timer = (await card.locator('.timer-text').boundingBox())!
      const progress = (await card.locator('.mfa-progress').boundingBox())!
      const token = (await card.boundingBox())!
      expect(account.y).toBeGreaterThanOrEqual(name.y + name.height)
      expect(timer.y + timer.height).toBeLessThanOrEqual(code.y)
      expect(progress.y + progress.height).toBeCloseTo(token.y + token.height - 1, 0)
      expect(await card.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
    }
    const first = page.locator('.mfa-card').filter({ has: page.getByRole('button', { name: '复制 GitHub 的验证码' }) })
    const code = await first.locator('.card-code').textContent()
    await first.getByRole('button', { name: '复制 GitHub 的验证码' }).press('Enter')
    await expect(first.locator('.card-copy')).toHaveText('已复制')
    await expect(first.locator('.card-code')).toHaveText(code!)
    await page.mouse.move(0, 0)
    await page.screenshot({ path: `.tmp/mfa-layout/${width}.png`, animations: 'disabled' })
    const stage = page.locator('.stage-bar')
    await expect(stage).toHaveCSS('height', '54px')
    const trigger = stage.getByRole('button', { name: '添加验证码', exact: true })
    await trigger.click()
    const dialog = page.getByRole('dialog', { name: '添加验证码' })
    await expect(dialog).toHaveCSS('width', '440px')
    await expect(dialog.getByRole('button', { name: '添加', exact: true })).toHaveCSS('height', '30px')
    await expect(page.locator('.mfa-overlay')).toHaveCSS('opacity', '1')
    await page.screenshot({ path: `.tmp/mfa-layout/${width}-dialog.png`, animations: 'disabled' })
  })
}

for (const [width, columns, theme] of [[390, 1, 'ink'], [600, 2, 'paper']] as const) {
  test(`Web ${width}px ${theme} 显示 ${columns} 列令牌与全屏表单`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 })
    await page.emulateMedia({ reducedMotion: 'reduce' })
    const app = await webApp(page, { settings: { theme }, mfaTokens: [
      { issuer: 'Google Workspace', label: 'long.account.name@example.com', digits: 8 },
      { issuer: 'Cloudflare', label: 'team@example.com' },
    ] }, '/mfa')
    await app.login('.mfa-grid')
    await page.evaluate(async theme => {
      const { chooseTheme } = await import('/src/services/theme.ts' as string)
      await chooseTheme(theme)
    }, theme)
    await expect(page.locator('html')).toHaveAttribute('data-base', theme === 'paper' ? 'light' : 'dark')
    const grid = page.locator('.mfa-grid')
    expect((await grid.evaluate(el => getComputedStyle(el).gridTemplateColumns)).split(' ')).toHaveLength(columns)
    const stage = page.locator('.stage-bar')
    await expect(stage).toHaveCSS('width', `${width}px`)
    const trigger = stage.getByRole('button', { name: '添加验证码', exact: true })
    const [title, search, add] = await Promise.all([
      stage.getByRole('heading', { name: '验证码' }).boundingBox(),
      stage.getByRole('searchbox').boundingBox(),
      trigger.boundingBox(),
    ])
    expect(search!.y).toBeGreaterThan(title!.y + title!.height)
    expect(search!.x + search!.width).toBeLessThan(add!.x)
    expect(add!.x + add!.width).toBeLessThanOrEqual(width)
    expect(await grid.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
    await page.screenshot({ path: `.tmp/mfa-layout/${width}.png`, animations: 'disabled' })
    await trigger.click()
    const dialog = page.getByRole('dialog', { name: '添加验证码' })
    expect(await dialog.boundingBox()).toEqual({ x: 0, y: 0, width, height: 844 })
    await expect(dialog.getByRole('tab', { name: '粘贴 otpauth URI' })).toHaveCSS('white-space', 'nowrap')
    await dialog.getByRole('tab', { name: '手动输入密钥' }).click()
    const issuer = dialog.getByLabel('服务名称')
    const account = dialog.getByLabel('账号标签')
    expect((await account.boundingBox())!.y).toBeGreaterThan((await issuer.boundingBox())!.y)
    await expect(page.locator('.mfa-overlay')).toHaveCSS('opacity', '1')
    await page.screenshot({ path: `.tmp/mfa-layout/${width}-dialog.png`, animations: 'disabled' })
    await issuer.fill('Example')
    await account.fill('demo')
    await dialog.getByLabel('Base32 密钥').fill('JBSWY3DPEHPK3PXP')
    await dialog.getByRole('button', { name: '添加', exact: true }).click()
    await expect(page.locator('.mfa-token')).toHaveCount(3)
    await expect(trigger).toBeFocused()
    expect(app.errors).toEqual([])
  })
}
