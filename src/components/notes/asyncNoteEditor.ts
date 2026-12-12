import { defineAsyncComponent, h } from 'vue'

// 列表、预览与锁屏都不需要 Tiptap。三个编辑入口共享同一加载状态。
export const NoteEditor = defineAsyncComponent({
  loader: async () => (await import('./NoteEditor.vue')).default,
  loadingComponent: () => h('p', { role: 'status' }, '正在加载编辑器…'),
  errorComponent: () => h('p', { role: 'alert' }, '编辑器加载失败，请关闭后重试'),
  onError(_error, retry, fail, attempts) {
    if (attempts === 1) retry()
    else fail()
  },
})
