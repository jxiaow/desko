<script setup lang="ts">
import { computed, ref } from 'vue'
import OptionSelect from '../../components/shared/OptionSelect.vue'
import { errText } from '../../services/api/backup'
import { agyQuotaIntervals, agyQuotaSettings, agyQuotaThresholds, saveAgyQuotaSettings } from '../../services/api/antigravity'
import { useToastStore } from '../../stores/toast'

const saving = ref(false)
const toast = useToastStore()
const intervals = computed(() => agyQuotaIntervals.map(value => ({ value, label: value ? `${value} 分钟` : '不自动' })))
const thresholds = computed(() => agyQuotaThresholds.map(value => ({ value, label: `剩余 ${value}%` })))

async function save(interval: number, threshold: number) {
  if (saving.value) return
  saving.value = true
  try { await saveAgyQuotaSettings(interval, threshold) }
  catch (error) { toast.showToast(errText(error), 'error') }
  finally { saving.value = false }
}
</script>

<template>
  <div>
    <h4 class="settings-section-label">配额</h4>
    <div class="group-content">
      <div class="setting-item">
        <div class="setting-info"><span class="setting-name">自动刷新</span><span class="setting-desc">账号页可见时更新已保存账号的额度，桌面挂件开启时更新当前账号的额度。</span></div>
        <OptionSelect :model-value="agyQuotaSettings.interval" :options="intervals" :disabled="saving"
          aria-label="AGY 配额自动刷新" @update:model-value="save(Number($event), agyQuotaSettings.threshold)" />
      </div>
      <div class="setting-item">
        <div class="setting-info"><span class="setting-name">低额度预警</span><span class="setting-desc">任一模型组额度达到阈值时提醒</span></div>
        <OptionSelect :model-value="agyQuotaSettings.threshold" :options="thresholds" :disabled="saving"
          aria-label="AGY 低额度预警" @update:model-value="save(agyQuotaSettings.interval, Number($event))" />
      </div>
    </div>
  </div>
</template>
