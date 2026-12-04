import { defineStore } from 'pinia'
import { ref } from 'vue'

/**
 * 由当前模块上报页名、条数和辅助目录标题。
 * 当前可见模块上报；缓存中的模块暂停上报，重新激活时补写。
 */
export const usePageHeadStore = defineStore('pageHead', () => {
  const label = ref('')
  const count = ref('')
  const directoryLabel = ref('')

  const setHead = (nextLabel: string, nextCount = '', nextDirectoryLabel = '') => {
    label.value = nextLabel
    count.value = nextCount
    directoryLabel.value = nextDirectoryLabel
  }

  return { label, count, directoryLabel, setHead }
})
