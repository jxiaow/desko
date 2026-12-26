<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch, watchEffect } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { isWebRuntime } from '../../services/runtime'
import { tunnelApi } from '../../services/api/tunnel'
import type { TunnelServiceRow, TunnelSplitReport } from '../../services/api/tunnel'
import { errText } from '../../services/api/backup'
import {
  tnLoaded as loaded,
  tnStatus as status,
  tnBinary as binary,
  tnProvision as provision,
  tnLogin as login,
  tnPollError as pollError,
  tnServices as services,
  tnRefresh as refresh,
  tnDomain as domain,
  tnDomainLoading as domainLoading,
  tnDomainError as domainError,
  tnLoadDomain as loadDomain,
  tnClearDomain as clearDomain,
} from '../../services/tunnelState'
import { useToastStore } from '../../stores/toast'
import AppIcon from '../shared/AppIcon.vue'
import TunnelSetupCard from './TunnelSetupCard.vue'
import TunnelServicesCard from './TunnelServicesCard.vue'
import TunnelServiceDialog from './TunnelServiceDialog.vue'
import { usePageHeadStore } from '../../stores/pageHead'
import { usePageActive } from '../../composables/usePageActive'
import TunnelModal from './TunnelModal.vue'
import { useWorkspaceLayout, workspaceToolbarTarget } from '../layout/workspaceLayout'

const toastStore = useToastStore()
const pageActive = usePageActive()

const web = isWebRuntime()
const busy = ref(false)
const savingBackground = ref(false)
async function setBackground(event: Event) {
  const input = event.target as HTMLInputElement
  input.checked = Boolean(status.value?.background)
  if (!status.value || savingBackground.value || busy.value) return
  savingBackground.value = true
  try {
    status.value = await tunnelApi.setBackground(!status.value.background)
    toastStore.showToast(status.value.background ? '退出 Desko 后隧道将继续运行' : '隧道将随 Desko 退出')
    await refreshNow()
  } catch (error) {
    toastStore.showToast(errText(error), 'error')
    await refreshNow()
  } finally {
    savingBackground.value = false
  }
}
const utilityDialog = ref<'diag' | 'setup' | null>(null)
const report = ref<TunnelSplitReport | null>(null)
const probing = ref(false)
const dialogRow = ref<TunnelServiceRow | null | undefined>(undefined)

const workspaceLayout = useWorkspaceLayout()
const setupCard = ref<InstanceType<typeof TunnelSetupCard> | null>(null)
const servicesCard = ref<InstanceType<typeof TunnelServicesCard> | null>(null)
const configureButton = ref<HTMLButtonElement | null>(null)
const utilityBusy = computed(() => probing.value || Boolean(setupCard.value?.acting)
  || (utilityDialog.value === 'setup' && domainLoading.value))

function closeUtility() {
  const restoreSetupFocus = utilityDialog.value === 'setup'
  utilityDialog.value = null
  if (restoreSetupFocus) {
    void nextTick(() => {
      if (document.activeElement === document.body) configureButton.value?.focus({ preventScroll: true })
    })
  }
}

watch(() => provision.value?.authorized, (authorized) => {
  if (authorized) void loadDomain()
  else if (authorized === false) clearDomain()
}, { immediate: true })

const setupComplete = computed(() => {
  const step = provision.value?.step ?? 'no-binary'
  return !['no-binary', 'not-authorized', 'no-tunnel', 'missing-credentials'].includes(step)
})
const hasDiagAttention = computed(() => Boolean(pollError.value || report.value?.conflict || status.value?.note))

const pending = computed(() => services.value.some(service => !service.routed))
const state = computed(() => {
  if (status.value?.alive && status.value.registered) return '运行中'
  if (status.value?.alive) return '启动中'
  return '未启动'
})
const stateTone = computed(() => state.value === '运行中' ? 'ok'
  : state.value === '未启动' ? 'off' : 'warn')
const running = computed(() => status.value?.running ?? false)
const bound = computed(() => Boolean(status.value?.bound && provision.value?.tunnelId && services.value.length))
const canToggle = computed(() => Boolean(status.value?.alive) || bound.value)
const showConnection = computed(() => setupComplete.value || canToggle.value)
const setupProps = computed(() => ({
  provision: provision.value,
  login: login.value,
  binary: binary.value,
  busy: busy.value,
  domain: domain.value,
  domainLoading: domainLoading.value,
  domainError: domainError.value,
}))
const binaryState = computed(() => {
  const b = binary.value
  if (!b || !b.installed) return '未获取'
  return b.verified ? '已校验' : '未校验'
})

async function toggle() {
  if (busy.value || servicesCard.value?.acting) return
  busy.value = true
  try {
    if (running.value || (status.value?.alive ?? false)) {
      await tunnelApi.stop()
      toastStore.showToast('隧道已停止')
    } else {
      if (!provision.value?.tunnelId) return
      const s = await tunnelApi.start(provision.value.tunnelId, services.value)
      toastStore.showToast(s.registered ? '隧道已连接' : '隧道正在连接…')
    }
    await refresh()
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
    await refresh()
  } finally {
    busy.value = false
  }
}

/** 劈流只能主动查：同一条隧道两处并存不报错，只按地理就近分流量 */
async function probe() {
  if (probing.value) return
  probing.value = true
  try {
    report.value = await tunnelApi.probeConnectors()
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  } finally {
    probing.value = false
  }
}

// 注册要几秒，进程状态与服务列表又只在本地变化：只在页面活着时低频轮询，不常驻
let timer: number | undefined
let unlistenFocus: (() => void) | null = null
let disposed = false

async function refreshNow() {
  try {
    await refresh()
  } catch {
    /* 回读失败由下一次轮询补上，不打断刚做完的动作 */
  }
}

function refreshOnFocus() {
  if (pageActive.value && !busy.value) void refreshNow()
}

function refreshOnVisible() {
  if (document.visibilityState === 'visible') refreshOnFocus()
}

onMounted(() => {
  void refreshNow()
  timer = window.setInterval(() => {
    if (pageActive.value && !busy.value) void refresh().catch(() => undefined)
  }, 3000)
  window.addEventListener('focus', refreshOnFocus)
  document.addEventListener('visibilitychange', refreshOnVisible)
  // 浏览器里点完授权回 desko 的那一刻必须当场补一次：窗口被盖住期间 WebView2 把
  // 3 秒计时器节流到分钟级，只靠轮询就成了「授权完了界面一动不动」
  try {
    if (isWebRuntime()) return
    void getCurrentWindow().onFocusChanged(({ payload: hasFocus }) => {
      if (hasFocus) refreshOnFocus()
    }).then((unlisten) => {
      if (disposed) unlisten()
      else unlistenFocus = unlisten
    }).catch(() => undefined)
  } catch {
    /* 拿不到原生窗口句柄时仍由 DOM 聚焦、可见性变化与轮询补刷 */
  }
})

onUnmounted(() => {
  disposed = true
  if (timer) window.clearInterval(timer)
  window.removeEventListener('focus', refreshOnFocus)
  document.removeEventListener('visibilitychange', refreshOnVisible)
  unlistenFocus?.()
})

watch(pageActive, visible => { if (visible) refreshOnFocus() })
const pageHead = usePageHeadStore()
watchEffect(() => { if (pageActive.value) pageHead.setHead('内网穿透') })
</script>

<template>
  <div class="content-inner tunnel-page">
    <Teleport v-if="loaded && pageActive" to="#workspace-mobile-tools" :disabled="!workspaceLayout" defer>
      <div class="tunnel-heading" :class="{ 'stage-bar': !workspaceLayout }">
        <h1 v-if="!workspaceLayout">内网穿透</h1>
        <span class="badge tunnel-status" :class="stateTone" role="status">
          <span class="status-dot" aria-hidden="true"></span>{{ state }}
        </span>
        <span v-if="pending" class="badge warn tunnel-pending" role="status">待应用</span>
      </div>
    </Teleport>
    <Teleport v-if="loaded && pageActive" :to="workspaceToolbarTarget" :disabled="!workspaceLayout" defer>
      <div class="tunnel-toolbar">
        <button v-if="canToggle || services.length" class="btn-secondary toggle-btn" :class="{ 'ghost-danger': status?.alive }"
          type="button" :disabled="busy || !canToggle || servicesCard?.acting" :aria-busy="busy" @click="toggle">
          {{ busy ? '处理中…' : status?.alive ? '停止隧道' : pending ? '应用全部并启动' : '启动隧道' }}
        </button>
        <button class="btn-secondary diag-btn" :class="{ 'has-dot': hasDiagAttention }" type="button" @click="utilityDialog = 'diag'">连接诊断</button>
        <button ref="configureButton" class="btn-secondary" type="button" @click="utilityDialog = 'setup'">接入配置</button>
        <button class="btn-primary" type="button" :disabled="busy || servicesCard?.acting" @click="dialogRow = null">
          <AppIcon name="plus" :size="13" />
          添加映射
        </button>
      </div>
    </Teleport>
    <div v-if="!loaded" class="tn-card" aria-hidden="true">
      <div class="skeleton-row" v-for="n in 2" :key="n">
        <span class="skeleton-block"></span>
        <span class="skeleton-line w40"></span>
      </div>
    </div>

    <template v-else>
      <div v-if="pollError" class="tn-banner warn" role="alert">
        <AppIcon name="alert" :size="14" />
        <span class="tn-banner-text">无法读取状态：{{ pollError }}</span>
        <button class="btn-secondary banner-btn" type="button" @click="refreshNow">重试</button>
      </div>

      <div v-if="report?.conflict" class="tn-banner danger" role="alert">
        <AppIcon name="alert" :size="14" />
        <span class="tn-banner-text"><strong>出口异常：</strong>{{ report.message }}</span>
        <button class="btn-secondary banner-btn" type="button" @click="utilityDialog = 'diag'">查看诊断</button>
      </div>

      <div v-if="setupComplete && (domainError || (domain && domain.status !== 'active'))" class="tn-banner warn" role="alert">
        <AppIcon name="alert" :size="14" />
        <span class="tn-banner-text">{{ domainError ? `无法读取主域名：${domainError}` : `主域名 ${domain?.name} 尚未启用，请在 Cloudflare 完成域名接入后重试。` }}</span>
        <button class="btn-secondary banner-btn" type="button" :disabled="domainLoading" @click="loadDomain(true)">重试</button>
      </div>

      <section v-if="showConnection" class="tn-card panel tunnel-strip" aria-label="隧道实例">
        <span class="status-dot" :class="status?.registered ? 'ok' : status?.alive ? 'warn' : 'off'" aria-hidden="true"></span>
        <h2 class="strip-name">{{ provision?.tunnelName || 'desko' }}</h2>
        <span class="strip-meta">
          <template v-if="domain"><span class="mono">{{ domain.name }}</span> · </template>
          <template v-else-if="domainLoading">正在读取主域名… · </template>
          <span :class="{ mono: status?.pid }">{{ status?.pid ? `PID ${status.pid}` : '无进程' }}</span>
        </span>
        <label v-if="!web && status?.supportsBackground" class="background-mode">
          退出 Desko 后继续运行
          <span class="switch">
            <input type="checkbox" role="switch" :checked="status.background"
              :disabled="savingBackground || busy || servicesCard?.acting" @change="setBackground" />
            <span class="switch-slider"></span>
          </span>
        </label>
        <p v-if="status?.background" class="background-hint">
          隧道可独立运行，重新打开 Desko 即可停止。目标服务需保持运行，Desko Web 和局域网传输仍随应用退出。
        </p>
      </section>

      <TunnelSetupCard v-if="!setupComplete" v-bind="setupProps" @configure="utilityDialog = 'setup'" />

      <TunnelServicesCard
        ref="servicesCard"
        :services="services"
        :tunnel-id="provision?.tunnelId"
        :tunnel-alive="Boolean(status?.alive)"
        :busy="busy"
        @refresh="refreshNow"
        @edit="(s) => (dialogRow = s)"
      />

      <TunnelModal v-if="utilityDialog" :key="utilityDialog" panel-class="tunnel-utility-dialog"
        :title="utilityDialog === 'diag' ? '隧道连接诊断' : 'Cloudflare 隧道接入配置'"
        :initial-focus="utilityDialog === 'diag' ? '.diag-done' : '[data-tunnel-focus]'"
        :busy="utilityBusy" @close="closeUtility">
        <template v-if="utilityDialog === 'diag'">
          <div v-if="status?.note" class="tn-note chip-warn">
            <AppIcon name="alert" :size="12" />
            <span>{{ status.note }}</span>
          </div>
          <div class="panel diag-list">
            <div class="diag-item">
              <span class="diag-label">程序版本</span>
              <span><span :class="{ mono: binary?.expectedVersion }">{{ binary?.expectedVersion ?? '—' }}</span> · {{ binaryState }}</span>
            </div>
            <div class="diag-item">
              <span class="diag-label">运行进程</span>
              <span v-if="status?.pid" :class="{ 'txt-ok': status.registered }">
                <span class="mono">PID {{ status.pid }}</span> · {{ status.registered ? '运行中' : '启动中' }}
              </span>
              <span v-else>无进程</span>
            </div>
            <div class="diag-item">
              <span class="diag-label">SHA-256</span>
              <span :class="{ 'mono diag-hash': binary?.actualSha256 }" :title="binary?.path ?? ''">
                {{ binary?.actualSha256 ?? (binary?.installed ? '未校验' : '—') }}
              </span>
            </div>
            <div class="diag-item">
              <span class="diag-label">出口检查</span>
              <span class="diag-value" :class="{ 'txt-warn': report?.conflict }">
                {{ report?.message ?? '检查隧道是否同时在其他设备运行' }}
              </span>
            </div>
          </div>
          <p class="diag-foot-note">{{ status?.background ? '已开启独立运行。请保持目标服务运行。' : '退出 Desko 时隧道会停止。' }}</p>
        </template>
        <TunnelSetupCard v-else ref="setupCard" embedded v-bind="setupProps"
          @refresh="refreshNow" @retry-domain="loadDomain(true)" />
        <template #footer>
          <button v-if="utilityDialog === 'diag' && provision?.tunnelId" class="btn-secondary" type="button"
            :disabled="probing" @click="probe">{{ probing ? '检查中…' : '检查出口节点' }}</button>
          <button class="btn-primary diag-done" type="button" :disabled="utilityBusy" @click="closeUtility">完成</button>
        </template>
      </TunnelModal>

      <TunnelServiceDialog
        v-if="dialogRow !== undefined"
        :row="dialogRow"
        :discover="!web && Boolean(status?.supportsBackground)"
        :busy="busy"
        :domain="domain"
        :domain-loading="domainLoading"
        :domain-error="domainError"
        @retry-domain="loadDomain(true)"
        @close="dialogRow = undefined"
        @saved="refreshNow"
      />
    </template>
  </div>
</template>

<style scoped>
.tunnel-page :deep(.panel) {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 10px;
  box-shadow: var(--rim);
}
.tunnel-page :deep(button:focus-visible), .tunnel-toolbar button:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}
.mono { font-family: var(--font-mono); font-variant-numeric: tabular-nums; }

.tunnel-heading, .tunnel-toolbar { display: flex; align-items: center; gap: 6px; }
.tunnel-heading h1 { margin: 0; font-size: 14px; font-weight: 600; }
.tunnel-heading.stage-bar { min-height: 44px; }
.tunnel-heading.stage-bar + .tunnel-toolbar { margin-bottom: 12px; }
.tunnel-toolbar { justify-content: flex-end; flex: 1 1 auto; flex-wrap: wrap; min-width: 0; pointer-events: auto; }
.tunnel-toolbar button { flex: none; height: 28px; padding-inline: 10px; font-size: var(--text-label); white-space: nowrap; }
.tunnel-status { gap: 5px; }
.status-dot { width: 6px; height: 6px; border-radius: 50%; flex: none; background: currentColor; }
.status-dot.ok, .txt-ok { color: var(--ok); }
.status-dot.warn, .txt-warn { color: var(--warn); }
.status-dot.off { color: var(--text-muted); }
.diag-btn { position: relative; }
.diag-btn.has-dot::after {
  content: '';
  position: absolute;
  top: 4px;
  right: 4px;
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--warn);
}

.tn-banner {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0 0 14px;
  padding: 10px 16px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  font-size: var(--text-xs);
  color: var(--text);
}
.tn-banner.warn { background: var(--fill); border-color: color-mix(in srgb, var(--warn) 35%, var(--border)); }
.tn-banner.danger { background: var(--danger-soft); border-color: color-mix(in srgb, var(--danger) 35%, var(--border)); }
.tn-banner-text { flex: 1; min-width: 0; overflow-wrap: anywhere; line-height: 1.5; }
.banner-btn { height: 28px; padding: 0 10px; font-size: var(--text-xs); flex-shrink: 0; }

.tunnel-strip { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 8px; padding: 13px 16px; }
.background-mode { display: inline-flex; align-items: center; gap: 10px; margin-left: auto; cursor: pointer; font-size: var(--text-label); }
.background-mode .switch { flex-shrink: 0; }
.background-hint { margin: 2px 0 0; flex-basis: 100%; color: var(--text-secondary); line-height: 1.6; font-size: var(--text-xs); }
.strip-name { margin: 0; font-size: 13px; font-weight: 600; overflow-wrap: anywhere; }
.strip-meta { min-width: 0; font-size: 12px; color: var(--text-secondary); overflow-wrap: anywhere; }

.diag-item {
  display: grid;
  grid-template-columns: 96px minmax(0, 1fr);
  align-items: start;
  gap: 10px;
  padding: 9px 12px;
  font-size: 12px;
  overflow-wrap: anywhere;
}
.diag-item + .diag-item { border-top: 1px solid var(--border); }
.diag-label, .diag-foot-note { color: var(--text-secondary); }
.diag-hash { font-size: 11px; color: var(--text-secondary); }
.diag-foot-note { margin: 0; font-size: var(--text-description); line-height: 1.5; }
.tn-note { line-height: 1.5; }
.tn-note span { min-width: 0; overflow-wrap: anywhere; white-space: pre-line; }

@media (max-width: 760px) {
  .tunnel-toolbar { flex-basis: 100%; }
  .tunnel-toolbar button { height: 32px; padding-inline: 7px; }
  :global(.app-root.web-runtime #workspace-page-toolbar:has(> .tunnel-toolbar) #workspace-mobile-tools) { margin-inline-start: 0; }
  :global(.codex-layout .workspace-main .tunnel-page.content-inner) { padding-inline: 14px; }
}
</style>
