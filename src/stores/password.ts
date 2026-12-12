import { defineStore } from 'pinia'
import { ref } from 'vue'
import { useEntriesStore } from './entries'
import { useToastStore } from './toast'

const PASSWORD_CACHE_TTL = 2 * 60 * 1000

export const usePasswordStore = defineStore('password', () => {
  const entriesStore = useEntriesStore()
  const toastStore = useToastStore()
  const visiblePasswords = ref<Record<string, boolean>>({})
  const passwordCache = ref<Record<string, { value: string; ts: number }>>({})
  const pending = new Map<string, Promise<string | undefined>>()

  // 预热、显示、复制共用一次解密。删除或锁定撤销请求的所有权，旧响应不能写回新会话。
  const getPassword = (id: string): Promise<string | undefined> => {
    const cached = passwordCache.value[id]
    if (cached && Date.now() - cached.ts <= PASSWORD_CACHE_TTL) return Promise.resolve(cached.value)
    const existing = pending.get(id)
    if (existing) return existing
    delete passwordCache.value[id]
    delete visiblePasswords.value[id]
    const request = entriesStore.getPassword(id).then(value => {
      if (pending.get(id) !== request) return
      passwordCache.value[id] = { value, ts: Date.now() }
      return value
    }, error => {
      if (pending.get(id) === request) throw error
      return undefined
    }).finally(() => {
      if (pending.get(id) === request) pending.delete(id)
    })
    pending.set(id, request)
    return request
  }

  const togglePassword = async (id: string) => {
    if (visiblePasswords.value[id]) {
      visiblePasswords.value[id] = false
      return
    }
    try {
      const value = await getPassword(id)
      if (value !== undefined && passwordCache.value[id]?.value === value) visiblePasswords.value[id] = true
    } catch {
      toastStore.showToast('获取密码失败', 'error')
    }
  }

  const getPasswordDisplay = (id: string) => passwordCache.value[id]?.value || '••••••••'

  const primePassword = async (id: string) => {
    try { await getPassword(id) } catch { /* 预热失败时详情不显示密码行 */ }
  }

  const evictPasswords = (ids: string[]) => {
    for (const id of ids) {
      pending.delete(id)
      delete passwordCache.value[id]
      delete visiblePasswords.value[id]
    }
  }

  const evictExpiredPasswords = () => {
    const now = Date.now()
    evictPasswords(Object.keys(passwordCache.value).filter(id => now - passwordCache.value[id].ts > PASSWORD_CACHE_TTL))
  }

  const clearSensitiveState = () => {
    pending.clear()
    visiblePasswords.value = {}
    passwordCache.value = {}
  }

  return {
    visiblePasswords, passwordCache, togglePassword, primePassword,
    getPasswordDisplay, getPassword, evictExpiredPasswords, evictPasswords, clearSensitiveState,
  }
})
