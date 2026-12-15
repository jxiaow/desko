import { shallowRef } from 'vue'
import { disk } from './api/disk'

interface Status {
  limits: Record<string, number>
  low: string[]
  error?: string
}
export const diskAlerts = shallowRef<Status>({ limits: {}, low: [] })
let timer: ReturnType<typeof setTimeout> | undefined
let generation = 0

export function stopDiskMonitor() {
  generation++
  clearTimeout(timer)
  diskAlerts.value = { limits: {}, low: [] }
}

// One timer per unlocked session. The native check only queries volume capacity.
export async function refreshDiskMonitor(setting?: [string, number]) {
  const request = ++generation
  clearTimeout(timer)
  try {
    const status = await disk<Status>('monitor', { setting })
    if (request !== generation) return
    diskAlerts.value = status
  } catch (error) {
    if (request !== generation) return
    diskAlerts.value = { ...diskAlerts.value, error: String(error) }
  }
  if (Object.keys(diskAlerts.value.limits).length || diskAlerts.value.error) {
    timer = setTimeout(() => void refreshDiskMonitor(), 300_000)
  }
}
