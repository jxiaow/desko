<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { usePageActive } from '../../composables/usePageActive'
import { errText } from '../../services/api/backup'
import { entriesApi } from '../../services/api/entries'
import { urlPathsApi } from '../../services/api/urlPaths'
import { normalizeSubPath } from '../../utils/urlPath'
import type { Entry, LocalPath, CreateEntryInput, UpdateEntryInput } from '../../types'
import { useToastStore } from '../../stores/toast'
import EntryPathsEditor from './EntryPathsEditor.vue'
import AppIcon from '../shared/AppIcon.vue'

const pageActive = usePageActive()
const props = defineProps<{
  /** null 表示新建条目 */
  entry: Entry | null
  categories: string[]
}>()

const emit = defineEmits<{
  saved: [id: string]
  busy: [busy: boolean]
  draft: [name: string]
}>()

const toastStore = useToastStore()

const form = ref({
  name: '',
  url: '',
  username: '',
  password: '',
  notes: '',
  category: '',
})

watch(() => form.value.name, name => emit('draft', name))

const nameRef = ref<HTMLInputElement | null>(null)
const categoryRef = ref<HTMLInputElement | null>(null)
const urlRef = ref<HTMLInputElement | null>(null)

type RequiredField = 'name' | 'category' | 'url'
const invalid = ref<Record<RequiredField, boolean>>({ name: false, category: false, url: false })
const fieldRefs: Record<RequiredField, typeof nameRef> = { name: nameRef, category: categoryRef, url: urlRef }

/** 无位移红框微光：先摘类再逼一次重排，连续点击保存也能重播脉冲 */
function flash(el: HTMLInputElement) {
  el.classList.remove('field-alert')
  void el.offsetWidth
  el.classList.add('field-alert')
}

function clearInvalid(key: RequiredField) {
  if (!invalid.value[key]) return
  invalid.value[key] = false
  fieldRefs[key].value?.classList.remove('field-alert')
}

const localPaths = ref<LocalPath[]>([])
const initialForm = ref('')
const initialPaths = ref('[]')
const activePaths = computed(() => localPaths.value.filter(path => !path.isDeleted
  && (!path.isNew || path.path.trim() || path.label.trim())))
const pathValues = () => JSON.stringify(activePaths.value.map(({ id, path, label }) => [id, path, label]))
const dirty = computed(() => JSON.stringify(form.value) !== initialForm.value
  || pathValues() !== initialPaths.value)
const pathsLoading = ref(false)
/** 密码明文只在本次编辑内可见；换条目时收回，不留显示态 */
const showPwd = ref(false)

const showCategoryDropdown = ref(false)
const dropdownRef = ref<HTMLElement | null>(null)
const categoryOptionIndex = ref(-1)
const dropdownPos = ref({ top: 0, left: 0, width: 0, maxHeight: 202 })

const filteredCategories = computed(() => {
  const kw = form.value.category.trim().toLowerCase()
  if (!kw) return props.categories
  return props.categories.filter(c => c.toLowerCase().includes(kw))
})

/** 键入无命中时列表只剩「创建」项；有命中时尾追一项，均可点选或回车落定 */
const showCreateOption = computed(() => {
  const kw = form.value.category.trim()
  return !!kw && !props.categories.some(c => c.toLowerCase() === kw.toLowerCase())
})
const categoryChoices = computed(() => [
  ...filteredCategories.value,
  ...(showCreateOption.value ? [form.value.category.trim()] : []),
])

async function moveCategory(direction: number) {
  if (!showCategoryDropdown.value) onCategoryFocus()
  const count = categoryChoices.value.length
  if (!count) return
  categoryOptionIndex.value = categoryOptionIndex.value < 0
    ? (direction > 0 ? 0 : count - 1)
    : (categoryOptionIndex.value + direction + count) % count
  await nextTick()
  dropdownRef.value?.querySelector<HTMLElement>(`[data-index="${categoryOptionIndex.value}"]`)?.scrollIntoView({ block: 'nearest' })
}

function chooseCategory() {
  const choice = categoryChoices.value[categoryOptionIndex.value]
  if (showCategoryDropdown.value && choice !== undefined && categoryOptionIndex.value < filteredCategories.value.length) selectCategory(choice)
  else commitCategory()
}

function dismissCategory(event: KeyboardEvent) {
  if (!showCategoryDropdown.value) return
  event.preventDefault()
  event.stopPropagation()
  showCategoryDropdown.value = false
}

const selectCategory = (cat: string) => {
  form.value.category = cat
  showCategoryDropdown.value = false
  clearInvalid('category')
}

const commitCategory = () => {
  const kw = form.value.category.trim()
  if (!kw) {
    invalid.value.category = true
    flash(categoryRef.value!)
    return
  }
  const exact = props.categories.find(c => c === kw) ?? props.categories.find(c => c.toLowerCase() === kw.toLowerCase())
  if (exact) form.value.category = exact
  showCategoryDropdown.value = false
  clearInvalid('category')
}

const updateDropdownPos = () => {
  if (categoryRef.value) {
    const rect = categoryRef.value.getBoundingClientRect()
    const below = window.innerHeight - rect.bottom - 10
    const above = rect.top - 10
    const upwards = below < 202 && above > below
    const rows = Math.max(1, Math.min(6, Math.floor(((upwards ? above : below) - 10) / 32)))
    const height = Math.min(rows, Math.max(1, categoryChoices.value.length)) * 32 + 10
    const width = Math.min(rect.width, window.innerWidth - 16)
    const top = upwards ? rect.top - height - 2 : rect.bottom + 2
    dropdownPos.value = {
      top: Math.max(8, Math.min(top, window.innerHeight - height - 8)),
      left: Math.max(8, Math.min(rect.left, window.innerWidth - width - 8)),
      width,
      maxHeight: height,
    }
  }
}

const onCategoryFocus = () => {
  categoryOptionIndex.value = -1
  updateDropdownPos()
  showCategoryDropdown.value = true
}

const onCategoryBlur = () => { showCategoryDropdown.value = false }

// 浮层是 fixed 定位，滚动或缩放后要与输入框重新对齐
onMounted(() => {
  window.addEventListener('scroll', updateDropdownPos, true)
  window.addEventListener('resize', updateDropdownPos)
  nextTick(() => nameRef.value?.focus())
})

onUnmounted(() => {
  window.removeEventListener('scroll', updateDropdownPos, true)
  window.removeEventListener('resize', updateDropdownPos)
})

watch(() => props.entry, async (entry, _previous, onCleanup) => {
  showPwd.value = false
  localPaths.value = []
  initialPaths.value = '[]'
  pathsLoading.value = !!entry
  let stale = false
  onCleanup(() => { stale = true })
  if (entry) {
    form.value = {
      name: entry.name,
      url: entry.url || '',
      username: entry.username || '',
      password: '',
      notes: entry.notes || '',
      category: entry.category || '',
    }
    initialForm.value = JSON.stringify(form.value)
    try {
      const existingPaths = await urlPathsApi.listUrlPaths(entry.id)
      if (stale) return
      localPaths.value = existingPaths.map(p => {
        const normalized = normalizeSubPath(p.path)
        return {
          id: p.id,
          path: normalized ?? p.path,
          label: p.label || '',
          notes: p.notes || '',
          isNew: false,
          isDeleted: false,
          dirty: !!normalized && normalized !== p.path,
        }
      })
      initialPaths.value = pathValues()
    } catch (error) {
      if (!stale) toastStore.showToast(errText(error), 'error')
    } finally {
      if (!stale) pathsLoading.value = false
    }
  } else {
    form.value = { name: '', url: '', username: '', password: '', notes: '', category: '' }
    initialForm.value = JSON.stringify(form.value)
  }
}, { immediate: true })

const busy = ref(false)
let createdId: string | null = null

const save = async () => {
  if (busy.value || pathsLoading.value) return
  const missing = (['name', 'category', 'url'] as const).filter(k => !form.value[k].trim())
  if (missing.length) {
    for (const k of missing) invalid.value[k] = true
    const first = fieldRefs[missing[0]].value!
    flash(first)
    first.focus()
    return
  }

  const paths = activePaths.value
  for (const path of paths) {
    if (!path.dirty && !path.isNew) continue
    const normalized = normalizeSubPath(path.path)
    if (!normalized) {
      toastStore.showToast('请输入有效的子路径，例如 /builds/linux', 'error')
      return
    }
    path.path = normalized
    path.label = path.label.trim()
  }
  const labels = paths.map(p => p.label).filter(Boolean)
  if (labels.length !== new Set(labels).size) {
    toastStore.showToast('路径标签不能重复', 'error')
    return
  }
  const values = paths.map(p => p.path)
  if (values.length !== new Set(values).size) {
    toastStore.showToast('路径不能重复', 'error')
    return
  }

  busy.value = true
  emit('busy', true)
  try {
    let entryId = props.entry?.id ?? createdId

    if (entryId) {
      const input: UpdateEntryInput = {
        name: form.value.name,
        url: form.value.url || undefined,
        username: form.value.username || undefined,
        notes: form.value.notes || undefined,
        category: form.value.category || undefined,
      }
      if (form.value.password) input.password = form.value.password
      await entriesApi.updateEntry(entryId, input)
    } else {
      const input: CreateEntryInput = {
        name: form.value.name,
        url: form.value.url || undefined,
        username: form.value.username || undefined,
        password: form.value.password,
        notes: form.value.notes || undefined,
        category: form.value.category,
      }
      entryId = (await entriesApi.createEntry(input)).id
      createdId = entryId
    }

    for (const p of localPaths.value.filter(p => p.isDeleted && !p.isNew)) {
      await urlPathsApi.deleteUrlPath(p.id)
      localPaths.value = localPaths.value.filter(path => path.id !== p.id)
    }
    for (const p of localPaths.value.filter(p => p.dirty && !p.isDeleted && !p.isNew)) {
      await urlPathsApi.updateUrlPath(p.id, { path: p.path, label: p.label || undefined, notes: p.notes || undefined })
      p.dirty = false
    }
    for (const p of paths.filter(p => p.isNew)) {
      const saved = await urlPathsApi.createUrlPath({ entry_id: entryId, path: p.path, label: p.label || undefined })
      p.id = saved.id
      p.isNew = false
      p.dirty = false
    }

    toastStore.showToast(props.entry ? '已更新' : '已添加')
    emit('saved', entryId)
  } catch (e: any) {
    toastStore.showToast(e.message || '保存失败', 'error')
  } finally {
    busy.value = false
    emit('busy', false)
  }
}

defineExpose({ save, dirty })
</script>

<template>
  <div class="entry-fields" :inert="busy">
    <div class="form-row row-meta">
      <div class="form-group">
        <label for="entry-name">名称 <span class="req">*</span></label>
        <input id="entry-name" ref="nameRef" v-model="form.name" placeholder="例如：GitHub Enterprise" :class="{ 'field-invalid': invalid.name }" @input="clearInvalid('name')" />
      </div>
      <div class="form-group category-group">
        <label for="entry-category">所属分类 <span class="req">*</span></label>
        <div class="category-input-wrapper">
          <input
            ref="categoryRef"
            id="entry-category"
            v-model="form.category"
            role="combobox"
            aria-autocomplete="list"
            aria-controls="entry-category-options"
            :aria-expanded="showCategoryDropdown"
            :aria-activedescendant="showCategoryDropdown && categoryOptionIndex >= 0 ? `entry-category-${categoryOptionIndex}` : undefined"
            placeholder="选择或输入新分类"
            :class="{ 'field-invalid': invalid.category }"
            @focus="onCategoryFocus"
            @blur="onCategoryBlur"
            @input="showCategoryDropdown = true; categoryOptionIndex = -1; updateDropdownPos(); clearInvalid('category')"
            @keydown.down.prevent="moveCategory(1)"
            @keydown.up.prevent="moveCategory(-1)"
            @keydown.enter.prevent="chooseCategory"
            @keydown.esc="dismissCategory"
          />
          <AppIcon class="cat-chevron" name="chevDown" :size="12" />
          <Teleport to="body" :disabled="!pageActive">
            <div
              v-if="showCategoryDropdown"
              id="entry-category-options"
              ref="dropdownRef"
              role="listbox"
              aria-label="所属分类"
              class="category-dropdown-teleported"
              :style="{ top: dropdownPos.top + 'px', left: dropdownPos.left + 'px', width: dropdownPos.width + 'px', maxHeight: dropdownPos.maxHeight + 'px' }"
            >
              <div
                v-for="(cat, index) in filteredCategories"
                :key="cat"
                :id="`entry-category-${index}`"
                :data-index="index"
                role="option"
                :aria-selected="form.category === cat"
                class="category-option"
                :class="{ active: form.category === cat, highlighted: categoryOptionIndex === index }"
                :title="cat"
                @mousedown.prevent="selectCategory(cat)"
              >{{ cat }}</div>
              <div
                v-if="showCreateOption"
                :id="`entry-category-${filteredCategories.length}`"
                :data-index="filteredCategories.length"
                role="option"
                :aria-selected="false"
                class="category-option category-create"
                :class="{ highlighted: categoryOptionIndex === filteredCategories.length }"
                @mousedown.prevent="commitCategory()"
              >创建「{{ form.category.trim() }}」</div>
              <div v-if="!filteredCategories.length && !showCreateOption" class="category-empty">无匹配，键入后回车新建</div>
            </div>
          </Teleport>
        </div>
      </div>
    </div>

    <div class="form-group">
      <label for="entry-url">网址 <span class="req">*</span></label>
      <input id="entry-url" ref="urlRef" v-model="form.url" class="url-mono" :class="{ 'field-invalid': invalid.url }" placeholder="https://..." @input="clearInvalid('url')" />
    </div>

    <div class="form-row cred-row">
      <div class="form-group">
        <label for="entry-username">登录用户名</label>
        <input id="entry-username" class="url-mono" v-model="form.username" />
      </div>
      <div class="form-group">
        <label for="entry-password">登录密码{{ props.entry ? '（留空则不修改）' : '' }}</label>
        <div class="pwd-wrap">
          <input id="entry-password" class="url-mono" v-model="form.password" :type="showPwd ? 'text' : 'password'" />
          <button class="pwd-act" type="button" :title="showPwd ? '隐藏密码' : '显示密码'" @click="showPwd = !showPwd">
            <AppIcon :name="showPwd ? 'eyeOff' : 'eye'" :size="14" />
          </button>
        </div>
      </div>
    </div>

    <EntryPathsEditor :key="String(pathsLoading)" :paths="localPaths" :loading="pathsLoading" />

    <div class="form-group notes-group">
      <label for="entry-notes">备注</label>
      <textarea id="entry-notes" v-model="form.notes" placeholder="可选备注..." rows="2"></textarea>
    </div>
  </div>
</template>

<style scoped>
.entry-fields { display: flex; flex-direction: column; gap: 14px; }
.entry-fields .form-group, .entry-fields .form-row { min-width: 0; margin: 0; }
.entry-fields .form-row { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
.entry-fields input, .entry-fields textarea {
  width: 100%; min-width: 0; height: 30px; padding: 0 10px; border-radius: 7px;
  font-size: 13px; color: var(--text); background: var(--input-bg);
}
.entry-fields label { display: block; font-size: var(--text-label); line-height: 1.5; color: var(--text-secondary); margin-bottom: 6px; }
.entry-fields textarea { height: 60px; padding: 8px 10px; resize: none; }
.url-mono { font-family: var(--font-mono); }
.url-mono::placeholder { font-family: var(--font-ui); }
.req { color: var(--text-secondary); }
.entry-fields input:focus, .entry-fields textarea:focus { border-color: var(--accent); box-shadow: none; }

/* 密码显隐自绘：WebView2 注入的原生 ::-ms-reveal 改不动样式、深色下近乎隐形，只能关掉 */
.pwd-wrap { position: relative; }
.pwd-wrap input { padding-right: 32px; }
.pwd-wrap input::-ms-reveal { display: none; }
.pwd-act {
  position: absolute; right: 4px; top: 50%; transform: translateY(-50%); width: 24px; height: 24px; padding: 0;
  display: grid; place-items: center; border: none; background: none;
  color: var(--text-faint); border-radius: var(--radius-xs); cursor: pointer;
  transition: color var(--transition-fast), background var(--transition-fast);
}
.pwd-act:hover { color: var(--accent); background: var(--hover); }

/* 分类输入带下拉：右侧 chevron 提示可点选 */
.category-input-wrapper { position: relative; }
.category-input-wrapper input { padding-right: 26px; }
.cat-chevron {
  position: absolute; right: 8px; top: 50%; transform: translateY(-50%);
  pointer-events: none; color: var(--text-faint);
}

/* 必填未落：红框常驻 + 无位移辉光脉冲（不碰 border 宽度，零位移） */
.entry-fields input.field-invalid { border-color: var(--danger); }
@keyframes field-alert {
  0% { box-shadow: 0 0 0 0 color-mix(in srgb, var(--danger) 40%, transparent); }
  60% { box-shadow: 0 0 0 5px color-mix(in srgb, var(--danger) 18%, transparent); }
  100% { box-shadow: 0 0 0 6px transparent; }
}
.entry-fields input.field-alert { animation: field-alert 0.5s ease-out 2; }

.category-create { color: var(--accent); }
@media (max-width: 760px) {
  .entry-fields .form-row { grid-template-columns: minmax(0, 1fr); }
  .entry-fields input { height: 32px; }
}
</style>
