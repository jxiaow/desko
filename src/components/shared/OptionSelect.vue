<script setup lang="ts">
/* 触发钮沿用 .select 的 28px 控件样式，菜单使用 PopoverMenu。 */
import { nextTick, onDeactivated, ref, useId, watch } from 'vue'
import PopoverMenu from './PopoverMenu.vue'
import AppIcon from './AppIcon.vue'

defineOptions({ inheritAttrs: false })

export interface OptionItem {
  value: string | number
  label: string
  title?: string
  disabled?: boolean
}

const props = defineProps<{
  modelValue: string | number
  options: OptionItem[]
  disabled?: boolean
  matchWidth?: boolean
  /** 菜单独立于触发钮的定宽，长选项名不必跟着窄钮一起省略 */
  menuWidth?: number
}>()

const emit = defineEmits<{ 'update:modelValue': [value: string | number]; open: [] }>()

const anchor = ref<HTMLButtonElement | null>(null)
const open = ref(false)
const menuId = useId()

const currentLabel = () =>
  props.options.find((option) => option.value === props.modelValue)?.label ?? ''

function menuItems() {
  return Array.from(document.getElementById(menuId)?.querySelectorAll<HTMLButtonElement>('button:not(:disabled)') ?? [])
}

function close(restoreFocus = false) {
  if (restoreFocus || document.getElementById(menuId)?.contains(document.activeElement)) {
    anchor.value?.focus({ preventScroll: true })
  }
  open.value = false
}

async function show(last = false) {
  if (props.disabled || open.value) return
  emit('open')
  open.value = true
  await nextTick()
  const items = menuItems()
  const selected = items.find(item => item.getAttribute('aria-checked') === 'true')
  const target = selected ?? (last ? items[items.length - 1] : items[0])
  target?.focus()
}

function navigate(event: KeyboardEvent) {
  if (event.key === 'Tab') {
    close(true)
    return
  }
  if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return
  event.preventDefault()
  const items = menuItems()
  const index = items.findIndex(item => item === document.activeElement)
  const last = items.length - 1
  if (event.key === 'Home') items[0]?.focus()
  else if (event.key === 'End') items[last]?.focus()
  else if (event.key === 'ArrowDown') items[index === last ? 0 : index + 1]?.focus()
  else items[index > 0 ? index - 1 : last]?.focus()
}

function pick(value: string | number) {
  close(true)
  if (value !== props.modelValue) emit('update:modelValue', value)
}

watch(() => props.disabled, disabled => { if (disabled) close() })
onDeactivated(() => { open.value = false })
</script>

<template>
  <button
    ref="anchor"
    v-bind="$attrs"
    type="button"
    class="select opt-trigger"
    :disabled="disabled"
    aria-haspopup="menu"
    :aria-controls="open ? menuId : undefined"
    :aria-expanded="open"
    @click="open ? close() : show()"
    @keydown.down.prevent="show()"
    @keydown.up.prevent="show(true)"
  >
    <span class="opt-value">{{ currentLabel() }}</span>
    <AppIcon class="opt-chev" :class="{ up: open }" name="chevDown" :size="12" />
  </button>
  <PopoverMenu v-if="open && anchor" :anchor="anchor" :width="menuWidth" :match-width="matchWidth" :max-height="320"
    modal align="start" :panel-id="menuId" @keydown="navigate" @close="close()">
    <button
      v-for="o in options"
      :key="o.value"
      type="button"
      role="menuitemradio"
      tabindex="-1"
      :disabled="o.disabled"
      :aria-checked="o.value === modelValue"
      :title="o.title ?? o.label"
      class="pop-item opt-item"
      :class="{ on: o.value === modelValue }"
      @click="pick(o.value)"
    >
      <span>{{ o.label }}</span>
      <AppIcon v-if="o.value === modelValue" class="opt-check" name="check" :size="12" />
    </button>
  </PopoverMenu>
</template>

<style scoped>
.opt-trigger {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 108px;
}
.opt-value {
  flex: 1;
  min-width: 0;
  text-align: left;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.opt-chev {
  flex-shrink: 0;
  opacity: 0.55;
  transition: transform var(--transition);
}
.opt-chev.up { transform: rotate(180deg); }

.opt-item { justify-content: space-between; }
.opt-item > span { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.opt-item.on { color: var(--text-brand); background: var(--accent-soft); font-weight: 500; }
.opt-check { flex-shrink: 0; margin-left: var(--space-3); }
</style>
