import { test, expect } from '@playwright/test'
import { bootUnlocked } from '../helpers'

for (const width of [1280, 800]) {
  test(`小记页级工作栏 ${width}px：视图常驻且不产生横向溢出`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 })
    await bootUnlocked(page, {
      notes: [
        { title: '待办', content_html: '<p>待办 #工作</p>', pinned: true },
        { title: '归档项', content_html: '<p>旧内容</p>', archived: true },
      ],
    }, '/notes')
    const workbar = page.locator('.notes-segments')
    await expect(workbar).toBeVisible()
    await expect(page.locator('.workspace-directory')).toBeHidden()
    await expect(page.locator('#workspace-directory-toggle')).toHaveCount(0)
    for (const label of ['全部', '置顶', '收藏', '归档']) {
      await expect(workbar.getByRole('button', { name: new RegExp(`^${label}`) })).toBeVisible()
    }
    expect(await workbar.evaluate(el => el.scrollWidth > el.clientWidth)).toBe(false)
    await workbar.getByRole('button', { name: /^置顶/ }).click()
    await expect(page.locator('.memo')).toHaveCount(1)
    await workbar.getByRole('button', { name: /^归档/ }).click()
    await expect(page.locator('.memo')).toHaveCount(1)
    await expect(page.locator('.composer')).toHaveCount(0)
    await workbar.getByRole('button', { name: /^全部/ }).click()
    await expect(page.locator('.memo')).toHaveCount(1)
  })
}

test('标签筛选常驻一枚下拉入口，可搜索、继续添加与清除', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 })
  const many = Array.from({ length: 16 }, (_, i) => `标签${i}`)
  await bootUnlocked(page, {
    notes: [{
      title: '标签整理',
      content_html: `<p>${many.map((t) => '#' + t).join(' ')}</p>`,
    }],
  }, '/notes')
  const workbar = page.locator('.notes-segments')
  await expect(workbar).toBeVisible()
  const entry = page.locator('.note-list-filters').getByRole('button', { name: /标签筛选/ })
  await expect(entry).toBeVisible()
  await expect(entry).toHaveAccessibleName(/16 个标签/)
  // 标签不再以 chip 形式摊在视图页签后面，条上只有这一枚入口
  await expect(workbar.locator('.wb-tag')).toHaveCount(0)
  await expect(workbar.locator('button')).toHaveCount(4)
  await entry.click()
  const panel = page.locator('.tag-pop')
  const search = panel.getByRole('textbox', { name: '搜索标签' })
  await expect(search).toBeFocused()
  await expect(panel.getByRole('button')).toHaveCount(17)
  await search.fill('不存在标签')
  await expect(panel.locator('.tag-pop-empty')).toBeVisible()
  await search.fill('标签0')
  await panel.getByRole('button', { name: /^#标签0/ }).click()
  await expect(panel).toBeHidden()
  await expect(entry).toContainText('#标签0')
  await entry.click()
  await expect(panel.getByRole('button', { name: /^#标签0/ })).toHaveAttribute('aria-pressed', 'true')
  await panel.getByRole('button', { name: /^#标签1 / }).click()
  await expect(entry).toContainText('已选 2 个')
  await page.locator('.note-list-filters').getByRole('button', { name: '清除' }).click()
  await expect(entry).toContainText('标签：全部')
  await workbar.getByRole('button', { name: /^归档/ }).click()
  await expect(entry).toHaveAccessibleName(/0 个标签/)
  await workbar.getByRole('button', { name: /^全部/ }).click()
  await expect(entry).toHaveAccessibleName(/16 个标签/)

})

test('宽窗下标签也只用一枚下拉入口，页头不横向溢出', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 })
  await bootUnlocked(page, {
    notes: [{ title: '三枚标签', content_html: '<p>#工作 #家庭 #阅读</p>' }],
  }, '/notes')
  const workbar = page.locator('.notes-segments')
  const entry = page.locator('.note-list-filters').getByRole('button', { name: /标签筛选/ })
  await expect(entry).toBeVisible()
  await expect(entry).toHaveAccessibleName(/3 个标签/)
  await expect(workbar.locator('.wb-tag')).toHaveCount(0)
  await entry.click()
  await expect(page.locator('.tag-pop .pop-item')).toHaveCount(4)
  await page.keyboard.press('Escape')
  expect(await workbar.evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(false)
})

for (const theme of ['paper', 'ink']) {
  test(`${theme} 标签筛选的搜索框和列表均位于弹层内部`, async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 800, height: 670 })
    await bootUnlocked(page, {
      settings: { theme, background_atmosphere: 'true' },
      notes: [{ title: '标签布局', content_html: `<p>${Array.from({ length: 16 }, (_, i) => `#项目进度与工作安排${i}`).join(' ')}</p>` }],
    }, '/notes')
    await page.getByRole('button', { name: /标签筛选/ }).click()
    const panel = page.locator('.popover:has(.tag-pop)')
    await expect(panel).toBeVisible()
    await page.screenshot({ path: testInfo.outputPath('tag-filter.png') })
    const bounds = await panel.evaluate(el => {
      const outer = el.getBoundingClientRect()
      return {
        overflow: el.scrollWidth > el.clientWidth,
        children: [...el.querySelectorAll('.tag-pop-search, .tag-pop-list, .pop-item')].map(child => {
          const r = child.getBoundingClientRect()
          return { left: r.left - outer.left, right: outer.right - r.right }
        }),
      }
    })
    expect(bounds.overflow).toBe(false)
    for (const child of bounds.children) {
      expect(child.left).toBeGreaterThanOrEqual(5)
      expect(child.right).toBeGreaterThanOrEqual(5)
    }
  })
}
