import { describe, it, expect, beforeEach, vi, afterEach } from 'vitest'
import { setActivePinia, createPinia } from 'pinia'
import { writeClipboardText } from '../utils/clipboard'
import { useClipboard } from './useClipboard'
import { useToastStore } from '../stores/toast'
import { useEntriesStore } from '../stores/entries'
import { usePasswordStore } from '../stores/password'

// Mock navigator.clipboard
const mockClipboard = {
  writeText: vi.fn(),
  write: vi.fn(),
}
Object.assign(navigator, { clipboard: mockClipboard })

// Mock stores
vi.mock('../stores/toast', () => ({
  useToastStore: vi.fn(),
}))

vi.mock('../stores/entries', () => ({
  useEntriesStore: vi.fn(),
}))

describe('useClipboard', () => {
  let mockToastStore: any
  let mockPasswordStore: ReturnType<typeof usePasswordStore>
  const getPassword = vi.fn()

  beforeEach(() => {
    setActivePinia(createPinia())
    vi.clearAllMocks()
    vi.useFakeTimers()

    mockToastStore = {
      showToast: vi.fn(),
    }
    vi.mocked(useToastStore).mockReturnValue(mockToastStore)
    vi.mocked(useEntriesStore).mockReturnValue({ getPassword } as unknown as ReturnType<typeof useEntriesStore>)
    mockPasswordStore = usePasswordStore()
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  describe('copyToClipboard', () => {
    it('should copy text and show success toast', async () => {
      const { copyToClipboard } = useClipboard()
      mockClipboard.writeText.mockResolvedValue(undefined)

      await copyToClipboard('test text', '用户名')

      expect(mockClipboard.writeText).toHaveBeenCalledWith('test text')
      expect(mockToastStore.showToast).toHaveBeenCalledWith('用户名已复制')
    })

    it('should show error toast on copy failure', async () => {
      const { copyToClipboard } = useClipboard()
      mockClipboard.writeText.mockRejectedValue(new Error('Clipboard error'))

      await copyToClipboard('test text', '用户名')

      expect(mockToastStore.showToast).toHaveBeenCalledWith('复制失败', 'error')
    })
  })

  describe('copyRichToClipboard', () => {
    const html = '<p><a href="https://a.test/x">标题</a></p>'
    const text = 'https://a.test/x'

    it('should write html together with plain text', async () => {
      mockClipboard.write.mockResolvedValue(undefined)
      ;(globalThis as any).ClipboardItem = class {
        items: Record<string, Blob>
        constructor(items: Record<string, Blob>) { this.items = items }
      }

      const { copyRichToClipboard } = useClipboard()
      await copyRichToClipboard(html, text, '小记')

      expect(mockClipboard.write).toHaveBeenCalledTimes(1)
      expect(mockClipboard.writeText).not.toHaveBeenCalled()
      expect(mockToastStore.showToast).toHaveBeenCalledWith('小记已复制')

      delete (globalThis as any).ClipboardItem
    })

    it('should fall back to plain text without ClipboardItem', async () => {
      mockClipboard.write.mockRejectedValue(new Error('unsupported'))
      mockClipboard.writeText.mockResolvedValue(undefined)

      const { copyRichToClipboard } = useClipboard()
      await copyRichToClipboard(html, text, '小记')

      expect(mockClipboard.writeText).toHaveBeenCalledWith(text)
      expect(mockToastStore.showToast).toHaveBeenCalledWith('小记已复制')
    })
  })

  describe('copyPassword', () => {
    it('should use cached password if available', async () => {
      const { copyPassword } = useClipboard()
      mockPasswordStore.passwordCache = {
        '1': { value: 'cached-password', ts: Date.now() },
      }
      mockClipboard.writeText.mockResolvedValue(undefined)

      await copyPassword('1')

      expect(getPassword).not.toHaveBeenCalled()
      expect(mockClipboard.writeText).toHaveBeenCalledWith('cached-password')
      expect(mockToastStore.showToast).toHaveBeenCalledWith('密码已复制，30秒后自动清除')
    })

    it('should fetch password if not cached', async () => {
      const { copyPassword } = useClipboard()
      mockPasswordStore.passwordCache = {}
      getPassword.mockResolvedValue('fetched-password')
      mockClipboard.writeText.mockResolvedValue(undefined)

      await copyPassword('1')

      expect(getPassword).toHaveBeenCalledWith('1')
      expect(mockClipboard.writeText).toHaveBeenCalledWith('fetched-password')
      expect(mockPasswordStore.passwordCache['1'].value).toBe('fetched-password')
    })

    it('should fetch password if cache expired', async () => {
      const { copyPassword } = useClipboard()
      mockPasswordStore.passwordCache = {
        '1': { value: 'old-password', ts: Date.now() - 3 * 60 * 1000 },
      }
      getPassword.mockResolvedValue('new-password')
      mockClipboard.writeText.mockResolvedValue(undefined)

      await copyPassword('1')

      expect(getPassword).toHaveBeenCalledWith('1')
      expect(mockClipboard.writeText).toHaveBeenCalledWith('new-password')
    })

    it('锁定后到达的密码不写入剪贴板', async () => {
      getPassword.mockResolvedValue('late')
      const result = useClipboard().copyPassword('1')
      mockPasswordStore.clearSensitiveState()
      expect(await result).toBe(false)
      expect(mockClipboard.writeText).not.toHaveBeenCalled()
    })

    it('其他模块直接复制路径后，密码清理任务不会误删路径', async () => {
      getPassword.mockResolvedValue('old')
      mockClipboard.writeText.mockResolvedValue(undefined)
      await useClipboard().copyPassword('1')
      await writeClipboardText('C:/work')
      vi.advanceTimersByTime(30_000)
      expect(mockClipboard.writeText).toHaveBeenCalledTimes(2)
      expect(mockClipboard.writeText).toHaveBeenLastCalledWith('C:/work')
    })

    it('should clear clipboard after 30 seconds', async () => {
      const { copyPassword } = useClipboard()
      mockPasswordStore.passwordCache = {
        '1': { value: 'password', ts: Date.now() },
      }
      mockClipboard.writeText.mockResolvedValue(undefined)

      await copyPassword('1')
      expect(mockClipboard.writeText).toHaveBeenCalledWith('password')

      vi.advanceTimersByTime(30 * 1000)
      expect(mockClipboard.writeText).toHaveBeenCalledWith('')
    })

    it('should show error toast on failure', async () => {
      const { copyPassword } = useClipboard()
      mockPasswordStore.passwordCache = {
        '1': { value: 'password', ts: Date.now() },
      }
      mockClipboard.writeText.mockRejectedValue(new Error('Clipboard error'))

      await copyPassword('1')

      expect(mockToastStore.showToast).toHaveBeenCalledWith('复制失败', 'error')
    })
  })

  describe('clearClipboardTimer', () => {
    it('should clear clipboard timer', async () => {
      const { copyPassword, clearClipboardTimer } = useClipboard()
      mockPasswordStore.passwordCache = {
        '1': { value: 'password', ts: Date.now() },
      }
      mockClipboard.writeText.mockResolvedValue(undefined)

      await copyPassword('1')
      clearClipboardTimer()

      vi.advanceTimersByTime(30 * 1000)
      // Should not clear clipboard since timer was cleared
      expect(mockClipboard.writeText).toHaveBeenCalledTimes(1)
    })
  })
})
