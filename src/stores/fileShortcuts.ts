import { matchesFields, searchTerms } from '../utils/search'
import { defineStore } from 'pinia'
import { ref, computed, watch } from 'vue'
import { fileShortcutsApi as api } from '../services/api/fileShortcuts'
import type { FileShortcut } from '../types'

export const useFileShortcutsStore = defineStore('fileShortcuts', () => {
  const shortcuts = ref<FileShortcut[]>([])
  const loading = ref(false)
  /** 上一次 fetchShortcuts 的失败原因；视图层据此把"加载失败"和"空列表"分开 */
  const loadError = ref<string | null>(null)
  const searchKeyword = ref('')

  watch(() => shortcuts.value.length, count => {
    if (!count) searchKeyword.value = ''
  })

  const filteredShortcuts = computed(() => {
    const terms = searchTerms(searchKeyword.value)
    if (!terms.length) return shortcuts.value
    return shortcuts.value.filter(s => matchesFields(terms, s.name, s.path, s.notes))
  })

  let session = 0
  let request = 0
  const clearSession = () => {
    session++
    request++
    shortcuts.value = []
    loading.value = false
    loadError.value = null
    searchKeyword.value = ''
  }

  const fetchShortcuts = async () => {
    const current = ++request
    loading.value = true
    try {
      const rows = await api.listFileShortcuts()
      if (current !== request) return
      shortcuts.value = rows
      loadError.value = null
    } catch (e: any) {
      if (current !== request) return
      console.error('Failed to fetch file shortcuts:', e)
      loadError.value = e?.message || '加载快捷方式失败'
    } finally {
      if (current === request) loading.value = false
    }
  }

  const addShortcut = async (name: string, path: string, shortcutType: 'file' | 'folder', notes?: string) => {
    const current = session
    const created = await api.createFileShortcut({ name, path, shortcut_type: shortcutType, ...(notes !== undefined && { notes }) })
    if (current === session) shortcuts.value.unshift(created)
    return created
  }

  const updateShortcut = async (id: string, name: string, path: string, shortcutType: 'file' | 'folder', notes?: string) => {
    const changes = { name, path, shortcut_type: shortcutType, ...(notes !== undefined && { notes }) }
    const current = session
    await api.updateFileShortcut(id, changes)
    if (current !== session) return
    const idx = shortcuts.value.findIndex(s => s.id === id)
    if (idx !== -1) {
      shortcuts.value[idx] = { ...shortcuts.value[idx], ...changes }
    }
  }

  const removeShortcut = async (id: string) => {
    const current = session
    await api.deleteFileShortcut(id)
    if (current !== session) return
    shortcuts.value = shortcuts.value.filter(s => s.id !== id)
  }

  return {
    shortcuts,
    loading,
    loadError,
    searchKeyword,
    filteredShortcuts,
    clearSession,
    fetchShortcuts,
    addShortcut,
    updateShortcut,
    removeShortcut,
  }
})
