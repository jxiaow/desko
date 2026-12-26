<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, ref, onMounted, onUnmounted } from 'vue'
import { useRouter } from 'vue-router'
import { storeToRefs } from 'pinia'
import { useAuthStore } from './stores/auth'
import { useToastStore } from './stores/toast'
import { useConfirmStore } from './stores/confirm'
import { usePasswordStore } from './stores/password'
import { useEntriesStore } from './stores/entries'
import { useFileShortcutsStore } from './stores/fileShortcuts'
import { useNotesStore } from './stores/notes'
import { useAutoLock, type LockRequest } from './composables/useAutoLock'
import { useClipboard } from './composables/useClipboard'
import { provideListFilter } from './composables/useListFilter'
import { provideRecordNavigation } from './composables/useRecordNavigation'
import type { RecordModule } from './components/layout/workspaceSearch'
import { useWorkspaceDirectory } from './composables/useWorkspaceDirectory'
import { installHoverGuard } from './utils/hoverGuard'
import { isPageShortcutBlocked } from './utils/pageShortcuts'
import { enabledModules, bootEnabledModules, flushModulesBeforeLock, lockEnabledModules } from './modules/state'
import { stopModuleSync } from './modules/runtime'
import { activeCodexQuotaTimer, requestCodexAccountsView } from './services/codexState'
import {
  activateCodexHudBridge,
  deactivateCodexHudBridge,
  suspendCodexHudData,
  setCodexHudOpenHandler,
} from './services/codexHud'
import { resetAiOverview } from './services/aiOverview'
import { activeAgyQuotaDistro, agyAccountsViewRequest } from './services/api/antigravity'
import { REMINDERS_OPEN, showRemindersRequest } from './services/noteReminders'
import type { HudSource } from './utils/codexHud'
import type { SettingsTabId } from './modules/registry'
import TitleBar from './components/layout/TitleBar.vue'
import Sidebar from './components/layout/Sidebar.vue'
import CodexWorkspace from './components/layout/CodexWorkspace.vue'
import ModuleRouterView from './components/layout/ModuleRouterView.vue'
import WebTabBar from './components/layout/WebTabBar.vue'
import WebModuleDrawer from './components/layout/WebModuleDrawer.vue'
import SetupPage from './components/auth/SetupPage.vue'
import UnlockPage from './components/auth/UnlockPage.vue'
import { authApi } from './services/api/auth'
import { isWebRuntime } from './services/runtime'
import { sidebarCollapsed } from './services/sidebar'
import QuickNavigator from './components/layout/QuickNavigator.vue'
import NoteLockDialog from './components/notes/NoteLockDialog.vue'
import ToastNotification from './components/shared/ToastNotification.vue'
import ConfirmDialog from './components/shared/ConfirmDialog.vue'
import QuitDialog from './components/shared/QuitDialog.vue'

const SettingsDialog = defineAsyncComponent(() => import('./components/settings/SettingsDialog.vue'))
const WebSettingsDialog = defineAsyncComponent(() => import('./components/settings/WebSettingsDialog.vue'))
const router = useRouter()
const sidebarHidden = computed(() => !enabledModules.value.length || router.currentRoute.value.name === 'start')
const {
  directoryAvailable, directoryVisible, directoryCompact, directoryPinned,
  toggleDirectoryPin, toggleDirectory, closeDirectory, restoreDirectory,
} = useWorkspaceDirectory()
const authStore = useAuthStore()
const { appState } = storeToRefs(authStore)
const { checkInitialized, lock } = authStore
const toastStore = useToastStore()
const { toast } = storeToRefs(toastStore)
const confirmStore = useConfirmStore()
const { confirmDialog } = storeToRefs(confirmStore)
const { handleConfirm, clearConfirm } = confirmStore
const passwordStore = usePasswordStore()
const { evictExpiredPasswords, clearSensitiveState } = passwordStore
const { clearClipboardTimer } = useClipboard()

const showNavigator = ref(false)
const showSettings = ref(false)
const showWebModules = ref(false)
const settingsInitialTab = ref<SettingsTabId>('appearance')
const compactSidebarQuery = typeof window.matchMedia === 'function' ? window.matchMedia('(max-width: 899px)') : null
const compactSidebar = ref(compactSidebarQuery?.matches ?? false)
const syncCompactSidebar = (event: MediaQueryListEvent) => { compactSidebar.value = event.matches }
const sidebarIsCompact = computed(() => compactSidebar.value || (!isWebRuntime() && sidebarCollapsed.value))
/** 小记口令没在手时，设置页那一步得先解锁再改，mode 就是当前该问哪一句 */
const noteKeyMode = ref<'unlock' | 'change' | null>(null)

const onNoteKeyDone = () => {
  if (noteKeyMode.value === 'unlock') {
    noteKeyMode.value = 'change'
    return
  }
  noteKeyMode.value = null
}

function openSettings(tab: SettingsTabId) {
  showNavigator.value = false
  settingsInitialTab.value = tab
  showSettings.value = true
}
// 模块页摘要行等处请求直达设置弹窗的某个页签
const onOpenSettingsTab = (e: Event) => {
  openSettings((e as CustomEvent<SettingsTabId>).detail)
}

let lockInFlight: Promise<void> | null = null
let lockGeneration = 0
const recordHandlers = provideRecordNavigation()
const listFilter = provideListFilter()
const searchCurrent = ref(false)
function openSearch(current = false) {
  searchCurrent.value = current
  showNavigator.value = true
}
async function openRecord(module: RecordModule, id: string, session?: boolean) {
  if (lockInFlight) return
  const generation = lockGeneration
  try {
    await router.push({ name: module })
    await nextTick()
    if (generation !== lockGeneration || appState.value !== 'unlocked' || router.currentRoute.value.name !== module
      || !enabledModules.value.some(item => item.id === module)) return
    await recordHandlers.get(module)?.(id, session)
  } catch {
    if (generation === lockGeneration) toastStore.showToast('无法定位该项目，请稍后重试', 'error')
  }
}

let lockIsForced = false
let lockResetsDrafts = false
let lockAllowsResume = false
const finishLock = async (allowResume: boolean, generation: number) => {
  // 在挂件释放定时器、工作区卸载之前记录运行中的任务。账号与密钥不经过此参数。
  const timers = { codex: activeCodexQuotaTimer(), agyDistro: activeAgyQuotaDistro.value }
  // 主窗口清除账号与会话，挂件切换到专用的实时聚合读取。
  suspendCodexHudData()
  resetAiOverview()
  showNavigator.value = false
  showWebModules.value = false
  showSettings.value = false
  noteKeyMode.value = null
  clearConfirm()
  // Browser logout may wait for an offline server. Hide private UI and clear
  // local state immediately; transport serializes the cookie-changing requests.
  const webLogout = isWebRuntime() ? authApi.lock() : null
  if (webLogout) stopModuleSync()
  if (webLogout) appState.value = 'locked'
  else if (allowResume) {
    const suspended = await authApi.lockForIdle(timers)
    if (generation !== lockGeneration) return
    if (suspended) appState.value = 'idle-locked'
    else await lock(timers)
  } else await lock(timers)
  if (generation !== lockGeneration) return
  clearSensitiveState()
  useEntriesStore().clearSession()
  useFileShortcutsStore().clearSession()
  // 撤销操作的提示可能包含加密笔记正文。
  if (webLogout || toast.value.action) toastStore.toast = { show: false, message: '', type: 'info' }
  // 会话明文随密钥一起收回，禁用过的模块也清理。
  lockEnabledModules()
  // 撤销旧密码清除定时器，避免解锁后的新剪贴板被误删。
  clearClipboardTimer()
  try { await navigator.clipboard.writeText('') } catch {}
  if (webLogout) await webLogout
}

const doLock = (request: LockRequest = {}): Promise<void> => {
  const { resetDrafts = false } = request
  const forced = request.forced === true || resetDrafts
  const allowResume = request.allowResume === true && !resetDrafts && !isWebRuntime()
  if (lockInFlight && (allowResume
    || !lockAllowsResume && (!resetDrafts || lockResetsDrafts) && (!forced || lockIsForced))) return lockInFlight
  const generation = ++lockGeneration
  lockIsForced = forced
  lockResetsDrafts = resetDrafts
  lockAllowsResume = allowResume
  const run = async () => {
    if (forced) {
      if (resetDrafts) {
        // Restore replaced the database: old edits must never replay into it.
        useNotesStore().discardDraftsForRestore()
      } else {
        // Native has already revoked the key at its deadline; bypass a stalled save RPC.
        try { await useNotesStore().forceSealDrafts() } catch (e: any) {
          useNotesStore().dropUnsealedDrafts()
          toastStore.showToast('强制锁定时草稿保留失败：' + (e.message ?? e), 'error')
        }
      }
    } else if (appState.value !== 'idle-locked') {
      try { await flushModulesBeforeLock() } catch (e: any) {
        if (generation === lockGeneration) toastStore.showToast('锁定已取消：' + (e.message ?? e), 'error')
        return
      }
    }
    if (generation === lockGeneration) await finishLock(allowResume, generation)
  }
  const task = run().finally(() => {
    if (generation === lockGeneration) lockInFlight = null
  })
  lockInFlight = task
  return task
}

useAutoLock(doLock, evictExpiredPasswords)

const openAccountFromHud = (source: HudSource) => {
  if (source === 'antigravity') {
    agyAccountsViewRequest.value++
    void router.push('/antigravity')
  } else {
    requestCodexAccountsView()
    void router.push('/codex')
  }
}

let openRemindersAfterUnlock = false
const openRemindersFromHud = () => {
  openRemindersAfterUnlock = appState.value !== 'unlocked'
  if (openRemindersAfterUnlock) return
  if (!router.hasRoute('notes')) {
    toastStore.showToast('请在模块设置中启用笔记，查看待办提醒')
    return
  }
  void router.push({ name: 'notes' }).then(() => {
    if (router.currentRoute.value.name === 'notes') showRemindersRequest.value = true
  })
}

const bootModules = async () => {
  const generation = lockGeneration
  await bootEnabledModules()
  if (generation !== lockGeneration || appState.value !== 'unlocked') return
  if (openRemindersAfterUnlock) openRemindersFromHud()
  setCodexHudOpenHandler(openAccountFromHud)
  await activateCodexHudBridge()
}
const onWebSessionExpired = () => {
  if (isWebRuntime()) void doLock({ forced: true, resetDrafts: true })
}
let unlistenKdfWarning: (() => void) | null = null
let unlistenReminders: (() => void) | null = null

onMounted(async () => {
  await restoreDirectory()
  if (!isWebRuntime()) {
    const { listen } = await import('@tauri-apps/api/event')
    unlistenKdfWarning = await listen('auth-kdf-upgrade-warning', () => {
      toastStore.showToast('口令保护升级未完成，已按原格式解锁', 'error')
    })
    unlistenReminders = await listen(REMINDERS_OPEN, openRemindersFromHud)
  }
  await checkInitialized()
  setCodexHudOpenHandler(openAccountFromHud)
  if (appState.value === 'unlocked') {
    await bootModules()
  } else {
    await activateCodexHudBridge(false)
  }

  if (compactSidebarQuery) {
    compactSidebar.value = compactSidebarQuery.matches
    compactSidebarQuery.addEventListener('change', syncCompactSidebar)
  }
  // WebView 收不到窗口隐藏/最小化时的 mouseleave，:hover 与 tooltip 会残留到下次打开
  installHoverGuard()
  window.addEventListener('desko:open-settings-tab', onOpenSettingsTab)
  window.addEventListener('keydown', onGlobalKey)
  window.addEventListener('desko:web-session-expired', onWebSessionExpired)
})

onUnmounted(() => {
  compactSidebarQuery?.removeEventListener('change', syncCompactSidebar)
  setCodexHudOpenHandler(null)
  void deactivateCodexHudBridge()
  unlistenKdfWarning?.()
  unlistenReminders?.()
  showRemindersRequest.value = false
  window.removeEventListener('desko:open-settings-tab', onOpenSettingsTab)
  window.removeEventListener('keydown', onGlobalKey)
  window.removeEventListener('desko:web-session-expired', onWebSessionExpired)
})

function onGlobalKey(e: KeyboardEvent) {
  if (!isWebRuntime() && appState.value === 'unlocked' && !e.defaultPrevented && !e.isComposing
    && e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'l') {
    e.preventDefault()
    if (!e.repeat) void doLock()
    return
  }

  if (appState.value !== 'unlocked' || isPageShortcutBlocked(e)) return
  const current = e.key.toLowerCase() === 'f' && !!listFilter.value
  if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && (e.key.toLowerCase() === 'k' || current)) {
    if (showSettings.value || showWebModules.value || document.querySelector('[aria-modal="true"], dialog[open]')) return
    e.preventDefault()
    if (!e.repeat) openSearch(current)
    return
  }

  // Ctrl/Cmd+B 只切换当前模块的辅助目录。
  if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'b' && directoryAvailable.value) {
    e.preventDefault()
    toggleDirectory()
  }
}
</script>

<template>
  <div class="app-root app-win codex-layout" :class="{ 'auth-shell': appState !== 'unlocked', 'sidebar-collapsed': sidebarIsCompact, 'sidebar-hidden': appState === 'unlocked' && sidebarHidden, 'web-runtime': isWebRuntime() }" :style="{ '--sidebar-rail-w': appState === 'unlocked' && sidebarHidden ? '0px' : undefined }">
    <!-- 锁定/初始化态：顶栏浮在页面上；解锁态：顶栏横跨工作区。 -->
    <TitleBar
      v-if="appState !== 'unlocked'"
      is-locked
      @lock="doLock"
    />

    <div v-if="authStore.initFailed" class="auth-page">
      <section class="init-error" role="alert">
        <h2>无法读取档案状态</h2>
        <p>请确认档案所在的位置可用，然后重试。</p>
        <button class="btn-primary" type="button" :disabled="authStore.checking" @click="checkInitialized">
          {{ authStore.checking ? '正在读取…' : '重新读取' }}
        </button>
      </section>
    </div>
    <SetupPage v-else-if="appState === 'setup'" @setup-complete="bootModules" />
    <UnlockPage v-else-if="appState === 'locked' || appState === 'idle-locked'" @unlock-complete="bootModules" />

    <template v-else>
      <TitleBar @navigate="openSearch()" :sidebar-hidden="sidebarHidden" :modules-open="showWebModules" @lock="doLock" @show-modules="showWebModules = true" />
      <QuickNavigator v-if="showNavigator" :filter="listFilter" :current="searchCurrent" @record="openRecord" @close="showNavigator = false" @lock="doLock" @settings="openSettings" @reminders="openRemindersFromHud" />
      <div class="app-layout win-body">
        <Sidebar v-if="!sidebarHidden" :settings-active="showSettings" :compact="sidebarIsCompact" @open-settings="openSettings('appearance')" @lock="doLock" />
        <CodexWorkspace :directory-visible="directoryVisible" :directory-compact="directoryCompact" :directory-pinned="directoryPinned" @close-directory="closeDirectory" @toggle-directory="toggleDirectory" @toggle-directory-pin="toggleDirectoryPin"><ModuleRouterView /></CodexWorkspace>
      </div>
      <WebTabBar v-if="isWebRuntime()" :more-open="showWebModules" @more="showWebModules = true" />
    </template>

    <WebModuleDrawer
      v-if="showWebModules && appState === 'unlocked' && isWebRuntime()"
      @close="showWebModules = false"
      @navigate="showWebModules = false; openSearch()"
      @open-settings="showWebModules = false; openSettings('appearance')"
      @lock="doLock"
    />

    <SettingsDialog
      v-if="showSettings && appState === 'unlocked' && !isWebRuntime()"
      :initial-tab="settingsInitialTab"
      @close="showSettings = false"
      @open-change-note-key="noteKeyMode = $event"
      @restored="appState === 'unlocked' && doLock({ forced: true, resetDrafts: true })"
    />

    <WebSettingsDialog
      v-if="showSettings && appState === 'unlocked' && isWebRuntime()"
      :initial-tab="settingsInitialTab"
      @close="showSettings = false" @lock="doLock"
      @open-change-note-key="noteKeyMode = $event"
    />

    <NoteLockDialog
      v-if="noteKeyMode && appState === 'unlocked'"
      :mode="noteKeyMode"
      @close="noteKeyMode = null"
      @done="onNoteKeyDone"
    />

    <ToastNotification :toast="toast" />
    <ConfirmDialog v-if="appState === 'unlocked'" :dialog="confirmDialog" @confirm="handleConfirm" @cancel="clearConfirm" />
    <QuitDialog v-if="!isWebRuntime()" />
  </div>
</template>

<style scoped>
.app-root.web-runtime { height: 100dvh; }
.init-error { text-align: center; }
.init-error p { margin: 10px 0 20px; color: var(--text-secondary); }
.init-error button { min-height: 34px; padding-inline: 20px; }
</style>
