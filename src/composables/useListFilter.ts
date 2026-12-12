import { inject, provide, shallowRef, watch, type InjectionKey, type ShallowRef } from 'vue'
import type { RecordModule } from '../components/layout/workspaceSearch'
import { usePageActive } from './usePageActive'

export type SearchMode = 'account' | 'title' | 'content'
export interface ListFilter {
  module: RecordModule
  query: string
  mode?: SearchMode
  apply: (query: string, mode?: SearchMode) => void
}

const filterKey: InjectionKey<ShallowRef<ListFilter | undefined>> = Symbol('listFilter')
export function provideListFilter() {
  const current = shallowRef<ListFilter>()
  provide(filterKey, current)
  return current
}

export function useListFilter(read: () => ListFilter) {
  const current = inject(filterKey, null)
  const active = usePageActive()
  watch(() => active.value && read(), (filter, _, cleanup) => {
    if (!current || !filter) return
    current.value = filter
    cleanup(() => { if (current.value === filter) current.value = undefined })
  }, { immediate: true })
}
