import { expect, test } from '@playwright/test'
import { bootUnlocked } from '../helpers'

for (const theme of ['paper', 'ink']) {
  test(`${theme} 工作区聚焦与悬停不改变布局`, async ({ page }) => {
    await page.clock.setFixedTime(new Date('2026-11-04T10:00:08Z'))
    await page.setViewportSize({ width: 1040, height: 740 })
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await bootUnlocked(page, {
      settings: { theme },
      notes: [{ title: '会前准备', content_html: '<p>确认试用反馈与交付时间。</p>' }],
    }, '/notes')

    const sheet = page.locator('.workspace-surface')
    await expect(sheet).toHaveCSS('margin-left', '0px')
    await expect(sheet).toHaveCSS('margin-right', '0px')
    await expect(page.locator('.workspace-page-count')).toContainText('1 条')
    await expect(page.locator('.nav-item.active .nav-count')).toHaveText('1')
    const search = page.locator('#workspace-page-toolbar .search-box').first()
    const input = search.locator('input')
    await expect(input).toBeVisible()
    await expect(search.locator('.search-kbd')).toBeVisible()
    const searchBox = await search.boundingBox()
    await input.hover()
    const searchBorder = await search.evaluate(el => getComputedStyle(el).borderTopColor)
    await page.keyboard.press('Tab')
    await input.focus()
    await expect(input).toBeFocused()
    await expect(input).toHaveCSS('outline-style', 'none')
    await expect(search).not.toHaveCSS('border-top-color', searchBorder)
    expect(await search.boundingBox()).toEqual(searchBox)

    const editor = page.getByRole('region', { name: '小记工作区' })
    const memo = page.locator('.memo').first()
    for (const card of [editor, memo]) {
      const before = await card.boundingBox()
      const shadow = await card.evaluate(el => getComputedStyle(el).boxShadow)
      await card.hover()
      await expect(card).toHaveCSS('transform', 'none')
      await expect(card).toHaveCSS('box-shadow', shadow)
      expect(await card.boundingBox()).toEqual(before)
    }
  })

  test(`${theme} 验证码颜色与表单聚焦不改变布局`, async ({ page }) => {
    await page.clock.setFixedTime(new Date('2026-11-04T10:00:08Z'))
    await page.setViewportSize({ width: 1040, height: 740 })
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await bootUnlocked(page, {
      settings: { theme, mfa_enabled: 'true' },
      mfaTokens: [
        { issuer: 'GitHub', label: 'alice@example.invalid' },
        { issuer: 'Cloudflare', label: 'work@example.invalid' },
        { issuer: 'Notion', label: 'docs@example.invalid' },
      ],
    }, '/mfa')
    const cards = page.locator('.mfa-card')
    await expect(cards).toHaveCount(3)
    const card = cards.first()
    await expect(card.locator('.card-issuer')).toHaveCSS('font-weight', '600')
    const primary = await card.locator('.card-issuer').evaluate(el => getComputedStyle(el).color)
    await expect(card.locator('.card-code')).toHaveCSS('color', primary)
    await expect(card.locator('.card-label')).not.toHaveCSS('color', primary)
    const tiles = await cards.locator('.mfa-tile').evaluateAll(items => items.map(el => getComputedStyle(el).backgroundColor))
    expect(new Set(tiles).size).toBeGreaterThan(1)

    await page.getByRole('button', { name: '添加验证码', exact: true }).click()
    const overlay = page.locator('.dialog-overlay')
    await expect(overlay).toHaveCSS('backdrop-filter', 'blur(6px)')
    await page.getByRole('tab', { name: '手动输入密钥' }).click()
    const field = page.getByLabel('服务名称')
    const fieldBox = await field.boundingBox()
    const fieldBorder = await field.evaluate(el => getComputedStyle(el).borderBottomColor)
    await page.keyboard.press('Tab')
    await field.focus()
    await expect(field).toBeFocused()
    await expect(field).toHaveCSS('outline-style', 'none')
    await expect(field).not.toHaveCSS('border-bottom-color', fieldBorder)
    await expect(field).toHaveCSS('border-bottom-width', '1px')
    expect(await field.boundingBox()).toEqual(fieldBox)
  })
}
