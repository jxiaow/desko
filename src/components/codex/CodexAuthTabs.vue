<script setup lang="ts">
defineProps<{
  mode: 'oauth' | 'device' | 'apikey' | 'import'
  reauth?: boolean
  busy: boolean
}>()
const emit = defineEmits<{ change: [mode: 'oauth' | 'device' | 'apikey' | 'import'] }>()
const methods = [
  { id: 'oauth', label: '浏览器登录' },
  { id: 'device', label: '设备码' },
  { id: 'apikey', label: 'API Key' },
  { id: 'import', label: '导入凭据' },
] as const
</script>

<template>
  <div class="auth-tabs modal-tabs" role="tablist" :aria-label="reauth ? '重新登录方式' : '账号添加方式'">
    <template v-for="(method, index) in methods" :key="method.id">
      <button v-if="!reauth || index < 2" :id="`codex-auth-${method.id}`"
        type="button" role="tab"
        :aria-selected="mode === method.id" :aria-controls="method.id === 'import' ? 'codex-import-panel' : 'codex-auth-content'"
        :disabled="busy" @click="emit('change', method.id)">{{ method.label }}</button>
    </template>
  </div>
</template>

<style scoped>
.auth-tabs {
  display: flex;
  flex-shrink: 0;
  gap: clamp(8px, 3vw, 18px);
  padding-inline: 20px;
  border-bottom: 1px solid var(--border);
  overflow-x: auto;
}
.auth-tabs button {
  height: 36px;
  padding: 0;
  flex-shrink: 0;
  border: 0;
  border-bottom: 2px solid transparent;
  background: transparent;
  color: var(--text-secondary);
  font: inherit;
  font-size: 13px;
  white-space: nowrap;
  cursor: pointer;
}
.auth-tabs [aria-selected="true"] { border-bottom-color: var(--accent); color: var(--accent); font-weight: 600; }
.auth-tabs button:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
.auth-tabs button:disabled { opacity: .55; cursor: wait; }
</style>
