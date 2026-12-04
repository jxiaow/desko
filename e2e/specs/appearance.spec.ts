import { test, expect } from '@playwright/test'
import { bootUnlocked, e2e, openSettings, expectToast, waitForToastGone } from '../helpers'

test.describe('统一外观状态', () => {
  test('深浅双卡、窗口材质和强调色在桌面宽度下对齐', async ({ page }, testInfo) => {
    await bootUnlocked(page)
    const dialog = await openSettings(page)
    const cards = dialog.locator('.theme-chip')
    await expect(cards).toHaveCount(2)
    for (const width of [800, 1280, 1920]) {
      await page.setViewportSize({ width, height: 760 })
      const [dark, light] = await Promise.all([cards.first().boundingBox(), cards.last().boundingBox()])
      expect(dark!.width).toBe(light!.width)
      expect(dark!.y).toBe(light!.y)
      const material = dialog.getByRole('group', { name: '窗口材质' })
      await expect(material).toBeVisible()
      const accents = dialog.getByRole('group', { name: '底色' })
      expect((await accents.boundingBox())!.y).toBeLessThan((await material.boundingBox())!.y)
      await dialog.screenshot({ path: testInfo.outputPath(`appearance-${width}.png`), animations: 'disabled' })
    }
  })

  test('外部入口切换时，已打开的设置同步更新且不重新读取外观', async ({ page }) => {
    let themeModuleUrl = ''
    page.on('request', (request) => {
      if (new URL(request.url()).pathname === '/src/services/theme.ts') themeModuleUrl = request.url()
    })
    await bootUnlocked(page)
    const reads = () => page.evaluate(() => (window as any).__E2E__.invocations.filter(
      (call: { cmd: string; args: { key?: string } }) => call.cmd === 'get_setting'
        && ['theme', 'accent', 'background_atmosphere'].includes(call.args.key ?? ''),
    ).length)
    const readCount = await reads()
    const dialog = await openSettings(page)

    expect(themeModuleUrl).not.toBe('')
    await page.evaluate(async (url) => {
      const theme = await import(/* @vite-ignore */ url)
      await theme.chooseTheme('ink')
      await theme.chooseAccent('rose')
      await theme.chooseBackgroundAtmosphere(false)
    }, themeModuleUrl)

    await expect(dialog.locator('.theme-chip.on .theme-chip-name')).toHaveText('曜石深色')
    await expect(dialog.getByRole('radio', { checked: true })).toHaveAccessibleName('玫瑰')
    await expect(dialog.getByRole('switch', { name: '背景氛围' })).toHaveCount(0)
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
    await expect(page.locator('html')).toHaveAttribute('data-atmosphere', 'off')
    expect((await e2e.snapshot(page)).settings).toMatchObject({ theme: 'ink', accent: 'rose', background_atmosphere: 'false' })
    expect(await reads()).toBe(readCount)
  })

  test('保存失败后重新打开设置，仍显示本次已生效的完整外观', async ({ page }) => {
    let settingsModuleUrl = ''
    page.on('request', (request) => {
      if (new URL(request.url()).pathname === '/src/services/api/settings.ts') settingsModuleUrl = request.url()
    })
    await bootUnlocked(page, { settings: { theme: 'paper', accent: 'ink', background_atmosphere: 'true' } })
    const dialog = await openSettings(page)
    expect(settingsModuleUrl).not.toBe('')
    await page.evaluate(async (url) => {
      const { settingsApi } = await import(/* @vite-ignore */ url)
      settingsApi.setSetting = async () => { throw new Error('test: storage unavailable') }
    }, settingsModuleUrl)

    await dialog.locator('.theme-chip', { hasText: '曜石深色' }).click()
    await expectToast(page, '保存失败，重启后将恢复原设置')
    await waitForToastGone(page)
    await dialog.locator('.settings-accent[data-accent-id="celadon"]').click()
    await expectToast(page, '保存失败，重启后将恢复原设置')
    await waitForToastGone(page)
    await page.keyboard.press('Escape')
    await expect(dialog).toBeHidden()

    const reopened = await openSettings(page)
    await expect(reopened.locator('.theme-chip.on .theme-chip-name')).toHaveText('曜石深色')
    await expect(reopened.getByRole('radio', { checked: true })).toHaveAccessibleName('绿')
    await expect(reopened.getByRole('switch', { name: '背景氛围' })).toHaveCount(0)
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
    await expect(page.locator('html')).toHaveAttribute('data-accent', 'celadon')
    expect((await e2e.snapshot(page)).settings).toMatchObject({ theme: 'paper', accent: 'ink', background_atmosphere: 'true' })
  })

  test('强调色随深浅底色切换，与全局强调色同步', async ({ page }) => {
    await bootUnlocked(page, { settings: { theme: 'paper', accent: 'rose' } })
    const dialog = await openSettings(page)
    const swatch = dialog.locator('.settings-accent[data-accent-id="rose"] .accent-dot')
    const lightColor = await swatch.evaluate(el => getComputedStyle(el).backgroundColor)
    await dialog.getByRole('button', { name: '曜石深色' }).click()
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
    await expect(swatch).not.toHaveCSS('background-color', lightColor)
    const globalAccent = await page.locator('html').evaluate(() => {
      const sample = document.createElement('div')
      sample.style.backgroundColor = 'var(--accent)'
      document.body.append(sample)
      const color = getComputedStyle(sample).backgroundColor
      sample.remove()
      return color
    })
    await expect(swatch).toHaveCSS('background-color', globalAccent)
  })
})
