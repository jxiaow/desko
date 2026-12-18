<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import { enabledModules } from '../../modules/state'
import type { ModuleId } from '../../modules/registry'
import { diskAlerts } from '../../services/diskMonitor'
import AppIcon from '../shared/AppIcon.vue'
import PopoverMenu from '../shared/PopoverMenu.vue'

const router = useRouter()
const open = ref(false)
const anchor = ref<HTMLButtonElement | null>(null)

const liveModules = computed(() => enabledModules.value.filter((m) => m.live?.()))
const lowDrives = computed(() => diskAlerts.value.low)
const diskError = computed(() => diskAlerts.value.error ?? '')

const hasAlert = computed(() => lowDrives.value.length > 0 || Boolean(diskError.value))
const visible = computed(() => liveModules.value.length > 0 || hasAlert.value)

const badgeText = computed(() => {
  if (lowDrives.value.length > 0) {
    return lowDrives.value.length === 1 ? `${lowDrives.value[0]} 空间不足` : `${lowDrives.value.length} 盘空间不足`
  }
  if (diskError.value) return '磁盘监控异常'
  if (liveModules.value.length === 1) return `${liveModules.value[0].title}运行中`
  return `${liveModules.value.length} 项服务运行`
})

const badgeTitle = computed(() => {
  const parts: string[] = []
  if (liveModules.value.length) {
    parts.push(`运行中：${liveModules.value.map((m) => m.title).join('、')}`)
  }
  if (lowDrives.value.length) {
    parts.push(`低空间预警：${lowDrives.value.join('、')}`)
  }
  if (diskError.value) {
    parts.push(`磁盘监控异常：${diskError.value}`)
  }
  return parts.join(' · ') || '后台服务与系统状态'
})

function goModule(id: ModuleId) {
  open.value = false
  void router.push({ name: id })
}
</script>

<template>
  <template v-if="visible">
    <button
      ref="anchor"
      class="sys-status-pill"
      :class="{ 'is-alert': hasAlert, 'is-open': open }"
      type="button"
      :title="badgeTitle"
      :aria-label="badgeTitle"
      aria-haspopup="dialog"
      :aria-expanded="open"
      @click="open = !open"
      @dblclick.stop
    >
      <span class="sys-pill-dot" :class="{ 'is-alert': hasAlert }" aria-hidden="true"></span>
      <span class="sys-pill-label">{{ badgeText }}</span>
    </button>

    <PopoverMenu
      v-if="open"
      :anchor="anchor"
      align="end"
      :width="268"
      role="dialog"
      aria-label="运行态与系统提醒"
      @close="open = false"
    >
      <div class="sys-panel">
        <div class="sys-panel-title">运行态与系统提醒</div>

        <div v-if="liveModules.length" class="sys-group">
          <div class="sys-group-label">后台运行中</div>
          <button
            v-for="m in liveModules"
            :key="m.id"
            class="sys-row"
            type="button"
            @click="goModule(m.id)"
          >
            <span class="sys-row-dot is-live" aria-hidden="true"></span>
            <AppIcon :name="m.icon" :size="14" />
            <span class="sys-row-name">{{ m.title }}</span>
            <span class="sys-row-meta">运行中</span>
            <AppIcon class="sys-row-arrow" name="arrowRight" :size="12" />
          </button>
        </div>

        <div v-if="hasAlert" class="sys-group">
          <div class="sys-group-label">磁盘提醒</div>
          <button
            v-for="drive in lowDrives"
            :key="drive"
            class="sys-row"
            type="button"
            @click="goModule('disk')"
          >
            <span class="sys-row-dot is-warn" aria-hidden="true"></span>
            <AppIcon name="disk" :size="14" />
            <span class="sys-row-name">{{ drive }} 空间不足</span>
            <span v-if="diskAlerts.limits[drive]" class="sys-row-meta">
              &lt; {{ diskAlerts.limits[drive] }} GB
            </span>
            <AppIcon class="sys-row-arrow" name="arrowRight" :size="12" />
          </button>
          <button
            v-if="diskError"
            class="sys-row"
            type="button"
            @click="goModule('disk')"
          >
            <span class="sys-row-dot is-error" aria-hidden="true"></span>
            <AppIcon name="alert" :size="14" />
            <span class="sys-row-name">磁盘监控读取失败</span>
            <AppIcon class="sys-row-arrow" name="arrowRight" :size="12" />
          </button>
        </div>
      </div>
    </PopoverMenu>
  </template>
</template>

<style scoped>
.sys-status-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 24px;
  padding: 0 9px;
  margin-right: 4px;
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  color: var(--text-secondary);
  background: var(--chip-bg);
  font: inherit;
  font-size: var(--text-xs);
  font-variant-numeric: tabular-nums;
  cursor: pointer;
  pointer-events: auto;
  transition: border-color 140ms var(--ease-out, ease), color 140ms var(--ease-out, ease);
}

.sys-status-pill:hover,
.sys-status-pill.is-open {
  border-color: var(--border-hi);
  color: var(--text);
}

.sys-status-pill.is-alert {
  border-color: var(--warning);
  color: var(--text);
}

.sys-pill-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--ok);
  flex-shrink: 0;
}

.sys-pill-dot.is-alert {
  background: var(--warning);
}

.sys-pill-label {
  white-space: nowrap;
}

.sys-panel {
  padding: 10px 10px 10px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.sys-panel-title {
  padding: 0 4px;
  color: var(--text);
  font-size: 12.5px;
  font-weight: var(--weight-semibold);
}

.sys-group {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.sys-group-label {
  padding: 2px 4px;
  color: var(--text-3);
  font-size: 11px;
}

.sys-row {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 7px 8px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  background: transparent;
  color: var(--text);
  font: inherit;
  font-size: 12px;
  text-align: left;
  cursor: pointer;
  transition: background-color 140ms var(--ease-out, ease), border-color 140ms var(--ease-out, ease);
}

.sys-row:hover {
  background: var(--hover-bg);
  border-color: var(--border);
}

.sys-row-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
}

.sys-row-dot.is-live {
  background: var(--ok);
}

.sys-row-dot.is-warn {
  background: var(--warning);
}

.sys-row-dot.is-error {
  background: var(--danger);
}

.sys-row-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sys-row-meta {
  color: var(--text-muted);
  font-size: 11px;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.sys-row-arrow {
  flex-shrink: 0;
  color: var(--text-muted);
  opacity: 0.7;
}
</style>
