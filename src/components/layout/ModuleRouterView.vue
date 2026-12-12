<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, watch } from 'vue'
import { useRoute, type RouteRecordName } from 'vue-router'
import { enabledModules } from '../../modules/state'

// 视图以模块 id 命名；关闭开关会淘汰对应缓存，锁定时整个路由出口卸载。
const cachedViews = computed(() => enabledModules.value.map(module => module.id))
const route = useRoute()
const scrollPositions = new Map<RouteRecordName, { element: HTMLElement; top: number; left: number }[]>()

// 捕获阶段记录滚动过的容器。切换时只读这些容器，避免挨个读取长列表中每个节点的布局。
const scrolled = new Set<HTMLElement>()
function trackScroll({ target }: Event) {
  if (!(target instanceof HTMLElement) || !target.closest('.main-content, #workspace-directory-content, #workspace-surface > .fs')) return
  if (target.scrollTop || target.scrollLeft) scrolled.add(target)
  else scrolled.delete(target)
}
onMounted(() => document.addEventListener('scroll', trackScroll, true))
onUnmounted(() => document.removeEventListener('scroll', trackScroll, true))

watch(() => route.name, (_name, previous) => {
  if (previous != null) {
    scrollPositions.set(previous, Array.from(scrolled)
      .filter(element => element.isConnected && (element.scrollTop || element.scrollLeft))
      .map(element => ({ element, top: element.scrollTop, left: element.scrollLeft })))
  }
  scrolled.clear()
}, { flush: 'sync' })

// 切页时给内容区重放一次淡入：KeepAlive 的缓存页不会重新挂载，
// 所以在 .main-content 上换类名重启动画，只动透明度、不动几何。
function playPageEnter() {
  const el = document.querySelector<HTMLElement>('.main-content')
  if (!el) return
  el.classList.remove('page-enter')
  void el.offsetWidth
  el.classList.add('page-enter')
}
onMounted(playPageEnter)

watch(() => route.name, async name => {
  await nextTick()
  if (name == null || route.name !== name) return
  playPageEnter()
  for (const root of document.querySelectorAll('.main-content, #workspace-directory-content')) {
    root.scrollTo({ top: 0, left: 0, behavior: 'instant' })
  }
  for (const { element, top, left } of scrollPositions.get(name) ?? []) {
    if (!element.isConnected) continue
    scrolled.add(element)
    element.scrollTo({ top, left, behavior: 'instant' })
  }
  scrollPositions.delete(name)
}, { flush: 'post' })

watch(cachedViews, names => {
  for (const name of scrollPositions.keys()) {
    if (!names.some(id => id === name)) scrollPositions.delete(name)
  }
})
</script>

<template>
  <router-view v-slot="{ Component, route }">
    <KeepAlive :include="cachedViews">
      <component :is="Component" :key="route.name" />
    </KeepAlive>
  </router-view>
</template>
