<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { enabledModules } from '../../modules/state'
import { FIXED_TAB_LABELS, type ModuleId, type SettingsTabId } from '../../modules/registry'
import { isWebRuntime } from '../../services/runtime'
import { useToastStore } from '../../stores/toast'
import { matchesFields, searchTerms } from '../../utils/search'
import type { IconName } from '../../utils/icons'
import AppIcon from '../shared/AppIcon.vue'

const emit = defineEmits<{ close: []; settings: [tab: SettingsTabId]; reminders: [] }>()
const route = useRoute()
const router = useRouter()
const toast = useToastStore()
const panel = ref<HTMLElement | null>(null)
const query = ref('')
const active = ref(0)
const web = isWebRuntime()
const { trapFocus } = useDialogFocus(panel, { initialFocus: 'input' })
useEscapeClose(() => emit('close'))

type Destination = {
  title: string
  icon: IconName
  keywords?: string
} & ({ kind: '模块'; id: ModuleId } | { kind: '设置'; id: SettingsTabId } | { kind: '笔记'; id: 'reminders' })

const destinations = computed(() => {
  const items: Destination[] = []
  for (const m of enabledModules.value) {
    const alias = m.id === 'notes' ? '小记' : m.id === 'mfa' ? 'otp 双重验证' : ''
    items.push({ kind: '模块', id: m.id, title: m.title, icon: m.icon, keywords: alias + ' ' + m.brief })
  }
  if (!web && enabledModules.value.some(m => m.id === 'notes')) {
    items.push({ kind: '笔记', id: 'reminders', title: '待办提醒', icon: 'bell', keywords: '小记 任务' })
  }
  for (const id of Object.keys(FIXED_TAB_LABELS) as (keyof typeof FIXED_TAB_LABELS)[]) {
    if (web && id !== 'appearance' && id !== 'modules') continue
    items.push({ kind: '设置', id, title: FIXED_TAB_LABELS[id], icon: 'gear' })
  }
  for (const m of enabledModules.value) {
    if (!m.settings || (web && !['notes', 'fileshare', 'codex'].includes(m.id))) continue
    items.push({ kind: '设置', id: m.id, title: m.settings.label, icon: m.settings.icon })
  }
  return items
})

const results = computed(() => {
  const terms = searchTerms(query.value)
  if (!terms.length) return destinations.value
  return destinations.value.filter(item => matchesFields(terms, item.title, item.kind, item.id, item.keywords))
})
watch(results, () => { active.value = 0 })
watch([active, results], () => {
  panel.value?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' })
}, { flush: 'post' })

function open(item: Destination) {
  emit('close')
  if (item.kind === '设置') emit('settings', item.id)
  else if (item.kind === '笔记') emit('reminders')
  else void router.push({ name: item.id }).catch(() => toast.showToast('无法打开模块，请稍后重试', 'error'))
}

function navigate(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229 || !results.value.length) return
  if (event.key === 'Enter') {
    event.preventDefault()
    if (!event.repeat) open(results.value[active.value])
  } else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
    event.preventDefault()
    const count = results.value.length
    active.value = (active.value + (event.key === 'ArrowUp' ? -1 : 1) + count) % count
  }
}
</script>

<template>
  <div class="dialog-overlay quick-overlay" @click.self="emit('close')">
    <section ref="panel" class="dialog quick-nav" role="dialog" aria-label="快速前往" aria-modal="true" tabindex="-1" @keydown.tab="trapFocus">
      <header>
        <AppIcon name="search" :size="18" />
        <input v-model="query" role="combobox" aria-autocomplete="list" aria-expanded="true"
          aria-label="查找模块或设置" aria-controls="quick-results" autocomplete="off" spellcheck="false"
          :aria-activedescendant="results.length ? 'quick-item-' + active : undefined"
          placeholder="查找模块或设置" @keydown="navigate" />
        <button class="dialog-close" type="button" aria-label="关闭" @click="emit('close')"><AppIcon name="x" /></button>
      </header>
      <div id="quick-results" role="listbox" aria-label="可前往的位置">
        <div v-for="(item, i) in results" :id="'quick-item-' + i" :key="item.kind + item.id"
          role="option" :aria-selected="active === i" @mousedown.prevent @click="open(item)">
          <AppIcon :name="item.icon" />
          <span>{{ item.title }}</span>
          <small>{{ item.kind === '模块' && item.id === route.name ? '当前模块' : item.kind }}</small>
        </div>
      </div>
      <p v-if="!results.length" role="status">没有匹配项，试试模块名或设置名称</p>
      <footer><span>↑ ↓ 选择</span><span>Enter 前往</span><span>Esc 关闭</span></footer>
    </section>
  </div>
</template>

<style scoped>
.quick-overlay { align-items: flex-start; padding-top: min(14vh, 100px); }
.dialog.quick-nav { width: 480px; max-height: min(76dvh, 480px); background: var(--stage-bg); }
.quick-nav header, .quick-nav footer, .quick-nav [role="option"] { display: flex; align-items: center; gap: 12px; }
.quick-nav header { flex: none; padding: 10px 14px 10px 18px; border-bottom: 1px solid var(--border); color: var(--text-muted); }
.quick-nav input { min-width: 0; flex: 1; height: 34px; outline: none; border: none; background: transparent; color: var(--text); font: inherit; font-size: 16px; }
.quick-nav header:focus-within { border-color: var(--accent); color: var(--accent); }
.quick-nav [role="listbox"] { padding: 6px; overflow-y: auto; overscroll-behavior: contain; }
.quick-nav [role="option"] { cursor: pointer; padding: 0 12px; min-height: 40px; border-radius: var(--radius-md); font-size: var(--text-sm); color: var(--text); }
.quick-nav [role="option"]:hover { background: var(--hover); }
.quick-nav [aria-selected="true"] { background: var(--hover-chrome); box-shadow: inset 3px 0 var(--accent); }
.quick-nav [aria-selected="true"] > svg { color: var(--accent); }
.quick-nav small, .quick-nav footer { color: var(--text-muted); font-size: var(--text-xs); }
.quick-nav small { margin-inline-start: auto; }
.quick-nav footer { padding: 10px 18px; border-top: 1px solid var(--border); gap: 18px; }
.quick-nav p { padding: 20px 12px 36px; text-align: center; color: var(--text-muted); }
@media (max-width: 760px) {
  .quick-overlay { padding-top: max(12px, env(safe-area-inset-top)); }
  .quick-nav [role="option"] { min-height: 46px; }
  .quick-nav footer { display: none; }
}
</style>
