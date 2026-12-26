<script setup lang="ts">
import { computed, ref } from 'vue'
import type { AgyMessages } from '../../services/api/antigravity'
import AppIcon from '../shared/AppIcon.vue'
import { renderAgyMarkdown } from './agyMarkdown'

const props = defineProps<{ message: AgyMessages['messages'][number]; timestamp: string }>()
const emit = defineEmits<{ copy: [value: string, label: string] }>()
const raw = ref(false)
const user = computed(() => props.message.role === 'user')
const request = computed(() => user.value
  ? /^\s*<USER_REQUEST>([\s\S]+?)<\/USER_REQUEST>\s*(<ADDITIONAL_METADATA>[\s\S]*)?$/i.exec(props.message.content)
  : null)
const body = computed(() => request.value?.[1]?.trim() || props.message.content)
const html = computed(() => renderAgyMarkdown(body.value))

function copyCode(event: MouseEvent) {
  const target = event.target
  if (!(target instanceof HTMLButtonElement)) return
  const code = target.closest('figure')?.querySelector('pre code')
  if (code) emit('copy', code.textContent ?? '', '代码')
}
</script>

<template>
  <article class="agy-message" :class="{ 'from-user': user }">
    <header>
      <h3><AppIcon :name="user ? 'user' : 'terminal'" :size="14" />{{ user ? '你' : 'AGY' }}</h3>
      <time v-if="timestamp">{{ timestamp }}</time>
      <button v-if="html" class="ib" type="button" :aria-label="raw ? '查看排版' : '查看原文'" :title="raw ? '查看排版' : '查看原文'"
        :aria-pressed="raw" :class="{ on: raw }" @click="raw = !raw">
        <AppIcon :name="raw ? 'eye' : 'code'" :size="14" />
      </button>
      <button class="ib" type="button" aria-label="复制消息" title="复制消息" @click="emit('copy', raw || !html ? message.content : body, '消息')">
        <AppIcon name="copy" :size="14" />
      </button>
    </header>
    <div v-if="raw || !html" class="raw">{{ message.content }}</div>
    <template v-else>
      <div class="prose" v-html="html" @click="copyCode"></div>
      <details v-if="request?.[2]">
        <summary>附加上下文</summary>
        <div class="raw">{{ request[2] }}</div>
      </details>
    </template>
  </article>
</template>

<style scoped>
.agy-message {
  padding: 14px 18px 18px;
  border-bottom: 1px solid var(--border-subtle);
  overflow-wrap: anywhere;
  user-select: text;
  font-size: 14px;
  line-height: 1.75;
  content-visibility: auto;
  contain-intrinsic-size: auto 120px;
}
.from-user { background: color-mix(in srgb, var(--accent) 4%, transparent); }
header, h3 { display: flex; align-items: center; gap: 6px; font-size: var(--text-xs); }
header { margin-bottom: 6px; }
h3 { margin: 0; font-weight: 650; }
.from-user h3 { color: var(--text-brand); }
time { color: var(--text-muted); font-variant-numeric: tabular-nums; }
header button:first-of-type { margin-inline-start: auto; }
.raw { white-space: pre-wrap; font: 13px/1.7 var(--font-mono); }
details { margin-top: 10px; color: var(--text-secondary); font-size: var(--text-xs); }
summary { cursor: pointer; }
.prose :deep(*) { margin: 0; }
.prose :deep(> * + *), .prose :deep(li > p + p) { margin-top: .72em; }
.prose :deep(:is(h1,h2,h3,h4,h5,h6)) { font-size: 1.05em; font-weight: 650; line-height: 1.5; }
.prose :deep(:is(h1,h2)) { font-size: 1.16em; }
.prose :deep(:is(ul, ol)) { padding-inline-start: 1.65em; }
.prose :deep(li + li) { margin-top: .25em; }
.prose :deep(li::marker) { color: var(--text-brand); }
.prose :deep(blockquote) { border-inline-start: 3px solid var(--accent-light); padding-inline-start: 12px; color: var(--text-secondary); }
.prose :deep(hr) { border: 0; border-top: 1px solid var(--border); }
.prose :deep(code) { font: .93em/1.6 var(--font-mono); background: var(--fill); padding: 2px 4px; border-radius: 4px; }
.prose :deep(figure) { border: 1px solid var(--code-bd); border-radius: 8px; overflow: hidden; background: var(--code-bg); }
.prose :deep(figcaption) { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 4px 12px; border-bottom: 1px solid var(--code-bd); color: var(--text-secondary); font: var(--text-xs)/1.5 var(--font-mono); }
.prose :deep(button) { background: none; color: var(--text-secondary); white-space: nowrap; border: none; font: var(--text-xs)/1.5 var(--font-ui); padding: 4px 0; cursor: pointer; }
.prose :deep(button:hover) { color: var(--text-brand); }
.prose :deep(pre) { max-width: 100%; overflow-x: auto; font: 13px/1.65 var(--font-mono); padding: 10px 12px; background: var(--code-bg); color: var(--code-fg); tab-size: 4; }
.prose :deep(pre code) { padding: 0; background: transparent; font: inherit; }
.prose :deep(table) { display: block; overflow-x: auto; border-collapse: collapse; font-size: var(--text-sm); }
.prose :deep(:is(th,td)) { padding: 5px 10px; border: 1px solid var(--border); text-align: start; overflow-wrap: normal; }
.prose :deep(th) { background: var(--sunken); }
@media (max-width: 760px) {
  .agy-message { padding: 12px 14px 16px; }
  header button { width: 32px; height: 32px; }
}
</style>
