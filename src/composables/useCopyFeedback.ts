import { onBeforeUnmount, ref } from 'vue'

/** Show feedback only after the clipboard write completes. */
export function useCopyFeedback() {
  const copied = ref<string | null>(null)
  let timer: ReturnType<typeof setTimeout> | undefined
  let active = true

  function showCopied(key: string) {
    if (!active) return
    clearTimeout(timer)
    copied.value = key
    timer = setTimeout(() => { copied.value = null }, 1400)
  }

  onBeforeUnmount(() => {
    active = false
    clearTimeout(timer)
  })

  return { copied, showCopied }
}
