<script setup lang="ts">
import type { IconName } from '../../utils/icons'
import AppIcon from './AppIcon.vue'
defineProps<{ icon: IconName }>()
</script>

<template>
  <span class="empty-illustration" aria-hidden="true">
    <svg viewBox="0 0 144 96" fill="none" stroke-linecap="round" stroke-linejoin="round">
      <ellipse cx="72" cy="83" rx="51" ry="5" fill="currentColor" opacity=".08" />
      <g stroke="currentColor">
        <path d="M23 42h8m-4-4v8m88 7h6m-3-3v6M37 69h-9m84 7h13" opacity=".5" />
        <path d="M110 13q0 7 7 7-7 0-7 7 0-7-7-7 7 0 7-7Z" fill="var(--accent-soft)" />
        <circle cx="30" cy="22" r="2.2" opacity=".5" />
      </g>
      <g transform="rotate(-13 66 51)">
        <rect x="41" y="18" width="49" height="60" rx="7" fill="var(--surface)" />
        <rect x="41" y="18" width="49" height="60" rx="7" stroke="currentColor" stroke-opacity=".32" fill="var(--accent-soft)" />
      </g>
      <rect x="52" y="15" width="50" height="65" rx="7" fill="var(--stage-bg)" stroke="currentColor" stroke-opacity=".7" stroke-width="1.5" />
      <path d="M64 59h26m-26 7h17" stroke="currentColor" stroke-opacity=".45" stroke-width="2.5" />
    </svg>
    <AppIcon :name="icon" :size="23" />
  </span>
</template>

<style scoped>
.empty-illustration { display: block; width: 144px; height: 96px; margin-inline: auto; flex-shrink: 0; position: relative; color: var(--text-brand); pointer-events: none; }
.empty-illustration > :first-child { display: block; width: 100%; height: 100%; }
.empty-illustration > :last-child { position: absolute; left: 66px; top: 27px; }
@media (max-height: 480px) { .empty-illustration { display: none; } }
</style>
