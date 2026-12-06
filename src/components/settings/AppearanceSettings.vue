<script setup lang="ts">
import {
  WORKSPACE_THEMES, WORKSPACE_ACCENTS, appearance, chooseTheme, chooseAccent, polarityOf,
  type ThemeId, type AccentId,
} from '../../services/theme'
import { useToastStore } from '../../stores/toast'
import { isWebRuntime } from '../../services/runtime'
import WindowMaterialOptions from './WindowMaterialOptions.vue'

const webRuntime = isWebRuntime()
const toast = useToastStore()
const themes = [...WORKSPACE_THEMES].reverse()
const accents = [
  'teal', 'ink', 'indigo', 'plum', 'rose', 'brick',
  'clay', 'amber', 'olive', 'celadon', 'graphite', 'sand',
].map(id => WORKSPACE_ACCENTS.find(accent => accent.id === id)!)

async function pickTheme(id: ThemeId) {
  if (id === appearance.theme) return
  const saved = await chooseTheme(id)
  toast.showToast(saved ? '已切换主题' : '保存失败，重启后将恢复原设置', saved ? 'success' : 'error')
}

async function pickAccent(id: AccentId) {
  if (id === appearance.accent) return
  const saved = await chooseAccent(id)
  toast.showToast(saved ? '已切换强调色' : '保存失败，重启后将恢复原设置', saved ? 'success' : 'error')
}
</script>

<template>
  <div class="theme-row" role="group" aria-label="底色">
    <button v-for="theme in themes" :key="theme.id" type="button" class="panel theme-chip"
      :class="{ on: appearance.theme === theme.id }" :aria-pressed="appearance.theme === theme.id"
      :aria-label="theme.name" @click="pickTheme(theme.id)">
      <span class="theme-chip-name">{{ theme.name }}</span>
      <span class="theme-chip-description">{{ theme.id === 'ink' ? '深邃低刺激 · 默认' : '通透干净 · 曜石黑主钮' }}</span>
    </button>
  </div>
  <WindowMaterialOptions v-if="!webRuntime" />
  <div class="panel accent-group">
    <h4>强调色</h4>
    <div class="accent-row" role="radiogroup" aria-label="强调色">
      <label v-for="accent in accents" :key="accent.id" class="settings-accent" :data-accent-id="accent.id" :title="accent.name">
        <input type="radio" name="settings-accent" :value="accent.id" :checked="appearance.accent === accent.id"
          :aria-label="accent.name" :tabindex="appearance.accent === accent.id ? 0 : -1" @change="pickAccent(accent.id)" />
        <span class="accent-dot" :data-base="polarityOf(appearance.theme)" :data-accent="accent.id" />
      </label>
    </div>
  </div>
</template>

<style scoped>
.theme-row { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
.theme-chip {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 13px;
  color: var(--text-1);
  text-align: start;
  cursor: pointer;
}
.theme-chip:hover { border-color: var(--border-hi); }
.theme-chip.on { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent), var(--rim); }
.theme-chip-name { font-size: var(--text-sm); font-weight: var(--weight-semibold); }
.theme-chip-description { color: var(--text-2); font-size: var(--text-xs); }
.accent-group { padding: 14px; }
.accent-group h4 { margin: 0 0 10px; font-size: var(--text-xs); font-weight: var(--weight-medium); color: var(--text-2); }
.accent-group .accent-row { display: flex; flex-wrap: wrap; gap: 10px; margin: 0; }
.settings-accent {
  position: relative;
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  border: 2px solid var(--stage-bg);
  border-radius: 50%;
  box-shadow: 0 0 0 1px var(--border-hi);
  transition: transform 140ms var(--ease-out, ease), box-shadow 140ms var(--ease-out, ease);
}
.settings-accent:hover { transform: scale(1.08); }
.settings-accent:has(input:checked) { box-shadow: 0 0 0 2px var(--accent); }
@media (max-width: 760px) {
  .settings-accent { width: 30px; height: 30px; }
}
.settings-accent:has(input:focus-visible) { outline: 2px solid var(--accent); outline-offset: 3px; }
.settings-accent input { position: absolute; inset: 0; margin: 0; width: 100%; height: 100%; opacity: 0; cursor: pointer; }
.accent-row .settings-accent .accent-dot { box-shadow: none; width: 100%; height: 100%; border-radius: inherit; background: var(--workspace-accent-swatch, var(--accent)); }
@media (forced-colors: active) {
  .settings-accent { forced-color-adjust: none; border-color: Canvas; box-shadow: 0 0 0 1px CanvasText; }
  .settings-accent:has(input:checked) { box-shadow: 0 0 0 2px Highlight; }
}
</style>
