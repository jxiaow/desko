const TASK_SELECTOR = 'li[data-type="taskItem"]'

export function validTaskId(value: string | null | undefined): value is string {
  return !!value && /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(value)
}

export function noteTaskItems(root: ParentNode): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(TASK_SELECTOR))
}

export function readNoteTaskHtml(html: string): HTMLElement {
  return new DOMParser().parseFromString(html, 'text/html').body
}

// 旧版模板只有 li > p。补上 Tiptap 的控件和正文容器，阅读与写回时用同一套顺序。
export function ensureTemplateTaskControl(item: Element) {
  if (item.firstElementChild?.tagName !== 'P' || item.querySelector(':scope > label, :scope > input')) return
  const doc = item.ownerDocument
  const text = doc.createElement('div')
  text.append(...item.childNodes)
  const label = doc.createElement('label')
  const input = doc.createElement('input')
  input.type = 'checkbox'
  input.defaultChecked = item.getAttribute('data-checked') === 'true'
  label.append(input, doc.createElement('span'))
  item.append(label, text)
}

export function noteTaskLabel(item: HTMLElement): string {
  const text = item.cloneNode(true) as HTMLElement
  for (const child of text.querySelectorAll('ul, ol, label, button')) child.remove()
  return (text.textContent ?? '').replace(/\s+/g, ' ').trim()
}

export interface OpenNoteTask {
  index: number
  taskId?: string
  label: string
}

// 未设置提醒的待办没有 ID，序号始终按原文（含已完成项、空行和子任务）计算。
export function openNoteTasks(html: string): OpenNoteTask[] {
  if (!html.includes('taskItem')) return []
  return noteTaskItems(readNoteTaskHtml(html)).flatMap((item, index) => {
    if (item.dataset.checked === 'true') return []
    const label = noteTaskLabel(item)
    return label ? [{ index, taskId: item.dataset.taskId, label }] : []
  })
}

export function completeNoteTask(html: string, row: OpenNoteTask): string | null {
  const body = readNoteTaskHtml(html)
  const item = noteTaskItems(body)[row.index]
  if (!item || item.dataset.checked === 'true'
    || item.dataset.taskId !== row.taskId || noteTaskLabel(item) !== row.label) return null
  item.dataset.checked = 'true'
  ensureTemplateTaskControl(item)
  item.querySelector(':scope > label > input[type="checkbox"], :scope > input[type="checkbox"]')
    ?.setAttribute('checked', 'checked')
  return body.innerHTML
}

export function stripPastedTaskIds(html: string): string {
  if (!/data-task-id/i.test(html)) return html
  const clipboard = document.createElement('template')
  clipboard.innerHTML = html
  for (const item of noteTaskItems(clipboard.content)) item.removeAttribute('data-task-id')
  return clipboard.innerHTML
}
