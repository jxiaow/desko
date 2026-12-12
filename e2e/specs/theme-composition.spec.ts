import { test, expect, type Locator, type Page } from '@playwright/test'
import { bootUnlocked } from '../helpers'
import { contrast, lab } from '../../scripts/lib/theme-tokens.mjs'

const THEMES = ['paper', 'ink'] as const
const ACCENTS = ['ink', 'indigo', 'plum', 'rose', 'brick', 'clay', 'amber', 'olive', 'celadon', 'teal', 'graphite', 'sand'] as const
type RGB = [number, number, number]

async function renderedSurfaces(page: Page) {
  const png = await page.screenshot({ animations: 'disabled' })
  return page.evaluate(async base64 => {
    const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,' + base64)).blob())
    const canvas = document.createElement('canvas')
    canvas.width = bitmap.width
    canvas.height = bitmap.height
    const ctx = canvas.getContext('2d')!
    ctx.drawImage(bitmap, 0, 0)
    bitmap.close()
    function mean(x: number, y: number): RGB {
      const pixels = ctx.getImageData(Math.round(x) - 2, Math.round(y) - 2, 5, 5).data
      const average: RGB = [0, 0, 0]
      for (let i = 0; i < pixels.length; i += 4) {
        for (let channel = 0; channel < 3; channel++) average[channel] += pixels[i + channel] / 25
      }
      return average
    }
    const rail = document.querySelector('.sidebar')!.getBoundingClientRect()
    const surface = document.querySelector('.workspace-surface')!.getBoundingClientRect()
    return {
      titlebar: mean(surface.x + surface.width / 3, 12),
      sidebar: mean(rail.x + 6, rail.y + rail.height * .85),
      stage: mean(surface.right - 30, surface.bottom - 30),
    }
  }, png.toString('base64'))
}

async function textContrast(locator: Locator, pseudo?: string) {
  const [foreground, background] = await locator.evaluate((element, pseudo) => {
    const canvas = document.createElement('canvas')
    canvas.width = canvas.height = 1
    const ctx = canvas.getContext('2d')!
    const layers = []
    for (let node: Element | null = element; node; node = node.parentElement) {
      layers.unshift(getComputedStyle(node).backgroundColor)
    }
    // 将半透明底色按绘制顺序叠加，再计算实际可见的文字颜色。
    const sample = (): RGB => [...ctx.getImageData(0, 0, 1, 1).data].slice(0, 3) as RGB
    const paint = (color: string) => {
      ctx.fillStyle = color
      ctx.fillRect(0, 0, 1, 1)
    }
    paint('#fff')
    for (const color of layers) paint(color)
    const background = sample()
    paint(getComputedStyle(element, pseudo).color)
    return [sample(), background]
  }, pseudo)
  return contrast(foreground, background)
}

for (const theme of THEMES) {
  test(`${theme}：强调色按钮、链接和辅助文字达到 4.5:1`, async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 1280, height: 800 })
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await bootUnlocked(page, {
      settings: { theme, background_atmosphere: 'true' },
      entries: [{ name: '维基', url: 'https://example.org/help', category: '参考' }],
      notes: [{ title: '示例', content_html: '<p>内容</p>' }],
    }, '/notes')
    await page.addStyleTag({ content: '* { transition: none !important; animation: none !important; }' })
    const noteTime = await textContrast(page.locator('.note-row-title time').first())
    await page.keyboard.press('Control+k')
    const placeholder = await textContrast(page.locator('.quick-nav input'), '::placeholder')
    await page.keyboard.press('Escape')
    expect(noteTime, '小记时间').toBeGreaterThanOrEqual(4.5)
    expect(placeholder, '搜索占位文字').toBeGreaterThanOrEqual(4.5)

    await page.locator('a.nav-item[href="/entries"]').click()
    const html = page.locator('html')
    const link = page.locator('.ec-domain').first()
    const toolbar = page.getByRole('button', { name: '新增条目', exact: true })
    const measurements = []
    const setAccent = (accent: (typeof ACCENTS)[number]) =>
      html.evaluate((element, accent) => { element.dataset.accent = accent }, accent)
    for (const accent of ACCENTS) {
      await setAccent(accent)
      await page.mouse.move(0, 0)
      const linkRest = await textContrast(link)
      await link.hover()
      const linkHover = await textContrast(link)
      const toolbarRest = await textContrast(toolbar)
      await toolbar.hover()
      const toolbarHover = await textContrast(toolbar)
      await page.mouse.down()
      const toolbarActive = await textContrast(toolbar)
      await page.mouse.move(0, 0)
      await page.mouse.up()
      measurements.push({ accent, linkRest, linkHover, toolbarRest, toolbarHover, toolbarActive })
    }

    await toolbar.click()
    const dialog = page.getByRole('region', { name: '新增网址收藏' })
    const dialogButton = dialog.getByRole('button', { name: '保存条目', exact: true })
    const cancelButton = dialog.getByRole('button', { name: '取消', exact: true })
    await expect(dialogButton).toBeEnabled()
    const dialogMeasurements = []
    for (const accent of ACCENTS) {
      await setAccent(accent)
      await page.mouse.move(0, 0)
      const rest = await textContrast(dialogButton)
      await dialogButton.hover()
      const hover = await textContrast(dialogButton)
      await page.mouse.down()
      const active = await textContrast(dialogButton)
      await cancelButton.hover()
      await page.mouse.up()
      dialogMeasurements.push({ accent, rest, hover, active })
    }

    await testInfo.attach('contrast', {
      body: JSON.stringify({ noteTime, placeholder, measurements, dialogMeasurements }),
      contentType: 'application/json',
    })
    for (const { accent, ...ratios } of [...measurements, ...dialogMeasurements]) {
      for (const [state, ratio] of Object.entries(ratios)) {
        expect.soft(ratio, `${theme}/${accent}/${state}`).toBeGreaterThanOrEqual(4.5)
      }
    }
  })
}

for (const theme of THEMES) {
  test(`${theme}：切换强调色时标题栏、侧栏和工作区背景保持稳定`, async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 760 })
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await bootUnlocked(page, {
      settings: { theme, background_atmosphere: 'true' },
      notes: [{ title: '渲染检查', content_html: '<p>整理思路，专注手头的工作。</p>' }],
    }, '/notes')
    await expect(page.locator('.memo')).toBeVisible()
    await expect(page.locator('.aura-layer')).toHaveCount(0)
    const baseline = await renderedSurfaces(page)
    for (const accent of ACCENTS) {
      await page.locator('html').evaluate((element, id) => { element.dataset.accent = id }, accent)
      const paint = await renderedSurfaces(page)
      for (const surface of Object.keys(baseline) as Array<keyof typeof baseline>) {
        const a = lab(paint[surface])
        const b = lab(baseline[surface])
        expect(Math.hypot(a.L - b.L, a.a - b.a, a.b - b.b), `${theme}/${accent}/${surface}`).toBeLessThan(1)
      }
    }
  })
}

for (const width of [800, 1920]) {
  test(`${width}px 的墨色 Codex 页面：工作区齐边，移除页内搜索且没有横向溢出`, async ({ page }) => {
    await page.setViewportSize({ width, height: 760 })
    await bootUnlocked(page, { settings: { theme: 'ink', codex_enabled: 'true', background_atmosphere: 'true' }, codex: { accounts: [{ email: 'layout@example.com' }, { email: 'second@example.com' }] } }, '/codex')
    const main = page.locator('.workspace-main')
    expect(await main.evaluate(el => el.scrollWidth > el.clientWidth)).toBe(false)
    const surface = await page.locator('.workspace-surface').boundingBox()
    const rail = await page.locator('.sidebar').boundingBox()
    expect(Math.round(surface!.x - (rail!.x + rail!.width))).toBe(0)
    expect(Math.round(width - surface!.x - surface!.width)).toBe(0)
    await expect(page.locator('#workspace-page-toolbar .search-box')).toHaveCount(0)
    await expect(page.locator('.acc-row').first()).toBeInViewport()
    await expect(page.locator('.acc-row').last()).toBeInViewport()
    await expect(page.locator('.workspace-main')).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
    await expect(page.locator('.workspace-surface')).toHaveCSS('background-color', 'rgb(24, 24, 27)')
  })
}
