<script setup lang="ts">
import { ref } from 'vue'
import { useDialogFocus } from '../../composables/useDialogFocus'
import { useEscapeClose } from '../../composables/useEscapeClose'
import AppIcon from './AppIcon.vue'

const props = defineProps<{
  dialog: { show: boolean; title: string; message: string; actionLabel?: string }
}>()

const emit = defineEmits<{
  confirm: []
  cancel: []
}>()

// 常驻组件，注册时机跟着可见性走，否则它在栈里的位置是"应用启动那一下"，
// 叠在它上面的设置弹窗反而会先被 Esc 关掉
useEscapeClose(() => emit('cancel'), () => props.dialog.show)
const panel = ref<HTMLElement | null>(null)
const { trapFocus } = useDialogFocus(panel, { when: () => props.dialog.show, initialFocus: '.btn-secondary' })
</script>

<template>
  <Transition name="dialog">
    <div v-if="dialog.show" class="dialog-overlay" @mousedown.self.prevent>
    <div ref="panel" class="dialog confirm-dialog" role="dialog" aria-modal="true" :aria-label="dialog.title" tabindex="-1" @keydown.tab="trapFocus">
      <div class="dialog-header">
        <h3>{{ dialog.title }}</h3>
        <button class="dialog-close" type="button" @click="emit('cancel')" title="关闭" aria-label="关闭">
          <AppIcon name="x" :size="16" />
        </button>
      </div>
      <div class="dialog-body">
        <p>{{ dialog.message }}</p>
      </div>
      <div class="dialog-footer">
        <button class="btn-secondary" type="button" @click="emit('cancel')">取消</button>
        <button class="btn-danger" type="button" @click="emit('confirm')">{{ dialog.actionLabel || '确定' }}</button>
      </div>
    </div>
    </div>
  </Transition>
</template>

<style scoped>
.confirm-dialog p { white-space:pre-line; overflow-wrap:anywhere; max-height:50vh; overflow:auto }
.confirm-dialog {
  width: min(380px, calc(100vw - 32px));
}
</style>
