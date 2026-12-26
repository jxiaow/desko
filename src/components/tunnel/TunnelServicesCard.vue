<script setup lang="ts">
import { computed, ref } from 'vue'
import { tunnelApi } from '../../services/api/tunnel'
import type { TunnelServiceRow } from '../../services/api/tunnel'
import { errText } from '../../services/api/backup'
import { useConfirmStore } from '../../stores/confirm'
import { useToastStore } from '../../stores/toast'
import AppIcon from '../shared/AppIcon.vue'
import { useCopyFeedback } from '../../composables/useCopyFeedback'
import { writeClipboardText } from '../../utils/clipboard'
import { openExternal } from '../../utils/openExternal'
const props = defineProps<{
  services: TunnelServiceRow[]
  /** 本机有隧道才谈得上挂服务：没有就只读着空表，不给「应用」出口 */
  tunnelId?: string | null
  tunnelAlive?: boolean
  busy: boolean
}>()
const emit = defineEmits<{
  refresh: []
  edit: [TunnelServiceRow]
}>()

const toastStore = useToastStore()
const confirmStore = useConfirmStore()

const acting = ref(false)
const applying = ref(false)
const actionError = ref('')
defineExpose({ acting })

const unrouted = computed(() => props.services.filter((s) => !s.routed))
const dead = computed(() => props.services.filter((s) => !s.listening))
const needsPassword = computed(() => props.services.filter((s) => s.preset === 'fileshare' && !s.hasPublicPassword))

function openHost(row: TunnelServiceRow) {
  void openExternal(`https://${row.hostname}`)
    .catch(() => toastStore.showToast('无法打开浏览器，请尝试复制地址', 'error'))
}

function serviceHint(row: TunnelServiceRow) {
  if (row.preset === 'fileshare' && row.hasPublicPassword) return row.publicReadOnly ? '口令保护 · 只读' : '口令保护 · 公网可上传'
  return ''
}

async function run<T>(fn: () => Promise<T>, done: (value: T) => string) {
  if (acting.value || props.busy) return
  acting.value = true
  actionError.value = ''
  try {
    const value = await fn()
    toastStore.showToast(done(value))
  } catch (e) {
    actionError.value = errText(e)
    toastStore.showToast(actionError.value, 'error')
  } finally {
    acting.value = false
    emit('refresh')
  }
}

function apply() {
  const id = props.tunnelId
  if (acting.value || props.busy || !id) return
  applying.value = true
  void run(() => tunnelApi.apply(id, props.services), (p) => p.message).finally(() => { applying.value = false })
}

const { copied, showCopied } = useCopyFeedback()

function copyHost(row: TunnelServiceRow) {
  void writeClipboardText(`https://${row.hostname}`)
    .then(() => showCopied(row.id))
    .catch(() => toastStore.showToast('复制失败', 'error'))
}

function remove(row: TunnelServiceRow) {
  // 删本地这条不会收回公网记录：这句话必须说，否则用户以为地址一起没了
  confirmStore.showConfirm(
    '移除服务',
    `停止转发 ${row.hostname} 到本机？Cloudflare 的 DNS 记录会保留，仍指向此隧道。`,
    () => void run(() => tunnelApi.removeService(row.id), () => '服务已移除'),
  )
}
</script>

<template>
  <section class="tn-card panel services">
    <header class="tn-head">
      <h2>本地服务映射（{{ services.length }}）</h2>
      <span v-if="unrouted.length" class="unrouted-count">{{ unrouted.length }} 条未应用</span>
      <button v-if="services.length && !unrouted.length" class="btn-secondary row-btn reapply" type="button"
        :disabled="busy || acting || !tunnelId" @click="apply">{{ applying ? '同步中…' : '重新同步配置' }}</button>
      <button v-else-if="unrouted.length > 1" class="btn-secondary row-btn reapply" type="button"
        :disabled="busy || acting || !tunnelId" @click="apply">{{ applying ? '应用中…' : '立即应用全部' }}</button>
    </header>

    <p v-if="!services.length" class="services-empty">
      {{ tunnelId ? '添加映射，为本机端口分配公网地址。' : '可以先保存映射，完成接入配置后再应用。' }}
    </p>

    <div v-for="s in services" :key="s.id" class="tunnel-flow">
      <div class="svc-identity">
        <span class="svc-name" :title="s.label">{{ s.label }}</span>
        <span class="service-state" :class="{ attention: !s.routed }">
          <span class="state-dot" aria-hidden="true"></span>{{ s.routed ? '已登记' : '待应用' }}
        </span>
        <span v-if="!s.listening" class="svc-hint attention">目标端口未监听</span>
        <span v-else-if="s.routed && tunnelAlive === false" class="svc-hint">随隧道停止</span>
        <button v-if="s.preset === 'fileshare' && !s.hasPublicPassword" class="policy-action" type="button" :disabled="busy || acting" @click="emit('edit', s)">公网未设口令 · 设置</button>
        <span v-else-if="serviceHint(s)" class="svc-hint">{{ serviceHint(s) }}</span>
      </div>
      <span class="node-pill mono local-node" :title="`127.0.0.1:${s.port}`">127.0.0.1:{{ s.port }}</span>
      <span class="link-wire" :class="{ warn: !s.routed }" aria-hidden="true"></span>
      <button class="node-pill mono public-node" :class="{ registered: s.routed, 'copy-confirmed': copied === s.id }"
        type="button" :title="`复制 https://${s.hostname}`" :aria-label="`复制 https://${s.hostname}`" @click="copyHost(s)">
        <span class="host-address">https://{{ s.hostname }}</span>
        <span v-if="copied === s.id" class="copy-feedback" role="status">✓ 已复制</span>
      </button>
      <div class="acts">
        <button v-if="!s.routed" class="btn-secondary row-btn apply-btn" type="button"
          :disabled="busy || acting || !tunnelId" :title="tunnelId ? '同步所有待应用映射到 Cloudflare' : '请先完成隧道接入'"
          @click="apply">{{ applying ? '应用中…' : unrouted.length > 1 ? '应用全部' : '立即应用' }}</button>
        <button class="ib" type="button" title="打开公网地址" :aria-label="`打开 ${s.label} 的公网地址`" @click="openHost(s)">
          <span class="open-arrow" aria-hidden="true">↗</span>
        </button>
        <button class="btn-secondary row-btn labeled-action" type="button" title="复制公网地址" :aria-label="`复制 ${s.label} 的公网地址`" @click="copyHost(s)">
          <span class="action-icon"><AppIcon name="copy" :size="14" /></span>
          <span>复制</span>
        </button>
        <button class="btn-secondary row-btn labeled-action" type="button" :title="s.preset === 'fileshare' ? '公网设置' : '编辑映射'" :aria-label="`编辑 ${s.label}`"
          :disabled="busy || acting" @click="emit('edit', s)">
          <span class="action-icon"><AppIcon name="edit" :size="14" /></span>
          <span>{{ s.preset === 'fileshare' ? '公网设置' : '编辑' }}</span>
        </button>
        <button class="ib delete-btn" type="button" title="删除映射" :aria-label="`删除 ${s.label}`" :disabled="busy || acting" @click="remove(s)">
          <AppIcon name="trash" :size="14" />
        </button>
      </div>
    </div>

    <div v-if="services.length && !unrouted.length && (dead.length || needsPassword.length)" class="foot-row">
      <span class="tn-value" aria-live="polite">
        <template v-if="dead.length">{{ dead.length }} 个服务端口未监听，暂无法访问</template>
        <template v-else>{{ needsPassword.length }} 条服务尚未设置公网口令</template>
      </span>
    </div>
    <div v-if="actionError" class="service-error" role="alert">
      <AppIcon name="alert" :size="15" /><span>{{ actionError }}</span>
    </div>
  </section>
</template>

<style scoped>
.services { container-type: inline-size; }
.services .tn-head { height: auto; min-height: 36px; padding: 8px 14px; gap: 8px; background: var(--head-bg); }
.tn-head h2 { margin: 0; font-size: var(--text-label); font-weight: 600; }
.unrouted-count { color: var(--warning); font-size: var(--text-xs); }
.tunnel-flow { display: flex; align-items: center; gap: 10px; padding: 14px 16px; }
.tunnel-flow + .tunnel-flow, .foot-row, .service-error { border-top: 1px solid var(--border); }
.svc-identity { display: flex; flex: 0 0 130px; flex-direction: column; align-items: flex-start; min-width: 60px; gap: 3px; }
.svc-name { max-width: 100%; font-size: var(--text-sm); font-weight: var(--weight-semibold); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.svc-hint, .policy-action { font-size: var(--text-xs); line-height: 1.45; color: var(--text-secondary); }
.service-state { display: inline-flex; align-items: center; gap: 5px; font-size: var(--text-xs); color: var(--ok); }
.state-dot { width: 6px; height: 6px; flex: none; border-radius: 50%; background: currentColor; }
.attention { color: var(--warning); }
.policy-action { padding: 0; border: 0; background: none; color: var(--text-brand); text-decoration: underline; text-underline-offset: 3px; cursor: pointer; text-align: left; }

.node-pill {
  min-width: 0;
  max-width: 100%;
  padding: 5px 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--surface-2);
  color: var(--text);
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
  font-size: var(--text-xs);
  line-height: 16px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.link-wire {
  --wire-color: var(--accent);
  position: relative;
  flex: 1;
  min-width: 40px;
  height: 2px;
  border-radius: 99px;
  background: linear-gradient(90deg, var(--border-hi), color-mix(in srgb, var(--wire-color) 65%, var(--border-hi)));
}
.link-wire.warn { --wire-color: var(--warn); }
.link-wire::after {
  content: '';
  position: absolute;
  inset-inline-end: 0;
  top: -3px;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--wire-color);
  box-shadow: 0 0 0 2px var(--surface);
}
.local-node { flex-shrink: 0; }
.public-node { position: relative; flex-shrink: 1; display: grid; text-align: left; cursor: pointer; }
.public-node.registered { color: var(--text-brand); border-color: var(--accent-border); }
.public-node:hover { background: var(--hover-bg); }
.host-address { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.copy-confirmed .host-address { visibility: hidden; }
.copy-feedback { position: absolute; inset: 5px 10px; color: var(--ok); }

.acts { display: flex; flex-shrink: 0; gap: 4px; align-items: center; }
.acts .ib { width: 24px; height: 24px; flex: none; color: var(--text-secondary); border-radius: 5px; }
.acts .ib:hover:not(:disabled) { color: var(--text); background: var(--hover-bg); }
.action-icon { display: none; }
.open-arrow { font-size: 15px; line-height: 1; }
.acts .delete-btn:hover:not(:disabled) { color: var(--danger); background: var(--danger-soft); }
.row-btn { flex: none; height: 24px; padding: 0 7px; font-size: var(--text-label); white-space: nowrap; }
.acts .apply-btn { color: var(--text-brand); }
.reapply { margin-left: auto; }
.services-empty, .foot-row, .service-error { margin: 0; padding: 12px 16px; color: var(--text-secondary); font-size: var(--text-description); line-height: 1.5; }
.service-error { display: flex; align-items: flex-start; gap: 8px; overflow-wrap: anywhere; }
.service-error > svg { flex: none; margin-top: 2px; color: var(--danger); }
@container (max-width: 720px) {
  .labeled-action { width: 24px; padding: 0; }
  .labeled-action > span:not(.action-icon) { display: none; }
  .action-icon { display: block; }
}
@container (max-width: 560px) {
  .tunnel-flow { gap: 7px; padding-inline: 12px; }
  .svc-identity { flex-basis: 86px; }
  .link-wire { min-width: 20px; }
  .node-pill, .copy-feedback { padding-inline: 7px; }
  .copy-feedback { inset-inline: 0; }
}
@media (max-width: 760px) {
  .tunnel-flow { flex-direction: column; align-items: flex-start; gap: 8px; }
  .svc-identity { flex-basis: auto; max-width: 100%; }
  .link-wire { display: none; }
  .acts { align-self: flex-end; }
  .acts .ib, .acts .row-btn { min-height: 32px; }
  .acts .ib, .acts .labeled-action { width: 32px; padding: 0; }
  .labeled-action > span:not(.action-icon) { display: none; }
  .action-icon { display: block; }
}
</style>
