import { test, expect, Page } from '@playwright/test'
import { bootUnlocked, e2e, E2E_PASSWORD, expectToast, openSettings, visiblePane } from '../helpers'
import { AuthPage } from '../pages/auth-page'
import { webApp } from '../web-helpers'

const ROOT = { settings: { tunnel_enabled: 'true' } }

/** 一条已登记、已指过来的服务：多数用例要从"准备已就绪"起步 */
const LIVE = { hostname: 'files.example.com', port: 8421, label: '局域网传输', preset: 'fileshare', routed: true }
const READY = { bound: true, installed: true, authorized: true, tunnelId: 'e2e-tunnel-0001', tunnelName: 'desko-a' }

async function gotoTunnel(page: Page, config = ROOT) {
  await bootUnlocked(page, config)
  await page.locator('a.nav-item[href="/tunnel"]').click()
  await expect(page.locator('.tn-card').first()).toBeVisible()
}

/** 状态机由 bound / alive / registered 三格组合出来，用例只喂这三格 */
function state(bound: boolean, alive: boolean, registered: boolean, extra = {}) {
  return { ...ROOT, tunnel: { bound, alive, registered, ...extra } }
}

/** 准备流走完后页面主角是服务列表，行按子域取 */
const svcRow = (page: Page, host: string) => page.locator('.tn-card.services .tunnel-flow', { hasText: host })
const addServiceButton = (page: Page) => page.getByRole('button', { name: '添加映射', exact: true })

const configuration = (page: Page) => page.getByRole('dialog', { name: 'Cloudflare 隧道接入配置' })
async function openConfiguration(page: Page) {
  await page.getByRole('button', { name: '接入配置', exact: true }).click()
  await expect(configuration(page)).toBeVisible()
}

async function openDetail(page: Page) {
  await page.getByRole('button', { name: '连接诊断', exact: true }).click()
}

async function addService(page: Page, host: string, port: string, label = '') {
  await addServiceButton(page).click()
  const dlg = page.locator('.tunnel-service-dialog')
  if (label) await dlg.locator('#tn-svc-name').fill(label)
  await dlg.locator('#tn-svc-host').fill(host.replace(/\.example\.com$/i, ''))
  await dlg.locator('#tn-svc-port').fill(port)
  await dlg.locator('.dialog-footer .btn-primary').click()
}

test.describe('内网穿透', () => {
  test('开关默认关：没有侧栏入口，直达 /tunnel 被带回小记页', async ({ page }) => {
    await bootUnlocked(page, {}, '/tunnel')
    await expect(page).toHaveURL(/\/notes$/)
    await expect(page.locator('a.nav-item[href="/tunnel"]')).toHaveCount(0)
    expect(await e2e.count(page, 'tunnel_status')).toBe(0)
  })

  test('开关只开入口，不自动拉起隧道', async ({ page }) => {
    await bootUnlocked(page)
    await expect(page.locator('a.nav-item[href="/tunnel"]')).toHaveCount(0)
    const dialog = await openSettings(page, 'modules')
    await visiblePane(dialog)
      .locator('.setting-item', { hasText: '内网穿透' })
      .locator('.switch-slider')
      .click()
    await expectToast(page, '内网穿透已开启')
    expect(await e2e.count(page, 'tunnel_start')).toBe(0)
    await dialog.locator('.dialog-close').click()
    await expect(page.locator('a.nav-item[href="/tunnel"]')).toHaveCount(1)
    await page.locator('a.nav-item[href="/tunnel"]').click()
    await expect(page.getByRole('heading', { name: '接入准备' })).toBeVisible()
    const guide = page.getByRole('button', { name: '打开接入配置' })
    await guide.click()
    await expect(configuration(page)).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(guide).toBeFocused()
    await expect(page.getByRole('button', { name: '启动隧道', exact: true })).toHaveCount(0)
    expect(await e2e.count(page, 'tunnel_start')).toBe(0)
  })

  test('未登记服务时隐藏启动钮，保留添加入口', async ({ page }) => {
    await gotoTunnel(page, state(true, false, false, { ...READY }))
    await expect(page.locator('.stage-bar .toggle-btn')).toHaveCount(0)
    await expect(addServiceButton(page)).toBeVisible()
    expect(await e2e.count(page, 'tunnel_start')).toBe(0)
  })

  test('已绑定但未获取程序：启动被拒，原因落在程序上', async ({ page }) => {
    await gotoTunnel(page, state(true, false, false, { ...READY, installed: false, services: [LIVE] }))
    await page.locator('.stage-bar .toggle-btn').click()
    await expectToast(page, '穿透程序未获取')
    await expect(page.locator('.stage-bar .tunnel-status').first()).toContainText('未启动')
  })

  test('启动与停止：状态、控制栏 PID 与按钮文案同步', async ({ page }) => {
    await gotoTunnel(page, state(true, false, false, { ...READY, installed: true, services: [LIVE] }))
    await page.locator('.stage-bar .toggle-btn').click()
    await expectToast(page, '隧道已连接')
    await expect(page.locator('.stage-bar .tunnel-status').first()).toContainText('运行中')
    await expect(page.locator('.strip-meta .mono', { hasText: 'PID' })).toHaveText('PID 424242')
    await expect(page.locator('.stage-bar .toggle-btn')).toHaveText('停止隧道')
    await page.locator('.stage-bar .toggle-btn').click()
    await expectToast(page, '隧道已停止')
    await expect(page.locator('.stage-bar .tunnel-status').first()).toContainText('未启动')
    const idleProcess = page.locator('.strip-meta').getByText('无进程', { exact: true })
    await expect(idleProcess).toBeVisible()
    await expect(idleProcess).not.toHaveClass(/\bmono\b/)
    await openDetail(page)
    const diagnosticProcess = page.locator('.diag-item', { hasText: '运行进程' }).getByText('无进程', { exact: true })
    await expect(diagnosticProcess).toBeVisible()
    await expect(diagnosticProcess).not.toHaveClass(/\bmono\b/)
  })

  test('进程活着但没连上边缘：单独一档「启动中」，不冒充运行中', async ({ page }) => {
    await gotoTunnel(page, state(true, true, false, { ...READY, installed: true, services: [LIVE] }))
    await expect(page.locator('.stage-bar .tunnel-status').first()).toContainText('启动中')
    await openDetail(page)
    await expect(page.locator('.tn-note.chip-warn')).toContainText('进程在跑，尚未连上 Cloudflare 边缘')
  })

  test('运行中即使没有服务，也能停止隧道', async ({ page }) => {
    await gotoTunnel(page, state(true, true, true, { ...READY, services: [] }))
    const stop = page.getByRole('button', { name: '停止隧道', exact: true })
    await expect(stop).toBeEnabled()
    await stop.click()
    expect(await e2e.count(page, 'tunnel_stop')).toBe(1)
    await expect(page.locator('.stage-bar .tunnel-status').first()).toContainText('未启动')
  })

  for (const width of [390, 768]) {
    test(`窄窗口保留完整服务信息，操作可见且弹窗支持键盘（${width}px）`, async ({ page }) => {
      await page.setViewportSize({ width, height: 844 })
      await gotoTunnel(page, { ...ROOT, tunnel: { ...READY, services: [LIVE] } })
      const row = svcRow(page, LIVE.hostname)
      await expect(row).toContainText('127.0.0.1:8421')
      await expect(row.getByRole('button', { name: '复制 局域网传输 的公网地址' })).toBeInViewport()
      expect(await page.locator('.tunnel-page').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      const addService = page.getByRole('button', { name: '添加映射', exact: true })
      await addService.click()
      const dialog = page.getByRole('dialog', { name: '添加本地服务映射' })
      await expect(dialog).toBeVisible()
      await expect(dialog.locator('#tn-svc-name')).toBeFocused()
      await expect(dialog.getByRole('button', { name: '保存', exact: true })).toBeInViewport()
      await page.keyboard.press('Shift+Tab')
      expect(await dialog.evaluate(el => el.contains(document.activeElement))).toBe(true)
      await page.keyboard.press('Escape')
      await expect(dialog).toHaveCount(0)
      await expect(addService).toBeFocused()
    })
  }

  test('获取程序：内容不符与网络失败各说各话', async ({ page }) => {
    await gotoTunnel(page, { ...ROOT, tunnel: { installed: false, fetchFail: 'content' } })
    await openConfiguration(page)
    await page.locator('.tn-card.setup .row-bin .row-btn').click()
    await expectToast(page, '产物校验不符')
    await expect(page.locator('.tn-card.setup .row-bin')).toContainText('下载并校验 cloudflared')

    await bootUnlocked(page, { ...ROOT, tunnel: { installed: false, fetchFail: 'network' } })
    await page.locator('a.nav-item[href="/tunnel"]').click()
    await openConfiguration(page)
    await page.locator('.tn-card.setup .row-bin .row-btn').click()
    await expectToast(page, '下载失败（网络）')
  })

  test('详情：已校验的程序给得出实际哈希', async ({ page }) => {
    await gotoTunnel(page, { ...ROOT, tunnel: { installed: true, authorized: true, sha: '86aee4017b26' } })
    await openDetail(page)
    await expect(page.locator('.diag-item', { hasText: 'SHA-256' }).locator('.mono')).toHaveText('86aee4017b26')
  })

  test('程序未校验：诊断如实显示校验状态', async ({ page }) => {
    await gotoTunnel(page, { ...ROOT, tunnel: { installed: true, authorized: true, sha: 'deadbeef0000' } })
    await openDetail(page)
    await expect(page.locator('.diag-item', { hasText: '程序版本' })).toContainText('未校验')
    const hash = page.locator('.diag-item', { hasText: 'SHA-256' }).getByText('未校验', { exact: true })
    await expect(hash).toBeVisible()
    await expect(hash).not.toHaveClass(/\bmono\b/)
  })

  test('一个命令读失败：其余照读，页上留一句原因', async ({ page }) => {
    await gotoTunnel(page, { ...ROOT, tunnel: { ...READY, services: [LIVE], pollFail: '数据库被占用' } })
    await expect(page.locator('.tn-banner-text', { hasText: '无法读取状态' })).toHaveText('无法读取状态：数据库被占用')
    await expect(page.locator('.tn-banner', { hasText: '无法读取状态' }).getByRole('button', { name: '重试', exact: true })).toHaveText('重试')
    // 剩下四格照常更新：整页不许冻在上一帧，用户得能看出是哪一格读不到
    await expect(page.locator('.tn-card.services')).toContainText('files.example.com')
    await expect(page.locator('.tunnel-strip')).toContainText('desko-a')
  })

  test('尚未获取程序时状态读取失败也能查看诊断', async ({ page }) => {
    await gotoTunnel(page, { ...ROOT, tunnel: { installed: false, pollFail: '数据库被占用' } })
    await expect(page.locator('.tn-banner-text', { hasText: '无法读取状态' })).toContainText('数据库被占用')
    await openDetail(page)
    const diagnostics = page.getByRole('dialog', { name: '隧道连接诊断' })
    await expect(diagnostics).toBeVisible()
    await expect(diagnostics.locator('.diag-item', { hasText: '程序版本' })).toContainText('未获取')
    await page.keyboard.press('Escape')
    await expect(diagnostics).toHaveCount(0)
    await expect(page.getByRole('button', { name: '连接诊断', exact: true })).toBeFocused()
  })

  test.describe('服务列表', () => {
    for (const viewport of [{ width: 1040, height: 670 }, { width: 800, height: 600 }]) {
      test(`切换服务类型保持弹窗与字段位置（${viewport.width}×${viewport.height}）`, async ({ page }) => {
        await page.setViewportSize(viewport)
        await gotoTunnel(page, { ...ROOT, tunnel: READY })
        await addServiceButton(page).click()
        const dlg = page.locator('.tunnel-service-dialog')
        const segments = dlg.getByRole('group', { name: '服务类型' })
        expect(await segments.locator('button').first().evaluate(button => button.clientWidth / button.parentElement!.clientWidth)).toBeGreaterThan(0.45)
        const empty = await dlg.boundingBox()
        await dlg.locator('.seg button', { hasText: '局域网传输' }).click()
        expect(await dlg.boundingBox()).toEqual(empty)
        await dlg.locator('.seg button').last().click()
        expect(await dlg.boundingBox()).toEqual(empty)
        await dlg.locator('#tn-svc-name').fill('文档服务')
        await dlg.locator('#tn-svc-host').fill('docs')
        await dlg.locator('#tn-svc-port').fill('9090')
        const selectors = ['.tunnel-service-dialog', '.dialog-header', '#tn-svc-name', '#tn-svc-host', '#tn-svc-port', '.dialog-footer']
        const before = await Promise.all(selectors.map(selector => page.locator(selector).boundingBox()))
        await dlg.locator('.seg button', { hasText: '局域网传输' }).click()
        const fileshare = await Promise.all(selectors.map(selector => page.locator(selector).boundingBox()))
        expect(fileshare).toEqual(before)
        await dlg.locator('.seg button').last().click()
        const thirdParty = await Promise.all(selectors.map(selector => page.locator(selector).boundingBox()))
        expect(thirdParty).toEqual(before)
        await expect(dlg.locator('#tn-svc-name')).toHaveValue('文档服务')
        await expect(dlg.locator('#tn-svc-host')).toHaveValue('docs')
        await expect(dlg.locator('#tn-svc-port')).toHaveValue('9090')
        await dlg.screenshot({ path: `.tmp/tunnel-dialog-${viewport.width}-${viewport.height}.png` })
      })
    }

    test('空态只有一行添加：登记一条就上一行', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: READY })
      await expect(page.locator('.tn-card.services .services-empty')).toBeVisible()
      await expect(addServiceButton(page)).toHaveCount(1)
      await expect(page.locator('.services h2')).toHaveText('本地服务映射（0）')

      await addService(page, 'Desk.Example.com', '9090', '文档站')
      await expectToast(page, '服务已保存')
      const row = svcRow(page, 'desk.example.com')
      await expect(row).toContainText('127.0.0.1:9090')
      await expect(row).toContainText('文档站')
      await expect(page.locator('.stage-bar .toggle-btn')).toBeEnabled()
      await expect(page.locator('.services h2')).toHaveText('本地服务映射（1）')
      // 输入框里的大小写不是最终值：子域按小写落库，DNS 与配置都按它走
      const snap = await e2e.snapshot(page)
      expect(snap.tunnel.services[0].hostname).toBe('desk.example.com')
      expect(snap.tunnel.services[0].routed).toBe(false)
    })

    test('服务标题显示未应用条数，「应用」逐条指过来', async ({ page }) => {
      await gotoTunnel(page, {
        ...ROOT,
        tunnel: { ...READY, services: [{ hostname: 'a.example.com', port: 3001 }, { hostname: 'b.example.com', port: 3002 }] },
      })
      await expect(page.locator('.services .unrouted-count')).toHaveText('2 条未应用')
      await expect(svcRow(page, 'a.example.com').getByRole('button', { name: '应用全部', exact: true })).toBeVisible()
      await page.locator('.services .tn-head').getByRole('button', { name: '立即应用全部', exact: true }).click()
      await expectToast(page, '已就绪')
      await expect(page.locator('.services .link-wire.warn')).toHaveCount(0)
      await expect(page.locator('.services .tn-head').getByRole('button', { name: '重新同步配置' })).toBeVisible()
      const snap = await e2e.snapshot(page)
      expect(snap.tunnel.services.every((s: { routed: boolean }) => s.routed)).toBe(true)
    })

    test('换端口或换子域后回到未应用：旧记录不能替新指向作证', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { ...READY, services: [LIVE] } })
      await svcRow(page, 'files.example.com').getByRole('button', { name: '编辑 局域网传输' }).click()
      const dlg = page.locator('.tunnel-service-dialog')
      await dlg.locator('#tn-svc-port').fill('8500')
      await dlg.locator('.dialog-footer .btn-primary').click()
      await expect(svcRow(page, 'files.example.com')).toContainText('待应用')
      expect(await e2e.count(page, 'tunnel_update_service')).toBe(1)
      // 只改基础字段不该碰到公网策略：口令与只读位各是各的命令
      expect(await e2e.count(page, 'tunnel_set_service_policy')).toBe(0)
    })

    test('公网设置：口令没设过时只翻开关被拒，补上口令同窗生效', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { ...READY, services: [LIVE] } })
      // 新建即「无口令」：行上必须把这个缺口说出来
      await expect(svcRow(page, 'files.example.com')).toContainText('公网未设口令')

      const openDialog = async () => {
        await svcRow(page, 'files.example.com').getByRole('button', { name: '编辑 局域网传输' }).click()
      }
      const dlg = page.locator('.tunnel-service-dialog')
      await openDialog()
      await dlg.locator('.seg button', { hasText: '允许上传' }).click()
      await dlg.locator('.dialog-footer .btn-primary').click()
      await expectToast(page, '公网侧必须有口令')
      // 被拒后弹窗留人：口令就在下一格，填了就能同窗补上
      await expect(dlg).toBeVisible()
      await dlg.locator('#tn-svc-pw').fill('tr0ubador-9')
      await dlg.locator('.dialog-footer .btn-primary').click()
      await expectToast(page, '服务已保存')
      await expect(dlg).toHaveCount(0)
      let snap = await e2e.snapshot(page)
      expect(snap.tunnel.services[0].hasPassword).toBe(true)
      expect(snap.tunnel.services[0].readOnly).toBe(false)
      await expect(svcRow(page, 'files.example.com')).toContainText('公网可上传')

      // 只翻开关不填口令：开关落新值，口令保持原样
      await openDialog()
      await expect(dlg.locator('#tn-svc-pw')).toHaveValue('')
      await expect(dlg.locator('.seg button.on')).toHaveText('允许上传')
      await dlg.locator('.seg button', { hasText: '只读' }).click()
      await dlg.locator('.dialog-footer .btn-primary').click()
      snap = await e2e.snapshot(page)
      expect(snap.tunnel.services[0].readOnly).toBe(true)
      expect(snap.tunnel.services[0].hasPassword).toBe(true)
    })

    test('目标端口未监听：行上标事实，不假装通', async ({ page }) => {
      await gotoTunnel(page, {
        ...ROOT,
        tunnel: { ...READY, services: [{ ...LIVE, listening: false }] },
      })
      await expect(svcRow(page, 'files.example.com')).toContainText('端口未监听')
      await expect(page.locator('.tn-card.services .foot-row')).toContainText('1 个服务端口未监听，暂无法访问')
    })

    test('子域撞车：第二次登记被拒并说清撞在哪', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { ...READY, services: [LIVE] } })
      await addService(page, 'files.example.com', '9099')
      await expectToast(page, '已经挂在')
      const snap = await e2e.snapshot(page)
      expect(snap.tunnel.services).toHaveLength(1)
    })

    test('端口不合法时保存按不住，不让它走到远端', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: READY })
      await addServiceButton(page).click()
      const dlg = page.locator('.tunnel-service-dialog')
      await dlg.locator('#tn-svc-host').fill('a')
      const save = dlg.locator('.dialog-footer .btn-primary')
      await expect(save).toBeDisabled()
      await dlg.locator('#tn-svc-port').fill('99999')
      await expect(save).toBeDisabled()
      await dlg.locator('#tn-svc-port').fill('8421')
      await expect(save).toBeEnabled()
      expect(await e2e.count(page, 'tunnel_add_service')).toBe(0)
    })

    test('服务类型说明与端口获取入口准确', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: READY })
      await addServiceButton(page).click()
      const dlg = page.locator('.tunnel-service-dialog')
      await expect(dlg.locator('.service-note')).toHaveText('访问权限由原服务管理。')
      await expect(dlg.locator('.port-line .port-btn')).toBeHidden()
      await dlg.locator('.seg button', { hasText: '局域网传输' }).click()
      await expect(dlg.locator('.service-note')).toContainText('设置口令后才能应用到公网')
      await expect(dlg.locator('.port-line .port-btn')).toBeVisible()
      await dlg.locator('#tn-svc-pw').fill('tr0ubador-9')
      await dlg.locator('#tn-svc-host').fill('files')
      await dlg.locator('#tn-svc-port').fill('8421')
      await dlg.getByRole('button', { name: '保存', exact: true }).click()
      await expect(svcRow(page, 'files.example.com')).toContainText('口令保护 · 只读')
    })

    test('应用失败：透出程序原话，已成的那条保留', async ({ page }) => {
      await gotoTunnel(page, {
        ...ROOT,
        tunnel: { ...READY, services: [LIVE, { hostname: 'dbg.example.com', port: 9229 }], applyFail: 'zone not found' },
      })
      await page.locator('.tn-card.services').getByRole('button', { name: '立即应用', exact: true }).first().click()
      await expectToast(page, 'dbg.example.com 没能指到这条隧道')
      const snap = await e2e.snapshot(page)
      expect(snap.tunnel.services.find((s: { hostname: string }) => s.hostname === 'files.example.com').routed).toBe(true)
      expect(snap.tunnel.services.find((s: { hostname: string }) => s.hostname === 'dbg.example.com').routed).toBe(false)
    })

    test('删除说的是本机这一条，DNS 记录留在云上', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { ...READY, services: [LIVE] } })
      await svcRow(page, 'files.example.com').getByRole('button', { name: '删除 局域网传输' }).click()
      await expect(page.locator('.confirm-dialog .dialog-body')).toContainText('Cloudflare 的 DNS 记录会保留')
      await page.locator('.confirm-dialog .btn-danger').click()
      await expectToast(page, '已移除')
      await expect(page.locator('.tn-card.services .tunnel-flow')).toHaveCount(0)
    })

    test('行上没有起停开关：单条 hostname 拔不掉', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { ...READY, services: [LIVE] } })
      await expect(svcRow(page, 'files.example.com').locator('.switch, .toggle-btn, input[type=checkbox]')).toHaveCount(0)
    })

    test('复制的是 https 地址', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { ...READY, services: [LIVE] } })
      const node = svcRow(page, LIVE.hostname).locator('.public-node')
      const before = await node.boundingBox()
      await node.click()
      await expect(node.getByRole('status')).toHaveText('✓ 已复制')
      expect(await node.boundingBox()).toEqual(before)
      expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('https://files.example.com')
      await expect(node.getByRole('status')).toHaveCount(0)
      await expect(node.locator('.host-address')).toBeVisible()
    })
  })

  test.describe('接入准备', () => {
    const row = (page: Page, name: 'bin' | 'auth' | 'tunnel') =>
      page.locator(`.tn-card.setup .row-${name}`)

    test('首次接入：校验程序后直接发起浏览器授权，等用户确认才创建', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { installed: false, authorized: false } })
      await openConfiguration(page)
      await row(page, 'bin').getByRole('button', { name: '获取并授权' }).click()
      await expect(row(page, 'auth')).toContainText('等待浏览器')
      expect(await e2e.count(page, 'tunnel_fetch_binary')).toBe(1)
      expect(await e2e.count(page, 'tunnel_login_start')).toBe(1)
      expect(await e2e.count(page, 'tunnel_ensure_tunnel')).toBe(0)
    })

    test('未授权：新建隧道按不住，原因写在按钮上而不是丢一句失败', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { installed: true, authorized: false } })
      await openConfiguration(page)
      await expect(row(page, 'auth')).toContainText('通过浏览器授权')
      const create = row(page, 'tunnel').locator('.row-btn')
      await expect(create).toHaveCount(0)
      expect(await e2e.count(page, 'tunnel_ensure_tunnel')).toBe(0)
    })

    test('未授权：授权行没有撤销入口', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { installed: true, authorized: false } })
      await openConfiguration(page)
      await expect(row(page, 'auth').locator('.row-btn', { hasText: '撤销本机授权' })).toHaveCount(0)
      expect(await e2e.count(page, 'tunnel_authorized_domain')).toBe(0)
    })

    test('授权后自动展示主域名，新增服务只填前缀即可得到公网地址', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { installed: true, authorized: true, domain: 'demo.example.net' } })
      await openConfiguration(page)
      await expect(row(page, 'auth')).toContainText('demo.example.net')
      await expect(row(page, 'auth').locator('.mono')).toHaveText('demo.example.net')
      await page.keyboard.press('Escape')
      await addServiceButton(page).click()
      const dlg = page.locator('.tunnel-service-dialog')
      await expect(dlg.locator('label[for="tn-svc-host"]')).toContainText('对外子域名（主域名 demo.example.net）')
      await expect(dlg.locator('.domain-context')).toHaveCount(0)
      await dlg.locator('#tn-svc-host').fill('files')
      await dlg.locator('#tn-svc-port').fill('8421')
      await expect(dlg.locator('.host-preview .mono')).toHaveText('https://files.demo.example.net')
      await dlg.locator('.dialog-footer .btn-primary').click()
      await expectToast(page, '服务已保存')
      await expect(svcRow(page, 'files.demo.example.net')).toBeVisible()
      expect((await e2e.snapshot(page)).tunnel.services[0].hostname).toBe('files.demo.example.net')
      await page.locator('a.nav-item[href="/notes"]').click()
      await page.locator('a.nav-item[href="/tunnel"]').click()
      expect(await e2e.count(page, 'tunnel_authorized_domain')).toBe(1)
    })

    test('域名读取失败不撤回授权，提供重试并阻止生成不完整地址', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { installed: true, authorized: true, domainFail: '无法连接 Cloudflare' } })
      await openConfiguration(page)
      await expect(row(page, 'auth')).toContainText('本机已有授权凭据')
      await expect(page.locator('.tn-card.setup .tn-note.chip-warn .note-text')).toHaveText('无法读取主域名：无法连接 Cloudflare')
      await page.locator('.tn-card.setup .row-btn', { hasText: '重试读取主域名' }).click()
      await expect.poll(() => e2e.count(page, 'tunnel_authorized_domain')).toBe(2)
      await page.keyboard.press('Escape')
      await addServiceButton(page).click()
      const dlg = page.locator('.tunnel-service-dialog')
      await dlg.locator('#tn-svc-host').fill('files')
      await dlg.locator('#tn-svc-port').fill('8421')
      await expect(dlg.locator('.dialog-footer .btn-primary')).toBeDisabled()
      expect(await e2e.count(page, 'tunnel_add_service')).toBe(0)
    })

    test('已授权：撤销入口把状态回到未授权，但保留隧道记录', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { ...READY, services: [LIVE] } })
      await openConfiguration(page)
      const revoke = row(page, 'auth').getByRole('button', { name: '撤销本机授权' })
      await revoke.click()
      await expect(page.locator('.confirm-dialog .btn-secondary')).toBeFocused()
      await page.keyboard.press('Escape')
      await expect(configuration(page)).toBeVisible()
      await expect(revoke).toBeFocused()
      await revoke.click()
      await expect(page.locator('.confirm-dialog .dialog-body')).toContainText('彻底吊销授权需前往 Cloudflare 控制台')
      await page.locator('.confirm-dialog .btn-danger').click()
      await expectToast(page, '本机授权已撤销')
      await expect(row(page, 'auth')).toContainText('通过浏览器授权')
      const snap = await e2e.snapshot(page)
      expect(snap.tunnel.tunnelId).toBe('e2e-tunnel-0001')
    })

    test('授权进行中：给倒计时、给取消，不给第二个入口', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { installed: true, authorized: false } })
      await openConfiguration(page)
      await row(page, 'auth').locator('.row-btn').click()
      await expect(row(page, 'auth')).toContainText('等待浏览器里登录')
      await expect(row(page, 'auth')).toContainText('5:00')
      await expect(row(page, 'auth').locator('.row-btn')).toHaveText(['打开授权页', '取消'])
      expect(await e2e.count(page, 'tunnel_login_start')).toBe(1)

      await row(page, 'auth').locator('.row-btn', { hasText: '取消' }).click()
      await expect(row(page, 'auth')).toContainText('通过浏览器授权')
      expect(await e2e.count(page, 'tunnel_login_cancel')).toBe(1)
    })

    test('浏览器授权后刷新页面，主密码解锁后识别授权且其他页面仍可操作', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { installed: true, authorized: false } })
      await openConfiguration(page)
      await row(page, 'auth').locator('.row-btn').click()
      await expect(row(page, 'auth')).toContainText('等待浏览器里登录')
      // 模拟浏览器完成授权后，后端已有凭据；WebView 刷新不会重新发起登录。
      await page.addInitScript(() => {
        const config = (window as any).__E2E_CONFIG__
        config.tunnel.authorized = true
      })
      await page.reload()
      const auth = new AuthPage(page)
      await auth.expectUnlockPage()
      await auth.unlockInput.fill(E2E_PASSWORD)
      await auth.unlockInput.press('Enter')
      await auth.expectUnlocked()
      await openConfiguration(page)
      await expect(row(page, 'auth')).toContainText('本机已有授权凭据')
      await expect(row(page, 'auth')).toContainText('example.com')
      expect(await e2e.count(page, 'unlock')).toBe(1)
      expect(await e2e.count(page, 'tunnel_login_start')).toBe(0)
      await page.keyboard.press('Escape')
      await page.locator('a.nav-item[href="/notes"]').click()
      await expect(page).toHaveURL(/\/notes$/)
      await page.locator('a.nav-item[href="/tunnel"]').click()
      await openConfiguration(page)
      await expect(row(page, 'auth')).toContainText('本机已有授权凭据')
    })

    test('授权早退没落凭据：那句原因摊在行下，不是只把按钮退回「去授权」', async ({ page }) => {
      await gotoTunnel(page, {
        ...ROOT,
        tunnel: { installed: true, authorized: false, loginFail: '这个 zone 不在你的账号里' },
      })
      await openConfiguration(page)
      await row(page, 'auth').locator('.row-btn').click()
      await expect(page.locator('.tn-card.setup .tn-note.chip-warn')).toContainText('这个 zone 不在你的账号里')
      // 失败不吞掉重试的入口：按钮退回「去授权」，用户当场能再来一轮
      await expect(row(page, 'auth').locator('.row-btn', { hasText: '去授权' })).toHaveCount(1)
    })

    test('建好一条就不再给第二次入口', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { installed: true, authorized: true } })
      await openConfiguration(page)
      await row(page, 'tunnel').locator('.tn-input').fill('desko-a')
      await row(page, 'tunnel').locator('.row-btn').click()
      await expectToast(page, '隧道已就位')
      expect(await e2e.count(page, 'tunnel_ensure_tunnel')).toBe(1)
      await expect(page.locator('.tunnel-strip')).toContainText('desko-a')
      await expect(configuration(page)).toBeVisible()
      await expect(row(page, 'tunnel').locator('.tn-input')).toHaveCount(0)
      await expect(row(page, 'tunnel').locator('.row-btn')).toHaveCount(0)
    })

    test('三步齐了显示连接栏，接入配置可展开三步', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { ...READY, services: [LIVE] } })
      await expect(page.locator('.tn-card.setup .tn-head')).toHaveCount(0)
      await expect(page.locator('.tn-card.setup .tn-row')).toHaveCount(0)
      await expect(page.locator('.tunnel-strip')).toContainText('desko-a')
      await page.getByRole('button', { name: '接入配置', exact: true }).click()
      await expect(page.locator('.tn-card.setup .tn-row')).toHaveCount(3)
    })

    test('凭据缺失：说的是找回，不是重建', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { bound: true, installed: true, authorized: true, tunnelId: 'e2e-tunnel-0001', credsMissing: true } })
      await openConfiguration(page)
      await expect(row(page, 'tunnel')).toContainText('找回凭据')
      await row(page, 'tunnel').locator('.row-btn').click()
      await expectToast(page, '隧道已就位')
      const snap = await e2e.snapshot(page)
      expect(snap.tunnel.tunnelId).toBe('e2e-tunnel-0001')
      expect(snap.tunnel.creds).toBe(true)
    })

    test('同名隧道不属于本机：默认不认，接管才落到本机记录', async ({ page }) => {
      await gotoTunnel(page, { ...ROOT, tunnel: { installed: true, authorized: true, nameTaken: true } })
      await openConfiguration(page)
      await row(page, 'tunnel').locator('.row-btn').click()
      const warn = page.locator('.tn-card.setup .tn-note.chip-warn')
      await expect(warn).toContainText('本机没有它的记录')
      await warn.locator('.row-btn').click()
      const snap = await e2e.snapshot(page)
      expect(snap.tunnel.tunnelId).toBe('e2e-adopted-9f2c')
      expect(await e2e.count(page, 'tunnel_ensure_tunnel')).toBe(2)
    })

    test('劈流检查：本机在跑时把别处的处数单独报出来', async ({ page }) => {
      await gotoTunnel(page, {
        ...ROOT,
        tunnel: { ...READY, installed: true, registered: true, alive: true, services: [LIVE], external: 1 },
      })
      await openDetail(page)
      await page.getByRole('button', { name: '检查出口节点', exact: true }).click()
      const outletResult = page.locator('.diag-item', { hasText: '出口检查' }).locator('.diag-value')
      await expect(outletResult).toContainText('另有 1 处也在跑这条隧道')
      const uiFont = await page.locator('.modal-head h3').evaluate(el => getComputedStyle(el).fontFamily)
      await expect(outletResult).toHaveCSS('font-family', uiFont)
    })
  })
})

for (const theme of ['paper', 'ink']) for (const viewport of [
  { width: 1040, height: 670 }, { width: 800, height: 600 }, { width: 390, height: 844 },
]) {
  const { width, height } = viewport
  test(`穿透布局 ${theme} ${width}×${height}`, async ({ page }, testInfo) => {
    await page.setViewportSize(viewport)
    await page.emulateMedia({ reducedMotion: 'reduce' })
    const host = `${'long-domain-'.repeat(4)}preview.example.com`
    const config = {
      settings: { tunnel_enabled: 'true', theme },
      tunnel: { ...READY, alive: true, registered: true, services: [LIVE, { hostname: host, port: 3000, label: '本地开发', routed: false }] },
    }
    if (width <= 760) {
      const app = await webApp(page, config, '/tunnel')
      await app.login('.tunnel-page')
      await page.evaluate(async theme => {
        const { chooseTheme } = await import('/src/services/theme.ts' as string)
        await chooseTheme(theme)
      }, theme)
      await expect(page.getByRole('navigation', { name: '底部导航' })).toBeVisible()
    } else {
      await bootUnlocked(page, config, '/tunnel')
    }
    await expect(page.locator('html')).toHaveAttribute('data-base', theme === 'paper' ? 'light' : 'dark')
    const stage = page.locator('.stage-bar', { has: page.locator('.tunnel-toolbar') })
    await expect(stage.getByRole('heading', { name: '内网穿透' })).toBeVisible()
    await expect(stage.locator('.tunnel-status.ok')).toHaveText('运行中')
    await expect(stage.locator('.tunnel-pending.warn')).toHaveText('待应用')
    await expect(stage.locator('.toggle-btn')).toHaveText('停止隧道')
    await expect(page.locator('.strip-meta')).toContainText('PID 424242')
    const registered = svcRow(page, LIVE.hostname)
    const pending = svcRow(page, host)
    await expect(registered.locator('.node-pill').first()).toHaveText('127.0.0.1:8421')
    await expect(registered.locator('.link-wire:not(.warn)')).toHaveCount(1)
    expect(await registered.locator('.host-address').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
    const wire = pending.locator('.link-wire.warn')
    if (width <= 760) {
      await expect(wire).toBeHidden()
      await expect(pending).toHaveCSS('flex-direction', 'column')
    } else {
      await expect(wire).toBeVisible()
      await expect(wire).toHaveCSS('height', '2px')
    }
    await expect(pending.getByRole('button', { name: '立即应用' })).toBeInViewport()
    expect(await pending.locator('.local-node').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
    expect(await page.locator('.tunnel-page').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
    expect(await pending.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
    await page.mouse.move(0, 0)
    await page.screenshot({ path: testInfo.outputPath('tunnel.png'), animations: 'disabled' })

    await openDetail(page)
    const diagnostics = page.getByRole('dialog', { name: '隧道连接诊断' })
    await expect(diagnostics.locator('.diag-item')).toHaveCount(4)
    await expect(diagnostics).toHaveCSS('width', `${width <= 760 ? width : 440}px`)
    await expect(diagnostics.locator('.modal-head')).toHaveCSS('height', '48px')
    await expect(diagnostics.getByRole('button', { name: '完成' })).toHaveCSS('height', '30px')
    await expect(diagnostics.locator('.diag-item', { hasText: '运行进程' }).locator('.mono')).toHaveText('PID 424242')
    await diagnostics.screenshot({ path: testInfo.outputPath('tunnel-diagnostics.png'), animations: 'disabled' })
    await page.keyboard.press('Escape')
    await expect(stage.getByRole('button', { name: '连接诊断' })).toBeFocused()
    await openConfiguration(page)
    await expect(configuration(page).locator('.row-tunnel')).toBeVisible()
    await configuration(page).screenshot({ path: testInfo.outputPath('tunnel-configuration.png'), animations: 'disabled' })
    await configuration(page).getByRole('button', { name: '关闭', exact: true }).click()
    await expect(stage.getByRole('button', { name: '接入配置' })).toBeFocused()
    await stage.locator('.toggle-btn').click()
    await expect(stage.locator('.toggle-btn')).toHaveText('应用全部并启动')
    await expect(stage.locator('.tunnel-status.off')).toHaveText('未启动')
    await expect(stage.locator('.tunnel-pending.warn')).toHaveText('待应用')
  })
}

test('解锁时识别仍在运行的隧道，无需启动第二个进程', async ({ page }) => {
  await bootUnlocked(page, state(true, true, true, { ...READY, background: true, services: [LIVE] }))
  const nav = page.locator('a.nav-item[href="/tunnel"]')
  await expect(nav.locator('.nav-live')).toBeVisible()
  await nav.click()
  await page.getByRole('button', { name: '停止隧道', exact: true }).click()
  await expect(nav.locator('.nav-live')).toHaveCount(0)
  expect(await e2e.count(page, 'tunnel_stop')).toBe(1)
  expect(await e2e.count(page, 'tunnel_start')).toBe(0)
})

test('应用失败时不启动隧道', async ({ page }) => {
  await gotoTunnel(page, state(true, false, false, {
    ...READY, services: [{ hostname: 'docs.example.com', port: 3000 }], applyFail: 'zone not found',
  }))
  await page.getByRole('button', { name: '应用全部并启动' }).click()
  await expectToast(page, 'docs.example.com 没能指到这条隧道')
  const { tunnel } = await e2e.snapshot(page)
  expect(tunnel.alive).toBe(false)
  expect(tunnel.services[0].routed).toBe(false)
})

for (const web of [false, true]) {
  test(`${web ? 'Web 立即应用' : '桌面应用并启动'}拒绝另一端刚改过的映射，核对后可重试`, async ({ page }) => {
    const config = {
      ...ROOT,
      tunnel: { ...READY, services: [{ hostname: 'docs.example.com', port: 3000 }] },
    }
    if (web) {
      const app = await webApp(page, config, '/tunnel')
      await app.login('.tunnel-page')
    } else {
      await gotoTunnel(page, config)
    }
    const row = svcRow(page, 'docs.example.com')
    await expect(row).toContainText('127.0.0.1:3000')
    const apply = page.getByRole('button', { name: web ? '立即应用' : '应用全部并启动', exact: true })
    await expect(apply).toBeEnabled()
    // 在同一轮事件循环里模拟另一端改端口和当前用户点击，避免与三秒轮询竞争。
    await apply.evaluate(async button => {
      const { getBackend } = await import('/e2e/mocks/backend.ts' as string)
      await getBackend().invoke('tunnel_update_service', {
        id: 'e2e-svc-1', hostname: 'docs.example.com', port: 9000, label: 'docs.example.com',
      })
      ;(button as HTMLButtonElement).click()
    })
    await expectToast(page, '重新核对域名和端口')
    await expect(row).toContainText('127.0.0.1:9000')
    const { tunnel } = await e2e.snapshot(page)
    expect(tunnel.alive).toBe(false)
    expect(tunnel.services[0].routed).toBe(false)
    await apply.click()
    await expect(row).toContainText('已登记')
    expect((await e2e.snapshot(page)).tunnel.alive).toBe(!web)
  })
}

test('只有授权证书时，应用并启动和立即应用均保留待应用状态', async ({ page }) => {
  await gotoTunnel(page, state(true, false, false, {
    ...READY, credsMissing: true, services: [{ hostname: 'docs.example.com', port: 3000 }],
  }))
  await page.getByRole('button', { name: '应用全部并启动' }).click()
  await expectToast(page, '缺少隧道凭据')
  await page.getByRole('button', { name: '立即应用', exact: true }).click()
  await expect(page.locator('.service-error')).toContainText('缺少隧道凭据')
  const { tunnel } = await e2e.snapshot(page)
  expect(tunnel.alive).toBe(false)
  expect(tunnel.services[0].routed).toBe(false)
})

test('独立运行可以在运行中启停，停止隧道保持偏好', async ({ page }) => {
  await gotoTunnel(page, state(true, true, true, { ...READY, services: [LIVE] }))
  const mode = page.getByRole('switch', { name: '退出 Desko 后继续运行' })
  await expect(mode).not.toBeChecked()
  await mode.press('Space')
  await expect(mode).toBeChecked()
  await expect(page.locator('.background-hint')).toContainText('目标服务需保持运行')
  await page.getByRole('button', { name: '停止隧道', exact: true }).click()
  await expect(page.locator('.tunnel-status').first()).toHaveText('未启动')
  await expect(mode).toBeChecked()
  await page.locator('.background-mode').click()
  await expect(mode).not.toBeChecked()
  expect(await e2e.count(page, 'tunnel_start')).toBe(0)
})

test('本机端口候选填充映射，保留手动输入，确认后才应用并启动', async ({ page }, info) => {
  await gotoTunnel(page, state(true, false, false, READY))
  await addServiceButton(page).click()
  const dlg = page.locator('.tunnel-service-dialog')
  const selector = dlg.getByLabel('本机监听端口')
  await selector.selectOption('3000')
  await expect(dlg.locator('#tn-svc-port')).toHaveValue('3000')
  await expect(dlg.locator('#tn-svc-name')).toHaveValue('node · 3000')
  await expect(dlg.locator('.host-preview')).toContainText('https://web-3000.example.com')
  await dlg.locator('#tn-svc-name').fill('文档站')
  await dlg.locator('#tn-svc-host').fill('docs')
  await selector.selectOption('8080')
  await expect(dlg.locator('#tn-svc-port')).toHaveValue('8080')
  await expect(dlg.locator('#tn-svc-name')).toHaveValue('文档站')
  await expect(dlg.locator('#tn-svc-host')).toHaveValue('docs')
  await dlg.screenshot({ path: info.outputPath('discovery.png') })
  await dlg.getByRole('button', { name: '保存', exact: true }).click()
  const apply = page.getByRole('button', { name: '应用全部并启动' })
  await expect(apply).toBeEnabled()
  expect(await e2e.count(page, 'tunnel_apply')).toBe(0)
  expect(await e2e.count(page, 'tunnel_start')).toBe(0)
  await apply.click()
  await expect(page.locator('.tunnel-status').first()).toHaveText('运行中')
  expect((await e2e.snapshot(page)).tunnel.services[0].routed).toBe(true)
  expect(await e2e.count(page, 'tunnel_start')).toBe(1)
})
