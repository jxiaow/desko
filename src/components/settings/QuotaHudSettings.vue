<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { errText } from '../../services/api/backup'
import { useToastStore } from '../../stores/toast'
import AppIcon from '../shared/AppIcon.vue'
import CodexHudSprite from '../codex/hud/CodexHudSprite.vue'
import { appearance, polarityOf } from '../../services/theme'
import { quotaRefreshMinutes, loadQuotaSettings } from '../../services/codexState'
import { agyQuotaSettings, loadAgyQuotaSettings } from '../../services/api/antigravity'
import { moduleFlags } from '../../modules/state'
import {
  activeHudSource, hudEnabled, hudSkin, hudAmbient, hudPinned, loadHudSettings,
  saveHudEnabled, saveHudSkin, saveHudAmbient, saveHudPinned, saveHudSource,
} from '../../services/codexHud'
import { compareHudReadings, HUD_SKINS, type CodexHudSkin, type CodexHudState, type HudDisplayMode } from '../../utils/codexHud'

const toastStore = useToastStore()
const sourceOptions = [
  { id: 'codex', label: 'Codex' },
  { id: 'antigravity', label: 'Antigravity（AGY）' },
  { id: 'both', label: '同时显示' },
] as const
const autoRefreshHint = computed(() => {
  const source = activeHudSource.value
  const codexOff = quotaRefreshMinutes.value === 0
  const agyOff = agyQuotaSettings.interval === 0
  if (source === 'both') {
    const paused = [codexOff && 'Codex', agyOff && 'AGY'].filter(Boolean)
    return paused.length ? `${paused.join('、')} 的配额自动刷新已关闭。` : ''
  }
  if (source === 'codex' ? codexOff : source === 'antigravity' && agyOff) {
    return '配额自动刷新已关闭，挂件额度不会自动更新。'
  }
  return ''
})
const sourceEnabled = (source: HudDisplayMode) => source === 'both' ? moduleFlags.codex && moduleFlags.antigravity : moduleFlags[source]
onMounted(() => {
  void loadHudSettings()
  if (moduleFlags.codex) void loadQuotaSettings()
  if (moduleFlags.antigravity) void loadAgyQuotaSettings().catch(() => {})
})
async function pickSource(source: HudDisplayMode) {
  hudSaving.value = true
  try { await saveHudSource(source) }
  catch (e) { toastStore.showToast(errText(e), 'error') }
  finally { hudSaving.value = false }
}

const hudSaving = ref(false)
const hudPreviewMode = ref<'normal' | 'low' | 'locked'>('normal')
const hudPreviewChoices = [
  { id: 'normal', label: '充沛' },
  { id: 'low', label: '低额' },
  { id: 'locked', label: '锁定' },
] as const

const previewTheme = computed(() => ({
  theme: appearance.theme,
  base: polarityOf(appearance.theme),
  accent: appearance.accent,
  atmosphere: appearance.backgroundAtmosphere,
}))

const selectedHudPreview = computed(() => hudPreviews.value.find(item => item.id === hudSkin.value)?.state)

const hudPreviews = computed(() =>
  HUD_SKINS.map((skin) => {
    const codex: CodexHudState = {
      skin: skin.id,
      source: 'codex',
      theme: previewTheme.value,
      primary: { label: '5h', percentage: hudPreviewMode.value === 'low' ? 8 : 68 },
      secondary: { label: 'w', percentage: 42 },
      placeholder: null,
      locked: hudPreviewMode.value === 'locked',
      severe: hudPreviewMode.value === 'low',
      stale: false,
      placeholderAlert: false,
      today: { tokens: 1_942_000, costUsd: 12.34 },
      updatedAt: null,
    }
    const agy: CodexHudState = {
      ...codex, source: 'antigravity',
      primary: { label: '5h', percentage: hudPreviewMode.value === 'low' ? 12 : 53 },
      secondary: { label: 'w', percentage: 76 },
      today: { tokens: 864_000, costUsd: null },
    }
    const source = activeHudSource.value
    return { ...skin, state: source === 'both' ? compareHudReadings(codex, agy) : source === 'antigravity' ? agy : codex }
  })
)

async function toggleHud(event: Event) {
  const input = event.target as HTMLInputElement
  const next = input.checked
  hudSaving.value = true
  try {
    await saveHudEnabled(next)
    toastStore.showToast(next ? '桌面挂件已开启' : '桌面挂件已关闭')
  } catch (e) {
    input.checked = !next
    toastStore.showToast(errText(e), 'error')
  } finally {
    hudSaving.value = false
  }
}

async function toggleHudAmbient(event: Event) {
  const input = event.target as HTMLInputElement
  const next = input.checked
  hudSaving.value = true
  try {
    await saveHudAmbient(next)
    toastStore.showToast(next ? '角色会不时做小动作' : '角色保持安静')
  } catch (e) {
    input.checked = !next
    toastStore.showToast(errText(e), 'error')
  } finally {
    hudSaving.value = false
  }
}

async function toggleHudPinned(event: Event) {
  const input = event.target as HTMLInputElement
  hudSaving.value = true
  try {
    await saveHudPinned(input.checked)
  } catch (e) {
    input.checked = hudPinned.value
    toastStore.showToast(errText(e), 'error')
  } finally {
    hudSaving.value = false
  }
}

async function pickHudSkin(skin: CodexHudSkin) {
  if (skin === hudSkin.value) return
  try {
    await saveHudSkin(skin)
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  }
}
</script>

<template>
  <div class="quota-hud-settings">
    <h4 class="settings-section-label">桌面额度挂件</h4>
    <div class="group-content">
      <div class="setting-item">
        <div class="setting-info">
          <span class="setting-name">桌面额度挂件</span>
          <span class="setting-desc">锁定时继续统计今日用量，额度按所选来源的自动刷新设置更新。</span>
        </div>
        <label class="switch">
          <input
            type="checkbox"
            role="switch"
            aria-label="桌面额度挂件"
            :checked="hudEnabled"
            :disabled="hudSaving"
            @change="toggleHud"
          />
          <span class="switch-slider"></span>
        </label>
      </div>

      <div class="setting-item">
        <div class="setting-info">
          <span class="setting-name">显示来源</span>
          <span class="setting-desc">单独显示一项，或在同一个挂件里查看两项。AGY 优先显示 Windows 当前账号，也支持 WSL。</span>
        </div>
        <div class="seg" role="group" aria-label="挂件显示来源">
          <button v-for="option in sourceOptions" :key="option.id" class="seg-btn" type="button"
            :class="{ on: activeHudSource === option.id }" :aria-pressed="activeHudSource === option.id"
            :disabled="!sourceEnabled(option.id) || hudSaving" @click="pickSource(option.id)">{{ option.label }}</button>
        </div>
      </div>

      <div class="setting-item">
        <div class="setting-info">
          <span class="setting-name">固定展开面板</span>
          <span class="setting-desc">关闭后悬停展开、移开收起；点击面板打开对应的账号页。</span>
        </div>
        <label class="switch">
          <input type="checkbox" role="switch" aria-label="固定展开面板" :checked="hudPinned" :disabled="hudSaving" @change="toggleHudPinned" />
          <span class="switch-slider"></span>
        </label>
      </div>

      <div class="setting-item">
        <div class="setting-info">
          <span class="setting-name">桌面小动作</span>
          <span class="setting-desc">悬停或展开时暂停，点击角色切换动作。</span>
        </div>
        <label class="switch">
          <input
            type="checkbox"
            role="switch"
            aria-label="桌面小动作"
            :checked="hudAmbient"
            :disabled="hudSaving"
            @change="toggleHudAmbient"
          />
          <span class="switch-slider"></span>
        </label>
      </div>
      <div class="hud-preview">
        <div class="hud-preview-heading">
          <h5>皮肤与状态预览</h5>
          <div class="seg" role="group" aria-label="挂件预览状态">
            <button v-for="choice in hudPreviewChoices" :key="choice.id" class="seg-btn" :class="{ on: hudPreviewMode === choice.id }" :aria-pressed="hudPreviewMode === choice.id" type="button" @click="hudPreviewMode = choice.id">{{ choice.label }}</button>
          </div>
        </div>
        <div class="hud-skin-picker" role="radiogroup" aria-label="挂件皮肤">
          <button
            v-for="item in hudPreviews"
            :key="item.id"
            type="button"
            class="hud-skin"
            :class="{ active: hudSkin === item.id }"
            role="radio"
            :aria-checked="hudSkin === item.id"
            @click="pickHudSkin(item.id)"
          >
            <span class="hud-skin-frame">
              <CodexHudSprite :state="item.state" idle />
              <span v-if="hudSkin === item.id" class="hud-skin-check" aria-hidden="true">
                <AppIcon name="check" :size="9" />
              </span>
            </span>
            <span class="hud-skin-name">{{ item.name }}</span>
            <span class="hud-skin-desc">{{ item.desc }}</span>
          </button>
        </div>

        <div v-if="selectedHudPreview" class="hud-expanded-preview">
          <CodexHudSprite :state="selectedHudPreview" idle expanded />
        </div>
        <p class="hud-note">预览使用示例数据。额度来自当前账号，今日用量汇总本机全部账号。</p>
        <p v-if="autoRefreshHint" class="hud-warning">{{ autoRefreshHint }}</p>
      </div>
    </div>
  </div>
</template>

<style scoped>
.hud-preview { padding: 12px 14px; }
.hud-skin-picker { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(158px, 100%), 1fr)); gap: 8px; margin: 2px 0 10px; }
.hud-preview-heading { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; padding-block: 12px 6px; }
.hud-preview-heading h5 { margin: 0; font-size: 13px; font-weight: 600; }
.hud-expanded-preview { display: grid; place-items: center; padding: 8px 0; overflow: auto; margin-bottom: 8px; border: 1px solid var(--border); border-radius: 9px; background: var(--shell-bg); }
.hud-skin {
  display: flex;
  flex-direction: column;
  align-items: center;
  min-width: 0;
  padding: 8px 2px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--surface);
  color: inherit;
  font: inherit;
  text-align: center;
  cursor: pointer;
}
.hud-skin-frame {
  position: relative;
  display: grid;
  place-items: center;
  width: max-content;
  padding: 7px 2px;
  border: 0;
  overflow: hidden;
}
.hud-skin.active { border-color: var(--accent-border); background: var(--accent-soft); }
.hud-skin.active .hud-skin-name { color: var(--accent); }
.hud-preview-heading .seg-btn { white-space: nowrap; flex-shrink: 0; }
.hud-skin:not(.active):hover { border-color: var(--border-hover); }
.hud-skin:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
.hud-skin-check {
  position: absolute;
  top: 4px;
  right: 4px;
  display: grid;
  place-items: center;
  width: 15px;
  height: 15px;
  border-radius: 50%;
  background: var(--accent);
  color: var(--accent-on);
}
.hud-skin-name { margin-top: 6px; font-size: var(--text-xs); font-weight: 500; color: var(--text); }
.hud-skin-desc { margin-top: 2px; font-size: var(--text-xs); line-height: 1.45; color: var(--text-muted); }
.hud-note { margin: 0 0 6px; font-size: var(--text-description); line-height: 1.6; color: var(--text-muted); }
.hud-warning { margin: 0; font-size: var(--text-description); line-height: 1.6; color: var(--warning); }
.quota-hud-settings .seg { flex-wrap: wrap; }
</style>
