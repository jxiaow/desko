<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { tunnelApi } from '../../services/api/tunnel'
import type { TunnelBinary, TunnelDomain, TunnelLogin, TunnelProvision } from '../../services/api/tunnel'
import { errText } from '../../services/api/backup'
import { useToastStore } from '../../stores/toast'
import { useConfirmStore } from '../../stores/confirm'
import AppIcon from '../shared/AppIcon.vue'
import { openExternal } from '../../utils/openExternal'

const props = defineProps<{
  embedded?: boolean
  provision: TunnelProvision | null
  login: TunnelLogin
  binary: TunnelBinary | null
  busy: boolean
  domain: TunnelDomain | null
  domainLoading: boolean
  domainError: string
}>()
const emit = defineEmits<{ refresh: []; retryDomain: []; configure: [] }>()

const toastStore = useToastStore()
const confirmStore = useConfirmStore()

const tunnelName = ref('desko')
const acting = ref(false)
/** 同名但本机没记录：按名查那一刻才成立，之后的轮询不再替它作证 */
const nameTakenText = ref('')
defineExpose({ acting })

/** 本机已记的值要在首帧就落在输入框里：空框会让人以为那一格还没做，然后写重复值 */
const nameTouched = ref(false)
watch(
  () => props.provision?.tunnelName,
  (name) => {
    if (!nameTouched.value && name) tunnelName.value = name
  },
  { immediate: true },
)

const step = computed(() => props.provision?.step ?? 'no-binary')
/** 步骤序：卡在哪一步，前面几步就算做完。凭据缺失是第三步的缺口，不是第四步 */
const reached = computed(() => {
  const i = ['no-binary', 'not-authorized', 'no-tunnel', 'missing-credentials'].indexOf(step.value)
  if (i < 0) return 3
  return i === 3 ? 2 : i
})
const binDone = computed(() => reached.value >= 1)
const authDone = computed(() => reached.value >= 2)
const tunnelDone = computed(() => reached.value >= 3)

const waiting = computed(() => props.login.state === 'waiting')
const hasTunnel = computed(() => Boolean(props.provision?.tunnelId))
/** 倒计时只报还剩多久：授权卡在浏览器里，猜它走到哪一步没有意义 */
const loginLeft = computed(() => {
  const s = Math.max(0, props.login.secondsLeft)
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
})
const shortId = computed(() => (props.provision?.tunnelId ?? '').slice(0, 8))
const stepHint = computed(() => (nameTakenText.value ? '' : props.provision?.message ?? ''))
const disabled = computed(() => acting.value || props.busy)
/** 上一轮授权退了、凭据却没落位：把它最后那句原话摊开，别只把按钮退回「去授权」 */
const loginNote = computed(() =>
  !authDone.value && !waiting.value && props.login.state === 'timeout' ? props.login.note : null,
)

async function run<T>(fn: () => Promise<T>, done?: (value: T) => string) {
  if (acting.value || props.busy) return
  acting.value = true
  try {
    const value = await fn()
    if (done) toastStore.showToast(done(value))
    emit('refresh')
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
    emit('refresh')
  } finally {
    acting.value = false
  }
}

function startLogin() {
  void run(() => tunnelApi.loginStart(), () => '请在浏览器完成授权，页面将自动更新')
}

function cancelLogin() {
  void run(() => tunnelApi.loginCancel())
}

function openAuthUrl() {
  const url = props.login.url
  if (!url) return
  void openExternal(url)
    .catch(() => toastStore.showToast('无法打开浏览器，请手动复制授权地址', 'error'))
}

function createTunnel(adopt: boolean) {
  if (adopt) nameTakenText.value = ''
  void run(
    () =>
      tunnelApi.ensureTunnel(tunnelName.value, adopt).then((p) => {
        // 这格只在刚问过远端的那一刻成立：轮询回读的是本机特征，不会替它保留，所以留在这里
        nameTakenText.value = p.nameTaken ? p.message : ''
        return p
      }),
    (p) => (p.tunnelId ? '隧道已就位' : '隧道未创建，请查看下方原因'),
  )
}

const withLogin = computed(() => !binDone.value && props.provision && !props.provision.authorized && !waiting.value)
function fetchBinary() {
  if (withLogin.value) {
    void run(async () => {
      await tunnelApi.fetchBinary()
      return tunnelApi.loginStart()
    }, () => '请在浏览器完成授权，页面将自动更新')
    return
  }
  void run(() => tunnelApi.fetchBinary(), (b) => `穿透程序已就位：${b.expectedVersion}`)
}

function revokeAuth() {
  if (acting.value || props.busy) return
  confirmStore.showConfirm(
    '撤销本机授权？',
    '将停止隧道并删除本机凭据，服务与隧道记录会保留，重新授权后可恢复。彻底吊销授权需前往 Cloudflare 控制台。',
    () => {
      void run(() => tunnelApi.revoke(), () => '本机授权已撤销')
    },
  )
}
</script>

<template>
  <section v-if="!embedded" class="tn-card panel setup-guide">
    <div>
      <h2>接入准备</h2>
      <p>配置 Cloudflare 隧道后，即可通过公网域名访问本地服务。</p>
    </div>
    <button class="btn-secondary" type="button" @click="emit('configure')">打开接入配置</button>
  </section>

  <section v-else class="tn-card panel setup" :class="{ ready: tunnelDone }">
    <!-- 一：穿透程序。按固定版本拉、校验哈希，不随安装包分发 -->
    <div class="tn-row row-bin" :class="binDone ? 'done' : (reached === 0 ? 'cur' : 'todo')">
      <span class="step-dot" :class="{ done: binDone }">
        <AppIcon v-if="binDone" name="check" :size="11" />
        <template v-else>1</template>
      </span>
      <span class="lbl"><template v-if="tunnelDone">1. </template>获取 cloudflared 程序</span>
      <span class="mid">
        <span v-if="binDone" class="sub">cloudflared <span class="mono">{{ binary?.expectedVersion }}</span> · 已校验</span>
        <span v-else class="sub">下载并校验 cloudflared</span>
      </span>
      <button v-if="reached === 0 || binDone" class="row-btn" :class="binDone ? 'btn-secondary' : 'btn-primary'" type="button" :disabled="disabled" @click="fetchBinary">
        {{ binDone ? '重验' : withLogin ? '获取并授权' : binary?.installed ? '重新校验' : '获取程序' }}
      </button>
    </div>

    <!-- 二：授权。凭据只落本机自己那份目录，不进备份 -->
    <div class="tn-row row-auth" :class="authDone ? 'done' : (reached === 1 ? 'cur' : 'todo')">
      <span class="step-dot" :class="{ done: authDone }">
        <AppIcon v-if="authDone" name="check" :size="11" />
        <template v-else>2</template>
      </span>
      <span class="lbl"><template v-if="tunnelDone">2. </template>Cloudflare 账号授权</span>
      <span class="mid">
        <span v-if="waiting" class="sub">
          等待浏览器里登录 Cloudflare<span class="tn-count mono">{{ loginLeft }}</span>
        </span>
        <span v-else-if="authDone" class="sub">
          本机已有授权凭据<template v-if="domain"> · <span class="mono">{{ domain.name }}</span></template>
          <span v-else-if="domainLoading"> · 正在读取主域名…</span>
        </span>
        <span v-else class="sub">通过浏览器授权，凭据保存在本机</span>
      </span>
      <template v-if="reached === 1">
        <button v-if="waiting && login.url" class="btn-secondary row-btn" type="button" @click="openAuthUrl">打开授权页</button>
        <button v-if="waiting" class="btn-secondary row-btn" type="button" @click="cancelLogin">取消</button>
        <button v-else class="btn-primary row-btn" type="button" :disabled="disabled" @click="startLogin">去授权</button>
      </template>
      <button
        v-if="authDone"
        class="btn-secondary row-btn revoke-btn"
        type="button"
        :disabled="disabled"
        @click="revokeAuth"
      >
        撤销本机授权
      </button>
    </div>

    <div v-if="loginNote" class="tn-note chip-warn">
      <AppIcon name="alert" :size="12" />
      <span class="note-text">{{ loginNote }}</span>
    </div>

    <!-- 三：隧道。本机记录优先，同名而本机没记录时默认不认 -->
    <div class="tn-row row-tunnel" :class="tunnelDone ? 'done' : (reached === 2 ? 'cur' : 'todo')">
      <span class="step-dot" :class="{ done: tunnelDone }">
        <AppIcon v-if="tunnelDone" name="check" :size="11" />
        <template v-else>3</template>
      </span>
      <span class="lbl"><template v-if="tunnelDone">3. </template>隧道实例</span>
      <span class="mid">
        <template v-if="hasTunnel">
          <span class="sub tunnel-instance" :title="provision?.tunnelId ?? ''">
            <span class="mono">{{ provision?.tunnelName }}</span><span v-if="shortId && !tunnelDone" class="tn-dim"> · <span class="mono">{{ shortId }}…</span> 本机持有</span>
          </span>
        </template>
        <input
          v-else-if="reached === 2"
          v-model="tunnelName"
          class="tn-input"
          data-tunnel-focus
          type="text"
          maxlength="64"
          spellcheck="false"
          placeholder="desko"
          aria-label="隧道名称"
          :disabled="disabled"
          @input="nameTouched = true; nameTakenText = ''"
          @keyup.enter="createTunnel(false)"
        />
        <span v-else class="sub">请先完成 Cloudflare 授权</span>
      </span>
      <button
        v-if="step === 'missing-credentials'"
        class="btn-primary row-btn"
        type="button"
        :disabled="disabled"
        @click="createTunnel(false)"
      >
        找回凭据
      </button>
      <button
        v-else-if="reached === 2 && !hasTunnel"
        class="btn-primary row-btn"
        type="button"
        :disabled="disabled || waiting || !authDone"
        :title="authDone ? '' : '先在上一行完成授权'"
        @click="createTunnel(false)"
      >
        新建隧道
      </button>
      <span v-else-if="tunnelDone" class="badge ok bound-badge">已绑定</span>
    </div>

    <div v-if="nameTakenText" class="tn-note chip-warn">
      <AppIcon name="alert" :size="12" />
      <span class="note-text">{{ nameTakenText }}</span>
      <button class="btn-secondary row-btn" type="button" :disabled="disabled" @click="createTunnel(true)">接管</button>
    </div>

    <div v-if="stepHint" class="tn-note">{{ stepHint }}</div>
    <div v-if="domainError || (domain && domain.status !== 'active')" class="tn-note chip-warn">
      <AppIcon name="alert" :size="12" />
      <span class="note-text">{{ domainError ? `无法读取主域名：${domainError}` : `主域名 ${domain?.name} 尚未启用，请在 Cloudflare 完成域名接入后重试。` }}</span>
      <button class="btn-secondary row-btn" type="button" :disabled="domainLoading" @click="emit('retryDomain')">重试读取主域名</button>
    </div>
  </section>
</template>

<style scoped>
.setup-guide { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 10px 16px; padding: 13px 16px; }
.setup-guide h2 { margin: 0; font-size: 13px; font-weight: 600; }
.setup-guide p { margin: 4px 0 0; color: var(--text-secondary); font-size: var(--text-description); }
.setup-guide button { height: 28px; white-space: nowrap; }
.setup { margin: 0; border-color: var(--border); box-shadow: none; }
.setup .tn-row {
  display: grid;
  grid-template-columns: 20px minmax(0, 1fr) auto auto;
  align-items: center;
  gap: 3px 8px;
  min-height: 48px;
  height: auto;
  padding: 8px 12px;
}
.setup .tn-row.cur { background: var(--head-bg); }
.setup.ready .tn-row { grid-template-columns: minmax(0, 1fr) auto; }
.ready .step-dot { display: none; }
.ready :is(.lbl, .mid) { grid-column: 1; }
.ready .tn-row :is(.row-btn, .bound-badge) { grid-column: 2; }
.setup .revoke-btn:not(:disabled) { color: var(--danger); background: var(--danger-soft); }
.setup .revoke-btn:hover:not(:disabled) { color: var(--danger-hover); }
.mono { font-family: var(--font-mono); font-variant-numeric: tabular-nums; }
.step-dot { grid-row: 1 / span 2; display: grid; place-items: center; width: 20px; height: 20px; border: 1px solid var(--border-hi); border-radius: 50%; font-size: 11px; color: var(--text-secondary); }
.step-dot.done { color: var(--ok); border-color: var(--accent-border); }
.lbl { grid-column: 2; font-size: var(--text-label); font-weight: 500; }
.mid { grid-column: 2; min-width: 0; }
.sub { display: block; font-size: var(--text-description); line-height: 20px; color: var(--text-secondary); overflow-wrap: anywhere; }
.done .sub { color: var(--ok); }
.ready .tunnel-instance { color: var(--text-secondary); }
.row-btn { grid-row: 1 / span 2; grid-column: 3; height: 24px; padding-inline: 6px; font-size: var(--text-label); white-space: nowrap; }
.row-btn + .row-btn { grid-column: 4; }
.bound-badge { grid-column: 3; grid-row: 1 / span 2; }
.note-text { flex: 1; min-width: 0; white-space: pre-line; overflow-wrap: anywhere; }
.tn-note { flex-wrap: wrap; line-height: 1.5; overflow-wrap: anywhere; }
.tn-note .row-btn { margin-left: auto; }
.tn-dim, .tn-count { color: var(--text-secondary); }
.tn-count { margin-left: 6px; }
.tn-input { width: 100%; min-width: 0; height: 30px; padding: 0 8px; background: var(--stage-bg); border: 1px solid var(--border-hi); border-radius: 7px; color: var(--text); font-size: var(--text-content); }
.tn-input:focus { outline: none; border-color: var(--accent); }
</style>
