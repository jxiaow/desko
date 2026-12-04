import { test, expect, Page } from '@playwright/test'
import { bootUnlocked, e2e, expectToast, waitForToastGone, tipButton } from '../helpers'
import { selectModule, webApp } from '../web-helpers'

const SEED = {
  fileShortcuts: [
    { name: '项目资料', path: 'C:/e2e/project', shortcut_type: 'folder' as const },
    { name: '月度报告', path: 'C:/e2e/report.pdf', shortcut_type: 'file' as const },
  ],
}

function shortcutRow(page: Page, name: string) {
  return page.locator('.shortcut-row').filter({ has: page.locator(`.row-name:text-is("${name}")`) })
}

async function gotoFiles(page: Page, theme?: string) {
  await bootUnlocked(page, { ...SEED, settings: theme ? { theme } : undefined })
  // Files 数据只在路由切换时拉取（App watch 非 immediate），必须走导航而非直接 goto
  await page.locator('a.nav-item[href="/files"]').click()
  await expect(page.locator('.shortcut-row')).toHaveCount(2)
}

test.describe('Files 文件快捷', () => {
  test('导航进入后渲染 seed 快捷方式', async ({ page }) => {
    await gotoFiles(page)
    const pdf = shortcutRow(page, '月度报告')
    // 路径列显示原始路径，空间不足时由 CSS 截断。
    await expect(shortcutRow(page, '项目资料').locator('.shortcut-path')).toHaveText(/e2e[\\/]project$/)
    await expect(pdf.locator('.shortcut-path')).toHaveText(/e2e[\\/]report\.pdf$/)
    await expect(pdf.locator('.avatar')).toHaveText('PDF')
    await expect(pdf.locator('.row-acts button')).toHaveText(['打开', '复制', '终端', '···'])
    expect(await e2e.count(page, 'list_file_shortcuts')).toBe(1)
  })

  test('点击整行和行内打开按钮均调用 open_file', async ({ page }) => {
    await gotoFiles(page)
    await shortcutRow(page, '月度报告').click()
    await expect
      .poll(() => e2e.count(page, 'open_file'))
      .toBe(1)
    await shortcutRow(page, '月度报告').getByRole('button', { name: '打开', exact: true }).click()
    await expect.poll(() => e2e.count(page, 'open_file')).toBe(2)
  })

  test('⋯ 菜单：在终端中打开', async ({ page }) => {
    await gotoFiles(page)
    const row = shortcutRow(page, '项目资料')
    await row.hover()
    await tipButton(row, '更多操作').click()
    await page.getByRole('menuitem', { name: '在终端中打开' }).click()
    const calls = await page.evaluate(() =>
      (window as any).__E2E__.invocations
        .filter((i: any) => i.cmd === 'open_terminal')
        .map((i: any) => i.args),
    )
    expect(calls).toEqual([{ path: 'C:/e2e/project' }])
  })

  test('最小窗口下动作列仍可点击，长名称省略', async ({ page }) => {
    // 正式桌面的最小窗口尺寸，检查长文本不会把动作列顶出内容面。
    await gotoFiles(page)
    await page.setViewportSize({ width: 800, height: 600 })
    await expect(page.locator('.sidebar')).toBeVisible()
    await expect(page.locator('#workspace-directory-toggle')).toHaveCount(0)

    const row = shortcutRow(page, '项目资料')
    await row.hover()
    const box = await row.locator('.row-acts').boundingBox()
    expect(box).not.toBeNull()
    expect(box!.x + box!.width).toBeLessThanOrEqual(800)
    await tipButton(row, '复制地址 (C)').click()
    await expectToast(page, '地址已复制')
    // 名字列只是省略，不换行也不撑高
    await expect(row.locator('.row-name')).toHaveCSS('text-overflow', 'ellipsis')
  })

  test('搜索过滤', async ({ page }) => {
    await gotoFiles(page)
    await expect(page.locator('.shortcut-row')).toHaveCount(2)
    await page.locator('.search-wrap input').fill('报告')
    await expect(page.locator('.shortcut-row')).toHaveCount(1)
    await page.getByRole('group', { name: '快捷方式类型' }).getByRole('button', { name: '目录' }).click()
    await expect(page.locator('.shortcut-row')).toHaveCount(0)
    await expect(page.locator('.empty-title')).toHaveText('未找到匹配结果')
    await page.getByRole('button', { name: '清除筛选' }).click()
    await expect(page.locator('.shortcut-row')).toHaveCount(2)
    await page.locator('.search-wrap input').fill('e2e/report.pdf')
    await expect(page.locator('.shortcut-row')).toHaveCount(1)
  })

  test('行内动作：复制地址', async ({ page }) => {
    await gotoFiles(page)
    const row = shortcutRow(page, '项目资料')
    await row.hover()
    // 钮面 title 带着键盘提示（C = 复制当前卡路径）
    await tipButton(row, '复制地址 (C)').click()
    await expectToast(page, '地址已复制')
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('C:/e2e/project')
  })

  test('浏览按钮回填路径（mock dialog）', async ({ page }) => {
    await gotoFiles(page)
    await page.locator('.files-stage-bar button.btn-primary').click()
    const dialog = page.locator('.shortcut-dialog')
    await expect(dialog.locator('h3')).toHaveText('添加快捷方式')

    await e2e.queueDialog(page, 'C:/e2e/queued-folder')
    await dialog.getByRole('button', { name: '选择文件夹' }).click()
    await expect(dialog.locator('input[placeholder="文件或文件夹路径"]')).toHaveValue('C:/e2e/queued-folder')
    // 选中文件夹后类型自动切到文件夹
    await expect(dialog.locator('button.active')).toHaveText('文件夹')
  })

  test('从剪贴板粘贴路径并自动判型', async ({ page }) => {
    await gotoFiles(page)
    await page.locator('.files-stage-bar button.btn-primary').click()
    const dialog = page.locator('.shortcut-dialog')

    await page.evaluate(() => navigator.clipboard.writeText('C:/e2e/pasted/archive'))
    await dialog.getByRole('button', { name: '从剪贴板粘贴' }).click()
    await expect(dialog.locator('input[placeholder="文件或文件夹路径"]')).toHaveValue('C:/e2e/pasted/archive')
    // 无扩展名 → 自动判为文件夹；段控件的选中块落在「文件夹」
    await expect(dialog.locator('button.active')).toHaveText('文件夹')
  })

  test('新增快捷方式', async ({ page }) => {
    await gotoFiles(page)
    await page.locator('.files-stage-bar button.btn-primary').click()
    const dialog = page.locator('.shortcut-dialog')

    // 名称为空 -> toast 校验
    await dialog.locator('button.btn-primary:text-is("保存")').click()
    await expectToast(page, '请填写名称和路径')
    await waitForToastGone(page)

    // 手动填写的名称优先于路径派生名称。
    await dialog.locator('input[placeholder="快捷方式名称"]').fill('E2E 笔记')
    await dialog.locator('input[placeholder="文件或文件夹路径"]').fill('C:/e2e/notes.txt')
    await dialog.getByLabel('备注').fill('新增时填写的备注')
    await dialog.locator('button:text-is("文件")').click()
    await dialog.locator('button.btn-primary:text-is("保存")').click()

    await expect(page.locator('.shortcut-row')).toHaveCount(3)
    await expect(shortcutRow(page, 'E2E 笔记')).toBeVisible()
    const snap = await e2e.snapshot(page)
    const created = snap.fileShortcuts.find((f: any) => f.name === 'E2E 笔记')
    expect(created.path).toBe('C:/e2e/notes.txt')
    expect(created.shortcut_type).toBe('file')
    expect(created.notes).toBe('新增时填写的备注')
  })

  test('从行内菜单编辑名称和备注', async ({ page }) => {
    await gotoFiles(page)
    const row = shortcutRow(page, '月度报告')
    await row.hover()
    await tipButton(row, '更多操作').click()
    await page.getByRole('menuitem', { name: '编辑' }).click()
    const dialog = page.locator('.shortcut-dialog')
    await expect(dialog.locator('h3')).toHaveText('编辑快捷方式')
    await expect(dialog.getByPlaceholder('文件或文件夹路径')).toBeFocused()
    await dialog.getByLabel('备注').fill('编辑后的备注')
    await dialog.locator('input[placeholder="快捷方式名称"]').fill('月度报告 v2')
    await dialog.locator('button.btn-primary:text-is("保存")').click()
    await expect(shortcutRow(page, '月度报告 v2')).toBeVisible()
    const snap = await e2e.snapshot(page)
    expect(snap.fileShortcuts.find((f: any) => f.name === '月度报告 v2')?.notes).toBe('编辑后的备注')
    await expect(tipButton(shortcutRow(page, '月度报告 v2'), '更多操作')).toBeFocused()
    await tipButton(shortcutRow(page, '月度报告 v2'), '更多操作').click()
    await page.getByRole('menuitem', { name: '编辑' }).click()
    await expect(dialog.getByLabel('备注')).toHaveValue('编辑后的备注')
    await page.keyboard.press('Escape')
    await expect(dialog).toBeHidden()
    await expect(tipButton(shortcutRow(page, '月度报告 v2'), '更多操作')).toBeFocused()
  })

  test('右键菜单复制原地反馈，并定位原始文件', async ({ page }) => {
    await gotoFiles(page)
    await shortcutRow(page, '月度报告').click({ button: 'right' })
    const menu = page.getByRole('menu', { name: '快捷方式操作' })
    await menu.getByRole('menuitem', { name: '复制路径' }).click()
    await expect(menu.getByRole('menuitem', { name: '✓ 已复制' })).toBeVisible()
    await menu.getByRole('menuitem', { name: '在资源管理器定位' }).click()
    expect(await e2e.count(page, 'reveal_file_shortcut')).toBe(1)
    await expect(menu).toBeHidden()
  })

  test('右键菜单删除', async ({ page }) => {
    await gotoFiles(page)
    await shortcutRow(page, '项目资料').click({ button: 'right' })
    const menu = page.getByRole('menu', { name: '快捷方式操作' })
    await expect(menu).toBeVisible()
    await menu.getByRole('menuitem', { name: '删除快捷方式' }).click()

    const confirm = page.locator('.confirm-dialog')
    await expect(confirm.locator('.dialog-body p')).toHaveText('「项目资料」将被移除，本机文件不受影响。')
    await confirm.locator('button.btn-danger').click()
    await expectToast(page, '已删除')
    await expect(page.locator('.shortcut-row')).toHaveCount(1)
    expect((await e2e.snapshot(page)).fileShortcuts).toHaveLength(1)
  })

  test('底部行右键：菜单不越出视口，删除项可见', async ({ page }, testInfo) => {
    await bootUnlocked(page, {
      fileShortcuts: [
        { name: '项目资料', path: 'C:/e2e/project', shortcut_type: 'folder' as const },
        { name: '月度报告', path: 'C:/e2e/report.pdf', shortcut_type: 'file' as const },
        ...Array.from({ length: 12 }, (_, i) => ({
          name: `S${i}`, path: `C:/e2e/f${i}.txt`, shortcut_type: 'file' as const,
        })),
      ],
    })
    await page.locator('a.nav-item[href="/files"]').click()
    await expect(page.locator('.shortcut-row')).toHaveCount(14)
    const last = page.locator('.shortcut-row').last()
    await last.scrollIntoViewIfNeeded()
    await last.click({ button: 'right', position: { x: 150, y: 40 } })
    const menu = page.getByRole('menu', { name: '快捷方式操作' })
    await expect(menu).toBeVisible()
    const bounds = (await menu.boundingBox())!
    const viewport = page.viewportSize()!
    expect(bounds.x).toBeGreaterThanOrEqual(8)
    expect(bounds.y).toBeGreaterThanOrEqual(8)
    expect(bounds.x + bounds.width).toBeLessThanOrEqual(viewport.width - 8)
    expect(bounds.y + bounds.height).toBeLessThanOrEqual(viewport.height - 8)
    const del = menu.getByRole('menuitem', { name: '删除快捷方式' })
    await expect(del).toBeInViewport()
    await page.screenshot({ path: testInfo.outputPath('menu.png') })
  })

  test('⋯ 更多菜单删除', async ({ page }) => {
    await gotoFiles(page)
    const row = shortcutRow(page, '项目资料')
    await row.hover()
    await tipButton(row, '更多操作').click()
    const menu = page.getByRole('menu', { name: '快捷方式操作' })
    await expect(menu).toBeVisible()
    await expect(menu.getByRole('menuitem')).toHaveCount(6)
    await menu.getByRole('menuitem', { name: '删除快捷方式' }).click()

    const confirm = page.locator('.confirm-dialog')
    await expect(confirm.locator('.dialog-body p')).toHaveText('「项目资料」将被移除，本机文件不受影响。')
    await confirm.locator('button.btn-danger').click()
    await expectToast(page, '已删除')
    await expect(page.locator('.shortcut-row')).toHaveCount(1)
  })
})


for (const theme of ['paper', 'ink']) {
  test(`Files ${theme} 默认窗、最小窗、移动端布局`, async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 1040, height: 670 })
    await gotoFiles(page, theme)

    for (const [width, height] of [[1040, 670], [800, 600], [390, 844]]) {
      await page.setViewportSize({ width, height })
      const mobile = width <= 760
      const header = page.locator('.shortcut-list .t-head')
      const row = shortcutRow(page, '项目资料')
      if (mobile) {
        await expect(header).toBeHidden()
        await expect(row).toHaveCSS('flex-direction', 'column')
      } else {
        await expect(header).toHaveCSS('height', '32px')
        await expect(row).toHaveCSS('min-height', '46px')
      }
      await expect(row.locator('.avatar')).toHaveCSS('width', '30px')
      await expect(row.locator('.shortcut-path')).toHaveCSS('white-space', 'nowrap')
      const toolbar = page.locator('.files-stage-bar')
      for (const locator of [toolbar, row, row.locator('.row-acts')]) {
        expect(await locator.evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1)
        await expect(locator).toBeInViewport()
      }
      await page.screenshot({ path: testInfo.outputPath(`list-${width}.png`), animations: 'disabled' })

      const add = toolbar.getByRole('button', { name: '添加快捷方式' })
      await add.click()
      const dialog = page.getByRole('dialog', { name: '添加快捷方式' })
      await expect(dialog).toHaveCSS('width', mobile ? '390px' : '440px')
      await expect(dialog.locator('.modal-head')).toHaveCSS('height', '48px')
      await expect(dialog.getByRole('button', { name: '保存' })).toHaveCSS('height', '30px')
      await expect(dialog.getByLabel('本地路径 *', { exact: true })).toBeFocused()
      await expect(page.locator('.files-overlay')).toHaveCSS('opacity', '1')
      await page.screenshot({ path: testInfo.outputPath(`dialog-${width}.png`), animations: 'disabled' })
      await page.keyboard.press('Escape')
      await expect(dialog).toBeHidden()
      await expect(add).toBeFocused()
    }
  })
}

test('Files Web 移动端的加载骨架、错误重试与目录浏览', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  const app = await webApp(page)
  let finishRequest!: () => void
  const loading = new Promise<void>(resolve => { finishRequest = resolve })
  let requests = 0
  await page.route('**/api/invoke', async route => {
    if (route.request().postDataJSON().command !== 'list_file_shortcuts' || ++requests > 1) return route.fallback()
    await loading
    await route.fulfill({ status: 500, json: { error: '本地服务暂不可用' } })
  })
  await app.login()
  await selectModule(page, '文件快捷')
  await expect(page.locator('.skeleton-panel')).toBeVisible()
  finishRequest()
  await expect(page.getByRole('alert')).toContainText('本地服务暂不可用')
  await page.getByRole('button', { name: '重试' }).click()
  await expect(page.locator('.shortcut-row')).toHaveCount(2)
  await expect(page.locator('.shortcut-path')).toHaveCount(0)
  await expect(page.getByRole('button', { name: '添加快捷方式' })).toHaveCount(0)
  await page.getByRole('button', { name: '浏览 Web 目录' }).click()
  await expect(page.getByRole('dialog', { name: '浏览文件：Web 目录' })).toBeVisible()
})
