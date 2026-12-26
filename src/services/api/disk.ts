import { invoke } from '../transport'

export type Sizes = Record<string, number>
export interface Snapshot {
  at: number
  total: number
  free: number
  folders: Sizes
  caches: Sizes
  files: [string, number][]
  wsl: Sizes
  skipped: number
}
export interface Candidate { ageDays?:number; path: string; bytes: number; kind: string }
export interface TempFolder { id: number; path: string; bytes: number; count: number; installer: boolean; test?: 'Playwright' | 'pytest' | null }
export interface DirectoryIndex {
  root: Branch
  tempFolders?: TempFolder[]
  large: [string, number][]
  token: string
  caches?: Sizes
}
export interface Preview extends DirectoryIndex {
  history: Snapshot[]
  items: Candidate[]
  directoryOnly?: boolean
  guests?: GuestScan[]
}

export interface GuestScan {
  name: string
  path: string
  bytes?: number | null
  canTrim: boolean
  note?: string
  report?: {
    used: number
    root: boolean
    partial?: boolean
    rows: { label: string; count: number; bytes: number; total: number; skipped: number; stale?: boolean }[]
    projects?: { label: string; total: number; incremental: number }[]
    tempFolders?: { label: string; total: number; idleDays: number }[]
  } | null
}

export interface ScanProgress {
  count: number
  totals: Sizes
  folders?: number
  guest?: string
  step?: string
}

export function disk<T>(action: string, args: Record<string, unknown> = {}) {
  return invoke<T>('disk_action', { request: { action, ...args } })
}

export function size(n: number) {
  const unit = Math.min(4, Math.max(0, Math.floor(Math.log(Math.abs(n) || 1) / Math.log(1024))))
  return (n / 1024 ** unit).toFixed(unit === 0 ? 0 : 2) + ' ' + ['B', 'KiB', 'MiB', 'GiB', 'TiB'][unit]
}
export const used = (s: Snapshot) => s.total - s.free
export const ranked = (s: Sizes) => Object.entries(s).sort((a, b) => b[1] - a[1])

// Missing rows may simply have fallen outside the retained top 100.
export function changes(now: Snapshot, before: Snapshot, key: 'folders' | 'caches') {
  return ranked(now[key]).filter(([name]) => Object.prototype.hasOwnProperty.call(before[key], name))
    .map(([name, value]): [string, number] => [name, value - before[key][name]])
    .filter(([, delta]) => delta !== 0).sort((a, b) => b[1] - a[1])
}

export interface Child {
  id: number
  name: string
  bytes: number
  count: number
  unreadable?: boolean
}
export interface Branch {
  children: Child[]
  total: number
  direct: number
  count: number
}
export interface CleanupRule {
  name: string
  folder: string
  extension: string
  days: number
  mib: number
  recursive: boolean
  enabled: boolean
}

export interface ManualItem {
  protected?: boolean
  target: { file: [number, number] } | { folder: number } | { large: number } | { cache: string }
  path: string
  bytes: number
}
