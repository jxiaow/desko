<script setup lang="ts">
import { computed } from 'vue'
import { size } from '../../services/api/disk'
import CleanupMotion from './CleanupMotion.vue'

export interface CleanupStatus {
  total: number
  processed: number
  kind: string
  bytes: number
  result?: { skipped: number; change?: number }
}
const props = defineProps<{
  status: CleanupStatus
  message: string
  failures: { path: string; reason: string }[]
  retryable: boolean
}>()
defineEmits<{ back: []; retry: []; scan: [] }>()
const result = computed(() => props.status.result)
const fraction = computed(() => props.status.processed / props.status.total)
const gained = computed(() => result.value?.change)
</script>
<template>
  <div class="stage" :class="{ done: result, warning: result?.skipped }">
    <div class="center">
      <CleanupMotion :fraction="fraction" :done="!!result" :warning="!!result?.skipped" />
      <div
        v-if="!result"
        class="readout"
        role="progressbar"
        aria-label="清理进度"
        :aria-valuenow="status.processed"
        :aria-valuemax="status.total"
        aria-valuemin="0"
      >
        <strong>{{ Math.floor(fraction * 100) }}%</strong>
        {{ status.processed.toLocaleString() }} / {{ status.total.toLocaleString() }} 个文件
      </div>
      <div v-else class="readout">
        <svg
          viewBox="0 0 48 48"
          width="44"
          height="44"
          fill="none"
          stroke="currentColor"
          stroke-width="4"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <path :d="result.skipped ? 'M24 8v22m0 8v1' : 'M6 24l12 12L42 11'" />
        </svg>
        <strong>{{ gained == null ? size(status.bytes) : size(Math.abs(gained)) }}</strong>
        {{ gained == null ? '已删除文件大小' : gained < 0 ? '可用空间减少' : '可用空间增加' }}
      </div>
    </div>
    <template v-if="!result">
      <h2>
        {{
          status.processed === status.total
            ? '正在核对磁盘容量'
            : status.kind
              ? '正在清理' + status.kind
              : '正在检查所选文件'
        }}
      </h2>
      <span>已清理 {{ size(status.bytes) }}</span>
    </template>
    <div v-else class="report" role="status">
      <h2>{{ result.skipped ? '有 ' + result.skipped + ' 个文件未删除' : '清理完成' }}</h2>
      <p>{{ message }}</p>
      <div v-if="failures.length" class="reasons">
        <div v-for="item in failures" :key="item.path">
          <span>{{ item.path }}</span><b>{{ item.reason }}</b>
        </div>
      </div>
      <div class="buttons">
        <button class="btn-secondary" @click="$emit('back')">返回列表</button>
        <button v-if="retryable" class="btn-primary" @click="$emit('retry')">重试失败项</button>
        <button v-else class="btn-primary" @click="$emit('scan')">重新扫描</button>
      </div>
    </div>
  </div>
</template>
<style scoped>
.stage {
  --tone: #529dff;
  text-align: center;
  color: var(--text-secondary);
  padding: clamp(0px, 2vh, 24px) 0 20px;
  min-height: 100%;
  background: radial-gradient(
    ellipse at 50% 38%,
    color-mix(in srgb, var(--tone) 13%, transparent),
    transparent 66%
  );
  animation: appear 0.28s ease-out;
}
.stage.done {
  --tone: #26bc99;
}
.stage.warning {
  --tone: var(--warning);
  padding-top: 0;
}
.center {
  height: clamp(266px, 50vh, 440px);
  display: grid;
  place-items: center;
  position: relative;
}
.stage.warning .center {
  height: clamp(260px, 44vh, 360px);
}
.readout {
  position: relative;
  display: grid;
  justify-items: center;
  font-size: 13px;
}
strong {
  font-size: clamp(38px, 7vh, 56px);
  color: var(--text);
  line-height: 1.4;
}
.done strong {
  font-size: clamp(24px, 4vh, 36px);
}
svg {
  color: var(--tone);
}
path {
  stroke-dasharray: 80;
  animation: tick 0.5s ease-out;
}
h2 {
  font-size: 22px;
  color: var(--text);
  margin: -5px 0 10px;
  position: relative;
  overflow-wrap: anywhere;
}
.report {
  animation: appear 0.3s ease-out;
  max-width: 680px;
  margin: auto;
}
p {
  line-height: 1.8;
  margin: 8px;
}
.reasons {
  max-height: min(14vh, 132px);
  overflow: auto;
  font-size: var(--text-xs);
  text-align: left;
}
.reasons div {
  padding: 6px 12px;
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  justify-content: space-between;
}
.reasons span {
  overflow-wrap: anywhere;
  user-select: text;
}
.reasons b {
  color: var(--warning);
}
.buttons {
  display: flex;
  justify-content: center;
  gap: 12px;
  margin-top: 18px;
}
.buttons button {
  border-radius: 22px;
  padding: 9px 22px;
}
@keyframes appear {
  from {
    opacity: 0;
    transform: translateY(6px);
  }
}
@keyframes tick {
  from {
    stroke-dashoffset: 80;
  }
}
@media (prefers-reduced-motion: reduce) {
  .stage,
  .report,
  path {
    animation: none;
  }
}
</style>
