import { computed, reactive, watch } from 'vue'

// 排版只影响本机显示，保持正文、导出和另一台设备上的阅读偏好不变。
const key = 'desko.notes.typography'
export const fontRange = { min: 13, max: 22 }
export const lineHeights = [
  { value: 1.55, label: '紧凑' },
  { value: 1.85, label: '标准' },
  { value: 2.1, label: '宽松' },
]
export const measures = [
  { value: '600px', label: '窄栏' },
  { value: '780px', label: '标准' },
  { value: '100%', label: '铺满' },
]
const defaults = { size: 15, height: 1.85, measure: '780px', wrapCode: true }

function readPreferences() {
  const prefs = { ...defaults }
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? '{}')
    if (Number.isInteger(saved.size) && saved.size >= fontRange.min && saved.size <= fontRange.max) prefs.size = saved.size
    if (lineHeights.some(option => option.value === saved.height)) prefs.height = saved.height
    if (measures.some(option => option.value === saved.measure)) prefs.measure = saved.measure
    if (typeof saved.wrapCode === 'boolean') prefs.wrapCode = saved.wrapCode
  } catch { /* 存储不可用或格式损坏时使用默认值。 */ }
  return prefs
}

export const noteTypography = reactive(readPreferences())
export const noteDocumentStyle = computed(() => ({
  '--note-text-size': noteTypography.size + 'px',
  '--note-leading': noteTypography.height,
  '--note-measure': noteTypography.measure,
  '--note-code-wrap': noteTypography.wrapCode ? 'pre-wrap' : 'pre',
}))

export function resetNoteTypography() {
  Object.assign(noteTypography, defaults)
}

watch(noteTypography, prefs => {
  try { localStorage.setItem(key, JSON.stringify(prefs)) } catch { /* 仍可在本次会话中使用。 */ }
})
