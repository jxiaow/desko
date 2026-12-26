import { expect, test } from '@playwright/test'
import { bootUnlocked } from '../helpers'

test.beforeEach(async ({ page }) => {
  await bootUnlocked(page, { settings: { antigravity_enabled: 'true', antigravity_quota_settings: '{"interval":0}' } }, '/notes')
  await page.evaluate(async () => {
    const path = '/e2e/mocks/backend.ts'
    const backend = (await import(/* @vite-ignore */ path)).getBackend()
    const invoke = backend.invoke.bind(backend)
    const account = { id: 'work', email: 'work@example.com', deleted: false, quota: null }
    const tokens = { fresh: 100, cached: 120, output: 45, requests: 1 }
    const session = { id: 'session', source: 'Ubuntu', title: '项目构建检查', project: '/home/dev/project',
      tokens, updatedAt: 1766631600, hasTranscript: true }
    const switches: string[] = []
    const probes: string[] = []
    Object.assign(window, { agyCalls: { switches, probes } })
    backend.invoke = async (command: string, args: any) => {
      if (command !== 'antigravity_action') return invoke(command, args)
      const request = args.request
      const target = request.target?.kind === 'wsl' ? request.target.distro : 'windows'
      switch (request.action) {
        case 'list': return { accounts: [account], targets: { distros: ['Ubuntu', 'Debian'], runningDistros: ['Ubuntu'] } }
        case 'status':
          probes.push(target)
          return { version: '1.5.28', email: null, signedIn: false }
        case 'switch':
          switches.push(target)
          if (target === 'windows') await (window as any).windowsSwitch
          if (target === 'Debian' && switches.length === 2) throw new Error('暂时无法写入 Debian')
          return { email: account.email }
        case 'history': return { sessions: [session], usage: [], errors: [], matches: [] }
        case 'messages': return {
          next: null,
          messages: [
            { role: 'user', at: session.updatedAt, content: '<USER_REQUEST>如何检查本地构建？</USER_REQUEST>\n<ADDITIONAL_METADATA>工作区信息</ADDITIONAL_METADATA>' },
            { role: 'assistant', at: session.updatedAt, content: [
              '## 快速检查', '先运行 **构建** 命令，检查 `dist` 目录。', '',
              '```sh', 'npm run build # ' + 'X'.repeat(150), '```', '',
              '| 步骤 | 结果 |', '| --- | --- |', '| 编译 | 通过 |', '',
              '![远端图片](https://example.invalid/image.png)',
            ].join('\n') },
          ],
        }
        default: throw new Error('Unexpected request ' + request.action)
      }
    }
  })
  await page.getByRole('link', { name: 'Antigravity', exact: true }).click()
})

test('AGY 行尾切换可指定单个发行版，双端部分失败后只重试 WSL', async ({ page }) => {
  const switches = () => page.evaluate(() => (window as any).agyCalls.switches)
  await page.getByRole('button', { name: '切换账号', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '切换账号' })
  const windows = dialog.getByRole('checkbox', { name: 'Windows 原生' })
  await expect(windows).toBeChecked()
  await dialog.getByRole('checkbox', { name: '同时用于 WSL' }).check()
  await dialog.getByRole('button', { name: 'WSL 发行版' }).click()
  await page.getByRole('menuitemradio', { name: 'Debian' }).click()
  await expect(dialog).toContainText('可能启动此发行版')
  expect(await switches()).toEqual([])
  expect(await page.evaluate(() => (window as any).agyCalls.probes)).not.toContain('Debian')
  await dialog.getByRole('button', { name: '切换两处' }).click()
  await expect(dialog.getByRole('alert')).toContainText('暂时无法写入 Debian')
  await expect(dialog).toContainText('Windows 账号已切换')
  await dialog.getByRole('button', { name: '重试 WSL' }).click()
  await expect(dialog).toBeHidden()
  expect(await switches()).toEqual(['windows', 'Debian', 'Debian'])

  await page.getByRole('button', { name: '重新应用' }).click()
  await windows.uncheck()
  await expect(dialog.getByRole('button', { name: '切换', exact: true })).toBeDisabled()
  await dialog.getByRole('checkbox', { name: '用于 WSL' }).check()
  await dialog.getByRole('button', { name: 'WSL 发行版' }).click()
  await page.getByRole('menuitemradio', { name: 'Ubuntu' }).click()
  await dialog.getByRole('button', { name: '应用到 WSL' }).click()
  await expect(dialog).toBeHidden()
  expect(await switches()).toEqual(['windows', 'Debian', 'Debian', 'Ubuntu'])
})

test('切换两处时离开页面，返回后保留 Windows 成功状态和 WSL 重试目标', async ({ page }) => {
  await page.evaluate(() => {
    const state = window as any
    state.windowsSwitch = new Promise<void>(resolve => { state.finishWindowsSwitch = resolve })
  })
  const switches = () => page.evaluate(() => (window as any).agyCalls.switches)
  await page.getByRole('button', { name: '切换账号', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '切换账号' })
  await dialog.getByRole('checkbox', { name: '同时用于 WSL' }).check()
  await dialog.getByRole('button', { name: 'WSL 发行版' }).click()
  await page.getByRole('menuitemradio', { name: 'Debian' }).click()
  await dialog.getByRole('button', { name: '切换两处' }).click()
  await expect.poll(switches).toEqual(['windows'])

  await page.goBack()
  await expect(page).toHaveURL(/\/notes$/)
  await expect(dialog).toBeHidden()
  await page.evaluate(() => (window as any).finishWindowsSwitch())
  await expect.poll(switches).toEqual(['windows', 'Debian'])
  await expect(dialog).toBeHidden()

  await page.getByRole('link', { name: 'Antigravity', exact: true }).click()
  await expect(dialog).toContainText('Windows 账号已切换')
  await expect(dialog.getByRole('alert')).toContainText('暂时无法写入 Debian')
  await dialog.getByRole('button', { name: '重试 WSL' }).click()
  await expect(dialog).toBeHidden()
  expect(await switches()).toEqual(['windows', 'Debian', 'Debian'])
})

test('AGY 会话分开呈现问题、上下文、代码和表格，长行只在代码块内滚动', async ({ page }) => {
  await page.getByRole('button', { name: '会话', exact: true }).click()
  await page.getByRole('button', { name: /项目构建检查/ }).click()
  const detail = page.getByRole('region', { name: '会话详情' })
  await expect(detail.getByText('如何检查本地构建？')).toBeVisible()
  await expect(detail.getByText('工作区信息', { exact: false })).toBeHidden()
  await expect(detail.locator('strong')).toHaveText('构建')
  await expect(detail.getByRole('table')).toContainText('编译')
  await expect(detail.locator('img')).toHaveCount(0)
  for (const width of [1040, 800, 390]) {
    await page.setViewportSize({ width, height: 670 })
    const overflow = await detail.evaluate(element => {
      const rows = [element, ...element.querySelectorAll('.agy-message-list, .agy-message')]
      return rows.some(row => row.scrollWidth > row.clientWidth + 1)
    })
    expect(overflow).toBe(false)
    expect(await detail.locator('pre').evaluate(element => element.scrollWidth > element.clientWidth)).toBe(true)
    await page.screenshot({ path: test.info().outputPath('agy-messages-' + width + '.png') })
  }
  await detail.getByRole('button', { name: '复制代码' }).click()
  await expect(page.getByText('已复制代码', { exact: true })).toBeVisible()
  await detail.getByRole('button', { name: '查看原文' }).last().click()
  await expect(detail).toContainText('## 快速检查')
})
