import { readonly, ref } from 'vue'

export type Density = 'comfortable' | 'compact'
const key = 'desko.ui.density'
const current = ref<Density>('comfortable')
export const density = readonly(current)

function apply(value: Density) {
  current.value = value
  document.documentElement.dataset.density = value
}

// 这是本机的显示偏好，手机浏览器与桌面端可以使用不同密度。
export function initializeDensity() {
  try {
    apply(localStorage.getItem(key) === 'compact' ? 'compact' : 'comfortable')
  } catch {
    apply('comfortable')
  }
}

export function chooseDensity(value: Density): boolean {
  apply(value)
  try {
    localStorage.setItem(key, value)
    return true
  } catch {
    return false
  }
}
