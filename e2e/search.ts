import { expect, type Page } from '@playwright/test'

export async function filterList(page: Page, text: string, mode?: '会话标题' | '会话正文') {
  if (!text) {
    await page.getByRole('button', { name: '清除关键词筛选' }).click()
    return
  }
  await page.keyboard.press('Control+f')
  const panel = page.locator('.quick-nav')
  const input = panel.getByRole('combobox')
  await expect(input).toBeFocused()
  if (mode) await panel.getByRole('button', { name: mode, exact: true }).click()
  await input.fill(text)
  await panel.getByRole('button', { name: '筛选当前列表' }).click()
  await expect(panel).toBeHidden()
}
