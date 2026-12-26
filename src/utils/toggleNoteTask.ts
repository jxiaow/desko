import { ensureTemplateTaskControl, noteTaskItems } from './noteTasks'

/** Keep the form control and Tiptap task item in sync in the saved HTML. */
export function toggleNoteTask(html: string, index: number): string | null {
  const doc = new DOMParser().parseFromString(html, 'text/html')
  noteTaskItems(doc).forEach(ensureTemplateTaskControl)
  const input = doc.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')[index]
  if (!input) return null
  const checked = !input.hasAttribute('checked')
  input.toggleAttribute('checked', checked)
  input.closest('li')?.setAttribute('data-checked', String(checked))
  return doc.body.innerHTML
}
