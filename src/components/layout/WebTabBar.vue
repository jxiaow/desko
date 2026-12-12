<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import { isModuleEnabled } from '../../modules/state'
import { moduleById, modulePath, type ModuleId } from '../../modules/registry'
import AppIcon from '../shared/AppIcon.vue'

defineProps<{ moreOpen: boolean }>()
const emit = defineEmits<{ more: [] }>()
const route = useRoute()
const primary = [
  { id: 'notes', label: '笔记' },
  { id: 'entries', label: '收藏' },
  { id: 'codex', label: 'Codex' },
] as const satisfies ReadonlyArray<{ id: ModuleId; label: string }>
const visible = computed(() => primary.filter(item => isModuleEnabled(item.id)))
const moreSelected = computed(() => !visible.value.some(item => modulePath(item.id) === route.path))
</script>

<template>
  <nav class="web-tabbar" aria-label="底部导航">
    <router-link v-for="item in visible" :key="item.id" :to="modulePath(item.id)" class="web-tabbar-item"
      :aria-current="route.path === modulePath(item.id) ? 'page' : undefined">
      <AppIcon :name="moduleById(item.id).icon" :size="19" /><span>{{ item.label }}</span>
    </router-link>
    <button class="web-tabbar-item" type="button" :class="{ 'more-selected': moreSelected || moreOpen }"
      aria-haspopup="dialog" aria-controls="web-module-navigation" :aria-expanded="moreOpen" @click="emit('more')">
      <AppIcon name="navMenu" :size="19" /><span>更多</span>
    </button>
  </nav>
</template>

<style scoped>
.web-tabbar { display: none; }
@media (max-width: 760px) {
  .web-tabbar {
    flex: none;
    display: flex;
    align-items: stretch;
    height: calc(54px + env(safe-area-inset-bottom));
    padding: 0 env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left);
    background: var(--stage-bg);
    border-top: 1px solid var(--border);
  }
  .web-tabbar-item {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    justify-content: center;
    align-items: center;
    position: relative;
    min-width: 0;
    gap: 4px;
    padding: 0 4px;
    border: 0;
    background: transparent;
    color: var(--text-3);
    font: 500 var(--text-xs) var(--font-ui);
    line-height: 16px;
    white-space: nowrap;
    text-decoration: none;
    cursor: pointer;
  }
  .web-tabbar-item:is([aria-current="page"], .more-selected) { color: var(--text-brand); font-weight: 600; }
  .web-tabbar-item:is([aria-current="page"], .more-selected)::before {
    content: '';
    position: absolute;
    inset-block-start: 0;
    width: 32px;
    height: 3px;
    background: var(--accent);
    border-radius: 0 0 4px 4px;
  }
  .web-tabbar-item:focus-visible { outline: 2px solid var(--accent); outline-offset: -3px; }
}
</style>
