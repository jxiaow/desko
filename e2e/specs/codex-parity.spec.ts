import { test, expect, type Page } from '@playwright/test'
import { bootUnlocked, e2e, expectToast } from '../helpers'

const seed = {
  settings: { codex_enabled: 'true' },
  codex: { accounts: [
    { email: 'main@e2e.dev', account_name: '主力', plan_type: 'pro', current: true, hourly: 80, weekly: 60, tags: ['工作'] },
    { email: 'need@e2e.dev', reauth: true, plan_type: 'plus', hourly: 10, weekly: 80, tags: ['工作'] },
    { email: 'key@e2e.dev', auth_mode: 'apikey' as const, api_base_url: 'https://api.example.com/v1' },
  ] },
}

async function boot(page: Page) {
  await bootUnlocked(page, seed, '/codex')
  await expect(page.locator('.acc-row')).toHaveCount(3)
}

async function pick(page: Page, label: string, option: string) {
  await page.getByRole('button', { name: label, exact: true }).click()
  await page.getByRole('menuitemradio', { name: option, exact: true }).click()
}

for (const count of [0, 1, 2]) {
  test(`账号和会话有 ${count} 条数据时，搜索始终可用，额外筛选按需显示`, async ({ page }) => {
    await page.setViewportSize({ width: 800, height: 600 })
    await bootUnlocked(page, {
      settings: { codex_enabled: 'true' },
      codex: {
        accounts: seed.codex.accounts.slice(0, count),
        sessions: Array.from({ length: count }, (_, i) => ({ sessionId: `session-${i}`, title: `会话 ${i}`, cwd: 'C:\\demo' })),
      },
    }, '/codex')
    await expect(page.getByRole('button', { name: count ? '添加账号' : '添加第一个账号', exact: true })).toBeVisible()
    await expect(page.locator('.acc-row')).toHaveCount(count)
    const accountSearch = page.getByRole('textbox', { name: '搜索 Codex 账号' })
    await expect(accountSearch).toBeVisible()
    await expect(page.getByRole('button', { name: '账号排序', exact: true })).toHaveCount(count > 1 ? 1 : 0)
    await page.getByRole('button', { name: '会话', exact: true }).click()
    if (count) await expect(page.locator('.sess-row')).toHaveCount(count)
    else await expect(page.locator('.empty-title')).toHaveText('官方 Codex 还没有会话记录')
    await expect(page.getByRole('textbox', { name: '搜索会话标题' })).toBeVisible()
    await expect(page.locator('.session-search-box .chip')).toHaveText('标题')
    await expect(page.locator('#workspace-page-toolbar').getByRole('button', { name: '刷新', exact: true })).toBeVisible()
  })
}

test('删到只剩一条账号时收起筛选，并清除条件以显示剩余账号', async ({ page }) => {
  await bootUnlocked(page, { ...seed, codex: { accounts: seed.codex.accounts.slice(0, 2) } }, '/codex')
  await page.getByRole('textbox', { name: '搜索 Codex 账号' }).fill('main@')
  await page.locator('.acc-row .acc-more').click()
  await page.locator('.popover').getByRole('button', { name: '删除', exact: true }).click()
  await page.locator('.confirm-dialog').getByRole('button', { name: '确定', exact: true }).click()
  await expect(page.locator('.acc-row')).toHaveCount(1)
  await expect(page.locator('.acc-row')).toHaveAttribute('data-email', 'need@e2e.dev')
  await expect(page.getByRole('textbox', { name: '搜索 Codex 账号' })).toHaveValue('')
  await expect(page.locator('.filter-reset')).toHaveCount(0)
})

test('删到只剩一条会话时清空搜索条件，并显示剩余会话', async ({ page }) => {
  await bootUnlocked(page, {
    ...seed,
    codex: { ...seed.codex, sessions: [
      { sessionId: 'one', title: '需要删除', cwd: 'C:\\demo' },
      { sessionId: 'two', title: '保留会话', cwd: 'C:\\demo' },
    ] },
  }, '/codex')
  await page.getByRole('button', { name: '会话', exact: true }).click()
  await page.getByRole('textbox', { name: '搜索会话标题' }).fill('需要删除')
  await page.locator('.sess-row[data-sid="one"]').click()
  await page.locator('.sess-detail .trash-btn').click()
  await page.locator('.confirm-dialog').getByRole('button', { name: '确定', exact: true }).click()
  await expect(page.getByRole('textbox', { name: '搜索会话标题' })).toHaveValue('')
  await expect(page.locator('.sess-summary-strip')).toContainText('1 条')
  await expect(page.locator('.sess-title')).toHaveText('保留会话')
})

test('账号可以用邮箱搜索，并叠加状态和标签筛选', async ({ page }) => {
  await boot(page)
  await page.getByRole('textbox', { name: '搜索 Codex 账号' }).fill(' MAIN@ ')
  await expect(page.locator('.acc-row')).toHaveCount(1)
  await expect(page.locator('.hero-deck')).toContainText('主力')
  await expect(page.locator('.cx-filter-count')).toContainText('1 / 3')
  await expect(page.getByRole('button', { name: '账号排序', exact: true })).toBeVisible()
  await page.getByRole('textbox', { name: '搜索 Codex 账号' }).fill('没有匹配的账号')
  await expect(page.locator('.acc-row')).toHaveCount(0)
  await expect(page.getByRole('textbox', { name: '搜索 Codex 账号' })).toBeVisible()
  await expect(page.getByRole('button', { name: '账号排序', exact: true })).toBeVisible()
  await page.getByRole('button', { name: '清除账号搜索' }).click()
  await pick(page, '账号排序', '#工作')
  await page.getByRole('group', { name: '快捷筛选' }).getByRole('button', { name: /^需处理/ }).click()
  await expect(page.locator('.acc-row')).toHaveCount(1)
  await expect(page.locator('.acc-row')).toHaveAttribute('data-email', 'need@e2e.dev')
  await page.locator('.filter-reset').click()
  await expect(page.locator('.acc-row')).toHaveCount(3)
  await pick(page, '账号排序', '可用配额优先')
  await expect(page.locator('.acc-row').first()).toHaveAttribute('data-email', 'key@e2e.dev')
  await expect(page.locator('.acc-row').last()).toHaveAttribute('data-email', 'need@e2e.dev')
})

test('筛选结果的全选只增加当前可见账号，导出不夹带其他账号', async ({ page }) => {
  await boot(page)
  await page.getByRole('textbox', { name: '搜索 Codex 账号' }).fill('工作')
  await page.getByRole('button', { name: '选择', exact: true }).click()
  await page.locator('.acc-row .pick-box').first().click()
  await page.getByRole('button', { name: '全选筛选结果', exact: true }).click()
  await expect(page.locator('.dock-count')).toHaveText('已选 2 条')
  await page.getByRole('button', { name: '导出所选 JSON', exact: true }).click()
  await e2e.queueDialog(page, 'C:/exports/selected.json')
  await page.locator('.confirm-dialog').getByRole('button', { name: '确定', exact: true }).click()
  await expect.poll(() => e2e.count(page, 'fs:writeFile')).toBe(1)
  const content = await page.evaluate(() => {
    const file = window.__E2E__!.invocations.find(call => call.cmd === 'fs:writeFile')!.args as { bytes: number[] }
    return new TextDecoder().decode(new Uint8Array(file.bytes))
  })
  const accounts = JSON.parse(content)
  expect(accounts.map((a: { email: string }) => a.email).sort()).toEqual(['main@e2e.dev', 'need@e2e.dev'])
})

test('跨筛选攒批的批量删除确认说清藏了几个', async ({ page }) => {
  await boot(page)
  await page.getByRole('button', { name: '选择', exact: true }).click()
  // 先勾一条无标签的，再用「工作」把它筛掉：S 里留下一条看不见的
  await page.locator('.acc-row[data-email="key@e2e.dev"] .pick-box').click()
  await page.getByRole('textbox', { name: '搜索 Codex 账号' }).fill('工作')
  await expect(page.locator('.acc-row')).toHaveCount(2)
  await expect(page.locator('.dock-count')).toHaveText('已选 1 条')
  await expect(page.locator('.dock-count')).toHaveAttribute('data-tip', '其中 1 个不在当前筛选结果里')
  await page.getByRole('button', { name: '全选筛选结果', exact: true }).click()
  await expect(page.locator('.dock-count')).toHaveText('已选 3 条')
  await page.locator('.batch-dock .dock-btn', { hasText: '删除选中' }).click()
  await expect(page.locator('.confirm-dialog')).toContainText('将选中的 3 个账号移入回收站？其中 1 个不在当前筛选结果里。')
  await page.locator('.confirm-dialog').getByRole('button', { name: '取消', exact: true }).click()
  // 没藏东西时那句话一个字都不许多
  await page.getByRole('textbox', { name: '搜索 Codex 账号' }).fill('')
  await expect(page.locator('.dock-count')).not.toHaveAttribute('data-tip', /.*/)
  await page.locator('.batch-dock .dock-btn', { hasText: '删除选中' }).click()
  await expect(page.locator('.confirm-dialog')).toContainText('将选中的 3 个账号移入回收站？可恢复')
  await page.locator('.confirm-dialog').getByRole('button', { name: '取消', exact: true }).click()
})

test('会话正文搜索接入本地正文查询，切换搜索范围保留关键词', async ({ page }) => {
  await bootUnlocked(page, {
    ...seed,
    codex: { ...seed.codex, sessions: [
      { sessionId: 'one', title: '更新侧栏', cwd: 'C:\\demo', content: '变更记录：修复布局' },
      { sessionId: 'two', title: '其他会话', cwd: 'C:\\other', content: '无关正文' },
    ] },
  }, '/codex')
  await page.getByRole('button', { name: '会话', exact: true }).click()
  await page.getByRole('textbox', { name: '搜索会话标题' }).fill('变更记录')
  await expect(page.locator('.empty-title')).toHaveText('没有标题匹配的会话')
  await page.locator('.session-search-box .chip').click()
  await expect(page.getByRole('textbox', { name: '搜索会话正文' })).toHaveValue('变更记录')
  await expect(page.locator('.sess-row')).toHaveCount(1)
  const calls = await page.evaluate(() => (window as any).__E2E__.invocations.filter((c: any) => c.cmd === 'codex_list_sessions_across_instances'))
  expect(calls.at(-1).args).toEqual({ titleQuery: null, contentQuery: '变更记录' })
  await page.locator('.search-clear').click()
  await expect(page.locator('.sess-row')).toHaveCount(2)
  await expect(page.getByRole('textbox', { name: '搜索会话正文' })).toBeVisible()
  await expect(page.locator('.session-search-box .chip')).toHaveText('正文')
})

for (const theme of ['paper', 'ink']) {
  for (const width of [800, 1280]) {
    test(`${theme} ${width}px 会话搜索范围使用输入框内的单枚胶囊`, async ({ page }) => {
      await page.setViewportSize({ width, height: 760 })
      await page.emulateMedia({ reducedMotion: 'reduce' })
      await bootUnlocked(page, {
        settings: { codex_enabled: 'true', theme },
        codex: { sessions: [
          { sessionId: 'one', title: '会话一', cwd: 'C:\\demo' },
          { sessionId: 'two', title: '会话二', cwd: 'C:\\demo' },
        ] },
      }, '/codex')
      await page.getByRole('button', { name: '会话', exact: true }).click()
      const scope = page.locator('.session-search-box .chip')
      await expect(scope).toHaveCount(1)
      await expect(scope).toHaveText('标题')
      await expect(scope).toHaveCSS('height', '19px')
      const fill = await scope.evaluate(element => getComputedStyle(element).backgroundColor)
      expect(fill).not.toBe('rgba(0, 0, 0, 0)')
      await scope.click()
      await expect(scope).toHaveText('正文')
      await expect(scope).toHaveCSS('background-color', fill)
      await expect(page.getByRole('textbox', { name: '搜索会话正文' })).toBeVisible()
      await scope.press('Enter')
      await expect(scope).toHaveText('标题')
      await page.screenshot({ path: `.tmp/codex-search-style/${theme}-${width}.png`, animations: 'disabled' })
    })
  }
}

for (const mode of ['access', 'tokens'] as const) {
  test(`已有 Token 可以从导入面导入：${mode}`, async ({ page }) => {
    await boot(page)
    await page.locator('.add-btn').click()
    await page.getByRole('tab', { name: '导入凭据', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: '添加 Codex 账号', exact: true })
    await dialog.getByRole('tab', { name: 'Token', exact: true }).click()
    if (mode === 'access') await dialog.getByLabel(/^账号名称/).fill('导入的 Token 账号')
    else {
      await dialog.getByRole('button', { name: 'Token 组合', exact: true }).click()
      await dialog.getByLabel(/^ID Token/).fill('synthetic-id-token')
      await dialog.getByLabel('Refresh Token（可选）', { exact: true }).fill('synthetic-refresh-token')
    }
    await dialog.getByLabel(/^Access Token/).fill('at-synthetic-token')
    await dialog.getByRole('button', { name: '导入 Token', exact: true }).click()
    await expect(dialog).toHaveCount(0)
    await expect(page.locator('.acc-row')).toHaveCount(4)
    expect(await e2e.count(page, mode === 'access' ? 'import_codex_access_token_account' : 'add_codex_account_with_token')).toBe(1)
    expect(await e2e.count(page, 'get_codex_quick_config')).toBe(0)
  })
}

test('只修改 API 地址而没有新密钥时明确提示，不能显示假保存成功', async ({ page }) => {
  await boot(page)
  await page.locator('.acc-row[data-email="key@e2e.dev"] .acc-more').click()
  await page.locator('.popover button', { hasText: '账号与密钥' }).click()
  const dialog = page.locator('.edit-dialog')
  await dialog.getByLabel('接口地址', { exact: true }).fill('https://other.example.com/v1')
  await dialog.getByRole('button', { name: '保存', exact: true }).click()
  await expectToast(page, '修改接口地址时请重新填写 API Key')
  await expect(dialog).toBeVisible()
  expect(await e2e.count(page, 'update_codex_api_key_credentials')).toBe(0)
  expect(await e2e.count(page, 'update_codex_account_name')).toBe(0)
})

test('800px 窗口下账号筛选与配额不超出内容区域', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 680 })
  await boot(page)
  const overflow = await page.locator('.content-inner').evaluate(el => el.scrollWidth > el.clientWidth)
  expect(overflow).toBe(false)
  await expect(page.getByRole('button', { name: '账号排序', exact: true })).toBeVisible()
  const positions = await page.locator('.acc-row').first().evaluate(el => {
    const row = el.getBoundingClientRect()
    const quota = el.querySelector('.acc-quota')!.getBoundingClientRect()
    return { quotaRight: quota.right, rowRight: row.right, quotaLeft: quota.left, rowLeft: row.left }
  })
  expect(positions.quotaLeft).toBeGreaterThanOrEqual(positions.rowLeft)
  expect(positions.quotaRight).toBeLessThanOrEqual(positions.rowRight)
})
