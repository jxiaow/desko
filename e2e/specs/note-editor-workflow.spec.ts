import { expect, test } from '@playwright/test'
import { bootUnlocked, e2e, openNoteEditor } from '../helpers'

const taskId = '16a292e7-cc82-45a4-960a-46713f44f95a'
const task = (text: string, id = '') =>
  `<li data-type="taskItem" data-checked="false"${id ? ` data-task-id="${id}"` : ''}><label><input type="checkbox"><span></span></label><div><p>${text}</p></div></li>`

test('convert paragraphs and move or duplicate tasks without moving reminder identity to a copy', async ({ page }) => {
  await bootUnlocked(page, { notes: [{
    title: '会议纪要',
    content_html: `<h1>会议纪要</h1><p>整理发布说明</p><h2>行动项</h2><ul data-type="taskList">${task('发测试包', taskId)}${task('安排回归')}</ul><h2>下周</h2><p>跟进反馈</p>`,
  }] }, '/notes')
  const surface = await openNoteEditor(page.locator('.memo'))
  const editor = surface.locator('.ProseMirror')
  const block = surface.getByRole('button', { name: '段落操作', exact: true })
  await editor.getByText('整理发布说明').click()
  const styles = surface.getByRole('button', { name: '段落样式' })
  await styles.press('ArrowDown')
  await expect(page.getByRole('menuitemradio', { name: '正文' })).toBeFocused()
  await page.getByRole('menuitemradio', { name: '任务列表' }).click()
  await expect(styles).toHaveText('任务列表')
  await expect(editor.locator('li').filter({ hasText: '整理发布说明' })).toHaveCount(1)

  const scheduled = editor.locator(`[data-task-id="${taskId}"]`)
  await scheduled.hover()
  await block.click()
  let actions = page.getByRole('dialog', { name: '段落操作' })
  await actions.getByRole('button', { name: '下移段落' }).click()
  await expect(editor.locator('li p')).toHaveText(['整理发布说明', '安排回归', '发测试包'])
  await scheduled.locator('p').click()
  await page.keyboard.press('Alt+Shift+ArrowUp')
  await expect(editor.locator('li p')).toHaveText(['整理发布说明', '发测试包', '安排回归'])
  await page.keyboard.press('Alt+Shift+ArrowDown')
  await expect(editor.locator('li p')).toHaveText(['整理发布说明', '安排回归', '发测试包'])

  await scheduled.hover()
  await block.click()
  actions = page.getByRole('dialog', { name: '段落操作' })
  await actions.getByRole('button', { name: '创建副本' }).click()
  await expect(editor.locator('li p')).toHaveText(['整理发布说明', '安排回归', '发测试包', '发测试包'])
  await expect(scheduled).toHaveCount(1)

  // Move the original out of its list and across the following section.
  await scheduled.hover()
  await block.dragTo(editor.getByText('跟进反馈'), { targetPosition: { x: 30, y: 16 } })
  const followingList = editor.locator(':scope > p:has-text("跟进反馈") + ul')
  await expect(followingList.locator('li p')).toHaveText(['发测试包'])
  await expect(followingList.locator('li')).toHaveAttribute('data-task-id', taskId)
  await page.getByRole('button', { name: '完成', exact: true }).click()
  const stored = (await e2e.snapshot(page)).notes[0].content_html as string
  expect(stored.match(new RegExp(taskId, 'g'))).toHaveLength(1)
  expect(stored.indexOf(taskId)).toBeGreaterThan(stored.indexOf('跟进反馈'))
})

test('literal paths leave the command menu closed and both fullscreen transitions preserve editing selection', async ({ page }) => {
  await bootUnlocked(page, { notes: [{
    title: '开发记录',
    content_html: '<h1>开发记录</h1><p>第一段</p><p>最后一段</p>',
  }] }, '/notes')
  const surface = await openNoteEditor(page.locator('.memo'))
  const editor = surface.locator('.ProseMirror')
  await editor.getByText('第一段').click()
  await page.keyboard.press('End')
  await page.keyboard.insertText(' src/components')
  await expect(page.locator('.slash-menu')).toHaveCount(0)
  await page.keyboard.press('Home')
  await page.keyboard.press('Shift+End')
  await expect.poll(() => page.evaluate(() => window.getSelection()?.toString())).toBe('第一段 src/components')

  await page.locator('.notes-stage-tools').getByRole('button', { name: '全屏', exact: true }).click()
  const full = page.getByRole('dialog', { name: '全屏编辑笔记' })
  await expect(full).toBeVisible()
  await expect.poll(() => page.evaluate(() => window.getSelection()?.toString())).toBe('第一段 src/components')
  await full.locator('.ProseMirror').getByText('最后一段').click()
  await page.keyboard.press('End')
  await page.keyboard.press('Shift+Home')
  await full.getByRole('button', { name: '退出全屏', exact: true }).click()
  await expect(surface).toBeVisible()
  await expect.poll(() => page.evaluate(() => window.getSelection()?.toString())).toBe('最后一段')

  await page.keyboard.press('End')
  await page.keyboard.press('Enter')
  await page.keyboard.insertText('/任务')
  await expect(page.locator('.slash-menu')).toContainText('任务列表')
  await page.keyboard.press('Enter')
  await page.keyboard.insertText('新的任务')
  await expect(editor.locator('li p').last()).toHaveText('新的任务')
})

test('the format bar can insert a link and fullscreen keeps the title selection', async ({ page }) => {
  await bootUnlocked(page, { notes: [{
    title: '开发记录',
    content_html: '<h1>开发记录</h1><p>维护说明</p>',
  }] }, '/notes')
  const surface = await openNoteEditor(page.locator('.memo'))
  const editor = surface.locator('.ProseMirror')
  await editor.getByText('维护说明', { exact: true }).click()
  await page.keyboard.press('End')
  await page.keyboard.press('Enter')
  await surface.getByRole('button', { name: '插入或编辑链接' }).click()
  await page.getByLabel('链接地址').fill('https://example.com/project')
  await page.getByRole('button', { name: '确定链接' }).click()
  await expect(editor.locator('a')).toHaveAttribute('href', 'https://example.com/project')

  const title = surface.getByLabel('笔记标题')
  await title.focus()
  await title.press('Home')
  await title.press('Shift+ArrowRight')
  await page.locator('.notes-stage-tools').getByRole('button', { name: '全屏', exact: true }).click()
  const fullTitle = page.getByRole('dialog', { name: '全屏编辑笔记' }).getByLabel('笔记标题')
  await expect(fullTitle).toBeFocused()
  expect(await fullTitle.evaluate((el: HTMLInputElement) => [el.selectionStart, el.selectionEnd])).toEqual([0, 1])
})

test('paragraph styles use the toolbar and Escape returns focus to the dropdown trigger', async ({ page }) => {
  await bootUnlocked(page, { notes: [{
    title: '会议纪要',
    content_html: '<h1>会议纪要</h1><p>整理发布说明</p>',
  }] }, '/notes')
  const surface = await openNoteEditor(page.locator('.memo'))
  const editor = surface.locator('.ProseMirror')
  await editor.getByText('整理发布说明', { exact: true }).hover()
  await surface.getByRole('button', { name: '段落操作', exact: true }).click()
  const actions = page.getByRole('dialog', { name: '段落操作' })
  await expect(actions.getByRole('button')).toHaveText(['上移段落', '下移段落', '创建副本'])
  await page.keyboard.press('Escape')
  await editor.getByText('整理发布说明', { exact: true }).click()
  const styles = surface.getByRole('button', { name: '段落样式' })
  await styles.press('ArrowDown')
  const paragraph = page.getByRole('menuitemradio', { name: '正文', exact: true })
  await expect(paragraph).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(paragraph).toHaveCount(0)
  await expect(styles).toBeFocused()
  await styles.press('ArrowDown')
  await page.keyboard.press('End')
  await expect(page.getByRole('menuitemradio', { name: '代码块' })).toBeFocused()
  await page.getByRole('menuitemradio', { name: '标题 2', exact: true }).click()
  const heading = editor.getByRole('heading', { name: '整理发布说明', level: 2 })
  await heading.click()
  await page.keyboard.press('Home')
  await page.keyboard.press('Shift+End')
  await surface.getByRole('button', { name: '插入块', exact: true }).click()
  await page.locator('.slash-menu').getByText('任务列表', { exact: true }).click()
  await expect(heading).toBeVisible()
  await expect(editor.locator('h2 + ul[data-type="taskList"]')).toBeVisible()
})
