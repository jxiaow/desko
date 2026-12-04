<script setup lang="ts">
import { computed } from 'vue'
import { icons, type IconName } from '../../utils/icons'

const props = withDefaults(defineProps<{
  name: IconName
  size?: number
  filled?: boolean
}>(), {
  size: 16,
  filled: false,
})

// 有专用实心母版的（当前只有星标）走 Solar Round Bold 实心件；其余仍靠 fill/stroke 反相。
const markup = computed(() => {
  const solid = `${props.name}Filled` as IconName
  return props.filled && solid in icons ? icons[solid] : icons[props.name]
})
const strokeWidth = computed(() => props.size <= 14 ? 1.85 : 1.75)
</script>

<template>
  <svg
    :width="props.size"
    :height="props.size"
    viewBox="0 0 24 24"
    :fill="props.filled ? 'currentColor' : 'none'"
    :stroke="props.filled ? 'none' : 'currentColor'"
    :stroke-width="strokeWidth"
    stroke-linecap="round"
    stroke-linejoin="round"
    :data-icon="props.name"
    aria-hidden="true"
    shape-rendering="geometricPrecision"
    style="display: block; flex-shrink: 0"
    v-html="markup"
  />
</template>
