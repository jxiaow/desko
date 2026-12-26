<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { size, type ScanProgress } from '../../services/api/disk'
import { category, type Step } from './cleanupPlan'
import CleanupMotion from './CleanupMotion.vue'

export interface CleanupStatus {
  total: number
  processed: number
  kind: string
  bytes: number
  steps?: Step[]
  indeterminate?: boolean
  result?: { skipped: number; change?: number; errors?: number }
}

export interface CompactStatus {
  trim?: boolean
  distro: string
  before?: number
  after?: number
  done?: boolean
}

const props = defineProps<{
  status: CleanupStatus | CompactStatus | { drive: string; processed: number; cancelling: boolean; progress:ScanProgress }
  message: string
  failures: { path: string; reason: string }[]
  retryable: boolean
}>()
defineEmits<{ cancel: []; back: []; retry: []; browse: [] }>()
const scan = computed(() => ('drive' in props.status ? props.status : undefined))
const compact = computed(() => ('distro' in props.status ? props.status : undefined))
const cleanup = computed(() => ('total' in props.status ? props.status : undefined))
const result = computed(() => cleanup.value?.result)
const compactFreed = computed(() => {
  const c = compact.value
  if (!c?.done || c.before == null || c.after == null) return undefined
  return c.before - c.after
})
const compactNoGain = computed(() => !!compact.value?.done && (compactFreed.value ?? 0) <= 0)
const isDone = computed(() => !!result.value || !!compact.value?.done)
const isWarning = computed(() => !!result.value?.skipped || !!result.value?.errors || compactNoGain.value)
const fraction = computed(() => (cleanup.value ? cleanup.value.processed / cleanup.value.total : 0))
const gained = computed(() => result.value?.change)
const found = computed(() => Object.values(scan.value?.progress.totals ?? {}).reduce((a,b)=>a+b,0))
const steps = computed<Step[]>(() => {
  if (!scan.value) return cleanup.value?.steps ?? []
  const {totals,guest} = scan.value.progress
  const byType = new Map(['系统临时文件','应用缓存','开发环境缓存','日志与诊断'].map(label=>[label,0]))
  for (const [kind,bytes] of Object.entries(totals)) {
    const label = category(kind)
    byType.set(label,(byType.get(label) ?? 0)+bytes)
  }
  const rows:Step[] = [...byType].map(([title,n]) => ({
    title, detail:n ? size(n) : guest ? '无匹配' : '扫描中', state:guest ? 'done' : 'active',
  }))
  rows.push({title:'临时目录与安装残留',detail:guest ? (scan.value.progress.folders ?? 0)+' 个目录' : '核对目录',state:guest ? 'done':'active'})
  rows.push({title:'WSL Linux 子系统',detail:guest || '等待检测',state:guest ? 'active' : 'waiting'})
  return rows
})
const taskList = ref<HTMLElement>()
watch(() => steps.value.find(s => s.state === 'active')?.title, () => {
  const list = taskList.value
  if (!list || scan.value) return
  const active = list.querySelector<HTMLElement>('.active')
  if (!active) {
    list.scrollTop = 0
    return
  }
  const bottom = active.offsetTop + active.offsetHeight
  if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight
}, { flush: 'post' })
</script>
<template>
  <div class="stage" :class="{ done: isDone, 'has-warning': isWarning, detailed: steps.length }">
    <div class="center">
      <CleanupMotion
        :scanning="!!scan || !!cleanup?.indeterminate || (!!compact && !compact.done)"
        :fraction="fraction"
        :done="isDone"
        :warning="isWarning"
      />
      <div
        v-if="scan"
        class="readout scanning"
        role="progressbar"
        aria-label="扫描进度"
        :aria-valuetext="'已检查 ' + scan.processed + ' 项'"
      >
        <strong>{{ found ? size(found) : scan.processed.toLocaleString() }}</strong>
        {{ found ? '已发现候选文件' : '已检查项目' }}
      </div>
      <div
        v-else-if="compact && !compact.done"
        class="readout scanning"
        role="progressbar"
        aria-label="WSL 虚拟磁盘压缩中"
        :aria-valuetext="'正在压缩 ' + compact.distro"
      >
        <strong>WSL 2</strong>
        正在整理空间
      </div>
      <div v-else-if="compact && compact.done" class="readout">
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
          <path :d="compactNoGain ? 'M24 8v22m0 8v1' : 'M6 24l12 12L42 11'" />
        </svg>
        <strong>{{ compactFreed != null && compactFreed > 0 ? size(compactFreed) : size(compact.after ?? 0) }}</strong>
        {{ compactFreed != null && compactFreed > 0 ? '已回收虚拟磁盘空间' : '当前虚拟磁盘占用' }}
      </div>
      <div
        v-else-if="cleanup && !result"
        class="readout"
        role="progressbar"
        aria-label="清理进度"
        :aria-valuenow="cleanup.processed"
        :aria-valuemax="cleanup.total"
        aria-valuemin="0"
      >
        <strong>{{ cleanup.indeterminate ? cleanup.processed + ' / ' + cleanup.total : Math.floor(fraction * 100) + '%' }}</strong>
        {{ cleanup.indeterminate ? '已处理任务' : cleanup.processed.toLocaleString() + ' / ' + cleanup.total.toLocaleString() + ' 个文件' }}
      </div>
      <div v-else-if="cleanup && result" class="readout">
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
          <path :d="isWarning ? 'M24 8v22m0 8v1' : 'M6 24l12 12L42 11'" />
        </svg>
        <strong>{{ gained == null ? size(cleanup.bytes) : size(Math.abs(gained)) }}</strong>
        {{ gained == null ? '已删除文件大小' : gained < 0 ? '可用空间减少' : '可用空间增加' }}
      </div>
    </div>
    <div v-if="scan" class="summary">
      <h2>{{ scan.cancelling ? '正在取消扫描' : '正在扫描 ' + scan.drive }}</h2>
      <p>{{ message || ('已检查 ' + scan.processed.toLocaleString() + ' 项 · ' + (scan.progress.guest ? '正在分析 '+scan.progress.guest : '正在核对文件和目录，最终结果以扫描完成为准')) }}</p>
    </div>
    <div v-else-if="compact && !compact.done" class="summary">
      <h2>正在压缩 {{ compact.distro }} 虚拟磁盘</h2>
      <p v-if="compact.trim">深度压缩会依次同步文件、执行 TRIM、停止所选发行版并压缩虚拟磁盘。</p>
      <p>压缩可能持续数分钟，期间请勿启动 WSL、退出 Desko 或关闭电脑。</p>
    </div>
    <div v-else-if="compact && compact.done" class="summary report" role="status">
      <h2>{{ compactFreed != null && compactFreed > 0 ? '虚拟磁盘压缩完成' : '压缩已完成，未释放额外空间' }}</h2>
      <p v-if="compact.before != null && compact.after != null">
        {{ compact.distro }} · {{ size(compact.before) }} → {{ size(compact.after) }}
        <template v-if="compactFreed != null && compactFreed > 0">（释放 {{ size(compactFreed) }}）</template>
      </p>
      <p v-else>{{ message }}</p>
      <p v-if="compact.trim">已执行 TRIM。以上数值按 Windows 实际占用计算，Linux 内部的空闲空间可能无法全部回收。</p>
      <div class="buttons">
        <button class="btn-primary" @click="$emit('back')">返回磁盘空间</button>
      </div>
    </div>
    <div v-else-if="cleanup && !result" class="summary">
      <h2>
        {{
          cleanup.processed === cleanup.total
            ? '正在核对磁盘容量'
            : cleanup.indeterminate ? '正在执行 · ' + cleanup.kind
            : cleanup.kind
              ? '正在清理' + cleanup.kind
              : '正在检查所选文件'
        }}
      </h2>
      <p v-if="!cleanup.indeterminate">已清理 {{ size(cleanup.bytes) }}</p>
      <p v-else>请勿关闭应用，压缩期间请勿启动 WSL。</p>
    </div>
    <div v-else-if="result" class="summary report" role="status">
      <h2>{{ result.skipped ? '有 ' + result.skipped + ' 个文件未删除' : result.errors ? '清理结束，部分任务未完成' : '清理完成' }}</h2>
      <p>{{ message }}</p>
      <div v-if="failures.length" class="reasons">
        <div v-for="item in failures" :key="item.path">
          <span>{{ item.path }}</span><b>{{ item.reason }}</b>
        </div>
      </div>
    </div>
    <div v-if="steps.length" ref="taskList" class="steps" :class="{ inventory: scan }" role="group" aria-label="任务进度">
      <div v-for="row in steps" :key="row.title" :class="row.state">
        <i aria-hidden="true">{{ row.state==='done' ? '✓' : row.state==='warning' ? '!' : '' }}</i>
        <span>{{ row.title }}</span><b>{{ row.detail || (row.state==='waiting' ? '等待中' : '执行中') }}</b>
      </div>
    </div>
    <div v-if="scan" class="buttons">
      <button class="btn-secondary" :disabled="scan.cancelling" @click="$emit('cancel')">取消扫描</button>
    </div>
    <div v-else-if="result" class="buttons">
      <button class="btn-secondary" @click="$emit('back')">返回列表</button>
      <button v-if="retryable" class="btn-primary" @click="$emit('retry')">重试失败项</button>
      <button v-else class="btn-primary" @click="$emit('browse')">查看目录</button>
    </div>
  </div>
</template>
<style scoped>
.stage {
  --tone: #529dff;
  --gap: clamp(12px, 2.5vh, 24px);
  height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: safe center;
  text-align: center;
  color: var(--text-secondary);
  animation: appear 0.28s ease-out;
}
.stage.done { --tone: #26bc99; }
.stage.has-warning { --tone: var(--warning); }
.center {
  position: relative;
  flex: none;
  display: grid;
  place-items: center;
  width: 100%;
  height: clamp(256px, 49vh, 420px);
  background: radial-gradient(ellipse 48% 50% at center, color-mix(in srgb, var(--tone) 15%, transparent) 20%, transparent);
}
.center canvas { mask-image: linear-gradient(transparent, black 7% 93%, transparent); }
/* Keep the canvas on the workspace axis. Only the inventory splits into columns. */
.detailed .center { height: clamp(218px, 42vh, 390px); }
.detailed.done .center { height: clamp(218px, 37vh, 340px); }
.readout {
  position: relative;
  display: grid;
  justify-items: center;
  font-size: 13px;
  line-height: 1.5;
}
strong {
  font-size: clamp(36px, 6.5vh, 54px);
  color: var(--text);
  line-height: 1.3;
  letter-spacing: -0.025em;
}
.scanning strong, .done strong { font-size: clamp(22px, 4vh, 34px); }
svg { color: var(--tone); width: clamp(28px, 5vh, 44px); height: auto; }
path { stroke-dasharray: 80; animation: tick 0.5s ease-out; }
.summary {
  flex: none;
  width: min(100%, 680px);
  overflow-wrap: anywhere;
  text-wrap: balance;
}
h2 {
  font-size: clamp(18px, 3vh, 22px);
  color: var(--text);
  line-height: 1.35;
}
p { line-height: 1.6; margin-top: 6px; }
.report { animation: appear 0.3s ease-out; }
.steps {
  position: relative;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  width: min(100%, 640px);
  min-height: 64px;
  margin-top: var(--gap);
  overflow-y: auto;
  overscroll-behavior: contain;
  border-block: 1px solid var(--border-subtle);
  text-align: left;
}
.inventory {
  width: min(100%, 564px);
  grid-template-columns: repeat(2, minmax(0, 1fr));
  column-gap: clamp(22px, 5vw, 52px);
}
.steps > div {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: clamp(5px, 1vh, 10px) 2px;
  line-height: 1.5;
  overflow-wrap: anywhere;
}
.steps > div + div { border-top: 1px solid var(--border-subtle); }
.inventory > div:nth-child(2) { border-top: 0; }
.steps span { flex: 1; }
.steps b {
  max-width: 63%;
  font-weight: 500;
  color: var(--text);
  text-align: right;
}
.steps i {
  flex: none;
  width: 14px;
  height: 14px;
  display: grid;
  place-items: center;
  line-height: 1;
  font-style: normal;
  font-weight: 600;
  color: var(--text-brand);
}
.steps .active i::before, .steps .waiting i::before {
  content: '';
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: currentColor;
}
.steps .active b { color: var(--text-brand); }
.steps .waiting, .steps .waiting i, .steps .waiting b { color: var(--text-muted); }
.steps .warning, .steps .warning i, .steps .warning b { color: var(--warning); }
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
.reasons span { user-select: text; }
.reasons b { color: var(--warning); }
.buttons {
  flex: none;
  display: flex;
  justify-content: center;
  gap: 12px;
  margin-top: var(--gap);
}
.buttons button {
  min-height: 32px;
  border-radius: 22px;
  padding: 6px 22px;
}
@media (max-height: 640px) {
  .stage { --gap: 10px; }
  .steps > div { padding-block: 4px; }
  .detailed .center { height: 39vh; min-height: 218px; }
}
@media (max-width: 720px) {
  .inventory { grid-template-columns: minmax(0, 1fr); }
  .inventory > div:nth-child(2) { border-top: 1px solid var(--border-subtle); }
}
@keyframes appear {
  from { opacity: 0; transform: translateY(6px); }
}
@keyframes tick {
  from { stroke-dashoffset: 80; }
}
@media (prefers-reduced-motion: reduce) {
  .stage, .report, path { animation: none; }
}
</style>
