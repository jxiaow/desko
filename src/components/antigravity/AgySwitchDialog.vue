<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { usePageActive } from '../../composables/usePageActive'
import { agyAction, agyTarget, type AgyAccount, type AgyStatus } from '../../services/api/antigravity'
import { errText } from '../../services/api/backup'
import { useToastStore } from '../../stores/toast'
import CodexAccountConfirm from '../codex/CodexAccountConfirm.vue'
import AppIcon from '../shared/AppIcon.vue'
import OptionSelect from '../shared/OptionSelect.vue'

const props = defineProps<{
  account: AgyAccount
  wslOnly: boolean
  distros: string[]
  statuses: Record<string, AgyStatus>
  discoveryError: string
  windowsError: string
  loading: boolean
  loadError: string
}>()
const emit = defineEmits<{ close: []; refresh: []; switched: [distro: string, email: string] }>()
const toast = useToastStore()
const windows = ref(!props.wslOnly)
const wsl = ref(props.wslOnly)
const windowsDone = ref(false)
const stage = ref('')
const error = ref('')
const busy = computed(() => !!stage.value || props.loading)
const preferredDistro = () => props.distros.find(name => props.statuses[name]?.email === props.account.email)
  ?? props.distros.find(name => props.statuses[name]) ?? props.distros[0] ?? ''
const distro = ref(preferredDistro())
const options = computed(() => props.distros.map(value => ({ value, label: value })))
const valid = computed(() => (windows.value || wsl.value) && (!wsl.value || (!!distro.value && props.distros.includes(distro.value))))
const action = computed(() => windowsDone.value ? '重试 WSL' : !wsl.value ? '切换' : windows.value ? '切换两处' : '应用到 WSL')
const current = (name: string) => {
  const status = props.statuses[name]
  if (!status) return name ? '未读取登录状态，切换时可能启动此发行版。' : props.windowsError
  return status.email ? '当前账号 ' + status.email : status.signedIn ? '已登录，账号待确认' : '未登录'
}
watch(() => props.distros, names => {
  // 已确认的目标消失时，要求重新选择，避免把操作转到其他发行版。
  if (distro.value && !names.includes(distro.value)) distro.value = ''
  else if (!wsl.value && !distro.value) distro.value = preferredDistro()
})
watch([windows, wsl, distro], () => { error.value = '' }, { flush: 'sync' })

// 切页只隐藏确认框，保留已经确认的目标和重试进度。锁定或停用模块时才中止后续切换。
const pageActive = usePageActive()
let disposed = false
onBeforeUnmount(() => { disposed = true })
async function confirm() {
  if (!valid.value || busy.value) return
  const targets = [...(windows.value ? [''] : []), ...(wsl.value ? [distro.value] : [])]
  error.value = ''
  for (const target of targets) {
    const label = target ? 'WSL · ' + target : 'Windows'
    stage.value = `正在退出 ${label} 的 AGY 并切换账号…`
    try {
      const result = await agyAction<{ email: string }>('switch', { id: props.account.id, target: agyTarget(target) })
      if (disposed) return
      emit('switched', target, result.email)
      if (!target && wsl.value) {
        windowsDone.value = true
        windows.value = false
      }
    } catch (cause) {
      error.value = label + ' 切换失败' + (target || !wsl.value ? '' : '，未操作 WSL') + '。' + errText(cause)
      stage.value = ''
      return
    }
  }
  stage.value = ''
  toast.showToast('已切换 ' + targets.map(name => name ? 'WSL · ' + name : 'Windows').join(' 和 ') + ' 的 AGY 账号')
  emit('close')
}
</script>

<template>
  <CodexAccountConfirm v-if="pageActive" :title="wslOnly ? '在 WSL 中使用' : '切换账号'" :action="action" :busy="busy" :disabled="!valid"
    :stage="stage || '正在检查环境…'" :error="error || loadError" @close="emit('close')" @confirm="confirm">
    <p class="confirm-copy">将所选环境的 AGY 账号切换为 <b>{{ account.email }}</b>。</p>
    <div class="switch-scopes">
      <p v-if="windowsDone" class="applied" role="status"><AppIcon name="check" :size="14" />Windows 账号已切换</p>
      <label v-else-if="!wslOnly" class="target">
        <input v-model="windows" type="checkbox" :disabled="busy" aria-label="Windows 原生">
        <span>Windows 原生<small>{{ current('') }}</small></span>
      </label>
      <div class="wsl-target">
        <div class="wsl-title">
          <label v-if="!wslOnly && !windowsDone" class="target">
            <input v-model="wsl" type="checkbox" :disabled="busy || (!distros.length && !wsl)">
            <span>{{ windows ? '同时用于 WSL' : '用于 WSL' }}</span>
          </label>
          <strong v-else>WSL</strong>
          <button class="ib" type="button" aria-label="刷新环境" title="刷新环境" :disabled="busy"
            @click="error = ''; emit('refresh')"><AppIcon name="refresh" :size="13" /></button>
        </div>
        <small v-if="discoveryError || !distros.length">{{ discoveryError || '未发现 WSL 发行版' }}</small>
        <template v-if="wsl && distros.length">
          <div class="switch-scope">
            <span>发行版</span>
            <OptionSelect :model-value="distro" :options="options" aria-label="WSL 发行版" :disabled="busy"
              match-width @update:model-value="distro = String($event)" />
          </div>
          <small>{{ distro ? current(distro) : '原发行版已不可用，请重新选择。' }}</small>
        </template>
      </div>
    </div>
    <p v-if="!windows && !wsl" class="switch-note">请至少选择一个环境。</p>
    <p v-else-if="valid" class="switch-note warn">
      <AppIcon name="alert" :size="12" />
      <span>确认后将自动{{ windows ? '结束当前 Windows 登录会话中的 AGY 进程' : '' }}{{ windows && wsl ? '，并' : '' }}{{ wsl ? '退出所选发行版当前用户的 AGY 进程' : '' }}。正在执行的任务会中断，请先保存工作。</span>
    </p>
  </CodexAccountConfirm>
</template>

<style scoped>
.switch-scopes { overflow-wrap: anywhere; }
.target, .applied, .wsl-title { display: flex; gap: 8px; font-size: var(--text-sm); font-weight: 600; line-height: 1.5; align-items: center; }
.target { cursor: pointer; align-items: flex-start; }
.target input { flex: none; width: 15px; height: 15px; margin: 2px 0 0; accent-color: var(--accent); }
.target:has(input:disabled) { cursor: default; color: var(--text-muted); }
.applied { margin: 0; color: var(--success); }
.switch-scopes > * { padding-block: 10px; }
.switch-scopes > * + * { border-top: 1px solid var(--border-subtle); }
small { display: block; margin-top: 3px; color: var(--text-muted); font-size: var(--text-xs); font-weight: 400; line-height: 1.55; }
.wsl-title { justify-content: space-between; }
.switch-scope { align-items: center; }
.switch-scope :deep(.select) { min-width: 0; max-width: 100%; }
</style>
