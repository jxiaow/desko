<script setup lang="ts">
import { ref, computed, nextTick, onMounted, onUnmounted, watch, watchEffect } from 'vue'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { open as dialogOpen } from '@tauri-apps/plugin-dialog'
import qrcode from 'qrcode-generator'
import { fileshareApi } from '../../services/api/fileshare'
import type { MessageEntry } from '../../services/api/fileshare'
import { fileShortcutsApi } from '../../services/api/fileShortcuts'
import { errText } from '../../services/api/backup'
import {
  fsStatus,
  fsConfig,
  fsLoaded,
  fsBusy,
  fsRunning,
  fsPortDrifted,
  fsHasPassword,
  fsLocalOnly,
  fsRefresh,
  requestOpenSettingsTab,
} from '../../services/fileshareSettings'
import { useToastStore } from '../../stores/toast'
import EmptyIllustration from '../shared/EmptyIllustration.vue'
import AppIcon from '../shared/AppIcon.vue'
import OptionSelect from '../shared/OptionSelect.vue'
import { usePageHeadStore } from '../../stores/pageHead'
import { usePageActive } from '../../composables/usePageActive'
import { useWorkspaceLayout, workspaceToolbarTarget } from '../layout/workspaceLayout'
import { isWebRuntime } from '../../services/runtime'
import { uploadSharedFile } from '../../services/transport'
import { useCopyFeedback } from '../../composables/useCopyFeedback'
import { writeClipboardText } from '../../utils/clipboard'
import TransferDetails from './TransferDetails.vue'
import { fileParts, previewType, transferIcon } from './transferFiles'
import { openExternal } from '../../utils/openExternal'

const toastStore = useToastStore()
const pageActive = usePageActive()
const webRuntime = isWebRuntime()
const inWorkspace = useWorkspaceLayout()
const fileInput = ref<HTMLInputElement | null>(null)
let active = true
let poll: ReturnType<typeof setInterval> | undefined

const targetPathValue = ref('')
const dragActive = ref(false)
const dropping = ref(false)
const serviceAction = ref<'start' | 'stop' | null>(null)

/* ── 消息流：文字和文件是同一层的东西，都排在一条时间线上 ──────
   取消「文件 / 文字」两档：发什么不用先判断自己属于哪一类。 */
const messages = ref<MessageEntry[]>([])
const historyDirection = ref<'all' | 'received' | 'sent'>('all')
const historyDirections = [
  { value: 'all', label: '全部' },
  { value: 'received', label: '收到' },
  { value: 'sent', label: '发出' },
] as const
const historyQuery = ref('')
const historySearchInput = ref<HTMLInputElement | null>(null)
const historySearchButton = ref<HTMLButtonElement | null>(null)
function clearHistorySearch() {
  historyQuery.value = ''
  historySearchButton.value?.focus()
}

const historyCounts = computed(() => {
  const sent = messages.value.filter(message => message.dir === selfDir).length
  return { all: messages.value.length, received: messages.value.length - sent, sent }
})

const draft = ref('')
const draftInput = ref<HTMLTextAreaElement | null>(null)
const detail = ref<{ entry: MessageEntry; preview: boolean }>()
const chatLayout = ref(false)
const isLink = (text: string) => /^https?:\/\/[^\s]+$/i.test(text)
function autosize() {
  const area = draftInput.value
  if (!area) return
  area.style.height = 'auto'
  area.style.height = area.scrollHeight + 'px'
}
watch(draft, autosize, { flush: 'post' })
const showOfflineComposer = ref(false)
const pushing = ref(false)
/** 长文本折叠：默认只摊一部分，点开看全文 */
const expanded = ref(new Set<string>())
function isLong(text: string) {
  return text.length > 160 || text.split('\n').length > 3
}
function toggleExpand(id: string) {
  const next = new Set(expanded.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  expanded.value = next
}
/** 记录行的类型列显示扩展名，没有就用「文件」。 */
function extOf(name: string) {
  const m = /\.([A-Za-z0-9]{1,4})$/.exec(name)
  return m ? m[1].toUpperCase() : '文件'
}
/** 已经报过到（或已经看过）的条目：轮询靠它分辨"新来的"和"上次就有的" */
let knownIds = new Set<string>()
let messageRequest = 0
const textPolled = ref(false)
const historyUnavailable = ref(false)
const textEncoder = new TextEncoder()
const textBytes = computed(() => textEncoder.encode(draft.value).length)
const draftTooLong = computed(() => textBytes.value > 64 * 1024)
/** 流是两端共读一份：说"我"的是谁，取决于此刻坐在哪一端 */
const selfDir = webRuntime ? 'web' : 'app'
const normalizedHistoryQuery = computed(() => historyQuery.value.trim().toLowerCase())
const filteredMessages = computed(() => messages.value.filter(message => {
  const sent = message.dir === selfDir
  if (historyDirection.value === 'received' && sent) return false
  if (historyDirection.value === 'sent' && !sent) return false
  const content = message.kind === 'file' ? message.name : message.text
  return !normalizedHistoryQuery.value || content.toLowerCase().includes(normalizedHistoryQuery.value)
}))
const visibleMessages = computed(() => chatLayout.value ? [...filteredMessages.value].reverse() : filteredMessages.value)
watch([historyDirection, normalizedHistoryQuery, chatLayout], () => void showLatest())

const peerLabel = webRuntime ? '电脑' : '网页'

/** 浏览器里只拿得到下载链接：在这个端上做"定位"，弹的是别人电脑上的资源管理器 */
function downloadHref(m: MessageEntry) {
  return `/api/share-download/${encodeURIComponent(m.id)}`
}

function formatBytes(n: number) {
  if (n < 1024) return `${n} B`
  return `${(n / 1024).toFixed(1)} KB`
}

function sendShortcut(event: KeyboardEvent) {
  if (event.key !== 'Enter' || (!event.ctrlKey && !event.metaKey) || event.isComposing) return
  event.preventDefault()
  void submitDraft()
}

/** 读一次消息。对面新到的条目报一声，其余静默 —— 3 秒一次，不能每次都弹提示 */
async function loadMessages(): Promise<void> {
  const request = ++messageRequest
  let list: MessageEntry[]
  try {
    list = await fileshareApi.messages()
  } catch {
    if (active && request === messageRequest) historyUnavailable.value = true
    return
  }
  if (!active || request !== messageRequest) return
  historyUnavailable.value = false
  const el = streamEl.value
  const follow = !textPolled.value || !el ||
    (chatLayout.value ? el.scrollHeight - el.scrollTop - el.clientHeight < 48 : el.scrollTop < 48)
  const fresh = list.filter(m => m.dir !== selfDir && !knownIds.has(m.id))
  knownIds = new Set(list.map(m => m.id))
  messages.value = list
  if (follow) void showLatest()
  if (textPolled.value && fresh.length) {
    const onlyText = fresh.every(m => m.kind === 'text')
    if (onlyText) {
      toastStore.showToast(fresh.length === 1 ? `${peerLabel}发来一条消息` : `${peerLabel}发来 ${fresh.length} 条消息`)
    } else {
      toastStore.showToast(fresh.length === 1 ? `${peerLabel}发来 ${fresh[0].name || '一个文件'}` : `${peerLabel}发来 ${fresh.length} 项`)
    }
  }
  textPolled.value = true
}

async function pushText(content: string) {
  if (pushing.value || !content.trim() || draftTooLong.value) return
  pushing.value = true
  try {
    const entry = await fileshareApi.pushText(content)
    messageRequest++
    messages.value = [entry, ...messages.value.filter(m => m.id !== entry.id)].slice(0, 200)
    knownIds.add(entry.id)
    if (draft.value === content) draft.value = ''
    void showLatest()
    toastStore.showToast(running.value ? `已发到${peerLabel}` : `已存下 · 启动服务后${peerLabel}可见`)
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  } finally {
    pushing.value = false
  }
}

const { copied, showCopied } = useCopyFeedback()

async function copyText(entry: MessageEntry) {
  try {
    await writeClipboardText(entry.text)
    showCopied(entry.id)
    toastStore.showToast('已复制')
  } catch {
    toastStore.showToast('复制失败', 'error')
  }
}

async function removeMessage(entry: MessageEntry) {
  try {
    await fileshareApi.deleteMessage(entry.id)
    messageRequest++
    messages.value = messages.value.filter(m => m.id !== entry.id)
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
    await loadMessages()
  }
}

/** 收到的文件：在资源管理器里定位。文件可能已被挪走，那就如实说一句 */
async function revealFile(entry: MessageEntry) {
  try {
    await fileshareApi.revealFile(messageShare(entry), entry.name)
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  }
}

async function openFile(entry: MessageEntry) {
  const dir = dirs.value[messageShare(entry)]
  const name = entry.name
  if (!dir || !name || name === '.' || name === '..' || /[\\/:]/.test(name)) return
  try {
    await fileShortcutsApi.openFile(`${dir}/${name}`)
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  }
}

/** 打开时从最新的一条开始 */
const streamEl = ref<HTMLElement | null>(null)
async function showLatest() {
  await nextTick()
  const el = streamEl.value
  if (el) el.scrollTop = chatLayout.value ? el.scrollHeight : 0
}

const running = fsRunning
watch(running, () => { showOfflineComposer.value = false })
const status = fsStatus
const dirs = computed(() => fsConfig.value?.shareDirs ?? [])
function messageShare(entry: MessageEntry) {
  return entry.dirHint ? dirs.value.indexOf(entry.dirHint) : (dirs.value[entry.share] ? entry.share : -1)
}
function recordDirectory(entry: MessageEntry) {
  const dir = entry.dirHint || dirs.value[entry.share]
  return dir ? dir.split(/[\\/]/).filter(Boolean).slice(-2).join('/') : extOf(entry.name)
}
const canAttach = computed(() => running.value && !fsBusy.value && !dropping.value && !!dirs.value.length)
const transferStatus = ref('')
const transferProgress = ref<number>()
/** 局域网开放且没口令：任何人都能读写共享目录，要提醒一句 */
const openWarn = computed(() => running.value && !fsLocalOnly.value && !fsHasPassword.value)
/** 按路径记住投递目标：设置里删掉别的目录时，选中项不会跟着下标漂移 */
const target = computed(() => {
  const index = dirs.value.indexOf(targetPathValue.value)
  return index >= 0 ? index : 0
})
watch(dirs, (list) => {
  if (!list.includes(targetPathValue.value)) targetPathValue.value = list[0] ?? ''
}, { immediate: true })
const targetName = computed(() => baseName(targetPathValue.value))
const dirOptions = computed(() => dirs.value.map((dir, index) => ({ value: index, label: baseName(dir) })))
/** 仅本机模式使用本机地址，不生成其他设备无法访问的二维码。 */
const bannerUrl = computed(() => {
  const s = status.value
  if (!s) return ''
  return fsLocalOnly.value ? s.localUrl : s.lanUrl
})
const qrImage = computed(() => {
  if (!running.value || fsLocalOnly.value || !bannerUrl.value) return ''
  const qr = qrcode(0, 'M')
  qr.addData(bannerUrl.value)
  qr.make()
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(qr.createSvgTag({ cellSize: 4, margin: 16, scalable: true }))}`
})

const qrOpen = ref(false)
const connectionPanel = ref<HTMLElement | null>(null)
function onQrOutside(event: PointerEvent) {
  if (!connectionPanel.value?.contains(event.target as Node)) qrOpen.value = false
}
function onQrKey(ev: KeyboardEvent) {
  if (ev.key === 'Escape') qrOpen.value = false
}
watch(qrOpen, (open) => {
  if (open) {
    window.addEventListener('keydown', onQrKey)
    document.addEventListener('pointerdown', onQrOutside, true)
  } else {
    window.removeEventListener('keydown', onQrKey)
    document.removeEventListener('pointerdown', onQrOutside, true)
  }
})
onUnmounted(() => document.removeEventListener('pointerdown', onQrOutside, true))
// 服务停了 / 切到仅本机：浮层里的地址已失效，顺手收起
watch(qrImage, (img) => { if (!img) qrOpen.value = false })

async function chooseFiles() {
  if (!canAttach.value) return
  if (webRuntime) { fileInput.value?.click(); return }
  try {
    const paths = await dialogOpen({ multiple: true, directory: false, title: '选择要传输的文件' })
    if (paths) await addFiles(Array.isArray(paths) ? paths : [paths])
  } catch (e) { toastStore.showToast(errText(e), 'error') }
}

function baseName(p: string) {
  return p.split(/[\\/]/).filter(Boolean).pop() ?? p
}

async function toggle() {
  if (fsBusy.value) return
  fsBusy.value = true
  serviceAction.value = running.value ? 'stop' : 'start'
  try {
    if (running.value) {
      await fileshareApi.stop()
      toastStore.showToast('已停止监听')
    } else {
      await fileshareApi.start()
      toastStore.showToast('服务已启动')
    }
    await fsRefresh()
  } catch (e) {
    toastStore.showToast(errText(e), 'error')
  } finally {
    fsBusy.value = false
    serviceAction.value = null
  }
}

async function copyUrl(url: string, key: string) {
  try {
    await writeClipboardText(url)
    showCopied(key)
    toastStore.showToast('地址已复制')
  } catch {
    toastStore.showToast('复制失败', 'error')
  }
}

let unlistenDrag: (() => void) | undefined

// 原生拖入使用路径，浏览器与剪贴板使用 File。只有粘贴、带文字或主动选中「先确认」时暂存。
type Attachment = string | File
const staged = ref<Attachment[]>([])
const confirmFiles = ref(false)
const failures = ref<{ item: Attachment; error: string; dir: string }[]>([])
const attachmentName = (item: Attachment) => typeof item === 'string' ? baseName(item) : item.name
const canSubmit = computed(() => !pushing.value && !draftTooLong.value &&
  (!dropping.value && (staged.value.length ? canAttach.value : !!draft.value.trim())))
async function addFiles(items: Attachment[], paste = false) {
  if (!items.length || dropping.value || fsBusy.value || detail.value) return
  if (!running.value) {
    toastStore.showToast('请先启动服务再投递文件', 'error')
    return
  }
  if (!dirs.value.length) return
  if (paste || confirmFiles.value || staged.value.length || draft.value.trim()) {
    staged.value.push(...items)
    draftInput.value?.focus()
  } else {
    await sendFiles(items, targetPathValue.value)
  }
}
async function submitDraft() {
  if (!canSubmit.value) return
  const text = draft.value
  if (staged.value.length) {
    const batch = staged.value.splice(0)
    const ok = await sendFiles(batch, targetPathValue.value)
    if (!active || !ok) return
  }
  if (text.trim()) await pushText(text)
}
async function sendFiles(items: Attachment[], dir: string) {
  if (!canAttach.value || !items.length) return false
  dropping.value = true
  transferProgress.value = undefined
  let count = 0
  const errors: string[] = []
  try {
    for (const [position, item] of items.entries()) {
      if (!active) return false
      const index = dirs.value.indexOf(dir)
      const name = attachmentName(item)
      transferStatus.value = `${webRuntime ? '正在上传' : '正在共享'} ${position + 1}/${items.length} · ${name}`
      try {
        if (index < 0) throw new Error('共享目录已移除')
        if (typeof item === 'string') {
          const result = await fileshareApi.importFiles(index, [item])
          if (result.failed.length) throw new Error(result.failed[0])
          if (!result.stored.length) throw new Error('文件未保存')
        } else if (webRuntime) {
          await uploadSharedFile(item, index)
        } else {
          await fileshareApi.importClipboard(index, item)
        }
        count++
      } catch (e) {
        const error = errText(e)
        failures.value.push({ item, dir, error })
        errors.push(error)
      }
      transferProgress.value = (position + 1) / items.length
    }
    if (!active) return false
    if (count) await loadMessages().then(showLatest)
    const result = webRuntime ? `已保存到电脑 · ${count} 个文件` : `已共享 ${count} 个文件`
    if (errors.length) toastStore.showToast(`${result}，${errors.length} 个失败 · ${errors[0]}`, 'error')
    else toastStore.showToast(result + (webRuntime ? '' : '，网页端可下载'))
    return count > 0
  } finally { dropping.value = false }
}
async function retryFailed() {
  if (!canAttach.value) return
  const previous = failures.value.splice(0)
  for (const dir of new Set(previous.map(f => f.dir))) {
    const group = previous.filter(f => f.dir === dir)
    if (canAttach.value) await sendFiles(group.map(f => f.item), dir)
    else failures.value.push(...group)
  }
}
function pasteFiles(event: ClipboardEvent) {
  if (!pageActive.value || !canAttach.value || event.defaultPrevented || detail.value) return
  if (event.target instanceof Element && event.target.closest('input, [contenteditable], [role="dialog"], textarea:not(#lan-message)')) return
  const files = Array.from(event.clipboardData?.files ?? [])
  if (!files.length) return
  event.preventDefault()
  void addFiles(files, true)
}
function chooseBrowserFiles(event: Event) {
  const input = event.target as HTMLInputElement
  const files = Array.from(input.files ?? [])
  input.value = ''
  void addFiles(files)
}
function dropBrowserFiles(event: DragEvent) {
  if (!webRuntime || !event.dataTransfer?.types.includes('Files')) return
  event.preventDefault()
  dragActive.value = false
  void addFiles(Array.from(event.dataTransfer?.files ?? []))
}

onMounted(async () => {
  document.addEventListener('paste', pasteFiles)
  await fsRefresh()
  if (!active) return
  void loadMessages()
  // 文字只有一条路进来（网页那边发），桌面上没有别的东西会改它：靠这一次轮询报到
  poll = setInterval(() => {
    if (!pageActive.value || fsBusy.value || dropping.value || pushing.value) return
    void loadMessages()
    if (webRuntime) void fsRefresh(true)
  }, 3000)
  if (webRuntime) return
  // 外部文件只能由原生层给路径：HTML5 的 dataTransfer 在这拿不到真实路径
  const unlisten = await getCurrentWebview().onDragDropEvent((event) => {
    if (!active || !pageActive.value) return
    const p = event.payload
    if (p.type === 'drop') {
      dragActive.value = false
      void addFiles(p.paths)
    } else {
      dragActive.value = p.type !== 'leave'
    }
  })
  if (active) unlistenDrag = unlisten
  else unlisten()
})

onUnmounted(() => document.removeEventListener('paste', pasteFiles))
onUnmounted(() => { active = false; clearInterval(poll); unlistenDrag?.(); window.removeEventListener('keydown', onQrKey) })

watch(pageActive, visible => {
  dragActive.value = false
  if (visible) { void fsRefresh(); void loadMessages().then(showLatest); void nextTick(autosize) }
  else { detail.value = undefined; qrOpen.value = false }
})
const pageHead = usePageHeadStore()
watchEffect(() => { if (pageActive.value) pageHead.setHead('局域网传输') })
</script>

<template>
  <div class="content-inner lan-page">
    <Teleport v-if="pageActive" :to="inWorkspace ? workspaceToolbarTarget : undefined" :disabled="!inWorkspace" defer>
      <div class="lan-stage-actions">
        <h1 v-if="!inWorkspace" class="stage-title">局域网传输</h1>
        <div class="history-filters seg" role="group" aria-label="筛选传输方向">
          <button v-for="direction in historyDirections" :key="direction.value" type="button"
            :class="{ active: historyDirection === direction.value }" :aria-label="direction.label" :aria-pressed="historyDirection === direction.value"
            @click="historyDirection = direction.value">{{ direction.label }} <span v-if="messages.length" class="mono">{{ historyCounts[direction.value] }}</span></button>
        </div>
        <button class="bar-btn layout-switch" type="button" :aria-pressed="chatLayout"
          :title="chatLayout ? '切换到列表视图' : '切换到对话视图'" :aria-label="chatLayout ? '切换到列表视图' : '切换到对话视图'"
          @click="chatLayout = !chatLayout"><AppIcon :name="chatLayout ? 'bulletlist' : 'navLan'" :size="16" /></button>
        <div class="stage-actions-right">
          <div class="history-search">
            <button ref="historySearchButton" type="button" aria-label="搜索传输记录"
              aria-controls="lan-history-search" @click="historySearchInput?.focus()"><AppIcon name="search" :size="13" /></button>
            <input id="lan-history-search" ref="historySearchInput" v-model="historyQuery" type="search"
              aria-label="按文件名或文字内容搜索" placeholder="搜索传输记录…"
              @keydown.esc.stop.prevent="clearHistorySearch" />
          </div>
          <button class="btn-secondary bar-btn" type="button" @click="requestOpenSettingsTab('fileshare')">共享设置</button>
          <button v-if="!webRuntime && running && status?.localUrl" class="btn-secondary bar-btn" type="button" @click="openExternal(status.localUrl).catch(error => toastStore.showToast(errText(error), 'error'))">预览独立网页</button>
        </div>
      </div>
    </Teleport>
    <div v-if="!fsLoaded" class="lan-loading-state" role="status" aria-label="正在读取共享配置">
      <div class="loading-chat" aria-hidden="true">
        <div class="loading-head"><span></span><span></span><span></span></div>
        <div class="loading-stream"><span></span><span></span><span></span></div>
        <div class="loading-composer"></div>
      </div>
    </div>
    <section v-else-if="!fsConfig || !status" class="lan-load-error" aria-labelledby="lan-error-title">
      <AppIcon name="alert" :size="24" /><h2 id="lan-error-title">无法读取共享配置</h2><p>请重试以获取服务状态和共享文件夹。</p><button class="transfer-button" type="button" @click="fsRefresh()">重新加载</button>
    </section>

    <div v-else class="lan-content">
      <section class="transfer-workspace" :class="{ active: dragActive && canAttach }" aria-label="局域网传输"
        @dragover="webRuntime && $event.dataTransfer?.types.includes('Files') && $event.preventDefault()"
        @dragenter="webRuntime && $event.dataTransfer?.types.includes('Files') && (dragActive = true)"
        @dragleave="webRuntime && !($event.currentTarget as HTMLElement).contains($event.relatedTarget as Node) && (dragActive = false)"
        @drop="dropBrowserFiles">
        <section v-if="running" ref="connectionPanel" class="connection-panel" aria-labelledby="lan-chat-title">
          <header class="chat-head">
            <h2 id="lan-chat-title" class="sr-only">设备连接</h2>
            <div class="connection-address" :class="{ stale: historyUnavailable }" role="status">
              <span class="status-dot" aria-hidden="true"></span>
              <span class="connection-state">{{ historyUnavailable ? '同步异常' : '监听中' }}</span>
              <span v-if="bannerUrl" class="banner-url mono" :title="bannerUrl">{{ bannerUrl }}</span>
              <span v-else class="connection-detail">当前没有可用的访问地址</span>
            </div>
            <div class="head-actions">
              <button v-if="bannerUrl" class="bar-btn head-addr" :class="{ 'copy-confirmed': copied === 'banner' }"
                type="button" @click="copyUrl(bannerUrl, 'banner')">{{ copied === 'banner' ? '✓ 已复制' : '复制地址' }}</button>
              <button class="bar-btn qr-btn" type="button" :aria-expanded="qrOpen" :aria-controls="qrOpen ? 'lan-qr' : undefined"
                :disabled="!qrImage" :title="qrImage ? '手机扫码在网页端打开' : '没有可扫码的地址'"
                @click="qrOpen = !qrOpen">手机扫码</button>
              <button class="bar-btn service-toggle ghost-danger" type="button" :disabled="fsBusy || dropping" @click="toggle">{{ serviceAction === 'stop' ? '正在停止…' : '停止' }}</button>
            </div>
          </header>
          <div v-if="qrOpen" id="lan-qr" class="qr-pop" role="region" aria-label="扫码在网页端打开">
              <img v-if="qrImage" class="connection-qr" :src="qrImage" :data-url="bannerUrl" alt="扫描二维码，在浏览器中打开共享文件" />
              <div class="qr-content">
                <p class="banner-title">同局域网手机扫码打开独立传输网页</p>
                <button class="qr-url" type="button" title="复制访问地址" @click="copyUrl(bannerUrl, 'qr')"><span class="mono">{{ bannerUrl }}</span><span v-if="copied === 'qr'" class="copy-confirmed">✓ 已复制</span><AppIcon v-else name="copy" :size="12" /></button>
                <button v-if="status.localUrl" class="local-address" type="button" :title="status.localUrl" @click="copyUrl(status.localUrl, 'local')"><span>本机</span><span class="mono">{{ status.localUrl }}</span><span v-if="copied === 'local'" class="copy-confirmed">✓ 已复制</span></button>
              </div>
              <button class="bar-btn qr-close" type="button" aria-label="关闭二维码" @click="qrOpen = false"><AppIcon name="x" :size="14" /></button>
          </div>
          <p v-if="running && (fsLocalOnly || openWarn || fsPortDrifted)" class="chat-warn">
            <AppIcon name="lock" :size="12" />
            <span v-if="fsLocalOnly">仅本机可访问，其他设备连不上。<button class="lan-text-button" type="button" @click="requestOpenSettingsTab('fileshare')">更改访问范围</button></span>
            <span v-else-if="openWarn">未设访问口令，同网段的设备都能读写这些目录。<button class="lan-text-button" type="button" @click="requestOpenSettingsTab('fileshare')">去设置</button></span>
            <span v-if="fsPortDrifted">端口 {{ status.configuredPort }} 被占用，实际监听在 {{ status.boundPort }}</span>
          </p>
        </section>

        <section class="activity-panel" aria-labelledby="lan-history-title">
          <h2 id="lan-history-title" class="sr-only">传输记录</h2>
          <div ref="streamEl" class="stream" :class="{ conversation: chatLayout }" aria-label="传输记录" aria-live="polite">
            <div v-if="historyUnavailable" class="history-error" role="status">
              <strong>暂时无法读取传输记录</strong>
              <button type="button" class="lan-text-button" @click="loadMessages">重试</button>
            </div>
            <p v-if="!textPolled && !historyUnavailable" class="stream-empty" role="status">正在读取传输记录…</p>
            <p v-else-if="!messages.length && !historyUnavailable" class="stream-empty">
              <EmptyIllustration icon="navLan" />
              <strong>{{ running ? '等候接收' : '暂无传输记录' }}</strong>
            </p>
            <p v-else-if="messages.length && !visibleMessages.length" class="stream-empty">
              <strong>{{ normalizedHistoryQuery ? '没有匹配的记录' : historyDirection === 'sent' ? '还没有发出的记录' : '还没有收到的记录' }}</strong>
              {{ normalizedHistoryQuery ? '试试其他关键词，或切换传输方向。' : '可以切换到「全部」查看其他记录。' }}
            </p>
            <article v-for="m in visibleMessages" :key="m.id" class="msg"
              :data-dir="m.dir === selfDir ? 'me' : 'peer'" :data-kind="m.kind">
              <span class="mic" :class="m.kind === 'file' ? (extOf(m.name) === 'PDF' ? 'pdf' : transferIcon(m.name)) : 'text'"
                :title="m.kind === 'file' ? extOf(m.name) : '文字'">
                <AppIcon :name="m.kind === 'file' ? transferIcon(m.name) : 'sidebarNotes'" :size="19" />
              </span>
              <div class="payload">
                <div v-if="m.kind === 'file'" class="mfile">
                  <button v-if="previewType(m.name) && messageShare(m) >= 0" type="button" class="preview-file"
                    :aria-label="'预览 ' + m.name" @click="detail = { entry: m, preview: true }">
                    <span class="mname" :title="m.name"><span>{{ fileParts(m.name)[0] }}</span>{{ fileParts(m.name)[1] }}</span>
                    <AppIcon name="eye" :size="14" />
                  </button>
                  <span v-else class="mname" :title="m.name"><span>{{ fileParts(m.name)[0] }}</span>{{ fileParts(m.name)[1] }}</span>
                </div>
                <template v-else>
                  <p class="mtext" :class="{ clamp: !expanded.has(m.id) && isLong(m.text) }"><a v-if="isLink(m.text)" :href="m.text"
                    @click.prevent="openExternal(m.text).catch(e => toastStore.showToast(errText(e), 'error'))">{{ m.text }}</a><template v-else>{{ m.text }}</template></p>
                  <button v-if="isLong(m.text)" class="mmore" type="button" :aria-expanded="expanded.has(m.id)" @click="toggleExpand(m.id)">{{ expanded.has(m.id) ? '收起' : '展开全文' }}</button>
                </template>
                <div class="mmeta">
                  <span class="direction">{{ m.dir === 'web' ? '网页发出' : '电脑发出' }}</span>
                  <span v-if="m.kind === 'file'" class="msize mono">{{ m.sizeText }}</span>
                  <span v-else class="mono">{{ formatBytes(textEncoder.encode(m.text).length) }}</span>
                  <span v-if="m.kind === 'file'" class="record-detail">{{ recordDirectory(m) }}</span>
                  <span v-else class="record-detail">纯文本</span>
                  <time class="mono">{{ m.time }}</time>
                </div>
              </div>
              <div class="message-actions">
                <button v-if="m.kind === 'text'" class="mget" type="button" :class="{ 'copy-confirmed': copied === m.id }" @click="copyText(m)">{{ copied === m.id ? '✓ 已复制' : '复制' }}</button>
                <span v-else-if="messageShare(m) < 0" class="msize">目录已移除</span>
                <a v-else-if="webRuntime" class="mget" :href="downloadHref(m)" :download="m.name">下载</a>
                <template v-else>
                  <button class="mopen" type="button" @click="openFile(m)">打开</button>
                  <button class="mget" type="button" @click="revealFile(m)">定位</button>
                </template>
                <button class="mact" type="button" aria-label="更多操作" aria-haspopup="dialog" title="更多操作"
                  @click="detail = { entry: m, preview: false }"><AppIcon name="dots" :size="18" /></button>
              </div>
            </article>
          </div>
        </section>

        <div v-if="!running && !showOfflineComposer" class="start-guide">
          <span class="status-dot" aria-hidden="true"></span>
          <p role="status">局域网传输服务未启动，当前仅可浏览历史记录。</p>
          <button v-if="!dirs.length" class="transfer-button" type="button" @click="requestOpenSettingsTab('fileshare')">添加共享目录</button>
          <button class="transfer-button" type="button" @click="showOfflineComposer = true">暂存文字</button>
          <button class="transfer-button transfer-primary start-service" type="button" :disabled="fsBusy" @click="toggle">{{ serviceAction === 'start' ? '正在启动…' : '启动服务' }}</button>
        </div>
        <section v-show="running || showOfflineComposer" class="send-panel" aria-labelledby="lan-send-title">
          <h2 id="lan-send-title" class="sr-only">发送内容</h2>
          <div v-if="dropping" class="transfer-progress" role="status">
            <span>{{ transferStatus }}</span>
            <progress class="bar" max="1" :value="transferProgress" :aria-label="transferStatus" />
          </div>
          <div v-else-if="failures.length" class="transfer-errors">
            <details><summary>{{ failures.length }} 个文件失败</summary>
              <ul><li v-for="(fail, i) in failures" :key="i">{{ attachmentName(fail.item) }} · {{ fail.error }}</li></ul>
            </details>
            <button type="button" class="lan-text-button" :disabled="!canAttach" @click="retryFailed">重试失败项</button>
            <button type="button" class="mact" aria-label="清除失败列表" @click="failures = []"><AppIcon name="x" /></button>
          </div>
          <form class="transfer-composer" @submit.prevent="submitDraft">
            <div v-if="staged.length" class="pending-list" aria-label="待发送文件">
              <button v-for="(item, i) in staged" :key="i" type="button" :aria-label="'移除 ' + attachmentName(item)" @click="staged.splice(i, 1)">
                <AppIcon :name="transferIcon(attachmentName(item))" /><span>{{ attachmentName(item) }}</span><AppIcon name="x" :size="13" />
              </button>
            </div>
            <textarea
              ref="draftInput" id="lan-message"
              v-model="draft"
              class="transfer-text-input"
              rows="1"
              aria-label="要发送的文字"
              aria-describedby="lan-text-hint"
              spellcheck="false"
              :placeholder="running ? '输入文字或链接，粘贴截图或文件…' : '输入文字，启动服务前可先暂存…'"
              @keydown="sendShortcut"
            ></textarea>
            <div class="transfer-composer-bar">
              <div class="file-tools">
                <template v-if="dirs.length">
                  <input v-if="webRuntime" ref="fileInput" type="file" multiple hidden aria-label="选择要发的文件" @change="chooseBrowserFiles" />
                  <button class="transfer-button send-file" type="button" :disabled="!canAttach" @click="chooseFiles">
                    <AppIcon :name="dropping ? 'clock' : 'file'" :size="16" />{{ dropping ? '保存中…' : '发送文件' }}
                  </button>
                  <span class="chat-dir" :title="targetPathValue">
                    <span class="chat-dir-label">{{ webRuntime ? '保存到' : '共享到' }}</span>
                    <OptionSelect id="lan-target" class="chat-dir-select" :model-value="target" :options="dirOptions" :disabled="fsBusy || dropping" :title="targetPathValue" :menu-width="320" aria-label="文件保存到哪个共享目录" @update:model-value="targetPathValue = dirs[Number($event)] ?? ''" />
                  </span>
                  <label class="stage-choice" title="选取或拖入的文件先加入待发送列表">
                    <input v-model="confirmFiles" type="checkbox" />先确认
                  </label>
                </template>
                <button v-else class="transfer-button" type="button" @click="requestOpenSettingsTab('fileshare')">
                  <AppIcon name="folder" :size="16" />添加共享目录
                </button>
              </div>
              <span id="lan-text-hint" class="text-hint mono" role="status" :class="{ err: draftTooLong, 'has-draft': textBytes > 0 }">{{ draftTooLong ? `${textBytes} B / 64 KB` : textBytes ? formatBytes(textBytes) + ' / 64 KB' : 'Ctrl + Enter' }}<span v-if="draftTooLong" class="sr-only">，超过 64 KB</span></span>
              <button v-if="!running" class="transfer-button start-service" type="button" :disabled="fsBusy" @click="toggle">{{ serviceAction === 'start' ? '正在启动…' : '启动服务' }}</button>
              <button class="transfer-button transfer-primary composer-send" type="submit" :disabled="!canSubmit" aria-keyshortcuts="Control+Enter Meta+Enter">{{ pushing ? '发送中…' : running ? '发送' : '暂存' }}</button>
            </div>
          </form>
        </section>
      </section>
    </div>
    <TransferDetails v-if="detail && pageActive" :entry="detail.entry" :available="messageShare(detail.entry) >= 0"
      :preview="detail.preview" :download="webRuntime ? downloadHref(detail.entry) : undefined"
      @close="detail = undefined" @open="openFile(detail.entry)" @reveal="revealFile(detail.entry)"
      @remove="removeMessage(detail.entry); detail = undefined" />
    <Teleport to="body"><div v-if="pageActive && dragActive && canAttach" class="drop-zone fs-drop-hint" aria-hidden="true"><b>松手即投进 {{ targetName }}</b></div></Teleport>
  </div>
</template>

<style scoped>
.lan-page {
  display: flex;
  flex-direction: column;
  font-size: var(--text-sm);
  container-type: inline-size;
}
:global(.app-root.codex-layout .workspace-main .content-inner.lan-page) { padding: 0; scrollbar-gutter: auto; }
:global(.workspace-main:has(.lan-stage-actions) .workspace-head) { padding-inline: 18px; }
.lan-stage-actions, .stage-actions-right { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 8px; min-width: 0; }
.lan-stage-actions { flex: 1 1 auto; justify-content: space-between; pointer-events: auto; }
.lan-stage-actions .stage-title { margin: 0; font: 600 var(--text-base) var(--font-ui); }
.stage-actions-right { margin-inline-start: auto; }
.lan-stage-actions button, .lan-page :is(button, .mget, .chip) { white-space: nowrap; }
.lan-page :is(h2, p) { margin: 0; }
:is(.lan-page, .lan-stage-actions) :is(button, a):focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.lan-page button:disabled { cursor: not-allowed; }
.mono { font-family: var(--font-mono); font-variant-numeric: tabular-nums; }
.sr-only { position: absolute; width: 1px; height: 1px; padding: 0; overflow: hidden; clip-path: inset(50%); }

.lan-content { flex: 1 1 auto; min-height: 0; display: flex; }
.transfer-workspace {
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: auto minmax(0, 1fr) auto;
}
.connection-panel { grid-row: 1; min-width: 0; border-bottom: 1px solid var(--border); background: var(--head-bg); }
.chat-head, .connection-address, .head-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}
.chat-head { flex-wrap: wrap; justify-content: space-between; padding: 7px 18px; }
.connection-address { min-width: 0; color: var(--accent); font-size: 12px; }
.connection-address .status-dot { color: var(--ok); }
.connection-address.stale, .connection-address.stale .status-dot { color: var(--warning); }
.connection-state { flex: none; font-weight: 500; }
.layout-switch { display: grid; place-items: center; border: 1px solid var(--border); background: var(--surface); color: var(--text-secondary); height: 30px; width: 32px; border-radius: var(--radius-sm); cursor: pointer; }
.layout-switch[aria-pressed="true"], .layout-switch:hover { color: var(--text-brand); background: var(--accent-soft); }
.head-actions { flex-wrap: wrap; gap: 4px; margin-inline-start: auto; }
.status-dot { flex: none; width: 7px; height: 7px; border-radius: 50%; background: currentColor; }
.chat-head .bar-btn, .qr-close { height: 24px; min-height: 24px; padding-inline: 8px; font-size: var(--text-xs); }
.qr-btn[aria-expanded="true"] { color: var(--accent); }
.banner-url, .qr-content .mono { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.qr-content button:hover { background: var(--hover-bg); }
.connection-detail, .chat-warn { color: var(--text-secondary); font-size: var(--text-xs); }
.chat-warn { display: flex; align-items: baseline; flex-wrap: wrap; gap: 4px 6px; padding: 0 16px 8px; color: color-mix(in srgb, var(--warning) 68%, var(--text)); }
.chat-warn > svg { flex: none; align-self: center; }
.lan-text-button { padding: 0; border: 0; background: transparent; color: inherit; font: inherit; text-decoration: underline; text-underline-offset: 3px; cursor: pointer; }
.chat-warn .lan-text-button { margin-left: 4px; }

.qr-pop {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  gap: 14px;
  padding: 12px 16px;
  border-top: 1px solid var(--border);
  background: var(--surface);
}
.connection-qr { display: block; width: 64px; height: 64px; border-radius: 7px; background: #fff; }
.qr-content { display: grid; justify-items: start; gap: 4px; min-width: 0; }
.banner-title { color: var(--text); font-size: 13px; font-weight: 600; }
.qr-content button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: 100%;
  min-height: 22px;
  padding: 0 4px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  font: 11px var(--font-ui);
  cursor: pointer;
}
.qr-content button > :not(.mono) { flex: none; }
.qr-close { align-self: start; }
.connection-panel .copy-confirmed, .lan-page .copy-confirmed { color: var(--ok); }

.seg { display: inline-flex; flex: none; padding: 2px; border: 1px solid var(--border); border-radius: var(--radius-md); background: var(--seg-bg); }
.seg button {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  min-height: 24px;
  padding: 0 10px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-secondary);
  font: 500 var(--text-xs) var(--font-ui);
  cursor: pointer;
}
.seg button[aria-pressed="true"] { background: var(--surface-2); color: var(--text); box-shadow: var(--rim); }
.seg button:hover { color: var(--text); }
.history-search {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 184px;
  min-width: 0;
  height: var(--workspace-button-height, 28px);
  padding-inline: 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--input-bg);
  color: var(--text-secondary);
  transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
}
.history-search:focus-within { border-color: var(--accent); box-shadow: var(--focus-ring); }
.history-search button { display: grid; place-items: center; flex: none; padding: 0; border: 0; background: none; color: inherit; cursor: pointer; }
.history-search input { flex: 1; min-width: 0; height: 100%; padding: 0; border: 0; outline: none; background: transparent; color: var(--text); font: var(--text-xs) var(--font-ui); }
.activity-panel { grid-row: 2; display: flex; flex-direction: column; min-width: 0; min-height: 0; padding-top: 10px; }
.stream { flex: 1 1 auto; min-height: 0; display: flex; flex-direction: column; gap: 8px; overflow: auto; overscroll-behavior: contain; padding: 4px 18px 14px; scrollbar-gutter: stable; }
.stream-empty, .lan-load-error {
  margin: auto;
  padding: 16px;
  text-align: center;
  color: var(--text-secondary);
  font-size: var(--text-xs);
  line-height: 1.7;
}
.stream > .stream-empty { margin: auto; }
.stream-empty strong, .lan-load-error h2 { display: block; color: var(--text); font-size: 14px; font-weight: 600; }
.history-error .lan-text-button { min-height: 28px; }

.msg, .transfer-progress {
  flex: none;
  padding: 10px 14px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--surface);
  box-shadow: var(--rim);
}
.msg { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 10px; }
.payload { min-width: 0; }
.mic { display: grid; place-items: center; width: 34px; height: 34px; border-radius: 9px; background: var(--chip-bg); color: var(--text-secondary); }
.mic.image, .mic.video { color: color-mix(in srgb, #9367fb 74%, var(--text)); background: #9275ff1c; }
.mic.doc { color: color-mix(in srgb, #478aec 78%, var(--text)); background: #478aec1a; }
.mic.bulletlist, .mic.code, .mic.audio { color: var(--text-brand); background: var(--accent-soft); }
.mic.archive, .mic.pdf { color: color-mix(in srgb, #e97452 76%, var(--text)); background: #f7805b1a; }
.msg[data-dir="peer"] .direction { color: var(--text-brand); }
.msg[data-dir="me"] .direction { color: var(--text-secondary); }
.conversation .msg:first-of-type { margin-top: auto; }
.conversation .msg { max-width: 82%; align-self: start; }
.conversation .msg[data-dir="me"] { align-self: end; background: color-mix(in srgb, var(--accent) 6%, var(--surface)); border-color: var(--accent-border); }
.conversation .msg[data-dir="me"] .mic { order: 1; }
.conversation .msg[data-dir="me"] { grid-template-columns: minmax(0,1fr) auto auto; }
.history-error { padding: 10px 14px; display: flex; justify-content: space-between; gap: 12px; border-radius: 10px; background: color-mix(in srgb, var(--warning) 12%, transparent); }
.mmeta { display: flex; flex-wrap: wrap; gap: 2px 6px; margin-top: 2px; color: var(--text-muted); font-size: var(--text-xs); }
.mmeta > :is(.msize, .record-detail, time)::before, .mmeta > .direction + span::before { content: "·"; margin-inline-end: 6px; }
.record-detail { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.message-actions { display: flex; align-items: center; gap: 4px; }
.mact, .mget, .mopen {
  display: inline-flex;
  align-items: center;
  min-height: 24px;
  padding: 0 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-secondary);
  font: var(--text-xs) var(--font-ui);
  text-decoration: none;
  cursor: pointer;
}
.mact { border-color: transparent; color: var(--text-secondary); min-height: 30px; padding: 0 6px; }
:is(.mget, .mopen):hover { border-color: var(--border-hi); color: var(--text); }
.mact:hover { color: var(--text); background: var(--hover-bg); }
.mtext a { color: var(--text-brand); text-underline-offset: 3px; }
.preview-file { display: inline-flex; gap: 6px; align-items: center; padding: 0; border: none; background: none; max-width: 100%; color: var(--text-secondary); cursor: pointer; }
.preview-file:hover .mname { color: var(--text-brand); }
.preview-file svg { flex: none; }
.mname span { overflow: hidden; text-overflow: ellipsis; }
.mtext { color: var(--text); font: 13px/1.6 var(--font-ui); white-space: pre-wrap; overflow-wrap: anywhere; }
.mtext.clamp { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; overflow: hidden; }
.mmore { margin-top: 4px; padding: 0; border: 0; background: none; color: var(--accent); font: inherit; font-size: var(--text-xs); text-decoration: underline; text-underline-offset: 3px; cursor: pointer; }
.mname { display: flex; min-width: 0; max-width: 100%; align-items: baseline; color: var(--text); font-size: 13px; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.msize { font-size: var(--text-xs); white-space: nowrap; }
.transfer-progress { margin-bottom: 8px; display: grid; gap: 6px; font-size: var(--text-xs); color: var(--text-secondary); overflow-wrap: anywhere; }
.transfer-progress .bar { appearance: none; width: 100%; height: 3px; border: 0; border-radius: 3px; overflow: hidden; background: var(--track-bg); color: var(--accent); }
.transfer-progress .bar::-webkit-progress-bar { background: var(--track-bg); }
.transfer-progress .bar::-webkit-progress-value { background: var(--accent); }
.transfer-progress .bar::-moz-progress-bar { background: var(--accent); }
.transfer-progress .bar:indeterminate {
  background: linear-gradient(90deg, var(--accent) 28%, var(--track-bg) 28%) 0 0 / 200% 100%;
  animation: transfer-indeterminate 1.6s linear infinite alternate;
}
.transfer-progress .bar:indeterminate::-webkit-progress-bar { background: transparent; }
@keyframes transfer-indeterminate { to { background-position: 100% 0; } }

.send-panel { grid-row: 3; min-width: 0; padding: 10px 16px 14px; border-top: 1px solid var(--border); background: var(--stage-bg); }
.start-guide { grid-row: 3; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 12px 16px 14px; border-top: 1px solid var(--border); background: var(--head-bg); color: var(--text-secondary); font-size: var(--text-description); }
.start-guide .status-dot { color: var(--text-muted); }
.start-guide p { flex: 1 1 200px; }
.lan-page .transfer-composer { display: grid; min-width: 0; padding: 10px 12px; gap: 8px; border: 1px solid var(--border); border-radius: var(--radius-lg); background: var(--surface); transition: border-color var(--transition-fast), box-shadow var(--transition-fast); }
.transfer-composer:focus-within { border-color: var(--accent); box-shadow: var(--focus-ring); }
.lan-page .transfer-text-input {
  width: 100%;
  min-height: 38px;
  max-height: 140px;
  padding: 0;
  border: 0;
  outline: none;
  box-shadow: none;
  background: transparent;
  color: var(--text);
  font: 13px/1.6 var(--font-ui);
  resize: none;
}
.transfer-text-input::placeholder { color: var(--text-muted); }
.transfer-composer-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 10px; padding-top: 8px; border-top: 1px solid var(--border); }
.file-tools, .chat-dir { display: flex; align-items: center; gap: 8px; min-width: 0; }
.chat-dir { color: var(--text-secondary); font-size: var(--text-label); }
.chat-dir-label, .send-file { flex: none; }
.chat-dir :deep(.select) { flex: 1; min-width: 0; max-width: 200px; height: 26px; min-height: 26px; border-color: transparent; background: transparent; font-size: var(--text-label); }
.chat-dir :deep(.select:hover:enabled) { background: var(--hover-bg); }
.lan-page .transfer-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  min-height: var(--workspace-button-height, 28px);
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--surface);
  color: var(--text-secondary);
  font: 500 var(--text-xs) var(--font-ui);
  cursor: pointer;
}
.lan-page .transfer-button:hover:enabled { border-color: var(--border-hi); color: var(--text); }
.lan-page .transfer-button:disabled { opacity: .65; }
.lan-page .transfer-primary { padding-inline: 14px; border-color: transparent; background: var(--btn-primary-bg); color: var(--btn-primary-text); font-weight: 600; }
.lan-page .transfer-primary:hover:enabled { color: var(--btn-primary-text); background: var(--bg-workspace-primary-hover); }
.text-hint { margin-inline-start: auto; color: var(--text-secondary); font-size: var(--text-xs); white-space: nowrap; }
.text-hint.err { color: var(--danger); }
.stage-choice { display: inline-flex; align-items: center; gap: 5px; white-space: nowrap; color: var(--text-secondary); font-size: var(--text-xs); cursor: pointer; }
.stage-choice input { accent-color: var(--accent); }
.pending-list, .transfer-errors { display: flex; align-items: center; gap: 6px; font-size: var(--text-xs); }
.pending-list { flex-wrap: wrap; overflow: auto; max-height: 84px; min-width: 0; }
.pending-list button { display: flex; align-items: center; max-width: min(250px, 100%); gap: 6px; padding: 5px 8px; border: 0; border-radius: 7px; background: var(--accent-soft); color: var(--text-brand); cursor: pointer; }
.pending-list button span { overflow: hidden; text-overflow: ellipsis; }
.pending-list button svg { flex: none; }
.transfer-errors { color: var(--danger); margin-bottom: 8px; }
.transfer-errors details { flex: 1; min-width: 0; }
.transfer-errors summary { cursor: pointer; }
.transfer-errors ul { margin: 4px 0; padding-left: 20px; max-height: 90px; overflow: auto; overflow-wrap: anywhere; }
@container (max-width: 540px) {
  .connection-state { display: none; }
  .text-hint:not(.err):not(.has-draft) { display: none; }
  .connection-address.stale .connection-state { display: inline; }
  .transfer-composer-bar .file-tools { flex: 1 0 100%; }
  .transfer-composer-bar .text-hint { margin-inline-start: 0; }
  .composer-send { margin-inline-start: auto; }
  .conversation .msg { max-width: 94%; }
}

.lan-load-error { display: grid; justify-items: center; gap: 8px; }
.lan-loading-state, .loading-chat { flex: 1 1 auto; min-height: 0; display: flex; }
.loading-chat { flex-direction: column; padding-inline: 18px; }
.loading-head { flex: none; display: flex; align-items: center; gap: 10px; height: 45px; border-bottom: 1px solid var(--border); }
.loading-head span, .loading-stream span { display: block; height: 12px; border-radius: 6px; background: var(--fill); animation: skeleton-pulse 1.5s ease-in-out infinite; }
.loading-head span:nth-child(1) { width: 44px; }
.loading-head span:nth-child(2) { width: 62px; }
.loading-head span:nth-child(3) { width: 132px; }
.loading-stream { flex: 1 1 auto; display: flex; flex-direction: column; gap: 36px; padding-block: 22px; }
.loading-stream span:nth-child(1) { width: 62%; }
.loading-stream span:nth-child(2) { width: 48%; }
.loading-stream span:nth-child(3) { width: 70%; }
.loading-composer { flex: none; height: 118px; margin-block: 14px; border-radius: var(--radius-lg); background: var(--fill); animation: skeleton-pulse 1.5s ease-in-out infinite; }
@media (prefers-reduced-motion: reduce) { .loading-head span, .loading-stream span, .loading-composer { animation: none; } }
.drop-zone { position: fixed; z-index: 800; inset: 8px; display: grid; place-items: center; border: 1.5px dashed var(--accent); border-radius: 12px; background: linear-gradient(180deg, var(--accent-soft), transparent); pointer-events: none; }
.drop-zone b { padding: 16px 24px; border-radius: 10px; background: var(--surface); color: var(--text); font-size: var(--text-lg); font-weight: 500; overflow-wrap: anywhere; }

@container (max-width: 420px) {
  .chat-dir-label { display: none; }
  .chat-dir { flex: 1; }
  .conversation .msg[data-dir="me"] { grid-template-columns: minmax(0,1fr) auto; }
  .conversation .msg[data-dir="me"] .mic { grid-row: 1; grid-column: 2; }
  .conversation .msg[data-dir="me"] .message-actions { grid-column: 1; }
  .msg { grid-template-columns: auto minmax(0, 1fr); gap: 4px 8px; padding-inline: 10px; }
  .mic { align-self: start; }
  .message-actions { grid-column: 2; justify-self: end; }
}
@media (max-width: 760px) {
  .chat-head, .stream, .send-panel { padding-inline: 14px; }
  .lan-page .transfer-text-input { font-size: 16px; min-height: 30px; }
  :global(.app-root.web-runtime .workspace-main:has(.lan-stage-actions) .workspace-head) { padding-inline: 14px; }
  :is(.lan-page, .lan-stage-actions) :is(.transfer-button, .seg button, .chat-head .bar-btn, .stage-actions-right .bar-btn) { min-height: 32px; }
  .stage-actions-right { flex: 1 1 255px; }
  .history-search { flex: 1 1 110px; width: auto; height: 32px; }
  .chat-dir :deep(.select) { min-height: 32px; }
  .lan-page :is(.mget, .mopen, .mact) { min-height: 30px; }
}
@media (prefers-reduced-motion: reduce) { .transfer-progress .bar { animation: none; } }
</style>
