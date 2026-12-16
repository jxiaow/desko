import { ref } from 'vue'
import { disk, type CleanupRule } from './api/disk'

let requestedFolder = ''
export const rulesRevision = ref(0)
export const savingRules = ref(false)

export function openDiskRule(folder: string) {
  requestedFolder = folder
  window.dispatchEvent(new CustomEvent('desko:open-settings-tab', { detail: 'disk' }))
}

export function takeRuleFolder() {
  const folder = requestedFolder
  requestedFolder = ''
  return folder
}

// The settings pane can close before the native save finishes.
export async function saveDiskRules(rules: CleanupRule[]) {
  savingRules.value = true
  try {
    const saved = await disk<CleanupRule[]>('saveRules', { rules })
    rulesRevision.value++
    return saved
  } finally {
    savingRules.value = false
  }
}
