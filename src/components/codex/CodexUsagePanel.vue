<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import type { CodexUsageBucket } from '../../services/api/codex'
import { loadUsage, usageBusy, usageDirectory, usageEnvironment, usageEnvironmentOptions, usageError, usageHistoryEmpty, usageRange, usageReport as rawUsageReport, usageReportRange, scopedUsageReport as usageReport, usageUpdatedAt } from '../../services/codexState'
import { formatTokenCount as compact, formatUsageCost, formatUsageCostDetail, localDayKey } from '../../utils/codexUsage'
import { buildDirectoryShortNames, shortEnvironmentLabel } from '../../utils/scopeDirectory'
import { writeClipboardText } from '../../utils/clipboard'
import { useToastStore } from '../../stores/toast'
import { errText } from '../../services/api/backup'
import AppIcon from '../shared/AppIcon.vue'
import ScopePicker, { type ScopeDirectoryOption } from '../shared/ScopePicker.vue'
import CodexUsageNotes from './CodexUsageNotes.vue'
import CodexLoadingSkeleton from './CodexLoadingSkeleton.vue'
import CodexDailyUsageChart from './CodexDailyUsageChart.vue'
import CodexTodayUsageChart from './CodexTodayUsageChart.vue'
import { usePageAutoRefresh } from '../../composables/usePageAutoRefresh'
import { useCopyFeedback } from '../../composables/useCopyFeedback'
import { useEscapeClose } from '../../composables/useEscapeClose'

const emit = defineEmits<{ openSession: [sessionId: string] }>()
const toast = useToastStore()
const { copied, showCopied } = useCopyFeedback()
async function copySessionId(id: string) {
  try {
    await writeClipboardText(id)
    showCopied(id)
    toast.showToast('会话 ID 已复制')
  } catch (error) { toast.showToast(errText(error), 'error') }
}

onMounted(() => {
  scheduleDayRefresh()
})

let dayTimer: ReturnType<typeof setTimeout>
function scheduleDayRefresh() {
  const now = new Date()
  const next = new Date(now)
  next.setDate(next.getDate() + 1)
  next.setHours(0, 0, 0, 0)
  dayTimer = setTimeout(() => {
    void loadUsage()
    scheduleDayRefresh()
  }, next.getTime() - now.getTime() + 100)
}
onUnmounted(() => clearTimeout(dayTimer))
usePageAutoRefresh(() => loadUsage({ preferCache: true }), () => usageBusy.value, { immediate: true })

const environmentOptions = computed(() =>
  usageEnvironmentOptions.value.map(value => ({ value, label: value, shortLabel: shortEnvironmentLabel(value) })))

const directoryOptions = computed<ScopeDirectoryOption[]>(() => {
  const byEnv = rawUsageReport.value?.byEnvironment
  if (!byEnv) return []
  const envs = usageEnvironment.value ? [usageEnvironment.value] : usageEnvironmentOptions.value
  const rawItems: { env: string; dir: string; tokens: number }[] = []
  for (const env of envs) {
    const byDir = byEnv[env]?.byDirectory
    if (!byDir) continue
    for (const [dir, bucket] of Object.entries(byDir)) {
      rawItems.push({ env, dir, tokens: bucket.totals.totalTokens })
    }
  }
  const shortNames = buildDirectoryShortNames(rawItems.map(item => item.dir))
  return rawItems
    .sort((a, b) => b.tokens - a.tokens || a.dir.localeCompare(b.dir))
    .map(item => ({
      value: item.dir,
      name: shortNames.get(item.dir) || item.dir,
      path: item.dir,
      environment: item.env,
      envLabel: shortEnvironmentLabel(item.env),
      metric: compact(item.tokens),
    }))
})

function applyUsageScope(payload: { environment: string; directory: string }) {
  usageEnvironment.value = payload.environment
  usageDirectory.value = payload.directory
}

const num = (v: number) => String(v).replace(/\B(?=(\d{3})+(?!\d))/g, ',')
const days = computed(() => usageReport.value?.byDay.slice(-30) ?? [])
const dailyRows = computed(() => [...days.value].reverse())
const models = computed(() => usageReport.value?.byModel ?? [])
const openModel = ref('')
const drillQuery = ref('')
const drillBack = ref<HTMLButtonElement | null>(null)
const selectedModel = computed(() => models.value.find(model => model.key === openModel.value))
const drillSessions = computed(() => usageReport.value?.modelSessions?.[openModel.value] ?? [])
const visibleDrillSessions = computed(() => {
  const needle = drillQuery.value.trim().toLocaleLowerCase()
  return needle ? drillSessions.value.filter(session => [session.label, session.cwd, session.key]
    .some(value => value?.toLocaleLowerCase().includes(needle))) : drillSessions.value
})
let drillTrigger: HTMLButtonElement | null = null
let usageScroller: HTMLElement | null = null
let overviewScrollTop = 0

async function showModel(key: string, event: MouseEvent) {
  drillTrigger = event.currentTarget as HTMLButtonElement
  usageScroller = drillTrigger.closest<HTMLElement>('.content-inner')
  overviewScrollTop = usageScroller?.scrollTop ?? 0
  drillQuery.value = ''
  openModel.value = key
  await nextTick()
  if (usageScroller) usageScroller.scrollTop = 0
  drillBack.value?.focus({ preventScroll: true })
}

async function closeModel() {
  openModel.value = ''
  await nextTick()
  if (usageScroller) usageScroller.scrollTop = overviewScrollTop
  drillTrigger?.focus({ preventScroll: true })
  drillTrigger = null
  usageScroller = null
}

useEscapeClose(closeModel, () => !!openModel.value, { afterTarget: true })
const hasDailyTab = computed(() => usageReportRange.value !== 'today' && days.value.length > 0)
const breakdownTab = ref<'models' | 'daily'>('models')
const showAllDays = ref(false)
watch([hasDailyTab, () => models.value.length], ([dailyOk, modelLen]) => {
  if (breakdownTab.value === 'daily' && !dailyOk) breakdownTab.value = 'models'
  else if (breakdownTab.value === 'models' && !modelLen && dailyOk) breakdownTab.value = 'daily'
})
watch([usageReportRange, usageEnvironment, usageDirectory], () => { showAllDays.value = false })
const visibleDailyRows = computed(() => showAllDays.value ? dailyRows.value : dailyRows.value.slice(0, 10))
const sessionTime = (timestamp: number) => new Date(timestamp * 1000).toLocaleString('zh-CN', { hour12: false })
const totals = computed(() => usageReport.value?.totals ?? null)
const cacheHitRate = computed(() => {
  const input = totals.value?.inputTokens ?? 0
  return input > 0 ? (totals.value?.cachedInputTokens ?? 0) / input * 100 : 0
})
const parts = computed(() => totals.value ? [
  { key: 'fresh', label: '净输入', value: freshInput(totals.value) },
  { key: 'cached', label: '缓存命中', value: totals.value.cachedInputTokens },
  { key: 'output', label: '输出', value: totals.value.outputTokens },
] : [])
const partsTotal = computed(() => parts.value.reduce((sum, part) => sum + part.value, 0))
const share = (value: number) => partsTotal.value > 0 ? value / partsTotal.value * 100 : 0
const ranges = { today: '今日用量', week: '近 7 天用量', month: '近 30 天用量', all: '全部用量' }
const scope = computed(() => ranges[usageReportRange.value])
const updatedDay = computed(() => localDayKey(new Date(usageUpdatedAt.value ?? Date.now())))
const sessionTitle = (label: string, id: string) => (label.trim() && label !== id ? label : '未命名会话')
const period = computed(() => {
  const from = usageReport.value?.fromTimestamp
  if (usageReportRange.value === 'all') return '全部本地会话记录'
  const start = from == null ? updatedDay.value : localDayKey(new Date(from * 1000))
  const startClock = from == null ? '00:00' : new Date(from * 1000).toTimeString().slice(0, 5)
  return usageReportRange.value === 'today' ? `${start} · 本地时间 ${startClock} 起` : `${start} 至 ${updatedDay.value} · 本地时间`
})
const updatedTime = computed(() => {
  const date = new Date(usageUpdatedAt.value ?? Date.now())
  return `${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}`
})
const scanSeconds = computed(() => ((usageReport.value?.scanMillis ?? 0) / 1000).toFixed(1))

function freshInput(bucket: Pick<CodexUsageBucket, 'inputTokens' | 'cachedInputTokens'>): number {
  return Math.max(0, bucket.inputTokens - bucket.cachedInputTokens)
}

function pct(part: number, whole: number): number {
  return whole > 0 ? Math.round((part / whole) * 1000) / 10 : 0
}

</script>

<template>
  <div class="usg-view" :aria-busy="usageBusy">
    <div v-show="!openModel" class="usg-overview-page">
      <div v-if="usageError && (!totals || usageHistoryEmpty)" class="empty-state module-empty-state">
        <slot name="ranges" v-if="!openModel" />
        <div class="empty-icon"><AppIcon name="alert" :size="24" /></div>
        <h1 class="empty-title">读不到用量</h1>
        <div class="empty-desc" :title="usageError">{{ usageError }}</div>
        <button class="action-btn primary" type="button" @click="loadUsage()">重试</button>
      </div>

      <CodexLoadingSkeleton v-else-if="!totals" variant="usage" />

      <div v-else-if="usageHistoryEmpty" class="empty-state module-empty-state">
        <div class="empty-icon"><AppIcon name="clock" :size="24" /></div>
        <h1 class="empty-title">还没有用量记录</h1>
        <p class="empty-desc">在 Codex 中完成一次对话，用量会自动显示在这里。</p>
      </div>

      <template v-else>
        <p v-if="usageBusy && usageReportRange !== usageRange" class="page-note" role="status">正在读取{{ ranges[usageRange] }}，暂显示{{ scope }}。</p>
        <p v-if="usageError" class="page-note" role="status">刷新失败，显示上次统计：{{ usageError }}</p>
        <section class="usg-sum" :aria-label="scope">
          <div class="usg-heading">
            <div class="usg-heading-controls">
              <ScopePicker
                v-if="environmentOptions.length || directoryOptions.length"
                :environment="usageEnvironment"
                :directory="usageDirectory"
                :environments="environmentOptions"
                :directories="directoryOptions"
                aria-label="用量筛选范围"
                @change="applyUsageScope"
              />
              <slot name="ranges" v-if="!openModel" />
            </div>
            <span class="usg-period">{{ period }}</span>
          </div>
          <div class="usg-overview">
            <div class="usg-kpi">
              总 Token <strong class="usg-num" :title="`${num(totals.totalTokens)} Token`">{{ compact(totals.totalTokens) }}</strong>
            </div>
            <div class="usg-kpi usg-cost">
              估算金额 <strong :title="formatUsageCostDetail(totals.estimatedCostUsd)">{{ formatUsageCost(totals.estimatedCostUsd) }}</strong>
            </div>
            <div class="usg-kpi">
              缓存命中率 <strong class="usg-rate">{{ cacheHitRate.toFixed(1) }}%</strong>
            </div>
            <div class="usg-kpi">
              活跃会话 <strong>{{ num(totals.sessionCount) }}</strong>
            </div>
          </div>
        </section>

        <section v-if="(usageReportRange === 'today' && (!usageEnvironment || totals.requestCount)) || days.length" class="rcard usage-trend">
          <header class="usage-trend-head">
            <h2>{{ usageReportRange === 'today' ? '今日 Token 用量趋势' : `${scope}趋势` }}</h2>
            <dl class="usg-metrics composition-legend">
              <div v-for="part in parts" :key="part.key" class="usg-metric" :data-metric="part.key">
                <dt>{{ part.label }} <span class="metric-share">{{ share(part.value).toFixed(1) }}%</span></dt>
                <dd :title="`${num(part.value)} Token`">{{ compact(part.value) }}</dd>
              </div>
            </dl>
          </header>
          <div class="composition-track" role="img" :aria-label="parts.map(part => `${part.label} ${num(part.value)}，${share(part.value).toFixed(1)}%`).join('；')">
            <span v-for="part in parts" :key="part.key" :class="`part-${part.key}`" :data-part="part.key" :style="{ width: `${share(part.value)}%` }" :title="`${part.label} ${compact(part.value)} · ${share(part.value).toFixed(1)}%`"></span>
          </div>
          <div class="usg-facts">
            <span class="usg-count">{{ num(totals.requestCount) }} 次请求 · {{ num(totals.sessionCount) }} 条会话</span>
            <span>其中推理 <b class="mono-ish" :title="`${num(totals.reasoningOutputTokens)} Token`">{{ compact(totals.reasoningOutputTokens) }}</b></span>
            <span class="usg-updated">{{ usageBusy ? '更新中…' : `更新于 ${updatedTime}` }}</span>
          </div>
          <div class="usage-chart-stage">
            <Transition name="usage-chart">
              <CodexTodayUsageChart v-if="usageReportRange === 'today' && usageReport" key="today" :report="usageReport" :updated-at="usageUpdatedAt ?? Date.now()" />
              <CodexDailyUsageChart v-else :key="usageReportRange" :buckets="usageReport!.byDay" :range="usageReportRange" :updated-at="usageUpdatedAt ?? Date.now()" />
            </Transition>
          </div>
        </section>

        <div v-else class="empty-state module-empty-state compact-empty-state">
          <div class="empty-icon"><AppIcon name="clock" :size="24" /></div>
          <div class="empty-title">这段时间没有用量记录</div>
          <div class="empty-desc">切换环境、目录或时间范围查看其他记录。</div>
        </div>

        <section v-if="models.length || hasDailyTab" class="rcard usg-breakdown" aria-label="用量明细">
          <div class="usg-breakdown-head">
            <div v-if="models.length && hasDailyTab" class="usg-tabs" role="tablist" aria-label="明细维度">
              <button
                type="button"
                role="tab"
                class="usg-tab"
                :class="{ active: breakdownTab === 'models' }"
                :aria-selected="breakdownTab === 'models'"
                @click="breakdownTab = 'models'"
              >
                按模型 <span class="usg-tab-count">{{ models.length }}</span>
              </button>
              <button
                type="button"
                role="tab"
                class="usg-tab"
                :class="{ active: breakdownTab === 'daily' }"
                :aria-selected="breakdownTab === 'daily'"
                @click="breakdownTab = 'daily'"
              >
                每日明细 <span class="usg-tab-count">{{ dailyRows.length }}</span>
              </button>
            </div>
            <div v-else class="usg-heading">
              <h3>{{ models.length ? '按模型' : '每日明细' }}</h3>
            </div>
          </div>

          <div class="usg-breakdown-body">
          <div v-if="breakdownTab === 'models' && models.length" class="usg-models-body">
            <div class="usg-breakdown-grid usg-column-head" aria-hidden="true">
              <span>模型</span><span>总 Token</span><span>净输入 / 缓存 / 输出</span><span>请求</span><span>估算金额</span>
            </div>
            <div v-for="m in models" :key="m.key" class="usg-model">
              <button type="button" class="usg-model-row" :data-model="m.key" :aria-expanded="openModel === m.key" :aria-controls="`model-sessions-${m.key}`" :title="`${m.label}：合计 ${compact(m.totalTokens)} · 净输入 ${compact(freshInput(m))} · 缓存 ${compact(m.cachedInputTokens)} · 输出 ${compact(m.outputTokens)}；查看会话明细`" @click="showModel(m.key, $event)">
                <span class="usg-model-label"><span class="usg-model-name">{{ m.label }}</span>
                  <span class="usg-model-pct">{{ pct(m.totalTokens, totals.totalTokens).toFixed(1) }}%</span>
                  <span class="usg-track" :title="`${pct(m.totalTokens, totals.totalTokens).toFixed(1)}%`"><span class="usg-fill" :style="{ width: `${pct(m.totalTokens, totals.totalTokens)}%` }"></span></span>
                </span>
                <span class="usg-model-num mono-ish" :title="`${num(m.totalTokens)} Token`">{{ compact(m.totalTokens) }}</span>
                <span class="usg-composition mono-ish">{{ compact(freshInput(m)) }} / <em>{{ compact(m.cachedInputTokens) }}</em> / {{ compact(m.outputTokens) }}</span>
                <span class="usg-model-requests mono-ish">{{ num(m.requestCount) }} 次请求</span>
                <span class="usg-cost-link"><span class="usg-model-cost mono-ish" :title="formatUsageCostDetail(m.estimatedCostUsd)">{{ formatUsageCost(m.estimatedCostUsd) }}</span><AppIcon name="arrowRight" :size="12" /></span>
              </button>
            </div>
          </div>

          <div v-else-if="hasDailyTab" class="usg-daily-body">
            <div class="usg-table-scroll">
              <table class="usg-daily-table">
                <thead><tr class="usg-breakdown-grid usg-column-head"><th scope="col">日期</th><th scope="col">总 Token</th><th scope="col">净输入 / 缓存 / 输出</th><th scope="col">请求</th><th scope="col">估算金额</th></tr></thead>
                <tbody>
                  <tr v-for="d in visibleDailyRows" :key="d.key" class="usg-day-row usg-breakdown-grid" :data-day="d.key">
                    <th scope="row">{{ d.key }}<span v-if="d.key === updatedDay" class="usg-today-mark">今天</span></th>
                    <td data-label="总 Token" class="usg-day-total" :title="num(d.totalTokens)">{{ compact(d.totalTokens) }}</td>
                    <td data-label="净输入 / 缓存 / 输出" class="usg-composition" :title="`${num(freshInput(d))} / ${num(d.cachedInputTokens)} / ${num(d.outputTokens)}`">{{ compact(freshInput(d)) }} / <em>{{ compact(d.cachedInputTokens) }}</em> / {{ compact(d.outputTokens) }}</td>
                    <td data-label="请求数">{{ num(d.requestCount) }}</td>
                    <td data-label="估算金额" class="usg-day-cost" :title="formatUsageCostDetail(d.estimatedCostUsd)">{{ formatUsageCost(d.estimatedCostUsd) }}</td>
                  </tr>
                </tbody>
              </table>
            </div>
            <button v-if="dailyRows.length > 10" type="button" class="usg-more-btn" @click="showAllDays = !showAllDays">
              {{ showAllDays ? '收起明细' : `展开全部 ${dailyRows.length} 天` }}
            </button>
          </div>
          </div>
        </section>

        <div class="usg-foot">
          <CodexUsageNotes />
          <span class="usg-scan">{{ num(totals.fileCount) }} 个文件 · {{ scanSeconds }} s</span>
        </div>
      </template>
    </div>
    <section
        v-if="openModel"
        :id="`model-sessions-${openModel}`"
        class="usg-model-detail"
        :aria-label="`${selectedModel?.label ?? openModel} 会话用量`"
        role="region"
      >
        <header class="usg-drill-bar">
          <div class="usg-drill-nav">
            <button ref="drillBack" type="button" class="btn-secondary" aria-label="返回用量概览" @click="closeModel">
              <span class="usg-drill-back-desktop">← 返回用量概览</span>
              <span class="usg-drill-back-mobile" aria-hidden="true">‹ 返回</span>
            </button>
            <span class="usg-drill-separator" aria-hidden="true">/</span>
            <h1>{{ selectedModel?.label ?? openModel }}</h1>
          </div>
          <span class="usg-drill-count chip">共 {{ num(drillSessions.length) }} 条会话<span v-if="selectedModel"> · {{ compact(selectedModel.totalTokens) }} · {{ formatUsageCost(selectedModel.estimatedCostUsd) }}</span></span>
          <label class="search-box usg-drill-search">
            <AppIcon name="search" :size="14" />
            <input v-model="drillQuery" type="search" aria-label="搜索模型会话" placeholder="搜索此模型的会话" />
          </label>
        </header>
        <p v-if="usageBusy && usageReportRange !== usageRange" class="page-note" role="status">正在读取{{ ranges[usageRange] }}，暂显示{{ scope }}。</p>
        <p v-if="usageError" class="page-note" role="status">刷新失败，显示上次统计：{{ usageError }}</p>
        <div class="usg-range-controls"><slot name="ranges" /></div>
        <div v-if="visibleDrillSessions.length" class="rcard usg-table-scroll">
          <table aria-label="模型会话统计">
            <thead>
              <tr><th scope="col">会话 / 目录 / 时间</th><th scope="col">总 Token</th><th scope="col">净输入</th><th scope="col">缓存命中</th><th scope="col">输出</th><th scope="col">请求数</th><th scope="col">估算金额</th></tr>
            </thead>
            <tbody>
              <tr v-for="s in visibleDrillSessions" :key="s.key" class="usg-ms-row" :data-session="s.key">
                <th scope="row">
                  <div class="usg-ms-main">
                    <button class="usg-session-title usg-session-open" type="button" :aria-label="`查看会话：${sessionTitle(s.label, s.key)}`" title="查看会话详情" @click="emit('openSession', s.key)">{{ sessionTitle(s.label, s.key) }}</button>
                    <button class="usg-ms-copy" type="button" :title="`复制会话 ID：${s.key}`" :aria-label="`复制会话 ID：${s.key}`"  :class="{ 'copy-confirmed': copied === s.key }" @click="copySessionId(s.key)"><template v-if="copied === s.key">✓ 已复制</template><AppIcon v-else name="copy" :size="13" /></button>
                    <div class="usg-ms-meta">
                      <span v-if="s.wsl" class="badge off">WSL</span>
                      <span :title="s.cwd">{{ s.cwd || '未知目录' }}</span>
                      <span>{{ sessionTime(s.lastUsedAt) }}</span>
                    </div>
                  </div>
                </th>
                <td data-label="总 Token" :title="num(s.totalTokens)">{{ compact(s.totalTokens) }}</td>
                <td data-label="净输入" :title="num(freshInput(s))">{{ compact(freshInput(s)) }}</td>
                <td data-label="缓存命中" :title="num(s.cachedInputTokens)">{{ compact(s.cachedInputTokens) }}</td>
                <td data-label="输出" :title="num(s.outputTokens)">{{ compact(s.outputTokens) }}</td>
                <td data-label="请求数">{{ num(s.requestCount) }}</td>
                <td data-label="估算金额" :title="formatUsageCostDetail(s.estimatedCostUsd)">{{ formatUsageCost(s.estimatedCostUsd) }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <div v-else class="empty-state module-empty-state">
          <div class="empty-title">{{ drillQuery.trim() ? '没有匹配的会话' : '此时间范围内没有该模型的会话记录' }}</div>
          <button v-if="drillQuery.trim()" class="btn-secondary" type="button" @click="drillQuery = ''">清除搜索</button>
        </div>
    </section>
  </div>
</template>

<style scoped>
.page-note { font-size: var(--text-xs); }
.usg-view .empty-title { margin: 0; }
.usage-chart-stage { position:relative; }
.usage-chart-enter-active { transition:opacity 160ms ease-out, transform 160ms ease-out; }
.usage-chart-leave-active { position:absolute; inset:0 0 auto; width:100%; pointer-events:none; transition:opacity 100ms ease-out; }
.usage-chart-enter-from { opacity:0; transform:translateY(4px); }
.usage-chart-leave-to { opacity:0; }
@media (prefers-reduced-motion: reduce) {
  .usage-chart-enter-active, .usage-chart-leave-active { transition:none; }
  .usage-chart-enter-from { transform:none; }
}
.usg-session-open { display: block; padding: 0; border: 0; background: transparent; color: var(--text); font: inherit; text-align: left; cursor: pointer; }
.usg-session-open:hover { color: var(--text-brand); text-decoration: underline; text-underline-offset: 3px; }
.usg-view {
  container: codex-usage / inline-size;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.usg-sum { padding: 0; }
.usg-heading { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 14px; }
.usg-heading-controls { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; min-width: 0; }
.usg-heading :deep(.usage-ranges) { margin-inline-start: 0; }
.usg-period { font-size: 12px; color: var(--text-faint); font-variant-numeric: tabular-nums; }
.usg-sum { container-type: inline-size; }
.usg-overview { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; margin: 10px 0 0; }
.usg-kpi {
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 7px;
  min-height: 76px;
  padding: 10px 14px;
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  background: var(--surface);
  box-shadow: var(--rim);
  color: var(--text-secondary);
  font-size: var(--text-xs);
}
.usg-kpi strong { font-family: var(--font-mono); font-size: var(--text-2xl); line-height: 1.1; color: var(--text); }
.usg-kpi .usg-rate { color: var(--text-brand); }
.usage-trend { padding: 14px 18px 0; }
.usage-trend-head { display: flex; justify-content: space-between; flex-wrap: wrap; align-items: baseline; gap: 6px 14px; margin-bottom: 8px; }
.usage-trend-head h2 { margin: 0; font-size: 13px; font-weight: 600; }
.usg-metrics { display: flex; flex-wrap: wrap; gap: 4px 10px; margin: 0; }
.usg-metric { display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 8px; }
.usg-metric dt { font-size: var(--text-xs); color: var(--text-muted); display: flex; align-items: center; gap: 6px; font-variant-numeric: tabular-nums; }
.metric-share { margin-left: 0; font-size: var(--text-xs); font-variant-numeric: tabular-nums; white-space: nowrap; }
.usg-metric dt::before { content: ''; display: inline-block; width: 7px; height: 7px; border-radius: 2px; flex-shrink: 0; background: var(--usage-fresh); }
.usg-metric[data-metric='cached'] dt::before { background: var(--usage-cached); }
.usg-metric[data-metric='output'] dt::before { background: var(--usage-output); }
.usg-metric dd { margin: 0; font-size: var(--text-xs); font-weight: 600; font-family: var(--font-ui); font-variant-numeric: tabular-nums; letter-spacing: -0.01em; color: var(--text); }
.composition-track { display: flex; height: 7px; overflow: hidden; border-radius: 999px; background: var(--track-bg); margin: 0 0 8px; }
.composition-track > span { height: 100%; border-radius: 2px; transition: width 260ms var(--ease-out, ease); }
.composition-track > span:first-child { border-radius: 999px 2px 2px 999px; }
.composition-track > span:last-child { border-radius: 2px 999px 999px 2px; }
.part-fresh { background: var(--usage-fresh); }
.part-cached { background: var(--usage-cache-hatch), var(--usage-cached); }
.part-output { background: var(--usage-output); }
.usg-facts { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 18px; padding-top: 0; border-top: none; font-size: 12px; color: var(--text-faint); font-variant-numeric: tabular-nums; }
.usg-facts b { font-weight: 500; color: var(--text-muted); }
.usg-updated { margin-left: auto; }
.usg-facts { margin-bottom: 4px; }
.usage-trend :deep(.daily-chart), .usage-trend :deep(.today-chart) { padding: 0; }
@media (max-width: 760px) {
  .usage-trend { padding-inline: 12px; }
}
.usg-breakdown { padding: 14px 20px; }
.usg-breakdown-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 8px; }
.usg-tabs { display: inline-flex; align-items: center; gap: 2px; padding: 2px; border-radius: var(--radius-md); background: var(--seg-bg); border: 1px solid var(--border); }
.usg-tab { display: inline-flex; align-items: center; gap: 6px; height: 24px; padding: 0 10px; border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--text-2); font: inherit; font-size: var(--text-xs); font-weight: 500; cursor: pointer; transition: background-color 140ms ease, color 140ms ease; }
.usg-tab:hover { color: var(--text); }
.usg-tab.active { background: var(--surface-2); color: var(--text); box-shadow: var(--rim); }
.usg-tab-count { font-size: var(--text-xs); font-variant-numeric: tabular-nums; color: var(--text-faint); }
.usg-tab.active .usg-tab-count { color: var(--text-muted); }
.usg-table-scroll { overflow-x: auto; margin-top: 2px; }
.usg-table-scroll table { width: 100%; border-collapse: collapse; font-size: var(--text-sm); white-space: nowrap; }
.usg-table-scroll th, .usg-table-scroll td { padding: 9px 8px; text-align: right; border-top: 1px solid var(--border-subtle); }
.usg-table-scroll thead th { border-top: 0; font-size: var(--text-label); font-weight: 500; color: var(--text-secondary); }
.usg-table-scroll th:first-child { text-align: left; padding-left: 0; }
.usg-table-scroll tbody th { font-weight: 400; color: var(--text-secondary); }
.usg-table-scroll td { font-family: var(--font-ui); font-variant-numeric: tabular-nums; letter-spacing: normal; color: var(--text-secondary); }
.usg-daily-body td.usg-day-total { color: var(--text); font-weight: 600; }
.usg-more-btn { display: block; width: 100%; margin-top: 10px; padding: 7px 12px; border: 1px solid var(--border-subtle); border-radius: 7px; background: transparent; color: var(--text-muted); font: inherit; font-size: var(--text-label); cursor: pointer; transition: background-color 140ms ease, color 140ms ease; }
.usg-more-btn:hover { background: var(--bg-hover, var(--hover)); color: var(--text); }
.usg-today-mark { margin-left: 6px; font-size: var(--text-xs); color: var(--accent); }
.usg-model-row { width: 100%; background: transparent; color: inherit; text-align: left; border: 0; border-top: 1px solid var(--border-subtle); font: inherit; font-size: 13px; cursor: pointer; border-radius: 6px; transition: background-color 140ms ease; }
.usg-model:first-child .usg-model-row { border-top: 0; }
.usg-model-row:hover { background: var(--bg-hover, var(--hover-chrome)); }
.usg-model-row:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.usg-range-controls:not(:empty) { display: flex; padding-block-end: 8px; }
.usg-range-controls :deep(.usage-ranges) { margin-inline-start: 0; }
.usg-breakdown-body { height: auto; overflow-x: auto; }
.usg-daily-table, .usg-daily-table :is(thead, tbody) { display: block; }
.usg-breakdown-grid, .usg-model-row {
  display: grid;
  grid-template-columns: minmax(84px, 1.5fr) 90px minmax(110px, 1.4fr) 104px 88px;
  align-items: center;
  column-gap: 10px;
  min-height: 46px;
  padding-inline: 16px;
}
.usg-breakdown-grid > :not(:first-child), .usg-model-row > :not(:first-child) { text-align: right; }
.usg-column-head { min-height: 34px; background: var(--head-bg); color: var(--text-3); font-size: var(--text-xs); font-weight: var(--weight-medium); }
.usg-daily-body .usg-table-scroll { margin: 0; }
.usg-daily-table tr { border-top: 1px solid var(--border-subtle); }
.usg-daily-table :is(th, td) { border: 0; padding: 0; }
.usg-composition em { font-style: normal; color: var(--text-brand); }
.usg-cost-link { display: inline-flex; justify-content: flex-end; align-items: center; gap: 3px; }
.usg-cost-link svg { flex-shrink: 0; }
.usg-ms-copy.copy-confirmed { width: auto; white-space: nowrap; }

.usg-view:has(.usg-overview-page > .module-empty-state:not(.compact-empty-state)),
.usg-overview-page:has(> .module-empty-state:not(.compact-empty-state)) { flex: 1; }
.usg-overview-page > .module-empty-state:not(.compact-empty-state) { flex: 1; }
.usg-model-detail, .usg-overview-page { display: flex; flex-direction: column; gap: 14px; min-width: 0; }
@media (min-width: 761px) and (max-height: 700px) {
  .usg-overview-page { gap: 10px; }
  .usg-overview { margin-block: 8px; }
  .usg-kpi { padding-block: 7px; }
  .usg-breakdown { padding-block: 12px; }
}
.usg-drill-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; padding: 0 0 12px; border-bottom: 1px solid var(--border); }
.usg-drill-nav { display: contents; }
.usg-drill-back-mobile { display: none; }
.usg-drill-bar h1 { font: 600 13px var(--font-mono); overflow-wrap: anywhere; }
.usg-drill-bar button { white-space: nowrap; }
.usg-drill-count { color: var(--text-brand); background: var(--accent-soft); }
.usg-drill-separator { color: var(--text-3); }
.usg-drill-bar :is(.chip, .btn-secondary), .usg-breakdown :deep(.seg-btn) { white-space: nowrap; flex-shrink: 0; }
.usg-drill-search { margin-inline-start: auto; min-width: min(175px, 100%); }
.usg-ms-main { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; column-gap: 4px; min-width: 0; }
.usg-session-title { font-size: 13px; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.usg-ms-meta { grid-column: 1 / -1; display: flex; flex-wrap: wrap; align-items: center; gap: 3px 8px; min-width: 0; font-size: var(--text-xs); color: var(--text-muted); }
.usg-ms-meta > span { overflow: hidden; text-overflow: ellipsis; }
.usg-ms-copy { display: inline-grid; place-items: center; width: 24px; height: 24px; padding: 0; border: 0; border-radius: 6px; background: transparent; color: var(--text-secondary); cursor: pointer; }
.usg-ms-copy:hover { color: var(--text); background: var(--hover); }
.usg-model-detail .usg-table-scroll { padding: 0 12px; }
.usg-ms-row th { width: 38%; white-space: normal; }
@media (max-width: 760px) {
  .usg-drill-search { margin-inline-start: 0; width: 100%; }
  .usg-drill-separator { display: none; }
  .usg-ms-row th { width: auto; }
}
.usg-model-label { min-width: 0; }
.usg-model-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-family: var(--font-mono); font-size: 12px; font-weight: 500; color: var(--text); }
.usg-model-pct { margin-inline-start: 5px; color: var(--text-muted); font-size: var(--text-xs); }
.usg-track { display: block; max-width: 96px; height: 3px; margin-top: 3px; border-radius: 999px; background: var(--bg-sunken, var(--fill)); overflow: hidden; }
.usg-fill { display: block; height: 100%; border-radius: 999px; background: var(--accent); transition: width 260ms var(--ease-out, ease); }
.usg-model:nth-of-type(2) .usg-fill { opacity: 0.62; }
.usg-model:nth-of-type(3) .usg-fill { opacity: 0.44; }
.usg-model:nth-of-type(n+4) .usg-fill { opacity: 0.30; }
.usg-model-num { text-align: right; color: var(--text-secondary); font-size: 13px; white-space: nowrap; }
.usg-model-requests, .usg-model-cost { text-align: right; color: var(--text-secondary); font-size: 13px; white-space: nowrap; }
.usg-foot { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: start; gap: 4px 14px; margin-top: -6px; }
.usg-foot :deep(.usage-notes) { padding: 0 2px; }
.usg-scan { padding-top: 4px; font-size: var(--text-xs); line-height: calc(var(--text-description) * var(--leading-ui)); color: var(--text-muted); white-space: nowrap; }
@media (max-width: 600px) {
  .usg-foot { grid-template-columns: minmax(0, 1fr); }
  .usg-scan { padding-top: 0; }
}
.mono-ish { font-family: var(--font-ui); font-variant-numeric: tabular-nums; letter-spacing: normal; }
@container (max-width: 470px) {
  .usg-overview { grid-template-columns: repeat(2, minmax(0, 1fr)); }
}
@container codex-usage (max-width: 590px) {
  .usg-breakdown { padding-inline: 10px; }
  .usg-breakdown-grid, .usg-model-row {
    grid-template-columns: minmax(58px, 1.5fr) minmax(38px, .8fr) minmax(54px, 1.4fr) minmax(25px, .5fr) minmax(42px, .8fr);
    column-gap: 5px;
    padding-inline: 0;
  }
  .usg-breakdown-grid > *, .usg-model-row > * { min-width: 0; overflow-wrap: anywhere; white-space: normal; }
  .usg-column-head, .usg-model-requests, .usg-model-cost, .usg-composition { font-size: var(--text-caption); }
}
@media (max-width: 600px) {
  .usg-metric dt { font-size: var(--text-xs); }
  .usg-metric dd { font-size: var(--text-base); }
  .usg-session-copy { min-height: 44px; }
  .usg-table-scroll { max-height: 360px; }
  .usg-model-detail .usg-table-scroll table, .usg-model-detail .usg-table-scroll tbody { display: block; }
  .usg-model-detail .usg-table-scroll thead { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .usg-model-detail .usg-table-scroll tbody tr { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 10px 8px; padding: 12px 0; border-top: 1px solid var(--border); }
  .usg-model-detail .usg-table-scroll tbody th { grid-column: 1 / -1; min-width: 0; max-width: none; white-space: normal; }
  .usg-model-detail .usg-table-scroll tbody :is(th, td) { padding: 0; border: 0; text-align: left; }
  .usg-model-detail .usg-table-scroll td { display: flex; flex-direction: column; gap: 4px; overflow-wrap: anywhere; white-space: normal; }
  .usg-model-detail .usg-table-scroll tbody td { align-items: flex-end; text-align: right; }
  .usg-model-detail .usg-table-scroll td::before { content: attr(data-label); font-family: var(--font-ui); font-size: var(--text-xs); color: var(--text-muted); }
}
</style>
