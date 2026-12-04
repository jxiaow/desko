import { test, expect } from '@playwright/test'
import { bootUnlocked, e2e, expectToast } from '../helpers'

test('强制刷新令牌需要确认，取消不刷新，确认只刷新一次', async ({ page }) => {
  await bootUnlocked(page, {
    settings: { codex_enabled: 'true' },
    codex: { accounts: [{ email: 'main@e2e.dev' }] },
  }, '/codex')
  const openRefresh = async () => {
    await page.locator('.acc-more').click()
    await page.getByRole('button', { name: '强制刷新令牌', exact: true }).click()
  }
  await openRefresh()
  const confirm = page.locator('.confirm-dialog')
  await expect(confirm).toContainText('main@e2e.dev')
  expect(await e2e.count(page, 'force_refresh_codex_tokens')).toBe(0)
  await page.keyboard.press('Escape')
  await expect(confirm).toHaveCount(0)
  expect(await e2e.count(page, 'force_refresh_codex_tokens')).toBe(0)
  await openRefresh()
  await confirm.getByRole('button', { name: '确定', exact: true }).click()
  await expectToast(page, '令牌已刷新')
  expect(await e2e.count(page, 'force_refresh_codex_tokens')).toBe(1)
})

test('API Key 账号没有不适用的刷新登录令牌入口', async ({ page }) => {
  await bootUnlocked(page, {
    settings: { codex_enabled: 'true' },
    codex: { accounts: [{ email: 'key@e2e.dev', auth_mode: 'apikey' }] },
  }, '/codex')
  await page.locator('.acc-more').click()
  await expect(page.getByRole('button', { name: '强制刷新令牌', exact: true })).toHaveCount(0)
  await expect(page.getByRole('button', { name: '刷新账号信息', exact: true })).toBeVisible()
})

test('账号删除确认从更多菜单打开，按 Esc 后归还焦点', async ({ page }) => {
  await bootUnlocked(page, {
    settings: { codex_enabled: 'true' },
    codex: { accounts: [{ email: 'delete@example.invalid' }] },
  }, '/codex')
  const menu = page.getByRole('button', { name: '更多操作', exact: true })
  await menu.click()
  await page.getByRole('button', { name: '删除', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '删除账号', exact: true })
  await expect(dialog.getByRole('button', { name: '取消', exact: true })).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await expect(menu).toBeFocused()
})


test('导出凭据为 JSON 文件，取消确认或保存均不会读取凭据', async ({ page }) => {
  await bootUnlocked(page, {
    settings: { codex_enabled: 'true' },
    codex: { accounts: [{ email: 'export@example.invalid' }] },
  }, '/codex')
  await page.evaluate(() => navigator.clipboard.writeText('keep-clipboard'))
  const openExport = async () => {
    await page.locator('.acc-more').click()
    await page.getByRole('button', { name: '导出 JSON', exact: true }).click()
  }
  await openExport()
  const confirm = page.locator('.confirm-dialog')
  await expect(confirm).toContainText('令牌、API Key')
  expect(await e2e.count(page, 'export_codex_accounts')).toBe(0)
  await page.keyboard.press('Escape')
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('keep-clipboard')
  expect(await e2e.count(page, 'export_codex_accounts')).toBe(0)
  await openExport()
  await confirm.getByRole('button', { name: '确定', exact: true }).click()
  await expect.poll(() => e2e.count(page, 'dialog:save')).toBe(1)
  const descriptor = await page.evaluate(() => window.__E2E__!.invocations.find(call => call.cmd === 'dialog:save')!.args.descriptor)
  expect(descriptor).toMatchObject({ defaultPath: 'codex-account-export@example.invalid.json' })
  expect(await e2e.count(page, 'export_codex_accounts')).toBe(0)
  expect(await e2e.count(page, 'fs:writeFile')).toBe(0)

  const path = 'C:/exports/codex-accounts.json'
  await e2e.queueDialog(page, path)
  await openExport()
  await confirm.getByRole('button', { name: '确定', exact: true }).click()
  await expectToast(page, '已保存 1 个账号的 JSON')
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('keep-clipboard')
  const write = await page.evaluate(() => window.__E2E__!.invocations.find(call => call.cmd === 'fs:writeFile')!.args)
  expect(write.path).toBe(path)
  const accounts = JSON.parse(new TextDecoder().decode(Uint8Array.from(write.bytes as number[])))
  expect(accounts).toEqual([expect.objectContaining({ email: 'export@example.invalid' })])
  expect(await e2e.count(page, 'export_codex_accounts')).toBe(1)
})
