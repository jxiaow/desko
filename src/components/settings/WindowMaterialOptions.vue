<script setup lang="ts">
import { ref } from 'vue'
import { chooseWindowMaterial, windowMaterial, WINDOW_MATERIALS } from '../../services/windowMaterial'
import { useToastStore } from '../../stores/toast'

const saving = ref(false)
const toast = useToastStore()

async function select(material: typeof windowMaterial.value) {
  if (saving.value || material === windowMaterial.value) return
  saving.value = true
  try {
    await chooseWindowMaterial(material)
  } catch {
    toast.showToast('窗口材质已切换，但未能保存', 'error')
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="panel window-material-options">
    <div class="setting-info">
      <h4 class="setting-name">窗口材质</h4>
      <span class="setting-desc">Windows 11 优先使用云母效果，不支持时自动切换</span>
    </div>
    <div class="seg" role="group" aria-label="窗口材质">
      <button v-for="item in WINDOW_MATERIALS" :key="item.id" type="button"
        :class="{ on: windowMaterial === item.id }" :aria-pressed="windowMaterial === item.id"
        :disabled="saving" @click="select(item.id)">{{ item.label }}</button>
    </div>
  </div>
</template>

<style scoped>
.window-material-options { display: flex; align-items: center; gap: 12px; padding: 13px 14px; }
h4 { margin: 0; }
@media (max-width: 520px) {
  .window-material-options { flex-direction: column; align-items: flex-start; }
}
</style>
