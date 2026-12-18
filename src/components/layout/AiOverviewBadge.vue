<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import {
  aiLowestQuota,
  aiOverviewLastRefreshedAt,
  aiOverviewLoading,
  aiOverviewPlatforms,
  aiOverviewSevere,
  aiOverviewVisible,
  aiTodayTotalCostUsd,
  aiTodayTotalTokens,
  ensureAiOverviewFresh,
  refreshAiOverview,
} from '../../services/aiOverview'
import { formatTokenCount, formatUsageCost } from '../../utils/codexUsage'
import { writeClipboardText } from '../../utils/clipboard'
import { moduleFlags } from '../../modules/state'
import { hudEnabled, saveHudEnabled } from '../../services/codexHud'
import { useToastStore } from '../../stores/toast'
import AppIcon from '../shared/AppIcon.vue'
import PopoverMenu from '../shared/PopoverMenu.vue'

const router = useRouter()
const toast = useToastStore()
const open = ref(false)
const anchor = ref<HTMLButtonElement | null>(null)

const badgeText = computed(() => {
  if (aiTodayTotalTokens.value != null) {
    return `AI ${formatTokenCount(aiTodayTotalTokens.value)}`
  }
  if (aiLowestQuota.value != null) {
    return `AI ${aiLowestQuota.value}%`
  }
  return 'AI 总览'
})

const badgeTitle = computed(() => {
  const parts: string[] = ['AI 今日用量与额度总览']
  if (aiTodayTotalTokens.value != null) {
    parts.push(`今日合计 ${formatTokenCount(aiTodayTotalTokens.value)}`)
  }
  if (aiLowestQuota.value != null) {
    parts.push(`最低剩余 ${aiLowestQuota.value}%`)
  }
  return parts.join(' · ')
})

const updatedLabel = computed(() => {
  if (!aiOverviewLastRefreshedAt.value) return ''
  const d = new Date(aiOverviewLastRefreshedAt.value)
  const p = (n: number) => String(n).padStart(2, '0')
  return `${p(d.getHours())}:${p(d.getMinutes())} 更新`
})

function toggle() {
  open.value = !open.value
  if (open.value) {
    ensureAiOverviewFresh()
  }
}

function manualRefresh() {
  void refreshAiOverview(true)
}

function goPlatform(routeName: 'codex' | 'antigravity') {
  open.value = false
  void router.push({ name: routeName })
}

async function copySummary() {
  const lines: string[] = []
  const totalText = aiTodayTotalTokens.value != null ? formatTokenCount(aiTodayTotalTokens.value) : '—'
  const costText = aiTodayTotalCostUsd.value != null ? `（Codex 估算 ${formatUsageCost(aiTodayTotalCostUsd.value)}）` : ''
  lines.push(`AI 今日合计：${totalText}${costText}`)
  for (const item of aiOverviewPlatforms.value) {
    const acc = item.accountLabel ?? '未检测到账号'
    const today = item.todayTokens != null ? formatTokenCount(item.todayTokens) : '暂无用量'
    const bars = item.windows.map((w) => `${w.label} ${w.percentage}%${w.resetText ? `(${w.resetText})` : ''}`).join(' / ')
    lines.push(`- ${item.name} [${acc}]：今日 ${today}${bars ? ` · ${bars}` : ''}`)
  }
  try {
    await writeClipboardText(lines.join('\n'))
    toast.showToast('已复制 AI 今日用量摘要', 'success')
  } catch {
    toast.showToast('复制失败，请稍后重试', 'error')
  }
}

async function toggleHud() {
  const next = !hudEnabled.value
  await saveHudEnabled(next)
  toast.showToast(next ? '已开启桌面挂件' : '已隐藏桌面挂件', 'success')
}
</script>

<template>
  <template v-if="aiOverviewVisible">
    <button
      ref="anchor"
      class="ai-overview-pill"
      :class="{ 'is-severe': aiOverviewSevere, 'is-open': open }"
      type="button"
      :title="badgeTitle"
      :aria-label="badgeTitle"
      aria-haspopup="dialog"
      :aria-expanded="open"
      @click="toggle"
      @dblclick.stop
    >
      <span class="ai-pill-dot" :class="{ 'is-severe': aiOverviewSevere }" aria-hidden="true"></span>
      <span class="ai-pill-label">{{ badgeText }}</span>
    </button>

    <PopoverMenu
      v-if="open"
      :anchor="anchor"
      align="end"
      :width="320"
      role="dialog"
      aria-label="AI 今日用量与额度总览"
      @close="open = false"
    >
      <div class="ai-panel">
        <div class="ai-panel-head">
          <div class="ai-panel-title-wrap">
            <span class="ai-panel-title">AI 今日总览</span>
            <span v-if="updatedLabel" class="ai-panel-updated">{{ updatedLabel }}</span>
          </div>
          <button
            class="ai-refresh-btn"
            :class="{ 'is-spinning': aiOverviewLoading }"
            type="button"
            title="刷新配额与今日用量"
            aria-label="刷新配额与今日用量"
            :disabled="aiOverviewLoading"
            @click="manualRefresh"
          >
            <AppIcon name="sync" :size="14" />
          </button>
        </div>

        <div class="ai-summary-strip">
          <div class="ai-summary-metric">
            <span class="ai-summary-k">今日合计 Token</span>
            <span class="ai-summary-v">
              {{ aiTodayTotalTokens != null ? formatTokenCount(aiTodayTotalTokens) : '—' }}
            </span>
          </div>
          <div v-if="aiTodayTotalCostUsd != null" class="ai-summary-metric ai-summary-metric-end">
            <span class="ai-summary-k">Codex 估算</span>
            <span class="ai-summary-v">{{ formatUsageCost(aiTodayTotalCostUsd) }}</span>
          </div>
        </div>

        <div class="ai-cards">
          <button
            v-for="item in aiOverviewPlatforms"
            :key="item.id"
            class="ai-card"
            type="button"
            @click="goPlatform(item.routeName)"
          >
            <div class="ai-card-head">
              <div class="ai-card-name-row">
                <AppIcon :name="item.id === 'codex' ? 'sidebarCodex' : 'terminal'" :size="14" />
                <span class="ai-card-name">{{ item.name }}</span>
                <span v-if="item.envBadge" class="ai-card-env">{{ item.envBadge }}</span>
              </div>
              <span class="ai-card-today">
                {{ item.todayTokens != null ? formatTokenCount(item.todayTokens) : '暂无用量' }}
              </span>
            </div>

            <div class="ai-card-account">
              <span class="ai-account-text">{{ item.accountLabel ?? '未检测到当前账号' }}</span>
              <AppIcon class="ai-card-arrow" name="arrowRight" :size="12" />
            </div>

            <div v-if="item.windows.length" class="ai-bars">
              <div v-for="win in item.windows" :key="win.id" class="ai-bar-row">
                <div class="ai-bar-meta">
                  <span class="ai-bar-label">{{ win.label }}</span>
                  <span class="ai-bar-right">
                    <span v-if="win.resetText" class="ai-bar-reset">{{ win.resetText }}</span>
                    <span class="ai-bar-pct" :class="{ 'is-low': win.low }">{{ win.percentage }}%</span>
                  </span>
                </div>
                <div class="ai-bar-track">
                  <div
                    class="ai-bar-fill"
                    :class="{ 'is-low': win.low }"
                    :style="{ width: `${Math.max(0, Math.min(100, win.percentage))}%` }"
                  ></div>
                </div>
              </div>
            </div>

            <div v-else-if="item.error" class="ai-card-empty is-error">{{ item.error }}</div>
            <div v-else class="ai-card-empty">
              {{ aiOverviewLoading ? '正在读取额度…' : '暂无配额窗口数据' }}
            </div>
          </button>
        </div>

        <div class="ai-panel-actions">
          <button class="ai-action-btn" type="button" @click="copySummary">
            <AppIcon name="copy" :size="13" />
            <span>复制摘要</span>
          </button>
          <button v-if="moduleFlags.codex" class="ai-action-btn" type="button" @click="toggleHud">
            <AppIcon name="panel" :size="13" />
            <span>{{ hudEnabled ? '隐藏挂件' : '显示挂件' }}</span>
          </button>
        </div>
      </div>
    </PopoverMenu>
  </template>
</template>

<style scoped>
.ai-overview-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 24px;
  padding: 0 9px;
  margin-right: 4px;
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  color: var(--text-secondary);
  background: var(--chip-bg);
  font: inherit;
  font-size: var(--text-xs);
  font-variant-numeric: tabular-nums;
  cursor: pointer;
  pointer-events: auto;
  transition: border-color 140ms var(--ease-out, ease), color 140ms var(--ease-out, ease), background-color 140ms var(--ease-out, ease);
}

.ai-overview-pill:hover,
.ai-overview-pill.is-open {
  border-color: var(--border-hi);
  color: var(--text);
}

.ai-overview-pill.is-severe {
  border-color: var(--warning);
  color: var(--text);
}

.ai-pill-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--accent);
  flex-shrink: 0;
}

.ai-pill-dot.is-severe {
  background: var(--warning);
}

.ai-pill-label {
  white-space: nowrap;
}

.ai-panel {
  padding: 10px 12px 12px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.ai-panel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.ai-panel-title-wrap {
  display: flex;
  align-items: baseline;
  gap: 6px;
  min-width: 0;
}

.ai-panel-title {
  color: var(--text);
  font-size: 13px;
  font-weight: var(--weight-semibold);
}

.ai-panel-updated {
  color: var(--text-3);
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}

.ai-refresh-btn {
  width: 24px;
  height: 24px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background-color 140ms var(--ease-out, ease), color 140ms var(--ease-out, ease);
}

.ai-refresh-btn:hover:not(:disabled) {
  background: var(--hover-bg);
  color: var(--text);
}

.ai-refresh-btn:disabled {
  opacity: 0.6;
  cursor: default;
}

.ai-refresh-btn.is-spinning :deep(svg) {
  animation: ai-spin 1s linear infinite;
}

.ai-summary-strip {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 10px;
  border-radius: var(--radius-md);
  background: var(--chip-bg);
  border: 1px solid var(--border);
}

.ai-summary-metric {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.ai-summary-metric-end {
  align-items: flex-end;
}

.ai-summary-k {
  color: var(--text-3);
  font-size: 11px;
}

.ai-summary-v {
  color: var(--text);
  font-size: 15px;
  font-weight: var(--weight-semibold);
  font-variant-numeric: tabular-nums;
}

.ai-cards {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.ai-card {
  width: 100%;
  text-align: left;
  padding: 9px 10px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border);
  background: transparent;
  color: inherit;
  font: inherit;
  cursor: pointer;
  display: flex;
  flex-direction: column;
  gap: 6px;
  transition: border-color 140ms var(--ease-out, ease), background-color 140ms var(--ease-out, ease);
}

.ai-card:hover {
  border-color: var(--border-hi);
  background: var(--hover-bg);
}

.ai-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.ai-card-name-row {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--text);
  font-size: 12.5px;
  font-weight: var(--weight-semibold);
  min-width: 0;
}

.ai-card-env {
  padding: 1px 5px;
  border-radius: var(--radius-pill);
  background: var(--chip-bg);
  border: 1px solid var(--border);
  color: var(--text-muted);
  font-size: 10px;
  font-weight: 500;
  white-space: nowrap;
}

.ai-card-today {
  color: var(--text-secondary);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.ai-card-account {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  color: var(--text-muted);
  font-size: 11.5px;
}

.ai-account-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ai-card-arrow {
  flex-shrink: 0;
  opacity: 0.65;
}

.ai-bars {
  display: flex;
  flex-direction: column;
  gap: 5px;
  margin-top: 2px;
}

.ai-bar-row {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.ai-bar-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  font-size: 11px;
}

.ai-bar-label {
  color: var(--text-secondary);
}

.ai-bar-right {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-variant-numeric: tabular-nums;
}

.ai-bar-reset {
  color: var(--text-3);
}

.ai-bar-pct {
  color: var(--text);
  font-weight: var(--weight-semibold);
}

.ai-bar-pct.is-low {
  color: var(--warning);
}

.ai-bar-track {
  height: 4px;
  border-radius: var(--radius-pill);
  background: var(--border);
  overflow: hidden;
}

.ai-bar-fill {
  height: 100%;
  border-radius: var(--radius-pill);
  background: var(--accent);
  transition: width 180ms var(--ease-out, ease);
}

.ai-bar-fill.is-low {
  background: var(--warning);
}

.ai-card-empty {
  color: var(--text-3);
  font-size: 11.5px;
}

.ai-card-empty.is-error {
  color: var(--danger);
}

.ai-panel-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  padding-top: 2px;
}

.ai-action-btn {
  flex: 1;
  height: 28px;
  padding: 0 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--chip-bg);
  color: var(--text-secondary);
  font: inherit;
  font-size: 11.5px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  cursor: pointer;
  transition: border-color 140ms var(--ease-out, ease), color 140ms var(--ease-out, ease), background-color 140ms var(--ease-out, ease);
}

.ai-action-btn:hover {
  border-color: var(--border-hi);
  background: var(--hover-bg);
  color: var(--text);
}

@keyframes ai-spin {
  from { transform: rotate(0deg); }
  to { transform: rotate(360deg); }
}
</style>
