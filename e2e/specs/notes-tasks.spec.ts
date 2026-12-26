import { expect, test } from '@playwright/test'
import { bootUnlocked, e2e } from '../helpers'
import { webApp } from '../web-helpers'

const task = (text: string, checked = false) =>
  `<li data-type="taskItem" data-checked="${checked}"><label><input type="checkbox"${checked ? ' checked' : ''}></label><div><p>${text}</p></div></li>`
const note = (title: string, tasks: string) => ({ title, content_html: `<h1>${title}</h1><ul data-type="taskList">${tasks}</ul>` })
const notes = [
  { ...note('发布清单', task('已交付', true) + task('安装测试') + task('同步结果')), pinned: true },
  note('会议记录', task('同步结果')),
  { ...note('旧项目', task('归档事项')), archived: true },
  { ...note('私密记录', task('私密事项') + task('私人约定')), encrypted: true },
]

test('跨笔记查找待办，完成后写回原文，并从其他视图定位到原任务', async ({ page }, info) => {
  await page.setViewportSize({ width: 800, height: 600 })
  await page.addInitScript(() => localStorage.setItem('desko.notes.directEdit', 'true'))
  await bootUnlocked(page, { notes, notePassphrase: 'private-note' }, '/notes')
  await page.locator('.notes-segments').getByRole('button', { name: /^归档/ }).click()
  const trigger = page.getByRole('button', { name: '待办', exact: true })
  await trigger.click()
  const dialog = page.getByRole('dialog', { name: '未完成待办' })
  await expect(dialog.getByRole('status')).toHaveText('3 项 · 2 篇笔记')
  await expect(dialog).not.toContainText(/已交付|归档事项|私密记录|私密事项/)
  await page.screenshot({ path: info.outputPath('tasks.png') })
  const search = dialog.getByRole('searchbox')
  await search.fill('清单 同步')
  await expect(dialog.getByRole('checkbox')).toHaveCount(1)
  await search.fill('不存在')
  await dialog.getByRole('button', { name: '清空搜索' }).click()
  await dialog.getByRole('checkbox', { name: '完成待办：安装测试' }).click()
  await expect(dialog.getByRole('status')).toHaveText('2 项 · 2 篇笔记')
  await expect.poll(async () => (await e2e.snapshot(page)).notes.find((n: { title: string }) => n.title === '发布清单').content_html)
    .toContain('data-checked="true"><label><input type="checkbox" checked="checked"></label><div><p>安装测试')
  await dialog.locator('.task-group').filter({ hasText: '发布清单' }).getByRole('button', { name: '同步结果' }).click()
  await expect(dialog).toHaveCount(0)
  await expect(page.locator('.fs-view li').nth(2)).toBeFocused()
  await expect(page.locator('.fs-view li').nth(1).getByRole('checkbox')).toBeChecked()
  await expect(page.locator('.notes-segments button').first()).toHaveAttribute('aria-pressed', 'true')
  await trigger.click()
  await page.keyboard.press('Escape')
  await expect(trigger).toBeFocused()
})

test('保存失败可重试，写入时不会重复切换任务状态', async ({ page }) => {
  await bootUnlocked(page, { notes: [note('会议记录', task('跟进'))], notesUpdateFailCount: 1 }, '/notes')
  await page.getByRole('button', { name: '待办', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '未完成待办' })
  await dialog.getByRole('checkbox').click()
  await dialog.getByRole('button', { name: '重试保存' }).click()
  await expect(dialog.getByText('没有未完成的待办')).toBeVisible()
  await expect.poll(async () => (await e2e.snapshot(page)).notes[0].content_html).toContain('data-checked="true"')
})

test('手机端可定位长待办并从原文返回', async ({ page }, info) => {
  await page.setViewportSize({ width: 360, height: 740 })
  const app = await webApp(page, { notes: [note('产品验收', task('安装验收' + 'A'.repeat(100)))] })
  await app.login()
  const trigger = page.getByRole('button', { name: '待办', exact: true })
  await trigger.click()
  const dialog = page.getByRole('dialog', { name: '未完成待办' })
  await expect(dialog).toBeVisible()
  expect(await dialog.locator('.dialog-body').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  await page.screenshot({ path: info.outputPath('mobile.png') })
  await dialog.getByRole('button', { name: /^安装验收/ }).click()
  await expect(page.locator('.fs-view li')).toBeFocused()
  await page.locator('.note-surface-head').getByRole('button', { name: /返回/ }).click()
  await trigger.click()
  await dialog.getByRole('checkbox').click()
  await expect(dialog.getByText('没有未完成的待办')).toBeVisible()
  await expect.poll(() => app.invocations).toContain('update_note')
  expect(app.errors).toEqual([])
})

test('仅在解锁时展示私密待办，再锁定后隐藏', async ({ page }) => {
  await bootUnlocked(page, { notes, notePassphrase: 'private-note' }, '/notes')
  const trigger = page.getByRole('button', { name: '待办', exact: true })
  const panel = page.getByRole('dialog', { name: '未完成待办' })
  await page.getByRole('button', { name: /^已加密笔记/ }).click()
  await page.getByLabel('笔记口令', { exact: true }).fill('private-note')
  await page.getByRole('button', { name: '解锁', exact: true }).click()
  await expect(page.locator('.fs-view')).toContainText('私密事项')
  await trigger.click()
  await expect(panel).toContainText('私密事项')
  await panel.getByRole('checkbox', { name: '完成待办：私密事项' }).click()
  await expect(panel).not.toContainText('私密事项')
  await page.keyboard.press('Escape')
  await expect(page.locator('.fs-view').getByRole('checkbox').first()).toBeChecked()
  await page.getByRole('button', { name: '重新锁定笔记', exact: true }).click()
  await expect(page.getByRole('region', { name: '解锁笔记' })).toBeVisible()
  await trigger.click()
  await expect(panel).not.toContainText(/私人约定|私密事项|私密记录/)
})

test('模板直接保存后能从汇总勾选，并在原文取消完成', async ({ page }) => {
  await bootUnlocked(page, { notes: [] }, '/notes')
  const stage = page.locator('.notes-stage-tools')
  await stage.getByRole('button', { name: '模板' }).click()
  await page.getByRole('button', { name: /^每日计划/ }).click()
  await stage.getByRole('button', { name: '保存笔记' }).click()
  const boxes = page.locator('.fs-view').getByRole('checkbox')
  await expect(boxes).toHaveCount(2)
  await page.getByRole('button', { name: '待办', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '未完成待办' })
  await dialog.getByRole('checkbox').first().click()
  await expect(dialog.getByRole('checkbox')).toHaveCount(1)
  await page.keyboard.press('Escape')
  await expect(boxes.first()).toBeChecked()
  await boxes.first().uncheck()
  await page.getByRole('button', { name: '待办', exact: true }).click()
  await expect(dialog.getByRole('checkbox')).toHaveCount(2)
})

test('选择模板时保留尚未发布的草稿', async ({ page }) => {
  await bootUnlocked(page, { notes: [note('已有笔记', task('例会'))] }, '/notes')
  const stage = page.locator('.notes-stage-tools')
  await stage.getByRole('button', { name: '新建笔记' }).click()
  const title = page.getByRole('textbox', { name: '笔记标题' })
  await title.fill('保留这份草稿')
  await page.getByRole('button', { name: /^笔记：已有笔记/ }).click()
  await stage.getByRole('button', { name: '模板' }).click()
  await page.getByRole('button', { name: /^每日计划/ }).click()
  await expect(title).toHaveValue('保留这份草稿')
})

test('另一端先更新正文时只刷新原笔记，再次确认才按最新版本勾选', async ({ page }) => {
  const app = await webApp(page, { notes: [note('发布清单', task('检查日志'))] })
  await app.login()
  await page.getByRole('button', { name: '待办', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '未完成待办' })
  await expect(dialog.getByText('检查日志')).toBeVisible()
  const remote = await page.evaluate(async () => {
    const { getBackend } = await import('/e2e/mocks/backend.ts' as string)
    const backend = getBackend()
    const [before] = await backend.invoke('list_notes', {})
    const input = { title: before.title, content_html: before.content_html + '<p>桌面端补充的验收步骤</p>' }
    await backend.invoke('update_note', { id: before.id, input })
    const [after] = await backend.invoke('list_notes', {})
    return after
  })
  const query = page.waitForRequest(r => r.url().endsWith('/api/invoke') && r.postDataJSON().command === 'list_notes')
  await dialog.getByRole('checkbox').click()
  expect((await query).postDataJSON().args).toEqual({ id: remote.id })
  await expect(page.getByText('原笔记已变化，已刷新待办，请重新确认')).toBeVisible()
  expect(app.invocations).not.toContain('update_note')
  const write = page.waitForRequest(r => r.url().endsWith('/api/invoke') && r.postDataJSON().command === 'update_note')
  await dialog.getByRole('checkbox').click()
  const args = (await write).postDataJSON().args
  expect(args.expectedRevision).toBe(remote.updated_at)
  expect(args.input.content_html).toContain('桌面端补充的验收步骤')
  await expect(dialog.getByText('没有未完成的待办')).toBeVisible()
  expect(app.errors).toEqual([])
})

test('待办保存中保留弹窗，编辑从已勾选的正文开始', async ({ page }) => {
  const app = await webApp(page, { notes: [note('部署', task('检查日志'))] })
  await app.login()
  await page.locator('.memo').click()
  await page.getByRole('button', { name: '待办', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '未完成待办' })
  let release!: () => void
  const pending = new Promise<void>(resolve => { release = resolve })
  await page.route('**/api/invoke', async route => {
    if (route.request().postDataJSON().command === 'update_note') await pending
    await route.fallback()
  })
  try {
    await dialog.getByRole('checkbox').click()
    await expect(dialog.getByRole('status')).toHaveText('正在保存…')
    await expect(dialog.getByRole('button', { name: '关闭' })).toBeDisabled()
    await page.keyboard.press('Escape')
    await expect(dialog).toBeVisible()
  } finally {
    release()
  }
  await expect(dialog.getByText('没有未完成的待办')).toBeVisible()
  await page.keyboard.press('Escape')
  await page.getByRole('button', { name: '编辑', exact: true }).click()
  await expect(page.locator('.ProseMirror input[type="checkbox"]')).toBeChecked()
})
