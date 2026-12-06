<script setup lang="ts">
import { inject, onMounted, onBeforeUnmount, ref } from 'vue'
import { usePageActive } from '../../composables/usePageActive'
import { workspaceDirectoryKey } from './workspaceLayout'
import { isWebRuntime } from '../../services/runtime'
import AppIcon from '../shared/AppIcon.vue'

const directory = inject(workspaceDirectoryKey)
const pageActive = usePageActive()
const mobileQuery = isWebRuntime() ? window.matchMedia?.('(max-width: 760px)') : undefined
const mobile = ref(mobileQuery?.matches ?? false)
const updateMobile = (event: MediaQueryListEvent) => { mobile.value = event.matches }
onMounted(() => mobileQuery?.addEventListener('change', updateMobile))
onBeforeUnmount(() => mobileQuery?.removeEventListener('change', updateMobile))
</script>

<template>
  <Teleport :to="mobile ? '#workspace-mobile-tools' : '#workspace-fixed-tools'" defer>
    <button v-if="directory && pageActive" id="workspace-directory-toggle" class="bar-btn workspace-directory-toggle" type="button" :data-tip="directory.visible.value ? '收起目录 (Ctrl+B)' : '展开目录 (Ctrl+B)'" :aria-label="directory.visible.value ? '收起目录' : '展开目录'" :aria-expanded="directory.visible.value" aria-controls="workspace-directory" @click="directory.toggle">
      <AppIcon name="directory" :size="16" />
    </button>
  </Teleport>
</template>

<style scoped>
.workspace-directory-toggle { flex-shrink: 0; width: 28px; height: 28px; padding: 0; border-radius: var(--radius-sm); }
.workspace-directory-toggle[aria-expanded="true"] { background: var(--sidebar-active); color: var(--text-brand); }
</style>
