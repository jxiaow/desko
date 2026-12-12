<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch, watchEffect } from 'vue'
import { open as dialogOpen } from '@tauri-apps/plugin-dialog'
import { matchesFields, searchTerms } from '../../utils/search'
import { isPageShortcutBlocked } from '../../utils/pageShortcuts'
import { mfaApi, type MfaCode } from '../../services/api/mfa'
import { avatarHue } from '../../utils/avatar'
import { errText } from '../../services/api/backup'
import { useToastStore } from '../../stores/toast'
import { useConfirmStore } from '../../stores/confirm'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { usePageActive } from '../../composables/usePageActive'
import { useWorkspaceLayout, workspaceToolbarTarget } from '../layout/workspaceLayout'
import EmptyIllustration from '../shared/EmptyIllustration.vue'
import AppIcon from '../shared/AppIcon.vue'
import { usePageHeadStore } from '../../stores/pageHead'
import { isWebRuntime } from '../../services/runtime'
import { useClipboard } from '../../composables/useClipboard'

const toastStore = useToastStore()
const { copyToClipboard } = useClipboard()
const pageActive = usePageActive()
const workspaceLayout = useWorkspaceLayout()
const confirmStore = useConfirmStore()
const webRuntime = isWebRuntime()

const codes = ref<MfaCode[]>([])
const loading = ref(true)
const loadFailed = ref(false)
const search = ref('')
const searchInput = ref<HTMLInputElement | null>(null)
const addButton = ref<HTMLButtonElement | null>(null)
const emptyAddButton = ref<HTMLButtonElement | null>(null)
const filteredCodes = computed(() => {
  const terms = searchTerms(search.value)
  if (!terms.length) return codes.value
  return codes.value.filter(({ issuer, label }) => matchesFields(terms, issuer, label))
})

function focusSearch(event: KeyboardEvent) {
  if (!pageActive.value || isPageShortcutBlocked(event) || event.altKey || event.shiftKey) return
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k' && searchInput.value) {
    event.preventDefault()
    searchInput.value.focus()
    searchInput.value.select()
  }
}

const clearSearch = () => {
  search.value = ''
  searchInput.value?.focus()
}

let timer: number | undefined
let refreshing = false
let generation = 0
let retryAt = 0
const seconds = () => Math.floor(Date.now() / 1000)
let lastTick = seconds()

/** 只在成功写入剪贴板后显示卡片回执。 */
const copiedId = ref<string | null>(null)
let copiedTimer: number | undefined
/** 本次刷新里码值变了的卡：换码闪光（只在数字真换新时走，不是入场动画） */
const flashedIds = ref<Set<string>>(new Set())
let flashTimer: number | undefined

async function refresh() {
  // 增删后的主动刷新优先于之前的轮询。
  const current = ++generation
  const started = seconds()
  refreshing = true
  // 首载（loading 仍为 true）不闪光：那批「变化」只是卡片第一次出现
  const prev = new Map(codes.value.map((c) => [c.id, c.code]))
  const firstLoad = loading.value
  try {
    const rows = await mfaApi.codes()
    if (current !== generation) return
    lastTick = started
    codes.value = rows
    updateRemaining()
    retryAt = 0
    loadFailed.value = false
    if (!firstLoad) {
      const changed = new Set(
        codes.value.filter((c) => prev.get(c.id) !== c.code).map((c) => c.id),
      )
      if (changed.size) {
        flashedIds.value = changed
        if (flashTimer) window.clearTimeout(flashTimer)
        flashTimer = window.setTimeout(() => { flashedIds.value = new Set() }, 600)
      }
    }
  } catch (e) {
    if (current !== generation) return
    if (!loadFailed.value) toastStore.showToast(errText(e), 'error')
    loadFailed.value = true
    retryAt = seconds() + 5
  } finally {
    if (current === generation) {
      refreshing = false
      loading.value = false
    }
  }
}

// 后台标签页与睡眠会跳过定时器。用经过的实际秒数校正，时钟回拨则重新取码。
function updateRemaining() {
  const now = seconds()
  const elapsed = now - lastTick
  lastTick = now
  if (!elapsed) return
  for (const c of codes.value) {
    c.remaining = elapsed < 0 ? 0 : Math.max(0, c.remaining - elapsed)
  }
  if (elapsed < 0) retryAt = 0
}

function tick() {
  if (!pageActive.value || document.hidden) return
  updateRemaining()
  if (!refreshing && lastTick >= retryAt && codes.value.some(c => !c.remaining)) void refresh()
}

onMounted(() => {
  void refresh()
  timer = window.setInterval(tick, 1000)
  document.addEventListener('visibilitychange', tick)
  window.addEventListener('keydown', focusSearch)
})

watch(pageActive, visible => {
  if (visible) {
    updateRemaining()
    void refresh()
  }
})

onUnmounted(() => {
  generation++
  document.removeEventListener('visibilitychange', tick)
  window.removeEventListener('keydown', focusSearch)
  if (timer !== undefined) window.clearInterval(timer)
  if (copiedTimer) window.clearTimeout(copiedTimer)
  if (flashTimer) window.clearTimeout(flashTimer)
})

/* 6 位按 3+3、8 位按 4+4 分组，读和抄都不容易错 */
const grouped = (c: MfaCode) => {
  const half = c.digits === 8 ? 4 : 3
  return c.digits > half ? `${c.code.slice(0, half)} ${c.code.slice(half)}` : c.code
}

const brandColors = new Map([
  ['github', '#24292f'],
  ['cloudflare', '#ea580c'],
  ['aws console', '#d97706'],
])
const brandColor = (identity: string) => brandColors.get(identity.trim().toLowerCase()) ?? avatarHue(identity)

const progress = (c: MfaCode) => Math.min(100, Math.max(0, c.remaining) / Math.max(1, c.period) * 100)

const copyCode = async (c: MfaCode) => {
  tick()
  if (!c.remaining || !pageActive.value) return
  if (!await copyToClipboard(c.code, '验证码')) return
  copiedId.value = c.id
  if (copiedTimer) window.clearTimeout(copiedTimer)
  copiedTimer = window.setTimeout(() => { copiedId.value = null }, 1400)
}

const confirmDelete = (c: MfaCode) => {
  confirmStore.showConfirm('删除验证码', `「${c.issuer || c.label}」的密钥将一并丢失，站点侧需重新绑定。`, async () => {
    try {
      await mfaApi.remove(c.id)
      await refresh()
      toastStore.showToast('已删除')
    } catch (e) {
      toastStore.showToast(errText(e), 'error')
    }
  }, '删除')
}

/* ---------- 添加弹窗 ---------- */

const showAddDialog = ref(false)
const addTab = ref<'uri' | 'manual'>('uri')
const uriInput = ref('')
const manualForm = ref({ issuer: '', label: '', secret: '' })
const busy = ref(false)

const openAdd = (event: MouseEvent) => {
  if (event.currentTarget instanceof HTMLElement) event.currentTarget.focus()
  addTab.value = 'uri'
  uriInput.value = ''
  manualForm.value = { issuer: '', label: '', secret: '' }
  showAddDialog.value = true
}

const closeAdd = () => {
  if (busy.value) return
  showAddDialog.value = false
}

useEscapeClose(closeAdd, () => showAddDialog.value)
const addDialog = ref<HTMLElement | null>(null)
const { trapFocus } = useDialogFocus(addDialog, { when: () => showAddDialog.value, initialFocus: '.uri-box, #mfa-issuer' })

const switchTabFromKeyboard = async (event: KeyboardEvent) => {
  if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key) || busy.value) return
  event.preventDefault()
  if (event.key === 'Home') addTab.value = 'uri'
  else if (event.key === 'End') addTab.value = 'manual'
  else addTab.value = addTab.value === 'uri' ? 'manual' : 'uri'
  await nextTick()
  addDialog.value?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]')?.focus()
}

const submitAdd = async () => {
  if (busy.value) return
  busy.value = true
  try {
    if (addTab.value === 'uri') {
      await mfaApi.addUri(uriInput.value.trim())
    } else {
      await mfaApi.addManual(
        manualForm.value.label.trim(),
        manualForm.value.secret,
        manualForm.value.issuer.trim() || undefined,
      )
    }
    showAddDialog.value = false
    const emptyTrigger = emptyAddButton.value
    await refresh()
    // 首条验证码保存后，原来的空态按钮随空态卸载。
    if (emptyTrigger && pageActive.value && document.activeElement === document.body) addButton.value?.focus()
    toastStore.showToast('已添加')
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  } finally {
    busy.value = false
  }
}

/* ---------- 二维码识别（前端 jsQR，后端只帮忙读文件） ---------- */
const imageInput = ref<HTMLInputElement | null>(null)

const imageDataFromBlob = async (blob: Blob): Promise<ImageData> => {
  const bmp = await createImageBitmap(blob)
  try {
    const canvas = document.createElement('canvas')
    // 限制大幅截图的 RGBA 像素缓冲与识别开销。
    const scale = Math.min(1, 2560 / Math.max(bmp.width, bmp.height))
    canvas.width = Math.max(1, Math.round(bmp.width * scale))
    canvas.height = Math.max(1, Math.round(bmp.height * scale))
    const ctx = canvas.getContext('2d', { willReadFrequently: true })
    if (!ctx) throw new Error('无法创建画布')
    ctx.drawImage(bmp, 0, 0, canvas.width, canvas.height)
    return ctx.getImageData(0, 0, canvas.width, canvas.height)
  } finally {
    bmp.close()
  }
}

const base64ToBlob = (b64: string): Blob => {
  const bytes = Uint8Array.from(atob(b64), (ch) => ch.charCodeAt(0))
  return new Blob([bytes])
}

const applyScan = (data: string | null) => {
  if (data && data.startsWith('otpauth://')) {
    addTab.value = 'uri'
    uriInput.value = data
    toastStore.showToast('二维码已识别，确认后添加')
  } else {
    toastStore.showToast('图片里没有识别到验证码二维码', 'error')
  }
}

const scanFromImageFile = async () => {
  if (webRuntime) {
    imageInput.value?.click()
    return
  }
  try {
    const selected = await dialogOpen({
      multiple: false,
      directory: false,
      filters: [{ name: '二维码图片', extensions: ['png', 'jpg', 'jpeg', 'webp', 'bmp'] }],
    })
    if (!selected || typeof selected !== 'string') return
    const b64 = await mfaApi.readImage(selected)
    await scanImage(base64ToBlob(b64))
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  }
}

const onWebImageSelected = async (event: Event) => {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  input.value = ''
  if (!file) return
  try {
    await scanImage(file)
  } catch {
    toastStore.showToast('图片解析失败', 'error')
  }
}

async function scanImage(blob: Blob) {
  if (blob.size > 15 * 1024 * 1024) {
    toastStore.showToast('二维码图片不能超过 15 MB', 'error')
    return
  }
  const [{ default: jsQR }, img] = await Promise.all([import('jsqr'), imageDataFromBlob(blob)])
  if (showAddDialog.value && pageActive.value) applyScan(jsQR(img.data, img.width, img.height)?.data ?? null)
}

/* 截图直接 Ctrl+V 贴进弹窗也能识别，省一次存盘再选文件 */
const onPaste = async (e: ClipboardEvent) => {
  if (busy.value) return
  const items = e.clipboardData?.items
  if (!items) return
  for (const item of items) {
    if (item.type.startsWith('image/')) {
      const file = item.getAsFile()
      if (!file) continue
      e.preventDefault()
      try {
        await scanImage(file)
      } catch {
        toastStore.showToast('图片解析失败', 'error')
      }
      return
    }
  }
  const text = e.clipboardData?.getData('text') ?? ''
  if (text.trim().startsWith('otpauth://') && addTab.value === 'uri') {
    e.preventDefault()
    uriInput.value = text.trim()
  }
}

const pageHead = usePageHeadStore()
const tokenCount = computed(() => `${codes.value.length} 个令牌`)
watchEffect(() => {
  if (pageActive.value) pageHead.setHead('验证码', loading.value || (loadFailed.value && !codes.value.length) ? '' : tokenCount.value)
})
</script>

<template>
  <div class="mfa-module">
    <Teleport v-if="pageActive" :to="workspaceToolbarTarget" :disabled="!workspaceLayout" defer>
      <div class="mfa-stage-actions" :class="{ 'stage-bar': !workspaceLayout }">
        <div v-if="!workspaceLayout" class="mfa-stage-identity">
          <h1 class="stage-title">验证码</h1>
          <span v-if="!loading && (!loadFailed || codes.length)">{{ tokenCount }}</span>
        </div>
        <div class="mfa-controls">
          <label class="search-wrap">
            <AppIcon name="search" :size="13" />
            <input ref="searchInput" v-model="search" type="search" aria-label="按服务名或账号搜索" placeholder="搜索服务名或账号" />
          </label>
          <button ref="addButton" class="btn btn-primary" type="button" @click="openAdd">
            <AppIcon name="plus" :size="13" /> 添加验证码
          </button>
        </div>
      </div>
    </Teleport>

    <div class="scroll-body mfa-scroll" :aria-busy="loading">
      <div v-if="loading" class="mfa-loading" role="status" aria-label="正在加载验证码">
        <span class="skel"></span>
        <span class="skel"></span>
        <span class="skel"></span>
        <span class="skel"></span>
      </div>

      <div v-else-if="filteredCodes.length" class="mfa-grid">
        <div
          v-for="c in filteredCodes"
          :key="c.id"
          class="mfa-card mfa-token"
          :class="{ expiring: c.remaining < 10, flash: flashedIds.has(c.id) }"
        >
          <button class="card-copy-target" type="button" :disabled="!c.remaining" :aria-label="`复制 ${c.issuer || c.label} 的验证码`" @click="copyCode(c)"></button>
          <div class="card-top">
            <div class="card-identity">
              <span class="dot mfa-tile" :style="{ backgroundColor: brandColor(c.issuer || c.label) }" aria-hidden="true"></span>
              <div class="card-issuer" :title="c.issuer || c.label">{{ c.issuer || c.label }}</div>
              <div v-if="c.issuer && c.label" class="card-label" :title="c.label">{{ c.label }}</div>
            </div>
            <span class="timer-text" :aria-label="`剩余 ${Math.max(c.remaining, 0)} 秒`">{{ Math.max(c.remaining, 0) }}s</span>
            <button class="card-del" type="button" title="删除" :aria-label="`删除 ${c.issuer || c.label} 的验证码`" @click="confirmDelete(c)">
              <AppIcon name="trash" :size="14" />
            </button>
          </div>
          <div class="card-code">{{ c.remaining ? grouped(c) : '··· ···' }}</div>
          <div class="card-copy" :class="{ copied: copiedId === c.id }" aria-live="polite">
            <template v-if="!c.remaining">{{ loadFailed ? '刷新失败，稍后重试' : '正在刷新' }}</template>
            <template v-else-if="copiedId === c.id"><AppIcon name="check" :size="13" /> 已复制</template>
            <template v-else><AppIcon name="copy" :size="13" />点击复制</template>
          </div>
          <div class="mfa-progress" aria-hidden="true">
            <div class="mfa-progress-fill" :style="{ width: `${progress(c)}%` }"></div>
          </div>
        </div>
      </div>

      <div v-else class="state-box" :class="{ 'mfa-empty-state': !codes.length && !loadFailed }">
        <div v-if="codes.length" class="state-inner">
          <h2>没有匹配的验证码</h2>
          <p>尝试更换关键词或清除当前筛选。</p>
          <button class="btn btn-ghost" type="button" @click="clearSearch">清除筛选</button>
        </div>
        <div v-else-if="loadFailed" class="state-inner">
          <h2 class="state-error">读取验证码失败</h2>
          <p>本地服务暂不可用或权限受限，请稍后重试。</p>
          <button class="btn btn-primary" type="button" @click="refresh">重试</button>
        </div>
        <div v-else class="state-inner">
          <EmptyIllustration icon="shield" />
          <h2>还没有验证码</h2>
          <p>扫描二维码或输入密钥，添加第一个账号。</p>
          <button ref="emptyAddButton" class="btn btn-primary" type="button" @click="openAdd">
            <AppIcon name="plus" :size="13" /> 添加第一条
          </button>
        </div>
      </div>
    </div>

    <Transition name="dialog">
      <div v-if="showAddDialog" class="dialog-overlay mfa-overlay" @mousedown.self.prevent @click.self="closeAdd">
        <div ref="addDialog" class="modal mfa-add-dialog" role="dialog" aria-modal="true" aria-labelledby="mfa-dialog-title" :aria-busy="busy" tabindex="-1" @keydown.tab="trapFocus" @paste="onPaste">
          <div class="modal-head">
            <h3 id="mfa-dialog-title">添加验证码</h3>
            <button class="dialog-close modal-close" type="button" :disabled="busy" @click="closeAdd" title="关闭">
              <AppIcon name="x" :size="16" />
            </button>
          </div>
          <div class="modal-tabs" role="tablist" aria-label="添加方式" @keydown="switchTabFromKeyboard">
            <button id="mfa-uri-tab" class="modal-tab" :class="{ active: addTab === 'uri' }" type="button" role="tab" :aria-selected="addTab === 'uri'" :tabindex="addTab === 'uri' ? 0 : -1" aria-controls="mfa-uri-panel" :disabled="busy" @click="addTab = 'uri'">粘贴 otpauth URI</button>
            <button id="mfa-manual-tab" class="modal-tab" :class="{ active: addTab === 'manual' }" type="button" role="tab" :aria-selected="addTab === 'manual'" :tabindex="addTab === 'manual' ? 0 : -1" aria-controls="mfa-manual-panel" :disabled="busy" @click="addTab = 'manual'">手动输入密钥</button>
          </div>

          <div v-show="addTab === 'uri'" id="mfa-uri-panel" class="modal-body" role="tabpanel" aria-labelledby="mfa-uri-tab">
            <div>
              <label class="field-lbl" for="mfa-uri">粘贴 otpauth:// 链接或直接 Ctrl+V 粘贴二维码图片</label>
              <textarea id="mfa-uri" v-model="uriInput" class="input uri-box" placeholder="otpauth://totp/GitHub:alice?secret=..." :readonly="busy" spellcheck="false"></textarea>
            </div>
            <div>
              <input v-if="webRuntime" ref="imageInput" type="file" accept=".png,.jpg,.jpeg,.webp,.bmp,image/png,image/jpeg,image/webp,image/bmp" hidden aria-label="选择二维码图片" @change="onWebImageSelected" />
              <button class="btn btn-ghost" type="button" :disabled="busy" @click="scanFromImageFile">识别二维码图片</button>
            </div>
          </div>

          <div v-show="addTab === 'manual'" id="mfa-manual-panel" class="modal-body" role="tabpanel" aria-labelledby="mfa-manual-tab">
            <div class="manual-fields">
              <div>
                <label class="field-lbl" for="mfa-issuer">服务名称</label>
                <input id="mfa-issuer" v-model="manualForm.issuer" class="input" placeholder="如：GitHub" :readonly="busy" />
              </div>
              <div>
                <label class="field-lbl" for="mfa-account">账号标签</label>
                <input id="mfa-account" v-model="manualForm.label" class="input" placeholder="如：alice@example.com" :readonly="busy" />
              </div>
            </div>
            <div>
              <label class="field-lbl" for="mfa-secret">Base32 密钥 *</label>
              <input id="mfa-secret" v-model="manualForm.secret" class="input secret-input" placeholder="JBSWY3DPEHPK3PXP" :readonly="busy" spellcheck="false" />
            </div>
          </div>

          <div class="modal-foot">
            <button class="btn btn-ghost" type="button" :disabled="busy" @click="closeAdd">取消</button>
            <button class="btn btn-primary" type="button" :disabled="busy" @click="submitAdd">添加</button>
          </div>
        </div>
      </div>
    </Transition>
  </div>
</template>

<style scoped>
:global(.workspace-head:has(.mfa-stage-actions)) { padding-inline: 18px; }
.mfa-module { display: flex; flex: 1; flex-direction: column; min-width: 0; min-height: 0; }
.mfa-stage-actions, .mfa-stage-identity, .mfa-controls { display: flex; align-items: center; gap: 8px; min-width: 0; }
.mfa-stage-actions { flex: 1; justify-content: space-between; pointer-events: auto; }
.mfa-controls { margin-inline-start: auto; }
.mfa-stage-actions.stage-bar { flex: none; min-height: 44px; padding: 6px 18px; border-bottom: 1px solid var(--border); }
.mfa-stage-identity { color: var(--text-3); font-size: var(--text-xs); white-space: nowrap; }
.mfa-stage-identity .stage-title { margin: 0; color: var(--text-1); font-size: var(--text-base); font-weight: var(--weight-semibold); letter-spacing: -.01em; }

.search-wrap {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  height: var(--workspace-button-height, 28px);
  padding: 0 8px;
  background: var(--input-bg);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--text-3);
  transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
}
.search-wrap:focus-within { border-color: var(--accent); box-shadow: var(--focus-ring); }
.search-wrap > svg { flex-shrink: 0; }
.search-wrap input {
  width: 148px;
  min-width: 0;
  padding: 0;
  border: 0;
  outline: none;
  background: transparent;
  color: var(--text-1);
  font-size: var(--text-xs);
}

.mfa-module .btn, .mfa-stage-actions .btn {
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
  gap: 5px;
  height: var(--workspace-button-height, 28px);
  min-height: 0;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  font-size: var(--text-xs);
  white-space: nowrap;
}
.btn-primary { background: var(--btn-primary-bg); color: var(--btn-primary-text); font-weight: var(--weight-semibold); }
.btn-primary:hover:not(:disabled) { background: var(--bg-workspace-primary-hover); }
.btn-ghost { background: var(--surface); border: 1px solid var(--border); color: var(--text-2); }
.btn-ghost:hover:not(:disabled) { border-color: var(--border-hi); color: var(--text-1); }
.btn:disabled { opacity: .45; }
:is(button, .card-copy-target):focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }

.mfa-scroll { flex: 1; min-height: 0; overflow-y: auto; scrollbar-gutter: stable; padding: 16px 18px 28px; display: flex; flex-direction: column; }
.mfa-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(240px, 100%), 1fr)); gap: 12px; }
.mfa-grid .mfa-token {
  --bg-card: var(--surface);
  --material-surface-field: none;
  position: relative;
  overflow: hidden;
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  background: var(--surface);
  box-shadow: var(--rim);
  padding: calc(var(--list-row-padding) + 2px) 18px;
  transition: border-color var(--transition), background-color var(--transition);
}
.mfa-grid .mfa-token:hover { border-color: var(--border-hi); }
:global(:root[data-layout="workspace"][data-base="dark"] .mfa-grid .mfa-token:hover) { background-color: var(--surface); }
.card-copy-target:disabled { cursor: wait; }
.card-copy-target { position: absolute; z-index: 1; inset: 0; background: transparent; border: none; border-radius: inherit; cursor: pointer; }
.card-top { display: flex; align-items: flex-start; gap: 6px; min-width: 0; }
.card-identity { display: grid; grid-template-columns: auto minmax(0, 1fr); align-items: center; column-gap: 8px; flex: 1; min-width: 0; }
.dot { width: 8px; height: 8px; border-radius: 50%; }
.card-issuer, .card-label { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.card-issuer { font-size: var(--text-content); color: var(--text-1); font-weight: 600; line-height: 20px; }
.card-label { grid-column: 2; color: var(--text-2); font-size: var(--text-label); }
.timer-text { align-self: flex-start; flex: none; font: 500 var(--text-xs)/24px var(--font-mono); color: var(--text-brand); padding: 0 7px; background: var(--accent-soft); border-radius: 7px; }
.expiring .timer-text { background: var(--danger-bg); }
.card-del { display: grid; place-items: center; position: relative; z-index: 2; flex: none; width: 26px; height: 26px; padding: 0; border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--text-3); cursor: pointer; }
@media (max-width: 760px) { .card-del { width: 34px; height: 34px; } }
.card-del:hover { background: var(--hover-bg); color: var(--danger); }
.card-code {
  width: fit-content;
  margin: 12px 0 6px;
  font: 700 var(--text-2xl)/1.25 var(--font-mono);
  font-variant-numeric: tabular-nums;
  letter-spacing: .1em;
  white-space: nowrap;
  color: var(--text-1);
  border-radius: var(--radius-sm);
}
.card-copy { display: flex; align-items: center; justify-content: flex-end; gap: 4px; min-height: 16px; white-space: nowrap; color: var(--text-brand); font-size: var(--text-xs); font-weight: var(--weight-medium); }
.card-copy.copied { color: var(--ok); }
.mfa-progress { position: absolute; inset: auto 0 0; height: 3px; background: var(--track-bg); }
.mfa-progress-fill { height: 100%; background: var(--accent); }
.mfa-grid .mfa-token.expiring { border-color: color-mix(in srgb, var(--danger) 45%, transparent); }
.expiring :is(.card-code, .timer-text) { color: var(--danger); }
.expiring .mfa-progress-fill { background: var(--danger); }

.state-box { flex: 1; display: grid; place-items: center; padding: 32px; text-align: center; }
.state-inner { display: flex; flex-direction: column; align-items: center; gap: 10px; max-width: 340px; }
.state-inner h2 { margin: 0; font-size: var(--text-lg); font-weight: var(--weight-semibold); }
.state-inner p { margin: 0; color: var(--text-2); }
.state-error { color: var(--danger); }
.mfa-loading { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(240px, 100%), 1fr)); gap: 12px; }
.skel { height: 118px; border: 1px solid var(--border); border-radius: var(--radius-lg); background: var(--surface); box-shadow: var(--rim); }

.mfa-add-dialog { background: var(--stage-bg); border-color: var(--border-hi); }
.modal-head { justify-content: space-between; }
.modal-head h3 { margin: 0; font-size: 14px; font-weight: 600; }
.modal-tabs { display: flex; flex-shrink: 0; gap: 18px; padding: 0 20px; border-bottom: 1px solid var(--border); overflow-x: auto; scrollbar-width: none; }
.modal-tab { flex-shrink: 0; height: 36px; padding: 0; border: 0; border-bottom: 2px solid transparent; background: transparent; color: var(--text-2); font-size: 13px; white-space: nowrap; cursor: pointer; }
.modal-tab:hover { color: var(--text-1); }
.modal-tab.active { color: var(--text-brand); border-bottom-color: var(--accent); font-weight: 600; }
.field-lbl { display: block; margin-bottom: 5px; color: var(--text-2); font-size: var(--text-label); font-weight: 500; }
.input { width: 100%; height: 32px; padding: 0 10px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--input-bg); color: var(--text-1); font-size: var(--text-sm); transition: border-color var(--transition-fast), box-shadow var(--transition-fast); }
.input:focus { border-color: var(--accent); box-shadow: var(--focus-ring); outline: none; }
.uri-box, .secret-input { font-family: var(--font-mono); }
.uri-box { display: block; height: 76px; padding: 8px 10px; resize: none; }
.manual-fields { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
.mfa-add-dialog .modal-foot .btn { height: 30px; padding: 0 14px; border-radius: var(--radius-sm); font-size: var(--text-xs); }

@keyframes code-flash {
  from { background: var(--accent-light); }
  to { background: transparent; }
}
@media (prefers-reduced-motion: no-preference) {
  .mfa-token.flash .card-code { animation: code-flash .6s ease-out; }
  .mfa-progress-fill { transition: width 300ms linear; }
  .mfa-loading { animation: skeleton-pulse 1.1s ease-in-out infinite; }
}
@media (max-width: 760px) {
  :global(.workspace-head:has(.mfa-stage-actions)) { padding-inline: max(14px, env(safe-area-inset-left), env(safe-area-inset-right)); }
  :global(#workspace-page-toolbar:has(> .mfa-stage-actions) > .workspace-page-identity) { flex-basis: 100%; }
  .mfa-stage-actions { flex-basis: 100%; }
  .mfa-stage-actions.stage-bar { flex-direction: column; align-items: stretch; gap: 10px; padding: 12px 14px 10px; }
  .mfa-stage-identity .stage-title { font-size: var(--text-xl); font-weight: 700; }
  .mfa-controls { flex: 1; gap: 6px; margin: 0; }
  .search-wrap { flex: 1; }
  .search-wrap input { width: 100%; font-size: 16px; }
  .mfa-module .btn, .mfa-stage-actions .btn, .search-wrap { height: var(--workspace-button-height, 40px); border-radius: var(--radius-md); }
  .mfa-stage-actions .btn { padding-inline: 11px; font-size: 12px; }
  .mfa-scroll { padding-inline: 14px; }
  .mfa-grid { grid-template-columns: minmax(0, 1fr); }
  :global(.app-root.web-runtime .mfa-token .card-del) { align-items: start; padding-top: 4px; }
  .mfa-overlay > .mfa-add-dialog { width: 100%; max-width: none; height: 100%; max-height: none; border: 0; border-radius: 0; box-shadow: none; }
  .modal-head { padding-top: env(safe-area-inset-top); }
  .mfa-add-dialog .modal-foot { padding-bottom: max(16px, env(safe-area-inset-bottom)); }
  .manual-fields { grid-template-columns: 1fr; }
}
@media (min-width: 510px) and (max-width: 760px) {
  .mfa-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
}
</style>
