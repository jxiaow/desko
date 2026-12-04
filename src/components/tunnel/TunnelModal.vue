<script setup lang="ts">
import { ref } from 'vue'
import AppIcon from '../shared/AppIcon.vue'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { useEscapeClose } from '../../composables/useEscapeClose'

const props = defineProps<{
  title: string
  form?: boolean
  busy?: boolean
  initialFocus?: string
  panelClass?: string
}>()
const emit = defineEmits<{ close: []; submit: [] }>()
const panel = ref<HTMLElement | null>(null)
const { trapFocus } = useDialogFocus(panel, { initialFocus: props.initialFocus })

function close() {
  if (!props.busy) emit('close')
}

useEscapeClose(close)
</script>

<template>
  <div class="dialog-overlay tunnel-overlay" @click.self="close">
    <component :is="form ? 'form' : 'section'" ref="panel" class="modal" :class="panelClass"
      role="dialog" aria-modal="true" :aria-label="title" :aria-busy="busy" tabindex="-1"
      @submit.prevent="emit('submit')" @keydown.tab="trapFocus">
      <header class="modal-head dialog-header">
        <h3 :title="title">{{ title }}</h3>
        <button class="modal-close dialog-close" type="button" aria-label="关闭" title="关闭 (Esc)" :disabled="busy" @click="close">
          <AppIcon name="x" :size="16" />
        </button>
      </header>
      <div class="modal-body dialog-body"><slot /></div>
      <footer class="modal-foot dialog-footer"><slot name="footer" /></footer>
    </component>
  </div>
</template>

<style scoped>
.tunnel-overlay { background: rgb(0 0 0 / 56%); }
.modal { background: var(--stage-bg); border-color: var(--border-hi); }
.modal-head { height: 48px; }
.modal-head h3 { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.modal-close { flex: none; }
.modal-body { flex: 1; min-height: 0; overflow-y: auto; padding: 18px 20px; gap: 14px; }
.modal-body > :slotted(*) { flex-shrink: 0; }
.modal :deep(button:focus-visible) { outline: 2px solid var(--accent); outline-offset: -2px; }
.modal-foot > :slotted(button) { min-height: 0; white-space: nowrap; }
@media (max-width: 760px) {
  .modal { width: 100%; height: 100%; max-width: none; max-height: none; border: 0; border-radius: 0; }
}
</style>
