<script setup lang="ts">
import { computed } from 'vue'
import type { Entry } from '../../types'
import { avatarHue, brandInitials } from '../../utils/avatar'
import { splitUrlHostPath } from '../../utils/format'

const props = defineProps<{ entry: Entry }>()

const identity = computed(() => {
  const { name, url } = props.entry
  const host = url ? splitUrlHostPath(url).host.toLowerCase() : ''
  if (/(^|\.)github\.com(?::\d+)?$/.test(host)) return { label: 'GH', brand: 'github' }
  if (/(^|\.)cloudflare\.com(?::\d+)?$/.test(host)) return { label: 'CF', brand: 'cloudflare' }
  if (/\bpostgres(?:ql)?\b/i.test(name)) return { label: 'PG', brand: 'postgres' }
  return { label: brandInitials(name), brand: '', color: avatarHue(host || name) }
})
</script>

<template>
  <span class="brand-tile" :data-brand="identity.brand" :style="{ '--entry-brand': identity.color }" aria-hidden="true">{{ identity.label }}</span>
</template>

<style scoped>
.brand-tile[data-brand="github"] { --entry-brand-background: linear-gradient(135deg, #24292f, #4b5563); }
.brand-tile[data-brand="cloudflare"] { --entry-brand-background: linear-gradient(135deg, #f38020, #ea580c); }
.brand-tile[data-brand="postgres"] { --entry-brand-background: linear-gradient(135deg, #336791, #1d4ed8); }
</style>
