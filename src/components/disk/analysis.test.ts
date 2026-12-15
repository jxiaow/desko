import { expect, it } from 'vitest'
import { fileType, treemap } from './analysis'

it('preserves area and keeps tiny folders in the remainder', () => {
  const rows = Array.from({length: 80}, (_,i) => ({ id:i, name:String(i), count:1, bytes: i + 1 }))
  const tiles = treemap(rows)
  expect(tiles.length).toBeLessThanOrEqual(19)
  expect(tiles[tiles.length-1]?.item.id).toBe(-2)
  const total = rows.reduce((n,r) => n+r.bytes, 0)
  expect(tiles.reduce((n,t) => n+t.item.bytes,0)).toBe(total)
  for (const [i,t] of tiles.entries()) {
    expect(t.w*t.h/10000).toBeCloseTo(t.item.bytes/total, 9)
    expect(t.x+t.w).toBeLessThanOrEqual(100.00001)
    expect(t.y+t.h).toBeLessThanOrEqual(100.00001)
    for (const r of tiles.slice(i+1)) {
      expect(t.x+t.w<=r.x+1e-8 || r.x+r.w<=t.x+1e-8 || t.y+t.h<=r.y+1e-8 || r.y+r.h<=t.y+1e-8).toBe(true)
    }
  }
  expect(treemap([])).toEqual([])
})

it('uses the final suffix, independently of case and parent folder names', () => {
  expect(fileType('C:\\tmp.zip\\ext4.VHDX')).toBe('虚拟磁盘')
  expect(fileType('a.tar.gz')).toBe('压缩包')
  expect(fileType('build.PDB')).toBe('开发产物')
  expect(fileType('no-extension')).toBe('其他')
})
