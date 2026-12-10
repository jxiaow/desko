import { isWebRuntime } from '../services/runtime'
import { onMounted, onUnmounted, watch } from 'vue'
import { useAuthStore } from '../stores/auth'
import { useToastStore } from '../stores/toast'
import { settingsApi as api } from '../services/api/settings'

export interface LockRequest {
  forced?: boolean
  resetDrafts?: boolean
  allowResume?: boolean
}

export function useAutoLock(
  doLock: (request?: LockRequest) => Promise<void>,
  evictExpiredPasswords: () => void,
) {
  const authStore = useAuthStore()
  const toastStore = useToastStore()
  const webRuntime = isWebRuntime()
  const isLocked = () => authStore.appState === 'locked' || authStore.appState === 'idle-locked'

  let active = true
  let autoLockInterval: ReturnType<typeof setInterval> | null = null
  let unlistenTray: (() => void) | null = null
  let lastActivityTime = Date.now()

  const updateActivity = () => {
    lastActivityTime = Date.now()
  }

  watch(() => authStore.appState, (state) => {
    if (state === 'unlocked') updateActivity()
  }, { flush: 'sync' })

  const activityEvents = ['mousemove', 'pointerdown', 'keydown', 'click', 'scroll']

  onMounted(async () => {
    if (!webRuntime) {
      const { listen } = await import('@tauri-apps/api/event')
      unlistenTray = await listen<LockRequest>('tray-lock', (event) => {
        if (active) void doLock(event.payload ?? {})
      })
      if (!active) { unlistenTray(); return }
    }

    const checkAutoLock = async () => {
      if (authStore.appState !== 'unlocked') return
      evictExpiredPasswords()
      try {
        const timeoutMinutes = Number(await api.getSetting('auto_lock_timeout'))
        const timedOut = () => active && authStore.appState === 'unlocked'
          && timeoutMinutes > 0 && Date.now() - lastActivityTime >= timeoutMinutes * 60_000
        if (!timedOut()) return
        const allowResume = !webRuntime && await api.getSetting('idle_lock_passwordless') === 'true'
        if (!timedOut()) return
        await doLock(allowResume ? { forced: true, allowResume: true } : { forced: true })
        if (active && isLocked()) {
          toastStore.showToast(webRuntime ? '浏览器访问已自动退出' : '已自动锁定', 'info')
        }
      } catch (e: any) {
        if (active && authStore.appState === 'unlocked') toastStore.showToast('自动锁定失败：' + (e.message ?? e), 'error')
      }
    }

    for (const event of activityEvents) document.addEventListener(event, updateActivity, true)

    autoLockInterval = setInterval(checkAutoLock, 30000)
  })

  onUnmounted(() => {
    active = false
    if (autoLockInterval) clearInterval(autoLockInterval)
    if (unlistenTray) unlistenTray()
    for (const event of activityEvents) document.removeEventListener(event, updateActivity, true)
  })
}
