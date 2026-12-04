import { defineStore } from 'pinia'
import { ref, computed, watch } from 'vue'
import { fileShortcutsApi as api } from '../services/api/fileShortcuts'
import type { FileShortcut } from '../types'

const shortcuts = ref<FileShortcut[]>([])
const loading = ref(false)
/** 上一次 fetchShortcuts 的失败原因；视图层据此把"加载失败"和"空列表"分开 */
const loadError = ref<string | null>(null)
const searchKeyword = ref('')

export const useFileShortcutsStore = defineStore('fileShortcuts', () => {
  watch(() => shortcuts.value.length, count => {
    if (!count) searchKeyword.value = ''
  })

  const filteredShortcuts = computed(() => {
    if (!searchKeyword.value) return shortcuts.value
    const kw = searchKeyword.value.toLowerCase()
    return shortcuts.value.filter(s =>
      s.name.toLowerCase().includes(kw) || s.path.toLowerCase().includes(kw)
    )
  })

  const fetchShortcuts = async () => {
    loading.value = true
    try {
      shortcuts.value = await api.listFileShortcuts()
      loadError.value = null
    } catch (e: any) {
      console.error('Failed to fetch file shortcuts:', e)
      loadError.value = e?.message || '加载快捷方式失败'
    } finally {
      loading.value = false
    }
  }

  const addShortcut = async (name: string, path: string, shortcutType: 'file' | 'folder', notes?: string) => {
    const created = await api.createFileShortcut({ name, path, shortcut_type: shortcutType, ...(notes !== undefined && { notes }) })
    shortcuts.value.unshift(created)
    return created
  }

  const updateShortcut = async (id: string, name: string, path: string, shortcutType: 'file' | 'folder', notes?: string) => {
    const changes = { name, path, shortcut_type: shortcutType, ...(notes !== undefined && { notes }) }
    await api.updateFileShortcut(id, changes)
    const idx = shortcuts.value.findIndex(s => s.id === id)
    if (idx !== -1) {
      shortcuts.value[idx] = { ...shortcuts.value[idx], ...changes }
    }
  }

  const removeShortcut = async (id: string) => {
    await api.deleteFileShortcut(id)
    shortcuts.value = shortcuts.value.filter(s => s.id !== id)
  }

  return {
    shortcuts,
    loading,
    loadError,
    searchKeyword,
    filteredShortcuts,
    fetchShortcuts,
    addShortcut,
    updateShortcut,
    removeShortcut,
  }
})
