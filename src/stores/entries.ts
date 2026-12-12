import { matchesFields, searchTerms } from '../utils/search'
import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import { entriesApi as api } from '../services/api/entries'
import type { Entry, CreateEntryInput, UpdateEntryInput, Tab } from '../types'

export const useEntriesStore = defineStore('entries', () => {
  const entries = ref<Entry[]>([])
  const loading = ref(false)
  /** 最近一次 fetchEntries 的失败原因；null 表示成功或未尝试。
   *  视图层用它把"加载失败"和"真的没数据"区分开——之前两者共用空态，
   *  解密或网络故障时用户会以为列表被清空了。 */
  const loadError = ref<string | null>(null)
  const searchKeyword = ref('')
  const activeTab = ref('all')

  const categories = computed(() => {
    const map: Record<string, number> = Object.create(null)
    entries.value.forEach(e => {
      const cat = e.category || '未分类'
      map[cat] = (map[cat] || 0) + 1
    })
    return map
  })

  const tabs = computed<Tab[]>(() => {
    const result: Tab[] = [{ id: 'all', name: '全部', count: entries.value.length }]
    for (const [cat, count] of Object.entries(categories.value)) {
      result.push({ id: cat, name: cat, count })
    }
    return result
  })

  const filteredEntries = computed(() => {
    let list = entries.value
    if (activeTab.value !== 'all') {
      list = list.filter(e => (e.category || '未分类') === activeTab.value)
    }
    const terms = searchTerms(searchKeyword.value)
    if (!terms.length) return list
    return list.filter(e => matchesFields(terms,
      e.name, e.url, e.username, e.category || '未分类', e.notes,
      ...(e.paths ?? []).flatMap(path => [path.label, path.path, path.notes]),
    ))
  })

  let request = 0
  let session = 0
  const clearSession = () => {
    request++
    session++
    entries.value = []
    loading.value = false
    loadError.value = null
    searchKeyword.value = ''
    activeTab.value = 'all'
  }

  const fetchEntries = async (onError?: (msg: string) => void) => {
    const current = ++request
    loading.value = true
    try {
      const rows = await api.listEntriesWithPaths()
      if (current !== request) return
      entries.value = rows
      loadError.value = null
      if (!entries.value.length) {
        searchKeyword.value = ''
        activeTab.value = 'all'
      }
    } catch (e: any) {
      if (current !== request) return
      console.error('Failed to fetch entries:', e)
      loadError.value = e?.message || '加载数据失败'
      if (onError) {
        onError(e.message || '加载数据失败')
      }
    } finally {
      if (current === request) loading.value = false
    }
  }

  const createEntry = async (input: CreateEntryInput) => {
    const current = session
    await api.createEntry(input)
    if (current === session) await fetchEntries()
  }

  const updateEntry = async (id: string, input: UpdateEntryInput) => {
    const current = session
    await api.updateEntry(id, input)
    if (current === session) await fetchEntries()
  }

  const deleteEntry = async (id: string) => {
    const current = session
    await api.deleteEntry(id)
    if (current === session) await fetchEntries()
  }

  const getPassword = async (id: string): Promise<string> => {
    return await api.getPassword(id)
  }

  return {
    entries,
    loading,
    loadError,
    searchKeyword,
    activeTab,
    tabs,
    filteredEntries,
    clearSession,
    fetchEntries,
    createEntry,
    updateEntry,
    deleteEntry,
    getPassword,
  }
})
