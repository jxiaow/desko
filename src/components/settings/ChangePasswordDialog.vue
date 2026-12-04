<script setup lang="ts">
import { ref } from 'vue'
import './settings-dialog.css'
import { authApi as api } from '../../services/api/auth'
import { useToastStore } from '../../stores/toast'
import { useEscapeClose } from '../../composables/useEscapeClose'
import { useDialogFocus } from '../../composables/useDialogFocus'
import AppIcon from '../shared/AppIcon.vue'

const toastStore = useToastStore()

const emit = defineEmits<{
  close: []
}>()

const busy = ref(false)
const form = ref({ oldPassword: '', newPassword: '', confirmPassword: '' })
const err = ref('')

const doChangePassword = async () => {
  if (busy.value) return
  err.value = ''
  
  if (!form.value.oldPassword) {
    err.value = '请输入当前密码'
    return
  }
  if (form.value.newPassword.length < 6) {
    err.value = '新密码至少需要 6 位'
    return
  }
  if (form.value.newPassword !== form.value.confirmPassword) {
    err.value = '两次输入的新密码不一致'
    return
  }
  
  busy.value = true
  try {
    await api.changeMasterPassword(form.value.oldPassword, form.value.newPassword)
    toastStore.showToast('密码修改成功')
    emit('close')
  } catch (e: any) {
    err.value = e.message || '修改失败'
  } finally {
    busy.value = false
  }
}

const close = () => {
  if (!busy.value) emit('close')
}

useEscapeClose(close)
const panel = ref<HTMLElement | null>(null)
const { trapFocus } = useDialogFocus(panel, { initialFocus: 'input[type="password"]' })
</script>

<template>
  <div class="dialog-overlay settings-overlay password-overlay">
    <form ref="panel" class="dialog modal masterpw-dialog settings-surface" role="dialog" aria-modal="true"
      aria-label="修改主密码" :aria-busy="busy" tabindex="-1" @keydown.tab="trapFocus" @submit.prevent="doChangePassword">
      <header class="dialog-header modal-head">
        <h3>修改主密码</h3>
        <button type="button" class="dialog-close modal-close" :disabled="busy" @click="close" title="关闭" aria-label="关闭">
          <AppIcon name="x" :size="16" />
        </button>
      </header>
      <div class="dialog-body modal-body">
        <div class="form-group">
          <label for="current-master-password">当前密码</label>
          <input id="current-master-password" v-model="form.oldPassword" type="password" autocomplete="current-password" placeholder="请输入当前密码" :disabled="busy" />
        </div>
        <div class="form-group">
          <label for="new-master-password">新密码</label>
          <input id="new-master-password" v-model="form.newPassword" type="password" autocomplete="new-password" placeholder="至少 6 位" :disabled="busy" />
        </div>
        <div class="form-group">
          <label for="confirm-master-password">确认新密码</label>
          <input id="confirm-master-password" v-model="form.confirmPassword" type="password" autocomplete="new-password" placeholder="再次输入新密码" :disabled="busy" />
        </div>
        <p v-if="err" class="dialog-err" role="alert">{{ err }}</p>
      </div>
      <footer class="dialog-footer modal-foot">
        <button type="button" class="btn btn-secondary btn-ghost" :disabled="busy" @click="close">取消</button>
        <button type="submit" class="btn btn-primary" :disabled="busy">{{ busy ? '修改中…' : '修改' }}</button>
      </footer>
    </form>
  </div>
</template>

<style scoped>
.password-overlay { z-index: 1100; }
.masterpw-dialog { width: min(440px, calc(100vw - 32px)); background: var(--stage-bg); }
.masterpw-dialog .modal-body { padding-inline: 20px; }
.masterpw-dialog .form-group { margin: 0; }
</style>
