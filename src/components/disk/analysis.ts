import type { Child } from '../../services/api/disk'

const groups: Record<string, string[]> = {
  虚拟磁盘: ['vhdx','vhd','avhdx','vmdk','vdi','qcow2'],
  压缩包: ['zip','rar','7z','tar','gz','bz2','xz','zst','tgz'],
  安装包与镜像: ['exe','msi','msix','appx','iso','img','wim','esd'],
  视频与音频: ['mp4','mkv','avi','mov','wmv','webm','wav','flac','mp3','m4v'],
  开发产物: ['pdb','obj','o','rlib','lib','dll','a','so','jar','apk','hap','rmeta'],
  数据与备份: ['db','sqlite','sqlite3','sql','bak','backup','dmp','dump','mdf','pst'],
  日志与缓存: ['log','trace','etl','cache','tmp'],
}
export function fileType(path: string) {
  const extension = path.split(/[\\/]/).pop()?.split('.').pop()?.toLowerCase() ?? ''
  return Object.keys(groups).find(name => groups[name].includes(extension)) ?? '其他'
}

interface Box { x: number; y: number; w: number; h: number }
export interface Tile extends Box { item: Child; index: number }

// Split near half the weight along the longer edge. Coordinates are percentages.
export function treemap(rows: Child[], aspect = 1.8): Tile[] {
  const sorted = rows.filter(r => r.bytes > 0).sort((a,b) => b.bytes - a.bytes)
  const total = sorted.reduce((n,r) => n + r.bytes, 0)
  if (!total) return []
  const entries = sorted.filter((r,i) => i < 18 && (i === 0 || r.bytes >= total * 0.012))
  const rest = sorted.slice(entries.length)
  if (rest.length) entries.push({ id: -2, name: '其他 ' + rest.length + ' 项', bytes: rest.reduce((n,r) => n + r.bytes, 0), count: 0 })
  const tiles: Tile[] = []
  function split(start: number, end: number, sum: number, box: Box) {
    if (end - start === 1) {
      tiles.push({ ...box, item: entries[start], index: start })
      return
    }
    let pivot = start + 1
    let left = entries[start].bytes
    while (pivot < end - 1 && left + entries[pivot].bytes / 2 < sum / 2) left += entries[pivot++].bytes
    const { x, y, w, h } = box
    const fraction = left / sum
    if (w * aspect >= h) {
      split(start, pivot, left, { x, y, w: w * fraction, h })
      split(pivot, end, sum-left, { x: x + w * fraction, y, w: w * (1-fraction), h })
    } else {
      split(start, pivot, left, { x, y, w, h: h * fraction })
      split(pivot, end, sum-left, { x, y: y + h * fraction, w, h: h * (1-fraction) })
    }
  }
  split(0, entries.length, total, { x: 0, y: 0, w: 100, h: 100 })
  return tiles
}
