import { expect, test, type Locator, type Page } from '@playwright/test'
import { bootUnlocked, openSettings, visiblePane } from '../helpers'

const seed = {
  settings: {
    codex_enabled: 'true',
    codex_quota_auto_refresh_minutes: '0',
  },
  codex: { accounts: [] },
}

async function openHudGroup(page: Page): Promise<Locator> {
  await page.setViewportSize({ width: 1040, height: 900 })
  const dialog = await openSettings(page, 'hud')
  const group = visiblePane(dialog).locator('.quota-hud-settings')
  await group.scrollIntoViewIfNeeded()
  await expect(group).toBeVisible()
  return group
}

test('桌面挂件默认开，三款皮肤展示 1× 紧凑胶囊与选中皮肤的展开态，兔子默认选中', async ({ page }) => {
  await bootUnlocked(page, seed)
  const group = await openHudGroup(page)

  const toggle = group.getByRole('switch', { name: '桌面额度挂件' })
  await expect(toggle).toBeChecked()
  await expect(group.getByRole('switch', { name: '桌面小动作' })).toBeChecked()

  const skins = group.getByRole('radio')
  await expect(skins).toHaveCount(3)
  await expect(group.getByRole('radio', { name: /兔子/ })).toHaveAttribute('aria-checked', 'true')
  await expect(group.getByRole('radio', { name: /企鹅/ })).toHaveAttribute('aria-checked', 'false')
  await expect(group.getByRole('radio', { name: /蜗牛/ })).toHaveAttribute('aria-checked', 'false')

  const frames = group.locator('.hud-skin-frame')
  await expect(frames).toHaveCount(3)
  for (const frame of await frames.all()) {
    const box = await frame.boundingBox()
    expect(box?.width).toBe(152)
    expect(box?.height).toBe(76)
    const sprite = frame.locator('.sprite')
    const spriteBox = await sprite.boundingBox()
    expect(spriteBox?.width).toBe(148)
    expect(spriteBox?.height).toBe(62)
    await expect(frame.locator('.hud-compact-reading')).toContainText('68%')
    expect(await frame.evaluate((el) => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight)).toBe(true)
  }

  const expanded = group.locator('.hud-expanded-preview')
  await expect(expanded.locator('.sprite')).toHaveCSS('width', '316px')
  await expect(expanded.locator('.sprite')).toHaveCSS('height', '148px')
  await expect(expanded.locator('.hud-row1')).toContainText('68%')
  await group.getByRole('button', { name: '低额' }).click()
  await expect(expanded.locator('.hud-row1')).toContainText('8%')
  await expect(expanded.locator('.status-text')).toHaveText('额度偏低')
  await group.getByRole('button', { name: '锁定' }).click()
  await expect(expanded.locator('.hud-card-heading')).toContainText('应用已锁定')
  await expect(expanded.locator('.hud-usage-line')).toContainText('194.2万')
  await expect(frames.first().locator('.hud-compact-reading')).toContainText('68%')
  await group.getByRole('button', { name: '充沛' }).click()

  const picker = group.locator('.hud-skin-picker')
  expect(await picker.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true)
  await expect(group.locator('.hud-note')).toContainText('预览使用示例数据')
  await expect(group.locator('.hud-warning')).toHaveText('配额自动刷新已关闭，挂件额度不会自动更新。')

  await group.screenshot({ path: '.tmp/codex-hud-20261021/settings-preview.png' })
})

test('选企鹅后写入设置，关掉再开设置仍是企鹅；开关同理', async ({ page }) => {
  await bootUnlocked(page, seed)
  let group = await openHudGroup(page)

  await group.getByRole('radio', { name: /企鹅/ }).click()
  await expect(group.getByRole('radio', { name: /企鹅/ })).toHaveAttribute('aria-checked', 'true')
  await expect(group.getByRole('radio', { name: /兔子/ })).toHaveAttribute('aria-checked', 'false')

  const toggle = group.getByRole('switch', { name: '桌面额度挂件' })
  await toggle.locator('xpath=../span[@class="switch-slider"]').click()
  await expect(toggle).not.toBeChecked()

  const pinned = group.getByRole('switch', { name: '固定展开面板' })
  await pinned.locator('xpath=../span[@class="switch-slider"]').click()
  await expect(pinned).toBeChecked()

  const ambient = group.getByRole('switch', { name: '桌面小动作' })
  await ambient.locator('xpath=../span[@class="switch-slider"]').click()
  await expect(ambient).not.toBeChecked()

  const snapshot = await page.evaluate(() => (window as any).__E2E__.snapshot())
  expect(snapshot.settings.codex_hud_skin).toBe('penguin')
  expect(snapshot.settings.codex_hud_enabled).toBe('false')
  expect(snapshot.settings.codex_hud_pinned).toBe('true')
  expect(snapshot.settings.codex_hud_ambient).toBe('false')

  await page.locator('.settings-dialog .dialog-close').click()
  group = await openHudGroup(page)
  await expect(group.getByRole('radio', { name: /企鹅/ })).toHaveAttribute('aria-checked', 'true')
  await expect(group.getByRole('switch', { name: '桌面额度挂件' })).not.toBeChecked()
  await expect(group.getByRole('switch', { name: '固定展开面板' })).toBeChecked()
  await expect(group.getByRole('switch', { name: '桌面小动作' })).not.toBeChecked()
})

test('小动作开关默认开；读回的 false 会保留', async ({ page }) => {
  await bootUnlocked(page, { ...seed, settings: { ...seed.settings, codex_hud_ambient: 'false' } })
  const group = await openHudGroup(page)
  await expect(group.getByRole('switch', { name: '桌面小动作' })).not.toBeChecked()
})

test('启动时读回已保存的皮肤；正常刷新间隔不显示停更警告', async ({ page }) => {
  await bootUnlocked(page, {
    ...seed,
    settings: { ...seed.settings, codex_hud_skin: 'snail', codex_quota_auto_refresh_minutes: '5' },
  })
  const group = await openHudGroup(page)
  await expect(group.getByRole('radio', { name: /蜗牛/ })).toHaveAttribute('aria-checked', 'true')
  await expect(group.locator('.hud-warning')).toHaveCount(0)
})

test('已保存的隐藏选择会保留', async ({ page }) => {
  await bootUnlocked(page, { ...seed, settings: { ...seed.settings, codex_hud_enabled: 'false' } })
  const group = await openHudGroup(page)
  await expect(group.getByRole('switch', { name: '桌面额度挂件' })).not.toBeChecked()
})

test('额度挂件的独立设置可切换并记住 AGY，Codex 页签不再承载挂件设置', async ({ page }) => {
  await bootUnlocked(page, { ...seed, settings: { ...seed.settings, antigravity_enabled: 'true' } })
  let group = await openHudGroup(page)
  const source = group.getByRole('button', { name: 'Antigravity（AGY）', exact: true })
  await source.click()
  await expect(source).toHaveAttribute('aria-pressed', 'true')
  await expect(group.locator('.hud-expanded-preview .hud-card-heading')).toContainText('AGY')
  expect(await page.evaluate(() => (window as any).__E2E__.snapshot().settings.hud_source)).toBe('antigravity')
  const dialog = page.getByRole('dialog', { name: '设置' })
  await dialog.getByRole('group', { name: '模块配置' }).getByRole('button', { name: 'Codex', exact: true }).click()
  await expect(visiblePane(dialog).getByRole('switch', { name: '桌面额度挂件' })).toHaveCount(0)
  await dialog.locator('.dialog-close').click()
  group = await openHudGroup(page)
  await expect(group.getByRole('button', { name: 'Antigravity（AGY）', exact: true })).toHaveAttribute('aria-pressed', 'true')
  const both = group.getByRole('button', { name: '同时显示', exact: true })
  await both.click()
  await expect(both).toHaveAttribute('aria-pressed', 'true')
  const cards = group.locator('.hud-expanded-preview .hud-source-card')
  await expect(cards).toHaveCount(2)
  await expect(cards.first()).toContainText('68%')
  await expect(cards.last()).toContainText('53%')
  await expect(group.locator('.hud-skin-frame').first().locator('.hud-comparison-compact')).toContainText('AGY')
  expect(await page.evaluate(() => (window as any).__E2E__.snapshot().settings.hud_source)).toBe('both')
  await page.setViewportSize({ width: 800, height: 600 })
  expect(await group.locator('.hud-skin-picker').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  for (const card of await cards.all()) {
    expect(await card.evaluate(el => el.clientWidth === el.scrollWidth && el.clientHeight === el.scrollHeight)).toBe(true)
  }
  await group.locator('.hud-expanded-preview .sprite').screenshot({ path: '.tmp/antigravity-native-debug/hud-spacious-preview.png', animations: 'disabled' })
  await group.getByRole('button', { name: 'Codex', exact: true }).click()
  await expect(group.locator('.hud-expanded-preview .hud-source-card')).toHaveCount(0)
  await expect(group.locator('.hud-expanded-preview .hud-card-heading')).toContainText('Codex')
})
