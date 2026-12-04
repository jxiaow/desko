<script setup lang="ts">
import type { BypassTarget } from '../../services/api/bypass'
import { flagsOf, hostOf, verdictClass, verdictLabel } from './bypassView'
import { useEscapeClose } from '../../composables/useEscapeClose'
import AppIcon from '../shared/AppIcon.vue'
import BypassTargetDetail from './BypassTargetDetail.vue'

const props = defineProps<{
  target: BypassTarget
  note: string
  busy: boolean
}>()
const emit = defineEmits<{ close: []; edit: [value: string]; recheck: []; remove: []; configure: [] }>()
useEscapeClose(() => { if (!props.busy) emit('close') }, undefined, { afterTarget: true })
</script>

<template>
  <section class="detail-dialog" aria-label="直连详情">
    <div class="inline-head">
      <h3 class="detail-target mono">{{ hostOf(target) }}</h3>
      <button class="dialog-close" type="button" title="关闭" :disabled="busy" @click="emit('close')">
        <AppIcon name="x" :size="16" />
      </button>
    </div>
    <div class="inline-body">
      <div class="detail-head">
        <span class="badge" :class="verdictClass(target.verdict)">{{ verdictLabel(target.verdict) }}</span>
        <span v-for="f in flagsOf(target)" :key="f.label" class="badge" :class="f.cls" :title="f.tip">{{ f.label }}</span>
      </div>
      <BypassTargetDetail :target="target" :note="note" :busy="busy" @edit="emit('edit', $event)" />
    </div>
    <div class="inline-actions">
      <button class="btn-secondary danger" type="button" :disabled="busy" @click="emit('remove')">
        <AppIcon name="trash" :size="13" />
        移出清单
      </button>
      <button class="btn-secondary" type="button" :disabled="busy" @click="emit('configure')">更换直连出口</button>
      <button class="btn-primary" type="button" :disabled="busy" @click="emit('recheck')">
        <AppIcon name="refresh" :size="13" />
        重新探测
      </button>
    </div>
  </section>
</template>

<style scoped>
.detail-dialog { display: grid; gap: 8px; padding: 12px 16px; border-top: 1px solid var(--border); background: var(--head-bg); }
.inline-head, .inline-actions, .detail-head { display: flex; align-items: center; gap: 8px; }
.inline-head { justify-content: space-between; }
.inline-head h3 { margin: 0; font-size: 13px; font-weight: 600; overflow-wrap: anywhere; }
.inline-head .dialog-close { width: 24px; height: 24px; }
.inline-body { display: grid; gap: 8px; }
.inline-actions { justify-content: flex-end; }
.inline-actions > button { height: 28px; padding-inline: 8px; white-space: nowrap; }
.inline-actions .danger { background: var(--danger-bg); color: var(--danger); }
</style>
