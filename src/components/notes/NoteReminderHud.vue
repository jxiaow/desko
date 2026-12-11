<script setup lang="ts">
import { onMounted } from 'vue'
import AppIcon from '../shared/AppIcon.vue'
import { noteRemindersApi, useReminderBadge } from '../../services/noteReminders'
import { settingsApi } from '../../services/api/settings'
import { POLARITY, THEMES } from '../../services/theme'

const count = useReminderBadge()
onMounted(async () => {
  const [theme, accent] = await Promise.all([
    settingsApi.getSetting('theme').catch(() => ''),
    settingsApi.getSetting('accent').catch(() => ''),
  ])
  const selectedTheme = THEMES.find(item => item.id === theme)
  const base = selectedTheme ? POLARITY[selectedTheme.id] : 'dark'
  const root = document.documentElement
  root.dataset.base = base
  root.dataset.theme = base
  root.dataset.accent = accent || (base === 'dark' ? 'teal' : 'celadon')
})
</script>

<template>
  <button v-if="count" type="button" class="reminder-hud"
    :aria-label="`查看 ${count} 条到期待办提醒`"
    @click="noteRemindersApi.open().catch(() => {})">
    <span class="reminder-hud-icon"><AppIcon name="clock" :size="18" /></span>
    <span class="reminder-hud-copy"><strong>待办提醒</strong><span>{{ count }} 条已到期</span></span>
    <AppIcon name="chevRight" :size="15" />
  </button>
</template>

<style scoped>
.reminder-hud {
  display: flex;
  align-items: center;
  gap: 9px;
  width: calc(100% - 8px);
  height: calc(100% - 8px);
  margin: 4px;
  padding: 0 12px;
  border: 1px solid var(--border-strong);
  border-radius: 14px;
  background: var(--bg-dialog-solid, var(--bg-surface));
  color: var(--text);
  font-family: var(--font-ui);
  text-align: start;
  cursor: pointer;
  color-scheme: light dark;
}
.reminder-hud:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
.reminder-hud-icon { display: grid; place-items: center; inline-size: 32px; block-size: 32px; border-radius: 50%; color: var(--accent-text, var(--accent)); background: var(--hover-bg); }
.reminder-hud-copy { display: grid; gap: 1px; flex: 1; }
.reminder-hud-copy strong { font-size: 13px; }
.reminder-hud-copy span { font-size: 11px; color: var(--text-secondary); }
</style>
