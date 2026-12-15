<script setup lang="ts">
import { computed } from 'vue'
import { isProtected, libraryRoot } from './analysis'
import OptionSelect from '../shared/OptionSelect.vue'
import type { ManualItem } from '../../services/api/disk'
const props = defineProps<{ item: ManualItem; busy: boolean }>()
const emit = defineEmits<{ action: [name:string, item:ManualItem] }>()
// Hide known protected paths up front. The native preflight checks every descendant.
const protectedPath = computed(() => props.item.protected || isProtected(props.item.path) || ('folder' in props.item.target && libraryRoot(props.item.path)))
const options = computed(() => [
  { value:'', label:'操作', disabled:true },
  { value:'reveal', label:'打开所在位置' },
  ...protectedPath.value ? [] : [{ value:'queue', label:'加入回收列表' },
  { value:'recycle', label:'移入回收站' }, { value:'delete', label:'永久删除' }],
  { value:'ignore', label:'本次忽略' }
])
</script>
<template>
  <OptionSelect model-value="" :options="options" :disabled="busy" :aria-label="'操作 '+item.path"
    :menu-width="170" @update:model-value="emit('action', String($event), item)"/>
</template>
