import { test, expect } from '@playwright/test'
import { bootUnlocked } from '../helpers'

for (const theme of ['paper', 'ink']) {
  test(`${theme} 标题栏与导航共享外壳，实色工作区贴合右边和底边`, async ({ page }) => {
    await page.setViewportSize({ width: 1040, height: 670 })
    await bootUnlocked(page, { settings: { theme, background_atmosphere: 'true' } }, '/entries')
    const titlebar = page.locator('.titlebar-outer')
    const sidebar = page.locator('#app-sidebar')
    const stage = page.locator('.workspace-surface')

    await expect(titlebar).toHaveCSS('height', '38px')
    await expect(titlebar).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
    await expect(sidebar).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
    await expect(stage).toHaveCSS('background-color', theme === 'ink' ? 'rgb(18, 20, 26)' : 'rgb(255, 255, 255)')
    await expect(stage).toHaveCSS('border-radius', '10px 0px 0px')
    await expect(page.locator('.aura-layer')).toHaveCount(0)

    for (const [width, height, rail] of [[1040, 670, 204], [800, 600, 56], [1360, 820, 204]]) {
      await page.setViewportSize({ width, height })
      await expect(sidebar).toHaveCSS('width', `${rail}px`)
      await expect.poll(() => stage.boundingBox()).toEqual({ x: rail, y: 38, width: width - rail, height: height - 38 })
      await expect(sidebar.getByRole('link', { name: '网址收藏' })).toBeVisible()
    }
  })
}
