<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{
  timestamp: number | null
  now: number
  compact?: boolean
  inline?: boolean
  unit?: 'clock' | 'date'
  full?: boolean
  resetCredits?: number
}>()
const date = computed(() => {
  if (!props.timestamp || !Number.isFinite(props.timestamp)) return null
  const value = new Date(props.timestamp * 1000)
  return Number.isFinite(value.getTime()) ? value : null
})
const pad = (value: number) => String(value).padStart(2, '0')
const absolute = computed(() => {
  const value = date.value
  return value ? `${value.getFullYear()}-${pad(value.getMonth() + 1)}-${pad(value.getDate())} ${pad(value.getHours())}:${pad(value.getMinutes())}` : ''
})
const shortTime = computed(() => {
  if (!date.value) return ''
  if (props.inline && props.unit) {
    const today = new Date(props.now)
    const sameDay = date.value.toDateString() === today.toDateString()
    const time = sameDay ? absolute.value.slice(-5)
      : date.value.getFullYear() === today.getFullYear() ? absolute.value.slice(5) : absolute.value
    return time + ' 重置'
  }
  if (props.unit === 'clock') return `${absolute.value.slice(-5)} 重置`
  if (props.unit === 'date') return `${absolute.value.slice(5, 10)} 重置`
  return absolute.value.slice(5)
})
const minutesUntilReset = computed(() => date.value ? Math.ceil((date.value.getTime() - props.now) / 60000) : 0)
const relative = computed(() => {
  const minutes = minutesUntilReset.value
  if (minutes <= 0) return '已到重置时间，等待刷新'
  const hours = Math.floor(minutes / 60)
  if (hours >= 24) return `${Math.floor(hours / 24)} 天${hours % 24 ? ` ${hours % 24} 小时` : ''}后重置`
  if (hours) return `${hours} 小时${minutes % 60 ? ` ${minutes % 60} 分钟` : ''}后重置`
  return `${minutes} 分钟后重置`
})
const countdown = computed(() => {
  const minutes = minutesUntilReset.value
  if (minutes <= 0) return '待刷新'
  const hours = Math.floor(minutes / 60)
  if (hours >= 24) return `${Math.floor(hours / 24)} 天后`
  const rest = minutes % 60
  return [hours ? `${hours}h` : '', rest ? `${rest}m` : ''].filter(Boolean).join(' ') + ' 后'
})
const creditsTip = computed(() => props.resetCredits ? ` · 可重置 ${props.resetCredits} 次` : '')
</script>

<template>
  <span class="q-when" :class="{ compact: compact || inline }">
    <time v-if="(compact || inline) && date" class="q-reset-at" :datetime="date.toISOString()" :title="`重置 ${absolute} · ${relative}${creditsTip}`">{{ shortTime }}<span v-if="inline">（{{ countdown }}）</span></time>
    <template v-else-if="date">
      <time class="q-reset-at" :datetime="date.toISOString()" :title="`本地时间：${absolute}`">重置 {{ absolute }}</time>
      <span class="q-reset-relative">（{{ relative }}）</span>
    </template>
    <span v-else :title="`${full ? '额度已满' : '尚未提供重置时间'}${creditsTip}`">{{ full ? '满额' : '尚未提供重置时间' }}</span>
  </span>
</template>

<style scoped>
.q-when { display: block; white-space: nowrap; font-size: var(--text-xs); line-height: 1.5; }
.q-when.compact { overflow: hidden; text-overflow: ellipsis; color: var(--text-3); }
.q-reset-at { color: inherit; font-variant-numeric: tabular-nums; }
.q-reset-relative, .q-when > span:only-child { color: var(--text-muted); }
</style>
