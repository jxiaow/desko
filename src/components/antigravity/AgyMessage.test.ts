import { mount } from '@vue/test-utils'
import { expect, it } from 'vitest'
import AgyMessage from './AgyMessage.vue'

function message(content: string, role: 'assistant' | 'user' = 'assistant') {
  return mount(AgyMessage, { props: { message: { content, role, at: null }, timestamp: '' } })
}

it('将会话中嵌入的 HTML、图片、链接显示为惰性文本，保留代码缩进和复制原文', async () => {
  const code = '  <img src="bad" onerror="bad()">\n  if (a < b && c > d) return 1'
  const content = [
    '<script>bad()</script>', '', '<img src="/secret" onerror="bad()">', '',
    '[文档](javascript:bad) ![示意图](https://example.invalid/pixel)', '',
    '```html', code, '```',
  ].join('\n')
  const row = message(content)
  expect(row.find('img, a, script, [href], [src], [onerror]').exists()).toBe(false)
  expect(row.text()).toContain('<script>bad()</script>')
  expect(row.text()).toContain('文档')
  expect(row.get('pre code').element.textContent).toBe(code)
  await row.get('figure button').trigger('click')
  await row.get('[aria-label="复制消息"]').trigger('click')
  expect(row.emitted('copy')).toEqual([[code, '代码'], [content, '消息']])
})

it('带上下文的提问保留原始内容，空时间不显示，原文切换不会执行 HTML', async () => {
  const content = '<USER_REQUEST>先做 **检查**</USER_REQUEST>\n<ADDITIONAL_METADATA><img src="/a"></ADDITIONAL_METADATA>'
  const row = message(content, 'user')
  expect(row.get('strong').text()).toBe('检查')
  expect(row.find('time').exists()).toBe(false)
  expect(row.get('details').attributes('open')).toBeUndefined()
  expect(row.find('img').exists()).toBe(false)
  await row.get('[aria-label="复制消息"]').trigger('click')
  await row.get('[aria-label="查看原文"]').trigger('click')
  await row.get('[aria-label="复制消息"]').trigger('click')
  expect(row.emitted('copy')).toEqual([['先做 **检查**', '消息'], [content, '消息']])
  expect(row.get('.raw').element.textContent).toBe(content)
  expect(row.find('img').exists()).toBe(false)
})
