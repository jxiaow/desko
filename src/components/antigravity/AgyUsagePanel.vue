<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { agySessionKey, agyTotal, type AgyHistory } from '../../services/api/antigravity'
import type { CodexSessionUsageReport, CodexUsageBucket } from '../../services/api/codex'
import { formatTokenCount as compact, localDayKey, usageWindowFrom, type UsageRange } from '../../utils/codexUsage'
import { usagePosterData, type UsagePosterData } from '../../utils/codexUsagePoster'
import { buildDirectoryShortNames, shortEnvironmentLabel } from '../../utils/scopeDirectory'
import AppIcon from '../shared/AppIcon.vue'
import ScopePicker, { type ScopeDirectoryOption } from '../shared/ScopePicker.vue'
import CodexDailyUsageChart from '../codex/CodexDailyUsageChart.vue'
import CodexLoadingSkeleton from '../codex/CodexLoadingSkeleton.vue'
import CodexTodayUsageChart from '../codex/CodexTodayUsageChart.vue'
import CodexUsageShareDialog from '../codex/CodexUsageShareDialog.vue'

const props = defineProps<{ report?: AgyHistory; pending: boolean; failure: string; updatedAt: number; active: boolean }>()
const emit = defineEmits<{ retry: []; session: [key: string] }>()
const ranges: { value: UsageRange; label: string }[] = [
  { value: 'today', label: '今天' }, { value: 'week', label: '近 7 天' }, { value: 'month', label: '近 30 天' }, { value: 'all', label: '全部' },
]
const range = ref<UsageRange>('week')
const source = ref('')
const directory = ref('')
const openModel = ref('')
const poster = ref<UsagePosterData>()
const sources = computed(() => [...new Set(props.report?.usage.map(row => row.source) ?? [])])
const sessionMap = computed(() => new Map(props.report?.sessions.map(row => [agySessionKey(row.source, row.id), row])))
const clock = computed(() => new Date(props.updatedAt || Date.now()))
const environmentName = (env: string) => env === 'Windows' ? 'Windows 原生' : `WSL · ${env}`
const environmentUsage = computed(() => (props.report?.usage ?? []).filter(row => !source.value || row.source === source.value))
const environmentOptions = computed(() =>
  sources.value.map(value => {
    const label = environmentName(value)
    return { value, label, shortLabel: shortEnvironmentLabel(label) }
  }))
const directoryOptions = computed<ScopeDirectoryOption[]>(() => {
  const byScope = new Map<string, { env: string; dir: string; tokens: number }>()
  for (const row of environmentUsage.value) {
    const dir = sessionMap.value.get(agySessionKey(row.source, row.id))?.project ?? ''
    if (!dir) continue
    const mapKey = `${row.source}::${dir}`
    const existing = byScope.get(mapKey)
    if (existing) existing.tokens += agyTotal(row.tokens)
    else byScope.set(mapKey, { env: row.source, dir, tokens: agyTotal(row.tokens) })
  }
  const items = [...byScope.values()]
  const shortNames = buildDirectoryShortNames(items.map(item => item.dir))
  return items
    .sort((a, b) => b.tokens - a.tokens || a.dir.localeCompare(b.dir))
    .map(item => ({
      value: item.dir,
      name: shortNames.get(item.dir) || item.dir,
      path: item.dir,
      environment: item.env,
      envLabel: shortEnvironmentLabel(environmentName(item.env)),
      metric: compact(item.tokens),
    }))
})
const directories = computed(() => [...new Set(directoryOptions.value.map(item => item.value))])
const scopedUsage = computed(() => directory.value
  ? environmentUsage.value.filter(row => sessionMap.value.get(agySessionKey(row.source, row.id))?.project === directory.value)
  : environmentUsage.value)

function applyScope(payload: { environment: string; directory: string }) {
  source.value = payload.environment
  directory.value = payload.directory
}

function empty(key: string, label = key): CodexUsageBucket {
  return { key, label, inputTokens: 0, cachedInputTokens: 0, outputTokens: 0, totalTokens: 0, requestCount: 0, estimatedCostUsd: null }
}
const allDays = computed(() => summarize('all').report.byDay)
const visible = computed(() => summarize(range.value))
const totals = computed(() => visible.value.report.totals)
const details = computed(() => [...(visible.value.modelSessions.get(openModel.value)?.values() ?? [])].sort((a, b) => b.totalTokens - a.totalTokens))
const metric = computed(() => [
  { label: '总 Token', value: totals.value.totalTokens },
  { label: '净输入', value: totals.value.inputTokens - totals.value.cachedInputTokens },
  { label: '缓存读取', value: totals.value.cachedInputTokens },
  { label: '输出', value: totals.value.outputTokens },
  { label: '活跃会话', value: totals.value.sessionCount },
])
watch([source, directory, range], () => { openModel.value = ''; poster.value = undefined })
watch(() => props.active, active => { if (!active) poster.value = undefined })
watch(sources, values => { if (source.value && !values.includes(source.value)) { source.value = ''; directory.value = '' } })
watch(directories, paths => { if (directory.value && !paths.includes(directory.value)) directory.value = '' })

function summarize(window: UsageRange) {
  const start = usageWindowFrom(window, clock.value)
  const end = Math.floor(clock.value.getTime() / 1000)
  const days = new Map<string, CodexUsageBucket>()
  const hours = new Map<string, CodexUsageBucket>()
  const models = new Map<string, CodexUsageBucket>()
  const modelSessions = new Map<string, Map<string, CodexUsageBucket>>()
  const sessionKeys = new Set<string>()
  const total = empty('')
  function obtain(map: Map<string, CodexUsageBucket>, key: string, label = key) {
    const existing = map.get(key)
    if (existing) return existing
    const bucket = empty(key, label)
    map.set(key, bucket)
    return bucket
  }
  for (const row of scopedUsage.value) {
    if (row.at > end || (start !== null && row.at < start)) continue
    const key = agySessionKey(row.source, row.id)
    sessionKeys.add(key)
    const entries = modelSessions.get(row.model) ?? new Map()
    modelSessions.set(row.model, entries)
    const targets = [
      total, obtain(days, localDayKey(new Date(row.at * 1000))), obtain(models, row.model),
      obtain(entries, key, sessionMap.value.get(key)?.title || row.id),
    ]
    if (window === 'today' && start !== null) {
      const hour = start + Math.floor((row.at - start) / 3600) * 3600
      targets.push(obtain(hours, String(hour), new Date(hour * 1000).toTimeString().slice(0, 5)))
    }
    for (const bucket of targets) {
      bucket.inputTokens += row.tokens.fresh + row.tokens.cached
      bucket.cachedInputTokens += row.tokens.cached
      bucket.outputTokens += row.tokens.output
      bucket.totalTokens += agyTotal(row.tokens)
      bucket.requestCount += row.tokens.requests
    }
  }
  const report: CodexSessionUsageReport = {
    totals: { ...total, sessionCount: sessionKeys.size, fileCount: sessionKeys.size, cacheWriteInputTokens: 0, reasoningOutputTokens: 0 },
    byDay: [...days.values()].sort((a, b) => a.key.localeCompare(b.key)),
    byHour: [...hours.values()],
    byModel: [...models.values()].sort((a, b) => b.totalTokens - a.totalTokens || a.key.localeCompare(b.key)),
    modelSessions: {}, fromTimestamp: start, toTimestamp: end, scanMillis: 0,
  }
  return { report, modelSessions }
}
function share() {
  const data = usagePosterData(visible.value.report, range.value, clock.value.getTime(), allDays.value)
  const folder = directory.value.split(/[\\/]+/).filter(Boolean).pop()
  const period = [source.value && environmentName(source.value), folder, data.period].filter(Boolean).join(' · ')
  poster.value = { ...data, product: 'Antigravity', period, filename: data.filename.replace(/^Codex/, 'Antigravity') }
}
</script>

<template>
  <div class="usg-view agy-usage" :aria-busy="pending">
    <CodexLoadingSkeleton v-if="!report && !failure" variant="usage" />
    <div v-else-if="!report" class="empty-state module-empty-state">
      <div class="empty-icon"><AppIcon name="alert" :size="24" /></div>
      <div class="empty-title">读不到用量</div>
      <p class="empty-desc">{{ failure }}</p>
      <button class="action-btn" type="button" @click="emit('retry')">重试</button>
    </div>
    <template v-else>
      <p v-if="failure || report.errors.length" class="agy-usage-note" role="alert">{{ failure || report.errors.join(' · ') }}</p>
      <section class="agy-usage-summary" aria-label="用量汇总">
        <header class="agy-usage-controls">
          <ScopePicker
            v-if="environmentOptions.length || directoryOptions.length"
            :environment="source"
            :directory="directory"
            :environments="environmentOptions"
            :directories="directoryOptions"
            aria-label="用量筛选范围"
            @change="applyScope"
          />
          <nav class="usage-ranges seg" aria-label="统计窗口">
            <button v-for="option in ranges" :key="option.value" class="seg-btn" :class="{ on: range === option.value }"
              :aria-pressed="range === option.value" type="button" @click="range = option.value">{{ option.label }}</button>
          </nav>
          <button class="action-btn" type="button" :disabled="!totals.requestCount" @click="share"><AppIcon name="image" :size="13" />分享图片</button>
        </header>
        <dl class="agy-usage-metrics">
          <div v-for="item in metric" :key="item.label">
            <dt>{{ item.label }}</dt><dd :title="item.value.toLocaleString()">{{ compact(item.value) }}</dd>
          </div>
        </dl>
      </section>
      <section v-if="totals.requestCount" class="rcard agy-usage-trend">
        <header><h2>{{ range === 'all' ? '最近 30 天趋势' : 'Token 用量趋势' }}</h2><span>{{ totals.requestCount.toLocaleString() }} 次请求 · 本地会话记录</span></header>
        <CodexTodayUsageChart v-if="range === 'today'" :report="visible.report" :updated-at="clock.getTime()" />
        <CodexDailyUsageChart v-else :range="range" :buckets="visible.report.byDay" :updated-at="clock.getTime()" />
      </section>
      <div v-else class="empty-state module-empty-state compact-empty-state">
        <div class="empty-icon"><AppIcon name="clock" :size="24" /></div>
        <div class="empty-title">{{ report.usage.length ? '这段时间没有用量记录' : '还没有 AGY 用量记录' }}</div>
      </div>
      <section v-if="visible.report.byModel.length" class="rcard agy-models" aria-label="按模型用量明细">
        <h2>按模型</h2>
        <div v-for="model in visible.report.byModel" :key="model.key" class="agy-model">
          <button type="button" class="agy-model-row" :aria-expanded="openModel === model.key" @click="openModel = openModel === model.key ? '' : model.key">
            <span>{{ model.label }}</span><span>{{ model.requestCount.toLocaleString() }} 次</span><strong>{{ compact(model.totalTokens) }}</strong><AppIcon name="chevDown" :size="12" />
          </button>
          <div v-if="openModel === model.key" class="agy-model-sessions">
            <button v-for="session in details" :key="session.key" class="agy-model-row" type="button" @click="emit('session', session.key)">
              <span :title="session.label">{{ session.label }}</span>
              <span>{{ sessionMap.get(session.key)?.source === 'Windows' ? 'Windows' : `WSL · ${sessionMap.get(session.key)?.source ?? ''}` }}</span>
              <strong>{{ compact(session.totalTokens) }}</strong><AppIcon name="chevDown" :size="12" />
            </button>
          </div>
        </div>
      </section>
      <CodexUsageShareDialog v-if="active && poster" :data="poster" hide-cost @close="poster = undefined" />
    </template>
  </div>
</template>

<style scoped>
.agy-usage { display: flex; flex-direction: column; gap: 14px; }
.agy-usage-summary { padding: 14px 16px; border: 1px solid var(--accent-border); border-radius: var(--radius-lg); background: var(--hero-bg); }
.agy-usage-controls { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
.agy-usage-controls .action-btn { margin-inline-start: auto; display: inline-flex; align-items: center; gap: 5px; }
.agy-usage-metrics { display: flex; flex-wrap: wrap; gap: 12px 24px; margin: 16px 0 0; }
.agy-usage-metrics > div { flex: 1 0 115px; }
.agy-usage-metrics dt, .agy-usage-note { color: var(--text-secondary); font-size: var(--text-xs); }
.agy-usage-metrics dd { margin: 4px 0 0; font-family: var(--font-mono); font-size: var(--text-xl); font-weight: 600; }
.agy-usage-trend { padding: 14px 16px; min-width: 0; }
.agy-usage-trend header { display: flex; align-items: baseline; justify-content: space-between; flex-wrap: wrap; gap: 8px; margin-bottom: 12px; }
.agy-usage-trend header span { color: var(--text-muted); font-size: var(--text-xs); }
.agy-usage h2 { margin: 0; font-size: var(--text-base); }
.agy-models h2 { padding: 10px 16px; }
.agy-model-row { display: grid; width: 100%; grid-template-columns: minmax(0, 1fr) auto auto 12px; gap: 8px 12px; align-items: center; padding: 9px 16px;
  border: 0; border-top: 1px solid var(--border); color: var(--text); text-align: start; font: inherit; background: transparent; cursor: pointer; }
.agy-model-row:hover { background: var(--hover-bg); }
.agy-model-row span:first-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.agy-model-row span:nth-child(2) { color: var(--text-secondary); font-size: var(--text-xs); }
.agy-model-row strong { font-family: var(--font-mono); }
.agy-model-sessions { background: var(--surface-2); }
.agy-model-sessions .agy-model-row { padding-inline-start: 24px; }
.agy-model-row[aria-expanded="true"] > svg { transform: rotate(180deg); }
.agy-model-sessions svg { transform: rotate(-90deg); }
</style>
