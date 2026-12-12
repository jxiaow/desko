import { inject, onBeforeUnmount, onMounted, provide, ref, watch, type WatchSource, type InjectionKey } from 'vue'
import { usePageActive } from './usePageActive'
import type { RecordModule } from '../components/layout/workspaceSearch'

type OpenRecord = (id: string, session?: boolean) => void | Promise<void>
const handlersKey: InjectionKey<Map<RecordModule, OpenRecord>> = Symbol('recordNavigation')

// KeepAlive 缓存的页面仍保留处理器。调用方在路由切换完成、目标页激活后才分发。
export function provideRecordNavigation() {
  const handlers = new Map<RecordModule, OpenRecord>()
  provide(handlersKey, handlers)
  return handlers
}

export function onOpenRecord(module: RecordModule, handler: OpenRecord) {
  const handlers = inject(handlersKey, null)
  onMounted(() => handlers?.set(module, handler))
  onBeforeUnmount(() => {
    if (handlers?.get(module) === handler) handlers.delete(module)
  })
}

/** 首次进入模块时列表可能仍在加载，待目标行渲染后定位，不触发行操作。 */
export function useRecordFocus(rows: WatchSource<unknown>) {
  const active = usePageActive()
  const requested = ref('')
  watch([requested, active, rows], () => {
    if (!active.value) requested.value = ''
    if (!requested.value) return
    const row = document.querySelector<HTMLElement>(`[data-record-id="${CSS.escape(requested.value)}"]`)
    if (!row) return
    requested.value = ''
    row.focus({ preventScroll: true })
    row.scrollIntoView({ block: 'center' })
  }, { flush: 'post' })
  return (id: string) => { requested.value = id }
}
