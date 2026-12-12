<script setup lang="ts">
import { computed } from 'vue'
import { normalizeSearch } from '../../utils/search'

const props = defineProps<{ text: string; terms: string[] }>()

// 只对当前展示的短文本标色。归一化改变长度时保留原文，避免在错误的位置断字。
const parts = computed(() => {
  if (!props.terms.length) return []
  const normalized = normalizeSearch(props.text)
  if (normalized.length !== props.text.length) return []
  const ranges = props.terms.map(term => ({ start: normalized.indexOf(term), length: term.length }))
    .filter(range => range.start >= 0)
    .sort((a, b) => a.start - b.start || b.length - a.length)
  const result: { plain: string; hit: string }[] = []
  let cursor = 0
  for (const { start, length } of ranges) {
    if (start < cursor) continue
    result.push({ plain: props.text.slice(cursor, start), hit: props.text.slice(start, start + length) })
    cursor = start + length
  }
  if (cursor) result.push({ plain: props.text.slice(cursor), hit: '' })
  return result
})
</script>

<template>
  <template v-if="parts.length">
    <template v-for="(part, i) in parts" :key="i">{{ part.plain }}<mark v-if="part.hit">{{ part.hit }}</mark></template>
  </template>
  <template v-else>{{ text }}</template>
</template>

<style scoped>
mark { background: none; color: var(--text-brand); font-weight: 600; }
</style>
