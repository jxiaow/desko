import type { NoteReminder, RepeatRule } from '../services/noteReminders'
import { formatAbsTime } from './format'
import { icons } from './icons'

const repeatText: Record<RepeatRule, string> = {
  once: '',
  daily: '每天',
  weekdays: '工作日',
  weekly: '每周',
  monthly: '每月',
}

function reminderTime(timestamp: number): string {
  const date = new Date(timestamp)
  const today = new Date()
  const tomorrow = new Date()
  tomorrow.setDate(tomorrow.getDate() + 1)
  const day = date.toDateString()
  const time = date.toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
  if (day === today.toDateString()) return `今天 ${time}`
  if (day === tomorrow.toDateString()) return `明天 ${time}`
  return formatAbsTime(timestamp)
}

export function noteReminderBadge(reminder: NoteReminder, taskLabel: string) {
  const due = reminder.pendingAt !== null
  const timestamp = reminder.pendingAt ?? reminder.nextAt
  const time = timestamp === null ? '已设置提醒' : reminderTime(timestamp)
  const repeat = repeatText[reminder.rule]
  const text = [due ? '已到期' : '', time, repeat].filter(Boolean).join(' · ')
  return {
    state: due ? 'due' : 'scheduled',
    text,
    label: `修改提醒：${taskLabel}`,
    title: [due ? '已到期' : '下次提醒', timestamp === null ? '' : formatAbsTime(timestamp), repeat].filter(Boolean).join(' · '),
  }
}

/** A presentation-only control shared by the sanitized reading HTML and editor decorations. */
export function createNoteReminderBadge(view: ReturnType<typeof noteReminderBadge>): HTMLButtonElement {
  const button = document.createElement('button')
  button.type = 'button'
  button.className = 'note-task-reminder'
  button.dataset.reminderState = view.state
  button.setAttribute('aria-label', view.label)
  button.setAttribute('aria-description', view.text)
  button.title = view.title

  const icon = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  icon.setAttribute('viewBox', '0 0 24 24')
  icon.setAttribute('width', '14')
  icon.setAttribute('height', '14')
  icon.setAttribute('fill', 'none')
  icon.setAttribute('stroke', 'currentColor')
  icon.setAttribute('stroke-width', '1.85')
  icon.setAttribute('stroke-linecap', 'round')
  icon.setAttribute('stroke-linejoin', 'round')
  icon.setAttribute('aria-hidden', 'true')
  icon.innerHTML = icons.bell

  const text = document.createElement('span')
  text.textContent = view.text
  button.append(icon, text)
  return button
}
