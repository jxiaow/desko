<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import { moduleGroups } from '../../modules/state'
import { modulePath, type ModuleDef } from '../../modules/registry'
import { isWebRuntime } from '../../services/runtime'
import AppIcon from '../shared/AppIcon.vue'

const props = defineProps<{ settingsActive?: boolean; compact?: boolean }>()
const emit = defineEmits<{ openSettings: []; lock: [] }>()
const route = useRoute()
const webWorkspace = isWebRuntime()
const groups = computed(() => moduleGroups.value)
const labelsVisible = computed(() => !props.compact)

/** 常驻服务的运行状态同时提供给 tooltip 和读屏。 */
const navLabel = (m: ModuleDef) => (m.live?.() ? `${m.title} · 服务运行中` : m.title)
</script>

<template>
  <div id="app-sidebar" class="sidebar" :class="{ 'web-workspace-sidebar': webWorkspace }">
    <nav class="sidebar-nav" aria-label="模块导航">
      <div v-for="group in groups" :key="group.label" class="sidebar-group" role="group" :aria-label="group.label || undefined">
        <span v-if="group.label && labelsVisible" class="sidebar-group-title">{{ group.label }}</span>
        <router-link
          v-for="m in group.modules"
          :key="m.id"
          :to="modulePath(m.id)"
          class="nav-item"
          :class="{ active: route.path === modulePath(m.id) }"
          :aria-label="navLabel(m)"
          :title="labelsVisible ? undefined : navLabel(m)"
          :data-tip="labelsVisible ? undefined : navLabel(m)"
        >
          <div class="nav-icon">
            <AppIcon :name="m.icon" :size="16" />
            <span v-if="m.live?.()" class="nav-live" aria-hidden="true"></span>
          </div>
          <template v-if="labelsVisible">
            <span class="nav-text">{{ m.title }}</span>
            <span v-if="m.count?.()" class="nav-count" aria-hidden="true">{{ m.count() }}</span>
          </template>
        </router-link>
      </div>
    </nav>

    <div class="sidebar-foot">
      <button class="foot-item" :class="{ active: settingsActive }" type="button" title="设置" aria-label="设置" @click="emit('openSettings')">
        <span class="foot-icon"><AppIcon name="sidebarSettings" :size="16" /></span>
        <span v-if="labelsVisible" class="foot-text">设置</span>
      </button>
      <button class="foot-item" :class="{ 'web-sidebar-logout': webWorkspace }" type="button"
        :title="webWorkspace ? '退出浏览器访问' : '锁定 (Ctrl+L)'" :aria-label="webWorkspace ? '退出浏览器访问' : '锁定'"
        :aria-keyshortcuts="webWorkspace ? undefined : 'Control+L'" @click="emit('lock')">
        <span class="foot-icon"><AppIcon name="sidebarLock" :size="16" /></span><span v-if="labelsVisible" class="foot-text">{{ webWorkspace ? '退出浏览器访问' : '锁定' }}</span>
        <kbd v-if="labelsVisible && !webWorkspace" class="foot-shortcut" aria-hidden="true">Ctrl+L</kbd>
      </button>
    </div>
  </div>
</template>

<style scoped>
/* 桌面默认展开：模块名与分组承担信息架构；收起后回到纯图标轨。 */
.sidebar {
  width: var(--sidebar-rail-w);
  height: 100%;
  padding: 4px 10px 10px;
  background: transparent;
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  position: relative;
  border-right: none;
  transition: width 180ms var(--ease-out, ease), padding 180ms var(--ease-out, ease);
}
/* 桌面端侧栏：羽量级通透背景 */
.app-root:not(.web-runtime) .sidebar {
  background: transparent;
  border-right: none;
}
.sidebar-nav {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  scrollbar-gutter: auto;
  scrollbar-width: none;
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 6px;
}
.sidebar-nav::-webkit-scrollbar { display: none; }
.sidebar-group { display: flex; flex-direction: column; align-items: stretch; gap: var(--nav-row-gap); width: 100%; }
.sidebar-group-title {
  display: block;
  padding: 10px 11px 5px;
  color: var(--text-3);
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
  line-height: 16px;
  letter-spacing: 0.03em;
  text-transform: none;
  white-space: nowrap;
}
.sidebar-group:first-child .sidebar-group-title { padding-top: 8px; }
.nav-item, .foot-item {
  display: flex;
  align-items: center;
  justify-content: flex-start;
  gap: 9px;
  width: 100%;
  height: var(--nav-row-height);
  flex: 0 0 var(--nav-row-height);
  padding: 0 11px;
  border-radius: var(--radius-md);
  color: var(--text-secondary);
  cursor: pointer;
  transition: background-color 140ms var(--ease-out, ease), color 140ms var(--ease-out, ease), box-shadow 140ms var(--ease-out, ease), transform 120ms var(--ease-out, ease);
}
.nav-item, .foot-item { position: relative; }
.nav-item { text-decoration: none; font: inherit; }
.nav-text, .foot-text {
  display: block;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--nav-label-size);
  font-weight: 450;
  line-height: 20px;
}
.nav-text { flex: 1 1 auto; }
.nav-count {
  flex: 0 0 auto;
  color: var(--text-3);
  font-size: var(--text-xs);
  font-weight: 400;
  font-variant-numeric: tabular-nums;
  min-width: 21px;
  text-align: center;
  padding: 0 5px;
  border-radius: 6px;
  line-height: 19px;
  background: color-mix(in srgb, var(--text) 5%, transparent);
}
.nav-item:hover:not(.active), .foot-item:hover:not(.active) { background: var(--bg-hover, var(--hover-chrome)); color: var(--text); }
/* 激活项：沉稳实体微岛，图标承接强调色 */
:is(.nav-item, .foot-item).active {
  background: var(--sidebar-active);
  color: var(--text);
  box-shadow: var(--sidebar-active-shadow);
  border-radius: var(--radius-md);
}
:is(.nav-item, .foot-item).active :is(.nav-text, .foot-text) { font-weight: 600; color: var(--text); }
:is(.nav-item, .foot-item).active::before {
  content: '';
  position: absolute;
  left: 0;
  top: 50%;
  transform: translateY(-50%);
  width: 3px;
  height: 18px;
  border-radius: 99px;
  background: var(--accent);
}
.nav-item.active .nav-count {
  color: var(--text-brand);
  background: var(--accent-soft);
  font-weight: 600;
}
:is(.nav-item, .foot-item).active :is(.nav-icon, .foot-icon) { color: var(--accent); }
:is(.nav-item, .foot-item).active:hover { background: var(--sidebar-active); color: var(--text); }
.nav-item:focus-visible, .foot-item:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; box-shadow: none; }
.nav-icon, .foot-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  width: 18px;
  height: 18px;
  color: var(--text-muted);
  transition: color 140ms;
}
.nav-icon { position: relative; }
.nav-item:hover:not(.active) .nav-icon, .foot-item:hover:not(.active) .foot-icon { color: var(--text-secondary); }
.nav-icon svg, .foot-icon svg { width: 18px; height: 18px; }
.nav-live {
  position: absolute;
  top: 0;
  right: -2px;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--ok, var(--success));
}
.sidebar-foot {
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  align-items: stretch;
  gap: 2px;
  margin-top: 12px;
  padding-top: 8px;
  border-top: 1px solid var(--border-subtle);
}
.foot-shortcut { margin-inline-start: auto; color: var(--text-3); font-family: var(--font-mono); font-size: var(--text-xs); }
.foot-item { border: none; background: transparent; font: inherit; }
.web-sidebar-logout { display: none; }

/* 收起态：仍保留完整导航，只把名称让给内容。 */
.app-root.sidebar-collapsed .sidebar {
  padding: 4px 6px 10px;
}
.app-root.sidebar-collapsed .sidebar-nav {
  align-items: center;
  gap: 12px;
}
.app-root.sidebar-collapsed .sidebar-group {
  align-items: center;
  gap: 6px;
}
.app-root.sidebar-collapsed .sidebar-group + .sidebar-group::before {
  content: '';
  display: block;
  width: 20px;
  height: 1px;
  margin-bottom: 4px;
  background: var(--border-subtle);
}
.app-root.sidebar-collapsed .nav-item,
.app-root.sidebar-collapsed .foot-item {
  justify-content: center;
  gap: 0;
  width: 100%;
  height: var(--nav-row-height);
  flex-basis: var(--nav-row-height);
  padding: 0;
  border-radius: 7px;
}
.app-root.sidebar-collapsed .sidebar-foot {
  align-items: center;
  margin-top: 10px;
  padding-top: 10px;
}
</style>
