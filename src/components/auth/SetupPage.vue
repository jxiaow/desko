<script setup lang="ts">
import { ref } from 'vue'
import { useAuthStore } from '../../stores/auth'
import AuthLandscape from './AuthLandscape.vue'
import BrandLogo from '../shared/BrandLogo.vue'
import AppIcon from '../shared/AppIcon.vue'

const emit = defineEmits<{ setupComplete: [] }>()
const { setupMasterPassword } = useAuthStore()

const setupPwd = ref('')
const setupPwd2 = ref('')
const setupErr = ref('')
const setupBusy = ref(false)
const revealPwd = ref(false)
const revealPwd2 = ref(false)

const doSetup = async () => {
  if (setupBusy.value) return
  setupErr.value = ''
  if (setupPwd.value.length < 6) {
    setupErr.value = '主密码至少需要 6 位'
    return
  }
  if (setupPwd.value !== setupPwd2.value) {
    setupErr.value = '两次输入的主密码不一致'
    return
  }
  setupBusy.value = true
  try {
    await setupMasterPassword(setupPwd.value, () => emit('setupComplete'))
  } catch (e: any) {
    setupErr.value = e.message || '设置失败'
  } finally {
    setupBusy.value = false
  }
}
</script>

<template>
  <main class="setup-page auth-page">
    <AuthLandscape />
    <section class="setup-stack">
      <header class="setup-header">
        <span class="brand-mark setup-brand" aria-hidden="true"><BrandLogo /></span>
        <h1>初始化案头 Desko</h1>
        <p>为本地加密库设置主密码（至少 6 位）</p>
      </header>

      <form class="setup-form" :aria-busy="setupBusy" @submit.prevent="doSetup">
        <div>
          <label class="setup-label" for="setup-password">主密码</label>
          <div class="auth-password-field">
            <input
              id="setup-password"
              v-model="setupPwd"
              class="setup-input"
              :type="revealPwd ? 'text' : 'password'"
              placeholder="至少 6 位字符..."
              autocomplete="new-password"
              autofocus
              @input="setupErr = ''"
            />
            <button
              type="button"
              :aria-label="revealPwd ? '隐藏密码' : '显示密码'"
              :data-tip="revealPwd ? '隐藏密码' : '显示密码'"
              @click="revealPwd = !revealPwd"
            >
              <AppIcon :name="revealPwd ? 'eyeOff' : 'eye'" />
            </button>
          </div>
        </div>
        <div>
          <label class="setup-label" for="setup-confirm">再次输入主密码</label>
          <div class="auth-password-field">
            <input
              id="setup-confirm"
              v-model="setupPwd2"
              class="setup-input"
              :type="revealPwd2 ? 'text' : 'password'"
              placeholder="再次输入以确认..."
              autocomplete="new-password"
              @input="setupErr = ''"
            />
            <button
              type="button"
              :aria-label="revealPwd2 ? '隐藏确认密码' : '显示确认密码'"
              :data-tip="revealPwd2 ? '隐藏确认密码' : '显示确认密码'"
              @click="revealPwd2 = !revealPwd2"
            >
              <AppIcon :name="revealPwd2 ? 'eyeOff' : 'eye'" />
            </button>
          </div>
        </div>
        <p class="setup-note">主密码在本机设置，用于加密本地数据。<strong>遗忘后无法找回</strong>，请妥善保管。</p>
        <button class="setup-submit auth-submit" type="submit" :disabled="setupBusy">
          {{ setupBusy ? '正在设置…' : '设置主密码并继续' }}
        </button>
        <div class="setup-error-slot auth-error-slot" aria-live="polite"><span class="setup-error">{{ setupErr }}</span></div>
      </form>
    </section>
  </main>
</template>

<style scoped>
.setup-stack { width: min(360px, 92%); display: grid; gap: 16px; padding-bottom: 20px; }
.setup-header {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  margin-bottom: 4px;
  text-align: center;
}
.setup-brand { width: 44px; height: 44px; border-radius: 12px; font-size: 19px; }
.setup-header h1 { font-size: 18px; font-weight: 600; letter-spacing: -0.02em; }
.setup-header p { color: var(--text-secondary); font-size: 13px; }
.setup-form { display: grid; gap: 16px; }
.setup-label { display: block; margin-bottom: 5px; font-size: var(--text-label); font-weight: 500; color: var(--text-secondary); }
.setup-note {
  padding: 9px 12px;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 8px;
  font-size: 12px;
  line-height: 1.55;
  color: var(--text-secondary);
}
.setup-note strong { color: var(--warning); font-weight: 500; }
</style>
