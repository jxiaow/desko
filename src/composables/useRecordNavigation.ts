import { inject, onBeforeUnmount, onMounted, provide, type InjectionKey } from 'vue'
import type { RecordModule } from '../components/layout/workspaceSearch'

type OpenRecord = (id: string) => void | Promise<void>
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
