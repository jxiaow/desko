import { test, expect } from '@playwright/test'
import { openNoteRead, tipButton } from '../helpers'
import { webApp, selectModule } from '../web-helpers'

for (const width of [360, 390, 768, 1040, 1440]) {
  test(`shared Web workspace remains usable at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 })
    const app = await webApp(page, { settings: { codex_enabled: 'true', fileshare_enabled: 'true', tunnel_enabled: 'true' } })
    await app.login()
    await expect(page.locator('html')).toHaveAttribute('data-layout', 'workspace')
    await expect(page.locator('#workspace-page-toolbar')).toBeVisible()
    const tags = page.getByRole('button', { name: /^标签筛选/ })
    await tags.click()
    await expect(page.locator('.tag-popover')).toBeInViewport()
    await page.keyboard.press('Escape')
    const note = page.locator('.memo').first()
    if (width <= 760) {
      await expect(page.locator('.sidebar')).toBeHidden()
      await note.click()
      const preview = page.getByRole('region', { name: '预览笔记' })
      await expect(preview.getByRole('button', { name: '编辑', exact: true })).toBeInViewport()
      await preview.getByRole('button', { name: '‹ 返回', exact: true }).click()
    } else {
      await openNoteRead(note)
      const reading = page.getByRole('dialog', { name: '全屏查看笔记' })
      await expect(reading.getByRole('button', { name: '复制正文', exact: true })).toBeInViewport()
      await expect(reading.getByRole('button', { name: '编辑', exact: true })).toBeInViewport()
      await reading.getByRole('button', { name: '退出全屏', exact: true }).click()
    }
    for (const name of ['网址收藏', '文件快捷', '验证码', 'Codex', '局域网传输', '内网穿透', '笔记']) {
      await selectModule(page, name)
      const titlebar = page.locator('.titlebar-outer')
      if (width <= 760) {
        await expect(titlebar).toBeHidden()
        const tabbar = page.getByRole('navigation', { name: '底部导航' })
        await expect(tabbar).toBeInViewport({ ratio: 1 })
        expect(await tabbar.boundingBox()).toMatchObject({ x: 0, y: 790, width, height: 54 })
      } else await expect(titlebar).toBeVisible()
      const overflow = await page.locator('.app-root').evaluate(el => el.scrollWidth > el.clientWidth + 1)
      expect(overflow, name).toBe(false)
    }
    if (width <= 760) {
      await page.getByRole('button', { name: '更多', exact: true }).click()
      await page.locator('.web-module-drawer').getByRole('button', { name: '设置', exact: true }).click()
    } else await tipButton(page, '设置').click()
    const settings = page.getByRole('dialog', { name: '浏览器设置' })
    await settings.getByRole('button', { name: '笔记', exact: true }).click()
    const cleanup = settings.getByRole('checkbox', { name: '粘贴时整理格式' })
    await expect(cleanup).toBeVisible()
    await cleanup.uncheck()
    await expect(cleanup).not.toBeChecked()
    expect(await page.evaluate(() => localStorage.getItem('desko.web.note_paste_cleanup'))).toBe('false')
    await settings.getByRole('button', { name: '外观', exact: true }).click()
    await expect(settings.getByRole('group', { name: '底色', exact: true }).getByRole('button')).toHaveCount(2)
    await settings.getByRole('button', { name: '曜石深色', exact: true }).click()
    await page.screenshot({ path: `.tmp/web-workspace/settings-${width}-ink.png`, animations: 'disabled' })
    await settings.getByRole('button', { name: '完成', exact: true }).click()
    await expect(settings).toBeHidden()
    await page.evaluate(() => document.fonts.ready)
    await page.screenshot({ path: `.tmp/web-workspace/notes-${width}-ink.png`, animations: 'disabled' })
    expect(app.errors).toEqual([])
  })
}

test('Web 编辑含图片笔记时保留图片并以相对路径保存', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  const filename = 'fixture #image.png'
  const app = await webApp(page, {
    notes: [{ title: '带图笔记', content_html: `<h1>带图笔记</h1><p>原正文</p><img src="attachments/${filename}" alt="附件图片">` }],
  })
  await app.login()
  await page.locator('.note-list-row').filter({ hasText: '带图笔记' }).click()
  await page.getByRole('button', { name: '编辑', exact: true }).click()
  const editor = page.locator('.tiptap.ProseMirror')
  const image = editor.getByRole('img', { name: '附件图片' })
  await expect(image).toHaveAttribute('src', '/api/attachments/fixture%20%23image.png')
  await expect.poll(() => image.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0)

  const saving = page.waitForRequest(request => request.url().endsWith('/api/invoke')
    && request.method() === 'POST' && request.postDataJSON()?.command === 'update_note')
  await editor.getByText('原正文', { exact: true }).click()
  await page.keyboard.press('End')
  await page.keyboard.insertText('已修改')
  await page.getByRole('button', { name: '完成', exact: true }).click()
  const payload = (await saving).postDataJSON().args.input.content_html
  expect(payload).toContain('原正文已修改')
  expect(payload).toContain('src="attachments/fixture #image.png"')
})

test('Web 移动端验证码表单占满视口并使用单列字段', async ({ page }) => {
  await page.setViewportSize({ width: 700, height: 844 })
  const app = await webApp(page, {}, '/mfa')
  await app.login('.mfa-module')

  const tab = page.getByRole('navigation', { name: '底部导航' }).getByRole('link', { name: '笔记', exact: true })
  await tab.focus()
  await page.keyboard.press('Tab')
  await page.keyboard.press('Shift+Tab')
  await expect(tab).toBeFocused()
  await expect(tab).toHaveCSS('outline-offset', '-2px')

  await page.getByRole('button', { name: '添加验证码', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '添加验证码', exact: true })
  await expect(dialog).toHaveCSS('width', '700px')
  await expect(dialog).toHaveCSS('height', '844px')
  await dialog.getByRole('tab', { name: '手动输入密钥', exact: true }).click()
  const [issuer, account] = await Promise.all([
    dialog.getByLabel('服务名称').boundingBox(),
    dialog.getByLabel('账号标签').boundingBox(),
  ])
  expect(account!.x).toBe(issuer!.x)
  expect(account!.y).toBeGreaterThan(issuer!.y)
})
