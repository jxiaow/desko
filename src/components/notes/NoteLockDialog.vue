<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { useNotesStore } from '../../stores/notes'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { errText } from '../../services/api/backup'
import AppIcon from '../shared/AppIcon.vue'

const props = defineProps<{
  /** setup = 首次设全库口令；unlock = 输口令开全库；change = 换一把口令 */
  mode: 'setup' | 'unlock' | 'change'
}>()
const emit = defineEmits<{ close: []; done: [] }>()

const notesStore = useNotesStore()
const pw = ref('')
const pw2 = ref('')
const err = ref('')
const busy = ref(false)
const pwEl = ref<HTMLInputElement | null>(null)
const panel = ref<HTMLElement | null>(null)
const { trapFocus } = useDialogFocus(panel, { initialFocus: 'input[type="password"]' })
onMounted(() => pwEl.value?.focus())
const close = () => { if (!busy.value) emit('close') }

// 设置页那条链会在同一个实例上从 unlock 续到 change，确认格必须是活的；
// 定死的 const 会让续上的改密格永远少一格，提交钮永远点不动
const needsConfirm = computed(() => props.mode !== 'unlock')
// unlock 续到 change 时把刚输的口令清掉：别让旧口令悄悄顶着"新口令"交上去
watch(() => props.mode, async () => {
  pw.value = ''; pw2.value = ''; err.value = ''
  await nextTick()
  pwEl.value?.focus()
})
const MIN_LEN = 8

const title = computed(() =>
  props.mode === 'unlock' ? '解锁全部加密笔记' : props.mode === 'setup' ? '设置笔记口令' : '修改笔记口令')

// 长度规矩只管立口令的时候：解锁那一格填的是既有口令，卡位数会把短口令挡在门外
const canSubmit = computed(() => {
  if (busy.value) return false
  if (props.mode === 'unlock') return pw.value.length > 0
  return [...pw.value].length >= MIN_LEN && pw.value === pw2.value
})

const run = async (fn: () => Promise<string | null>, ignoreField = false) => {
  if (busy.value) return
  if (!ignoreField && !canSubmit.value) return
  busy.value = true
  err.value = ''
  try {
    err.value = await fn() ?? ''
  } catch (error) {
    err.value = errText(error)
  } finally {
    busy.value = false
  }
  if (err.value) void nextTick(() => pwEl.value?.focus())
  else emit('done')
}

const submit = () => {
  if (props.mode === 'setup') void run(() => notesStore.setupNoteKey(pw.value))
  else if (props.mode === 'unlock') void run(() => notesStore.unlockNoteDomain(pw.value))
  else void run(() => notesStore.changeNoteKey(pw.value))
}

/** 兜底走主密钥封条：应用本来就开着，不必再输一遍，所以不受口令格子的校验拦 */
const recover = () => void run(notesStore.recoverNoteDomain, true)

useEscapeClose(close)
</script>

<template>
  <div class="dialog-overlay" @click.self="close">
    <div ref="panel" class="dialog note-lock-dialog" :class="{ 'note-domain-unlock': !needsConfirm }" role="dialog" aria-modal="true" :aria-label="title" :aria-busy="busy" tabindex="-1" @keydown.tab="trapFocus">
      <div class="dialog-header">
        <h3>{{ title }}</h3>
        <button class="dialog-close" type="button" title="关闭" :disabled="busy" @click="close">
          <AppIcon name="x" :size="16" />
        </button>
      </div>
      <div class="dialog-body" @keyup.enter="submit">
        <p v-if="props.mode === 'setup'" class="lead">
          所有加密笔记共用此口令，忘记后可用主密码恢复。
        </p>
        <p v-else-if="props.mode === 'change'" class="lead">
          改口令不影响已加密的笔记，旧口令立即失效。
        </p>
        <p v-else class="lead">所有加密笔记共用同一独立口令。</p>

        <div class="form-group">
          <label v-if="needsConfirm">新口令</label>
          <input
            ref="pwEl"
            v-model="pw"
            type="password"
            :placeholder="props.mode === 'unlock' ? '输入笔记口令...' : `至少 ${MIN_LEN} 位`"
            :aria-label="props.mode === 'unlock' ? '笔记口令' : '新口令'"
            autocomplete="off"
          />
        </div>
        <div v-if="needsConfirm" class="form-group">
          <label>确认新口令</label>
          <input v-model="pw2" type="password" placeholder="再次输入" autocomplete="off" />
        </div>
        <p v-if="needsConfirm && pw2 && pw !== pw2" class="dialog-err">两次口令不一致</p>

        <p v-if="err" class="dialog-err">{{ err }}</p>
      </div>
      <div class="dialog-footer">
        <button v-if="props.mode === 'unlock'" class="btn-secondary recovery-button" type="button" aria-label="用主密码恢复口令" :disabled="busy" @click="recover">
          用主密码恢复
        </button>
        <button class="btn-secondary" type="button" :disabled="busy" @click="close">取消</button>
        <button class="btn-primary" type="button" :disabled="!canSubmit" @click="submit">
          {{ props.mode === 'unlock' ? '解锁' : props.mode === 'setup' ? '设置口令' : '修改口令' }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.note-lock-dialog { width: min(380px, calc(100vw - 32px)); background: var(--stage-bg); border-color: var(--border-hi); border-radius: var(--radius-xl); }
.note-lock-dialog.note-domain-unlock { width: min(440px, calc(100vw - 32px)); }
.note-lock-dialog.note-domain-unlock input { height: 30px; min-height: 30px; font-size: 13px; }
.note-lock-dialog .dialog-header {
  height: 48px; min-height: 48px; padding: 0 16px 0 20px; border-bottom: 1px solid var(--border);
}
.note-lock-dialog .dialog-header h3 { font-size: 14px; font-weight: 600; }
.note-lock-dialog .dialog-body { padding: 18px 20px; }
.lead { margin: 0 0 14px; font-size: 13px; color: var(--text-2); }
.note-lock-dialog .dialog-footer { gap: 8px; padding: 12px 20px 16px; border: 0; background: transparent; }
.note-lock-dialog .dialog-footer button { height: 30px; padding-inline: 14px; font-size: var(--text-xs); border-radius: var(--radius-sm); }
.recovery-button { margin-inline-end: auto; }
</style>
