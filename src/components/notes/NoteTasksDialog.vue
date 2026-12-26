<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { useEscapeClose } from '../../composables/useEscapeClose'
import type { NoteReminder } from '../../services/noteReminders'
import { useNotesStore } from '../../stores/notes'
import { noteReminderBadge } from '../../utils/noteReminderBadge'
import { openNoteTasks, type OpenNoteTask } from '../../utils/noteTasks'
import { matchesFields, searchTerms } from '../../utils/search'
import AppIcon from '../shared/AppIcon.vue'

const props = defineProps<{ reminders: Map<string, NoteReminder[]> }>()
const emit = defineEmits<{ close: []; locate: [noteId: string, index: number] }>()
const store = useNotesStore()
const panel = ref<HTMLElement | null>(null)
const query = ref('')
const saving = ref(false)
const failed = ref<{ id: string; task: OpenNoteTask } | null>(null)
const { trapFocus } = useDialogFocus(panel, { initialFocus: '.task-link' })
function close() {
  if (!saving.value) emit('close')
}
useEscapeClose(close)

// 仅在打开汇总时解析正文。未解锁的加密笔记不参与搜索，也不显示标题或计数。
const groups = computed(() => store.notes.flatMap(note => {
  if (note.archived || (note.encrypted && !store.isUnlocked(note.id))) return []
  const tasks = openNoteTasks(note.content_html)
  if (!tasks.length) return []
  const reminders = new Map(props.reminders.get(note.id)?.map(row => [row.taskId, row]))
  const rows = tasks.map(task => {
    const reminder = task.taskId ? reminders.get(task.taskId) : undefined
    return { ...task, badge: reminder && noteReminderBadge(reminder, task.label) }
  })
  return [{ id: note.id, title: note.title || '未命名笔记', encrypted: note.encrypted, rows }]
}))
const filtered = computed(() => {
  const terms = searchTerms(query.value)
  if (!terms.length) return groups.value
  return groups.value.flatMap(group => {
    const rows = group.rows.filter(row => matchesFields(terms, group.title, row.label))
    return rows.length ? [{ ...group, rows }] : []
  })
})
const count = computed(() => filtered.value.reduce((sum, group) => sum + group.rows.length, 0))

async function persist(id: string, task: OpenNoteTask) {
  saving.value = true
  failed.value = null
  try {
    await store.finishNoteTask(id, task)
  } catch {
    failed.value = { id, task }
  } finally {
    saving.value = false
  }
}

async function complete(id: string, task: OpenNoteTask, event: Event) {
  const input = event.target as HTMLInputElement
  input.checked = false
  if (saving.value) return
  const boxes = Array.from(panel.value?.querySelectorAll<HTMLInputElement>('input[type="checkbox"]') ?? [])
  const index = boxes.indexOf(input)
  const nextBox = boxes[index + 1] ?? boxes[index - 1]
  await persist(id, task)
  await nextTick()
  if (nextBox?.isConnected && document.activeElement?.matches('.dialog-close')) nextBox.focus()
}
</script>

<template>
  <Teleport to="body">
    <div class="dialog-overlay" @mousedown.self.prevent>
      <section ref="panel" class="dialog tasks-panel" role="dialog" aria-modal="true" aria-label="未完成待办" tabindex="-1" @keydown.tab="trapFocus">
        <header class="dialog-header">
          <h3>未完成待办</h3>
          <span class="sub" role="status">
            <template v-if="saving">正在保存…</template>
            <template v-else>{{ count }} 项 · {{ filtered.length }} 篇笔记</template>
          </span>
          <button type="button" class="dialog-close" aria-label="关闭" :aria-disabled="saving" @click="close"><AppIcon name="x" :size="16" /></button>
        </header>
        <div v-if="groups.length || query" class="task-search">
          <AppIcon name="search" :size="15" />
          <input v-model="query" type="search" aria-label="搜索待办或笔记标题" placeholder="搜索待办或笔记标题" autocomplete="off" />
        </div>
        <div class="dialog-body task-groups">
          <p v-if="failed" class="dialog-err" role="alert">
            更改尚未保存。<button type="button" class="btn-secondary" @click="persist(failed.id, failed.task)">重试保存</button>
          </p>
          <section v-for="group in filtered" :key="group.id" class="task-group">
            <h4 :title="group.title">
              <AppIcon :name="group.encrypted ? 'lock' : 'navNotes'" :size="13" />
              <span>{{ group.title }}</span>
            </h4>
            <div v-for="row in group.rows" :key="row.index" class="task-row">
              <label class="task-check">
                <input type="checkbox" :aria-label="`完成待办：${row.label}`" :disabled="saving" @change="complete(group.id, row, $event)" />
              </label>
              <button class="task-link" type="button" :disabled="saving" title="在原笔记中查看" @click="emit('locate', group.id, row.index)">
                <span>
                  {{ row.label }}
                  <small v-if="row.badge" :data-state="row.badge.state">{{ row.badge.text }}</small>
                </span>
                <AppIcon name="chevRight" :size="14" />
              </button>
            </div>
          </section>
          <div v-if="!count && !failed" class="tasks-empty">
            <template v-if="query.trim()">
              <strong>未找到匹配的待办</strong>
              <button class="btn-secondary" type="button" @click="query = ''">清空搜索</button>
            </template>
            <template v-else>
              <AppIcon name="checkall" :size="26" />
              <strong>没有未完成的待办</strong>
              <span>在笔记行首输入 [] 和空格即可添加待办。</span>
            </template>
          </div>
        </div>
        <footer>汇总所有未归档、已解锁的笔记。点击待办可查看原文。</footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.tasks-panel { width: min(510px, calc(100vw - 32px)); max-height: min(660px, calc(100dvh - 40px)); }
.dialog-close[aria-disabled="true"] { opacity: .5; cursor: wait; }
.tasks-panel .sub { white-space: nowrap; font-variant-numeric: tabular-nums; }
.task-search { display: flex; align-items: center; gap: 8px; margin: 14px 18px 0; padding: 0 10px; border: 1px solid var(--border); border-radius: var(--radius-md); color: var(--text-3); }
.task-search:focus-within { border-color: var(--accent); }
.task-search input { flex: 1; min-width: 0; height: 32px; border: 0; background: transparent; outline: none; color: var(--text); font-size: var(--text-sm); }
.task-groups { padding: 14px; }
.task-group + .task-group { border-top: 1px solid var(--border); margin-top: 8px; padding-top: 12px; }
.task-group h4 { display: flex; align-items: center; gap: 6px; margin: 0 6px 4px; font-size: var(--text-xs); color: var(--text-secondary); }
.task-group h4 span { white-space: nowrap; text-overflow: ellipsis; overflow: hidden; }
.task-row { display: flex; align-items: center; border-radius: var(--radius-sm); }
.task-row:is(:hover, :focus-within) { background: var(--hover-bg); }
.task-check { display: grid; place-items: center; width: 34px; align-self: stretch; cursor: pointer; }
.task-check input { width: 15px; height: 15px; accent-color: var(--accent); cursor: pointer; }
.task-link { flex: 1; min-width: 0; display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 8px 7px 8px 0; text-align: start; overflow-wrap: anywhere; line-height: 1.5; border: 0; background: transparent; color: var(--text); cursor: pointer; }
.task-link svg { flex: none; color: var(--text-3); }
.task-link small { display: block; color: var(--text-secondary); font-size: var(--text-xs); }
.task-link small[data-state="due"] { color: var(--warning); }
.tasks-empty { display: grid; justify-items: center; gap: 8px; padding: 32px 0; text-align: center; color: var(--text-secondary); }
.tasks-empty strong { color: var(--text); }
.tasks-panel footer { padding: 10px 18px; border-top: 1px solid var(--border); font-size: var(--text-xs); color: var(--text-secondary); }
@media (max-width: 760px) {
  .task-check, .task-link { min-height: 44px; }
  .task-check { width: 40px; }
  .task-check input { width: 18px; height: 18px; }
}
</style>
