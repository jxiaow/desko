<script setup lang="ts">
import { computed } from 'vue'
import OptionSelect from '../shared/OptionSelect.vue'
import { changes, size, used, type Snapshot } from '../../services/api/disk'

const props = defineProps<{
  history: Snapshot[]
  period: number
  baseline: number
}>()

const emit = defineEmits<{
  'update:period': [value: number]
  'update:baseline': [value: number]
}>()

const latest = computed(() => props.history[0])
const prior = computed(() => props.history[props.baseline])
const series = computed(() =>
  props.history.filter(s => s.at >= Date.now() - props.period * 86400000).reverse(),
)
const first = computed(() => (series.value.length > 1 ? series.value[0] : undefined))

const delta = (n: number) => (n > 0 ? '+' : '') + size(n)
const time = (at: number) => new Date(at).toLocaleString('zh-CN', { hour12: false })

const points = computed(() => {
  if (!latest.value || !series.value.length) return []
  const values = series.value.map(used)
  const low = Math.min(...values)
  const range = Math.max(...values) - low
  return values.map((value, i) => [
    ((series.value[i].at - series.value[0].at) * 900) /
      Math.max(1, latest.value.at - series.value[0].at),
    range ? 102 - ((value - low) * 92) / range : 56,
  ])
})

const currentChanges = computed(() =>
  latest.value && prior.value
    ? {
        folders: changes(latest.value, prior.value, 'folders'),
        caches: changes(latest.value, prior.value, 'caches'),
      }
    : { folders: [], caches: [] },
)

const biggestChange = computed(
  () => [...currentChanges.value.folders].sort((a, b) => Math.abs(b[1]) - Math.abs(a[1]))[0],
)
</script>

<template>
  <p v-if="!latest">点击「开始扫描」生成首份磁盘快照。扫描只读取文件属性，不删除文件。</p>
  <template v-else>
    <section>
      <div class="heading">
        <h3>已用空间趋势</h3>
        <OptionSelect
          aria-label="历史周期"
          :model-value="period"
          @update:model-value="emit('update:period', Number($event))"
          :options="[1, 7, 30].map(value => ({ value, label: '近 ' + value + ' 天' }))"
        />
      </div>
      <template v-if="first">
        <div class="line">
          <span>{{ time(first.at) }} · {{ size(used(first)) }}</span>
          <span>{{ time(latest.at) }} · {{ size(used(latest)) }}</span>
        </div>
        <svg viewBox="0 0 900 112" role="img" aria-label="按扫描时间显示已用空间">
          <polyline
            :points="points.map(p => p.join(',')).join(' ')"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
          />
          <circle v-for="([x, y], i) in points" :key="i" :cx="x" :cy="y" r="4" fill="currentColor">
            <title>{{ time(series[i].at) }} · {{ size(used(series[i])) }}</title>
          </circle>
        </svg>
      </template>
      <p v-else>此时间段至少需要两次扫描才能比较空间变化。快照仅保存在本机。</p>
    </section>

    <section>
      <h3>与最新快照对比 · 每盘保留最近 90 次扫描</h3>
      <template v-if="prior">
        <OptionSelect
          aria-label="选择对比快照"
          :model-value="baseline"
          @update:model-value="emit('update:baseline', Number($event))"
          :options="history.slice(1).map((s, i) => ({ value: i + 1, label: time(s.at) + ' · ' + size(used(s)) }))"
          :menu-width="302"
        />
        <div class="guide history">
          <div>
            <h3>已用空间净变化 {{ delta(used(latest) - used(prior)) }}</h3>
            {{ time(prior.at) }} 至 {{ time(latest.at) }}
            <div v-if="biggestChange">
              可比较的目录中，{{ biggestChange[0] }} 变化最大，{{ biggestChange[1] > 0 ? '增加' : '减少' }}
              {{ size(Math.abs(biggestChange[1])) }}。
            </div>
          </div>
        </div>
        <p>
          仅比较两次都记录的路径。
          <template v-if="currentChanges.caches.length">缓存已计入所在目录，请勿重复相加。</template>
        </p>
        <template
          v-for="key in currentChanges.caches.length ? (['folders', 'caches'] as const) : (['folders'] as const)"
          :key="key"
        >
          <h3>{{ key === 'folders' ? '目录变化' : '缓存变化' }}</h3>
          <div v-for="[path, bytes] in currentChanges[key]" :key="path" class="row">
            <span>{{ path }}</span>
            <small>{{ size(prior[key][path]) }} → {{ size(latest[key][path]) }}</small>
            <strong>{{ delta(bytes) }}</strong>
          </div>
          <p v-if="!currentChanges[key].length">无可比较的变化</p>
        </template>
      </template>
      <p v-else>再次扫描后可对比两次快照。</p>
    </section>
  </template>
</template>

<style scoped>
section {
  min-width: 0;
  padding: 16px;
  margin-bottom: 14px;
  border-radius: 10px;
  border: 1px solid var(--border);
  background: var(--bg-surface);
}
.guide,
.heading {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}
.heading {
  justify-content: space-between;
  margin-bottom: 12px;
}
.heading h3 {
  margin: 0;
}
.guide {
  border: 1px solid color-mix(in srgb, var(--accent) 24%, var(--border));
  background: linear-gradient(112deg, var(--accent-soft), var(--bg-surface));
  padding: 10px 14px;
  border-radius: 10px;
  color: var(--text-secondary);
  line-height: 1.5;
}
.guide > div {
  flex: 1 1 250px;
  overflow-wrap: anywhere;
}
.guide h3 {
  margin: 0 0 3px;
  color: var(--text);
}
.history {
  margin-top: 14px;
}
.line,
.row {
  display: flex;
  align-items: center;
  gap: 10px;
}
.line {
  margin: 16px 0;
  justify-content: space-between;
  flex-wrap: wrap;
  color: var(--text-muted);
}
svg[role='img'] {
  color: var(--accent);
  display: block;
  width: 98%;
  margin: 16px auto;
  overflow: visible;
}
h3 {
  font-size: var(--text-base);
  margin: 0 0 12px;
}
.row + h3,
p + h3 {
  margin-top: 20px;
}
.row {
  min-height: 40px;
  padding: 9px 0;
  border-bottom: 1px solid var(--border-subtle);
}
.row span {
  flex: 1;
  min-width: 0;
  user-select: text;
  overflow-wrap: anywhere;
}
.row strong {
  font-weight: 500;
}
small {
  color: var(--text-muted);
  font-size: var(--text-xs);
  line-height: 1.6;
}
.row small {
  display: block;
  margin-top: 4px;
}
p {
  color: var(--text-secondary);
  line-height: 1.7;
  margin: 12px 0;
  overflow-wrap: anywhere;
}
</style>
