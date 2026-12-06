<script setup lang="ts">
import { computed, reactive } from 'vue'
import AppIcon from '../components/shared/AppIcon.vue'
import { usePageHeadStore } from '../stores/pageHead'
import { useToastStore } from '../stores/toast'
import { isWebRuntime } from '../services/runtime'
import { MODULES, type ModuleId } from '../modules/registry'
import { landingPath, moduleFlags } from '../modules/state'
import { toggleModule } from '../modules/runtime'
import router, { EMPTY_PATH } from '../router'

/** 零模块态：桌面是模块选择器，浏览器保留原空态 */
usePageHeadStore().setHead('')
const webRuntime = isWebRuntime()
const toast = useToastStore()
const pending = reactive(new Set<ModuleId>())

const enabledCount = computed(() => MODULES.filter((m) => moduleFlags[m.id]).length)

const openModules = () => {
  window.dispatchEvent(new CustomEvent('desko:open-settings-tab', { detail: 'modules' }))
}

const toggle = async (id: ModuleId) => {
  if (pending.has(id)) return
  const on = !moduleFlags[id]
  pending.add(id)
  try {
    await toggleModule(id, on)
  } catch (e: any) {
    toast.showToast(`${on ? '开启' : '关闭'}失败: ${e?.message ?? e}`, 'error')
  } finally {
    pending.delete(id)
  }
}

const enterWorkspace = () => {
  if (enabledCount.value > 0 && pending.size === 0) void router.replace(landingPath() ?? EMPTY_PATH)
}

</script>

<template>
  <div v-if="webRuntime" class="content-inner">
    <div class="empty-state module-empty-state">
      <div class="empty-icon">
        <AppIcon name="gear" :size="24" />
      </div>
      <div class="empty-title">暂无已启用的模块</div>
      <div class="empty-desc">在设置中启用所需模块</div>
      <button class="action-btn primary" type="button" @click="openModules">管理模块</button>
    </div>
  </div>

  <div v-else class="content-inner onb-page">
    <div class="onb-flow">
      <header class="onb-head">
        <h1 class="onb-title">选择要启用的模块</h1>
        <p class="onb-lead">可随时在设置中开关模块，停用后数据仍会保留。</p>
      </header>

      <div class="onb-grid" role="group" aria-label="模块选择">
        <button
          v-for="m in MODULES"
          :key="m.id"
          class="module-tile"
          :class="{ 'is-on': moduleFlags[m.id], 'is-busy': pending.has(m.id) }"
          type="button"
          :aria-pressed="moduleFlags[m.id]"
          :disabled="pending.has(m.id)"
          @click="toggle(m.id)"
        >
          <span class="tile-top">
            <span class="tile-icon"><AppIcon :name="m.icon" :size="20" /></span>
            <span class="tile-check" aria-hidden="true">
              <AppIcon v-if="moduleFlags[m.id]" name="check" :size="12" />
            </span>
          </span>
          <span class="tile-copy">
            <span class="tile-name">{{ m.title }}</span>
            <span class="tile-brief">{{ m.brief }}</span>
          </span>
        </button>
      </div>

      <footer class="onb-footer">
        <span class="onb-count" aria-live="polite">已选择 <strong>{{ enabledCount }}</strong> / {{ MODULES.length }} 个模块</span>
        <button class="btn-primary onb-cta" type="button" :disabled="enabledCount === 0 || pending.size > 0" @click="enterWorkspace">
          进入工作台
          <AppIcon name="arrowRight" :size="13" />
        </button>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.onb-flow {
  display: flex;
  flex-direction: column;
  width: min(740px, 100%);
  margin: 40px auto 0;
}

.onb-head { text-align: center; }

.onb-title {
  font-size: var(--text-xl);
  font-weight: var(--weight-semibold);
  letter-spacing: -0.02em;
  line-height: 1.35;
  color: var(--text);
}

.onb-lead {
  margin-top: 5px;
  margin-bottom: 20px;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.onb-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(168px, 100%), 1fr));
  gap: 10px;
}

.module-tile {
  min-height: 100px;
  padding: 14px;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  gap: 8px;
  border: 1px solid var(--border-card);
  border-radius: var(--radius-lg);
  background: var(--bg-sunken);
  color: var(--text-secondary);
  font-family: inherit;
  text-align: left;
  cursor: pointer;
  transition: border-color var(--transition), background-color var(--transition), color var(--transition);
}

.module-tile:hover { border-color: var(--border-card-hover); background: var(--hover-bg); }

.module-tile.is-on {
  border-color: var(--accent-border);
  box-shadow: var(--rim);
  color: var(--text);
  background: var(--surface);
}

.module-tile.is-busy { cursor: progress; }

.tile-top {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
}

.tile-icon {
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 7px;
  background: var(--chip-bg);
  color: var(--text-secondary);
  transition: background-color var(--transition), color var(--transition);
}

.module-tile.is-on .tile-icon {
  background: var(--accent-soft);
  color: var(--accent);
}

.tile-check {
  width: 18px;
  height: 18px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1.5px solid var(--border-hi);
  border-radius: 50%;
  color: var(--accent-on);
  transition: border-color var(--transition), background-color var(--transition);
}

.module-tile.is-on .tile-check {
  background: var(--accent);
  border-color: var(--accent);
}

.tile-copy {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.tile-name {
  font-size: var(--text-sm);
  font-weight: 600;
  line-height: 1.4;
}

.tile-brief {
  font-size: var(--text-xs);
  line-height: 1.45;
  color: var(--text-2);
  overflow-wrap: anywhere;
}

.onb-footer {
  margin-top: 20px;
  border-top: 1px solid var(--border);
  padding-top: 12px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
}

.onb-count {
  font-size: var(--text-xs);
  color: var(--text-muted);
}

.onb-cta { flex-shrink: 0; height: 36px; padding-inline: 20px; border-radius: var(--radius-md); font-size: var(--text-sm); }
.onb-count strong { color: var(--text); }

@media (max-height: 640px) {
  .onb-lead { margin-bottom: 12px; }
  .onb-grid { gap: 10px; }
  .onb-flow { margin-top: 20px; }
  .onb-footer { padding-top: 12px; }
}

.empty-state .action-btn {
  margin-top: var(--space-5);
}
</style>
