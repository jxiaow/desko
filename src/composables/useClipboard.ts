import { useToastStore } from '../stores/toast'
import { usePasswordStore } from '../stores/password'
import { clearClipboardTimer, writeClipboardText } from '../utils/clipboard'

export function useClipboard() {
  const toastStore = useToastStore()
  const passwordStore = usePasswordStore()

  const copyToClipboard = async (text: string, label?: string) => {
    try {
      await writeClipboardText(text)
      if (label) toastStore.showToast(`${label}已复制`)
      return true
    } catch {
      toastStore.showToast('复制失败', 'error')
      return false
    }
  }

  /** 富文本复制：先连 HTML 一起写，粘到富文本目标时链接和格式能保住；写不进就退回纯文本 */
  const copyRichToClipboard = async (html: string, text: string, label?: string) => {
    try {
      await navigator.clipboard.write([new ClipboardItem({
        'text/html': new Blob([html], { type: 'text/html' }),
        'text/plain': new Blob([text], { type: 'text/plain' }),
      })])
      clearClipboardTimer()
      if (label) toastStore.showToast(`${label}已复制`)
      return true
    } catch {
      // 环境不支持 ClipboardItem（无焦点/无用户激活）时走 writeText
    }
    return copyToClipboard(text, label)
  }

  const copyPassword = async (id: string) => {
    try {
      const password = await passwordStore.getPassword(id)
      if (password === undefined || passwordStore.passwordCache[id]?.value !== password) return false
      const mode = await writeClipboardText(password, true)
      if (mode === 'native') {
        toastStore.showToast('密码已复制，30秒后自动清除')
      } else {
        toastStore.showToast('密码已复制，请使用后手动清除剪贴板')
      }
      return true
    } catch {
      toastStore.showToast('复制失败', 'error')
      return false
    }
  }

  return {
    copyToClipboard,
    copyRichToClipboard,
    copyPassword,
    clearClipboardTimer,
  }
}
