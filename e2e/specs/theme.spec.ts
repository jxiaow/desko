import { test, expect } from '@playwright/test'
import { bootUnlocked, e2e, expectToast, waitForToastGone, openSettings, settingsTab, visiblePane } from '../helpers'
import { lab } from '../../scripts/lib/theme-tokens.mjs'

// 正式桌面使用纸/墨两套底色和十二种强调色；通过真实设置入口验证全部组合。
const BASES = {
  paper: { name: '瓷白浅色', pol: 'light', bg: 'rgb(255, 255, 255)', text: 'rgb(16, 19, 24)' },
  ink: { name: '曜石深色', pol: 'dark', bg: 'rgb(18, 20, 26)', text: 'rgb(244, 246, 251)' },
} as const
const ACCENT_HEX = {
  light: { ink: '#2563ab', celadon: '#059669', clay: '#ad4c16', plum: '#7e40a9', rose: '#ae315c', amber: '#96620b', graphite: '#526276', indigo: '#4f46ba', brick: '#b23a34', olive: '#577623', teal: '#087870', sand: '#80644b' },
  dark: { ink: '#60a5fa', celadon: '#34d399', clay: '#fb923c', plum: '#c084fc', rose: '#fb7185', amber: '#fbbf24', graphite: '#94a3b8', indigo: '#818cf8', brick: '#f87171', olive: '#a3e635', teal: '#2dd4bf', sand: '#c9ad91' },
} as const

type BaseId = keyof typeof BASES
type AccentId = keyof typeof ACCENT_HEX.light

const ACCENT_NAMES: Record<AccentId, string> = {
  ink: '蓝', celadon: '绿', clay: '橙', plum: '紫', rose: '玫瑰', amber: '琥珀', graphite: '灰', indigo: '靛', brick: '砖红', olive: '橄榄', teal: '青', sand: '砂',
}

/** 底色档的 accent 主色：查的是那一极的覆盖层 */
const accentOf = (base: BaseId, accent: AccentId) => ACCENT_HEX[BASES[base].pol][accent]

const readAnchors = (page: import('@playwright/test').Page) =>
  page.evaluate(() => {
    const s = getComputedStyle(document.body)
    const root = getComputedStyle(document.documentElement)
    return {
      theme: document.documentElement.getAttribute('data-theme'),
      base: document.documentElement.getAttribute('data-base'),
      accentAttr: document.documentElement.getAttribute('data-accent'),
      bg: s.backgroundColor,
      text: s.color,
      accent: root.getPropertyValue('--accent').trim(),
    }
  })

test.describe('主题', () => {
  test('没存过外观时用曜石深色和青色', async ({ page }) => {
    await bootUnlocked(page)
    const got = await readAnchors(page)
    expect(got).toMatchObject({ theme: 'dark', accentAttr: 'teal', bg: BASES.ink.bg, text: BASES.ink.text, base: 'dark', accent: accentOf('ink', 'teal') })
    await expect(page.locator('.app-root')).toHaveCSS('background-image', /linear-gradient/)
    await expect(page.locator('.workspace-surface')).toHaveCSS('background-image', 'none')
    const dialog = await openSettings(page)
    await expect(dialog.getByRole('switch', { name: '背景氛围' })).toHaveCount(0)
  })

  test('已存的外观在首屏之前就挂上，不走默认色', async ({ page }) => {
    await bootUnlocked(page, { settings: { theme: 'ink', accent: 'clay' } })
    const got = await readAnchors(page)
    expect(got.theme).toBe('dark')
    expect(got.accentAttr).toBe('clay')
    // 挂载前就 await 过 get_setting，所以这一次读取发生在 createApp 之前
    expect(await e2e.count(page, 'get_setting')).toBeGreaterThanOrEqual(1)
    expect(got.bg).toBe(BASES.ink.bg)
    expect(got.base).toBe('dark')
    expect(got.accent).toBe(accentOf('ink', 'clay'))
  })

  test('库里存着的旧主题 ID 在读取时迁移，不闪默认色', async ({ page }) => {
    for (const legacy of ['dark', 'dark-carbon', 'cyber-hacker', 'linear-dark', 'jetbrains-dark', 'matte-obsidian']) {
      await bootUnlocked(page, { settings: { theme: legacy } })
      const got = await readAnchors(page)
      expect(got.theme, legacy).toBe('dark')
      expect(got.bg, legacy).toBe(BASES.ink.bg)
    }
  })

  test('旧主题 ID 同时带走就近的 accent 档', async ({ page }) => {
    const cases: Array<[string, BaseId, AccentId]> = [
      ['light-cool', 'paper', 'ink'],
      ['light-warm', 'paper', 'clay'],
      ['light-celadon', 'paper', 'celadon'],
      ['nordic-sage', 'paper', 'celadon'],
      ['linear-dark', 'ink', 'plum'],
      ['swiss-monochrome', 'paper', 'ink'],
      ['cool', 'paper', 'ink'],
      ['pure-canvas', 'paper', 'ink'],
    ]
    for (const [legacy, base, accent] of cases) {
      await bootUnlocked(page, { settings: { theme: legacy } })
      const got = await readAnchors(page)
      expect(got.theme, legacy).toBe(BASES[base].pol)
      expect(got.accent, legacy).toBe(accentOf(base, accent))
    }
  })

  test('认不出的值整套回落默认，不抛错', async ({ page }) => {
    await bootUnlocked(page, { settings: { theme: 'no-such-theme', accent: 'no-such-accent' } })
    const got = await readAnchors(page)
    expect(got.theme).toBe('dark')
    expect(got.accentAttr).toBe('teal')
  })

  test('两张底色卡 + 十二枚 accent 丸，点一张立刻换色并落盘', async ({ page }) => {
    await bootUnlocked(page, { settings: { theme: 'paper', accent: 'ink' } })
    const dialog = await openSettings(page)
    await expect(dialog.locator('.theme-chip')).toHaveCount(2)
    await expect(dialog.locator('.theme-chip-name')).toHaveText(['曜石深色', '瓷白浅色'])
    await expect(dialog.locator('.settings-accent')).toHaveCount(12)
    await expect(dialog.locator('.theme-chip.on .theme-chip-name')).toHaveText('瓷白浅色')

    await dialog.locator('.theme-chip', { hasText: '曜石深色' }).click()
    await expectToast(page, '已切换主题')
    expect((await e2e.snapshot(page)).settings.theme).toBe('ink')
    expect(await page.evaluate(() => document.documentElement.getAttribute('data-theme'))).toBe('dark')
    expect(await page.evaluate(() => document.documentElement.getAttribute('data-base'))).toBe('dark')
    // 切换有 0.2s 底色补间（theme-anim），computed style 要等过渡结束才是终值
    await expect(page.locator('body')).toHaveCSS('background-color', BASES.ink.bg)
    await expect(page.locator('body')).toHaveCSS('color', BASES.ink.text)
    await expect(dialog.locator('.theme-chip.on .theme-chip-name')).toHaveText('曜石深色')
    await waitForToastGone(page)
  })

  test('绢和更早的杏色归并为纸，保留柔光并迁移退役强调色，不在读取时改写旧值', async ({ page }) => {
    for (const theme of ['linen', 'apricot']) {
      await bootUnlocked(page, { settings: { theme, accent: 'sage', background_atmosphere: 'true' } })
      await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
      await expect(page.locator('html')).toHaveAttribute('data-accent', 'celadon')
      await expect(page.locator('html')).toHaveAttribute('data-atmosphere', 'on')
      await expect(page.locator('body')).toHaveCSS('background-color', BASES.paper.bg)
      const dialog = await openSettings(page)
      await expect(dialog.locator('.theme-chip')).toHaveCount(2)
      await expect(dialog.locator('.theme-chip.on .theme-chip-name')).toHaveText('瓷白浅色')
      expect((await e2e.snapshot(page)).settings.theme).toBe(theme)
      await dialog.locator('.theme-chip', { hasText: '曜石深色' }).click()
      await dialog.locator('.theme-chip', { hasText: '瓷白浅色' }).click()
      expect((await e2e.snapshot(page)).settings.theme).toBe('paper')
      await page.keyboard.press('Escape')
    }
  })

  test('accent 丸换色不换底：只动强调族并单独落盘', async ({ page }) => {
    await bootUnlocked(page, { settings: { theme: 'paper', accent: 'ink' } })
    const dialog = await openSettings(page)

    await dialog.locator('.settings-accent[data-accent-id="celadon"]').click()
    await expectToast(page, '已切换强调色')
    await expect.poll(async () => (await e2e.snapshot(page)).settings.accent).toBe('celadon')
    await expect(page.locator('body')).toHaveCSS('background-color', BASES.paper.bg)
    await expect
      .poll(() => page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--accent').trim()))
      .toBe(accentOf('paper', 'celadon'))
    await expect(dialog.getByRole('radio', { checked: true })).toHaveAccessibleName('绿')
    await waitForToastGone(page)
  })

  for (const base of Object.keys(BASES) as BaseId[]) {
    test(`${BASES[base].name}主题：十二种强调色都能切换、保存，色样与全局强调色一致`, async ({ page }) => {
      await bootUnlocked(page, { settings: { theme: base, accent: 'teal' } })
      const dialog = await openSettings(page)
      const seen = new Set<string>()
      const swatches: Array<{ id: string; color: [number, number, number] }> = []
      for (const accent of Object.keys(ACCENT_NAMES) as AccentId[]) {
        await dialog.locator(`.settings-accent[data-accent-id="${accent}"]`).click()
        await waitForToastGone(page)
        const got = await readAnchors(page)
        const label = `${base}/${accent}`
        expect(got.theme, label).toBe(BASES[base].pol)
        expect(got.base, `${label} 极性`).toBe(BASES[base].pol)
        expect(got.accentAttr, label).toBe(accent)
        expect(got.bg, `${label} 底色`).toBe(BASES[base].bg)
        expect(got.text, `${label} 文字`).toBe(BASES[base].text)
        expect(got.accent, `${label} 主色`).toBe(accentOf(base, accent))
        expect((await e2e.snapshot(page)).settings.accent).toBe(accent)
        const swatch = await dialog.locator(`.settings-accent[data-accent-id="${accent}"] .accent-dot`).evaluate(el => getComputedStyle(el).backgroundColor)
        const hex = got.accent.slice(1)
        const rgb = hex.match(/.{2}/g)!.map(value => Number.parseInt(value, 16))
        expect(swatch).toBe(`rgb(${rgb.join(', ')})`)
        swatches.push({ id: accent, color: swatch.match(/[\d.]+/g)!.slice(0, 3).map(Number) as [number, number, number] })
        seen.add(`${got.bg}|${got.accent}`)
      }
      expect(seen.size).toBe(12)
      for (const [i, a] of swatches.entries()) for (const b of swatches.slice(i + 1)) {
        const x = lab(a.color), y = lab(b.color)
        expect(Math.hypot(x.L - y.L, x.a - y.a, x.b - y.b), `${base}: ${a.id}/${b.id} 实际强调色辨识`).toBeGreaterThan(2)
      }
    })
  }

  test('刷新后仍是选的那组', async ({ page }) => {
    for (const [theme, accent] of [['ink', 'plum'], ['paper', 'amber'], ['paper', 'graphite'], ['ink', 'teal'], ['paper', 'olive'], ['ink', 'sand'], ['paper', 'indigo']] as const) {
      await bootUnlocked(page, { settings: { theme, accent } })
      const dialog = await openSettings(page)
      await expect(dialog.locator('.theme-chip.on .theme-chip-name')).toHaveText(BASES[theme].name)
      await expect(dialog.getByRole('radio', { checked: true })).toHaveAccessibleName(ACCENT_NAMES[accent])
      expect(await readAnchors(page)).toMatchObject({ theme: BASES[theme].pol, base: BASES[theme].pol, accentAttr: accent, accent: accentOf(theme, accent) })
    }
  })

  test('toast 随当前主题切换反色背景', async ({ page }) => {
    // 自动锁定行要有值才可用，否则数字框跟着开关一起禁用
    await bootUnlocked(page, { settings: { theme: 'ink', accent: 'plum', auto_lock_timeout: '5' } })
    const dialog = await openSettings(page, 'security')

    // 改自动锁定并失焦提交，这是成本最低的"必出一条 toast"的路径。
    // 每次传不同值：input 的 change 只在内容真的变了时才触发。
    const probeToast = async (minutes: string) => {
      await visiblePane(dialog).locator('.number-input').fill(minutes)
      await dialog.locator('h2').click()
      const toast = page.locator('.toast.success')
      await expect(toast).toBeVisible()
      const style = await toast.evaluate((el) => {
        const s = getComputedStyle(el)
        return { bg: s.backgroundColor, color: s.color }
      })
      await waitForToastGone(page)
      return style
    }

    const EXPECT: Record<'paper' | 'ink', { bg: string; color: string }> = {
      ink: { bg: BASES.ink.text, color: BASES.ink.bg },
      paper: { bg: BASES.paper.text, color: BASES.paper.bg },
    }
    const order: Array<'paper' | 'ink'> = ['ink', 'paper']
    for (const [i, base] of order.entries()) {
      await settingsTab(dialog, 'appearance')
      await dialog.locator('.theme-chip', { hasText: BASES[base].name }).click()
      await waitForToastGone(page)
      await settingsTab(dialog, 'security')
      expect(await probeToast(String(7 + i)), base).toEqual(EXPECT[base])
    }
  })

  test('标题栏品牌使用原型的 18px 渐变方标', async ({ page }) => {
    await bootUnlocked(page, { settings: { theme: 'paper', accent: 'plum' } })
    const mark = page.locator('.titlebar-app .brand-mark')
    await expect(mark).toHaveCSS('width', '18px')
    await expect(mark).toHaveCSS('height', '18px')
    await expect(mark).toHaveCSS('border-radius', '5px')
    await expect(mark).toHaveCSS('background-image', /linear-gradient/)
    await expect(mark).toHaveText('D')
  })
})
