import { invoke } from '@tauri-apps/api/core'
import { readonly, ref } from 'vue'
import { isTauriRuntime, isWebRuntime } from './runtime'
import { settingsApi } from './api/settings'

export const WINDOW_MATERIALS = [
  { id: 'system', label: '跟随系统' },
  { id: 'paper', label: '纸感微噪点' },
  { id: 'solid', label: '纯色分层' },
] as const
type Material = typeof WINDOW_MATERIALS[number]['id']
const key = 'window_material'
const selected = ref<Material>('system')
export const windowMaterial = readonly(selected)
let forcedColors: MediaQueryList | undefined
let nativeUpdate = Promise.resolve()
let revision = 0

function applyWindowMaterial() {
  const root = document.documentElement
  const system = selected.value === 'system' && !forcedColors?.matches
  root.dataset.windowMaterial = forcedColors?.matches ? 'solid' : selected.value === 'solid' ? 'solid' : 'paper'
  root.style.removeProperty('--shell-wallpaper')
  if (!isTauriRuntime()) return

  const current = ++revision
  const dark = root.dataset.base === 'dark'
  nativeUpdate = nativeUpdate.then(async () => {
    if (current !== revision) return
    const backdrop = await invoke<string | null>('set_window_material', { system, dark })
    if (current !== revision || !system) return
    if (backdrop === 'mica') {
      root.dataset.windowMaterial = 'mica'
    } else if (backdrop) {
      root.style.setProperty('--shell-wallpaper', `url("data:image/jpeg;base64,${backdrop}")`)
      root.dataset.windowMaterial = 'wallpaper'
    }
  }).catch(() => {})
}

export async function initializeWindowMaterial() {
  const web = isWebRuntime()
  selected.value = web ? 'paper' : 'system'
  try {
    const value = await settingsApi.getSetting(key)
    const saved = WINDOW_MATERIALS.find(item => item.id === value)
    if (saved) selected.value = saved.id
  } catch {
    // Storage may be unavailable during startup.
  }
  forcedColors?.removeEventListener('change', applyWindowMaterial)
  forcedColors = window.matchMedia?.('(forced-colors: active)')
  forcedColors?.addEventListener('change', applyWindowMaterial)
  const root = document.documentElement
  root.removeEventListener('desko:theme-changed', applyWindowMaterial)
  root.addEventListener('desko:theme-changed', applyWindowMaterial)
  applyWindowMaterial()
}

export async function chooseWindowMaterial(material: Material) {
  selected.value = material
  applyWindowMaterial()
  await settingsApi.setSetting(key, material)
}
