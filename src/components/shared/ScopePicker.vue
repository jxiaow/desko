<script setup lang="ts">
import { computed, nextTick, onDeactivated, ref, useId, watch } from 'vue'
import PopoverMenu from './PopoverMenu.vue'
import AppIcon from './AppIcon.vue'

export interface ScopeEnvironmentOption {
  value: string
  label: string
  shortLabel?: string
}

export interface ScopeDirectoryOption {
  value: string
  name: string
  path?: string
  environment?: string
  envLabel?: string
  metric?: string
  special?: boolean
}

const props = withDefaults(defineProps<{
  environment: string
  directory: string
  environments: ScopeEnvironmentOption[]
  directories: ScopeDirectoryOption[]
  allLabel?: string
  allDirectoryLabel?: string
  allMetric?: string
  ariaLabel?: string
  fullWidth?: boolean
  matchWidth?: boolean
  disabled?: boolean
  searchable?: boolean
  menuWidth?: number
}>(), {
  allDirectoryLabel: '全部目录',
  ariaLabel: '筛选范围',
  fullWidth: false,
  matchWidth: undefined,
  disabled: false,
  searchable: true,
  menuWidth: 340,
})

const emit = defineEmits<{
  change: [payload: { environment: string; directory: string }]
}>()

const anchor = ref<HTMLButtonElement | null>(null)
const searchInput = ref<HTMLInputElement | null>(null)
const open = ref(false)
const query = ref('')
const menuId = useId()

const shouldMatchWidth = computed(() => props.matchWidth ?? props.fullWidth)
const multiEnv = computed(() => props.environments.length > 1)
const hasFilter = computed(() => Boolean(props.directory || (multiEnv.value && props.environment)))

const activeEnvOption = computed(() =>
  props.environments.find(item => item.value === props.environment))

const activeDirOption = computed(() =>
  props.directories.find(item =>
    item.value === props.directory
    && (!props.environment || !item.environment || item.environment === props.environment))
  ?? props.directories.find(item => item.value === props.directory))

const showSearch = computed(() => {
  if (!props.searchable) return false
  const normalCount = props.directories.filter(item => !item.special).length
  return normalCount >= 5
})

const filteredDirectories = computed(() => {
  const needle = query.value.trim().toLowerCase()
  if (!needle) return props.directories
  return props.directories.filter(item =>
    !item.special
    && (item.name.toLowerCase().includes(needle)
      || (item.path?.toLowerCase().includes(needle) ?? false)
      || (item.envLabel?.toLowerCase().includes(needle) ?? false)))
})

const envCrumb = computed(() => {
  if (!multiEnv.value) return ''
  if (props.environment) {
    return activeEnvOption.value?.shortLabel || activeEnvOption.value?.label || props.environment
  }
  if (activeDirOption.value?.envLabel) {
    return activeDirOption.value.envLabel
  }
  return ''
})

const mainCrumb = computed(() => {
  if (props.directory) return activeDirOption.value?.name || props.directory
  if (multiEnv.value && props.environment) return props.allDirectoryLabel
  return props.allLabel || (multiEnv.value ? '全部范围' : props.allDirectoryLabel)
})

const triggerTitle = computed(() => {
  const parts: string[] = []
  if (props.environment) parts.push(activeEnvOption.value?.label || props.environment)
  if (props.directory) parts.push(activeDirOption.value?.path || activeDirOption.value?.name || props.directory)
  return parts.length ? parts.join(' · ') : (props.allLabel || (multiEnv.value ? '全部范围' : props.allDirectoryLabel))
})

function close(restoreFocus = false) {
  if (restoreFocus || document.getElementById(menuId)?.contains(document.activeElement)) {
    anchor.value?.focus({ preventScroll: true })
  }
  open.value = false
  query.value = ''
}

async function toggle() {
  if (props.disabled) return
  if (open.value) {
    close(true)
    return
  }
  query.value = ''
  open.value = true
  await nextTick()
  if (showSearch.value) searchInput.value?.focus({ preventScroll: true })
}

function pickEnvironment(value: string) {
  if (value === props.environment && !props.directory) return
  emit('change', { environment: value, directory: '' })
}

function pickDirectory(item?: ScopeDirectoryOption) {
  if (!item) {
    emit('change', { environment: props.environment, directory: '' })
    close(true)
    return
  }
  const nextEnv = item.environment !== undefined && !props.environment
    ? item.environment
    : props.environment
  emit('change', { environment: nextEnv, directory: item.value })
  close(true)
}

function clearScope(event: MouseEvent) {
  event.stopPropagation()
  emit('change', { environment: '', directory: '' })
  if (open.value) close(true)
}

watch(() => props.disabled, disabled => { if (disabled) close() })
onDeactivated(() => { open.value = false; query.value = '' })
</script>

<template>
  <button
    ref="anchor"
    type="button"
    class="scope-trigger"
    :class="{ full: fullWidth, active: hasFilter, open }"
    :disabled="disabled"
    :aria-label="ariaLabel"
    :title="triggerTitle"
    aria-haspopup="menu"
    :aria-controls="open ? menuId : undefined"
    :aria-expanded="open"
    @click="toggle"
  >
    <span class="scope-trigger-left">
      <AppIcon class="scope-icon" :name="directory ? 'folder' : 'all'" :size="13" />
      <span class="scope-crumb">
        <template v-if="envCrumb && (directory || environment)">
          <span class="scope-crumb-env">{{ envCrumb }}</span>
          <span class="scope-crumb-sep" aria-hidden="true">/</span>
        </template>
        <span class="scope-crumb-main">{{ mainCrumb }}</span>
      </span>
    </span>
    <span
      v-if="hasFilter"
      class="scope-clear"
      role="button"
      tabindex="-1"
      title="重置筛选"
      aria-label="重置筛选"
      @click="clearScope"
    >
      <AppIcon name="x" :size="10" />
    </span>
    <AppIcon v-else class="scope-chev" :class="{ up: open }" name="chevDown" :size="12" />
  </button>

  <PopoverMenu
    v-if="open && anchor"
    :anchor="anchor"
    :width="shouldMatchWidth ? undefined : menuWidth"
    :match-width="shouldMatchWidth"
    :max-height="360"
    modal
    align="start"
    panel-class="scope-popover"
    :panel-id="menuId"
    @close="close()"
  >
    <div v-if="multiEnv || showSearch" class="scope-pop-head">
      <div v-if="multiEnv" class="scope-env-seg" role="group" aria-label="环境">
        <button
          type="button"
          class="scope-env-btn"
          :class="{ on: !environment }"
          :aria-pressed="!environment"
          @click="pickEnvironment('')"
        >
          全部环境
        </button>
        <button
          v-for="env in environments"
          :key="env.value"
          type="button"
          class="scope-env-btn"
          :class="{ on: environment === env.value }"
          :aria-pressed="environment === env.value"
          :title="env.label"
          @click="pickEnvironment(env.value)"
        >
          {{ env.shortLabel || env.label }}
        </button>
      </div>
      <label v-if="showSearch" class="scope-search">
        <AppIcon name="search" :size="12" />
        <input
          ref="searchInput"
          v-model="query"
          type="text"
          aria-label="搜索目录"
          placeholder="筛选目录名或路径…"
        />
      </label>
    </div>

    <div class="scope-pop-list">
      <button
        v-if="!query.trim()"
        type="button"
        role="menuitemradio"
        class="pop-item scope-item"
        :class="{ on: !directory }"
        :aria-checked="!directory"
        @click="pickDirectory()"
      >
        <AppIcon class="scope-item-ic" name="all" :size="13" />
        <span class="scope-item-body">
          <span class="scope-item-name">{{ allDirectoryLabel }}</span>
        </span>
        <span v-if="allMetric" class="scope-item-metric">{{ allMetric }}</span>
        <AppIcon v-if="!directory" class="scope-item-check" name="check" :size="12" />
      </button>

      <button
        v-for="item in filteredDirectories"
        :key="`${item.environment ?? ''}::${item.value}`"
        type="button"
        role="menuitemradio"
        class="pop-item scope-item"
        :class="{ on: directory === item.value && (!item.environment || !environment || item.environment === environment) }"
        :aria-checked="directory === item.value && (!item.environment || !environment || item.environment === environment)"
        :title="item.path || item.name"
        @click="pickDirectory(item)"
      >
        <AppIcon class="scope-item-ic" :name="item.special ? 'filter' : 'folder'" :size="13" />
        <span class="scope-item-body">
          <span class="scope-item-top">
            <span class="scope-item-name">{{ item.name }}</span>
            <span v-if="multiEnv && !environment && item.envLabel" class="scope-env-badge">{{ item.envLabel }}</span>
          </span>
          <span v-if="item.path" class="scope-item-path">{{ item.path }}</span>
        </span>
        <span v-if="item.metric" class="scope-item-metric">{{ item.metric }}</span>
        <AppIcon
          v-if="directory === item.value && (!item.environment || !environment || item.environment === environment)"
          class="scope-item-check"
          name="check"
          :size="12"
        />
      </button>

      <div v-if="query.trim() && !filteredDirectories.length" class="scope-empty">没有匹配的目录</div>
    </div>
  </PopoverMenu>
</template>

<style scoped>
.scope-trigger {
  height: 28px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 0 9px 0 10px;
  min-width: 108px;
  max-width: 260px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  background: var(--fill);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: var(--text-xs);
  font-weight: 500;
  cursor: pointer;
  transition: background-color var(--transition), border-color var(--transition), color var(--transition);
}
.scope-trigger.full {
  width: 100%;
  max-width: 100%;
  justify-content: space-between;
}
.scope-trigger:hover:not(:disabled) {
  background: var(--hover);
  color: var(--text);
}
.scope-trigger.open {
  background: var(--surface);
  border-color: var(--border-strong);
  color: var(--text);
}
.scope-trigger.active {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--text-brand);
}
.scope-trigger:focus-visible {
  outline: none;
  box-shadow: var(--focus-ring);
}
.scope-trigger:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.scope-trigger-left {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  flex: 1;
}
.scope-icon {
  flex-shrink: 0;
  opacity: 0.72;
}
.scope-trigger.active .scope-icon { opacity: 0.95; }

.scope-crumb {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
  overflow: hidden;
}
.scope-crumb-env {
  flex-shrink: 0;
  color: var(--text-muted);
  font-weight: 400;
}
.scope-trigger.active .scope-crumb-env {
  color: var(--text-brand);
  opacity: 0.76;
}
.scope-crumb-sep {
  flex-shrink: 0;
  color: var(--text-faint);
  font-size: 11px;
}
.scope-crumb-main {
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.scope-clear {
  width: 16px;
  height: 16px;
  border-radius: var(--radius-pill);
  display: inline-grid;
  place-items: center;
  flex-shrink: 0;
  opacity: 0.7;
  transition: background-color var(--transition), opacity var(--transition);
}
.scope-clear:hover {
  opacity: 1;
  background: var(--hover);
}
.scope-chev {
  flex-shrink: 0;
  opacity: 0.55;
  transition: transform var(--transition);
}
.scope-chev.up { transform: rotate(180deg); }

/* 浮层内部 */
.scope-pop-head {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 4px 4px 6px;
  margin-bottom: 4px;
  border-bottom: 1px solid var(--border-subtle);
}
.scope-env-seg {
  display: flex;
  flex-wrap: wrap;
  gap: 2px;
  padding: 2px;
  border-radius: var(--radius-sm);
  background: var(--fill);
}
.scope-env-btn {
  flex: 1 1 auto;
  min-width: 0;
  height: 24px;
  padding: 0 8px;
  border: 0;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--text-secondary);
  font: inherit;
  font-size: var(--text-xs);
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  cursor: pointer;
  transition: background-color var(--transition), color var(--transition);
}
.scope-env-btn:hover { color: var(--text); }
.scope-env-btn.on {
  background: var(--surface);
  color: var(--text);
  box-shadow: var(--shadow-card);
}

.scope-search {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 28px;
  padding: 0 8px;
  border-radius: var(--radius-sm);
  background: var(--sunken);
  border: 1px solid var(--border);
  color: var(--text-muted);
}
.scope-search:focus-within { border-color: var(--accent); }
.scope-search input {
  flex: 1;
  min-width: 0;
  border: 0;
  background: transparent;
  color: var(--text);
  font: inherit;
  font-size: var(--text-xs);
  outline: none;
}
.scope-search input::placeholder { color: var(--text-faint); }

.scope-pop-list {
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.scope-item {
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  white-space: normal;
}
.scope-item.on {
  color: var(--text-brand);
  background: var(--accent-soft);
}
.scope-item-ic {
  flex-shrink: 0;
  opacity: 0.65;
}
.scope-item.on .scope-item-ic { opacity: 1; }
.scope-item-body {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.scope-item-top {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.scope-item-name {
  min-width: 0;
  font-size: var(--text-xs);
  font-weight: 500;
  color: var(--text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.scope-item.on .scope-item-name { color: var(--text-brand); }
.scope-item-path {
  font-size: 11px;
  font-family: var(--font-mono);
  color: var(--text-faint);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.scope-item.on .scope-item-path {
  color: var(--text-brand);
  opacity: 0.72;
}
.scope-env-badge {
  flex-shrink: 0;
  font-size: 10px;
  font-weight: 500;
  padding: 1px 5px;
  border-radius: var(--radius-xs);
  background: var(--badge-cat-bg);
  color: var(--badge-cat-text);
}
.scope-item.on .scope-env-badge {
  background: var(--accent-soft);
  color: var(--text-brand);
}
.scope-item-metric {
  flex-shrink: 0;
  font-size: 11px;
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
  color: var(--text-muted);
}
.scope-item.on .scope-item-metric { color: var(--text-brand); }
.scope-item-check { flex-shrink: 0; }
.scope-empty {
  padding: 14px 10px;
  text-align: center;
  font-size: var(--text-xs);
  color: var(--text-muted);
}
</style>
