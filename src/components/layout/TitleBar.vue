<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { isWebRuntime } from '../../services/runtime'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { releaseHover, suppressHover } from '../../utils/hoverGuard'
import { sidebarCollapsed, setSidebarCollapsed } from '../../services/sidebar'
import BrandLogo from '../shared/BrandLogo.vue'
import AppIcon from '../shared/AppIcon.vue'
import PopoverMenu from '../shared/PopoverMenu.vue'
import BackupBadge from './BackupBadge.vue'
import { webAccessApi, type WebAccessStatus } from '../../services/api/webAccess'

const props = defineProps<{
  isLocked?: boolean
  modulesOpen?: boolean
  sidebarHidden?: boolean
}>()

const emit = defineEmits<{
  lock: []
  showModules: []
  navigate: []
}>()

const navigatorHint = /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘/' : 'Ctrl+/'
const webRuntime = isWebRuntime()
const appWindow = webRuntime ? null : getCurrentWindow()
const isMaximized = ref(false)
const appMenuOpen = ref(false)
const appMenuAnchor = ref<HTMLButtonElement | null>(null)
const titlebarElement = ref<HTMLElement | null>(null)
const windowControls = ref<HTMLElement | null>(null)
let controlsObserver: ResizeObserver | undefined
function openAppPane(tab: 'profiles' | 'about' | 'appearance' | 'modules') {
  appMenuAnchor.value?.focus({ preventScroll: true })
  appMenuOpen.value = false
  window.dispatchEvent(new CustomEvent('desko:open-settings-tab', { detail: tab }))
}
const webStatus = ref<WebAccessStatus | null>(null)
const webStatusTitle = computed(() => `Web 运行中 · ${webStatus.value?.lan ? '本机与局域网' : '仅本机'} · ${webStatus.value?.port}`)
let statusGeneration = 0
let active = true
let statusPoll: ReturnType<typeof setInterval> | undefined
async function refreshWebStatus() {
  if (document.hidden) return
  const generation = ++statusGeneration
  try {
    const status = await webAccessApi.status()
    if (active && generation === statusGeneration) webStatus.value = status
  } catch { /* 下一次轮询补读。 */ }
}
function onWebStatus(event: Event) {
  statusGeneration++
  webStatus.value = (event as CustomEvent<WebAccessStatus>).detail
}
function openWebSettings() {
  window.dispatchEvent(new CustomEvent('desko:open-settings-tab', { detail: 'web' }))
}

const toggleSidebar = () => {
  void setSidebarCollapsed(!sidebarCollapsed.value)
}

const updateMaximizedState = async () => {
  if (appWindow) isMaximized.value = await appWindow.isMaximized()
}

// 先盖遮罩并等两帧，让 WebView 基于遮罩重算 hover，再真正隐藏窗口，
// 避免残留的 :hover 态被带进下次显示
const withHoverGuard = (action: () => void) => {
  suppressHover()
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      suppressHover()
      action()
    })
  })
}

const minimize = () => {
  if (appWindow) withHoverGuard(() => { void appWindow.minimize() })
}

const toggleMaximize = async () => {
  if (!appWindow) return
  await appWindow.toggleMaximize()
  await updateMaximizedState()
}

const close = () => {
  if (appWindow) withHoverGuard(() => { void appWindow.close() })
}

const startDrag = (e: MouseEvent) => {
  if ((e.target as HTMLElement).closest('button')) return
  void appWindow?.startDragging()
}

let unlisten: (() => void) | null = null
let unlistenFocus: (() => void) | null = null

onMounted(async () => {
  if (!props.isLocked && windowControls.value) {
    const updateControlsSpace = () => {
      const width = windowControls.value?.getBoundingClientRect().width ?? 0
      titlebarElement.value?.style.setProperty('--workspace-window-space', `${Math.ceil(width) + 12}px`)
    }
    updateControlsSpace()
    controlsObserver = new ResizeObserver(updateControlsSpace)
    controlsObserver.observe(windowControls.value)
  }
  if (!appWindow) return
  if (!props.isLocked) {
    document.addEventListener('visibilitychange', refreshWebStatus)
    window.addEventListener('desko:web-access-status', onWebStatus)
    void refreshWebStatus()
    statusPoll = setInterval(() => void refreshWebStatus(), 3000)
  }
  await updateMaximizedState()
  unlisten = await appWindow.onResized(async () => {
    await updateMaximizedState()
  })
  unlistenFocus = await appWindow.onFocusChanged(({ payload: hasFocus }) => {
    // 失焦才冻结；重新获得焦点必须当场解除。遮罩是整窗 fixed，留着它，
    // 用户回来后的第一下点击会打在遮罩上被吞掉（标题栏那颗同步钮实测点了没反应）。
    // 而恢复时 WebView2 在旧坐标重放的那次 pointermove 按坐标差规则解不开，等不来自动解除。
    if (hasFocus) releaseHover()
    else suppressHover()
  })
})

onUnmounted(() => {
  controlsObserver?.disconnect()
  active = false
  clearInterval(statusPoll)
  document.removeEventListener('visibilitychange', refreshWebStatus)
  window.removeEventListener('desko:web-access-status', onWebStatus)
  if (unlisten) unlisten()
  if (unlistenFocus) unlistenFocus()
})
</script>

<template>
  <div ref="titlebarElement" class="titlebar" :class="{ 'titlebar-locked': isLocked, 'titlebar-outer': !isLocked }">
    <div class="titlebar-drag" @mousedown="startDrag" @dblclick="toggleMaximize"></div>

    <div v-if="isLocked && !webRuntime" class="titlebar-brandcell locked-brand" aria-hidden="true">
      <span class="brand-mark" aria-hidden="true"><BrandLogo /></span><span class="titlebar-wordmark">Desko</span>
    </div>

    <div v-if="!isLocked" class="titlebar-brandcell">
      <button ref="appMenuAnchor" class="titlebar-app" type="button" aria-label="Desko 菜单" title="Desko" aria-haspopup="menu" :aria-expanded="appMenuOpen" @click="appMenuOpen = !appMenuOpen" @dblclick.stop><span class="brand-mark" aria-hidden="true"><BrandLogo /></span><span class="titlebar-wordmark">Desko</span></button>
      <PopoverMenu v-if="appMenuOpen" :anchor="appMenuAnchor" align="start" :width="176" @close="appMenuOpen = false">
        <div class="app-menu-title">Desko</div>
        <template v-if="webRuntime">
          <button class="pop-item" type="button" role="menuitem" @click="openAppPane('appearance')"><AppIcon name="gear" :size="15" />外观设置</button>
          <button class="pop-item" type="button" role="menuitem" @click="openAppPane('modules')"><AppIcon name="panel" :size="14" />模块管理</button>
        </template>
        <template v-else>
          <button v-if="sidebarHidden" class="pop-item" type="button" role="menuitem" @click="openAppPane('appearance')"><AppIcon name="gear" :size="15" />设置</button>
          <button class="pop-item" type="button" role="menuitem" @click="openAppPane('profiles')"><AppIcon name="user" :size="15" />档案管理</button>
          <button class="pop-item" type="button" role="menuitem" @click="openAppPane('about')"><AppIcon name="info" :size="15" />关于 Desko</button>
        </template>
      </PopoverMenu>
    </div>

    <div class="titlebar-page">
      <button
        v-if="!isLocked && !webRuntime && !sidebarHidden"
        class="sidebar-toggle"
        type="button"
        :aria-label="sidebarCollapsed ? '展开侧栏' : '收起侧栏'"
        :title="sidebarCollapsed ? '展开侧栏' : '收起侧栏'"
        :aria-expanded="!sidebarCollapsed"
        aria-controls="app-sidebar"
        @click="toggleSidebar"
      >
        <AppIcon :name="sidebarCollapsed ? 'sidebarClosed' : 'sidebarOpen'" :size="16" />
      </button>
      <button v-if="!isLocked" type="button" class="quick-trigger" aria-label="快速前往"
        aria-keyshortcuts="Control+/ Meta+/" aria-haspopup="dialog" :title="'快速前往 (' + navigatorHint + ')'" @click="emit('navigate')">
        <AppIcon name="search" :size="14" /><span>快速前往</span><kbd>{{ navigatorHint }}</kbd>
      </button>
      <button
        v-if="!isLocked && webRuntime"
        class="titlebar-btn web-modules-toggle"
        type="button"
        title="打开模块导航"
        aria-label="打开模块导航"
        aria-haspopup="dialog"
        :aria-expanded="props.modulesOpen ?? false"
        aria-controls="web-module-navigation"
        @click="emit('showModules')"
      >
        <AppIcon name="panel" :size="18" />
      </button>
    </div>

    <div ref="windowControls" class="titlebar-buttons">
      <div id="workspace-fixed-tools" class="titlebar-fixed-tools"></div>
      <button v-if="!isLocked && !webRuntime && webStatus?.running" class="web-running" type="button" :title="webStatusTitle" :aria-label="webStatusTitle" @click="openWebSettings">
        <span class="web-running-dot" aria-hidden="true"></span>Web :{{ webStatus.port }}
      </button>
      <BackupBadge v-if="!isLocked && !webRuntime" v-show="!sidebarHidden" />
      <!-- 首页没有侧栏，锁定入口留在标题栏。 -->
      <button v-if="!isLocked && (webRuntime || sidebarHidden)" class="titlebar-btn titlebar-lock" type="button" @click="emit('lock')" :title="webRuntime ? '退出浏览器访问' : '锁定'" :aria-label="webRuntime ? '退出浏览器访问' : '锁定'">
        <AppIcon name="lock" :size="14" />
      </button>
      <button v-if="!webRuntime" class="titlebar-btn window-control" type="button" @click="minimize" title="最小化" aria-label="最小化">
        <svg width="14" height="14" viewBox="0 0 12 12">
          <rect x="2" y="5.5" width="8" height="1" fill="currentColor"/>
        </svg>
      </button>
      <button v-if="!webRuntime" class="titlebar-btn window-control" type="button" @click="toggleMaximize" :title="isMaximized ? '还原' : '最大化'" :aria-label="isMaximized ? '还原' : '最大化'">
        <svg v-if="!isMaximized" width="14" height="14" viewBox="0 0 12 12">
          <rect x="2" y="2" width="8" height="8" rx="1.5" fill="none" stroke="currentColor" stroke-width="1"/>
        </svg>
        <svg v-else width="14" height="14" viewBox="0 0 12 12">
          <path d="M5.5 2.2H8.8a1.2 1.2 0 0 1 1.2 1.2v3.3" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round"/>
          <rect x="2" y="4.2" width="6" height="6" rx="1.2" fill="none" stroke="currentColor" stroke-width="1"/>
        </svg>
      </button>
      <button v-if="!webRuntime" class="titlebar-btn window-control titlebar-btn-close" :class="{ 'titlebar-btn-close-rounded': !isMaximized }" type="button" @click="close" title="关闭" aria-label="关闭">
        <!-- 窗口图标共用 14px 画布与同一档笔画。 -->
        <svg width="14" height="14" viewBox="0 0 12 12">
          <path d="M2 2 10 10M10 2 2 10" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round"/>
        </svg>
      </button>
    </div>
  </div>
</template>

<style scoped>
.titlebar.titlebar-outer {
  height: 38px;
  flex: 0 0 38px;
  overflow: hidden;
  border-bottom: none;
  background: transparent;
}
.titlebar-brandcell {
  width: auto;
  flex: 0 0 auto;
  align-self: stretch;
  display: flex;
  align-items: center;
  justify-content: flex-start;
  padding: 0 0 0 7px;
  z-index: 2;
  pointer-events: none;
}
.titlebar-brandcell.locked-brand { padding-left: 14px; }
.titlebar-outer .sidebar-toggle {
  position: relative;
  z-index: 2;
  width: 28px;
  height: 28px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  pointer-events: auto;
  flex-shrink: 0;
  transition: background-color 140ms var(--ease-out, ease), color 140ms var(--ease-out, ease);
}
.titlebar-outer .sidebar-toggle:hover { background: var(--bg-hover, var(--hover-chrome)); color: var(--text); }
.titlebar-outer .sidebar-toggle:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.titlebar-outer .titlebar-lock {
  position: relative;
  margin-right: 10px;
}
.titlebar-outer .titlebar-lock::after {
  content: '';
  position: absolute;
  right: -5px;
  top: 50%;
  transform: translateY(-50%);
  width: 1px;
  height: 12px;
  background: var(--border-strong);
  opacity: 0.5;
  pointer-events: none;
}
.app-root.web-runtime .titlebar-outer .titlebar-lock {
  margin-right: 0;
}
.app-root.web-runtime .titlebar-outer .titlebar-lock::after {
  display: none;
}
.titlebar-outer .titlebar-page { position: relative; flex: 1; min-width: 0; height: 100%; display: flex; align-items: center; gap: 6px; padding-left: 4px; z-index: 1; pointer-events: none; }
.titlebar-app,
.app-root:not(.web-runtime) .locked-brand {
  display: flex;
  align-items: center;
  gap: 3px;
}
.titlebar-app {
  width: auto;
  height: 28px;
  padding: 0 7px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  cursor: pointer;
  pointer-events: auto;
  transition: background-color 140ms var(--ease-out, ease);
}
.titlebar-app:hover, .titlebar-app[aria-expanded="true"] { background: var(--hover-bg); }
.titlebar-wordmark {
  display: block;
  color: var(--text);
  font-size: 15px;
  letter-spacing: -0.02em;
  font-weight: 650;
  line-height: 20px;
}
.locked-brand .titlebar-wordmark { letter-spacing: -0.01em; }
.app-menu-title { padding: 8px 12px 6px; color: var(--text-muted); font-size: var(--text-xs); font-weight: 600; }
.web-running { display: inline-flex; align-items: center; gap: 5px; height: 24px; padding: 0 9px; margin-right: 4px; border: 1px solid var(--border); border-radius: var(--radius-pill); color: var(--text-secondary); background: var(--chip-bg); font: inherit; font-size: var(--text-xs); cursor: pointer; transition: border-color 140ms var(--ease-out, ease), color 140ms var(--ease-out, ease); }
.web-running:hover { border-color: var(--border-hi); color: var(--text); }
.web-running-dot { width: 7px; height: 7px; border-radius: 50%; background: var(--ok); }
.titlebar {
  background: transparent;
  display: flex;
  align-items: center;
  position: relative;
  user-select: none;
  -webkit-user-select: none;
  flex-shrink: 0;
}

.titlebar.titlebar-locked {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  z-index: 30;
  height: 38px;
  background: transparent;
  backdrop-filter: none;
  -webkit-backdrop-filter: none;
  border-bottom: none;
}

/* 整条都是拖拽区，右端那一排靠 z-index 压在它上面：
   这样同步钮在不在（要配齐备份密码 + 云端才现身）都不用回来改这里的魔法数 */
.titlebar-drag {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
}

.titlebar-buttons {
  display: flex;
  height: 100%;
  margin-left: auto;
  align-items: center;
  gap: 0;
  padding-right: 0;
  flex-shrink: 0;
  z-index: 1;
}

/* 目录开关固定在窗口工具位；空槽不占宽，窗口按钮的占位宽度会把它算进去。 */
.titlebar-fixed-tools { order: -1; display: flex; align-items: center; gap: 2px; }
.titlebar-fixed-tools:empty { display: none; }

/* 顶栏按钮统一为 34×28 圆角片 */
.titlebar-btn {
  width: 34px;
  height: 28px;
  border: none;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 6px;
  transition: background-color 120ms, color 120ms;
  flex-shrink: 0;
}

.titlebar-btn:hover {
  background: var(--bg-hover, var(--hover-chrome));
  color: var(--text);
}

.titlebar-buttons .window-control {
  width: 46px;
  height: 100%;
  border-radius: 0;
  margin-left: 0;
}
.titlebar-buttons .window-control:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
.titlebar-locked .window-control:not(:hover) { color: var(--text-secondary); }

.titlebar-buttons .titlebar-btn-close-rounded { border-top-right-radius: 8px; }

.titlebar-btn-close:hover {
  background: #c42b1c;
  color: #ffffff;
}

.quick-trigger {
  pointer-events: auto; display: inline-flex; align-items: center; gap: 7px; height: 26px; padding: 0 9px;
  border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--chip-bg);
  color: var(--text-secondary); font: inherit; font-size: var(--text-xs); cursor: pointer; white-space: nowrap;
}
.quick-trigger kbd {
  color: var(--text-muted);
  font: 11px/16px var(--font-ui);
  margin-inline-start: auto;
  padding-inline: 5px;
  background: var(--stage-bg);
  border: 1px solid var(--border);
  border-radius: 4px;
}
@media (min-width: 900px) {
  .app-root:not(.sidebar-hidden, .sidebar-collapsed) .titlebar-outer .titlebar-brandcell {
    width: calc(var(--sidebar-rail-w) - 40px);
  }
  .app-root.web-runtime:not(.sidebar-hidden, .sidebar-collapsed) .titlebar-outer .titlebar-brandcell {
    width: calc(var(--sidebar-rail-w) - 4px);
  }
  .quick-trigger { width: clamp(210px, 23vw, 320px); height: 28px; border-radius: 8px; background: var(--surface); }
}

.quick-trigger:hover { background: var(--hover-chrome); color: var(--text); }
.quick-trigger:focus-visible { outline: 2px solid var(--accent); }
@media (max-width: 899px) {
  .quick-trigger kbd, .quick-trigger span { display: none; }
}
.web-modules-toggle { display: none; }

@media (max-width: 899px) {
  .titlebar-outer .sidebar-toggle { display: none; }
}

.app-root.sidebar-hidden.web-runtime .titlebar-brandcell { padding: 0 12px; }
</style>
