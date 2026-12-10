import { test, expect } from '@playwright/test'
import { bootUnlocked } from '../helpers'

for (const [width, height] of [[800, 600], [1280, 800]]) {
  test(`${width}px 登录与导入共用定高弹窗，切换方式不跳动，提交始终在底栏`, async ({ page }) => {
    await page.setViewportSize({ width, height })
    // 「添加账号」入口只在已有账号或读取失败时才出现，零账号种子点不到这颗钮
    await bootUnlocked(page, { settings: { codex_enabled: 'true', theme: width === 800 ? 'ink' : 'paper' }, codex: { accounts: [{ email: 'layout@example.com' }] } }, '/codex')
    const addAccount = page.getByRole('button', { name: '添加账号', exact: true })
    await addAccount.click()
    const auth = page.getByRole('dialog', { name: '添加 Codex 账号', exact: true })
    const initial = (await auth.boundingBox())!
    expect(initial.height).toBe(360)
    for (const name of ['API Key', '设备码', '浏览器登录']) {
      await auth.getByRole('tab', { name, exact: true }).click()
      if (name === 'API Key') await expect(auth.locator('#cx-key')).toBeFocused()
      expect((await auth.boundingBox())!.y).toBe(initial.y)
      expect((await auth.boundingBox())!.height).toBe(initial.height)
      await expect(auth.locator('.dialog-footer button').first()).toHaveText('取消')
    }
    await page.screenshot({ path: `.tmp/audit-20261020/fixed/auth-initial-${width}.png`, animations: 'disabled' })
    const importAccount = auth.getByRole('tab', { name: '导入凭据', exact: true })
    await importAccount.click()
    await expect(importAccount).toBeFocused()
    const dialog = page.getByRole('dialog', { name: '添加 Codex 账号', exact: true })
    const box = (await dialog.boundingBox())!
    for (const name of ['auth.json 文件', '粘贴 JSON', 'Token', '本机凭据', 'Token']) {
      await dialog.getByRole('tab', { name, exact: true }).click()
      expect((await dialog.boundingBox())!.y).toBe(box.y)
      expect((await dialog.boundingBox())!.height).toBe(360)
    }
    await dialog.getByRole('button', { name: 'Token 组合', exact: true }).click()
    await dialog.getByLabel('Refresh Token（可选）', { exact: true }).fill('synthetic-refresh')
    await expect(dialog.getByRole('button', { name: '导入 Token', exact: true })).toBeInViewport()
    const footer = (await dialog.locator('.dialog-footer').boundingBox())!
    const button = (await dialog.getByRole('button', { name: '导入 Token', exact: true }).boundingBox())!
    expect(button.y).toBeGreaterThanOrEqual(footer.y)
    await page.screenshot({ path: `.tmp/audit-20261020/fixed/import-token-${width}.png`, animations: 'disabled' })
    await dialog.getByRole('tab', { name: '粘贴 JSON', exact: true }).click()
    const jsonInput = dialog.locator('#cx-paste')
    const fonts = await jsonInput.evaluate(input => ({
      placeholder: getComputedStyle(input, '::placeholder').fontFamily,
      placeholderWeight: getComputedStyle(input, '::placeholder').fontWeight,
      input: getComputedStyle(input).fontFamily,
    }))
    expect(fonts.placeholder).toMatch(/^Inter/)
    expect(fonts.placeholderWeight).toBe('400')
    expect(fonts.input).toMatch(/^"Cascadia Code"/)
    await page.screenshot({ path: test.info().outputPath(`codex-import-json-${width}.png`), animations: 'disabled' })
    await dialog.getByRole('tab', { name: 'Token', exact: true }).click()
    await expect(dialog.getByLabel('Refresh Token（可选）', { exact: true })).toHaveValue('synthetic-refresh')
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(addAccount).toBeFocused()
    for (const close of ['取消', '关闭', '遮罩']) {
      await addAccount.click()
      await importAccount.click()
      await expect(dialog.getByRole('tab', { name: '导入凭据' })).toHaveAttribute('aria-selected', 'true')
      if (close === '遮罩') await page.locator('.dialog-overlay').click({ position: { x: 5, y: 5 } })
      else await dialog.getByRole('button', { name: close, exact: true }).click()
      await expect(dialog).toHaveCount(0)
      await expect(addAccount).toBeFocused()
    }
  })
}
