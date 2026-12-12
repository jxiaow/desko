import { test, expect, type Page } from '@playwright/test'
import { bootUnlocked, e2e, openNoteRead, tipButton } from '../helpers'

async function openDraft(page: Page) {
  await page.locator('.notes-stage-tools').getByRole('button', { name: '新建笔记', exact: true }).filter({ visible: true }).click()
  return page.getByRole('region', { name: '新建笔记' })
}

const notes = Array.from({ length: 24 }, (_, i) => ({
  title: `滚动记录 ${i}`,
  pinned: i < 12,
  content_html: `<p>滚动记录 ${i}：用于检查一列到底的便签流与置顶小标。</p>`,
}))

async function expectFullscreen(page: Page) {
  const dialog = page.locator('.workspace-surface > .fs')
  await expect(dialog).toBeVisible()
  await expect(page.locator('#workspace-page-toolbar .search-box')).toBeHidden()
  await expect(page.locator('#workspace-directory-toggle')).toBeHidden()
  await expect(page.locator('.workspace-directory')).toBeHidden()
  const header = dialog.locator('.fs-head')
  await expect(page.locator('.titlebar-outer .fs-head')).toHaveCount(0)
  await expect(header).toBeVisible()
  const toolbar = (await header.boundingBox())!
  const stage = (await page.locator('.workspace-surface').boundingBox())!
  expect(toolbar.y).toBeGreaterThan(stage.y)
  expect(toolbar.x + toolbar.width).toBeLessThanOrEqual(stage.x + stage.width)
  expect(toolbar.height).toBeGreaterThanOrEqual(42)
  const button = (await header.locator('.note-make-full').boundingBox())!
  expect(button.y - toolbar.y).toBeGreaterThanOrEqual(0)
  const surface = (await page.locator('.workspace-surface').boundingBox())!
  const full = (await dialog.boundingBox())!
  const border = await page.locator('.workspace-surface').evaluate(el => {
    const style = getComputedStyle(el)
    return { left: parseFloat(style.borderLeftWidth), top: parseFloat(style.borderTopWidth) }
  })
  expect(full).toEqual({ x: surface.x + border.left, y: surface.y + border.top,
    width: surface.width - border.left, height: surface.height - border.top })
  // 原搜索框的位置也必须由全屏层接管，防止只藏控件、仍留一条空工具栏。
  expect(await dialog.evaluate((el, point) => el.contains(document.elementFromPoint(point.x, point.y)), {
    x: surface.x + 80, y: surface.y + 24,
  })).toBe(true)
  await page.keyboard.press('Control+f')
  await expect(page.locator('.quick-nav')).toHaveCount(0)
}

for (const width of [800, 1280]) {
  test(`${width}px 小记一列到底：置顶小标在最前、跟着滚动走，没有日期章节`, async ({ page }) => {
    await page.setViewportSize({ width, height: 720 })
    await bootUnlocked(page, { notes }, '/notes')
    await expect(page.locator('.memo')).toHaveCount(24)
    await expect(page.locator('.day-head')).toHaveCount(0)
    const label = page.locator('.note-row-pin').first()
    await expect(page.locator('.slip-label')).toHaveCount(0)
    await expect(page.locator('.memo').nth(0)).toHaveClass(/pinned/)
    await expect(page.locator('.memo').nth(12)).not.toHaveClass(/pinned/)
    const stream = page.locator('.stream')
    const filter = page.locator('.note-list-filters')
    const filterBox = (await filter.boundingBox())!
    const top0 = (await label.boundingBox())!.y
    await stream.evaluate(el => { el.scrollTo({ top: 160, behavior: 'instant' }) })
    await expect.poll(async () => (await label.boundingBox())!.y).toBe(top0 - 160)
    expect(await filter.boundingBox()).toEqual(filterBox)
    expect((await stream.boundingBox())!.y).toBe(filterBox.y + filterBox.height)
    expect(await page.evaluate(({ x, y, width, height }) => {
      const stack = document.elementsFromPoint(x + width - 20, y + height - 4)
      return stack[0]?.closest('.note-list-filters') !== null
        && stack.every(element => !element.closest('.note-list-row'))
    }, filterBox)).toBe(true)
  })

  test(`${width}px 新建全屏隐藏搜索和目录，退出恢复草稿与目录偏好`, async ({ page }) => {
    await page.setViewportSize({ width, height: 720 })
    await bootUnlocked(page, { notes }, '/notes')
    const draft = await openDraft(page)
    const editor = draft.locator('.ProseMirror')
    await editor.fill('全屏草稿')
    await page.locator('.notes-stage-tools').getByRole('button', { name: '全屏', exact: true }).click()
    await expectFullscreen(page)
    await page.locator('.workspace-surface > .fs .ProseMirror').fill('全屏草稿补充')
    await page.keyboard.press('Escape')
    await expect(page.locator('.workspace-surface > .fs')).toHaveCount(0)
    await expect(editor).toHaveText('全屏草稿补充')
    await expect(page.locator('#workspace-page-toolbar .search-box')).toHaveCount(0)
    await expect(page.locator('.notes-segments')).toBeVisible()
    await page.locator('.notes-stage-tools').getByRole('button', { name: '全屏', exact: true }).click()
    await expectFullscreen(page)
    await expect(page.locator('.notes-segments')).toBeHidden()
    await page.keyboard.press('Escape')
    await expect(page.locator('.notes-segments')).toBeVisible()
  })

  test(`${width}px 已有小记全屏阅读切换编辑覆盖整个内容面并保存`, async ({ page }, testInfo) => {
    await page.setViewportSize({ width, height: 720 })
    await bootUnlocked(page, { notes: [notes[0]] }, '/notes')
    await openNoteRead(page.locator('.memo'))
    await expectFullscreen(page)
    await page.locator('.fs-head').getByRole('button', { name: '编辑', exact: true }).click()
    await expectFullscreen(page)
    await page.screenshot({ path: testInfo.outputPath('note-editor.png') })
    await page.locator('.workspace-surface > .fs .ProseMirror').fill('全屏修改后保存')
    await page.keyboard.press('Escape')
    await expect(page.locator('.workspace-surface > .fs')).toHaveCount(0)
    await expect(page.locator('#workspace-page-toolbar .search-box')).toHaveCount(0)
    await expect.poll(async () => (await e2e.snapshot(page)).notes[0].content_html).toContain('全屏修改后保存')
  })
}

test('编辑器 Ctrl+B 只处理加粗，不展开目录', async ({ page }) => {
  await bootUnlocked(page, {}, '/notes')
  const editor = (await openDraft(page)).locator('.ProseMirror')
  await editor.fill('加粗文字')
  await page.getByRole('button', { name: '插入块', exact: true }).click()
  await expect(page.locator('.slash-menu')).toBeVisible()
  await editor.press('Escape')
  await expect(editor).toHaveText('加粗文字')
  await editor.press('Control+a')
  await editor.press('Control+b')
  await expect(editor.locator('strong')).toHaveText('加粗文字')
  await expect(page.locator('.workspace-directory')).toBeHidden()
})

test('全屏里 Escape 先关闭命令菜单，再退出全屏，保留草稿', async ({ page }) => {
  await bootUnlocked(page, {}, '/notes')
  const draft = await openDraft(page)
  await draft.locator('.ProseMirror').fill('写作草稿')
  await page.locator('.notes-stage-tools').getByRole('button', { name: '全屏', exact: true }).click()
  const editor = page.locator('.workspace-surface > .fs .ProseMirror')
  await editor.press('Control+End')
  await editor.press('Enter')
  await editor.press('/')
  await expect(page.locator('.slash-menu')).toBeVisible()
  await editor.press('Escape')
  await expect(page.locator('.slash-menu')).toBeHidden()
  await expect(page.locator('.workspace-surface > .fs')).toBeVisible()
  await editor.press('Escape')
  await expect(page.locator('.workspace-surface > .fs')).toHaveCount(0)
  await expect(draft.locator('.ProseMirror')).toContainText('写作草稿')
})

test('全屏正反向 Tab 保持在书写面内，退出后回到原来的卡片', async ({ page }) => {
  await bootUnlocked(page, { notes: [{ ...notes[0], content_html: `${notes[0].content_html}<p>#工作</p>` }] }, '/notes')
  const card = page.locator('.memo')
  await openNoteRead(card)
  const dialog = page.locator('.workspace-surface > .fs')
  const header = page.locator('.fs-head')
  const exit = header.getByRole('button', { name: /退出全屏/ })
  const tag = dialog.getByRole('button', { name: '按 #工作 筛选', exact: true })
  const inFullscreen = () => page.evaluate(() => ['.fs', '#note-fullscreen-toolbar'].some(selector => document.querySelector(selector)?.contains(document.activeElement)))
  await exit.focus()
  await page.keyboard.press('Tab')
  await expect(tag).toBeFocused()
  await page.keyboard.press('Shift+Tab')
  await expect(exit).toBeFocused()
  for (let i = 0; i < 12; i++) {
    await page.keyboard.press('Tab')
    expect(await inFullscreen()).toBe(true)
  }
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await expect(page.getByRole('region', { name: '预览笔记' }).getByRole('button', { name: '全屏', exact: true })).toBeFocused()
})

test('全屏中文组合输入的 Escape 不退出书写面', async ({ page }) => {
  await bootUnlocked(page, {}, '/notes')
  const draft = await openDraft(page)
  await page.locator('.notes-stage-tools').getByRole('button', { name: '全屏', exact: true }).click()
  const editor = page.locator('.workspace-surface > .fs .ProseMirror')
  await editor.click()
  const cdp = await page.context().newCDPSession(page)
  await cdp.send('Input.imeSetComposition', { text: '候选', selectionStart: 2, selectionEnd: 2 })
  await editor.press('Escape')
  await expect(page.locator('.workspace-surface > .fs')).toBeVisible()
  await cdp.send('Input.insertText', { text: '候选' })
  await page.keyboard.insertText('，续')
  await expect(editor).toHaveText('候选，续')
  await expect.poll(() => editor.evaluate(el => (el as HTMLElement & { editor: { view: { composing: boolean } } }).editor.view.composing)).toBe(false)
  await editor.press('Escape')
  await expect(page.locator('.workspace-surface > .fs')).toHaveCount(0)
  await expect(draft.locator('.ProseMirror')).toHaveText('候选，续')
  await cdp.detach()
})

test('从滚动列表全屏阅读、转编辑再退出，恢复原来的焦点和阅读位置', async ({ page }) => {
  await bootUnlocked(page, { notes }, '/notes')
  const card = page.locator('.memo').last()
  const stream = page.locator('.stream')
  // Enter 前 Playwright 会先把这条滚进视口，落点等滚动停稳后再取
  await openNoteRead(card)
  await page.waitForTimeout(400)
  const scroll = await stream.evaluate(el => el.scrollTop)
  expect(scroll).toBeGreaterThan(0)
  await page.locator('.fs-head').getByRole('button', { name: '编辑', exact: true }).click()
  await page.locator('.workspace-surface > .fs .ProseMirror').press('Escape')
  await expect(page.locator('.workspace-surface > .fs')).toHaveCount(0)
  await expect(page.getByRole('region', { name: '预览笔记' }).getByRole('button', { name: '全屏', exact: true })).toBeFocused()
  expect(await stream.evaluate(el => el.scrollTop)).toBe(scroll)
})

test('全屏叠加删除确认时 Escape 只取消删除，再次 Escape 才退出全屏', async ({ page }) => {
  await bootUnlocked(page, { notes: [notes[0]] }, '/notes')
  await openNoteRead(page.locator('.memo'))
  await page.locator('.fs-head').getByRole('button', { name: '编辑', exact: true }).click()
  await tipButton(page.locator('.fs-head'), '更多操作').click()
  await page.locator('.popover').getByRole('button', { name: '删除', exact: true }).click()
  await expect(page.locator('.confirm-dialog')).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(page.locator('.confirm-dialog')).toBeHidden()
  await expect(page.locator('.workspace-surface > .fs')).toBeVisible()
  expect((await e2e.snapshot(page)).notes).toHaveLength(1)
  await page.keyboard.press('Escape')
  await expect(page.locator('.workspace-surface > .fs')).toHaveCount(0)
})

for (const target of ['正文', '标题', '编辑']) {
  test(`鼠标点击小记${target}打开对应页面`, async ({ page }) => {
    const errors: string[] = []
    page.on('pageerror', error => errors.push(error.message))
    await bootUnlocked(page, { notes: [{ title: '点击检查', content_html: '<h2>点击检查</h2><p>点击正文进入阅读页面。</p>' }] }, '/notes')
    const card = page.locator('.memo')
    if (target === '编辑') {
      await card.click()
      await page.getByRole('region', { name: '预览笔记' }).getByRole('button', { name: '编辑', exact: true }).click()
      await expect(page.getByRole('region', { name: '编辑笔记' }).locator('.ProseMirror')).toBeVisible()
    } else {
      await card.locator(target === '正文' ? '.note-row-excerpt' : '.note-row-title').click()
      await expect(page.getByRole('region', { name: '预览笔记', exact: true })).toBeVisible()
    }
    expect(errors).toEqual([])
  })
}

test('从其他模块点击小记导航后可打开卡片和编辑器', async ({ page }) => {
  const errors: string[] = []
  page.on('pageerror', error => errors.push(error.message))
  await bootUnlocked(page, { notes: [{ title: '导航检查', content_html: '<h2>导航检查</h2><p>正文内容</p>' }] }, '/entries')
  await page.locator('a.nav-item[href="/notes"]').click()
  await expect(page.locator('.notes-stage-tools').getByRole('button', { name: '新建笔记', exact: true })).toBeVisible()
  await page.locator('.note-row-excerpt').click()
  const preview = page.getByRole('region', { name: '预览笔记' })
  await preview.getByRole('button', { name: '编辑', exact: true }).click()
  await expect(page.getByRole('region', { name: '编辑笔记' }).locator('.ProseMirror')).toBeVisible()
  expect(errors).toEqual([])
})

test('小记画布原地预览、编辑和解锁，工具条沉底', async ({ page }) => {
  await page.setViewportSize({ width: 1040, height: 670 })
  await bootUnlocked(page, {
    notes: [
      { title: '设计笔记', pinned: true, content_html: '<h2>设计笔记</h2><p>可以编辑的正文 #设计</p>' },
      { title: '加密草稿', content_html: '<p>解锁后可见的正文</p>', encrypted: true },
    ],
    notePassphrase: 'synthetic-note-password',
  }, '/notes')
  await expect(page.getByRole('heading', { name: '未选择笔记' })).toBeVisible()
  await page.getByRole('button', { name: /标签筛选/ }).click()
  await page.getByRole('textbox', { name: '搜索标签' }).fill('设计')
  await expect(page.locator('.tag-pop-list')).toContainText('#设计')
  await page.keyboard.press('Escape')
  await page.locator('.memo').filter({ hasText: '设计笔记' }).click()
  const preview = page.getByRole('region', { name: '预览笔记' })
  await expect(preview).toContainText('可以编辑的正文')
  await expect(page.locator('.notes-split .stream')).toBeVisible()
  expect((await preview.boundingBox())!.x).toBeGreaterThan((await page.locator('.notes-split .stream').boundingBox())!.x)
  await preview.getByRole('button', { name: '编辑', exact: true }).click()
  const edit = page.getByRole('region', { name: '编辑笔记' })
  await edit.locator('.ProseMirror').fill('从画布保存内容')
  await expect(edit.locator('.fs-foot')).toHaveCSS('height', '36px')
  await edit.getByRole('button', { name: '完成', exact: true }).click()
  await expect(preview).toContainText('从画布保存内容')
  await expect.poll(async () => (await e2e.snapshot(page)).notes.some(note => note.content_html.includes('从画布保存内容'))).toBe(true)
  await page.locator('.memo.locked').click()
  const unlock = page.locator('.notes-unlock-form')
  const passphrase = unlock.getByRole('textbox', { name: '小记口令' }).or(unlock.locator('input[type="password"]'))
  await passphrase.fill('wrong-password')
  await unlock.getByRole('button', { name: '解锁', exact: true }).click()
  await expect(unlock.getByRole('alert')).toBeVisible()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await passphrase.fill('synthetic-note-password')
  await unlock.getByRole('button', { name: '解锁', exact: true }).click()
  await expect(preview).toContainText('解锁后可见的正文')
})

test('小记从画布进入全屏及返回列表时保留草稿', async ({ page }) => {
  await page.setViewportSize({ width: 1040, height: 670 })
  await bootUnlocked(page, { notes: [notes[0]] }, '/notes')
  await page.locator('.notes-stage-tools').getByRole('button', { name: '新建笔记', exact: true }).click()
  const draft = page.getByRole('region', { name: '新建笔记' })
  await draft.locator('.ProseMirror').fill('画布草稿')
  await page.locator('.notes-stage-tools').getByRole('button', { name: '全屏', exact: true }).click()
  const full = page.getByRole('dialog', { name: '新建笔记' })
  await expect(full.locator('.ProseMirror')).toHaveText('画布草稿')
  await full.locator('.ProseMirror').fill('全屏继续写')
  await page.keyboard.press('Escape')
  await expect(full).toHaveCount(0)
  await expect(draft.locator('.ProseMirror')).toHaveText('全屏继续写')
})
