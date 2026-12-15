import { expect, it } from 'vitest'
import { changes, size, type Snapshot } from './disk'

const snapshot = (caches: Record<string, number>): Snapshot => ({
  at: 0, total: 0, free: 0, folders: {}, files: [], wsl: {}, skipped: 0, caches,
})

it('compares common paths without inventing changes outside the top 100', () => {
  const baseline = snapshot({ old: 100, a: 4, b: 10, c: 3 })
  const now = snapshot({ new: 200, b: 2, a: 12, c: 3 })
  expect(changes(now, baseline, 'caches')).toEqual([['a', 8], ['b', -8]])
})
it('formats byte units and negative deltas', () => {
  expect([0, 512, -1024, 2 ** 30].map(size)).toEqual(['0 B', '512 B', '-1.00 KiB', '1.00 GiB'])
})
