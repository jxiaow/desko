// 先运行 cargo build -p fileshare-core --bin desko-fileshare，再执行 node scripts/test-fileshare-web.mjs
import { chromium, expect } from '@playwright/test'
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { spawn } from 'node:child_process'
import { setTimeout as delay } from 'node:timers/promises'

const exe = process.env.DESKO_FILESHARE_BIN || join('src-tauri', 'target', 'debug', process.platform === 'win32' ? 'desko-fileshare.exe' : 'desko-fileshare')
const root = mkdtempSync(join(tmpdir(), 'desko-share-'))
const inbox = join(root, '收件箱')
const shots = '.tmp/share-web'
mkdirSync(shots, { recursive: true })
mkdirSync(inbox)
const status = join(root, 'status.json')
const config = join(root, 'fileshare.json')
writeFileSync(config, JSON.stringify({ port: 19179, localOnly: true, shareDirs: [inbox] }))
const pdf = '产品设计评审记录与最终交付清单-修订版-v03.pdf'
const messages = [pdf, '下载后帮我核对一下最后一页。', 'IMG_2043.png', '照片传好了，原图在收件箱。', '预算汇总.xlsx', '会议纪要.txt', 'https://example.org/design', '界面交付.zip']
const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=', 'base64')
const items = messages.map((value, i) => {
  const file = ![1, 3, 6].includes(i)
  const data = i === 2 ? png : i === 5 ? Buffer.from('会议纪要正文') : Buffer.alloc(24000 * (i + 1))
  if (file) writeFileSync(join(inbox, value), data)
  return { id: 'msg'+i, createdMs: Date.now() - (i + 1) * 90000, share: 0, dir: [2,3,6].includes(i) ? 'web' : 'app',
    kind: file ? 'file' : 'text', name: file ? value : '', size: file ? data.length : 0, text: file ? '' : value }
})
writeFileSync(join(root, 'messages.json'), JSON.stringify({ items }))
const server = spawn(exe, ['--config', config, '--status', status], { stdio: 'inherit' })
let browser
try {
  let url
  for (let i = 0; i < 100 && !url; ++i) {
    await delay(50)
    try { url = 'http://127.0.0.1:' + JSON.parse(readFileSync(status)).boundPort } catch { /* 启动中 */ }
  }
  expect(url).toBeTruthy()
  browser = await chromium.launch({ executablePath: process.env.PW_EXECUTABLE_PATH })
  const errors = []
  for (const width of [390, 1280, 320, 360, 768, 960]) {
    const page = await browser.newPage({ viewport: { width, height: width < 600 ? 844 : 820 }, isMobile: width < 600, hasTouch: width < 600 })
    page.setDefaultTimeout(6000)
    page.on('pageerror', e => { errors.push(e.message); console.error(e) })
    await page.goto(url)
    const loc = s => page.locator(s)
    const check = async tag => {
      await page.evaluate(() => document.fonts.ready)
      await page.screenshot({ path: join(shots, width + '-' + tag + '.png') })
      expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0)
      await expect(loc('#btn-upload')).toBeInViewport()
      if (width < 600) {
        const file = await loc('#btn-upload').boundingBox()
        const text = await loc('#text-content').boundingBox()
        expect(Math.abs(file.y - text.y)).toBeLessThan(5)
        expect(file.x + file.width).toBeLessThan(text.x)
      }
      expect(errors).toEqual([])
    }
    await check('history')
    await loc('#btn-files').click()
    await expect(loc('.frow').first()).toBeVisible()
    await check('files')
    await page.reload()
    await expect(loc('#files-block')).toBeVisible()
    await expect(loc('#btn-upload')).toBeVisible()
    if (width === 390 || width === 1280) {
      await page.getByRole('button', { name: '查看 会议纪要.txt' }).click()
      await expect(loc('#viewer')).toHaveText('会议纪要正文')
      await page.keyboard.press('Escape')
      await page.getByRole('button', { name: '查看 IMG_2043.png' }).click()
      await expect.poll(() => loc('#viewer img').evaluate(el => el.naturalWidth)).toBe(1)
      await page.keyboard.press('Escape')
      await loc('#file-sort').selectOption('size')
      await expect(loc('.fname').first()).toHaveText('界面交付.zip')
      await loc('#select-mode').click()
      await loc('.fmain input').first().check()
      await loc('.fmain input').nth(1).check()
      const result = page.waitForEvent('download')
      await loc('#batch').click()
      const zip = await result
      expect(zip.suggestedFilename()).toBe('Desko.zip')
      expect(readFileSync(await zip.path()).subarray(0, 2).toString()).toBe('PK')
      await loc('#btn-history').click()
      let release
      const hold = new Promise(r => { release = r })
      await page.route('**/upload-chunk?*', async route => { await hold; await route.continue() })
      const picker = page.waitForEvent('filechooser')
      await loc('#btn-upload').click()
      const name = '拍摄-' + width + '.txt'
      await (await picker).setFiles({ name, mimeType: 'text/plain', buffer: Buffer.from('real upload') })
      await expect(loc('#transfer-summary')).toBeVisible()
      await loc('#transfer-summary').click()
      await expect(loc('#up-cancel')).toHaveText('收起进度')
      await loc('#up-cancel').click()
      await loc('#btn-files').click()
      await expect(loc('#transfer-summary')).toBeInViewport()
      await check('upload')
      release()
      await expect(loc('#transfer-summary')).toBeHidden()
      expect(readFileSync(join(inbox, name), 'utf8')).toBe('real upload')
      await page.unroute('**/upload-chunk?*')
      if (width === 390) {
        await page.route('**/upload-chunk?*', route => route.fulfill({ status: 500, body: 'Temporary failure' }), { times: 1 })
        await loc('#well-input').setInputFiles({ name: '重试.txt', mimeType: 'text/plain', buffer: Buffer.from('retried') })
        await expect(loc('#transfer-summary')).toContainText('1 个失败')
        await loc('#transfer-summary').click()
        await page.getByRole('button', { name: '重试失败项' }).click()
        await expect(loc('#q-foot')).toContainText('已完成 1 个')
        expect(readFileSync(join(inbox, '重试.txt'), 'utf8')).toBe('retried')
        await loc('#up-cancel').click()
      }
      await loc('#btn-history').click()
      await loc('.msg [data-copy]').first().click()
      await expect(loc('.msg [data-copy]').first()).toHaveAttribute('aria-label', '已复制')
      await loc('#text-content').fill('文字测试 ' + width)
      await loc('#text-send').click()
      await expect(loc('.mtext').first()).toHaveText('文字测试 ' + width)
      await loc('.msg .record-delete').first().click()
      await loc('#remove-record').click()
      await expect(loc('.mtext').first()).not.toHaveText('文字测试 ' + width)
      await page.evaluate(() => {
        const dt = new DataTransfer()
        dt.items.add(new File(['paste'], '剪贴板.txt'))
        document.body.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true }))
      })
      await expect(loc('.msg .mname').first()).toContainText('剪贴板')
      await page.route('**/message-stream', r => r.abort())
      await expect(loc('#stream-sync')).toBeVisible()
      await expect(loc('.connection')).toContainText('同步异常')
      if (width < 600) await loc('#tools-toggle').click()
      await loc('#theme-toggle').click()
      await check('offline')
      await page.unroute('**/message-stream')
      await loc('#stream-retry').click()
      await expect(loc('#stream-sync')).toBeHidden()
    }
    await page.close()
    console.log(width, 'OK')
  }
  expect(errors).toEqual([])
} finally {
  await browser?.close()
  server.kill()
  rmSync(root, { recursive: true, force: true })
}
