<script setup lang="ts">
import { agyQuotaSettings, type AgyQuotaBucket } from '../../services/api/antigravity'
import CodexQuotaResetTime from '../codex/CodexQuotaResetTime.vue'

defineProps<{
  buckets: AgyQuotaBucket[]
  now: number
  pending?: boolean
  error?: string
  compact?: boolean
  hero?: boolean
}>()

const label = (bucket: AgyQuotaBucket) => bucket.window === '5h' ? '5 小时额度'
  : bucket.window === 'weekly' ? '7 天额度' : bucket.name ?? bucket.id
const value = (bucket: AgyQuotaBucket) => Math.round(bucket.remaining * 100)
const resetTime = (bucket: AgyQuotaBucket) => bucket.resetTime ? Date.parse(bucket.resetTime) / 1000 : null
const unit = (bucket: AgyQuotaBucket) => bucket.window === '5h' ? 'clock' : bucket.window === 'weekly' ? 'date' : undefined
</script>

<template>
  <div class="acc-quota" :class="{ 'quota-compact': compact, 'quota-hero': hero, 'quota-details': !compact && !hero }">
    <template v-if="buckets.length">
      <div v-if="error && !compact" class="quota-error-line"><span class="bad" :title="error">刷新失败 · 保留上次数据</span></div>
      <div class="quota-windows">
        <div v-for="bucket in buckets" :key="bucket.id" class="q" :class="{
          low: bucket.remaining * 100 <= agyQuotaSettings.threshold,
          mid: bucket.remaining > .2 && bucket.remaining <= .4,
          depleted: bucket.remaining === 0,
          'hourly-window': bucket.window === '5h',
          'weekly-window': bucket.window === 'weekly',
          'weekly-column': compact && bucket.window === 'weekly',
        }" :title="compact ? error : undefined">
          <div class="q-top">
            <span class="q-tag" :title="label(bucket)">{{ label(bucket) }}</span>
            <span v-if="compact" class="q-short-label" aria-hidden="true">{{ bucket.window === '5h' ? '5H' : '7D' }}</span>
            <CodexQuotaResetTime v-if="hero" :timestamp="resetTime(bucket)" :now="now" :unit="unit(bucket)" :full="bucket.remaining === 1" inline />
            <span class="q-num">{{ value(bucket) }}<small>%</small></span>
          </div>
          <span class="q-bar" role="meter" :aria-label="`${label(bucket)}剩余`" :aria-valuenow="value(bucket)" aria-valuemin="0" aria-valuemax="100">
            <i :style="{ width: `${value(bucket)}%` }"></i>
          </span>
          <div v-if="!hero" class="q-meta">
            <CodexQuotaResetTime :timestamp="resetTime(bucket)" :now="now" :compact="compact" :unit="unit(bucket)" :full="bucket.remaining === 1" />
          </div>
        </div>
      </div>
    </template>
    <div v-else class="quota-empty" :class="{ bad: error }" :title="error">
      {{ pending ? '正在读取额度…' : error ? '配额获取失败' : '暂无配额' }}
    </div>
  </div>
</template>

<style scoped src="../shared/account-quota.css"></style>

<style scoped>
.quota-empty { color: var(--text-muted); font-size: var(--text-xs); }
.quota-empty.bad, .quota-error-line .bad { color: var(--warning); }
.quota-details .quota-windows {
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 132px), 1fr));
  gap: 8px 12px;
}
.quota-details .q-meta :deep(.q-when) {
  width: 100%;
  white-space: normal;
  overflow-wrap: anywhere;
}
.quota-details .q-meta :deep(.q-reset-relative) { display: block; }
</style>
