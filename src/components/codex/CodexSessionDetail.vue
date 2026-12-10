<script setup lang="ts">
import { computed, ref } from 'vue'
import PopoverMenu from '../shared/PopoverMenu.vue'
import type { CodexSessionRecord, CodexSessionTokenStats } from '../../services/api/codex'
import { formatTokenCount as compact, formatUsageCost, formatUsageCostDetail } from '../../utils/codexUsage'
import AppIcon from '../shared/AppIcon.vue'

const props = defineProps<{
  session: CodexSessionRecord; title: string; updatedLabel: string
  stats?: CodexSessionTokenStats; facts: Array<[string, number]>
  ready: boolean; loading: boolean; busy: boolean; webRuntime: boolean; canTrash: boolean; copied: string | null
}>()
const emit = defineEmits<{
  copy: [value: string, label: string, key: string]; location: []; file: []; trash: []; close: []
}>()
const num = (value: number) => value.toLocaleString()
const menuAnchor = ref<HTMLElement | null>(null)
const source = computed(() => {
  const locations = props.session.locations ?? []
  const wsl = locations.filter(location => location.wsl)
  if (!locations.length) return '未知'
  const sources = wsl.map(location => location.instanceName ? `WSL · ${location.instanceName}` : 'WSL')
  if (wsl.length !== locations.length) sources.unshift('Windows')
  return [...new Set(sources)].join(' / ')
})

const detailFacts = computed(() => props.facts.filter(([k]) => k !== '累计用量'))

const composition = computed(() => {
  const s = props.stats
  if (!s) return []
  const fresh = Math.max(0, s.inputTokens - s.cachedInputTokens)
  const total = fresh + s.cachedInputTokens + s.outputTokens
  if (total <= 0) return []
  return [
    { key: 'fresh', label: '净输入', value: fresh, pct: (fresh / total) * 100 },
    { key: 'cached', label: '缓存命中', value: s.cachedInputTokens, pct: (s.cachedInputTokens / total) * 100 },
    { key: 'output', label: '输出', value: s.outputTokens, pct: (s.outputTokens / total) * 100 },
  ]
})
</script>

<template>
  <section class="rcard sess-detail" aria-label="会话详情">
    <nav v-if="webRuntime" class="sess-mobile-nav" aria-label="会话详情导航">
      <button class="btn-secondary sess-mobile-back" type="button" @click="emit('close')">‹ 返回</button>
      <span>会话详情</span>
      <button class="btn-secondary sess-mobile-file" type="button" :disabled="busy" aria-label="会话更多操作" aria-haspopup="menu" :aria-expanded="!!menuAnchor" @click="menuAnchor = menuAnchor ? null : $event.currentTarget as HTMLElement">···</button>
    </nav>
    <header class="sess-detail-head">
      <div class="sess-detail-heading">
        <h2 class="sess-detail-title" :title="title">{{ title }}</h2>
        <p class="sess-detail-updated">
          <span v-if="updatedLabel">{{ updatedLabel }} · </span><span v-if="stats">{{ num(stats.requestCount) }} 次请求 · </span>{{ source }}
        </p>
      </div>
      <PopoverMenu v-if="menuAnchor" :anchor="menuAnchor" @close="menuAnchor = null">
        <button class="pop-item" type="button" @click="menuAnchor = null; emit('file')"><AppIcon name="file" :size="14" />查看会话文件</button>
        <button v-if="canTrash" class="pop-item danger" type="button" @click="menuAnchor = null; emit('trash')"><AppIcon name="trash" :size="14" />移到回收站</button>
      </PopoverMenu>
      <div class="sess-detail-actions">
        <div class="sess-acts">
          <button
            class="action-btn"
            type="button"
            :disabled="busy"
            v-if="!webRuntime"
            @click="emit('location')"
          >
            <AppIcon name="folder" :size="13" />打开位置
          </button>
          <button
            class="action-btn sess-file-action"
            type="button"
            :disabled="busy"
            @click="emit('file')"
          >
            <AppIcon name="file" :size="13" />{{ webRuntime ? '查看会话文件' : '打开会话文件' }}
          </button>
          <button
            v-if="canTrash"
            class="action-btn danger trash-btn"
            type="button"
            :disabled="busy"
            @click="emit('trash')"
          >
            <AppIcon name="trash" :size="13" />移到回收站
          </button>
        </div>
        <button class="sess-detail-close" type="button" aria-label="关闭详情" title="关闭详情 (Esc)" @click="emit('close')">
          <AppIcon name="x" :size="15" />
        </button>
      </div>
    </header>

    <div class="sess-card">
      <div class="sess-block">
        <h3 class="sess-section-title">本次会话总消耗</h3>
        <template v-if="facts.length && stats">
          <div class="sess-usage-kpi">
            <div class="sess-kpi-main">
              <span class="sess-kpi-num" :title="`${num(stats.totalTokens)} Token`">{{ compact(stats.totalTokens) }}</span>
              <span class="sess-kpi-cost" :title="formatUsageCostDetail(stats.estimatedCostUsd)">{{ formatUsageCost(stats.estimatedCostUsd) }}</span>
            </div>
            <div class="sess-kpi-side">
              <span class="sess-kpi-pill muted">缓存命中 {{ stats.inputTokens ? Math.round(stats.cachedInputTokens / stats.inputTokens * 100) : 0 }}%</span>
            </div>
          </div>
          <div v-if="composition.length" class="sess-comp">
            <div class="sess-comp-track" aria-hidden="true">
              <span
                v-for="part in composition"
                :key="part.key"
                :class="`part-${part.key}`"
                :style="{ width: `${part.pct}%` }"
                :title="`${part.label} ${compact(part.value)} (${part.pct.toFixed(1)}%)`"
              ></span>
            </div>
            <div class="sess-comp-legend">
              <span v-for="part in composition" :key="part.key" class="sess-legend-item">
                <i class="sess-legend-dot" :class="`part-${part.key}`" aria-hidden="true"></i>
                {{ part.label }} <strong :title="`${num(part.value)} Token · ${part.pct.toFixed(0)}%`">{{ compact(part.value) }}</strong>
              </span>
            </div>
          </div>
          <details class="sess-facts-detail">
            <summary>完整用量明细</summary>
            <dl class="sess-facts" aria-label="会话用量明细">
              <div v-for="[k, v] in detailFacts" :key="k">
                <dt>{{ k }}</dt>
                <dd :title="`${num(v)} Token`">{{ compact(v) }}</dd>
              </div>
            </dl>
          </details>
        </template>
        <p v-else-if="!ready" class="sess-no-usage" role="status">{{ loading ? '正在读取这条会话的用量…' : '用量尚未读取，请重试统计。' }}</p>
        <p v-else class="sess-no-usage">这条会话没有 Token 记录</p>
      </div>

      <div class="sess-block">
        <h3 class="sess-section-title">会话信息</h3>
        <dl class="sess-info" aria-label="会话信息">
          <div class="sess-location">
            <dt>工作目录</dt>
            <dd class="sess-cwd" :class="{ mono: !!session.cwd }" :title="session.cwd">{{ session.cwd || '未知' }}</dd>
            <button v-if="session.cwd" class="action-btn" type="button" aria-label="复制目录" :class="{ 'copy-confirmed': copied === `cwd:${session.sessionId}` }" @click="emit('copy', session.cwd, '工作目录', `cwd:${session.sessionId}`)">
              {{ copied === `cwd:${session.sessionId}` ? '✓ 已复制' : '复制目录' }}
            </button>
          </div>
          <div class="sess-identity">
            <dt>会话 ID</dt>
            <dd class="mono" :title="session.sessionId">{{ session.sessionId }}</dd>
            <button class="action-btn" type="button" aria-label="复制 ID" :class="{ 'copy-confirmed': copied === `id:${session.sessionId}` }" @click="emit('copy', session.sessionId, '会话 ID', `id:${session.sessionId}`)">
              {{ copied === `id:${session.sessionId}` ? '✓ 已复制' : '复制 ID' }}
            </button>
          </div>
          <div class="sess-origin">
            <dt>运行来源</dt>
            <dd>{{ source }}</dd>
            <span class="sess-format">JSONL</span>
          </div>
        </dl>
      </div>

    </div>
  </section>
</template>

<style scoped>
.sess-mobile-nav { display: none; }

.sess-detail {
  min-width: 0;
  background: var(--bg-card);
  border: 1px solid var(--border-card);
  border-radius: 10px;
  box-shadow: var(--shadow-card-rest);
  overflow: hidden;
}
.sess-detail-head {
  flex-shrink: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  align-items: start;
  gap: 10px;
  padding: 18px 24px 12px;
  border-bottom: 1px solid var(--border-subtle);
}
.sess-detail-heading { min-width: 0; }
.sess-detail-actions { display: flex; align-items: flex-start; gap: 6px; }
.sess-detail-actions > .sess-acts { flex: 1; }
.sess-info > :is(.sess-location, .sess-identity, .sess-origin) { grid-template-columns: 70px minmax(0, 1fr) auto; }
.sess-format { color: var(--text-3); font: 11px var(--font-mono), var(--font-ui); }
.sess-info dd { overflow-wrap: anywhere; }
.sess-info .action-btn { white-space: nowrap; justify-self: end; min-width: 62px; }
.sess-detail-updated { margin: 3px 0 0; color: var(--text-muted); font: 11px var(--font-mono), var(--font-ui); }
.sess-detail-title {
  margin: 0;
  font-size: 16px;
  font-weight: 600;
  line-height: 1.4;
  color: var(--text);
  overflow-wrap: anywhere;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.sess-detail-close {
  flex-shrink: 0;
  display: inline-grid;
  place-items: center;
  width: 26px;
  height: 26px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background-color 140ms ease, color 140ms ease;
}
.sess-detail-close:hover {
  background: var(--bg-hover, var(--hover));
  color: var(--text);
}
.sess-card {
  padding: 14px 24px 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.sess-block {
  padding: 12px 14px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--surface);
}
.sess-section-title {
  margin: 0 0 10px;
  font-size: 12px;
  font-weight: 600;
  color: var(--text-muted);
  letter-spacing: 0.01em;
}
.sess-usage-kpi {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
  margin-bottom: 10px;
}
.sess-kpi-main {
  display: flex;
  align-items: baseline;
  gap: 6px;
}
.sess-kpi-num {
  font-size: 22px;
  font-weight: 600;
  line-height: 1.1;
  letter-spacing: -0.02em;
  font-variant-numeric: tabular-nums;
  color: var(--text);
}
.sess-kpi-cost { font: 12px var(--font-mono); color: var(--text-brand); }
.sess-facts-detail { font-size: var(--text-description); color: var(--text-secondary); }
.sess-facts-detail summary { width: fit-content; cursor: pointer; }
.sess-facts-detail .sess-facts { margin-top: 8px; }
.sess-kpi-side {
  display: flex;
  align-items: center;
  gap: 6px;
}
.sess-kpi-pill {
  font-size: 12px;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
  color: var(--text);
  padding: 2px 7px;
  border-radius: 999px;
  background: var(--bg-sunken, var(--fill));
}
.sess-kpi-pill.muted {
  color: var(--text-muted);
  font-weight: 400;
}
.sess-comp {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-bottom: 6px;
}
.sess-comp-track {
  display: flex;
  gap: 2px;
  height: 6px;
  border-radius: 999px;
  overflow: hidden;
  background: var(--bg-sunken, var(--fill));
}
.sess-comp-track > span {
  height: 100%;
  border-radius: 2px;
}
.sess-comp-legend {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 6px 12px;
  font-size: 11px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}
.sess-legend-item {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.sess-legend-item strong { color: var(--text); font: 600 11.5px var(--font-mono), var(--font-ui); }
.sess-legend-dot {
  width: 7px;
  height: 7px;
  border-radius: 999px;
  display: inline-block;
  flex-shrink: 0;
}
.part-fresh { background: var(--usage-fresh); }
.part-cached { background: var(--usage-cache-hatch), var(--usage-cached); }
.part-output { background: var(--usage-output); }
.sess-facts {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
  margin: 0;
}
.sess-facts > div {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
  padding: 7px 10px;
  border-radius: 7px;
  background: var(--bg-sunken, var(--fill));
}
.sess-facts dt {
  font-size: 12px;
  color: var(--text-muted);
}
.sess-facts dd {
  margin: 0;
  font-size: 13px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--text);
}
.sess-info {
  display: flex;
  flex-direction: column;
  margin: 0;
}
.sess-info > div {
  min-width: 0;
  display: grid;
  align-items: baseline;
  grid-template-columns: 90px minmax(0, 1fr);
  gap: 8px;
  padding: 7px 0;
}
.sess-info > div + div {
  border-top: 1px solid var(--border);
}
.sess-info dt {
  font-size: 12px;
  color: var(--text-faint);
}
.sess-info dd {
  min-width: 0;
  margin: 0;
  font-size: 13px;
  line-height: 1.5;
  color: var(--text-secondary);
  overflow-wrap: anywhere;
  font-variant-numeric: tabular-nums;
}
.mono {
  font-family: var(--font-mono);
  font-size: 12px;
}
.sess-no-usage {
  margin: 0;
  font-size: var(--text-xs);
  color: var(--text-muted);
}
.sess-acts {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.sess-acts .trash-btn {
  margin-left: auto;
}
@media (max-width: 600px) {
  .sess-acts .action-btn { min-height: 38px; }
  .sess-acts .trash-btn { margin-left: 0; }
}
@media (max-width: 760px) {
  :global(.app-root.web-runtime .sess-detail) {
    display: flex;
    flex-direction: column;
    height: 100%;
    border: 0;
    border-radius: 0;
    box-shadow: none;
    background: var(--stage-bg);
  }
  :global(.app-root.web-runtime .sess-mobile-nav) {
    display: grid;
    flex-shrink: 0;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    min-height: calc(48px + env(safe-area-inset-top));
    padding: env(safe-area-inset-top) max(14px, env(safe-area-inset-right)) 0 max(14px, env(safe-area-inset-left));
    border-bottom: 1px solid var(--border);
    font-size: 14px;
    font-weight: 600;
  }
  :global(.app-root.web-runtime .sess-detail-head) { display: block; padding: 14px; }
  :global(.app-root.web-runtime .sess-detail .sess-mobile-back),
  :global(.app-root.web-runtime .sess-detail .sess-mobile-file) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-height: 44px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-brand);
    white-space: nowrap;
  }
  :global(.app-root.web-runtime .sess-mobile-back) { justify-self: start; }
  :global(.app-root.web-runtime .sess-mobile-file) { justify-self: end; }
  :global(.app-root.web-runtime .sess-detail-actions) { display: none; }
  :global(.app-root.web-runtime .sess-card) {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: max(16px, env(safe-area-inset-bottom));
  }
}
</style>
