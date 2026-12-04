<script setup lang="ts">
import AppearanceSettings from './AppearanceSettings.vue'
import './settings-dialog.css'
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import { useToastStore } from '../../stores/toast'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { useDialogFocus } from '../../composables/useDialogFocus'
import AppIcon from '../shared/AppIcon.vue'
import NotesSettings from '../../modules/settings/NotesSettings.vue'
import { WEB_MODULE_IDS, moduleFlags } from '../../modules/state'
import { moduleById, type SettingsTabId } from '../../modules/registry'
import { toggleModule } from '../../modules/runtime'
import { fsRefresh } from '../../services/fileshareSettings'
const FileshareSettings = defineAsyncComponent(() => import('../../modules/settings/FileshareSettings.vue'))
const CodexSettings = defineAsyncComponent(() => import('../../modules/settings/CodexSettings.vue'))

const props = defineProps<{ initialTab?: SettingsTabId }>()
const emit = defineEmits<{ close: []; lock: []; openChangeNoteKey: [mode: 'unlock' | 'change'] }>()
const toast = useToastStore()
const tabs = [
  { id: 'appearance', label: '外观' },
  { id: 'notes', label: '笔记' },
  { id: 'modules', label: '模块' },
  { id: 'fileshare', label: '局域网传输' },
  { id: 'codex', label: 'Codex' },
] as const
const resolveTab = (id?: SettingsTabId) => tabs.find(item => item.id === id)?.id ?? 'appearance'
const tab = ref(resolveTab(props.initialTab))
const body = ref<HTMLElement | null>(null)
const tabLabel = computed(() => tabs.find(item => item.id === tab.value)?.label)
watch(() => props.initialTab, value => { tab.value = resolveTab(value) })
watch(tab, value => {
  if (body.value) body.value.scrollTop = 0
  if (value === 'fileshare' && moduleFlags.fileshare) void fsRefresh()
}, { immediate: true })
const saving = ref(false)
useEscapeClose(() => emit('close'))
const panel = ref<HTMLElement | null>(null)
const { trapFocus } = useDialogFocus(panel, { initialFocus: '.web-setting-tabs [aria-pressed="true"]' })

async function changeModule(id: typeof WEB_MODULE_IDS[number], event: Event) {
  if (saving.value) return
  saving.value = true
  try { await toggleModule(id, (event.target as HTMLInputElement).checked) }
  catch (e) { toast.showToast(String(e), 'error') }
  finally { saving.value = false }
}
</script>

<template>
  <div class="dialog-overlay settings-overlay" @click.self="emit('close')">
    <section ref="panel" class="dialog modal wide web-settings settings-surface" role="dialog" aria-modal="true" aria-label="浏览器设置" tabindex="-1" @keydown.tab="trapFocus">
      <header class="dialog-header settings-head modal-head">
        <h3><span class="web-settings-mobile-title">浏览器设置</span><span class="web-settings-pane-title">{{ tabLabel }}</span></h3>
        <button class="dialog-close modal-close" type="button" aria-label="关闭" @click="emit('close')"><AppIcon name="x" :size="16" /></button>
      </header>
      <nav class="settings-nav web-setting-tabs" aria-label="浏览器设置分类">
        <h2 class="web-settings-nav-title">设置</h2>
        <div class="nav-group-label web-settings-nav-title">通用</div>
        <button v-for="item in tabs" :key="item.id" class="nav-tab web-setting-tab" :class="{ on: tab === item.id }" type="button" :aria-pressed="tab === item.id" @click="tab = item.id">{{ item.label }}</button>
      </nav>
      <div ref="body" class="modal-body">
        <template v-if="tab === 'notes'">
          <NotesSettings @open-change-note-key="emit('openChangeNoteKey', $event)" />
        </template>
        <div v-else-if="tab === 'modules'" class="group-content">
          <div v-for="id in WEB_MODULE_IDS" :key="id" class="setting-item">
            <div class="setting-info">
              <span class="setting-name">{{ moduleById(id).title }}</span>
              <span class="setting-desc">{{ moduleById(id).desc }}</span>
            </div>
            <label class="switch" :class="{ off: saving }">
              <input type="checkbox" role="switch" :aria-label="moduleById(id).title" :checked="moduleFlags[id]" :disabled="saving" @change="changeModule(id, $event)" />
              <span class="switch-slider"></span>
            </label>
          </div>
        </div>
        <template v-else-if="tab === 'fileshare'"><FileshareSettings v-if="moduleFlags.fileshare" /><p v-else class="web-access-note">请先在模块页开启局域网传输。</p></template>
        <template v-else-if="tab === 'codex'"><CodexSettings v-if="moduleFlags.codex" /><p v-else class="web-access-note">请先在模块页开启 Codex。</p></template>
        <AppearanceSettings v-else />
      </div>
      <footer class="dialog-footer modal-foot">
        <button class="btn btn-danger-soft" type="button" @click="emit('lock')">退出浏览器访问</button>
        <button class="btn btn-primary" type="button" @click="emit('close')">完成</button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.web-settings {
  display: grid;
  grid-template-columns: 184px minmax(0, 1fr);
  grid-template-rows: auto minmax(0, 1fr) auto;
  grid-template-areas: 'nav header' 'nav body' 'nav footer';
}
.web-settings .settings-head { grid-area: header; }
.web-settings .modal-body { grid-area: body; min-width: 0; }
.web-settings .modal-foot { grid-area: footer; }
.web-setting-tabs { grid-area: nav; min-width: 0; }
.web-settings-mobile-title { display: none; }
.web-access-note { margin: 0; color: var(--text-3); }
@media (max-width: 760px) {
  .settings-overlay > .modal.wide.web-settings {
    width: 100%;
    height: 100%;
    border: none;
    border-radius: 0;
    box-shadow: none;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto auto minmax(0, 1fr) auto;
    grid-template-areas: 'header' 'nav' 'body' 'footer';
  }
  .web-settings .settings-head { padding-top: env(safe-area-inset-top); }
  .web-settings .modal-foot { justify-content: space-between; padding-bottom: max(16px, env(safe-area-inset-bottom)); }
  .web-settings-mobile-title { display: inline; }
  .web-settings-pane-title, .web-setting-tabs .web-settings-nav-title { display: none; }
  .web-setting-tabs {
    display: flex;
    align-items: center;
    gap: 6px;
    overflow-x: auto;
    padding: 8px max(14px, env(safe-area-inset-right)) 8px max(14px, env(safe-area-inset-left));
    border-right: 0;
    border-bottom: 1px solid var(--border);
    background: var(--stage-bg);
  }
  .web-setting-tabs .web-setting-tab {
    width: auto;
    min-height: 28px;
    flex-shrink: 0;
    padding: 0 11px;
    border-radius: 5px;
    background: var(--chip-bg);
    font-size: 11px;
    -webkit-tap-highlight-color: transparent;
  }
  .web-setting-tabs .web-setting-tab.on { background: var(--accent-soft); color: var(--accent); box-shadow: none; font-weight: 500; }
  .web-setting-tabs .web-setting-tab.on::before { display: none; }
}
</style>
