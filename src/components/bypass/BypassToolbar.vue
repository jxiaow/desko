<script setup lang="ts">
import AppIcon from '../shared/AppIcon.vue'
import type { ProbeJob } from './useBypassProbe'

defineProps<{
  input: string
  busy: boolean
  saving: boolean
  activeProbe: ProbeJob | null
  seconds: number
}>()
const emit = defineEmits<{
  'update:input': [value: string]
  probe: []; cancel: []
}>()
const probeLabel = (kind: ProbeJob['kind']) => ({ probe: '正在探测', row: '正在重新探测', edit: '正在探测修改后的目标', revalidate: '正在检查' })[kind]
</script>

<template>
  <section class="panel bp-probe" aria-label="目标探测">
    <form class="page-bar" aria-describedby="bypass-probe-hint" @submit.prevent="emit('probe')">
      <label class="probe-box">
        <input
          :value="input"
          type="text"
          spellcheck="false"
          placeholder="输入域名、URL、IPv4 或网段（Enter 开始探测）"
          aria-label="待探测目标"
          :disabled="busy"
          @input="emit('update:input', ($event.target as HTMLInputElement).value)"
        />
      </label>
      <button class="btn-primary" type="submit" :disabled="busy || !input.trim()">
        {{ activeProbe?.kind === 'probe' ? '正在探测' : saving ? '正在保存' : '开始探测' }}
      </button>
    </form>
    <div v-if="activeProbe" class="bp-probe-progress">
      <AppIcon name="refresh" :size="14" class="probe-working" />
      <span class="probe-progress-text" role="status">
        {{ activeProbe.cancelling ? '正在取消探测' : probeLabel(activeProbe.kind) }}
        <span class="mono probe-progress-target" :title="activeProbe.target">{{ activeProbe.target }}</span>
      </span>
      <span class="probe-elapsed">{{ seconds }} 秒</span>
      <button class="action-btn" type="button" :disabled="activeProbe.cancelling" @click="emit('cancel')">
        <AppIcon name="x" :size="13" />{{ activeProbe.cancelling ? '正在取消' : '取消探测' }}
      </button>
    </div>
    <slot />
    <p id="bypass-probe-hint" class="probe-help">探测不修改系统配置。支持内网主机名和 IPv4；URL 可指定端口，暂不支持 IPv6。</p>
  </section>
</template>

<style scoped>
.bp-probe { display: flex; flex-direction: column; gap: 12px; padding: 14px 16px; }
.bp-probe .page-bar {
  display: flex;
  align-items: center;
  min-height: 34px;
  margin: 0;
  padding: 0;
  gap: 10px;
  width: 100%;
  background: none;
}
.probe-box { flex: 1; min-width: 0; }
.probe-box input {
  width: 100%;
  height: 32px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--input-bg);
  color: var(--text-1);
  font: 400 var(--text-sm)/1.5 var(--font-ui);
  transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
}
.probe-box input::placeholder { color: var(--text-muted); opacity: 1; }
.probe-box input:focus { border-color: var(--accent); box-shadow: var(--focus-ring); }
.bp-probe .btn-primary {
  height: 32px;
  flex-shrink: 0;
  white-space: nowrap;
  font-size: var(--text-sm);
  border-radius: var(--radius-sm);
  padding: 0 16px;
}
.probe-help { position: absolute; width: 1px; height: 1px; margin: 0; overflow: hidden; clip-path: inset(50%); }
.bp-probe-progress { display: flex; align-items: center; gap: var(--space-2); min-height: 28px; color: var(--text-brand); }
.probe-progress-text { flex: 1; min-width: 0; display: flex; align-items: baseline; gap: var(--space-2); font-size: var(--text-xs); }
.probe-progress-target { color: var(--text-secondary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.probe-elapsed { flex-shrink: 0; font-size: var(--text-xs); color: var(--text-muted); font-variant-numeric: tabular-nums; }
.bp-probe-progress .action-btn { flex-shrink: 0; }
.probe-working { flex-shrink: 0; animation: probe-turn 1.5s linear infinite; }
@keyframes probe-turn { to { transform: rotate(360deg); } }
@media (prefers-reduced-motion: reduce) { .probe-working { animation: none; } }
@media (max-width: 620px) {
  .probe-progress-text { flex-wrap: wrap; gap: 2px; }
  .probe-progress-target { flex-basis: 100%; }
}
</style>
