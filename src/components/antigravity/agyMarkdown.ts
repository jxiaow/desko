import { Marked } from 'marked'
import DOMPurify from 'dompurify'

const escapeText = (value: string) => value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')

// 会话是只读的本地记录。原始 HTML 按文本显示，链接和图片不会导航或加载远端资源。
const markdown = new Marked({
  breaks: true,
  renderer: {
    html({ text, block }) {
      return block ? `<pre>${escapeText(text)}</pre>` : escapeText(text)
    },
    image({ text }) { return escapeText(text || '图片') },
    link({ tokens }) { return this.parser.parseInline(tokens) },
    checkbox({ checked }) { return checked ? '☑ ' : '☐ ' },
    code({ text, lang }) {
      const language = lang?.split(/\s/)[0] || '代码'
      return `<figure><figcaption><span>${escapeText(language)}</span><button type="button">复制代码</button></figcaption><pre><code>${escapeText(text)}</code></pre></figure>`
    },
  },
})

export function renderAgyMarkdown(value: string): string {
  try {
    const html = markdown.parse(value, { async: false })
    return DOMPurify.sanitize(html, {
      ALLOWED_TAGS: [
        'p', 'br', 'strong', 'em', 'del', 'hr', 'blockquote', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6',
        'ol', 'ul', 'li', 'table', 'thead', 'tbody', 'tr', 'th', 'td',
        'figure', 'figcaption', 'button', 'span', 'pre', 'code',
      ],
      ALLOWED_ATTR: ['type', 'start'],
      ALLOW_DATA_ATTR: false,
      ALLOW_ARIA_ATTR: false,
    })
  } catch {
    // 极深的嵌套可能触发解析器的递归上限，仍可查看、复制原文。
    return ''
  }
}
