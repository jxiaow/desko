import { test, expect } from '@playwright/test'
import { bootUnlocked, e2e, E2E_PASSWORD, openSettings, startApp } from '../helpers'

for (const theme of ['paper', 'ink']) {
  for (const legacyAtmosphere of ['true', 'false']) {
    test(`${theme} 旧氛围设置 ${legacyAtmosphere} 不影响锁屏、舞台和弹窗表面`, async ({ page }) => {
      await page.setViewportSize({ width: 1040, height: 670 })
      await startApp(page, { config: { settings: { theme, background_atmosphere: legacyAtmosphere } } })
      const stageColor = theme === 'ink' ? 'rgb(18, 20, 26)' : 'rgb(255, 255, 255)'

      const lock = page.locator('.unlock-page')
      await expect(lock).toHaveCSS('background-color', stageColor)
      await expect(page.locator('.auth-shell')).toHaveCSS('border-radius', '0px')
      await expect(lock).toHaveCSS('background-image', /^radial-gradient/)
      await expect(page.locator('.titlebar-locked')).toHaveCSS('position', 'absolute')
      await expect(page.locator('.unlock-bg')).toHaveCount(0)
      await expect(lock.locator('.lock-time')).toHaveText(/\d{2}:\d{2}/)
      const quote = lock.locator('.lock-quote .auth-sr-only')
      const previousQuote = await quote.textContent()
      await lock.getByRole('button', { name: '切换题词' }).click()
      await expect(quote).not.toHaveText(previousQuote!)

      await page.locator('.unlock-input').fill(E2E_PASSWORD)
      await page.locator('.unlock-input').press('Enter')
      await expect(page.locator('.workspace-surface')).toHaveCSS('background-color', stageColor)
      const settings = await openSettings(page)
      await expect(settings).toHaveCSS('background-image', 'none')
      await expect(settings.getByRole('switch', { name: '背景氛围' })).toHaveCount(0)

      await settings.locator('.nav-tab', { hasText: '安全' }).click()
      await settings.getByRole('button', { name: '修改主密码' }).click()
      const passwordDialog = page.locator('.masterpw-dialog')
      await expect(passwordDialog).toHaveCSS('background-image', 'none')
      await expect(passwordDialog.locator('input').first()).toHaveCSS('background-image', 'none')
    })
  }
}

for (const theme of ['paper', 'ink']) {
  test(`${theme} 三档材质即时切换并保持舞台实底`, async ({ page }) => {
    await page.setViewportSize({ width: 1040, height: 670 })
    await bootUnlocked(page, { settings: { theme } })
    const root = page.locator('html')
    const shell = page.locator('.app-win')
    const stage = page.locator('.stage')
    const stageColor = theme === 'ink' ? 'rgb(18, 20, 26)' : 'rgb(255, 255, 255)'
    const solidColor = theme === 'ink' ? 'rgb(20, 21, 21)' : 'rgb(235, 235, 234)'
    await expect(page.locator('.titlebar')).toHaveCSS('height', '38px')
    await expect(page.locator('.sidebar')).toHaveCSS('width', '204px')
    await expect(stage).toHaveCSS('border-radius', '10px 0px 0px')

    const settings = await openSettings(page)
    const materials = settings.getByRole('group', { name: '窗口材质' })
    await expect(materials.getByRole('button', { name: '跟随系统' })).toHaveAttribute('aria-pressed', 'true')
    for (const [label, value, surface] of [
      ['纸感微噪点', 'paper', 'paper'],
      ['纯色分层', 'solid', 'solid'],
      ['跟随系统', 'system', 'paper'],
    ]) {
      await materials.getByRole('button', { name: label }).click()
      await expect(root).toHaveAttribute('data-window-material', surface)
      await expect(stage).toHaveCSS('background-color', stageColor)
      await expect.poll(async () => (await e2e.snapshot(page)).settings.window_material).toBe(value)
      if (surface === 'solid') await expect(shell).toHaveCSS('background-color', solidColor)
      else await expect(shell).toHaveCSS('background-image', /fractalNoise/)
    }
    await settings.getByRole('button', { name: '关闭', exact: true }).click()
    // 浏览器回归覆盖原生成功后的样式，Windows DWM 合成由桌面端负责。
    await root.evaluate(el => { el.dataset.windowMaterial = 'mica' })
    await expect(shell).toHaveCSS('background-image', 'none')
    await expect(shell).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
    await expect(stage).toHaveCSS('background-color', stageColor)
    await page.setViewportSize({ width: 800, height: 600 })
    await expect(page.locator('.sidebar')).toHaveCSS('width', '56px')
    await page.emulateMedia({ forcedColors: 'active' })
    await expect(shell).toHaveCSS('background-image', 'none')
    await expect(stage).toHaveCSS('background-color', await shell.evaluate(el => getComputedStyle(el).backgroundColor))
  })
}
