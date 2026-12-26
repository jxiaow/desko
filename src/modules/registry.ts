import { refreshDiskMonitor, stopDiskMonitor } from '../services/diskMonitor'
import type { Component } from 'vue'
import type { IconName } from '../utils/icons'
import { useEntriesStore } from '../stores/entries'
import { useFileShortcutsStore } from '../stores/fileShortcuts'
import { useNotesStore } from '../stores/notes'
import { useToastStore } from '../stores/toast'
import { fileshareApi } from '../services/api/fileshare'
import { tunnelApi } from '../services/api/tunnel'
import { clearFileshareSession, fsRefresh, fsRunning } from '../services/fileshareSettings'
import { clearTunnelSession, tnRestoreStatus, tnStatus } from '../services/tunnelState'
import { isWebRuntime } from '../services/runtime'
import { loadStoragePaths, clearCodexSession } from '../services/codexState'
import { loadAgyQuotaSettings } from '../services/api/antigravity'

/** 页面模块的标识，与路由名、侧栏项一一对应 */
export type ModuleId =
  | 'notes'
  | 'entries'
  | 'files'
  | 'mfa'
  | 'fileshare'
  | 'tunnel'
  | 'bypass'
  | 'codex'
  | 'antigravity'
  | 'disk'

export type ModuleGroupId = 'workspace' | 'ai' | 'system'

export const MODULE_GROUPS: ReadonlyArray<{ id: ModuleGroupId; label: string }> = [
  { id: 'workspace', label: '日常工作台' },
  { id: 'ai', label: 'AI 助手' },
  { id: 'system', label: '连接与系统' },
]

/** 设置弹窗左导航的页签 id：固定页签 + 带配置页签的模块 id */
export const FIXED_TAB_LABELS = {
  appearance: '外观',
  modules: '功能模块',
  hud: '桌面额度挂件',
  web: 'Web 访问',
  profiles: '档案管理',
  backup: '备份与恢复',
  security: '安全与口令',
  about: '关于',
} as const
export type SettingsTabId = keyof typeof FIXED_TAB_LABELS | ModuleId

export interface ModuleDef {
  id: ModuleId
  /** 侧栏与模块设置共用的语义分组 */
  group: ModuleGroupId
  /** SQLite meta 里的开关键，必须同时存在于 Rust 与 e2e mock 的 ALLOWED_KEYS */
  settingKey: string
  /** 侧栏文字、标题栏面包屑与设置页行名 */
  title: string
  /** 设置「模块」页签里那句功能差异说明 */
  desc: string
  /** 首个模块选择页卡面上的单行说明 */
  brief: string
  icon: IconName
  view: () => Promise<Component>
  /** 侧栏计数位；不声明就没有计数 */
  count?: () => number
  /** 侧栏图标上的"常驻服务在跑"标识；不声明就没有 */
  live?: () => boolean
  /** 解锁后要让计数和页面就位所需的那一次取数 */
  boot?: () => Promise<void>
  /** 收回密钥前必须完成的写入 */
  beforeLock?: () => Promise<void>
  /** 锁定时必须跟着收口的会话态 */
  onLock?: () => void
  /** 关闭时要收口的常驻副作用：入口消失而进程还活着，是最难查的一种残留 */
  onDisable?: () => Promise<void>
  /** 模块自带配置页签；有 settings 才会在设置左导航出现 */
  settings?: {
    /** 页签名 */
    label: string
    /** 页签图标 */
    icon: IconName
    /** 懒加载配置面板 */
    pane: () => Promise<Component>
    /** 打开弹窗时预热数据 */
    load?: () => Promise<void> | void
  }
}

/** 数组顺序即侧栏顺序 */
export const MODULES: ModuleDef[] = [
  {
    id: 'notes',
    group: 'workspace',
    settingKey: 'notes_enabled',
    title: '笔记',
    desc: '记录文本与图片，支持加密',
    brief: '文本、图片与加密笔记',
    icon: 'sidebarNotes',
    count: () => useNotesStore().notes.length,
    boot: () => useNotesStore().fetchNotes(),
    beforeLock: () => useNotesStore().prepareNoteLock(),
    onLock: () => useNotesStore().clearUnlockedNotes(),
    view: async () => (await import('../views/NotesView.vue')).default,
    settings: {
      label: '笔记',
      icon: 'navNotes',
      pane: async () => (await import('./settings/NotesSettings.vue')).default,
      load: () => useNotesStore().refreshNoteKey(),
    },
  },
  {
    id: 'entries',
    group: 'workspace',
    settingKey: 'entries_enabled',
    title: '网址收藏',
    desc: '收藏网址与账号密码，按标签分组',
    brief: '网址与账号密码，按标签分组',
    icon: 'sidebarEntries',
    count: () => useEntriesStore().entries.length,
    boot: () =>
      useEntriesStore().fetchEntries((msg) => useToastStore().showToast(msg, 'error')),
    view: async () => (await import('../views/EntriesView.vue')).default,
  },
  {
    id: 'files',
    group: 'workspace',
    settingKey: 'files_enabled',
    title: '文件快捷',
    desc: '快速打开本机文件、目录或终端',
    brief: '快速打开文件、目录或终端',
    icon: 'sidebarFiles',
    count: () => useFileShortcutsStore().shortcuts.length,
    boot: () => useFileShortcutsStore().fetchShortcuts(),
    view: async () => (await import('../views/FilesView.vue')).default,
    settings: {
      label: '文件快捷',
      icon: 'navFiles',
      pane: async () => (await import('./settings/FilesSettings.vue')).default,
    },
  },
  {
    id: 'mfa',
    group: 'workspace',
    settingKey: 'mfa_enabled',
    title: '验证码',
    desc: '管理 TOTP 动态码',
    brief: '管理 TOTP 动态码',
    icon: 'sidebarMfa',
    view: async () => (await import('../views/MfaView.vue')).default,
  },
  {
    id: 'fileshare',
    group: 'system',
    onLock: () => { if (isWebRuntime()) clearFileshareSession() },
    settingKey: 'fileshare_enabled',
    title: '局域网传输',
    desc: '同网段设备用浏览器互传文件',
    brief: '同网段设备用浏览器互传',
    icon: 'sidebarFileshare',
    live: () => fsRunning.value,
    // 标识要反映"端口现在开着吗"，浏览器那侧起的服也得算进来，所以解锁就先读一次状态
    boot: () => fsRefresh(true),
    onDisable: () => fileshareApi.stop(),
    view: async () => (await import('../views/FileshareView.vue')).default,
    settings: {
      label: '局域网传输',
      icon: 'navLan',
      pane: async () => (await import('./settings/FileshareSettings.vue')).default,
      load: () => fsRefresh(),
    },
  },
  {
    id: 'tunnel',
    group: 'system',
    onLock: clearTunnelSession,
    settingKey: 'tunnel_enabled',
    title: '内网穿透',
    desc: '通过 Cloudflare 隧道提供公网访问',
    brief: '通过公网访问本机服务',
    icon: 'sidebarTunnel',
    live: () => tnStatus.value?.running === true,
    boot: async () => { if (!isWebRuntime()) await tnRestoreStatus() },
    onDisable: async () => {
      await tunnelApi.stop()
      clearTunnelSession()
    },
    view: async () => (await import('../views/TunnelView.vue')).default,
  },
  {
    id: 'bypass',
    group: 'system',
    settingKey: 'bypass_enabled',
    title: '网络选路',
    desc: '探测域名与网段，选择访问所用的网卡',
    brief: '探测目标，选择访问网卡',
    icon: 'sidebarBypass',
    view: async () => (await import('../views/BypassView.vue')).default,
  },
  {
    id: 'codex',
    group: 'ai',
    onLock: clearCodexSession,
    settingKey: 'codex_enabled',
    title: 'Codex',
    desc: '管理和切换 Codex 账号',
    brief: '管理和切换多个账号',
    icon: 'sidebarCodex',
    view: async () => (await import('../views/CodexView.vue')).default,
    settings: {
      label: 'Codex',
      icon: 'navCodex',
      pane: async () => (await import('./settings/CodexSettings.vue')).default,
      load: loadStoragePaths,
    },
  },
  {
    id: 'antigravity',
    group: 'ai',
    settingKey: 'antigravity_enabled',
    title: 'Antigravity',
    desc: '管理 Windows 和 WSL 的 AGY 账号与额度',
    brief: 'AGY 账号、额度和切换',
    icon: 'terminal',
    view: async () => (await import('../views/AntigravityView.vue')).default,
    settings: {
      label: 'Antigravity',
      icon: 'terminal',
      pane: async () => (await import('./settings/AntigravitySettings.vue')).default,
      load: () => loadAgyQuotaSettings().catch(() => {}),
    },
  },
  ...(!isWebRuntime() && /Windows/i.test(globalThis.navigator?.userAgent ?? '') ? [{
    id: 'disk',
    group: 'system',
    settingKey: 'disk_enabled',
    boot: async () => { void refreshDiskMonitor() },
    onLock: stopDiskMonitor,
    onDisable: async () => stopDiskMonitor(),
    title: '磁盘空间',
    desc: '分析 Windows 磁盘增长，预览开发缓存与临时文件',
    brief: '磁盘分析与缓存清理',
    icon: 'disk',
    view: async () => (await import('../views/DiskView.vue')).default,
    settings: {
      label: '磁盘空间',
      icon: 'disk',
      pane: async () => (await import('../components/disk/CleanupRules.vue')).default,
    },
  } satisfies ModuleDef] : []),
]

const BY_ID = new Map(MODULES.map((m) => [m.id, m]))

export function moduleById(id: ModuleId): ModuleDef {
  const m = BY_ID.get(id)
  if (!m) throw new Error(`unknown module: ${id}`)
  return m
}

/** 模块页的路径就是它的 id，注册表和路由不必各存一份 */
export const modulePath = (id: ModuleId): string => '/' + id
