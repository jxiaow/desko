import { test, expect } from '@playwright/test'
import { bootUnlocked, startApp, e2e, openSettings, tipButton } from '../helpers'

test('口令保护升级未完成时提示旧格式解锁但不阻断操作', async ({ page }) => {
  await bootUnlocked(page, {}, '/notes')
  await e2e.emitEvent(page, 'auth-kdf-upgrade-warning', {})
  await expect(page.locator('.toast')).toContainText('口令保护升级未完成，已按原格式解锁')
  await expect(page.locator('.notes-page')).toBeVisible()
})

test('锁定会清除加密笔记的删除预览，重新解锁也不恢复撤销操作', async ({ page }) => {
  const auth = await bootUnlocked(page, {
    notes: [{ title: '私密', content_html: '<p>这段正文应随锁定收回</p>', encrypted: true }],
    notePassphrase: 'note-pass-123', noteOpen: true,
  }, '/notes')
  const memo = page.locator('.memo').first()
  await expect(memo).toContainText('这段正文应随锁定收回')
  await memo.hover()
  await tipButton(memo, '更多操作').click()
  await page.locator('.popover .pop-item:text-is("删除")').click()
  await expect(page.locator('.toast:has(.toast-action)')).toContainText('这段正文应随锁定收回')
  await e2e.emitEvent(page, 'tray-lock')
  await auth.expectUnlockPage()
  await expect(page.locator('.toast:has(.toast-action)')).toHaveCount(0)
  await expect(page.locator('body')).not.toContainText('这段正文应随锁定收回')
  await auth.unlock('e2e-master-123')
  await auth.expectUnlocked()
  await expect(page.locator('.toast:has(.toast-action)')).toHaveCount(0)
})

test('锁定会关闭设置弹窗，重新解锁也不会恢复旧弹窗', async ({ page }) => {
  const auth = await bootUnlocked(page)
  await openSettings(page, 'modules')
  await e2e.emitEvent(page, 'tray-lock')
  await auth.expectUnlockPage()
  await expect(page.locator('.settings-dialog')).toHaveCount(0)
  await auth.unlock('e2e-master-123')
  await auth.expectUnlocked()
  await expect(page.locator('.settings-dialog')).toHaveCount(0)
})

test('Codex 开关已开启时，锁屏仍拒绝直接 IPC 读取账号', async ({ page }) => {
  await startApp(page, { config: { settings: { codex_enabled: 'true' } } })
  await expect(page.locator('.unlock-page')).toBeVisible()
  const error = await page.evaluate(async () => {
    const path = '/src/services/api/codex.ts'
    const { codexApi } = await import(path)
    try { await codexApi.list(); return '' } catch (e) { return String(e) }
  })
  expect(error).toBe('应用已锁定')
})

const tasks = '<p>清单</p><ul data-type="taskList"><li data-type="taskItem" data-checked="false"><label><input type="checkbox"><span></span></label><div><p>待办</p></div></li></ul>'

test('快速勾选两条小记，两条任务状态都会保存', async ({ page }) => {
  await bootUnlocked(page, { notes: [{ title: '甲', content_html: tasks }, { title: '乙', content_html: tasks }] }, '/notes')
  // 摘要行不含任务控件，切换右侧阅读面，连续勾选两条笔记。
  for (const row of await page.locator('.memo').all()) {
    await row.press('Enter')
    await page.locator('.fs-view').getByRole('checkbox').check()
  }
  await expect.poll(() => e2e.count(page, 'update_note')).toBe(2)
  const snapshot = await e2e.snapshot(page)
  expect(snapshot.notes.filter((n: { content_html: string }) => n.content_html.includes('data-checked="true"'))).toHaveLength(2)
})

test('编辑加密小记后立即锁定，待保存内容先写入再收回密钥', async ({ page }) => {
  const auth = await bootUnlocked(page, {
    notes: [{ title: '清单', content_html: tasks, encrypted: true }],
    notePassphrase: 'note-pass-123', noteOpen: true,
  }, '/notes')
  await page.locator('.memo').press('Enter')
  await expect(page.locator('.fs-view input[type="checkbox"]')).toHaveCount(1)
  await page.evaluate(() => {
    ;(document.querySelector('.fs-view input[type="checkbox"]') as HTMLInputElement).click()
    ;(window as any).__E2E__.emitEvent('tray-lock')
  })
  await auth.expectUnlockPage()
  const snapshot = await e2e.snapshot(page)
  expect(snapshot.notes[0].cipher).toContain('data-checked="true"')
  expect(snapshot.unlocked).toBe(false)
  await expect(page.locator('.memo')).toHaveCount(0)
})

test('托盘锁定和解锁不停止或重启已运行的传输、隧道与 Web 访问', async ({ page }) => {
  const auth = await bootUnlocked(page, {
    settings: { fileshare_enabled: 'true', tunnel_enabled: 'true' },
    fileshare: { running: true, shareDirs: ['C:/fixture/shared'] },
    tunnel: { bound: true, alive: true, registered: true, pid: 424242 },
  }, '/fileshare')
  await page.evaluate(async () => {
    const path = '/src/services/api/webAccess.ts'
    const { webAccessApi } = await import(path)
    await webAccessApi.start({ port: 8420, lan: false })
  })
  const live = page.locator('.sys-status-pill')
  await expect(live).toContainText('2 项服务运行')
  await expect(page.locator('.web-running')).toBeVisible()
  await e2e.emitEvent(page, 'tray-lock')
  await auth.expectUnlockPage()
  await expect(live).toHaveCount(0)
  await expect(page.locator('.web-running')).toHaveCount(0)
  const snapshot = await e2e.snapshot(page)
  expect(snapshot.fileshare.running).toBe(true)
  expect(snapshot.tunnel).toMatchObject({ alive: true, pid: 424242 })
  await auth.unlock('e2e-master-123')
  await auth.expectUnlocked()
  await expect(live).toContainText('2 项服务运行')
  await expect(page.locator('.web-running')).toBeVisible()
  for (const cmd of ['fileshare_stop', 'tunnel_stop', 'web_access_stop', 'fileshare_start', 'tunnel_start']) {
    expect(await e2e.count(page, cmd)).toBe(0)
  }
  expect(await e2e.count(page, 'web_access_start')).toBe(1)
})

test('锁定时只移交运行中的额度定时器，账号列表和凭据不进入锁定参数', async ({ page }) => {
  const auth = await bootUnlocked(page, {
    settings: { codex_enabled: 'true', codex_quota_auto_refresh_minutes: '5', antigravity_enabled: 'true' },
    codex: { accounts: [{ email: 'work@example.com', plan_type: 'plus', hourly: 75, weekly: 80, current: true }] },
  }, '/codex')
  const lockArgs = () => page.evaluate(() => (window as any).__E2E__.invocations
    .filter((call: { cmd: string }) => call.cmd === 'lock').at(-1).args)
  await expect.poll(() => e2e.count(page, 'refresh_codex_quotas_batch')).toBeGreaterThan(0)
  await e2e.emitEvent(page, 'tray-lock')
  await auth.expectUnlockPage()
  expect(await lockArgs()).toEqual({ timers: { codex: 'page', agyDistro: null } })
  await auth.unlock('e2e-master-123')
  await auth.expectUnlocked()
  await page.evaluate(async () => {
    const path = '/e2e/mocks/backend.ts'
    const backend = (await import(path)).getBackend()
    const invoke = backend.invoke.bind(backend)
    backend.invoke = async (command: string, args: any) => {
      if (command !== 'antigravity_action') return invoke(command, args)
      if (args.request.action === 'list') return {
        accounts: [{ id: 'one', email: 'first@example.com', deleted: false, quota: null }],
        targets: { distros: [], runningDistros: [] },
      }
      return { version: '1.5.28', email: null, signedIn: false }
    }
  })
  await page.getByRole('link', { name: 'Antigravity', exact: true }).click()
  await expect(page.locator('.agy-page .acc-row')).toHaveCount(1)
  await e2e.emitEvent(page, 'tray-lock')
  await auth.expectUnlockPage()
  expect(await lockArgs()).toEqual({ timers: { codex: null, agyDistro: '' } })
})
