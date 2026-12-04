<script setup lang="ts">
import AppIcon from './AppIcon.vue'

const ICONS = { success: 'check', error: 'alert', info: 'info' } as const

defineProps<{
  toast: { show: boolean; message: string; type: 'success' | 'error' | 'info' }
}>()
</script>

<template>
  <Transition name="toast">
    <div v-if="toast.show" class="toast" :class="toast.type">
      <div class="toast-badge">
        <AppIcon class="toast-icon" :name="ICONS[toast.type]" :size="12" />
      </div>
      <span class="toast-message">{{ toast.message }}</span>
    </div>
  </Transition>
</template>

<style scoped>
.toast {
  position: absolute;
  right: 16px;
  bottom: 16px;
  display: flex;
  align-items: flex-start;
  gap: 6px;
  max-width: min(400px, calc(100vw - 32px));
  padding: 8px 14px;
  border-radius: 8px;
  background: var(--text-1);
  color: var(--stage-bg);
  font-size: 12px;
  font-weight: 500;
  z-index: 2000;
}
@media (max-width: 760px) {
  .web-runtime:has(.web-tabbar) .toast {
    bottom: calc(70px + env(safe-area-inset-bottom));
  }
}
.toast-badge {
  display: grid;
  flex: none;
  width: 18px;
  height: 18px;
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
