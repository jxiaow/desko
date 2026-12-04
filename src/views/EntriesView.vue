<script setup lang="ts">
import { storeToRefs } from 'pinia'
import { useEntriesStore } from '../stores/entries'
import { usePasswordStore } from '../stores/password'
import { useBatch } from '../composables/useBatch'
import type { Entry } from '../types'
import EntriesModule from '../components/entries/EntriesModule.vue'
import EntryFormDialog from '../components/entries/EntryFormDialog.vue'
import AppIcon from '../components/shared/AppIcon.vue'
import DetailDialog from '../components/entries/DetailDialog.vue'
import { ref, computed, nextTick, onMounted, onBeforeUnmount, watch } from 'vue'
import { useToastStore } from '../stores/toast'
import { useConfirmStore } from '../stores/confirm'
import { openExternal } from '../utils/openExternal'
import { usePageActive } from '../composables/usePageActive'

defineOptions({ name: 'entries' })
const pageActive = usePageActive()

const entriesStore = useEntriesStore()
const toastStore = useToastStore()
const passwordStore = usePasswordStore()
const { entries, searchKeyword, activeTab, tabs, loading, loadError, filteredEntries } = storeToRefs(entriesStore)
const { visiblePasswords, passwordCache } = storeToRefs(passwordStore)
const { togglePassword } = passwordStore
const { fetchEntries } = entriesStore


const {
  isBatchMode, hasSelection, selectedIds, hiddenSelected,
  toggleSelect, selectAll, deselectAll, togglePick, exitBatch, doBatchDelete
} = useBatch()

const showForm = ref(false)
const editor = ref<InstanceType<typeof EntryFormDialog> | null>(null)
const formBusy = ref(false)
const draftName = ref('')
let entryTrigger: HTMLElement | null = null
let formTrigger: HTMLElement | null = null
const rememberEntryTrigger = (focused: Element | null) => {
  if (focused instanceof HTMLElement && !focused.closest('.entries-detail-pane')) entryTrigger = focused
}
const restoreEntryTrigger = () => {
  const trigger = entryTrigger
  entryTrigger = null
  void nextTick(() => trigger?.focus({ preventScroll: true }))
}
const formEntry = ref<Entry | null>(null)
const detailId = ref<string | null>(null)
const previewDismissed = ref(false)
const detailEntry = computed(() => {
  if (detailId.value) return entries.value.find(entry => entry.id === detailId.value) ?? null
  return !previewDismissed.value && !isBatchMode.value ? filteredEntries.value[0] ?? null : null
})

const narrowScreen = window.matchMedia('(max-width: 760px)')
const narrow = ref(narrowScreen.matches)
const syncNarrowScreen = () => { narrow.value = narrowScreen.matches }
onMounted(() => narrowScreen.addEventListener('change', syncNarrowScreen))
onBeforeUnmount(() => narrowScreen.removeEventListener('change', syncNarrowScreen))

const visibleDetailId = computed(() => {
  if (!pageActive.value || showForm.value || (narrow.value && (!detailId.value || isBatchMode.value))) return null
  return detailEntry.value?.id ?? null
})
watch(visibleDetailId, (id, previousId) => {
  if (previousId) delete visiblePasswords.value[previousId]
  if (id) void passwordStore.primePassword(id)
}, { immediate: true })
watch([activeTab, searchKeyword], () => {
  if (showForm.value) return
  previewDismissed.value = false
  if (detailId.value && !filteredEntries.value.some(entry => entry.id === detailId.value)) detailId.value = null
})

/* Escape 退批量：弹窗/确认框开着时不归批量管，让位给它们的 useEscapeClose */
const confirmStore = useConfirmStore()
const onEscape = (e: KeyboardEvent) => {
  if (!pageActive.value) return
  if (e.key !== 'Escape' || e.defaultPrevented) return
  if (showForm.value || confirmStore.confirmDialog.show) return
  if (isBatchMode.value) exitBatch()
}
onMounted(() => window.addEventListener('keydown', onEscape))
onBeforeUnmount(() => window.removeEventListener('keydown', onEscape))

function leaveForm(action: (trigger: Element | null) => void) {
  if (formBusy.value) return
  const trigger = document.activeElement
  if (showForm.value && editor.value?.dirty) {
    confirmStore.showConfirm('放弃未保存的修改？', '当前收藏的未保存修改将丢失。', () => action(trigger), '放弃修改')
    return
  }
  action(trigger)
}

const openAdd = () => {
  if (showForm.value && !formEntry.value) return
  leaveForm(trigger => {
    formTrigger = trigger instanceof HTMLElement ? trigger : null
    if (isBatchMode.value) exitBatch()
    draftName.value = ''
    formEntry.value = null
    showForm.value = true
  })
}

const openDetail = (entry: Entry) => leaveForm(trigger => {
  rememberEntryTrigger(trigger)
  hideDetailPassword()
  showForm.value = false
  detailId.value = entry.id
})

const openEdit = (entry: Entry) => leaveForm(trigger => {
  rememberEntryTrigger(trigger)
  hideDetailPassword()
  detailId.value = entry.id
  formEntry.value = entry
  showForm.value = true
})

const hideDetailPassword = () => {
  if (detailEntry.value) delete visiblePasswords.value[detailEntry.value.id]
}

const closeDetail = () => {
  hideDetailPassword()
  previewDismissed.value = true
  detailId.value = null
  restoreEntryTrigger()
}
const closeForm = () => leaveForm(() => {
  showForm.value = false
  if (!formEntry.value) void nextTick(() => formTrigger?.focus({ preventScroll: true }))
})

const evictPassword = (id: string) => {
  delete passwordCache.value[id]
  delete visiblePasswords.value[id]
}

const onFormSaved = async (id: string) => {
  evictPassword(id)
  showForm.value = false
  detailId.value = id
  await fetchEntries((msg) => toastStore.showToast(msg, 'error'))
}

const doDelete = (entry: Entry, after?: () => void) => {
  const { showConfirm } = useConfirmStore()
  showConfirm('删除条目', `「${entry.name}」的账号与密码将一并删除。`, async () => {
    try {
      await entriesStore.deleteEntry(entry.id)
      toastStore.showToast('已删除')
      after?.()
    } catch (e: any) {
      toastStore.showToast(e.message || '删除失败', 'error')
    }
  })
}

const categoryNames = computed(() => tabs.value.filter(t => t.id !== 'all').map(t => t.name))

const openUrl = async (url: string) => {
  try {
    await openExternal(url)
  } catch {
    toastStore.showToast('无法打开浏览器', 'error')
  }
}

const duplicateEntry = async (entry: Entry) => {
  try {
    let password = passwordCache.value[entry.id]?.value
    if (!password) {
      password = await passwordStore.getPassword(entry.id)
      passwordCache.value[entry.id] = { value: password, ts: Date.now() }
    }
    await entriesStore.createEntry({
      name: `${entry.name} 副本`,
      url: entry.url || undefined,
      username: entry.username || undefined,
      password,
      notes: entry.notes || undefined,
      category: entry.category || undefined,
    })
    toastStore.showToast('已创建副本')
  } catch (e: any) {
    toastStore.showToast(e.message || '复制失败', 'error')
  }
}
</script>

<template>
  <EntriesModule
    :search-keyword="searchKeyword"
    :tabs="tabs"
    :active-tab="activeTab"
    :loading="loading"
    :load-error="loadError"
    :filtered-entries="filteredEntries"
    :is-batch-mode="isBatchMode"
    :has-selection="hasSelection"
    :selected-ids="selectedIds"
    :hidden-selected="hiddenSelected"
    :selected-entry-id="detailEntry?.id"
    :detail-open="showForm || (!isBatchMode && !!detailId && !!detailEntry)"
    :new-draft="showForm && !formEntry"
    :new-draft-label="draftName"
    :form-busy="formBusy"
    @update:search-keyword="searchKeyword = $event"
    @update:active-tab="activeTab = $event"
    @open-add="openAdd"
    @toggle-pick="togglePick"
    @exit-batch="exitBatch"
    @select-all="selectAll"
    @deselect-all="deselectAll"
    @batch-delete="doBatchDelete"
    @open-detail="openDetail"
    @toggle-select="toggleSelect"
    @retry-load="fetchEntries((msg) => toastStore.showToast(msg, 'error'))"
  >

  <EntryFormDialog
    v-if="showForm"
    ref="editor"
    :key="formEntry?.id ?? 'new'"
    :categories="categoryNames"
    :entry="formEntry"
    @close="closeForm"
    @busy="formBusy = $event"
    @draft="draftName = $event"
    @saved="onFormSaved"
  />

  <DetailDialog
    v-else-if="detailEntry"
    :key="detailEntry.id"
    :entry="detailEntry"
    :preview="!detailId"
    :visible-passwords="visiblePasswords"
    :password-cache="passwordCache"
    @close="closeDetail"
    @edit="openEdit"
    @delete="doDelete($event, closeDetail)"
    @duplicate="duplicateEntry"
    @toggle-password="togglePassword"
    @open-url="openUrl"
  />
  <div v-else class="entries-empty-detail">
    <AppIcon name="navEntries" :size="22" />
    <h2>未选择条目</h2>
    <p>选择左侧的收藏查看详情。</p>
  </div>
  </EntriesModule>
</template>

<style scoped>
.entries-empty-detail { display: flex; flex: 1; flex-direction: column; align-items: center; justify-content: center; gap: 8px; color: var(--text-muted); }
.entries-empty-detail h2, .entries-empty-detail p { margin: 0; font-size: var(--text-base); }
.entries-empty-detail h2 { color: var(--text); }
</style>
