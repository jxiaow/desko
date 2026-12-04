<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import type { CodexRecycledAccount, CodexTrashedSessionRecord } from '../../services/api/codex'
import { errText } from '../../services/api/backup'
import {
  deleteRecycledAccount,
  deleteTrashedSession,
  emptyRecycledAccounts,
  emptySessionTrash,
  loadRecycled,
  loadTrash,
  recycledAccounts,
  recycledBusy,
  recycledError,
  recycledLoaded,
  restoreRecycledAccount,
  restoreTrashedSession,
  trashBusy,
  trashError,
  trashLoaded,
  trashSessions,
} from '../../services/codexState'
import { useConfirmStore } from '../../stores/confirm'
import { useToastStore } from '../../stores/toast'
import AppIcon from '../shared/AppIcon.vue'
import { usePageAutoRefresh } from '../../composables/usePageAutoRefresh'

const toastStore = useToastStore()
const confirmStore = useConfirmStore()
let active = true
onUnmounted(() => { active = false })

const busyId = ref('')

async function run(id: string, fn: () => Promise<string>) {
  if (!active || busyId.value) return
  busyId.value = id
  try {
    const message = await fn()
    if (active) toastStore.showToast(message)
  } catch (e) {
    if (active) toastStore.showToast(errText(e), 'error')
  } finally {
    busyId.value = ''
  }
}

const scanning = computed(() => !rows.value && (
  (trashBusy.value && !trashLoaded.value) || (recycledBusy.value && !recycledLoaded.value)
))
const rows = computed(() => trashSessions.value.length + recycledAccounts.value.length)
/** 两次扫描各说各的失败，一行了断：有清单就不抢戏，全空才占位 */
const errorText = computed(() => [recycledError.value, trashError.value].filter(Boolean).join('；'))
const failed = computed(() => !rows.value && !!errorText.value)

async function reloadBoth(): Promise<void> {
  await Promise.all([loadRecycled(), loadTrash()])
}
usePageAutoRefresh(reloadBoth, () => trashBusy.value || recycledBusy.value || !!busyId.value, { immediate: true })

/** 后端没标题时把整条 UUID 原样填进 title，这里与「会话」档同一读法收成短 ID */
function labelOf(s: CodexTrashedSessionRecord): string {
  const t = s.title.trim()
  return !t || t === s.sessionId ? `${s.sessionId.slice(0, 8)}…` : t
}

function askRestore(s: CodexTrashedSessionRecord) {
  confirmStore.showConfirm(
    '恢复会话',
    `恢复会话「${labelOf(s)}」？运行中的 Codex 需重启后显示。`,
    () => {
      void run(s.sessionId, () => restoreTrashedSession(s.sessionId))
    },
  )
}

function askDelete(s: CodexTrashedSessionRecord) {
  confirmStore.showConfirm(
    '彻底删除',
    `永久删除会话「${labelOf(s)}」？删除后无法恢复。`,
    () => {
      void run(s.sessionId, () => deleteTrashedSession(s.sessionId))
    },
  )
}

function askEmptyTrash() {
  const n = trashSessions.value.length
  confirmStore.showConfirm(
    '清空已删除会话',
    `永久删除回收站中的 ${n} 条会话？删除后无法恢复。`,
    () => {
      void run('sessions', emptySessionTrash)
    },
  )
}

/** 账号留底那一行先摆名字，没名字才退回邮箱 */
function accLabel(r: CodexRecycledAccount): string {
  return r.account_name?.trim() || r.email
}

function askRestoreAccount(r: CodexRecycledAccount) {
  confirmStore.showConfirm(
    '恢复账号',
    `将「${accLabel(r)}」恢复到账号列表？当前 Codex 登录不受影响。`,
    () => {
      void run(r.id, () => restoreRecycledAccount(r.id))
    },
  )
}

function askDeleteAccount(r: CodexRecycledAccount) {
  confirmStore.showConfirm(
    '彻底删除',
    `永久删除账号「${accLabel(r)}」？删除后无法恢复。`,
    () => {
      void run(r.id, () => deleteRecycledAccount(r.id))
    },
  )
}

function askEmptyRecycled() {
  const n = recycledAccounts.value.length
  confirmStore.showConfirm(
    '清空已删除账号',
    `永久删除回收站中的 ${n} 个账号？删除后无法恢复。`,
    () => {
      void run('accounts', emptyRecycledAccounts)
    },
  )
}

const pad = (n: number) => String(n).padStart(2, '0')

function whenText(sec: number | null | undefined): string {
  if (!sec) return '删除时间未知'
  const d = new Date(sec * 1000)
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}

function sizeText(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const kb = bytes / 1024
  if (kb < 1024) return `${kb < 10 ? kb.toFixed(1) : Math.round(kb)} KB`
  const mb = kb / 1024
  if (mb < 1024) return `${mb < 10 ? mb.toFixed(1) : Math.round(mb)} MB`
  return `${(mb / 1024).toFixed(1)} GB`
}

/** 目录末段当项目名，与「会话」档的分组标题同一个口径 */
function projectName(s: CodexTrashedSessionRecord): string {
  const seg = s.cwd.replace(/[\\/]+$/, '').split(/[\\/]/).filter(Boolean)
  return seg.length ? seg[seg.length - 1] : '工作目录未知'
}

type TrashFilter = 'all' | 'accounts' | 'sessions'
const filter = ref<TrashFilter>('all')

watch([() => recycledAccounts.value.length, () => trashSessions.value.length], ([accLen, sessLen]) => {
  if (filter.value === 'accounts' && !accLen) filter.value = 'all'
  if (filter.value === 'sessions' && !sessLen) filter.value = 'all'
})

const showAccounts = computed(() => recycledAccounts.value.length > 0 && (filter.value === 'all' || filter.value === 'accounts'))
const showSessions = computed(() => trashSessions.value.length > 0 && (filter.value === 'all' || filter.value === 'sessions'))
const visibleRows = computed(() => [
  ...(showAccounts.value ? recycledAccounts.value.map(record => ({
    kind: 'account' as const, record, key: `account:${record.id}`, deletedAt: record.deleted_at ?? 0,
  })) : []),
  ...(showSessions.value ? trashSessions.value.map(record => ({
    kind: 'session' as const, record, key: `session:${record.sessionId}`, deletedAt: record.deletedAt ?? 0,
  })) : []),
].sort((a, b) => b.deletedAt - a.deletedAt))
</script>

<template>
  <div class="thr-view" :aria-busy="trashBusy || recycledBusy">
    <div v-if="scanning" class="thr-list" aria-hidden="true">
      <div class="thr-sk" v-for="n in 3" :key="n">
        <div class="thr-sk-main">
          <span class="skeleton-line w40"></span>
          <span class="skeleton-line w24"></span>
        </div>
        <span class="skeleton-block"></span>
      </div>
    </div>

    <div v-else-if="failed" class="empty-state module-empty-state">
      <div class="empty-icon"><AppIcon name="alert" :size="24" /></div>
      <div class="empty-title">读不到回收站清单</div>
      <div class="empty-desc" :title="errorText">{{ errorText }}</div>
      <button class="action-btn primary" type="button" @click="reloadBoth">重试</button>
    </div>

    <div v-else-if="!rows" class="empty-state module-empty-state">
      <div class="empty-icon"><AppIcon name="trash" :size="24" /></div>
      <div class="empty-title">回收站是空的</div>
      <div class="empty-desc">已删除的账号和会话会显示在这里，可恢复或彻底删除。</div>
    </div>

    <template v-else>
      <div class="thr-toolbar">
        <div class="thr-tabs seg" role="tablist" aria-label="回收站分类">
          <button
            type="button"
            role="tab"
            class="thr-tab"
            :class="{ active: filter === 'all' }"
            :aria-selected="filter === 'all'"
            @click="filter = 'all'"
          >
            全部 <span class="thr-tab-count">{{ rows }}</span>
          </button>
          <button
            :disabled="!recycledAccounts.length"
            type="button"
            role="tab"
            class="thr-tab"
            :class="{ active: filter === 'accounts' }"
            :aria-selected="filter === 'accounts'"
            @click="filter = 'accounts'"
          >
            账号 <span class="thr-tab-count">{{ recycledAccounts.length }}</span>
          </button>
          <button
            :disabled="!trashSessions.length"
            type="button"
            role="tab"
            class="thr-tab"
            :class="{ active: filter === 'sessions' }"
            :aria-selected="filter === 'sessions'"
            @click="filter = 'sessions'"
          >
            会话 <span class="thr-tab-count">{{ trashSessions.length }}</span>
          </button>
        </div>
        <div class="thr-clear-actions">
          <button v-if="showAccounts" class="thr-empty-btn" type="button" :disabled="!!busyId"
            aria-label="清空已删除账号" @click="askEmptyRecycled">清空账号</button>
          <button v-if="showSessions" class="thr-empty-btn danger" type="button" :disabled="!!busyId"
            aria-label="清空已删除会话" @click="askEmptyTrash">清空会话</button>
        </div>
      </div>

      <div class="rcard thr-list">
        <template v-for="row in visibleRows" :key="row.key">
          <div v-if="row.kind === 'account'" class="thr-row" :data-rid="row.record.id">
            <div class="thr-main">
              <div class="thr-head">
                <span class="thr-title" :title="row.record.email">{{ accLabel(row.record) }}</span>
                <span class="badge chip off">账号 · {{ row.record.plan_type?.trim() || '档位未知' }}</span>
              </div>
              <div class="thr-meta">
                <span>{{ whenText(row.record.deleted_at) }} 删除</span>
                <template v-if="row.record.account_name?.trim()">
                  <span class="thr-dot" aria-hidden="true">·</span>
                  <span class="thr-sub" :title="row.record.account_id">{{ row.record.email }}</span>
                </template>
              </div>
            </div>
            <div class="thr-acts">
              <button class="action-btn" type="button" :disabled="!!busyId" @click="askRestoreAccount(row.record)">
                <AppIcon name="undo" :size="13" /><span>恢复</span>
              </button>
              <button class="thr-del-btn" type="button" title="彻底删除" :aria-label="`彻底删除账号 ${accLabel(row.record)}`"
                :disabled="!!busyId" @click="askDeleteAccount(row.record)">
                <AppIcon name="trash" :size="14" />
              </button>
            </div>
          </div>
          <div v-else class="thr-row" :data-sid="row.record.sessionId">
            <div class="thr-main">
              <div class="thr-head">
                <span class="thr-title" :title="row.record.title.trim() || row.record.sessionId">{{ labelOf(row.record) }}</span>
                <span class="badge chip off">会话 · {{ projectName(row.record) }}</span>
              </div>
              <div class="thr-meta">
                <span>{{ whenText(row.record.deletedAt) }} 删除</span>
                <span class="thr-dot" aria-hidden="true">·</span>
                <span class="mono-ish">{{ sizeText(row.record.sizeBytes) }}</span>
              </div>
            </div>
            <div class="thr-acts">
              <button class="action-btn" type="button" :disabled="!!busyId" @click="askRestore(row.record)">
                <AppIcon name="undo" :size="13" /><span>恢复</span>
              </button>
              <button
                class="thr-del-btn"
                type="button"
                title="彻底删除"
                :aria-label="`彻底删除会话 ${labelOf(row.record)}`"
                :disabled="!!busyId"
                @click="askDelete(row.record)"
              >
                <AppIcon name="trash" :size="14" />
              </button>
            </div>
          </div>
        </template>
      </div>
    </template>
  </div>
</template>

<style scoped>
.thr-view {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.thr-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}
.thr-tabs {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 3px;
  border-radius: 8px;
  background: var(--bg-sunken, var(--fill));
  border: 1px solid var(--border-subtle);
}
.thr-tab {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 22px;
  padding: 0 9px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 140ms ease, color 140ms ease;
}
.thr-tab:hover {
  color: var(--text);
}
.thr-tab.active {
  background: var(--bg-card);
  color: var(--text);
  box-shadow: var(--sidebar-active-shadow);
}
.thr-tab-count {
  font-size: 11px;
  font-variant-numeric: tabular-nums;
  color: var(--text-faint);
}
.thr-tab.active .thr-tab-count {
  color: var(--text-muted);
}
.thr-empty-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding: 0 10px;
  border: 1px solid transparent;
  border-radius: 7px;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-size: 13px;
  cursor: pointer;
  transition: color 140ms ease, background-color 140ms ease, border-color 140ms ease;
}
.thr-empty-btn:hover:not(:disabled) {
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  border-color: color-mix(in srgb, var(--danger) 22%, transparent);
}
.thr-empty-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.thr-list {
  background: var(--bg-card);
  border: 1px solid var(--border-card);
  border-radius: 10px;
  box-shadow: var(--rim);
  overflow: hidden;
}
.thr-clear-actions { display: flex; gap: 6px; margin-inline-start: auto; }
.thr-tab, .thr-empty-btn, .thr-head .chip { white-space: nowrap; flex-shrink: 0; }
.thr-tab:disabled { opacity: .55; cursor: default; }
.thr-empty-btn { height: 26px; border-color: var(--border); color: var(--text-2); }
.thr-empty-btn.danger { color: var(--danger); background: var(--danger-bg); }
.thr-row {
  display: flex;
  align-items: center;
  gap: 16px;
  min-height: 46px;
  padding: 7px 16px;
  transition: background-color 140ms ease;
}
.thr-row + .thr-row {
  border-top: 1px solid var(--border-subtle);
}
.thr-row:hover {
  background: var(--bg-hover, var(--hover));
}
.thr-main {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.thr-head {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.thr-title {
  min-width: 0;
  font-size: 14px;
  font-weight: 500;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.thr-meta {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}
.thr-dot {
  color: var(--text-faint);
}
.thr-sub {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-faint);
}
.thr-acts {
  display: flex;
  align-items: center;
  flex-shrink: 0;
  gap: 6px;
}
.thr-del-btn {
  display: inline-grid;
  place-items: center;
  width: 30px;
  height: 30px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: 7px;
  background: transparent;
  color: var(--text-faint);
  cursor: pointer;
  transition: color 140ms ease, background-color 140ms ease, border-color 140ms ease;
}
.thr-del-btn:hover:not(:disabled) {
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 10%, transparent);
  border-color: color-mix(in srgb, var(--danger) 24%, transparent);
}
.thr-del-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.thr-sk {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  min-height: 46px;
  padding: 7px 16px;
  animation: skeleton-pulse 1.5s ease-in-out infinite;
}
.thr-sk + .thr-sk {
  border-top: 1px solid var(--border-subtle);
}
.thr-sk-main {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.w24 {
  width: 24%;
}
.mono-ish {
  font-family: var(--font-ui);
  font-variant-numeric: tabular-nums;
  letter-spacing: normal;
}
@media (max-width: 600px) {
  .thr-row {
    flex-wrap: wrap;
    gap: 10px;
    padding: 12px 14px;
  }
  .thr-main {
    flex-basis: 100%;
  }
  .thr-acts {
    width: 100%;
    justify-content: flex-end;
  }
}
</style>
