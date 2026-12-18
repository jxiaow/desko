<script setup lang="ts">
import AppIcon from './AppIcon.vue'

const ICONS = { success: 'check', error: 'alert', info: 'info' } as const

import { useToastStore, type Toast } from '../../stores/toast'

defineProps<{
  toast: Toast
}>()

const toastStore = useToastStore()

function runAction(action: NonNullable<Toast['action']>) {
  action.onClick()
  toastStore.hideToast()
}
</script>

<template>
  <Transition name="toast">
    <div v-if="toast.show" class="toast" :class="toast.type" role="status" aria-live="polite">
      <div class="toast-badge">
        <AppIcon class="toast-icon" :name="ICONS[toast.type]" :size="12" />
      </div>
      <span class="toast-message">{{ toast.message }}</span>
      <button v-if="toast.action" type="button" class="toast-action" @click="runAction(toast.action)">
        {{ toast.action.label }}
      </button>
    </div>
  </Transition>
</template>

<style scoped>
.toast {
  position: absolute;
  right: 16px;
  bottom: 16px;
  display: flex;
  align-items: center;
  gap: 8px;
  max-width: min(400px, calc(100vw - 32px));
  padding: 9px 14px 9px 10px;
  border-radius: var(--radius-lg);
  border: 1px solid var(--border-hi);
  background: var(--toast-bg);
  color: var(--toast-fg);
  box-shadow: var(--shadow-pop);
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
  z-index: 2000;
}
.toast.success .toast-badge {
  color: var(--toast-ok);
  background: color-mix(in srgb, var(--toast-ok) 14%, transparent);
}
.toast.error .toast-badge {
  color: var(--toast-err);
  background: color-mix(in srgb, var(--toast-err) 14%, transparent);
}
.toast.info .toast-badge {
  color: var(--toast-info);
  background: color-mix(in srgb, var(--toast-info) 14%, transparent);
}
@media (max-width: 760px) {
  .web-runtime:has(.web-tabbar) .toast {
    bottom: calc(70px + env(safe-area-inset-bottom));
  }
}
.toast-badge {
  display: grid;
  flex: none;
  width: 20px;
  height: 20px;
  border-radius: var(--radius-pill);
  place-items: center;
}

.toast-icon {
  flex: none;
}

.toast-message {
  min-width: 0;
  max-height: min(216px, calc(100dvh - 88px));
  overflow-y: auto;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
  color: inherit;
  letter-spacing: -0.01em;
}
.toast-action {
  flex: none;
  margin-left: 4px;
  padding: 3px 9px;
  border-radius: 6px;
  border: 1px solid color-mix(in srgb, var(--accent) 40%, transparent);
  background: color-mix(in srgb, var(--accent) 14%, transparent);
  color: var(--accent);
  font: 600 var(--text-xs) var(--font-ui);
  cursor: pointer;
  transition: background-color 140ms ease;
}
.toast-action:hover {
  background: color-mix(in srgb, var(--accent) 24%, transparent);
}

.toast-enter-active,
.toast-leave-active {
  transition: opacity 0.18s cubic-bezier(0.16, 1, 0.3, 1), translate 0.18s cubic-bezier(0.16, 1, 0.3, 1);
}

.toast-enter-from,
.toast-leave-to {
  opacity: 0;
  translate: 0 6px;
}
@media (prefers-reduced-motion: reduce) {
  .toast-enter-active, .toast-leave-active { transition: none; }
  .toast-enter-from, .toast-leave-to { translate: none; }
}
</style>
