<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { fileshareApi } from '../../services/api/fileshare'
import { tunnelApi } from '../../services/api/tunnel'
import type { TunnelDomain, TunnelServiceRow } from '../../services/api/tunnel'
import { errText } from '../../services/api/backup'
import { useToastStore } from '../../stores/toast'
import TunnelModal from './TunnelModal.vue'

const props = defineProps<{
  /** null = 新增一条 */
  row: TunnelServiceRow | null
  busy: boolean
  domain: TunnelDomain | null
  domainLoading: boolean
  domainError: string
}>()
const emit = defineEmits<{ close: []; saved: []; retryDomain: [] }>()

const toastStore = useToastStore()

const label = ref('')
const hostInput = ref('')
const manualHost = ref(false)
const port = ref('')
/** 只有新增时能选种类：改一条已登记的服务不能偷换它指向的是谁 */
const preset = ref('')
/** 公网侧口令：留空 = 不动现在这把（摘要不回前端，界面上没有"当前口令"） */
const publicPassword = ref('')
const publicReadOnly = ref(true)
const acting = ref(false)
const saveError = ref('')
// v-if 重挂时首帧就得是终值，否则每次打开都从空白播一遍填充
watch(
  () => props.row,
  (row) => {
    label.value = row?.label ?? ''
    hostInput.value = row?.hostname ?? ''
    manualHost.value = Boolean(row)
    port.value = row ? String(row.port) : ''
    preset.value = row?.preset ?? ''
    publicPassword.value = ''
    publicReadOnly.value = row?.publicReadOnly ?? true
  },
  { immediate: true },
)

function useAuthorizedDomain() {
  const suffix = props.domain ? `.${props.domain.name}` : ''
  if (suffix && hostInput.value.toLowerCase().endsWith(suffix)) {
    hostInput.value = hostInput.value.slice(0, -suffix.length)
  } else if (manualHost.value) {
    hostInput.value = ''
  }
  manualHost.value = false
}

watch(() => props.domain?.name, (name) => {
  if (name && hostInput.value.toLowerCase().endsWith(`.${name}`)) useAuthorizedDomain()
}, { immediate: true })

const prefixOk = computed(() => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(hostInput.value.trim()))
const hostname = computed(() => manualHost.value ? hostInput.value.trim().toLowerCase()
  : props.domain && prefixOk.value ? `${hostInput.value.trim().toLowerCase()}.${props.domain.name}` : '')
const fullHostOk = computed(() =>
  hostname.value.length <= 253 && hostname.value.includes('.') &&
  hostname.value.split('.').every(part => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(part)),
)
const hostOk = computed(() => manualHost.value ? fullHostOk.value
  : props.domain?.status === 'active' && prefixOk.value)

function useManualHost() {
  hostInput.value = hostname.value || hostInput.value
  manualHost.value = true
}

const isFileshare = computed(() => preset.value === 'fileshare')
/** 只有改一条已登记的 fileshare 才谈得上公网策略：新建那条门还没上公网 */
const showsPolicy = computed(() => Boolean(props.row) && isFileshare.value)
const portNumber = computed(() => Number(port.value))
const portOk = computed(() => /^\d+$/.test(port.value) && Number.isInteger(portNumber.value) && portNumber.value >= 1 && portNumber.value <= 65535)
const canSave = computed(
  () => hostOk.value && portOk.value && !acting.value && !props.busy,
)
const passwordWritten = computed(() => publicPassword.value.trim().length > 0)
const readOnlyWritten = computed(() => props.row ? publicReadOnly.value !== props.row.publicReadOnly : false)
const policyWritten = computed(() => passwordWritten.value || readOnlyWritten.value)

async function readPort() {
  try {
    const s = await fileshareApi.status()
    if (s.boundPort == null) {
      toastStore.showToast('未检测到监听端口，请先启动局域网传输。', 'error')
      return
    }
    port.value = String(s.boundPort)
    if (!label.value.trim()) label.value = '局域网传输'
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  }
}

async function save() {
  if (!canSave.value) return
  acting.value = true
  saveError.value = ''
  try {
    if (props.row) {
      await tunnelApi.updateService({
        id: props.row.id,
        hostname: hostname.value.trim(),
        port: portNumber.value,
        label: label.value.trim(),
      })
      if (showsPolicy.value && policyWritten.value) {
        await tunnelApi.setServicePolicy({
          id: props.row.id,
          password: publicPassword.value.trim(),
          readOnly: publicReadOnly.value,
        })
      }
    } else {
      await tunnelApi.addService({
        hostname: hostname.value.trim(),
        port: portNumber.value,
        label: label.value.trim(),
        preset: preset.value,
      })
    }
    toastStore.showToast('服务已保存')
    emit('saved')
    emit('close')
  } catch (e) {
    saveError.value = errText(e)
    toastStore.showToast(saveError.value, 'error')
  } finally {
    acting.value = false
  }
}
</script>

<template>
  <TunnelModal form panel-class="tunnel-service-dialog"
    :title="row ? `${row.label} · ${isFileshare ? '公网设置' : '编辑映射'}` : '添加本地服务映射'"
    :busy="acting" initial-focus="#tn-svc-name" @close="emit('close')" @submit="save">
    <div v-if="!row" class="form-group">
      <label>服务类型</label>
      <div class="seg" role="group" aria-label="服务类型">
        <button type="button" :class="{ on: preset === 'fileshare' }" :aria-pressed="preset === 'fileshare'" @click="preset = 'fileshare'">局域网传输</button>
        <button type="button" :class="{ on: preset === '' }" :aria-pressed="preset === ''" @click="preset = ''">其他本地服务</button>
      </div>
    </div>

    <div class="target-fields">
      <div class="form-group">
        <label for="tn-svc-name">服务名称</label>
        <input id="tn-svc-name" v-model="label" type="text" maxlength="40" :placeholder="isFileshare ? '局域网传输' : '例如：Web 服务'" />
      </div>
      <div class="form-group">
        <label for="tn-svc-port">本机端口</label>
        <div class="port-line">
          <input
            id="tn-svc-port"
            class="mono"
            v-model="port"
            type="text"
            inputmode="numeric"
            maxlength="5"
            placeholder="8421"
            :aria-invalid="Boolean(port) && !portOk"
          />
          <button class="btn-secondary port-btn" :class="{ 'port-btn-hidden': !isFileshare }"
            :aria-hidden="!isFileshare" type="button" @click="readPort">获取端口</button>
        </div>
        <p class="lead">连接本机 <span class="mono">127.0.0.1</span></p>
        <p v-if="port && !portOk" class="dialog-err">端口须为 1–65535 之间的整数。</p>
      </div>
    </div>

    <div class="form-group">
      <label for="tn-svc-host">
        {{ manualHost ? '完整域名' : '对外子域名' }}<template v-if="!manualHost && domain">（主域名 <span class="domain-name mono">{{ domain.name }}</span>）</template>
      </label>
      <div class="host-line">
        <input id="tn-svc-host" class="mono" :class="{ 'ui-placeholder': manualHost && !domain }" v-model="hostInput" type="text"
          :maxlength="manualHost ? 253 : 63" spellcheck="false"
          :aria-invalid="Boolean(hostInput.trim()) && !hostOk"
          :placeholder="manualHost ? (domain ? `files.${domain.name}` : '填写完整域名') : 'files'" />
        <span v-if="!manualHost && domain" class="host-suffix mono">.{{ domain.name }}</span>
      </div>
      <p v-if="hostname" class="host-preview">公网地址：<span class="mono">https://{{ hostname }}</span></p>
      <div class="host-help">
        <p v-if="manualHost" class="lead">不含协议、端口或路径</p>
        <button v-if="manualHost && domain" class="host-mode" type="button" @click="useAuthorizedDomain">使用主域名</button>
        <button v-else-if="!manualHost" class="host-mode" type="button" @click="useManualHost">手动填写完整域名</button>
      </div>
      <div v-if="domainError || domain?.status !== 'active'" class="domain-context">
        <p v-if="domainLoading" class="lead">正在读取主域名…</p>
        <p v-else-if="domainError" class="lead">{{ domainError }}</p>
        <p v-else-if="domain" class="lead">域名尚未启用，请检查 Cloudflare 配置。</p>
        <p v-else class="lead">完成 Cloudflare 授权后自动获取主域名。</p>
        <button v-if="domainError || domain" class="btn-secondary" type="button" :disabled="domainLoading" @click="emit('retryDomain')">重试读取主域名</button>
      </div>
      <p v-if="!manualHost && hostInput.trim() && !prefixOk" class="dialog-err">前缀须为 1–63 位字母、数字或连字符，且首尾不能为连字符。</p>
      <p v-if="manualHost && hostInput.trim() && !fullHostOk" class="dialog-err">请填写有效的完整域名，不含协议、端口或路径。</p>
    </div>

    <div v-if="showsPolicy" class="policy-fields">
      <div class="form-group">
        <label for="tn-svc-pw">公网访问口令</label>
        <input
          id="tn-svc-pw"
          v-model="publicPassword"
          type="password"
          maxlength="64"
          autocomplete="new-password"
          :placeholder="row?.hasPublicPassword ? '留空保留原口令' : '8–64 位字符'"
        />
        <p v-if="!row?.hasPublicPassword" class="lead">设置口令后才能公网访问。</p>
      </div>

      <div class="form-group">
        <label>公网权限</label>
        <div class="seg" role="group" aria-label="访问权限">
          <button type="button" :class="{ on: publicReadOnly }" :aria-pressed="publicReadOnly" @click="publicReadOnly = true">只读</button>
          <button type="button" :class="{ on: !publicReadOnly }" :aria-pressed="!publicReadOnly" @click="publicReadOnly = false">允许上传</button>
        </div>
        <p class="lead">
          仅影响公网；只读模式可浏览和下载。
        </p>
      </div>
    </div>

    <p v-if="!showsPolicy" class="service-note">
      {{ isFileshare ? '保存后需在「公网设置」中设置口令。' : '访问权限由原服务管理。' }}
    </p>
    <p v-if="saveError" class="dialog-err save-error" role="alert">{{ saveError }}</p>
    <template #footer>
      <button class="btn-secondary" type="button" :disabled="acting" @click="emit('close')">取消</button>
      <button class="btn-primary" type="submit" :disabled="!canSave" :aria-busy="acting">{{ acting ? '保存中…' : '保存' }}</button>
    </template>
  </TunnelModal>
</template>

<style scoped>
.form-group { min-width: 0; margin: 0; }
.form-group label { display: block; margin-bottom: 6px; font-size: var(--text-label); font-weight: 500; color: var(--text-2); overflow-wrap: anywhere; }
.form-group input {
  width: 100%;
  min-width: 0;
  height: 32px;
  border: 1px solid var(--border-hi);
  border-radius: 7px;
  padding: 0 9px;
  background: var(--surface-2);
  color: var(--text);
  font-size: 12px;
}
.form-group input:focus { outline: none; border-color: var(--accent); }
.mono { font-family: var(--font-mono); font-variant-numeric: tabular-nums; }
.ui-placeholder::placeholder { font-family: var(--font-ui); }
.form-group .lead { margin: 6px 0 0; color: var(--text-secondary); line-height: 1.5; }
.seg { display: flex; width: 100%; gap: 2px; padding: 2px; border: 1px solid var(--border); border-radius: 7px; background: var(--seg-bg); }
.seg button { flex: 1 0 0; min-width: 0; height: 22px; padding: 0 4px; border: 0; border-radius: 5px; background: none; color: var(--text-secondary); font-size: var(--text-label); cursor: pointer; white-space: nowrap; }
.seg button.on { background: var(--stage-bg); color: var(--text); font-weight: 600; box-shadow: var(--rim); }
.save-error { white-space: pre-line; overflow-wrap: anywhere; }

.target-fields, .policy-fields { display: grid; gap: 10px; }
.target-fields { grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr); }
.policy-fields { grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr); }
.port-line, .host-line { display: flex; align-items: center; gap: 6px; }
.port-line input, .host-line input { flex: 1; }
.port-btn { height: 32px; padding-inline: 6px; font-size: var(--text-label); flex-shrink: 0; }
.port-btn-hidden { visibility: hidden; }

.domain-context { display: flex; align-items: baseline; flex-wrap: wrap; gap: 4px 10px; margin-top: 6px; }
.form-group .domain-context .lead { margin: 0; }
.host-suffix { max-width: 45%; overflow-wrap: anywhere; color: var(--text-muted); font-size: 12px; }
.host-preview { margin: 6px 0 0; overflow-wrap: anywhere; color: var(--text-url); font-size: var(--text-xs); }
.host-help { display: flex; align-items: baseline; justify-content: space-between; flex-wrap: wrap; gap: 6px 12px; margin-top: 6px; }
.form-group .host-help .lead { margin: 0; }
.host-mode { padding: 0; border: 0; background: none; color: var(--text-brand); cursor: pointer; font-size: var(--text-xs); }

.service-note { margin: 0; min-height: 1.6em; font-size: var(--text-description); line-height: 1.6; color: var(--text-secondary); }
@media (max-width: 760px) {
  .target-fields, .policy-fields { grid-template-columns: minmax(0, 1fr); }
}
</style>
