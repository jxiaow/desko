<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { fileshareApi, type MessageEntry } from '../../services/api/fileshare'
import { errText } from '../../services/api/backup'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { useEscapeClose } from '../../composables/useEscapeClose'
import AppIcon from '../shared/AppIcon.vue'
import { previewType } from './transferFiles'

const props = defineProps<{ entry: MessageEntry; available: boolean; download?: string; preview: boolean }>()
const emit = defineEmits<{ close: []; remove: []; open: []; reveal: [] }>()
const panel = ref<HTMLElement | null>(null)
const kind = computed(() => props.preview && props.available ? previewType(props.entry.name) : '')
const url = ref('')
const content = ref('')
const warning = ref('')
const loading = ref(false)
const controller = new AbortController()
useEscapeClose(() => emit('close'), () => true)
const { trapFocus } = useDialogFocus(panel, { initialFocus: '.dialog-close' })

async function readBody(): Promise<ArrayBuffer> {
  if (!props.download) return fileshareApi.preview(props.entry.id)
  const max = kind.value === 'image' ? 16 * 1024 ** 2 : 65536
  const res = await fetch(props.download, { redirect: 'error', signal: controller.signal })
  if (!res.ok || !res.body) throw new Error('无法读取文件')
  const reader = res.body.getReader()
  const chunks: Uint8Array<ArrayBuffer>[] = []
  let length = 0
  try {
    while (length <= max) {
      const { value, done } = await reader.read()
      if (done) break
      chunks.push(value.slice(0, max + 1 - length))
      length += value.byteLength
    }
  } finally { await reader.cancel() }
  return new Blob(chunks).arrayBuffer()
}
onMounted(async () => {
  if (!kind.value) return
  loading.value = true
  try {
    const data = await readBody()
    if (controller.signal.aborted) return
    if (kind.value === 'image') {
      if (data.byteLength > 16 * 1024 ** 2) throw new Error('图片超过 16 MB，无法在此预览')
      const ext = props.entry.name.split('.').pop()!.toLowerCase()
      url.value = URL.createObjectURL(new Blob([data], { type: 'image/' + (ext === 'jpg' ? 'jpeg' : ext) }))
    } else {
      content.value = new TextDecoder().decode(data.slice(0, 65536)) + (data.byteLength > 65536 ? '\n… 仅预览前 64 KB' : '')
    }
  } catch (e) { warning.value = errText(e) }
  finally { loading.value = false }
})
onUnmounted(() => {
  controller.abort()
  if (url.value) URL.revokeObjectURL(url.value)
})
</script>

<template>
  <Teleport to="body">
    <div class="dialog-overlay" @click.self="emit('close')">
      <div ref="panel" class="dialog transfer-detail" role="dialog" aria-modal="true" aria-labelledby="transfer-title" @keydown.tab="trapFocus">
        <div class="dialog-header">
          <h3 id="transfer-title">{{ entry.kind === 'file' ? entry.name : '文字记录' }}</h3>
          <button class="dialog-close" type="button" aria-label="关闭" @click="emit('close')"><AppIcon name="x" /></button>
        </div>
        <div class="dialog-body">
          <p v-if="loading" role="status">正在读取…</p>
          <p v-else-if="warning" role="status">{{ warning }}</p>
          <img v-else-if="url" :src="url" :alt="entry.name" @error="warning = '图片无法显示'" />
          <pre v-else-if="entry.kind === 'text' || kind === 'text'">{{ entry.kind === 'text' ? entry.text : content }}</pre>
          <p v-else>{{ entry.sizeText }} · {{ entry.time }}</p>
          <p v-if="!preview && entry.kind === 'file'">移除记录后，文件仍保留在共享目录中。</p>
        </div>
        <div class="dialog-footer">
          <button v-if="!preview" type="button" class="remove-record btn-secondary" @click="emit('remove')">移除记录</button>
          <template v-if="entry.kind === 'file' && available">
            <a v-if="download" class="btn-primary" :href="download" :download="entry.name">下载</a>
            <template v-else>
              <button class="btn-secondary" type="button" @click="emit('reveal')">打开所在文件夹</button>
              <button class="btn-primary" type="button" @click="emit('open')">打开文件</button>
            </template>
          </template>
          <button v-else type="button" class="btn-secondary" @click="emit('close')">关闭</button>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.transfer-detail { width: min(92vw, 660px); max-height: 85dvh; }
.transfer-detail h3 { overflow-wrap: anywhere; max-height: 18dvh; overflow: auto; }
.transfer-detail .dialog-body { display: grid; gap: 14px; overflow: auto; min-height: 0; color: var(--text-secondary); }
.transfer-detail img { max-width: 100%; max-height: 55dvh; margin: auto; }
.transfer-detail pre { white-space: pre-wrap; overflow-wrap: anywhere; font: 13px/1.65 var(--font-mono); color: var(--text); margin: 0; }
.transfer-detail .dialog-footer { flex-wrap: wrap; }
.transfer-detail .remove-record { margin-right: auto; color: var(--danger); }
</style>
