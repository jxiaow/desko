import { isWebRuntime } from '../services/runtime'

// 文件路径、传输文字等也会直接调用此工具。成功写入后撤销上一条密码的清理任务。
let clearTimer: ReturnType<typeof setTimeout> | undefined

export function clearClipboardTimer() {
  clearTimeout(clearTimer)
  clearTimer = undefined
}

/** HTTP LAN pages cannot use the async Clipboard API; a user click can still copy plain text. */
export async function writeClipboardText(text: string, sensitive = false): Promise<'native' | 'fallback'> {
  try {
    if (!navigator.clipboard?.writeText) throw new Error('Clipboard API unavailable')
    await navigator.clipboard.writeText(text)
    clearClipboardTimer()
    if (sensitive) {
      clearTimer = setTimeout(async () => {
        clearTimer = undefined
        try { await navigator.clipboard.writeText('') } catch { /* 剪贴板权限已失效 */ }
      }, 30_000)
    }
    return 'native'
  } catch (error) {
    if (!isWebRuntime()) throw error
  }

  const previousFocus = document.activeElement as HTMLElement | null
  const selection = window.getSelection()
  const ranges = selection ? Array.from({ length: selection.rangeCount }, (_, i) => selection.getRangeAt(i).cloneRange()) : []
  const field = document.createElement('textarea')
  field.value = text
  field.readOnly = true
  field.setAttribute('aria-hidden', 'true')
  field.style.cssText = 'position:fixed;left:-9999px;top:0;opacity:0'
  document.body.append(field)
  try {
    field.focus()
    field.select()
    if (!document.execCommand('copy')) throw new Error('Clipboard copy failed')
    clearClipboardTimer()
    return 'fallback'
  } finally {
    field.remove()
    selection?.removeAllRanges()
    for (const range of ranges) selection?.addRange(range)
    previousFocus?.focus({ preventScroll: true })
  }
}
