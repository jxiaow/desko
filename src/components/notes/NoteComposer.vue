<script setup lang="ts">
import { ref } from 'vue'
import { NoteEditor } from './asyncNoteEditor'
import NoteToolbar from './NoteToolbar.vue'
import type { SaveImage } from '../../services/attachmentSrc'
import type { NoteSaveState } from '../../stores/notes'

const props = defineProps<{
  html: string
  empty: boolean
  saveState?: NoteSaveState
  saveImage?: SaveImage
}>()

const emit = defineEmits<{
  update: [html: string]
  publish: []
  addImage: []
  fullscreen: []
}>()

const editorRef = ref<InstanceType<typeof NoteEditor> | null>(null)

/** 这条面永远写草稿，落盘时 noteId 给空（文件只暂存，发布才补附件记录） */
const saveImageToDraft = async (source: File | string) => (await props.saveImage?.(source, null)) ?? null

const focus = () => editorRef.value?.focusEnd()
const insertImage = (src: string) => editorRef.value?.insertImage(src)
const insertFile = (src: string, name: string) => editorRef.value?.insertFile(src, name)

defineExpose({ focus, insertImage, insertFile })

/** 放弃草稿时清空正文及其暂存。 */
const discard = () => {
  emit('update', '')
  ;(document.activeElement as HTMLElement | null)?.blur()
}
</script>

<template>
  <section class="composer">
    <NoteEditor
      ref="editorRef"
      variant="composer"
      :initial-content="props.html"
      :save-image="saveImageToDraft"
      placeholder="记一条念头、摘录或代码片段…"
      @update="emit('update', $event)"
      @submit="emit('publish')"
    />
    <div class="composer-bar">
      <NoteToolbar
        plain
        :note="null"
        primary-label="保存"
        :primary-disabled="props.empty"
        :cancel-label="props.empty ? '' : '放弃'"
        @add-image="emit('addImage')"
        @fullscreen="emit('fullscreen')"
        @cancel="discard"
        @primary="emit('publish')"
      >
        <template #hint>
          <span v-if="!props.empty && props.saveState" class="composer-hint">{{ props.saveState === 'saved' ? '草稿已暂存' : '正在暂存…' }}</span>
          <span v-else class="composer-hint"><span class="kbd">/</span> 命令 · <span class="kbd">Ctrl</span>+<span class="kbd">Enter</span></span>
        </template>
      </NoteToolbar>
    </div>
  </section>
</template>

<style scoped>
/* 便签条：默认就是三行书写面 + 工具栏，空着、失焦、清空都不再收起。
   质感与小记卡同一档（落地档，docs/design/notes/13-slip-landed.md §3）：
   它就是同一叠纸里最上面那张空的，不该长得像一个输入框。 */
.composer {
  position: relative;
  background: var(--bg-card, #ffffff);
  border: 1px solid var(--border-card);
  border-radius: 10px;
  box-shadow: var(--shadow-card-rest);
  container-type: inline-size;
  container-name: slip;
  transition: border-color 150ms, box-shadow 150ms;
  margin-top: 0;
  margin-bottom: 16px;
}
.composer:hover {
  border-color: var(--card-line-hover);
}
.composer:focus-within {
  border-color: color-mix(in srgb, var(--accent) 45%, var(--border-card));
  box-shadow: var(--shadow-card-hover), 0 0 0 2.5px var(--accent-soft);
}

.composer-bar {
  display: flex;
  align-items: center;
  gap: var(--space-1);
  padding: 10px 16px 12px;
  border-top: 1px solid var(--border-subtle);
}
.composer-hint { font-size: var(--text-description); color: var(--text-faint); margin-left: var(--space-1); display: inline-flex; align-items: center; gap: 4px; }
.composer-hint .kbd {
  font-family: var(--font-mono);
  font-size: 10px;
  line-height: 1;
  padding: 3px 5px;
  border-radius: 4px;
  background: var(--bg-card);
  border: 1px solid var(--border-card);
  box-shadow: 0 1px 0 var(--border-subtle);
  color: var(--text-muted);
}

/* 宽窗：书写列与小记卡正文同宽（同一张纸的读写两态，列不该错位）。
   本卡内边距挂在 .ProseMirror 上，内容盒=卡宽−2，所以 960 就是卡宽 962 翻转，
   与 NoteCard 那条 916 同一卡宽生效。
   工具条不收：阅读卡的动作本来就贴卡右缘（时间/动作 margin-left:auto），
   书写条跟着贴才不空半张；把条一起收进 720 会让保存悬在卡中间。 */
@container slip (min-width: 960px) {
  .composer > :deep(.note-editor) { max-width: 100%; }
}
</style>
