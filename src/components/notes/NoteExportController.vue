<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useNotesStore } from '../../stores/notes'
import { useToastStore } from '../../stores/toast'
import { notesApi } from '../../services/api/notes'
import { collectAttachmentNames } from '../../services/attachmentSrc'
import { sanitizeNoteHtml } from '../../utils/sanitizeNoteHtml'
import { buildNoteExport, NOTE_EXPORT_FORMATS, noteExportExtension, type NoteExportFormat } from '../../utils/noteExport'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { useEscapeClose } from '../../composables/useEscapeClose'
import NoteLockDialog from './NoteLockDialog.vue'
import AppIcon from '../shared/AppIcon.vue'
import type { Note } from '../../types'

const props = defineProps<{ ids: string[]; format?: NoteExportFormat; scopeLabel: string; hidden?: number }>()
const emit = defineEmits<{ close: [] }>()
const store = useNotesStore()
const toast = useToastStore()
const format = ref<NoteExportFormat>(props.format ?? 'markdown')
const busy = ref(false)
const panel = ref<HTMLElement | null>(null)
const { trapFocus } = useDialogFocus(panel, { initialFocus: '.export-submit' })
const descriptions: Record<NoteExportFormat, string> = {
  markdown: '纯文本源码，便于二次编辑',
  html: '单文件排版，浏览器直开',
  word: '兼容 Office 与 WPS',
  pdf: '固定版式，适合归档分享',
}
const showUnlock = ref(false)
let active = true
let resolveUnlock: ((value: boolean) => void) | null = null
const extension = computed(() => noteExportExtension(format.value, props.ids.length))
const filename = computed(() => `笔记导出 ${new Date().toISOString().slice(0, 10)}.${extension.value}`)

function finishUnlock(value: boolean) {
  showUnlock.value = false
  resolveUnlock?.(value)
  resolveUnlock = null
}
useEscapeClose(() => emit('close'), () => !busy.value && !showUnlock.value)
onBeforeUnmount(() => { active = false; finishUnlock(false) })

async function exportNotes() {
  if (busy.value) return
  busy.value = true
  try {
    await store.flushNoteSave()
    if (!active) return
    const hasLockedNotes = props.ids.some(id => {
      const note = store.findNote(id)
      return note?.encrypted && store.notePlains[id] == null
    })
    if (hasLockedNotes) {
      showUnlock.value = true
      await new Promise<boolean>(resolve => { resolveUnlock = resolve })
      if (!active) return
    }
    const readable: Note[] = []
    for (const id of props.ids) {
      const note = store.findNote(id)
      if (!note || (note.encrypted && store.notePlains[id] == null)) continue
      readable.push({ ...note, content_html: note.encrypted ? store.notePlains[id] : note.content_html })
    }
    const skipped = props.ids.length - readable.length
    if (!readable.length) {
      toast.showToast(`未导出：${skipped} 条笔记未解锁或已不存在`, 'info')
      emit('close')
      return
    }
    const names = [...new Set(readable.flatMap(note => collectAttachmentNames(sanitizeNoteHtml(note.content_html))))]
    const images = names.length ? await notesApi.exportImages(names) : {}
    if (!active) return
    const result = buildNoteExport(readable, format.value, images)
    const ext = noteExportExtension(format.value, readable.length)
    const { save } = await import('@tauri-apps/plugin-dialog')
    const path = await save({ defaultPath: readable.length === 1 ? result.files[0].name : filename.value.replace(/\.[^.]+$/, '.' + ext), filters: [{ name: ext === 'zip' ? '笔记压缩包' : NOTE_EXPORT_FORMATS.find(f => f.id === format.value)!.label, extensions: [ext] }] })
    if (!active) return
    if (!path) { if (props.format) emit('close'); return }
    await notesApi.writeExport(path, format.value, result.files, readable.map(note => note.id))
    if (!active) return
    const summary = skipped ? `${props.ids.length} 条中 ${readable.length} 条已导出，${skipped} 条未解锁或已不存在，已跳过` : `已导出 ${readable.length} 条笔记`
    toast.showToast(summary + (props.hidden ? ` · 含 ${props.hidden} 条非本屏` : '') + (result.missingImages ? `；${result.missingImages} 张图片未能嵌入，已保留文字说明` : ''), result.missingImages || skipped ? 'info' : 'success')
    emit('close')
  } catch (error) {
    if (active) toast.showToast('导出失败：' + (error instanceof Error ? error.message : String(error)), 'error')
    if (active && props.format) emit('close')
  } finally {
    if (active) busy.value = false
  }
}
onMounted(() => { if (props.format) void exportNotes() })
</script>

<template>
  <div v-if="!props.format" class="dialog-overlay" @click.self="!busy && emit('close')">
    <section ref="panel" class="dialog note-export-dialog" role="dialog" aria-modal="true"
      aria-label="导出笔记" :aria-busy="busy" tabindex="-1" @keydown.tab="trapFocus">
      <header class="dialog-header">
        <h3>导出笔记</h3>
        <button class="dialog-close" type="button" :disabled="busy" aria-label="关闭" @click="emit('close')"><AppIcon name="x" :size="16" /></button>
      </header>
      <div class="dialog-body">
        <p class="export-target" :title="props.scopeLabel">目标：<strong>{{ props.scopeLabel }}</strong></p>
        <div class="export-format-grid" role="group" aria-label="导出格式">
          <button v-for="item in NOTE_EXPORT_FORMATS" :key="item.id" class="export-format" type="button"
            :aria-pressed="format === item.id" :disabled="busy" @click="format = item.id">
            <span class="export-format-title"><strong>{{ item.id === 'html' ? 'HTML 网页' : item.id === 'word' ? 'Word 文档' : item.id === 'pdf' ? 'PDF 文档' : item.label }}</strong><span>.{{ item.extension }}</span></span>
            <span class="export-format-description">{{ descriptions[item.id] }}</span>
          </button>
        </div>
        <p class="export-hint">
          图片随文件一并导出，内联文件保留名称。<template v-if="props.ids.length > 1">
            {{ format === 'pdf' ? '多条笔记合为一份。' : '多条笔记打包为 ZIP。' }}
          </template>
        </p>
      </div>
      <footer class="dialog-footer">
        <button class="btn-secondary" type="button" :disabled="busy" @click="emit('close')">取消</button>
        <button class="btn-primary export-submit" type="button" :disabled="busy || !props.ids.length" @click="exportNotes">
          {{ busy ? '正在导出…' : `导出 .${extension}` }}
        </button>
      </footer>
    </section>
  </div>
  <NoteLockDialog v-if="showUnlock" :mode="store.noteKey.is_set ? 'unlock' : 'setup'" @done="finishUnlock(true)" @close="finishUnlock(false)" />
</template>

<style scoped>
.note-export-dialog {
  width: min(380px, calc(100vw - 32px)); max-height: min(90dvh, 100%);
  background: var(--stage-bg); border: 1px solid var(--border-hi); border-radius: 12px;
}
.note-export-dialog .dialog-header {
  height: 48px; min-height: 48px; padding: 0 16px 0 20px; border-bottom: 1px solid var(--border);
}
.note-export-dialog .dialog-header h3 { font-size: 14px; font-weight: 600; }
.note-export-dialog .dialog-body { display: flex; flex-direction: column; gap: 14px; padding: 18px 20px; }
.export-target {
  margin: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  color: var(--text-2); font-size: 12px;
}
.export-target strong { color: var(--text-1); font-weight: 500; }
.export-format-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
.export-format {
  min-width: 0; padding: 11px 12px; border: 1px solid var(--border); border-radius: 10px;
  background: var(--surface); color: var(--text-1); text-align: left;
}
.export-format:not(:disabled), .export-submit:not(:disabled) { cursor: pointer; }
.export-format[aria-pressed="true"] { border-color: var(--accent-border); background: var(--accent-soft); }
.export-format-title { display: flex; align-items: center; justify-content: space-between; gap: 6px; font-size: var(--text-label); }
.export-format-title strong { font-weight: 600; }
.export-format[aria-pressed="true"] strong { color: var(--accent); }
.export-format-title > span { font: 10.5px var(--font-mono); color: var(--text-3); }
.export-format-description, .export-hint { color: var(--text-3); font-size: var(--text-description); }
.export-format-description { display: block; margin-top: 4px; }
.export-hint { margin: 0; }
.note-export-dialog .dialog-footer {
  flex-shrink: 0; gap: 8px; padding: 12px 20px 16px; border: 0; background: transparent;
}
.note-export-dialog .dialog-footer button { height: 30px; padding-inline: 14px; font-size: 12px; border-radius: 7px; }
</style>
