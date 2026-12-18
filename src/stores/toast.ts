import { defineStore } from 'pinia'
import { ref } from 'vue'

export type ToastType = 'success' | 'error' | 'info'

export interface ToastAction {
  label: string
  onClick: () => void
}

export interface ToastOptions {
  durationMs?: number
  action?: ToastAction
}

export interface Toast {
  show: boolean
  message: string
  type: ToastType
  action?: ToastAction
}

export const useToastStore = defineStore('toast', () => {
  const toast = ref<Toast>({ show: false, message: '', type: 'success' })
  let toastTimer: ReturnType<typeof setTimeout> | null = null

  /* 成功/提示一眼读完即走；失败原因要留够读完一句的时间 */
  const DWELL_MS: Record<ToastType, number> = { success: 800, info: 800, error: 2400 }

  const hideToast = () => {
    if (toastTimer) {
      clearTimeout(toastTimer)
      toastTimer = null
    }
    toast.value = { ...toast.value, show: false, action: undefined }
  }

  const showToast = (message: string, type: ToastType = 'success', options?: ToastOptions) => {
    if (toastTimer) clearTimeout(toastTimer)
    toast.value = { show: true, message, type, action: options?.action }
    const dwell = options?.durationMs ?? (options?.action ? 5000 : DWELL_MS[type])
    toastTimer = setTimeout(() => {
      toast.value.show = false
      toast.value.action = undefined
    }, dwell)
  }

  return { toast, showToast, hideToast }
})
