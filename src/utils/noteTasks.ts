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

export function noteTaskLabel(item: HTMLElement): string {
  const text = item.cloneNode(true) as HTMLElement
  for (const child of text.querySelectorAll('ul, ol, label, button')) child.remove()
  return (text.textContent ?? '').replace(/\s+/g, ' ').trim()
}

export function stripPastedTaskIds(html: string): string {
  if (!/data-task-id/i.test(html)) return html
  const clipboard = document.createElement('template')
  clipboard.innerHTML = html
  for (const item of noteTaskItems(clipboard.content)) item.removeAttribute('data-task-id')
  return clipboard.innerHTML
}
