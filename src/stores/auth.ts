import { defineStore } from 'pinia'
import { ref } from 'vue'
import { authApi as api, type ActiveQuotaTimers } from '../services/api/auth'
import type { AppState } from '../types'
import { isWebRuntime } from '../services/runtime'
import { prepareWebModules } from '../modules/runtime'

export const useAuthStore = defineStore('auth', () => {
  const appState = ref<AppState>('locked')
  const isInitialized = ref(false)
  const initFailed = ref(false)
  const checking = ref(false)

  const checkInitialized = async () => {
    if (checking.value) return
    checking.value = true
    try {
      isInitialized.value = await api.isInitialized()
      initFailed.value = false
      appState.value = isInitialized.value ? 'locked' : 'setup'
    } catch (e) {
      console.error('Failed to check initialization:', e)
      // 读取失败不能推断为首次使用，只有确认档案未初始化才显示创建口令页。
      appState.value = 'locked'
      initFailed.value = true
    } finally {
      checking.value = false
    }
  }

  /** onSetup 必须早于 appState 翻转：SetupPage 一旦随状态卸载，它发出的事件就没人接了 */
  const setupMasterPassword = async (password: string, onSetup?: () => void) => {
    await api.setupMasterPassword(password)
    isInitialized.value = true
    if (onSetup) onSetup()
    appState.value = 'unlocked'
  }

  const unlock = async (password: string, onUnlock?: () => void) => {
    await api.unlock(password)
    if (isWebRuntime()) {
      try {
        await prepareWebModules()
      } catch (error) {
        try { await api.lock() } catch { /* Keep the login page visible if initialization fails. */ }
        throw error
      }
    }
    if (onUnlock) onUnlock()
    appState.value = 'unlocked'
  }

  const resumeIdleLock = async (onUnlock: () => void) => {
    if (appState.value !== 'idle-locked') return
    const resumed = await api.resumeIdleLock()
    if (appState.value !== 'idle-locked') return
    if (resumed) onUnlock()
    appState.value = resumed ? 'unlocked' : 'locked'
  }

  const lock = async (timers?: ActiveQuotaTimers) => {
    await api.lock(timers)
    appState.value = 'locked'
  }

  return {
    appState,
    isInitialized,
    initFailed,
    checking,
    checkInitialized,
    setupMasterPassword,
    unlock,
    resumeIdleLock,
    lock,
  }
})
