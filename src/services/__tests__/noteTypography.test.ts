import { afterEach, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.resetModules()
})

it('恢复有效的排版值，过滤异常列宽、字号，重置后记住默认值', async () => {
  const storage = {
    getItem: () => JSON.stringify({ size: 1000, measure: '500vw', height: 2.1, wrapCode: false }),
    setItem: vi.fn(),
  }
  vi.stubGlobal('localStorage', storage)
  const { noteTypography, noteDocumentStyle, resetNoteTypography } = await import('../noteTypography')
  expect(noteTypography).toEqual({ size: 15, measure: '780px', height: 2.1, wrapCode: false })
  expect(noteDocumentStyle.value['--note-code-wrap']).toBe('pre')
  resetNoteTypography()
  await nextTick()
  expect(noteTypography).toEqual({ size: 15, measure: '780px', height: 1.85, wrapCode: true })
  expect(storage.setItem).toHaveBeenCalledWith('desko.notes.typography', JSON.stringify(noteTypography))
})

it('本机存储被禁用时仍能在当前会话中调整排版', async () => {
  const blocked = () => { throw new DOMException('Blocked', 'SecurityError') }
  vi.stubGlobal('localStorage', { getItem: blocked, setItem: blocked })
  const { noteTypography, noteDocumentStyle } = await import('../noteTypography')
  noteTypography.size = 18
  await nextTick()
  expect(noteDocumentStyle.value['--note-text-size']).toBe('18px')
})
