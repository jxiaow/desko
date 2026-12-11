import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { onMounted, onUnmounted, ref } from 'vue'

export const REMINDERS_CHANGED = 'note-reminders:changed'
export const REMINDERS_OPEN = 'note-reminders:open'
export const showRemindersRequest = ref(false)

export const repeatRules = [
  ['once', '不重复'],
  ['daily', '每天'],
  ['weekdays', '工作日（周一至周五）'],
  ['weekly', '每周'],
  ['monthly', '每月'],
] as const
export type RepeatRule = typeof repeatRules[number][0]

export interface NoteReminder {
  noteId: string
  taskId: string
  rule: RepeatRule
  anchor: string
  nextAt: number | null
  pendingAt: number | null
}

export const noteRemindersApi = {
  list: () => invoke<NoteReminder[]>('list_note_reminders'),
  save: (noteId: string, taskId: string, anchor: string, rule: RepeatRule) =>
    invoke<void>('save_note_reminder', { noteId, taskId, anchor, rule }),
  remove: (noteId: string, taskId: string) =>
    invoke<void>('remove_note_reminder', { noteId, taskId }),
  complete: (noteId: string, taskId: string, pendingAt: number) =>
    invoke<void>('complete_note_reminder', { noteId, taskId, pendingAt }),
  open: () => invoke<void>('open_note_reminders'),
}

export function useReminderBadge() {
  const count = ref(0)
  let active = true
  let stop: (() => void) | undefined
  onMounted(async () => {
    let revision = 0
    const unlisten = await listen<number>(REMINDERS_CHANGED, ({ payload }) => {
      revision++
      count.value = payload
    }).catch(() => undefined)
    if (!active) {
      unlisten?.()
      return
    }
    stop = unlisten
    const startedAt = revision
    const initial = await invoke<number>('note_reminders_badge').catch(() => 0)
    if (active && revision === startedAt) count.value = initial ?? 0
  })
  onUnmounted(() => {
    active = false
    stop?.()
  })
  return count
}
