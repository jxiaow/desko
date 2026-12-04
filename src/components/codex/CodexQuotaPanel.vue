<script setup lang="ts">
import { computed } from 'vue'
import type { CodexAccount } from '../../services/api/codex'
import { codexAdditionalQuotaWindows, codexCredits, codexQuotaWindows, type CodexQuotaWindow } from '../../utils/codexQuota'
import CodexQuotaResetTime from './CodexQuotaResetTime.vue'

const props = defineProps<{ account: CodexAccount; compact?: boolean; hero?: boolean; now?: number }>()
const primaryWindows = computed(() => codexQuotaWindows(props.account))
const windows = computed(() => props.compact
  ? primaryWindows.value.filter(window => isFiveHour(window) || isWeek(window))
  : [...primaryWindows.value, ...codexAdditionalQuotaWindows(props.account)])
const hasDetailsOnly = computed(() => props.compact && !windows.value.length &&
  (primaryWindows.value.length > 0 || !!credits.value || codexAdditionalQuotaWindows(props.account).length > 0))
const credits = computed(() => codexCredits(props.account))
const isFiveHour = (window: CodexQuotaWindow) => window.id === 'hourly' && window.label === '5 小时额度'
const isWeek = (window: CodexQuotaWindow) => window.label === '周额度' && !window.id.startsWith('additional:')
const primaryWeek = computed(() => !windows.value.some(window => window.id === 'weekly'))
const resetUnit = (window: CodexQuotaWindow) => isFiveHour(window) ? 'clock' : isWeek(window) ? 'date' : undefined
const currentTime = computed(() => props.now ?? Date.now())
const pending = computed(() => props.account.authorization_status?.trim().toLowerCase() === 'pending')
const error = computed(() => props.account.quota_error?.message?.trim())
const resetCredits = computed(() => props.account.quota?.reset_credits_available ?? 0)
const formatNumber = (value: number) => value.toLocaleString('zh-CN', { maximumFractionDigits: 2 })
</script>

<template>
  <div class="acc-quota" :class="{ 'quota-compact': compact, 'quota-hero': hero }">
    <template v-if="!pending && (windows.length || (!compact && credits))">
      <div v-if="error && !compact" class="quota-error-line">
        <span class="bad" :title="error">刷新失败 · 保留上次数据</span>
      </div>
      <div class="quota-windows">
        <div v-for="window in windows" :key="window.id" class="q" :data-window="window.id" :class="{
          low: window.percentage <= 20,
          depleted: window.percentage === 0,
          mid: window.percentage > 20 && window.percentage <= 40,
          blocked: window.blockedBy,
          additional: window.id.startsWith('additional:'),
          'hourly-window': isFiveHour(window),
          'weekly-window': isWeek(window),
          'weekly-column': window.id === 'weekly' || (isWeek(window) && primaryWeek),
        }" :title="compact ? (error || window.blockedBy && `${window.blockedBy}用尽，暂不可用` || undefined) : undefined">
          <div class="q-top">
            <span class="q-tag" :title="window.label">{{ hero && isWeek(window) ? '7 天额度' : window.label }}</span>
            <span v-if="compact && (isFiveHour(window) || isWeek(window))" class="q-short-label" aria-hidden="true">{{ isFiveHour(window) ? '5H' : '7D' }}</span>
            <CodexQuotaResetTime v-if="hero" :reset-credits="window.id === windows[0]?.id ? resetCredits : 0" :timestamp="window.resetTime" :now="currentTime" :unit="resetUnit(window)" :full="isFiveHour(window) && window.percentage === 100" inline />
            <span v-if="hero && window.id === windows[0]?.id && resetCredits > 0" class="reset-credits">可重置 {{ resetCredits }} 次</span>
            <span class="q-num">{{ window.percentage }}<small>%</small></span>
          </div>
          <span class="q-bar" role="meter" :aria-label="`${window.label}剩余`" aria-valuemin="0" aria-valuemax="100" :aria-valuenow="window.percentage"><i :style="{ width: `${window.percentage}%` }"></i></span>
          <div v-if="!hero" class="q-meta">
            <CodexQuotaResetTime :reset-credits="window.id === windows[0]?.id ? resetCredits : 0" :timestamp="window.resetTime" :now="currentTime" :compact="compact" :unit="resetUnit(window)" :full="isFiveHour(window) && window.percentage === 100" />
            <span v-if="!compact && window.id === windows[0]?.id && resetCredits > 0" class="reset-credits">可重置 {{ resetCredits }} 次</span>
          </div>
          <span v-if="!compact && window.blockedBy" class="bad">{{ window.blockedBy }}用尽，暂不可用</span>
        </div>
        <div v-if="!compact && credits && (!hero || !primaryWindows.length) && (!windows.length || credits.percentage !== null || credits.monthly)" class="q credits" :class="{ 'no-progress': credits.percentage === null }" data-window="credits">
          <div class="q-top"><span class="q-tag">{{ credits.monthly ? '本月 Credits' : 'Credits 余额' }}</span><span v-if="credits.percentage !== null" class="q-num">{{ credits.percentage }}<small>%</small></span></div>
          <span v-if="credits.percentage !== null" class="q-bar" role="meter" aria-label="Credits 剩余" aria-valuemin="0" aria-valuemax="100" :aria-valuenow="credits.percentage"><i :style="{ width: `${credits.percentage}%` }"></i></span>
          <div class="credit-details"><span class="credit-number">{{ credits.unlimited ? '不限额' : credits.remaining !== null ? formatNumber(credits.remaining) : '—' }}</span><span v-if="credits.total !== null" class="credit-total"> / 总额度 {{ formatNumber(credits.total) }}</span></div>
          <div v-if="credits.monthly || (!windows.length && resetCredits > 0)" class="q-meta">
            <span v-if="!windows.length && resetCredits > 0" class="reset-credits">可重置 {{ resetCredits }} 次</span>
            <CodexQuotaResetTime v-if="credits.monthly" :timestamp="credits.resetTime" :now="currentTime" :compact="compact" />
          </div>
        </div>
      </div>
    </template>
    <div v-else class="quota-empty">
      <span class="q-when" :class="{ bad: error }" :title="error || undefined">{{ error ? '配额获取失败' : pending ? '授权后获取额度' : hasDetailsOnly ? '查看仪表' : account.auth_mode === 'apikey' ? '按供应商计费' : '暂无配额' }}</span>
      <span v-if="!error && account.auth_mode === 'apikey'" class="quota-explanation">此服务未提供额度数据</span>
    </div>
  </div>
</template>

<style scoped>
.acc-quota {
  min-width: 0;
  padding-top: 10px;
  border-top: 1px solid var(--border-subtle, var(--border));
}
.quota-error-line { display: flex; align-items: center; gap: 6px; font-size: var(--text-xs); line-height: 1.4; margin-bottom: 6px; }
.quota-windows {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
  gap: 12px 28px;
}
.q {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
  color: var(--text-secondary);
  font-size: var(--text-xs);
}
.q-top { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; min-width: 0; }
.q-tag { min-width: 0; font-weight: 500; line-height: 1.35; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.q-num { flex-shrink: 0; color: var(--text); font-size: var(--text-sm); font-weight: 600; line-height: 1.2; font-variant-numeric: tabular-nums; }
.q-num small { margin-left: 1px; color: var(--text-muted); font-size: var(--text-xs); font-weight: 400; }
.q-bar { display: block; width: 100%; height: 4px; border-radius: 999px; background: var(--track-bg); overflow: hidden; }
.q-bar i { display: block; height: 100%; background: var(--accent); border-radius: inherit; transition: width .25s ease; }
.q:is(.mid, .low) .q-bar i { background: var(--warn); }
.q.depleted .q-bar i { background: var(--danger); }
.q-when, .credit-total { color: var(--text-muted); font-size: 12px; line-height: 1.4; }
.q-when { overflow-wrap: anywhere; }
.q-meta { display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 8px; min-width: 0; font-size: 12px; color: var(--text-muted); }
.reset-credits { color: var(--text-brand); font-weight: 500; white-space: nowrap; }
.bad { color: var(--warning); font-size: 12px; }
.quota-empty {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px 10px;
}
.quota-explanation { color: var(--text-muted); font-size: var(--text-xs); line-height: 1.4; }
.credit-details { min-width: 0; font-size: var(--text-xs); }
.credit-number { color: var(--text); font-size: var(--text-sm); font-weight: 600; font-variant-numeric: tabular-nums; }
.quota-compact { padding: 0; border: 0; display: grid; grid-template-columns: subgrid; }
.quota-compact > * { grid-column: 1 / -1; }
.quota-compact .quota-windows { grid-template-columns: subgrid; row-gap: 4px; align-items: start; }
.quota-compact .q.weekly-column { grid-column: 2; }
.quota-compact .q { gap: 1px; }
.quota-compact .q-top { gap: 4px; }
.quota-compact .q-tag, .quota-compact .q-meta { font-size: 11px; line-height: 1.2; }
.quota-compact .q-num { font-family: var(--font-mono); font-size: 12px; }
.quota-compact .q-bar { height: 2px; }
.quota-hero { container: codex-hero-quota / inline-size; }
.quota-hero .weekly-window .q-bar i { background: var(--accent); opacity: .55; }
.quota-hero .q-top .q-when { min-width: 0; margin-inline-end: auto; font: 10.5px "Cascadia Code", "JetBrains Mono", Consolas, var(--font-ui); }
.quota-hero .q-top { gap: 3px 5px; display: grid; grid-template-columns: auto minmax(0, 1fr) auto; }
.quota-hero .q-num { grid-column: 3; grid-row: 1; justify-self: end; }
.quota-hero .reset-credits { grid-column: 2; font-size: 11px; }
.quota-hero .hourly-window:not(.low, .mid) .q-bar i { background: var(--ok); }
.quota-hero .q-top :deep(.q-when) { white-space: normal; overflow-wrap: normal; }
@container codex-hero-quota (min-width: 285px) {
  .quota-hero .q-top:has(.reset-credits) { grid-template-columns: auto auto 1fr auto; }
  .quota-hero .q-top .reset-credits { grid-column: 3; grid-row: 1; }
  .quota-hero .q-top:has(.reset-credits) .q-num { grid-column: 4; }
}
.quota-hero .q:is(.hourly-window, .weekly-window) .q-tag { flex-shrink: 0; }
.quota-compact .q-meta { display: block; }
.quota-compact .q-meta :deep(.q-when) { font: 10.5px/1.3 "Cascadia Code", "JetBrains Mono", Consolas, var(--font-ui); }
.quota-compact .hourly-window .q-num { color: var(--ok); }
.q-num small { color: inherit; }
.quota-compact .hourly-window:is(.mid, .low) .q-num { color: var(--warn); }
.quota-compact .hourly-window.depleted .q-num { color: var(--danger); }
.quota-compact .q:is(.hourly-window, .weekly-window) .q-tag,
.quota-compact .q:is(.hourly-window, .weekly-window) .q-bar {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
}
.q-short-label { display: none; }
@media (max-width: 760px) {
  :global(.app-root.web-runtime .quota-compact) { display: block; }
  :global(.app-root.web-runtime .quota-compact .quota-windows) { grid-template-columns: auto minmax(0, 1fr); column-gap: 8px; }
  :global(.app-root.web-runtime .quota-compact .q-short-label) { display: inline; }
  :global(.app-root.web-runtime .quota-compact .hourly-window .q-num) {
    position: absolute;
    inset: 12px 14px auto auto;
    font-size: 15px;
    font-weight: 700;
  }
  :global(.app-root.web-runtime .quota-compact .q:is(.hourly-window, .weekly-window)) {
    flex-direction: row;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 3px 5px;
  }
  :global(.app-root.web-runtime .quota-compact .q-bar) { order: 1; }
  :global(.app-root.web-runtime .quota-compact .q-reset-at) { white-space: nowrap; }
}
</style>
