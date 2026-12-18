<script setup lang="ts">
import AppearanceSettings from './AppearanceSettings.vue'
import QuotaHudSettings from './QuotaHudSettings.vue'
import ChangePasswordDialog from './ChangePasswordDialog.vue'
import './settings-dialog.css'
import BrandLogo from '../shared/BrandLogo.vue'
import WebAccessPane from './WebAccessPane.vue'
import BackupPane from './BackupPane.vue'
import ProfilesPane from './ProfilesPane.vue'
import { ref, computed, onMounted, shallowReactive, watch } from 'vue'
import { getVersion } from '@tauri-apps/api/app'
import { settingsApi } from '../../services/api/settings'
import { allModuleGroups, moduleFlags, loadModuleFlags } from '../../modules/state'
import { FIXED_TAB_LABELS, MODULES, moduleById, type ModuleId, type SettingsTabId } from '../../modules/registry'
import { toggleModule } from '../../modules/runtime'
import { errText } from '../../services/api/backup'
import { useToastStore } from '../../stores/toast'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { useDialogFocus } from '../../composables/useDialogFocus'
import AppIcon from '../shared/AppIcon.vue'

const toastStore = useToastStore()

const emit = defineEmits<{
  close: []
  openChangeNoteKey: [mode: 'unlock' | 'change']
  restored: []
}>()

const show = ref(true)
const showChangePassword = ref(false)
const props = defineProps<{ initialTab?: SettingsTabId }>()

const isValidTab = (id?: SettingsTabId): id is SettingsTabId => {
  if (!id) return false
  if (id in FIXED_TAB_LABELS) return true
  const m = MODULES.find((x) => x.id === id)
  return !!m?.settings
}

const tab = ref<SettingsTabId>(isValidTab(props.initialTab) ? props.initialTab : 'appearance')
// 弹窗已经开着时换页签不会重挂，得跟着 external 请求走
watch(() => props.initialTab, (value) => {
  if (isValidTab(value)) tab.value = value
})
// 存 0 表示不开自动锁定，useAutoLock 读到 0 直接跳过这一轮
const autoLockEnabled = ref(false)
const autoLockTimeout = ref(5)
const idleLockPasswordless = ref(false)
const savingIdleLockPasswordless = ref(false)
const lockOnClose = ref(false)
const lockOnSystemLock = ref(false)
/** 关于页的版本号取自运行时应用版本，取不到就不显示，别再写死一个假版本 */
const appVersion = ref('')

const settingsModules = MODULES.filter(m => m.settings)
const tabLabel = computed(() => {
  if (tab.value in FIXED_TAB_LABELS) {
    return FIXED_TAB_LABELS[tab.value as keyof typeof FIXED_TAB_LABELS]
  }
  return tab.value === 'codex' ? 'Codex 设置' : tab.value === 'notes' ? '笔记设置' : moduleById(tab.value as ModuleId).settings?.label ?? ''
})

// 模块配置面板：首次点开才加载，之后 v-show 常驻
const paneCache = shallowReactive<Partial<Record<ModuleId, Awaited<ReturnType<NonNullable<(typeof MODULES)[number]['settings']>['pane']>>>>>({})

watch(
  () => {
    const module = settingsModules.find(m => m.id === tab.value)
    return module && moduleFlags[module.id] ? module : undefined
  },
  async (module) => {
    if (module?.settings && !paneCache[module.id]) {
      paneCache[module.id] = await module.settings.pane()
    }
  },
  { immediate: true },
)

const loadSettings = async () => {
  await loadModuleFlags()
  await Promise.all(settingsModules.filter(m => moduleFlags[m.id]).map(m => m.settings!.load?.()))
  try {
    const timeout = await settingsApi.getSetting('auto_lock_timeout')
    const minutes = parseInt(timeout)
    if (!isNaN(minutes) && minutes > 0) {
      autoLockEnabled.value = true
      autoLockTimeout.value = Math.min(60, minutes)
    }
    idleLockPasswordless.value = await settingsApi.getSetting('idle_lock_passwordless') === 'true'
    const lockClose = await settingsApi.getSetting('lock_on_close')
    lockOnClose.value = lockClose === 'true'
    const lockSession = await settingsApi.getSetting('lock_on_system_lock')
    lockOnSystemLock.value = lockSession === 'true'
  } catch { /* 读不到就保持默认 */ }
}

const saveAutoLock = async () => {
  if (autoLockEnabled.value) {
    // 关掉再打开要回到原来的分钟数，所以关闭时不动这个值，只在落盘时写 0
    autoLockTimeout.value = Math.max(1, Math.min(60, autoLockTimeout.value))
  }
  const value = autoLockEnabled.value ? autoLockTimeout.value : 0
  try {
    await settingsApi.setSetting('auto_lock_timeout', value.toString())
    toastStore.showToast(value ? '设置已保存' : '已关闭自动锁定')
  } catch (e: any) {
    toastStore.showToast('保存失败: ' + e.message, 'error')
  }
}

const saveIdleLockPasswordless = async (event: Event) => {
  const input = event.target as HTMLInputElement
  const enabled = input.checked
  savingIdleLockPasswordless.value = true
  try {
    await settingsApi.setSetting('idle_lock_passwordless', String(enabled))
    idleLockPasswordless.value = enabled
    toastStore.showToast('设置已保存')
  } catch (e: any) {
    input.checked = idleLockPasswordless.value
    toastStore.showToast('保存失败：' + (e.message ?? e), 'error')
  } finally {
    savingIdleLockPasswordless.value = false
  }
}

const saveLockOnClose = async () => {
  try {
    await settingsApi.setSetting('lock_on_close', lockOnClose.value.toString())
    toastStore.showToast('设置已保存')
  } catch (e: any) {
    toastStore.showToast('保存失败: ' + e.message, 'error')
  }
}

const saveLockOnSystemLock = async () => {
  try {
    await settingsApi.setSetting('lock_on_system_lock', lockOnSystemLock.value.toString())
    toastStore.showToast('设置已保存')
  } catch (e: any) {
    toastStore.showToast('保存失败: ' + e.message, 'error')
  }
}

/** 开关只有一条路径：落库成功才认，失败由状态层扳回；路由与页面跟着收 */
const onToggleModule = async (id: ModuleId, e: Event) => {
  const on = (e.target as HTMLInputElement).checked
  try {
    await toggleModule(id, on)
    toastStore.showToast(on ? moduleById(id).title + '已开启' : '设置已保存')
  } catch (err: any) {
    toastStore.showToast((on ? '开启失败: ' : '关闭失败: ') + errText(err), 'error')
  }
}

const close = () => {
  show.value = false
  emit('close')
}

function openChangePassword(event: MouseEvent) {
  (event.currentTarget as HTMLButtonElement).focus({ preventScroll: true })
  showChangePassword.value = true
}

useEscapeClose(close, () => show.value)
const panel = ref<HTMLElement | null>(null)
const { trapFocus } = useDialogFocus(panel, { initialFocus: '.nav-tab.on' })

onMounted(() => {
  loadSettings()
  getVersion()
    .then((v) => (appVersion.value = v))
    .catch(() => {})
})
</script>

<template>
  <Transition name="dialog">
    <div v-if="show" class="dialog-overlay settings-overlay" @mousedown.self.prevent @click.self="close">
      <div ref="panel" class="modal wide settings-dialog settings-surface" role="dialog" aria-modal="true" aria-label="设置" tabindex="-1" @keydown.tab="trapFocus">
        <aside class="settings-nav">
          <div class="nav-brand">
            <h2>设置</h2>
          </div>
          <div class="settings-nav-scroll">
            <div class="nav-group" role="group" aria-label="通用">
              <div class="nav-group-label">通用</div>
              <button class="nav-tab" type="button" :class="{ on: tab === 'appearance' }" :aria-pressed="tab === 'appearance'" @click="tab = 'appearance'">
                <span>{{ FIXED_TAB_LABELS.appearance }}</span>
              </button>
              <button class="nav-tab" type="button" :class="{ on: tab === 'hud' }" :aria-pressed="tab === 'hud'" @click="tab = 'hud'">
                <span>{{ FIXED_TAB_LABELS.hud }}</span>
              </button>
              <button class="nav-tab" type="button" :class="{ on: tab === 'modules' }" :aria-pressed="tab === 'modules'" @click="tab = 'modules'">
                <span>{{ FIXED_TAB_LABELS.modules }}</span>
              </button>
            </div>
            <div class="nav-group" role="group" aria-label="模块配置">
              <div class="nav-group-label">模块配置</div>
              <button
                v-for="m in settingsModules"
                :key="m.id"
                class="nav-tab" type="button"
                :class="{ on: tab === m.id }"
                :aria-pressed="tab === m.id"
                @click="tab = m.id"
              >
                <span>{{ m.settings!.label }}</span>
              </button>
            </div>
            <div class="nav-group" role="group" aria-label="数据与安全">
              <div class="nav-group-label">数据与安全</div>
              <button class="nav-tab" type="button" :class="{ on: tab === 'web' }" :aria-pressed="tab === 'web'" @click="tab = 'web'">
                <span>{{ FIXED_TAB_LABELS.web }}</span>
              </button>
              <button class="nav-tab" type="button" :class="{ on: tab === 'profiles' }" :aria-pressed="tab === 'profiles'" @click="tab = 'profiles'">
                <span>{{ FIXED_TAB_LABELS.profiles }}</span>
              </button>
              <button class="nav-tab" type="button" :class="{ on: tab === 'backup' }" :aria-pressed="tab === 'backup'" @click="tab = 'backup'">
                <span>{{ FIXED_TAB_LABELS.backup }}</span>
              </button>
              <button class="nav-tab" type="button" :class="{ on: tab === 'security' }" :aria-pressed="tab === 'security'" @click="tab = 'security'">
                <span>{{ FIXED_TAB_LABELS.security }}</span>
              </button>
              <button class="nav-tab" type="button" :class="{ on: tab === 'about' }" :aria-pressed="tab === 'about'" @click="tab = 'about'">
                <span>{{ FIXED_TAB_LABELS.about }}</span>
              </button>
            </div>
          </div>
        </aside>

        <div class="settings-main">
          <header class="modal-head settings-head">
            <h3>{{ tabLabel }}</h3>
            <button class="dialog-close modal-close" type="button" aria-label="关闭" @click="close" title="关闭">
              <AppIcon name="x" :size="16" />
            </button>
          </header>

          <!-- 模块 -->
          <section v-show="tab === 'modules'" class="modal-body settings-pane">
            <p class="pane-hint">关闭模块会隐藏入口，保留数据和口令。</p>
            <div v-for="group in allModuleGroups" :key="group.id" class="setting-group">
              <div class="group-title">{{ group.label }}</div>
              <div class="group-content">
                <div v-for="m in group.modules" :key="m.id" class="setting-item">
                  <div class="setting-info">
                    <span class="setting-name">{{ m.title }}</span>
                    <span class="setting-desc">{{ m.desc }}</span>
                  </div>
                  <label class="switch">
                    <input type="checkbox" role="switch" :aria-label="m.title" :checked="moduleFlags[m.id]" @change="onToggleModule(m.id, $event)" />
                    <span class="switch-slider"></span>
                  </label>
                </div>
              </div>
            </div>
          </section>

          <section v-if="tab === 'web'" class="modal-body settings-pane"><WebAccessPane /></section>

          <!-- 档案 -->
          <section v-show="tab === 'profiles'" class="modal-body settings-pane">
            <ProfilesPane />
          </section>

          <!-- 模块配置面板：首开挂载，之后常驻 -->
          <section v-for="m in settingsModules" v-show="tab === m.id" :key="m.id" class="modal-body settings-pane">
            <component v-if="moduleFlags[m.id] && paneCache[m.id]" :is="paneCache[m.id]"
              @open-change-note-key="emit('openChangeNoteKey', $event)" />
            <p v-else-if="!moduleFlags[m.id]" class="pane-hint">请先在功能模块页开启{{ m.title }}。</p>
          </section>

          <section v-if="tab === 'hud'" class="modal-body settings-pane"><QuotaHudSettings /></section>
          <section v-show="tab === 'appearance'" class="modal-body settings-pane">
            <AppearanceSettings />
          </section>

          <!-- 数据与备份 -->
          <section v-show="tab === 'backup'" class="modal-body settings-pane">
            <BackupPane @restored="emit('restored')" />
          </section>

          <!-- 安全 -->
          <section v-show="tab === 'security'" class="modal-body settings-pane">
            <div class="group-content">
              <div class="setting-item">
                <div class="setting-info">
                  <span class="setting-name">主密码</span>
                  <span class="setting-desc">修改后旧 Web 会话需重登</span>
                </div>
                <button type="button" class="btn btn-ghost action-btn" @click="openChangePassword">修改主密码</button>
              </div>
              <div class="setting-item">
                <div class="setting-info">
                  <span class="setting-name">闲置自动锁定</span>
                </div>
                <div class="setting-control">
                  <input
                    type="number"
                    class="number-input"
                    v-model.number="autoLockTimeout"
                    min="1"
                    max="60"
                    :disabled="!autoLockEnabled"
                    @change="saveAutoLock"
                  />
                  <span class="unit">分钟</span>
                  <label class="switch">
                    <input type="checkbox" role="switch" aria-label="闲置自动锁定" v-model="autoLockEnabled" @change="saveAutoLock" />
                    <span class="switch-slider"></span>
                  </label>
                </div>
              </div>
              <div class="setting-item">
                <div class="setting-info">
                  <span class="setting-name">闲置锁定后免输密码</span>
                  <span class="setting-desc">锁定后，点击「继续使用」即可返回工作台。</span>
                </div>
                <label class="switch">
                  <input type="checkbox" role="switch" aria-label="闲置锁定后免输密码" :checked="idleLockPasswordless" :disabled="!autoLockEnabled || savingIdleLockPasswordless" @change="saveIdleLockPasswordless" />
                  <span class="switch-slider"></span>
                </label>
              </div>
              <div class="setting-item">
                <div class="setting-info">
                  <span class="setting-name">关闭主窗口时锁定</span>
                </div>
                <label class="switch">
                  <input type="checkbox" role="switch" aria-label="关闭窗口时锁定" v-model="lockOnClose" @change="saveLockOnClose" />
                  <span class="switch-slider"></span>
                </label>
              </div>
              <div class="setting-item">
                <div class="setting-info">
                  <span class="setting-name">系统锁屏时自动锁定</span>
                </div>
                <label class="switch">
                  <input type="checkbox" role="switch" aria-label="系统锁屏时锁定" v-model="lockOnSystemLock" @change="saveLockOnSystemLock" />
                  <span class="switch-slider"></span>
                </label>
              </div>
            </div>
          </section>

          <!-- 关于 -->
          <section v-show="tab === 'about'" class="modal-body settings-pane">
            <div class="settings-about">
              <div class="about-logo"><BrandLogo /></div>
              <div class="about-name">案头 Desko</div>
              <div v-if="appVersion" class="about-version">v{{ appVersion }}</div>
              <p>面向开发者的本地加密个人桌面工作台，集成笔记、网址收藏、验证码、传输、穿透与 Codex 管理。</p>
            </div>
          </section>
        </div>
      </div>
    </div>
  </Transition>
  <Teleport to="body">
    <ChangePasswordDialog v-if="showChangePassword" @close="showChangePassword = false" />
  </Teleport>
</template>

<style scoped>
.settings-main { display: flex; flex-direction: column; flex: 1; min-width: 0; min-height: 0; }
.settings-nav-scroll { min-height: 0; }
.settings-about { display: flex; flex-direction: column; align-items: center; gap: 10px; padding: 42px 20px; text-align: center; }
.about-logo { width: 48px; height: 48px; }
.about-name { font-size: 17px; font-weight: 600; }
.about-version { color: var(--accent); font: 12px var(--font-mono); }
.settings-about p { max-width: 300px; margin: 0; color: var(--text-2); }
</style>
