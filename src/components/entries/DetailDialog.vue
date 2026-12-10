<script setup lang="ts">
import { computed, ref, watchPostEffect } from 'vue'
import type { Entry } from '../../types'
import EntryBrandTile from './EntryBrandTile.vue'
import { formatDate } from '../../utils/format'
import { joinEntryUrl } from '../../utils/urlPath'
import PopoverMenu from '../shared/PopoverMenu.vue'
import AppIcon from '../shared/AppIcon.vue'
import { useClipboard } from '../../composables/useClipboard'
import { useCopyFeedback } from '../../composables/useCopyFeedback'
import { useEscapeClose } from '../../composables/useEscapeClose'

const props = defineProps<{
  entry: Entry
  preview?: boolean
  visiblePasswords: Record<string, boolean>
  passwordCache: Record<string, { value: string; ts: number }>
}>()

const emit = defineEmits<{
  close: []
  edit: [entry: Entry]
  delete: [entry: Entry]
  duplicate: [entry: Entry]
  togglePassword: [id: string]
  openUrl: [url: string]
}>()

const { copyToClipboard, copyPassword } = useClipboard()
const { copied, showCopied } = useCopyFeedback()
const copyKey = (field: string) => `${props.entry.id}:${field}`
async function copyField(field: '网址' | '用户名' | '密码') {
  const key = copyKey(field)
  const value = field === '网址' ? props.entry.url : props.entry.username
  if (field === '密码' ? await copyPassword(props.entry.id) : value && await copyToClipboard(value)) {
    showCopied(key)
  }
}
const revealed = computed(() => !!props.visiblePasswords[props.entry.id])
const cachedPassword = computed(() => props.passwordCache[props.entry.id]?.value || '')
const pathHref = (path: string) => joinEntryUrl(props.entry.url, path)
async function copyPath(id: string, path: string) {
  const key = copyKey(`path:${id}`)
  if (await copyToClipboard(pathHref(path))) showCopied(key)
}

const moreAnchor = ref<HTMLElement | null>(null)
const detail = ref<HTMLElement | null>(null)
watchPostEffect(() => { if (!props.preview) detail.value?.focus({ preventScroll: true }) })
useEscapeClose(() => emit('close'), undefined, { afterTarget: true })
</script>

<template>
  <section ref="detail" class="detail-dialog entry-detail" tabindex="-1" :aria-label="`条目详情：${entry.name}`">
    <header class="entry-mobile-nav">
      <button class="detail-back" type="button" aria-label="返回收藏列表" @click="emit('close')">‹ 返回</button>
      <strong>收藏详情</strong>
      <button type="button" @click="emit('edit', entry)">编辑</button>
    </header>

    <div class="detail-body">
      <header class="entry-detail-head">
        <EntryBrandTile :entry="entry" />
        <div class="entry-detail-head-text">
          <h2>{{ entry.name }}</h2>
          <div class="detail-meta">{{ entry.category || '未分类' }} · 添加于 {{ formatDate(entry.created_at) }}</div>
        </div>
        <div class="detail-actions">
          <button class="btn-secondary detail-edit" type="button" @click="emit('edit', entry)">编辑</button>
          <button class="btn-secondary entry-more" type="button" aria-label="更多操作" aria-haspopup="menu" :aria-expanded="!!moreAnchor"
            @click="moreAnchor = moreAnchor ? null : $event.currentTarget as HTMLElement">···</button>
        </div>
      </header>

      <div class="panel detail-fields">
        <div class="detail-row">
          <span class="detail-key">网址</span>
          <button v-if="entry.url" class="detail-val detail-link" type="button" :title="entry.url" @click="emit('openUrl', entry.url)">{{ entry.url }}</button>
          <span v-else class="detail-val detail-empty">未填写</span>
          <div v-if="entry.url" class="detail-actions">
            <button class="mini open-url" type="button" @click="emit('openUrl', entry.url)">打开 ↗</button>
            <button class="mini" type="button" title="复制网址" :class="{ 'copy-confirmed': copied === copyKey('网址') }" @click="copyField('网址')">
              {{ copied === copyKey('网址') ? '✓ 已复制' : '复制' }}
            </button>
          </div>
        </div>

        <div v-if="entry.username" class="detail-row">
          <span class="detail-key">用户名</span>
          <span class="detail-val">{{ entry.username }}</span>
          <div class="detail-actions">
            <button class="mini" type="button" title="复制用户名" :class="{ 'copy-confirmed': copied === copyKey('用户名') }" @click="copyField('用户名')">
              {{ copied === copyKey('用户名') ? '✓ 已复制' : '复制' }}
            </button>
          </div>
        </div>

        <div v-if="cachedPassword" class="detail-row">
          <span class="detail-key">登录密码</span>
          <span class="detail-val detail-pwd" :class="{ masked: !revealed }">{{ revealed ? cachedPassword : '••••••••••••' }}</span>
          <div class="detail-actions">
            <button class="mini eye-button" type="button" :title="revealed ? '隐藏密码' : '显示密码'" :aria-label="revealed ? '隐藏密码' : '显示密码'"
              @click="emit('togglePassword', entry.id)">
              <AppIcon :name="revealed ? 'eyeOff' : 'eye'" :size="14" />
            </button>
            <button class="mini btn-primary" type="button" title="复制密码" :class="{ 'copy-confirmed': copied === copyKey('密码') }" @click="copyField('密码')">
              {{ copied === copyKey('密码') ? '✓ 已复制' : '复制密码' }}
            </button>
          </div>
        </div>
      </div>

      <section class="panel detail-fields detail-paths" aria-label="常用子路径">
        <header class="detail-paths-head">
          <span>常用子路径（{{ entry.paths?.length ?? 0 }}）</span>
          <button class="mini" type="button" @click="emit('edit', entry)">管理</button>
        </header>
        <div v-for="path in entry.paths" :key="path.id" class="entry-path-row detail-path-row">
          <div class="detail-path-text">
            <span v-if="path.label" class="detail-path-label">{{ path.label }}</span>
            <span class="detail-path-value">{{ path.path }}</span>
          </div>
          <div class="detail-actions">
            <button class="mini open-url detail-path" type="button" :aria-label="`打开 ${path.label || path.path}`"
              @click="emit('openUrl', pathHref(path.path))">打开 ↗</button>
            <button class="mini" type="button" :title="`复制 ${path.label || path.path}`"
              :class="{ 'copy-confirmed': copied === copyKey(`path:${path.id}`) }" @click="copyPath(path.id, path.path)">
              {{ copied === copyKey(`path:${path.id}`) ? '✓ 已复制' : '复制' }}
            </button>
          </div>
        </div>
        <p v-if="!entry.paths?.length" class="detail-path-empty">暂无子路径，点击「管理」添加常用直达路径。</p>
      </section>

      <div v-if="entry.notes" class="detail-notes"><span>备注：</span>{{ entry.notes }}</div>
      <button class="entry-more-mobile" type="button" aria-haspopup="menu" :aria-expanded="!!moreAnchor"
        @click="moreAnchor = moreAnchor ? null : $event.currentTarget as HTMLElement">更多操作</button>
      <PopoverMenu v-if="moreAnchor" :anchor="moreAnchor" :width="176" @close="moreAnchor = null">
        <button class="pop-item" type="button" @click="moreAnchor = null; emit('duplicate', entry)"><AppIcon name="copy" :size="13" />创建副本</button>
        <button class="pop-item danger" type="button" @click="moreAnchor = null; emit('delete', entry)"><AppIcon name="trash" :size="13" />删除条目</button>
      </PopoverMenu>
    </div>
  </section>
</template>

<style scoped>
.entry-detail { display: flex; flex-direction: column; flex: 1; min-height: 0; min-width: 0; }
.entry-detail:focus { outline: none; }
.detail-body { display: flex; flex-direction: column; gap: 16px; padding: 22px 28px; flex: 1; min-height: 0; overflow-y: auto; }
.detail-body > * { flex-shrink: 0; width: 100%; max-width: 780px; }
.entry-detail-head { display: flex; align-items: center; gap: 12px; padding-bottom: 14px; border-bottom: 1px solid var(--border); }
.entry-detail-head .brand-tile { width: 42px; height: 42px; font-size: var(--text-lg); }
.entry-detail-head-text { flex: 1; min-width: 0; overflow-wrap: anywhere; }
.entry-detail-head h2 { margin: 0; font-size: 16px; font-weight: 600; letter-spacing: -0.015em; line-height: 1.5; }
.detail-meta { margin-top: 2px; font-size: 12px; color: var(--text-3); }
.detail-actions { display: flex; flex: none; gap: 4px; align-items: center; white-space: nowrap; }
.entry-detail-head .detail-actions { gap: 6px; }
.entry-detail-head .btn-secondary { background: var(--surface); border: 1px solid var(--border); font-size: var(--text-xs); height: var(--workspace-button-height, 28px); min-height: var(--workspace-button-height, 28px); padding-inline: 10px; border-radius: var(--radius-sm); }
.entry-detail-head .entry-more { padding-inline: 8px; }
.entry-more-mobile { display: none; }
.detail-fields { border: 1px solid var(--border); border-radius: 10px; background: var(--surface); box-shadow: var(--rim); }
.detail-row {
  display: grid; grid-template-columns: 86px minmax(0, 1fr) auto;
  align-items: center; gap: 12px; min-height: 46px; padding: 7px 16px;
  border-bottom: 1px solid var(--border);
}
.detail-fields > :last-child { border-bottom: 0; }
.detail-key, .detail-val { font-size: 13px; }
.detail-key { color: var(--text-secondary); }
.detail-val { font-family: var(--font-mono); overflow-wrap: anywhere; }
.detail-pwd.masked { letter-spacing: 0.14em; }
.detail-empty { color: var(--text-muted); }
.detail-link, .detail-fields .open-url { color: var(--accent); }
.detail-fields .detail-link { white-space: normal; padding: 0; border: 0; background: transparent; text-align: left; cursor: pointer; }
.detail-link:hover { text-decoration: underline; }
.detail-fields .mini {
  min-height: 24px; height: 24px; padding-inline: 10px; border-radius: var(--radius-sm); white-space: nowrap;
  background: var(--surface); border: 1px solid var(--border); font-size: var(--text-xs);
}
.detail-fields .mini:hover { border-color: var(--border-hi); }
.detail-fields .eye-button { padding-inline: 6px; }
.detail-fields .btn-primary { border-color: transparent; background: var(--btn-primary-bg); color: var(--btn-primary-text); }
.detail-fields .mini.copy-confirmed { color: var(--success); background: var(--success-soft); }
.detail-paths-head, .detail-path-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 38px; padding: 6px 14px; }
.detail-paths-head { padding-block: 9px; color: var(--text-secondary); font-size: var(--text-label); font-weight: 500; }
.detail-path-row { padding-inline: 16px; }
.detail-path-row, .detail-path-empty { border-top: 1px solid var(--border); }
.detail-path-text { display: flex; flex-wrap: wrap; align-items: baseline; gap: 0 8px; min-width: 0; overflow-wrap: anywhere; }
.detail-path-label { font-size: 13px; font-weight: 500; }
.detail-path-value { font: var(--text-xs) var(--font-mono); color: var(--text-3); }
.detail-path-empty { margin: 0; padding: 12px 14px; font-size: var(--text-description); color: var(--text-muted); }
.detail-notes { padding: 2px 4px; color: var(--text-secondary); font-size: var(--text-description); white-space: pre-wrap; overflow-wrap: anywhere; }
.detail-notes span { color: var(--text-3); margin-inline-end: 6px; }

@media (max-width: 760px) {
  .detail-body { padding: 14px; }
  .entry-detail-head .detail-actions { display: none; }
  .entry-more-mobile {
    display: inline-flex; align-items: center; align-self: flex-start;
    min-height: 32px; padding: 0 4px; background: none; border: 0;
    color: var(--text-secondary); font: inherit; cursor: pointer;
  }
  .detail-row { display: flex; flex-direction: column; align-items: stretch; gap: 6px; padding: 12px 14px; }
  .detail-fields .mini { height: 24px; min-height: 24px; }
}
</style>
