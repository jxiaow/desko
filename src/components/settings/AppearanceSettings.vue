<script setup lang="ts">
import {
  WORKSPACE_THEMES, WORKSPACE_ACCENTS, appearance, chooseTheme, chooseAccent, chooseBackgroundAtmosphere, polarityOf,
  type ThemeId, type AccentId,
} from '../../services/theme'
import { useToastStore } from '../../stores/toast'
import { isWebRuntime } from '../../services/runtime'
import { chooseDensity, density, type Density } from '../../services/density'
import AppIcon from '../shared/AppIcon.vue'
import WindowMaterialOptions from './WindowMaterialOptions.vue'

const webRuntime = isWebRuntime()
const toast = useToastStore()
const themes = [...WORKSPACE_THEMES].reverse()
const accents = [
  'teal', 'ink', 'indigo', 'plum', 'rose', 'brick',
  'clay', 'amber', 'olive', 'celadon', 'graphite', 'sand',
].map(id => WORKSPACE_ACCENTS.find(accent => accent.id === id)!)

function setDensity(value: Density) {
  if (!chooseDensity(value)) toast.showToast('密度已切换，当前设备无法保存偏好', 'error')
}

async function setAtmosphere(enabled: boolean) {
  const saved = await chooseBackgroundAtmosphere(enabled)
  if (!saved) toast.showToast('背景已切换，重启后将恢复原设置', 'error')
}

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
      <span class="workspace-theme-prev" :data-theme="theme.id" :data-base="polarityOf(theme.id)" :data-accent="appearance.accent" aria-hidden="true">
        <span class="preview-nav"><i></i><i></i><i></i></span>
        <span class="preview-page"><i></i><i></i><i></i><i></i></span>
      </span>
      <span class="theme-chip-name">{{ theme.name }}<AppIcon v-if="appearance.theme === theme.id" name="check" :size="16" /></span>
    </button>
  </div>
  <div class="panel accent-group">
    <h4>强调色<span>{{ accents.find(accent => accent.id === appearance.accent)?.name }}</span></h4>
    <div class="accent-row" role="radiogroup" aria-label="强调色">
      <label v-for="accent in accents" :key="accent.id" class="settings-accent" :data-accent-id="accent.id" :title="accent.name">
        <input type="radio" name="settings-accent" :value="accent.id" :checked="appearance.accent === accent.id"
          :aria-label="accent.name" :tabindex="appearance.accent === accent.id ? 0 : -1" @change="pickAccent(accent.id)" />
        <span class="accent-dot" :data-base="polarityOf(appearance.theme)" :data-accent="accent.id">
          <AppIcon v-if="appearance.accent === accent.id" name="check" :size="14" />
        </span>
      </label>
    </div>
  </div>
  <div class="layout-options">
    <div class="panel density-setting">
      <div class="setting-info">
        <h4 class="setting-name">界面密度</h4>
        <span class="setting-desc">列表和导航间距，仅本机生效</span>
      </div>
      <div class="seg" role="group" aria-label="界面密度">
        <button type="button" :class="{ on: density === 'comfortable' }" :aria-pressed="density === 'comfortable'" @click="setDensity('comfortable')">舒适</button>
        <button type="button" :class="{ on: density === 'compact' }" :aria-pressed="density === 'compact'" @click="setDensity('compact')">紧凑</button>
      </div>
    </div>
    <label class="panel atmosphere-setting">
      <span class="setting-info">
        <span class="setting-name">{{ webRuntime ? '登录页背景' : '锁屏背景' }}</span>
        <span class="setting-desc">山景随强调色变化</span>
      </span>
      <span class="switch">
        <input type="checkbox" role="switch" :aria-label="webRuntime ? '登录页背景' : '锁屏背景'"
          :checked="appearance.backgroundAtmosphere" @change="setAtmosphere(($event.target as HTMLInputElement).checked)" />
        <span class="switch-slider"></span>
      </span>
    </label>
  </div>
  <WindowMaterialOptions v-if="!webRuntime" />
</template>

<style scoped>
.theme-row { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
.theme-chip {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 10px;
  color: var(--text-1);
  text-align: start;
  cursor: pointer;
}
.theme-chip:hover { border-color: var(--border-hi); }
.theme-chip.on { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent), var(--rim); }
.theme-chip-name { display: flex; align-items: center; justify-content: space-between; font-size: var(--text-sm); font-weight: var(--weight-semibold); padding-inline: 3px; }
.theme-chip-name svg { color: var(--text-brand); }
.workspace-theme-prev {
  display: grid;
  grid-template-columns: 28% 1fr;
  width: 100%;
  height: 76px;
  overflow: hidden;
  border: 1px solid var(--border-hi);
  border-radius: 7px;
  background: var(--stage-bg);
}
.workspace-theme-prev > span { display: flex; flex-direction: column; padding: 12px 14%; gap: 8px; }
.workspace-theme-prev i { display: block; background: color-mix(in srgb, var(--text-1) 14%, transparent); height: 4px; border-radius: 3px; }
.workspace-theme-prev .preview-nav { background: var(--surface-2); border-right: 1px solid var(--border); gap: 10px; }
.preview-nav i:first-child { height: 9px; background: color-mix(in srgb, var(--workspace-accent-source) 20%, transparent); border-left: 3px solid var(--workspace-accent-source); }
.workspace-theme-prev .preview-page { padding-inline: 10%; position: relative; }
.preview-page i:first-child { background: var(--text-2); width: 38%; height: 6px; margin-block: 2px 5px; }
.preview-page i:last-child { width: 65%; }
.preview-page::after { content: ''; position: absolute; right: 10%; top: 12px; width: 22%; height: 10px; border-radius: 3px; background: var(--workspace-accent-source); }
.layout-options { display: flex; flex-wrap: wrap; gap: 12px; }
.density-setting { flex: 2 1 294px; }
.atmosphere-setting { flex: 1 1 176px; cursor: pointer; }
.atmosphere-setting, .density-setting { display: flex; gap: 10px; align-items: center; justify-content: space-between; padding: 13px 14px; }
.density-setting h4 { margin: 0; }
.density-setting .setting-info { min-width: 0; }
.accent-group h4 span { margin-left: 8px; color: var(--text-muted); font-weight: 400; }
@media (max-width: 520px) {
  .density-setting { align-items: start; flex-direction: column; flex-basis: 100%; }
  .density-setting .seg { width: 100%; }
  .density-setting .seg button { min-height: 34px; flex: 1; }
  .workspace-theme-prev { height: 68px; }
}
.accent-group { padding: 14px; }
.accent-group h4 { margin: 0 0 10px; font-size: var(--text-xs); font-weight: var(--weight-medium); color: var(--text-2); }
.accent-group .accent-row { display: flex; flex-wrap: wrap; gap: 10px; margin: 0; }
.settings-accent {
  position: relative;
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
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
.accent-row .settings-accent .accent-dot { display: grid; place-items: center; color: var(--accent-on); pointer-events: none; box-shadow: none; width: 100%; height: 100%; border-radius: inherit; background: var(--workspace-accent-swatch, var(--accent)); }
@media (forced-colors: active) {
  .settings-accent { forced-color-adjust: none; border-color: Canvas; box-shadow: 0 0 0 1px CanvasText; }
  .settings-accent:has(input:checked) { box-shadow: 0 0 0 2px Highlight; }
}
</style>
