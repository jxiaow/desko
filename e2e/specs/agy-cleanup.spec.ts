import { expect, test } from '@playwright/test'
import { bootUnlocked } from '../helpers'

test('pending AGY cleanup does not block startup or other modules', async ({ page }) => {
  await bootUnlocked(page, { settings: { antigravity_enabled: 'true', antigravity_quota_settings: '{"interval":0}' } }, '/notes')
  await page.evaluate(async () => {
    const path = '/e2e/mocks/backend.ts'
    const backend = (await import(/* @vite-ignore */ path)).getBackend()
    const invoke = backend.invoke.bind(backend)
    backend.invoke = async (command: string, args: any) => {
      if (command !== 'antigravity_action') return invoke(command, args)
      if (args.request.action === 'cleanupStatus') return false
      if (args.request.action === 'list') {
        return { accounts: [], cleanupPending: true, targets: { distros: [], runningDistros: [] } }
      }
      return {}
    }
  })
  const warning = page.getByText(/AGY 临时凭据清理尚未完成/)
  await expect(warning).toHaveCount(0)
  await page.getByRole('link', { name: 'Antigravity', exact: true }).click()
  await expect(warning).toBeVisible()
  await expect(warning).not.toContainText('重启')
  await expect(warning).toHaveCount(0)
  await expect(page.locator('.agy-page')).toBeVisible()
  await page.getByRole('link', { name: /笔记/ }).click()
  await expect(warning).not.toBeVisible()
})
