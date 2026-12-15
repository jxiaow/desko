import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { disk } from './api/disk'
import { diskAlerts, refreshDiskMonitor, stopDiskMonitor } from './diskMonitor'

vi.mock('./api/disk', () => ({ disk: vi.fn() }))
const enabled = { limits: { 'C:\\': 20 }, low: [] }
beforeEach(() => { vi.useFakeTimers(); vi.clearAllMocks() })
afterEach(() => { stopDiskMonitor(); vi.useRealTimers() })

it('only checks again with a configured limit and stops on disable', async () => {
  vi.mocked(disk).mockResolvedValueOnce({ limits: {}, low: [] }).mockResolvedValue(enabled)
  await refreshDiskMonitor()
  await vi.advanceTimersByTimeAsync(300_000)
  expect(disk).toHaveBeenCalledTimes(1)
  await refreshDiskMonitor(['C:\\', 20])
  await vi.advanceTimersByTimeAsync(300_000)
  expect(disk).toHaveBeenCalledTimes(3)
  stopDiskMonitor()
  await vi.advanceTimersByTimeAsync(300_000)
  expect(disk).toHaveBeenCalledTimes(3)
})

it('ignores results from a previous unlocked session', async () => {
  vi.mocked(disk).mockResolvedValue(enabled)
  const pending = refreshDiskMonitor()
  stopDiskMonitor()
  await pending
  expect(diskAlerts.value.limits).toEqual({})
  expect(vi.getTimerCount()).toBe(0)
})
