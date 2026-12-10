import { test, expect, Page } from '@playwright/test'
import { bootUnlocked, e2e, expectToast, openSettings, visiblePane, waitForToastGone } from '../helpers'

const TWO = {
  settings: { codex_enabled: 'true' },
  codex: {
    accounts: [
      {
        email: 'main@e2e.dev', account_name: '主力', plan_type: 'pro', hourly: 82, weekly: 60, current: true,
        user_id: '9f6305d7-1111-2222-3333-444455556666', account_structure: 'personal',
        subscription_until: '2027-01-01T10:18:00', tags: ['工作'], login_provider: 'google',
      },
      // 到期字段走 unix 秒串这一支，覆盖两种解析形状
      { email: 'back@e2e.dev', plan_type: 'plus', hourly: 18, weekly: 90, subscription_until: '1798761600' },
    ],
  },
}

async function gotoCodex(page: Page, config = TWO) {
  await bootUnlocked(page, config)
  await page.locator('a.nav-item[href="/codex"]').click()
  await expect(page.locator('.acc-row').first()).toBeVisible()
}

/** 行按邮箱定位：L1 显示名称，邮箱只活在 data-email 上 */
const accountRow = (page: Page, email: string) => page.locator(`.acc-row[data-email="${email}"]`)

/** ⋯ 菜单按文字点项：菜单项是 .popover .pop-item */
async function rowMenu(page: Page, email: string, label: string | RegExp) {
  const row = accountRow(page, email)
  await row.locator('.acc-more').click()
  await page.locator('.popover .pop-item', { hasText: label }).click()
}

test.describe('Codex 账号', () => {
  test('开关默认关：没有侧栏入口，直达 /codex 被带回小记页', async ({ page }) => {
    await bootUnlocked(page, {}, '/codex')
    await expect(page).toHaveURL(/\/notes$/)
    await expect(page.locator('a.nav-item[href="/codex"]')).toHaveCount(0)
    expect(await e2e.count(page, 'list_codex_accounts')).toBe(0)
  })

  test('设置里开启才出现入口，并拉一次账号列表', async ({ page }) => {
    await bootUnlocked(page)
    const dialog = await openSettings(page, 'modules')
    await visiblePane(dialog)
      .locator('.setting-item')
      .filter({ has: page.getByText('Codex', { exact: true }) })
      .locator('.switch-slider')
      .click()
    await expectToast(page, 'Codex已开启')
    await dialog.locator('.dialog-close').click()
    await expect(page.locator('a.nav-item[href="/codex"]')).toHaveAccessibleName('Codex')
    await page.locator('a.nav-item[href="/codex"]').click()
    await expect(page.locator('.empty-title')).toHaveText('还没有 Codex 账号')
    expect(await e2e.count(page, 'list_codex_accounts')).toBeGreaterThan(0)
  })

  test('列表显示配额与当前标记，切换先过确认再落 switch 命令', async ({ page }) => {
    await gotoCodex(page)
    await expect(page.locator('.acc-row')).toHaveCount(2)
    const cur = accountRow(page, 'main@e2e.dev')
    await expect(cur.locator('.badge', { hasText: '当前' })).toBeVisible()
    // 当前账号也留主按钮：同一身份可能已换过凭据，要能点「重新应用」重写落盘
    await expect(cur.getByRole('button', { name: '重新应用', exact: true })).toHaveText('重用')
    await expect(accountRow(page, 'back@e2e.dev').locator('.q.low')).toBeVisible()

    await accountRow(page, 'back@e2e.dev').locator('.action-btn.primary').click()
    // 切号覆写 ~/.codex 官方凭据，先确认；取消则命令面一次都不动
    const confirm = page.locator('.codex-account-confirm')
    await expect(confirm).toContainText('Windows 账号将切换为')
    await confirm.locator('button', { hasText: '取消' }).click()
    expect(await e2e.count(page, 'switch_codex_account')).toBe(0)

    await accountRow(page, 'back@e2e.dev').locator('.action-btn.primary').click()
    await page.locator('.codex-account-confirm').getByRole('button', { name: '切换', exact: true }).click()
    await expectToast(page, '已切换到 back@e2e.dev')
    expect(await e2e.count(page, 'switch_codex_account')).toBe(1)
    await expect(accountRow(page, 'back@e2e.dev').locator('.badge', { hasText: '当前' })).toBeVisible()
    // 同一种凭据形态之间切号，官方侧边栏的过滤键没变，修复一次都不该跑
    expect(await e2e.count(page, 'codex_repair_session_visibility_for_launch_target')).toBe(0)
  })

  test('账号预览保留等级、属性、使用记录和标签', async ({ page }) => {
    await gotoCodex(page)
    const main = accountRow(page, 'main@e2e.dev')
    await expect(main.locator('.tier')).toHaveText('PRO 200')
    const hero = page.getByRole('region', { name: '实时额度仪表' })
    await main.locator('.acc-preview').click()
    await expect(hero.locator('.hero-meta')).toBeVisible()
    await expect(hero.locator('.hero-meta')).toContainText('个人账户')
    await expect(hero.locator('.hero-meta')).toContainText('Google')
    await expect(main).not.toContainText('用户 ID')
    await expect(main).not.toContainText('9f6305d7')
    const expiryTooltip = () => hero.locator('.acc-preview-expiry')
      .evaluate(el => el.getAttribute('data-tip') ?? el.getAttribute('title'))
    await expect.poll(expiryTooltip).toMatch(/^有效期至 2027-01-01 10:18/)
    await expect(hero.locator('.cx-hero-description')).toContainText('#工作')

    // 另一条：无 login_provider 时登录方式退回 OAuth；到期走 unix 秒串也解得出来
    const back = accountRow(page, 'back@e2e.dev')
    await expect(back.locator('.tier')).toHaveText('PLUS')
    await back.locator('.acc-preview').click()
    await expect(hero.locator('.hero-meta')).toContainText('OAuth')
    await expect.poll(expiryTooltip).toMatch(/^有效期至 202\d-/)
  })

  test('换凭据形态切号：写完凭据顺手把侧栏会话修回来', async ({ page }) => {    await gotoCodex(page, {
      settings: { codex_enabled: 'true' },
      codex: {
        accounts: [
          { email: 'main@e2e.dev', account_name: '主力', current: true },
          { email: 'key@e2e.dev', auth_mode: 'apikey' },
        ],
        repairRows: 4,
      },
    })
    // OAuth → API Key 会改写 config.toml 的 model_provider，官方侧栏按它过滤 threads
    await accountRow(page, 'key@e2e.dev').locator('.action-btn.primary').click()
    await page.locator('.codex-account-confirm').getByRole('button', { name: '切换', exact: true }).click()
    await expectToast(page, /已切换到 key@e2e.dev；已同步会话列表/)
    expect(await e2e.count(page, 'get_codex_history_visibility_provider')).toBe(2)
    expect(await e2e.count(page, 'codex_repair_session_visibility_for_launch_target')).toBe(1)
  })

  test('修复失败只降级成提示，切号本身已经生效', async ({ page }) => {
    await gotoCodex(page, {
      settings: { codex_enabled: 'true' },
      codex: {
        accounts: [
          { email: 'main@e2e.dev', current: true },
          { email: 'key@e2e.dev', auth_mode: 'apikey' },
        ],
        repairFail: true,
      },
    })
    await accountRow(page, 'key@e2e.dev').locator('.action-btn.primary').click()
    await page.locator('.codex-account-confirm').getByRole('button', { name: '切换', exact: true }).click()
    await expectToast(page, /已切换到 key@e2e.dev；会话列表同步失败/)
    expect(await e2e.count(page, 'switch_codex_account')).toBe(1)
    await expect(accountRow(page, 'key@e2e.dev').locator('.badge', { hasText: '当前' })).toBeVisible()
  })

  test('批量：勾一行才出dock，删除走的是作业面而不是整把命令', async ({ page }) => {
    await gotoCodex(page)
    await page.locator('.cx-band-controls .bar-btn', { hasText: '选择' }).click()
    await expect(page.locator('.batch-dock')).toHaveCount(0)
    await page.locator('.acc-row').first().locator('.acc-main').click()
    await page.locator('.batch-dock button', { hasText: '全选' }).click()
    await page.locator('.batch-dock button', { hasText: '删除选中' }).click()
    await page.locator('.dialog-footer button', { hasText: '确定' }).click()
    // 单通道：老的一把梭 delete_codex_accounts 不再被点，jobId 一族接手
    expect(await e2e.count(page, 'delete_codex_accounts')).toBe(0)
    expect(await e2e.count(page, 'start_codex_batch_delete')).toBe(1)
    const dialog = page.locator('.batch-delete-dialog')
    await expect(dialog).toBeVisible()
    await expect(dialog.locator('.bd-done')).toHaveText('2')
    await expect(dialog.locator('.bd-total')).toHaveText('2')
    await expect(dialog).toHaveAttribute('data-status', 'completed')
    await dialog.locator('.dialog-footer button', { hasText: '关闭' }).click()
    await expect(page.locator('.acc-row')).toHaveCount(0)
    // 终态收窗顺手 clear：作业入口随任务一起消失
    await expect(page.locator('.batch-dock')).toHaveCount(0)
  })

  test('⋯ 菜单改名走 update 命令，账号仪表即时回显', async ({ page }) => {
    await gotoCodex(page)
    await rowMenu(page, 'back@e2e.dev', /名称与备注/)
    const dialog = page.locator('.edit-dialog')
    await expect(dialog).toBeVisible()
    await dialog.locator('#cx-name').fill('备用二号')
    await dialog.locator('.dialog-footer button', { hasText: '保存' }).click()
    await expectToast(page, '账号信息已保存')
    expect(await e2e.count(page, 'update_codex_account_name')).toBe(1)
    await accountRow(page, 'back@e2e.dev').locator('.acc-preview').click()
    await expect(page.locator('.hero-deck')).toContainText('备用二号')
  })

  test('浏览器登录：发起后粘贴回调，收到完成事件即落库并收口弹窗', async ({ page }) => {
    await gotoCodex(page)
    await page.locator('.add-btn').click()
    const dialog = page.locator('.auth-dialog')
    await expect(dialog).toBeVisible()
    await dialog.locator('button', { hasText: '开始登录' }).click()
    expect(await e2e.count(page, 'codex_oauth_login_start')).toBe(1)
    await expect(dialog.locator('.url')).toBeVisible()

    await dialog.locator('.cb-row input').fill('http://localhost:1455/callback?state=x')
    await dialog.getByRole('button', { name: '提交回调', exact: true }).click()
    await expectToast(page, /回调地址里没有授权码/)

    await dialog.locator('.cb-row input').fill('http://localhost:1455/callback?code=abc&state=x')
    await dialog.getByRole('button', { name: '提交回调', exact: true }).click()
    await expectToast(page, /已登录 browser@e2e.dev/)
    await expect(dialog).toHaveCount(0)
    await expect(accountRow(page, 'browser@e2e.dev')).toBeVisible()
  })

  test('设备码：取到码就展示 8 位码与验证页', async ({ page }) => {
    await gotoCodex(page)
    await page.locator('.add-btn').click()
    const dialog = page.locator('.auth-dialog')
    await dialog.getByRole('tab', { name: '设备码', exact: true }).click()
    await dialog.locator('button', { hasText: '取设备码' }).click()
    await expect(dialog.locator('.code-label')).toHaveText('WXYZ-ABCD')
    expect(await e2e.count(page, 'codex_oauth_device_auth_start')).toBe(1)
  })

  test('API Key：空 Key 时按钮禁用，填了才落账号并在行上标出来', async ({ page }) => {
    await gotoCodex(page)
    await page.locator('.add-btn').click()
    const dialog = page.locator('.auth-dialog')
    await dialog.getByRole('tab', { name: 'API Key', exact: true }).click()
    await expect(dialog.locator('button', { hasText: '添加' })).toBeDisabled()
    await dialog.locator('#cx-key').fill('sk-e2e-0001')
    await dialog.locator('button', { hasText: '添加' }).click()
    await expectToast(page, /已添加 key@e2e.dev/)
    expect(await e2e.count(page, 'add_codex_account_with_api_key')).toBe(1)
    await expect(accountRow(page, 'key@e2e.dev').locator('.tier', { hasText: 'API Key' })).toBeVisible()
  })

  test('回调端口被占：给出可执行的提示', async ({ page }) => {
    await gotoCodex(page, {
      settings: { codex_enabled: 'true' },
      codex: { accounts: [{ email: 'main@e2e.dev', current: true }], portBusy: true },
    })
    await page.locator('.add-btn').click()
    const dialog = page.locator('.auth-dialog')
    await expect(dialog.locator('.note.warn')).toHaveText(/回调端口被占用/)
    await dialog.locator('button', { hasText: '开始登录' }).click()
    await expectToast(page, /CODEX_OAUTH_PORT_IN_USE/)
  })

  test('删除单条要过确认框，取消不动数据', async ({ page }) => {
    await gotoCodex(page)
    await rowMenu(page, 'back@e2e.dev', /删除/)
    const confirm = page.locator('.confirm-dialog')
    await expect(confirm).toBeVisible()
    await confirm.locator('button', { hasText: '取消' }).click()
    await expect(confirm).toHaveCount(0)
    expect(await e2e.count(page, 'delete_codex_account')).toBe(0)
    await expect(page.locator('.acc-row')).toHaveCount(2)
  })

  test('重置 5 小时额度：弹窗先列明细，取消不动命令面，确定才扣一次', async ({ page }) => {
    await gotoCodex(page)
    // 只有配额还宽松的 back 号有可用重置次数（fixture 里 hourly 18），菜单项才出得来
    await rowMenu(page, 'back@e2e.dev', /重置 5 小时额度/)
    const dlg = page.locator('.reset-credit-dialog')
    await expect(dlg).toBeVisible()
    await expect(dlg).toContainText('back@e2e.dev')
    await expect(dlg).toContainText('剩余 1 次')
    await expect(dlg).toContainText('最近到期')
    await expect(dlg.locator('.rc-row')).toHaveCount(3)
    await expect(dlg.locator('.rc-status', { hasText: '可用' })).toHaveCount(1)
    await expect(dlg.locator('.rc-status', { hasText: '已使用' })).toHaveCount(1)
    await expect(dlg.locator('.rc-status', { hasText: '已过期' })).toHaveCount(1)
    // 已用掉那条给「使用」而不给「到期」
    await expect(dlg.locator('.rc-row').nth(1)).toContainText('使用：')

    await dlg.locator('.dialog-footer button', { hasText: '取消' }).click()
    await expect(dlg).toHaveCount(0)
    expect(await e2e.count(page, 'consume_codex_reset_credit')).toBe(0)

    await rowMenu(page, 'back@e2e.dev', /重置 5 小时额度/)
    await page.getByRole('button', { name: '确认重置', exact: true }).click()
    await expectToast(page, '已使用一次额度重置')
    expect(await e2e.count(page, 'consume_codex_reset_credit')).toBe(1)
  })

  test('导入凭据：展示本机凭据路径，导入成功收窗，导出所选打到命令面', async ({ page }) => {
    await gotoCodex(page)
    await page.locator('.add-btn').click()
    await page.getByRole('tab', { name: '导入凭据', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: '添加 Codex 账号', exact: true })
    await expect(dialog.locator('.pathline code')).toContainText(/\.codex\\auth\.json/)
    await dialog.getByRole('button', { name: '导入本机凭据', exact: true }).click()
    await expectToast(page, /已导入 local@e2e.dev/)
    expect(await e2e.count(page, 'import_codex_from_local')).toBe(1)

    await expect(dialog).toHaveCount(0)
    await page.locator('.acc-row').first().locator('.acc-more').click()
    await page.locator('.popover .pop-item', { hasText: '导出 JSON' }).click()
    await e2e.queueDialog(page, 'C:/exports/codex-accounts.json')
    await page.locator('.confirm-dialog').getByRole('button', { name: '确定', exact: true }).click()
    await expectToast(page, '已保存 1 个账号的 JSON')
    expect(await e2e.count(page, 'export_codex_accounts')).toBe(1)
  })

  test('设置·Codex 面板：展示官方凭据路径并能打开 config.toml', async ({ page }) => {
    await bootUnlocked(page, { settings: { codex_enabled: 'true' } })
    const dialog = await openSettings(page, 'codex')
    await expect(dialog.locator('.nav-tab.on')).toHaveText('Codex')
    await expect(dialog.locator('.settings-head h3')).toHaveText('Codex 设置')
    const item = visiblePane(dialog).locator('.setting-item', { hasText: '官方凭据路径' })
    await expect(item.locator('.codex-path code')).toContainText(/\.codex\\auth\.json/)
    await expect(item.locator('.codex-path code')).toHaveCSS('font-family', /Consolas/)
    await expect(item.locator('button')).toHaveCount(0)
    const config = visiblePane(dialog).locator('.setting-item', { hasText: '配置文件' }).filter({ has: page.locator('.codex-path') })
    await expect(config.locator('code')).toContainText(/\.codex\\config\.toml/)
    await config.getByRole('button', { name: '打开 config.toml', exact: true }).click()
    expect(await e2e.count(page, 'open_codex_config_toml')).toBe(1)
  })

  test('切号执行中不能取消或关闭弹窗', async ({ page }) => {
    await gotoCodex(page, { settings: { codex_enabled: 'true' }, codex: {
      accounts: [{ email: 'main@e2e.dev', current: true }, { email: 'back@e2e.dev' }], switchDelayMs: 1500,
    } })
    await accountRow(page, 'back@e2e.dev').locator('.action-btn.primary').click()
    const dialog = page.locator('.codex-account-confirm')
    await dialog.getByRole('button', { name: '切换', exact: true }).click()
    await expect(dialog.getByRole('button', { name: '取消', exact: true })).toBeDisabled()
    await expect(dialog.getByRole('button', { name: '关闭', exact: true })).toBeDisabled()
    await page.keyboard.press('Escape'); await expect(dialog).toBeVisible()
    await page.keyboard.press('Tab')
    expect(await dialog.evaluate(el => el.contains(document.activeElement))).toBe(true)
    await page.keyboard.press('Shift+Tab')
    expect(await dialog.evaluate(el => el.contains(document.activeElement))).toBe(true)
    await expectToast(page, '已切换到 back@e2e.dev')
    await expect(dialog).toHaveCount(0)
    expect(await e2e.count(page, 'codex_cancel_account_switch')).toBe(0)
  })

  test('账号行显示授权和配额错误，预览保留上次使用时间', async ({ page }) => {
    await gotoCodex(page, {
      settings: { codex_enabled: 'true' },
      codex: {
        accounts: [
          { email: 'main@e2e.dev', current: true },
          { email: 'pend@e2e.dev', auth_status: 'Pending' },
          { email: 'old@e2e.dev', reauth: true, reauth_reason: '令牌已被撤销，请重新登录' },
          { email: 'bare@e2e.dev', reauth: true },
          { email: 'bad@e2e.dev', quota_error: '上游限流，稍后再试', used_days_ago: 3 },
        ],
      },
    })
    const pend = accountRow(page, 'pend@e2e.dev')
    await expect(pend.locator('.badge.warn', { hasText: '待授权' })).toBeVisible()
    await expect(pend.locator('.badge.warn', { hasText: '需重登' })).toHaveCount(0)

    // 后端把切号失败的原因写进 reauth_reason，徽标只多一个悬停说明，行面不加字
    const reauth = accountRow(page, 'old@e2e.dev')
    await expect(reauth.locator('.badge.warn', { hasText: '需重登' })).toHaveAttribute('title', /令牌已被撤销/)
    // 没有原因串就不挂属性，别留 title="" 那种空悬停
    await expect(accountRow(page, 'bare@e2e.dev').locator('.badge.warn', { hasText: '需重登' })).not.toHaveAttribute('title')

    const bad = accountRow(page, 'bad@e2e.dev')
    await expect(bad.locator('.q-when.bad')).toHaveText('配额获取失败')
    await expect(bad.locator('.q-when.bad')).toHaveAttribute('title', /上游限流/)
    const hero = page.getByRole('region', { name: '实时额度仪表' })
    await bad.locator('.acc-preview').click()
    await expect(hero.locator('.hero-meta')).toContainText(/上次使用 (刚刚|昨天|\d+ (分钟|小时|天)前|\d{2}-\d{2})/)
    await accountRow(page, 'main@e2e.dev').locator('.acc-preview').click()
    await expect(hero.locator('.hero-meta')).toContainText(/上次使用/)
  })

  test('⋯ 菜单的详情刷新按凭据形态分档', async ({ page }) => {
    await gotoCodex(page, {
      settings: { codex_enabled: 'true' },
      codex: { accounts: [{ email: 'main@e2e.dev', current: true }, { email: 'key@e2e.dev', auth_mode: 'apikey' }] },
    })
    await rowMenu(page, 'main@e2e.dev', /刷新订阅信息/)
    expect(await e2e.count(page, 'refresh_codex_subscription_info')).toBe(1)
    expect(await e2e.count(page, 'refresh_codex_account_profile')).toBe(0)

    // API Key 没有订阅可查，后端会直接拒，菜单只给 profile 那一档
    await accountRow(page, 'key@e2e.dev').locator('.acc-more').click()
    await expect(page.locator('.popover .pop-item', { hasText: '刷新订阅信息' })).toHaveCount(0)
    await page.locator('.popover .pop-item', { hasText: '刷新账号信息' }).click()
    expect(await e2e.count(page, 'refresh_codex_account_profile')).toBe(1)
  })

  test('API Key 账号能改凭据：留空不动，填了新密钥后续写操作跟新 ID', async ({ page }) => {
    await gotoCodex(page, {
      settings: { codex_enabled: 'true' },
      codex: { accounts: [{ email: 'key@e2e.dev', auth_mode: 'apikey', api_base_url: 'https://api.e2e.dev/v1' }] },
    })
    const row = accountRow(page, 'key@e2e.dev')
    await expect(page.getByRole('region', { name: '实时额度仪表' }).locator('.hero-meta [title="https://api.e2e.dev/v1"]')).toBeVisible()

    await row.locator('.acc-more').click()
    await page.locator('.popover .pop-item', { hasText: '账号与密钥' }).click()
    const dlg = page.locator('.edit-dialog')
    await expect(dlg.locator('.key-box')).toBeVisible()
    // Base URL 预填当前值：留空提交会把它清掉，真实后端按 None 重建供应商配置
    await expect(dlg.locator('#cx-baseurl')).toHaveValue('https://api.e2e.dev/v1')

    await dlg.locator('#cx-name').fill('托管密钥')
    await dlg.locator('.dialog-footer button', { hasText: '保存' }).click()
    await expectToast(page, '账号信息已保存')
    expect(await e2e.count(page, 'update_codex_api_key_credentials')).toBe(0)

    await accountRow(page, 'key@e2e.dev').locator('.acc-more').click()
    await page.locator('.popover .pop-item', { hasText: '账号与密钥' }).click()
    await page.locator('.edit-dialog #cx-newkey').fill('sk-e2e-9999')
    await page.locator('.edit-dialog #cx-name').fill('换过密钥的')
    await page.locator('.edit-dialog .dialog-footer button', { hasText: '保存' }).click()
    const confirm = page.locator('.confirm-dialog')
    await expect(confirm).toContainText('也会更新 Codex 凭据')
    await expect(confirm).not.toContainText('sk-e2e-9999')
    expect(await e2e.count(page, 'update_codex_api_key_credentials')).toBe(0)
    await confirm.getByRole('button', { name: '取消', exact: true }).click()
    expect(await e2e.count(page, 'update_codex_api_key_credentials')).toBe(0)
    await expect(page.locator('.edit-dialog #cx-newkey')).toHaveValue('sk-e2e-9999')
    await page.locator('.edit-dialog .dialog-footer button', { hasText: '保存' }).click()
    await confirm.getByRole('button', { name: '确定', exact: true }).click()
    await expectToast(page, '账号凭据已更新')
    expect(await e2e.count(page, 'update_codex_api_key_credentials')).toBe(1)

    const calls = await page.evaluate(() =>
      (window as any).__E2E__.invocations.map((c: { cmd: string }) => c)
    )
    const rename = calls.filter((c: any) => c.cmd === 'update_codex_account_name').pop()
    // 密钥哈希决定 ID，改名这类后续写操作必须落在新 ID 上，否则「账号不存在」
    expect(String(rename.args.accountId)).toMatch(/^codex_apikey_/)
    await expect(page.locator('.hero-deck')).toContainText('换过密钥的')
  })

  test('导入凭据能粘贴 JSON：整段导出与裸密钥都收', async ({ page }) => {
    await gotoCodex(page)
    await page.locator('.add-btn').click()
    await page.getByRole('tab', { name: '导入凭据', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: '添加 Codex 账号', exact: true })
    await dialog.getByRole('tab', { name: '粘贴 JSON', exact: true }).click()
    await expect(dialog.getByRole('button', { name: '导入 JSON', exact: true })).toBeDisabled()

    await dialog.locator('#cx-paste').fill('{"accounts":[{"email":"paste@e2e.dev"}]}')
    await dialog.getByRole('button', { name: '导入 JSON', exact: true }).click()
    await expectToast(page, /已导入 1 条账号/)
    expect(await e2e.count(page, 'import_codex_from_json')).toBe(1)
    await expect(accountRow(page, 'paste@e2e.dev')).toBeVisible()
    await expect(dialog).toHaveCount(0)
  })

  test('进页那一轮自动补配额：静默取数并把预警报出来，手动刷新不再重复报', async ({ page }) => {
    await gotoCodex(page, {
      settings: { codex_enabled: 'true' },
      codex: { accounts: [{ email: 'low@e2e.dev', hourly: 18, weekly: 90, current: true }] },
    })
    // 库里可能是几小时前的数：不必等人点「刷新配额」，进页的静默一轮就该把预警报出来
    await expectToast(page, /low@e2e.dev 剩余 18%，低于 20% 阈值/)
    await expect.poll(() => e2e.count(page, 'refresh_codex_quotas_batch')).toBe(1)

    // toast 是单例：等进页那一轮彻底收口后再手动刷，只剩「配额已刷新」，说明预警没有再来一遍
    await waitForToastGone(page)
    await page.locator('.cx-band-controls .bar-btn', { hasText: '刷新配额' }).click()
    await expectToast(page, '配额已刷新')
    expect(await e2e.count(page, 'refresh_codex_quotas_batch')).toBe(2)
  })

  test('60 s 内在页签间来回切，不为配额再打一次网络', async ({ page }) => {
    await gotoCodex(page)
    await expect.poll(() => e2e.count(page, 'refresh_codex_quotas_batch')).toBe(1)

    await page.locator('a.nav-item[href="/notes"]').click()
    await page.locator('a.nav-item[href="/codex"]').click()
    await expect(page.locator('.acc-row').first()).toBeVisible()
    expect(await e2e.count(page, 'refresh_codex_quotas_batch')).toBe(1)
  })

  test('自动刷新关掉：进页零网络，手动仍然取数', async ({ page }) => {
    await gotoCodex(page, {
      settings: { codex_enabled: 'true', codex_quota_auto_refresh_minutes: '0' },
      codex: { accounts: [{ email: 'off@e2e.dev', hourly: 55, weekly: 66, current: true }] },
    })
    expect(await e2e.count(page, 'refresh_codex_quotas_batch')).toBe(0)

    const refresh = page.locator('.cx-band-controls .bar-btn[aria-busy]')
    await refresh.click()
    await expect(refresh).toHaveText('正在刷新')
    await expect(refresh).toBeDisabled()
    await expect(refresh.locator('.quota-refresh-icon')).toHaveCSS('animation-duration', '0.65s')
    await expect(refresh).toHaveText('刷新配额')
    await expect(refresh).toBeEnabled()
    await expectToast(page, '配额已刷新')
    expect(await e2e.count(page, 'refresh_codex_quotas_batch')).toBe(1)

    await page.emulateMedia({ reducedMotion: 'reduce' })
    await rowMenu(page, 'off@e2e.dev', '刷新配额')
    const rowAction = accountRow(page, 'off@e2e.dev').locator('.acc-more')
    await expect(rowAction).toHaveAttribute('aria-busy', 'true')
    await expect(rowAction.locator('.quota-refresh-icon')).toHaveCSS('animation-name', 'none')
    await expect(rowAction).toHaveAttribute('aria-busy', 'false')
    expect(await e2e.count(page, 'refresh_codex_quota')).toBe(1)
  })

  test('设置·Codex：自动刷新与预警阈值写进 settings KV', async ({ page }) => {
    await bootUnlocked(page, { settings: { codex_enabled: 'true' } })
    const dialog = await openSettings(page, 'codex')
    const pane = visiblePane(dialog)
    const auto = pane.locator('.setting-item', { hasText: '配额自动刷新' })
    await expect(auto.locator('.setting-desc')).toContainText('Codex 页面或挂件开启时自动更新')
    await auto.getByRole('button', { name: '不自动' }).click()
    await expect(auto.locator('.setting-desc')).toContainText('仅手动刷新时更新')

    await pane.getByRole('group', { name: '低配额预警阈值' }).getByRole('button', { name: '剩余 10%' }).click()

    const writes = await page.evaluate(() =>
      (window as any).__E2E__.invocations
        .filter((c: { cmd: string }) => c.cmd === 'set_setting')
        .map((c: { args: Record<string, string> }) => [c.args.key, c.args.value])
    )
    // 一次保存写两个键（间隔与阈值同进同退），所以每拨一下都是成对落盘
    expect(writes).toEqual([
      ['codex_quota_auto_refresh_minutes', '0'],
      ['codex_quota_alert_threshold', '20'],
      ['codex_quota_auto_refresh_minutes', '0'],
      ['codex_quota_alert_threshold', '10'],
    ])
  })

  test('设置·Codex：WSL 额外统计目录可以保存、重新打开和清空', async ({ page }) => {
    await page.setViewportSize({ width: 800, height: 900 })
    await bootUnlocked(page, { settings: { codex_enabled: 'true' } })
    let dialog = await openSettings(page, 'codex')
    const wsl = String.raw`\\wsl.localhost\Ubuntu\home\user\.codex`
    const other = String.raw`D:\codex-home`
    const input = dialog.getByRole('textbox', { name: '额外统计目录', exact: true })
    await expect(input).toBeEnabled()
    await input.fill(` ${wsl} \n\n${other}\n${wsl}`)
    await dialog.getByRole('button', { name: '保存统计目录', exact: true }).click()
    await expect(input).toHaveValue(`${wsl}\n${other}`)
    await expectToast(page, '额外统计目录已保存')
    expect(await visiblePane(dialog).evaluate(element => element.scrollWidth > element.clientWidth)).toBe(false)
    await page.screenshot({ path: '.tmp/codex-wsl/settings-auto-800.png' })
    await dialog.getByRole('button', { name: '关闭', exact: true }).click()
    dialog = await openSettings(page, 'codex')
    await expect(dialog.getByRole('textbox', { name: '额外统计目录', exact: true })).toHaveValue(`${wsl}\n${other}`)
    await dialog.getByRole('textbox', { name: '额外统计目录', exact: true }).fill('')
    await dialog.getByRole('button', { name: '保存统计目录', exact: true }).click()
    const writes = await page.evaluate(() => (window as any).__E2E__.invocations
      .filter((call: any) => call.cmd === 'set_setting' && call.args.key === 'codex_usage_extra_dirs')
      .map((call: any) => JSON.parse(call.args.value)))
    expect(writes).toEqual([[wsl, other], []])
  })

  test('设置·Codex：WSL 自动统计默认开启，可关闭并持久保存', async ({ page }) => {
    await bootUnlocked(page, { settings: { codex_enabled: 'true' } })
    let dialog = await openSettings(page, 'codex')
    let toggle = dialog.getByRole('switch', { name: '自动统计 WSL 会话', exact: true })
    await expect(toggle).toBeEnabled()
    await expect(toggle).toBeChecked()
    await toggle.locator('..').click()
    await expectToast(page, '已关闭 WSL 自动统计')
    await dialog.getByRole('button', { name: '关闭', exact: true }).click()
    dialog = await openSettings(page, 'codex')
    toggle = dialog.getByRole('switch', { name: '自动统计 WSL 会话', exact: true })
    await expect(toggle).not.toBeChecked()
    await expect(toggle).toBeEnabled()
    await toggle.locator('..').click()
    await expectToast(page, '已开启 WSL 自动统计')
    const writes = await page.evaluate(() => (window as any).__E2E__.invocations
      .filter((call: any) => call.cmd === 'set_setting' && call.args.key === 'codex_usage_auto_wsl')
      .map((call: any) => call.args.value))
    expect(writes).toEqual(['false', 'true'])
  })


})


/** 会话档读的是官方目录，与 desko 的账号档案无关：种子只需 cwd 与标题 */
const SEED_SESSIONS = {
  settings: { codex_enabled: 'true' },
  codex: {
    accounts: [{ email: 'main@e2e.dev', plan_type: 'pro', current: true }],
    sessions: [
      // cached 是 input 里缓存命中的部分：官方把它整块算进 input，界面要拆开报
      { sessionId: 'sess-a1b2c3d4e5', title: '修全屏小记的排版', cwd: 'C:\\ws\\demo-notes', projectName: 'demo-notes', daysAgo: 0, input: 12300, cached: 11000, output: 1400, reasoning: 400, sizeBytes: 1536 },
      { sessionId: 'sess-f6g7h8i9j0', title: '查配额刷新链路', cwd: 'C:\\ws\\demo-notes', projectName: 'demo-notes', daysAgo: 2, input: 800, output: 120 },
      { sessionId: 'sess-k1l2m3n4o5', title: 'desko 侧栏图标盘点', cwd: 'C:\\ws\\demo-icons', daysAgo: 5, input: 45000, cached: 40000, output: 3200, reasoning: 900 },
      // 没有可显示标题的子代理会话。
      { sessionId: 'sess-p6q7r8s9t0', title: 'sess-p6q7r8s9t0', cwd: 'C:\\ws\\demo-notes', projectName: 'demo-notes', kind: 'subagent', daysAgo: 9, input: 2000, cached: 300, output: 300 },
    ],
  },
}

const LIST_CMD = 'codex_list_sessions_across_instances'
const STATS_CMD = 'codex_get_session_token_stats_across_instances'

async function argOf(page: Page, cmd: string, key: string) {
  const calls = await page.evaluate(
    (c) => (window as any).__E2E__.invocations.filter((x: { cmd: string }) => x.cmd === c),
    cmd,
  )
  return calls[calls.length - 1]?.args[key]
}


test.describe('Codex 会话档', () => {
  /** 失败态下不会出现会话行，等待目标由调用方指定 */
  async function gotoSessions(page: Page, config = SEED_SESSIONS, until = '.sess-row') {
    await bootUnlocked(page, config)
    await page.locator('a.nav-item[href="/codex"]').click()
    await expect(page.locator('.acc-row').first()).toBeVisible()
    await page.locator('.cx-tab', { hasText: '会话' }).click()
    await expect(page.locator(until).first()).toBeVisible()
  }

  test('停在账号档不发会话命令，进入及返回会话档时刷新', async ({ page }) => {
    await bootUnlocked(page, SEED_SESSIONS)
    await page.locator('a.nav-item[href="/codex"]').click()
    await expect(page.locator('.acc-row').first()).toBeVisible()
    expect(await e2e.count(page, LIST_CMD)).toBe(0)

    await page.locator('.cx-tab', { hasText: '会话' }).click()
    await expect(page.locator('.sess-row').first()).toBeVisible()
    expect(await e2e.count(page, LIST_CMD)).toBe(1)

    await page.locator('.cx-tab', { hasText: '账号' }).click()
    await expect(page.locator('.acc-row').first()).toBeVisible()
    await page.locator('.cx-tab', { hasText: '会话' }).click()
    await expect(page.locator('.sess-row').first()).toBeVisible()
    expect(await e2e.count(page, LIST_CMD)).toBe(2)
  })

  test('首屏预览首条会话，重复开合复用预取统计', async ({ page }) => {
    await gotoSessions(page)
    await expect(page.locator('.sess-row')).toHaveCount(4)
    await expect(page.locator('.sess-detail')).toBeVisible()
    await expect.poll(() => e2e.count(page, STATS_CMD)).toBe(1)
    expect((await argOf(page, STATS_CMD, 'sessionIds')).slice().sort()).toEqual([
      'sess-a1b2c3d4e5', 'sess-f6g7h8i9j0', 'sess-k1l2m3n4o5', 'sess-p6q7r8s9t0',
    ])
    const row = page.locator('.sess-row[data-sid="sess-a1b2c3d4e5"]')
    await expect(row).not.toHaveAttribute('title')
    await expect(row).toHaveAttribute('aria-label', '修全屏小记的排版，收起详情')
    await row.click()
    await expect(page.locator('.sess-detail')).toHaveCount(0)
    await row.click()
    await expect(page.locator('.sess-detail')).toBeVisible()
    await page.locator('.sess-row[aria-expanded="true"]').click()
    expect(await e2e.count(page, STATS_CMD)).toBe(1)
    const idRow = page.locator('.sess-row[data-sid="sess-p6q7r8s9t0"]')
    await expect(idRow.locator('.sess-title')).toHaveText('未命名会话')
    await expect(idRow.locator('.sess-kind')).toHaveText('子代理')
  })

  test('会话和用量的统计说明默认折叠，键盘可查看完整口径', async ({ page }) => {
    await gotoSessions(page)
    const button = page.getByRole('button', { name: '统计说明', exact: true })
    await expect(button).toHaveAttribute('aria-expanded', 'false')
    await expect(page.locator('.notes-body')).toHaveCount(0)
    await button.press('Enter')
    await expect(page.locator('.notes-body')).toContainText('不代表订阅扣费')
    await expect(page.locator('.notes-body')).toContainText('请求数按 Token 增量记录估算')
    await page.keyboard.press('Escape')
    await expect(page.locator('.notes-body')).toHaveCount(0)

    await page.getByRole('button', { name: '用量', exact: true }).click()
    const notes = page.locator('.usage-notes')
    await expect(notes.locator('.notes-body')).toBeHidden()
    await notes.locator('summary').press('Enter')
    await expect(notes.locator('.notes-body')).toBeVisible()
    await expect(notes).toContainText('不代表订阅扣费')
    await notes.locator('summary').press('Enter')
    await expect(notes.locator('.notes-body')).toBeHidden()
  })

  test('搜索结果直接可见，清空恢复全部会话', async ({ page }) => {
    await gotoSessions(page)
    await page.getByRole('textbox', { name: '搜索会话标题', exact: true }).fill('图标')
    await expect(page.locator('.sess-row')).toHaveCount(1)
    await expect(page.locator('.sess-row[data-sid="sess-k1l2m3n4o5"]')).toBeVisible()
    await page.locator('.search-clear').click()
    await expect(page.locator('.sess-row')).toHaveCount(4)
  })

  test('环境和目录同排，按环境筛选目录和会话，切回页签保留选择', async ({ page }) => {
    await page.setViewportSize({ width: 1040, height: 670 })
    const wsl = { sessionId: 'sess-wsl', title: 'WSL 会话', cwd: '/home/demo/wsl-tools', wsl: true, daysAgo: 0, input: 150, output: 50 }
    await gotoSessions(page, {
      ...SEED_SESSIONS,
      codex: { ...SEED_SESSIONS.codex, sessions: [...SEED_SESSIONS.codex.sessions, wsl] },
    })
    const environment = page.getByRole('button', { name: '会话环境', exact: true })
    const directory = page.getByRole('button', { name: '目录筛选', exact: true })
    const environmentBox = (await environment.boundingBox())!
    const directoryBox = (await directory.boundingBox())!
    expect(directoryBox).toMatchObject({ y: environmentBox.y, width: environmentBox.width })
    expect(directoryBox.x).toBeGreaterThanOrEqual(environmentBox.x + environmentBox.width)
    await page.screenshot({ path: test.info().outputPath('codex-session-environment.png'), animations: 'disabled' })
    await directory.click()
    await page.getByRole('menuitemradio', { name: /demo-icons/ }).click()
    await expect(page.locator('.sess-row')).toHaveCount(1)

    await environment.click()
    await expect(page.getByRole('menuitemradio')).toHaveText(['全部环境', '本机', 'WSL · Ubuntu'])
    await page.getByRole('menuitemradio', { name: 'WSL · Ubuntu', exact: true }).click()
    await expect(page.locator('.sess-row')).toHaveCount(1)
    await expect(page.locator('.sess-row[data-sid="sess-wsl"]')).toBeVisible()
    await directory.click()
    await expect(page.getByRole('menuitemradio', { name: /demo-icons|demo-notes/ })).toHaveCount(0)
    await page.getByRole('menuitemradio', { name: /wsl-tools/ }).click()
    await expect(page.getByRole('button', { name: '清空此目录' })).toHaveCount(0)

    await page.getByRole('button', { name: '用量', exact: true }).click()
    await page.locator('.cx-tab', { hasText: '会话' }).click()
    await expect(environment).toHaveText('WSL · Ubuntu')
    await expect(directory).toContainText('wsl-tools')

    await page.getByRole('textbox', { name: '搜索会话标题', exact: true }).fill('图标')
    await expect(page.locator('.sess-row')).toHaveCount(0)
    await environment.click()
    await expect(page.getByRole('menuitemradio', { name: 'WSL · Ubuntu', checked: true })).toBeVisible()
    await page.getByRole('menuitemradio', { name: '本机', exact: true }).click()
    await expect(page.locator('.sess-row[data-sid="sess-k1l2m3n4o5"]')).toBeVisible()
    await directory.click()
    await expect(page.getByRole('menuitemradio', { name: '全部目录', checked: true })).toBeVisible()
  })

  test('切换页签保留目录筛选', async ({ page }) => {
    await gotoSessions(page)
    await page.getByRole('button', { name: '目录筛选', exact: true }).click()
    await page.getByRole('menuitemradio', { name: /demo-icons/ }).click()
    await expect(page.locator('.sess-row')).toHaveCount(1)
    await page.locator('.cx-tab', { hasText: '回收站' }).click()
    await page.locator('.cx-tab', { hasText: '会话' }).click()
    await expect(page.locator('.sess-row')).toHaveCount(1)
    await expect(page.locator('.sess-row[data-sid="sess-k1l2m3n4o5"]')).toBeVisible()
    expect(await e2e.count(page, LIST_CMD)).toBe(2)
  })

  test('合计量上屏，卡片内展示完整统计', async ({ page }) => {
    await gotoSessions(page)
    await expect(page.locator('.hero-num')).toHaveText('6.51万 Token')
    await expect.poll(() => page.locator('.sess-topbar').evaluate(el => el.getAttribute('data-tip') ?? el.getAttribute('title'))).toMatch(/净输入 8,800 · 输出 5,020 · 缓存命中 5.13万/)

    const row = page.locator('.sess-row').first()
    // 行上直接显示用量与时间；展开档再逐位铺开
    await expect(row.locator('.session-list-time')).toBeVisible()
    await expect(row).toHaveAttribute('aria-expanded', 'true')
    await page.getByText('完整用量明细', { exact: true }).click()
    const facts = page.locator('.sess-card .sess-facts')
    await expect(facts.locator('dt')).toHaveText(['净输入', '缓存命中', '缓存写入', '输出', '其中推理'])
    await expect(facts.locator('dd')).toHaveText(['1,300', '1.1万', '0', '1,400', '400'])
    await expect(page.locator('.sess-usage-kpi')).toContainText('1.37万')
    await expect(page.locator('.sess-detail-updated')).toContainText('1 次请求')
    await expect(page.locator('.sess-kpi-cost')).toHaveAttribute('title', /\$0\.017/)
  })

  test('标题搜索走后端：只填 trim 后的 titleQuery，contentQuery 恒 null', async ({ page }) => {
    await gotoSessions(page)
    await expect(page.locator('.sess-row')).toHaveCount(4)

    await page.getByRole('textbox', { name: '搜索会话标题', exact: true }).fill('  查配额  ')
    await expect(page.locator('.sess-row')).toHaveCount(1)
    await expect(page.locator('.sess-row', { hasText: 'demo-notes' })).toBeVisible()
    expect(await e2e.count(page, LIST_CMD)).toBe(2)
    expect(await argOf(page, LIST_CMD, 'titleQuery')).toBe('查配额')
    expect(await argOf(page, LIST_CMD, 'contentQuery')).toBeNull()

    await expect(page.locator('.sess-title')).toHaveCount(1)
    await expect(page.locator('.sess-title')).toHaveText('查配额刷新链路')

    await page.locator('.search-clear').click()
    await expect(page.locator('.sess-row')).toHaveCount(4)
    expect(await argOf(page, LIST_CMD, 'titleQuery')).toBeNull()
  })

  test('读不到官方目录：整页错误块与重试，不静默出空列表', async ({ page }) => {
    await gotoSessions(page, {
      ...SEED_SESSIONS,
      codex: { ...SEED_SESSIONS.codex, sessionsFail: true },
    }, '.empty-state')
    await expect(page.locator('.empty-title')).toHaveText('读不到官方会话目录')
    await expect(page.locator('.sess-row')).toHaveCount(0)
    await expect(page.locator('.empty-desc')).toHaveAttribute('title', /官方会话目录不可读/)
    await page.locator('.empty-state .action-btn').click()
    expect(await e2e.count(page, LIST_CMD)).toBe(2)
  })
})

const TRASH_LIST_CMD = 'codex_list_trashed_sessions_across_instances'
const MOVE_CMD = 'codex_move_sessions_to_trash_across_instances'
const RESTORE_CMD = 'codex_restore_sessions_from_trash_across_instances'
const DELETE_CMD = 'codex_delete_trashed_sessions_across_instances'
const EMPTY_CMD = 'codex_empty_session_trash_across_instances'
const OPEN_DIR_CMD = 'codex_open_session_location'
const OPEN_FILE_CMD = 'codex_open_session_rollout'

/** 回收站与「打开」两族命令读的是 desko 自己的留底目录：种子只需标题、cwd、体积 */
const SEED_TRASH = {
  settings: { codex_enabled: 'true' },
  codex: {
    accounts: [{ email: 'main@e2e.dev', plan_type: 'pro', current: true }],
    sessions: [
      { sessionId: 'sess-a1b2c3d4e5', title: '修全屏小记的排版', cwd: 'C:\\ws\\demo-notes', projectName: 'demo-notes', daysAgo: 0, input: 12300, cached: 11000, output: 1400, sizeBytes: 1536 },
      { sessionId: 'sess-k1l2m3n4o5', title: 'desko 侧栏图标盘点', cwd: 'C:\\ws\\demo-icons', daysAgo: 5, input: 45000, cached: 40000, output: 3200 },
    ],
    trash: [
      { sessionId: 'sess-t1t2t3t4t5', title: '查配额刷新链路', cwd: 'C:\\ws\\demo-notes', daysAgo: 1, sizeBytes: 2048 },
      // 没标题的一条：回收站行上同样要收成短 ID
      { sessionId: 'sess-u6u7u8u9u0', title: 'sess-u6u7u8u9u0', cwd: 'C:\\ws\\demo-icons', daysAgo: 3, sizeBytes: 3 * 1024 * 1024 },
    ],
  },
}

const CONFIRM_OK = '.confirm-dialog .dialog-footer button'

test.describe('Codex 会话回收站', () => {
  async function gotoTab(page: Page, tab: string, until: string) {
    await page.locator('a.nav-item[href="/codex"]').click()
    await expect(page.locator('.acc-row').first()).toBeVisible()
    await page.locator('.cx-tab', { hasText: tab }).click()
    await expect(page.locator(until).first()).toBeVisible()
  }

  test('移到回收站：先确认，官方列表与合计量同时收掉这条', async ({ page }) => {
    await bootUnlocked(page, SEED_SESSIONS)
    await gotoTab(page, '会话', '.sess-row')
    await expect(page.locator('.hero-num')).toHaveText('6.51万 Token')
    await expect.poll(() => page.locator('.sess-topbar').evaluate(el => el.getAttribute('data-tip') ?? el.getAttribute('title'))).toMatch(/净输入 8,800 · 输出 5,020 · 缓存命中 5.13万/)

    const row = page.locator('.sess-row[data-sid="sess-a1b2c3d4e5"]')
    await expect(row).toHaveAttribute('aria-expanded', 'true')
    await expect(page.locator('.sess-acts').getByRole('button').filter({ visible: true })).toHaveText(['打开位置', '打开会话文件', '移到回收站'])

    await page.locator('.sess-detail .trash-btn').click()
    const confirm = page.locator('.confirm-dialog')
    await expect(confirm).toContainText('将「修全屏小记的排版」移入回收站？可恢复')
    await confirm.locator('button', { hasText: '取消' }).click()
    await expect(page.locator('.sess-row[data-sid="sess-a1b2c3d4e5"]')).toBeVisible()
    expect(await e2e.count(page, MOVE_CMD)).toBe(0)

    await page.locator('.sess-detail .trash-btn').click()
    await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
    await expectToast(page, '已将 1 条会话移到回收站')
    expect(await argOf(page, MOVE_CMD, 'sessionIds')).toEqual(['sess-a1b2c3d4e5'])
    await expect(page.locator('.sess-row[data-sid="sess-a1b2c3d4e5"]')).toHaveCount(0)
    // 合计量不能拿着已删的那条：65.1K 掉到 51.4K，缓存命中同步少 11K
    await expect(page.locator('.hero-num')).toHaveText('5.14万 Token')
    await expect.poll(() => page.locator('.sess-topbar').evaluate(el => el.getAttribute('data-tip') ?? el.getAttribute('title'))).toMatch(/净输入 7,500 · 输出 3,620 · 缓存命中 4.03万/)
    await expect(page.locator('.workspace-page-count')).toHaveText('3 条')

    await page.locator('.cx-tab', { hasText: '回收站' }).click()
    await expect(page.locator('.thr-row')).toHaveCount(1)
    await expect(page.locator('.thr-title').first()).toHaveText('修全屏小记的排版')
    await expect(page.locator('.thr-meta').first()).toContainText('1.5 KB')
    await expect(page.locator('.thr-meta').first()).toContainText('删除')

    await page.locator('.thr-acts .action-btn').first().click()
    await expect(confirm).toContainText('恢复会话「修全屏小记的排版」？')
    await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
    await expectToast(page, '已恢复 1 条会话')
    expect(await argOf(page, RESTORE_CMD, 'sessionIds')).toEqual(['sess-a1b2c3d4e5'])
    await expect(page.locator('.thr-row')).toHaveCount(0)
    await expect(page.locator('.empty-title')).toHaveText('回收站是空的')

    await page.locator('.cx-tab', { hasText: '会话' }).click()
    await expect(page.locator('.workspace-page-count')).toHaveText('4 条')
    await expect(page.locator('.sess-row[data-sid="sess-a1b2c3d4e5"]')).toBeVisible()
  })

  test('留底清单：时间倒序、体积分档、短 ID，删除与清空只动留底', async ({ page }) => {
    await bootUnlocked(page, SEED_TRASH)
    await gotoTab(page, '回收站', '.thr-row')
    await expect(page.locator('.thr-row')).toHaveCount(2)
    await expect(page.locator('.workspace-page-count')).toHaveText('0 个账号 · 2 条会话')
    // 停在账号档与回收站档都不该去扫官方会话目录
    expect(await e2e.count(page, LIST_CMD)).toBe(0)

    const first = page.locator('.thr-row').first()
    await expect(first.locator('.thr-title')).toHaveText('查配额刷新链路')
    await expect(first.locator('.thr-meta')).toContainText(/删除/)
    await expect(first.locator('.thr-meta')).toContainText('2.0 KB')
    await expect(first.locator('.badge')).toHaveText('会话 · demo-notes')
    const second = page.locator('.thr-row').nth(1)
    await expect(second.locator('.thr-title')).toHaveText('sess-u6u…')
    await expect(second.locator('.thr-meta')).toContainText('3.0 MB')

    await second.getByRole('button', { name: /彻底删除会话/ }).click()
    await expect(page.locator('.confirm-dialog')).toContainText('删除后无法恢复')
    await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
    await expectToast(page, '已永久删除 1 条回收站会话，释放约 3.0 MB')
    expect(await argOf(page, DELETE_CMD, 'sessionIds')).toEqual(['sess-u6u7u8u9u0'])
    await expect(page.locator('.thr-row')).toHaveCount(1)

    // 清空会话只处理会话留底。
    await page.getByRole('button', { name: /^清空(已删除)?会话$/ }).click()
    await expect(page.locator('.confirm-dialog')).toContainText('永久删除回收站中的 1 条会话？')
    await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
    await expectToast(page, '已清空 Codex 会话回收站，永久删除 1 条会话，释放约 2.0 KB')
    await expect(page.locator('.empty-title')).toHaveText('回收站是空的')
    // 两份留底都空了，节头连同「清空」一起退场
    await expect(page.getByRole('button', { name: /^清空(已删除)?会话$/ })).toHaveCount(0)
    expect(await e2e.count(page, LIST_CMD)).toBe(0)
  })

  test('进回收站档不扫官方目录，切回会话档才重扫', async ({ page }) => {
    await bootUnlocked(page, SEED_TRASH)
    await gotoTab(page, '会话', '.sess-row')
    expect(await e2e.count(page, LIST_CMD)).toBe(1)
    await page.locator('.cx-tab', { hasText: '回收站' }).click()
    await expect(page.locator('.thr-row')).toHaveCount(2)
    expect(await e2e.count(page, LIST_CMD)).toBe(1)
    await page.locator('.cx-tab', { hasText: '会话' }).click()
    await expect(page.locator('.sess-row')).toHaveCount(2)
    expect(await e2e.count(page, LIST_CMD)).toBe(2)
  })

  test('打开位置与打开会话文件：按 sessionId 调用，成功不播 toast', async ({ page }) => {
    await bootUnlocked(page, SEED_SESSIONS)
    await gotoTab(page, '会话', '.sess-row')
    await page.locator('.sess-row[data-sid="sess-k1l2m3n4o5"]').click()

    await page.locator('.sess-acts').getByRole('button', { name: '打开位置', exact: true }).click()
    expect(await e2e.count(page, OPEN_DIR_CMD)).toBe(1)
    expect(await argOf(page, OPEN_DIR_CMD, 'sessionId')).toBe('sess-k1l2m3n4o5')
    await page.locator('.sess-acts').getByRole('button', { name: '打开会话文件', exact: true }).click()
    expect(await e2e.count(page, OPEN_FILE_CMD)).toBe(1)
    expect(await argOf(page, OPEN_FILE_CMD, 'sessionId')).toBe('sess-k1l2m3n4o5')
    await expect(page.locator('.toast')).toHaveCount(0)
    // 展开详情不取数：进档那一轮已经预取过
    expect(await e2e.count(page, STATS_CMD)).toBe(1)
  })

  test('系统程序打不开：一条红色 toast，列表一条不少', async ({ page }) => {
    await bootUnlocked(page, { ...SEED_TRASH, codex: { ...SEED_TRASH.codex, openFail: true } })
    await gotoTab(page, '会话', '.sess-row')
    await expect(page.locator('.sess-row').first()).toHaveAttribute('aria-expanded', 'true')
    await page.locator('.sess-acts').getByRole('button', { name: '打开位置', exact: true }).click()
    await expectToast(page, '打开系统程序失败（e2e）')
    await expect(page.locator('.sess-row')).toHaveCount(2)
  })

  test('回收站读不到：整页错误块与重试，不读成「回收站是空的」', async ({ page }) => {
    await bootUnlocked(page, { ...SEED_TRASH, codex: { ...SEED_TRASH.codex, trashFail: true } })
    await gotoTab(page, '回收站', '.empty-state')
    await expect(page.locator('.empty-title')).toHaveText('读不到回收站清单')
    await expect(page.locator('.empty-desc')).toHaveAttribute('title', /回收站清单不可读/)
    await page.locator('.empty-state .action-btn').click()
    expect(await e2e.count(page, TRASH_LIST_CMD)).toBe(2)
  })

  test('移到回收站失败：红色 toast，官方列表与留底都不动', async ({ page }) => {
    await bootUnlocked(page, { ...SEED_SESSIONS, codex: { ...SEED_SESSIONS.codex, trashFail: true } })
    await gotoTab(page, '会话', '.sess-row')
    await expect(page.locator('.sess-row').first()).toHaveAttribute('aria-expanded', 'true')
    await page.locator('.sess-detail .trash-btn').click()
    await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
    await expectToast(page, '会话移入回收站失败（e2e）')
    await expect(page.locator('.sess-row')).toHaveCount(4)
    expect(await e2e.count(page, TRASH_LIST_CMD)).toBe(0)
  })
})

const RECYCLED_LIST_CMD = 'list_codex_recycled_accounts'
const RECYCLED_RESTORE_CMD = 'restore_codex_recycled_account'
const RECYCLED_DELETE_CMD = 'delete_codex_recycled_account'
const RECYCLED_EMPTY_CMD = 'empty_codex_recycle_bin'

/** 两份留底同时在档：分区顺序、各自小计与「清空只管自己那一节」都要拍得到 */
const SEED_BOTH = {
  settings: { codex_enabled: 'true' },
  codex: {
    accounts: [{ email: 'main@e2e.dev', plan_type: 'pro', current: true }],
    sessions: [
      { sessionId: 'sess-a1b2c3d4e5', title: '修全屏小记的排版', cwd: 'C:\\ws\\demo-notes', daysAgo: 0, input: 12300, output: 1400 },
    ],
    trash: [
      { sessionId: 'sess-t1t2t3t4t5', title: '查配额刷新链路', cwd: 'C:\\ws\\demo-notes', daysAgo: 1, sizeBytes: 2048 },
    ],
    recycled: [
      { email: 'old@e2e.dev', account_name: '旧手机上的号', plan_type: 'plus', hoursAgo: 6 },
      // 没名字的留底：行上必须退回邮箱，不能摆个空白标题
      { email: 'gone@e2e.dev', plan_type: 'pro', hoursAgo: 30 },
    ],
  },
}

/** 只剩账号留底的一档：错误块要在两份清单都读不出东西时才拍得到 */
const SEED_ACC_ONLY = {
  settings: { codex_enabled: 'true' },
  codex: {
    accounts: [{ email: 'main@e2e.dev', plan_type: 'pro', current: true }],
    recycled: SEED_BOTH.codex.recycled,
  },
}

test.describe('Codex 账号回收站', () => {
  async function gotoTrash(page: Page, config = SEED_BOTH, until = '.thr-row') {
    await bootUnlocked(page, config)
    await page.locator('a.nav-item[href="/codex"]').click()
    await expect(page.locator('.acc-row').first()).toBeVisible()
    await page.locator('.cx-tab', { hasText: '回收站' }).click()
    await expect(page.locator(until).first()).toBeVisible()
  }

  test('两份留底混排，分段可按类型筛选并显示对应清空入口', async ({ page }) => {
    await gotoTrash(page)
    await expect(page.locator('.thr-tabs button')).toHaveText(['全部 3', '账号 2', '会话 1'])
    await expect(page.locator('.thr-row')).toHaveCount(3)
    await page.getByRole('tab', { name: '会话 1' }).click()
    await expect(page.locator('.thr-row')).toHaveCount(1)
    await expect(page.getByRole('button', { name: '清空已删除会话' })).toBeVisible()
    await page.getByRole('tab', { name: '账号 2' }).click()
    await expect(page.getByRole('button', { name: '清空已删除账号' })).toBeVisible()
    const first = page.locator('.thr-row[data-rid]').first()
    await expect(first.locator('.thr-title')).toHaveText('旧手机上的号')
    await expect(first.locator('.badge')).toHaveText('账号 · plus')
    await expect(first.locator('.thr-sub')).toHaveText('old@e2e.dev')
    await expect(first.locator('.thr-meta')).toContainText(/删除/)
    await expect(page.locator('.thr-row[data-rid]').nth(1).locator('.thr-title')).toHaveText('gone@e2e.dev')
    // 标题已经是邮箱时，第二行不得再复读一遍
    await expect(page.locator('.thr-row[data-rid]').nth(1).locator('.thr-sub')).toHaveCount(0)
    // 快照只出摘要那几列：行上不得出现凭据字段的形状
    await expect(page.locator('.thr-row').first()).not.toContainText('at-e2e')
    await expect(page.locator('.thr-view .page-note')).toHaveCount(0)
  })

  test('删除账号真的落进留底：账号页少一条、回收站多一行，恢复后回到列表', async ({ page }) => {
    await gotoCodex(page, TWO)
    await rowMenu(page, 'back@e2e.dev', '删除')
    await expect(page.locator('.confirm-dialog')).toContainText('移入回收站？可恢复')
    await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
    await expectToast(page, '已移进回收站')
    await expect(page.locator('.acc-row')).toHaveCount(1)

    await page.locator('.cx-tab', { hasText: '回收站' }).click()
    await expect(page.locator('.thr-row[data-rid]')).toHaveCount(1)
    await expect(page.locator('.thr-title').first()).toHaveText('back@e2e.dev')
    expect(await e2e.count(page, RECYCLED_LIST_CMD)).toBe(1)

    await page.locator('.thr-acts .action-btn').first().click()
    await expect(page.locator('.confirm-dialog')).toContainText('当前 Codex 登录不受影响')
    await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
    await expectToast(page, '已恢复到账号列表')
    expect(await argOf(page, RECYCLED_RESTORE_CMD, 'recycleId')).toBeTruthy()
    await expect(page.locator('.thr-row[data-rid]')).toHaveCount(0)
    await expect(page.locator('.empty-title')).toHaveText('回收站是空的')

    // 恢复的判据不是留底行少了，而是那条号真的回到账号页
    await page.locator('.cx-tab', { hasText: '账号' }).click()
    await expect(page.locator('.acc-row')).toHaveCount(2)
    await expect(accountRow(page, 'back@e2e.dev')).toBeVisible()
  })

  test('彻底删除只掉一行；清空发的是刚看到的那批 id', async ({ page }) => {
    await gotoTrash(page)
    const gone = await page.locator('.thr-row[data-rid]').first().getAttribute('data-rid')
    await page.locator('.thr-row[data-rid]').first().getByRole('button', { name: /彻底删除账号/ }).click()
    await expect(page.locator('.confirm-dialog')).toContainText('永久删除账号「旧手机上的号」？')
    await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
    await expectToast(page, '账号已彻底删除')
    expect(await argOf(page, RECYCLED_DELETE_CMD, 'recycleId')).toBe(gone)
    await expect(page.locator('.thr-row[data-rid]')).toHaveCount(1)

    const rest = await page.locator('.thr-row[data-rid]').first().getAttribute('data-rid')
    await page.getByRole('button', { name: /^清空(已删除)?账号$/ }).click()
    await expect(page.locator('.confirm-dialog')).toContainText('永久删除回收站中的 1 个账号？')
    await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
    await expectToast(page, '已彻底删除 1 个账号')
    expect(await argOf(page, RECYCLED_EMPTY_CMD, 'recycleIds')).toEqual([rest])
    await expect(page.locator('.thr-row[data-rid]')).toHaveCount(0)
    // 账号那一节清空不牵连会话那一节
    await expect(page.locator('.thr-row[data-sid]')).toHaveCount(1)
    await expect(page.locator('.workspace-page-count')).toHaveText('0 个账号 · 1 条会话')
  })

  test('批量删除也是逐条留底', async ({ page }) => {
    await gotoCodex(page, TWO)
    await page.locator('.cx-band-controls .bar-btn', { hasText: '选择' }).click()
    await accountRow(page, 'main@e2e.dev').click()
    await accountRow(page, 'back@e2e.dev').click()
    await page.locator('.batch-dock .dock-btn', { hasText: '删除选中' }).click()
    await expect(page.locator('.confirm-dialog')).toContainText('当前 Codex 登录不受影响。删除过程可暂停')
    await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
    const dialog = page.locator('.batch-delete-dialog')
    await expect(dialog.locator('.bd-done')).toHaveText('2')
    await dialog.locator('.dialog-footer button', { hasText: '关闭' }).click()
    await expect(page.locator('.acc-row')).toHaveCount(0)

    await page.locator('.cx-tab', { hasText: '回收站' }).click()
    await expect(page.locator('.thr-row[data-rid]')).toHaveCount(2)
    await expect(page.locator('.workspace-page-count')).toHaveText('2 个账号 · 0 条会话')
  })

  test('留底读不到：错误块与重试，不读成「回收站是空的」', async ({ page }) => {
    await gotoTrash(page, { ...SEED_ACC_ONLY, codex: { ...SEED_ACC_ONLY.codex, recycledFail: true } }, '.empty-state')
    await expect(page.locator('.empty-title')).toHaveText('读不到回收站清单')
    await expect(page.locator('.empty-desc')).toHaveAttribute('title', /账号回收目录不可读/)
    await page.locator('.empty-state .action-btn').click()
    expect(await e2e.count(page, RECYCLED_LIST_CMD)).toBe(2)
  })

  test('两份留底都扫官方目录之外：停在回收站不发会话列表命令', async ({ page }) => {
    await gotoTrash(page)
    expect(await e2e.count(page, LIST_CMD)).toBe(0)
    expect(await e2e.count(page, RECYCLED_LIST_CMD)).toBe(1)
    await page.locator('.cx-band-controls .cx-refresh').click()
    await expect(page.locator('.thr-row[data-rid]')).toHaveCount(2)
    expect(await e2e.count(page, RECYCLED_LIST_CMD)).toBe(2)
  })
})

const DELETE_START_CMD = 'start_codex_batch_delete'
const DELETE_GET_CMD = 'get_codex_batch_delete'
const DELETE_CLEAR_CMD = 'clear_codex_batch_delete'

/** 四条号 + 逐条延时：删除作业没有中间态就等于没做，暂停与续跑都要有东西可断言 */
const FOUR = (extra: Record<string, unknown> = {}) => ({
  settings: { codex_enabled: 'true' },
  codex: {
    accounts: [
      { email: 'd1@e2e.dev' },
      { email: 'd2@e2e.dev' },
      { email: 'd3@e2e.dev' },
      { email: 'd4@e2e.dev' },
    ],
    ...extra,
  },
})
const FOUR_EMAILS = ['d1@e2e.dev', 'd2@e2e.dev', 'd3@e2e.dev', 'd4@e2e.dev']

/** 勾满四条 → 删除选中 → 确认，回来的是作业弹窗 */
async function startDeleteJob(page: Page, config = FOUR()) {
  await gotoCodex(page, config)
  await page.locator('.cx-band-controls .bar-btn', { hasText: '选择' }).click()
  for (const email of FOUR_EMAILS) await accountRow(page, email).click()
  await page.locator('.batch-dock .dock-btn', { hasText: '删除选中' }).click()
  await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
  const dialog = page.locator('.batch-delete-dialog')
  await expect(dialog).toBeVisible()
  return dialog
}

test.describe('Codex 批量删除作业', () => {
  test('弹窗按 jobId 轮询，逐条推进到终态即停', async ({ page }) => {
    const dialog = await startDeleteJob(page, FOUR({ deleteStepMs: 260 }))
    await expect(dialog).toHaveAttribute('data-status', 'completed')
    await expect(dialog.locator('.bd-done')).toHaveText('4')
    await expect(dialog.locator('.bd-total')).toHaveText('4')
    expect(await e2e.count(page, DELETE_START_CMD)).toBe(1)
    expect(await e2e.count(page, DELETE_GET_CMD)).toBeGreaterThan(1)
    // 终态之后不再白问：轮询停在 completed 那一拍
    const after = await e2e.count(page, DELETE_GET_CMD)
    await page.waitForTimeout(900)
    expect(await e2e.count(page, DELETE_GET_CMD)).toBe(after)
  })

  test('暂停停在中间：已删的那几条进回收站，续跑接着删剩下的', async ({ page }) => {
    // 步进 700ms：这一条要的是「暂停落在中间」。260ms 时整批只有 1.04s，
    // 12 worker 并跑时点「暂停」的这几拍就能删完，落在终态上，done 就成了 4。
    const dialog = await startDeleteJob(page, FOUR({ deleteStepMs: 700 }))
    await expect(dialog.locator('.bd-done')).not.toHaveText('0')
    await dialog.locator('.dialog-footer button', { hasText: '暂停' }).click()
    await expect(dialog).toHaveAttribute('data-status', 'paused')

    const frozen = await dialog.locator('.bd-done').innerText()
    await page.waitForTimeout(900)
    // 暂停之后计数必须钉住：剩下的没动
    await expect(dialog.locator('.bd-done')).toHaveText(frozen)
    await expect(dialog.locator('.bd-total')).toHaveText('4')
    const done = Number(frozen)
    expect(done).toBeLessThan(4)
    await expect(page.locator('.acc-row')).toHaveCount(4 - done)

    await dialog.locator('.dialog-footer button', { hasText: '继续' }).click()
    await expect(dialog).toHaveAttribute('data-status', 'completed')
    await expect(page.locator('.acc-row')).toHaveCount(0)
    await dialog.locator('.dialog-footer button', { hasText: '关闭' }).click()

    await page.locator('.cx-tab', { hasText: '回收站' }).click()
    await expect(page.locator('.thr-row[data-rid]')).toHaveCount(4)
  })

  test('失败条目进明细并带开局抄下的邮箱，重试只跑那几条', async ({ page }) => {
    const dialog = await startDeleteJob(page, FOUR({ deleteFailEmails: ['d2@e2e.dev'] }))
    await expect(dialog).toHaveAttribute('data-status', 'failed')
    await expect(dialog.locator('.bd-done')).toHaveText('4')
    await expect(dialog.locator('.bd-fail')).toContainText('失败')
    await expect(dialog.locator('.bd-row')).toHaveCount(1)
    await expect(dialog.locator('.bd-mail')).toHaveText('d2@e2e.dev')
    await expect(dialog.locator('.bd-err')).toHaveText('令牌已失效，这一条删不掉（e2e）')
    // 没删掉的那条还留在账号页，明细里的邮箱却早已不在列表里——反查必 miss
    await expect(page.locator('.acc-row')).toHaveCount(1)

    await dialog.locator('.dialog-footer button', { hasText: '重试失败' }).click()
    await expect(dialog).toHaveAttribute('data-status', 'completed')
    // 重试这一轮重新计数：total 是失败的那 1 条，不是原来的 4 条
    await expect(dialog.locator('.bd-total')).toHaveText('1')
    await expect(dialog.locator('.bd-done')).toHaveText('1')
    await expect(dialog.locator('.bd-list')).toHaveCount(0)
    await expect(page.locator('.acc-row')).toHaveCount(0)

    await dialog.locator('.dialog-footer button', { hasText: '关闭' }).click()
    await expect(page.locator('.batch-delete-dialog')).toHaveCount(0)
    await expect(page.locator('.batch-dock')).toHaveCount(0)
    expect(await e2e.count(page, DELETE_CLEAR_CMD)).toBe(1)
  })

  test('收窗不停作业：dock 那条入口就是重开的把手，切页面回来还在', async ({ page }) => {
    const dialog = await startDeleteJob(page, FOUR({ deleteStepMs: 260 }))
    await expect(dialog).toHaveAttribute('data-status', 'running')
    await dialog.locator('.dialog-close').click()
    await expect(page.locator('.batch-delete-dialog')).toHaveCount(0)

    const dockJob = page.locator('.batch-dock .dock-btn.job')
    await expect(dockJob).toBeVisible()
    await expect(dockJob).toContainText('删除中')
    // 换档时 dock 随账号页一起收起，作业本身不因此停一拍
    await page.locator('.cx-tab', { hasText: '会话' }).click()
    await expect(page.locator('.batch-dock')).toHaveCount(0)
    await page.locator('.cx-tab', { hasText: '账号' }).click()
    await expect(dockJob).toBeVisible()

    await dockJob.click()
    const again = page.locator('.batch-delete-dialog')
    await expect(again).toBeVisible()
    await expect(again.locator('.bd-done')).not.toHaveText('0')
    await expect(again).toHaveAttribute('data-status', 'completed')
    await again.locator('.dialog-footer button', { hasText: '关闭' }).click()
    await expect(page.locator('.batch-dock')).toHaveCount(0)
  })

  test('放弃暂停中的任务：走 clear，已删掉的那几条留在回收站', async ({ page }) => {
    const dialog = await startDeleteJob(page, FOUR({ deleteStepMs: 260 }))
    await expect(dialog.locator('.bd-done')).not.toHaveText('0')
    await dialog.locator('.dialog-footer button', { hasText: '暂停' }).click()
    await expect(dialog).toHaveAttribute('data-status', 'paused')
    const done = Number(await dialog.locator('.bd-done').innerText())

    await dialog.locator('.dialog-footer button', { hasText: '放弃任务' }).click()
    const confirm = page.locator('.confirm-dialog')
    await expect(confirm).toContainText('已删除的账号可在回收站恢复')
    expect(await e2e.count(page, DELETE_CLEAR_CMD)).toBe(0)
    await confirm.getByRole('button', { name: '取消', exact: true }).click()
    await expect(dialog).toHaveAttribute('data-status', 'paused')
    expect(await e2e.count(page, DELETE_CLEAR_CMD)).toBe(0)
    await dialog.locator('.dialog-footer button', { hasText: '放弃任务' }).click()
    await confirm.getByRole('button', { name: '确定', exact: true }).click()
    await expectToast(page, '任务已放弃，已删除账号可在回收站恢复')
    await expect(page.locator('.batch-delete-dialog')).toHaveCount(0)
    await expect(page.locator('.batch-dock')).toHaveCount(0)
    expect(await e2e.count(page, DELETE_CLEAR_CMD)).toBe(1)
    // 放弃不回滚：删掉的那几条就是那几条
    await expect(page.locator('.acc-row')).toHaveCount(4 - done)

    await page.locator('.cx-tab', { hasText: '回收站' }).click()
    await expect(page.locator('.thr-row[data-rid]')).toHaveCount(done)
  })
})

const USAGE_CMD = 'codex_query_session_usage'
/** 用量档读的还是那四条官方会话：图与「会话」档的合计量必须同账，种子因此直接复用 */
test.describe('Codex 用量图', () => {
  async function gotoUsage(page: Page, config = SEED_SESSIONS, until = '.usg-sum') {
    await bootUnlocked(page, config)
    await page.locator('a.nav-item[href="/codex"]').click()
    await expect(page.locator('.acc-row').first()).toBeVisible()
    await page.locator('.cx-tab', { hasText: '用量' }).click()
    await page.getByRole('navigation', { name: '统计窗口' }).getByRole('button', { name: '近 30 天', exact: true }).click()
    await expect(page.locator(until).first()).toBeVisible()
  }

  const localMidnightSec = () => {
    const d = new Date()
    d.setHours(0, 0, 0, 0)
    return Math.floor(d.getTime() / 1000)
  }

  test('停在别的档不扫目录，进入扫描、短时间返回复用缓存', async ({ page }) => {
    await bootUnlocked(page, SEED_SESSIONS)
    await page.locator('a.nav-item[href="/codex"]').click()
    await expect(page.locator('.acc-row').first()).toBeVisible()
    expect(await e2e.count(page, USAGE_CMD)).toBe(0)

    await page.locator('.cx-tab', { hasText: '用量' }).click()
    await expect(page.locator('.usg-sum')).toBeVisible()
    expect(await e2e.count(page, USAGE_CMD)).toBe(1)

    await page.locator('.cx-tab', { hasText: '账号' }).click()
    await page.locator('.cx-tab', { hasText: '用量' }).click()
    await expect(page.locator('.usg-sum')).toBeVisible()
    expect(await e2e.count(page, USAGE_CMD)).toBe(1)
  })

  test('总量行与柱子同账：净输入拆开缓存、模型表按量降序、扫描耗时上屏', async ({ page }) => {
    await gotoUsage(page)
    // 会话与用量使用相同的单位，完整计数仍可从提示核对。
    await expect(page.locator('.usg-num')).toHaveText('6.51万')
    await expect(page.locator('[data-metric="fresh"] dd')).toHaveText('8,800')
    await expect(page.locator('[data-metric="cached"] dd')).toHaveText('5.13万')
    await expect(page.locator('[data-metric="output"] dd')).toHaveText('5,020')
    await expect(page.locator('.usg-facts')).toContainText('其中推理 1,300')
    await expect(page.locator('.usg-count')).toHaveText('5 次请求 · 4 条会话')
    await expect(page.locator('.workspace-page-count')).toHaveText('5 次请求')

    // 主图按总量标定；净输入、输出两个小图使用各自的刻度。
    await expect(page.locator('.usg-col')).toHaveCount(30)
    await expect(page.locator('.usg-col[data-recorded="true"]')).toHaveCount(4)
    await expect(page.locator('.daily-plot')).toHaveAttribute('data-days', '30')
    await expect(page.locator('.usg-scale[data-metric="fresh"]')).toHaveAttribute('data-max', '5600')
    await expect(page.locator('.usg-scale[data-metric="total"]')).toHaveAttribute('data-max', '54000')
    const seg = async (index: number) =>
      page
        .locator('.usg-col[data-recorded="true"]')
        .nth(index)
        .evaluate((el) => ({
          height: parseFloat((el.querySelector('.usg-stack') as HTMLElement).style.height),
          total: Number(el.querySelector('.usg-stack')!.getAttribute('data-value')),
          fresh: parseFloat((el.querySelector('.usg-fresh') as HTMLElement).style.height),
          cached: parseFloat((el.querySelector('.usg-cached') as HTMLElement).style.height),
        }))
    for (const [index, fresh, cached] of [[0, 1700, 300], [1, 5000, 40000]]) {
      const bar = await seg(index)
      expect(bar.height).toBeCloseTo(bar.total / 54000 * 100, 4)
      expect(bar.fresh).toBeCloseTo(fresh / bar.total * 100, 4)
      expect(bar.cached).toBeCloseTo(cached / bar.total * 100, 4)
    }
    await page.getByRole('tab', { name: /每日明细/ }).click()
    await expect(page.locator('.usg-day-row')).toHaveCount(4)
    await expect(page.locator('.usg-day-total').first()).toHaveText('1.37万')
    await expect(page.locator('.usg-scan')).toHaveText('4 个文件 · 1.7 s')

    await page.getByRole('tab', { name: /按模型/ }).click()
    await expect(page.locator('.usg-model-row')).toHaveCount(2)
    await expect(page.locator('.usg-model-row').first().locator('.usg-model-name')).toHaveText('gpt-5.1-codex')
    await expect(page.locator('.usg-model-row').first().locator('.usg-model-num')).toHaveText('6.19万')
    await expect(page.locator('.usg-model-row').first().locator('.usg-model-pct')).toHaveText('95.1%')
    await expect(page.locator('.usg-model-row').nth(1).locator('.usg-model-pct')).toHaveText('4.9%')
    const fill = await page.locator('.usg-model-row').first().locator('.usg-fill').evaluate((el) => (el as HTMLElement).style.width)
    expect(fill).toBe('95.1%')
  })

  test('同一快照切窗口：周档筛掉 9 天前那条，全部档不带起点', async ({ page }) => {
    await gotoUsage(page)
    expect((await argOf(page, USAGE_CMD, 'windows')).month).toBe(localMidnightSec() - 29 * 86_400)
    expect(Math.abs(await argOf(page, USAGE_CMD, 'toTimestamp') - Math.floor(Date.now() / 1000))).toBeLessThanOrEqual(1)

    await page.getByRole('navigation', { name: '统计窗口' }).getByRole('button', { name: '近 7 天', exact: true }).click()
    await expect(page.locator('.usg-num')).toHaveText('6.28万')
    expect((await argOf(page, USAGE_CMD, 'windows')).week).toBe(localMidnightSec() - 6 * 86_400)
    await expect(page.locator('.usg-col[data-recorded="true"]')).toHaveCount(3)
    // 文件还在那儿：筛掉的是窗口，不是扫过的目录
    await expect(page.locator('.usg-scan')).toHaveText('4 个文件 · 1.7 s')

    await page.getByRole('navigation', { name: '统计窗口' }).getByRole('button', { name: '全部', exact: true }).click()
    expect((await argOf(page, USAGE_CMD, 'windows')).all).toBe(null)
    await expect(page.locator('.usg-num')).toHaveText('6.51万')

    expect(await e2e.count(page, USAGE_CMD)).toBe(1)
    // 同档再点一次：账没变就不该重扫
    const before = await e2e.count(page, USAGE_CMD)
    await page.getByRole('navigation', { name: '统计窗口' }).getByRole('button', { name: '全部', exact: true }).click()
    expect(await e2e.count(page, USAGE_CMD)).toBe(before)
  })

  test('读不到用量：整页错误块与重试，不读成「这个窗口没有记录」', async ({ page }) => {
    await gotoUsage(
      page,
      { ...SEED_SESSIONS, codex: { ...SEED_SESSIONS.codex, usageFail: true } },
      '.empty-state',
    )
    await expect(page.locator('.empty-title')).toHaveText('读不到用量')
    await expect(page.locator('.empty-desc')).toHaveAttribute('title', /用量统计失败/)
    await expect(page.locator('.usg-chart')).toHaveCount(0)
    await page.locator('.empty-state .action-btn').click()
    expect(await e2e.count(page, USAGE_CMD)).toBe(3)
  })

  test('范围里没有记录：明确显示零与空态，切换全部可以查看旧记录', async ({ page }) => {
    await gotoUsage(page, {
      ...SEED_SESSIONS,
      codex: {
        ...SEED_SESSIONS.codex,
        sessions: [{ sessionId: 'sess-old12345', title: '一个月前的旧账', cwd: 'C:\\ws\\demo-notes', daysAgo: 40, input: 5000, output: 500 }],
      },
    }, '.empty-state')
    await expect(page.locator('.empty-title')).toHaveText('这段时间没有用量记录')
    await expect(page.locator('.usg-num')).toHaveText('0')
    await expect(page.locator('.usg-chart')).toHaveCount(0)

    await page.getByRole('navigation', { name: '统计窗口' }).getByRole('button', { name: '全部', exact: true }).click()
    await expect(page.locator('.usg-num')).toHaveText('5,500')
    await expect(page.locator('.usg-col[data-recorded="true"]')).toHaveCount(1)
  })

  test('移到回收站后回用量档：那一天少一笔，页头轮数跟着减', async ({ page }) => {
    await gotoUsage(page)
    await expect(page.locator('.usg-num')).toHaveText('6.51万')

    await page.locator('.cx-tab', { hasText: '会话' }).click()
    await expect(page.locator('.sess-row[data-sid="sess-a1b2c3d4e5"]')).toHaveAttribute('aria-expanded', 'true')
    await page.locator('.sess-detail .trash-btn').click()
    await page.locator(CONFIRM_OK, { hasText: '确定' }).click()
    await expectToast(page, '已将 1 条会话移到回收站')

    await page.locator('.cx-tab', { hasText: '用量' }).click()
    await expect(page.locator('.usg-num')).toHaveText('5.14万')
    await expect(page.locator('.usg-col[data-recorded="true"]')).toHaveCount(3)
    await expect(page.locator('.workspace-page-count')).toHaveText('4 次请求')
    // 返回用量档补扫官方目录，统计包含刚完成的移动。
    expect(await e2e.count(page, USAGE_CMD)).toBe(2)
  })

  test('查看回收站不触发用量统计，返回用量档复用缓存且总量不变', async ({ page }) => {
    await gotoUsage(page)
    expect(await e2e.count(page, USAGE_CMD)).toBe(1)
    const total = await page.locator('.usg-num').textContent()

    await page.locator('.cx-tab', { hasText: '回收站' }).click()
    await expect(page.locator('.empty-title')).toHaveText('回收站是空的')
    expect(await e2e.count(page, USAGE_CMD)).toBe(1)

    await page.locator('.cx-tab', { hasText: '用量' }).click()
    await expect(page.locator('.usg-sum')).toBeVisible()
    await expect(page.locator('.usg-num')).toHaveText(total!)
    expect(await e2e.count(page, USAGE_CMD)).toBe(1)
  })
})
