<script setup lang="ts">
import { computed, ref } from 'vue'
import AppIcon from '../shared/AppIcon.vue'
import OptionSelect from '../shared/OptionSelect.vue'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { repeatRules, type NoteReminder, type RepeatRule } from '../../services/noteReminders'
import { formatAbsTime } from '../../utils/format'

export interface ReminderRow extends NoteReminder {
  label: string
  noteLabel: string
}

const props = defineProps<{
  edit?: { label: string; reminder?: NoteReminder; checked: boolean }
  rows: ReminderRow[]
  loading: boolean
  busy: boolean
  error: string
}>()
const emit = defineEmits<{
  close: []
  refresh: []
  save: [anchor: string, rule: RepeatRule]
  remove: []
  locate: [row: ReminderRow]
  complete: [row: ReminderRow]
}>()

const panel = ref<HTMLElement | null>(null)
const { trapFocus } = useDialogFocus(panel, { initialFocus: props.edit ? 'input' : '.reminder-entry' })
useEscapeClose(() => { if (!props.busy) emit('close') })
const originalTime = props.edit?.reminder?.nextAt ? localValue(new Date(props.edit.reminder.nextAt)) : undefined
const when = ref(originalTime ?? quickTime('soon'))
const rule = ref<RepeatRule>(props.edit?.reminder?.rule ?? (props.edit?.checked ? 'daily' : 'once'))
const unchanged = computed(() => when.value === originalTime && rule.value === props.edit?.reminder?.rule)
const labels = Object.fromEntries(repeatRules)
const repeatOptions = computed(() => repeatRules.map(([value, label]) => ({
  value, label, title: '', disabled: props.edit?.checked && value === 'once',
})))
const title = computed(() => props.edit ? (props.edit.reminder ? '修改提醒' : '设置提醒') : '待办提醒')

function localValue(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`
}
function quickTime(preset: 'soon' | 'today' | 'tomorrow') {
  const date = new Date()
  if (preset === 'soon') date.setMinutes(date.getMinutes() + 30)
  else if (preset === 'today') date.setHours(18, 0, 0, 0)
  else {
    date.setDate(date.getDate() + 1)
    date.setHours(9, 0, 0, 0)
  }
  return localValue(date)
}
const groups = computed(() => {
  const tomorrow = new Date()
  tomorrow.setHours(24, 0, 0, 0)
  return [
    { title: '已到期', rows: props.rows.filter(row => row.pendingAt !== null) },
    { title: '今天', rows: props.rows.filter(row => row.pendingAt === null && row.nextAt !== null && row.nextAt < +tomorrow) },
    { title: '即将到期', rows: props.rows.filter(row => row.pendingAt === null && row.nextAt !== null && row.nextAt >= +tomorrow) },
  ].filter(group => group.rows.length)
})
</script>

<template>
  <Teleport to="body">
    <div class="dialog-overlay" @mousedown.self.prevent>
      <section ref="panel" class="dialog reminders-dialog" role="dialog" aria-modal="true" :aria-label="title" tabindex="-1" @keydown.tab="trapFocus">
        <header class="dialog-header">
          <h3>{{ title }}</h3>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="busy" @click="emit('close')"><AppIcon name="x" :size="16" /></button>
        </header>
        <form v-if="edit" @submit.prevent="!unchanged && emit('save', when, rule)">
          <div class="dialog-body reminder-form">
            <p class="reminder-task">{{ edit.label }}</p>
            <label class="reminder-field">
              提醒时间
              <input v-model="when" type="datetime-local" class="input" required :disabled="busy" />
            </label>
            <div class="reminder-presets">
              <button type="button" class="btn-secondary" :disabled="busy" @click="when = quickTime('soon')">30 分钟后</button>
              <button v-if="new Date().getHours() < 18" type="button" class="btn-secondary" :disabled="busy" @click="when = quickTime('today')">今天 18:00</button>
              <button type="button" class="btn-secondary" :disabled="busy" @click="when = quickTime('tomorrow')">明天 09:00</button>
            </div>
            <label class="reminder-field">
              重复
              <OptionSelect aria-label="重复" :model-value="rule" :options="repeatOptions"
                :disabled="busy" match-width @update:model-value="rule = $event as RepeatRule" />
            </label>
            <p v-if="error" class="dialog-err" role="alert">{{ error }}</p>
          </div>
          <footer class="dialog-footer reminder-footer">
            <button v-if="edit.reminder" class="btn-secondary reminder-remove" type="button" :disabled="busy" @click="emit('remove')">删除提醒</button>
            <button class="btn-secondary" type="button" :disabled="busy" @click="emit('close')">取消</button>
            <button class="btn-primary" type="submit" :disabled="busy || !when || unchanged">{{ busy ? '处理中…' : '保存' }}</button>
          </footer>
        </form>
        <div v-else class="dialog-body reminder-list">
          <p v-if="error" class="dialog-err" role="alert">{{ error }} <button type="button" class="bar-btn" @click="emit('refresh')">重试</button></p>
          <p v-else-if="loading && !rows.length" role="status">正在读取提醒…</p>
          <p v-else-if="!groups.length">还没有待办提醒。编辑笔记时，在待办行左侧的操作菜单里选择「待办提醒」。</p>
          <section v-for="group in groups" :key="group.title" class="reminder-group">
            <h4>{{ group.title }}</h4>
            <div v-for="row in group.rows" :key="`${row.noteId}:${row.taskId}`" class="reminder-row">
              <button type="button" class="reminder-entry" :disabled="busy" @click="emit('locate', row)">
                <strong>{{ row.label }}</strong>
                <span>{{ row.noteLabel }} · {{ formatAbsTime(row.pendingAt ?? row.nextAt ?? 0) }}<template v-if="row.rule !== 'once'"> · {{ labels[row.rule] }}</template></span>
              </button>
              <button v-if="row.pendingAt !== null" type="button" class="btn-secondary" :disabled="busy" @click="emit('complete', row)">{{ row.rule === 'once' ? '标记已处理' : '完成本次' }}</button>
            </div>
          </section>
        </div>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.reminders-dialog { width: min(460px, calc(100vw - 32px)); max-height: min(620px, calc(100dvh - 48px)); }
.reminder-form { display: grid; gap: 12px; }
.reminder-task { font-weight: var(--weight-semibold); overflow-wrap: anywhere; }
.reminder-field { display: grid; gap: 6px; }
.reminder-field .input { width: 100%; }
:global(:root[data-base="dark"]) .reminder-field input[type="datetime-local"] { color-scheme: dark; }
.reminder-presets { display: flex; flex-wrap: wrap; gap: 6px; }
.reminder-footer .reminder-remove { margin-inline-end: auto; color: var(--text-secondary); }
.reminder-list { overflow: auto; }
.reminder-group + .reminder-group { margin-block-start: 18px; }
.reminder-group h4 { margin: 0 0 6px; font-size: var(--text-sm); color: var(--text-secondary); }
.reminder-row { display: flex; align-items: center; gap: 8px; border-block-end: 1px solid var(--border); }
.reminder-entry { flex: 1; min-width: 0; display: grid; gap: 4px; padding: 9px 4px; border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--text); text-align: start; cursor: pointer; }
.reminder-entry:hover { background: var(--hover-bg); }
.reminder-entry :is(strong, span) { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.reminder-entry span { font-size: var(--text-xs); color: var(--text-secondary); }
.reminder-row .btn-secondary { flex: none; }
</style>
