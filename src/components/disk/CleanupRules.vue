<script setup lang="ts">
import OptionSelect from "../shared/OptionSelect.vue"
import { onMounted, ref } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { disk, type CleanupRule } from '../../services/api/disk'

const props = defineProps<{ busy: boolean; initialFolder: string }>()
const emit = defineEmits<{ saved: []; saving: [value: boolean] }>()
const rules = ref<CleanupRule[]>([])
const loading = ref(true)
const error = ref('')
const draft = ref<CleanupRule>()
const editing = ref(-1)
const removing = ref(-1)
onMounted(async () => {
  try {
    rules.value = await disk('rules')
    loading.value = false
    if (props.initialFolder && rules.value.length < 32) {
      edit()
      draft.value!.folder = props.initialFolder
    }
  } catch (e) { error.value = String(e) }
})
function edit(index = -1) {
  removing.value = -1
  editing.value = index
  draft.value = index < 0
    ? { name: '', folder: '', extension: 'log', days: 30, mib: 0, recursive: false, enabled: true }
    : { ...rules.value[index] }
  error.value = ''
}
async function browse() {
  try {
    const chosen = await open({ directory: true, multiple: false, title: '选择清理规则目录' })
    if (chosen && draft.value) draft.value.folder = chosen
  } catch (e) { error.value = String(e) }
}
async function save(next: CleanupRule[]) {
  emit('saving', true)
  error.value = ''
  try {
    rules.value = await disk('saveRules', { rules: next })
    draft.value = undefined
    removing.value = -1
    emit('saved')
  } catch (e) { error.value = String(e) }
  finally { emit('saving', false) }
}
function submit() {
  if (!draft.value) return
  const rule = { ...draft.value, name: draft.value.name.trim(), folder: draft.value.folder.trim().replaceAll('/', '\\').replace(/\\+$/, '') }
  if (!rule.name || !/^[a-z]:\\.+/i.test(rule.folder)) {
    error.value = '填写规则名称并选择本地磁盘中的具体目录。'
    return
  }
  const next = [...rules.value]
  next[editing.value < 0 ? next.length : editing.value] = rule
  void save(next)
}
</script>
<template>
  <div class="rules">
    <header>
      <strong>自定义清理规则 · {{ rules.length }} / 32</strong>
      <button class="btn-secondary" :disabled="busy || loading || !!draft || rules.length >= 32" @click="edit()">新建规则</button>
    </header>
    <p>自定义规则补充内置规则。修改后需重新扫描，命中项仍需手动勾选。重叠时优先使用内置规则，其次按下列顺序匹配一次。</p>
    <div v-for="(rule, i) in rules" :key="rule.name" class="rule">
      <div class="description">
        <strong>{{ rule.name }}</strong> · .{{ rule.extension }} · ≥ {{ rule.days }} 天 · ≥ {{ rule.mib }} MiB
        <p>{{ rule.folder }} · {{ rule.recursive ? '含子目录' : '仅本层' }}</p>
      </div>
      <template v-if="removing === i">
        <span>仅移除规则，保留文件</span>
        <button class="btn-secondary" :disabled="busy" @click="removing=-1">取消</button>
        <button class="btn-danger" :disabled="busy" @click="save(rules.filter((_, index) => index !== i))">确认移除</button>
      </template>
      <template v-else>
        <label><input type="checkbox" :checked="rule.enabled" :disabled="busy || !!draft"
          @change="save(rules.map((r, index) => index === i ? { ...r, enabled: !r.enabled } : r))"> 启用</label>
        <button class="btn-secondary" :disabled="busy || !!draft" @click="edit(i)">编辑</button>
        <button class="btn-secondary" :disabled="busy || !!draft" @click="removing=i">移除</button>
      </template>
    </div>
    <form v-if="draft" @submit.prevent="submit">
      <fieldset :disabled="busy">
        <label>规则名称<input v-model="draft.name" type="text" required maxlength="40" placeholder="例如 编译日志"></label>
        <label class="folder">目标目录<input v-model="draft.folder" type="text" required placeholder="C:\Dev\Logs"></label>
        <button class="btn-secondary" type="button" @click="browse">选择目录</button>
        <div class="extension">文件类型<OptionSelect aria-label="文件类型" :model-value="draft.extension" @update:model-value="draft.extension = String($event)"
          :options="[{value:'log',label:'日志 .log'}, {value:'tmp',label:'临时文件 .tmp'}, {value:'cache',label:'缓存 .cache'}, {value:'trace',label:'跟踪文件 .trace'}]" :menu-width="176"/></div>
        <label>未修改天数 ≥<input v-model.number="draft.days" type="number" min="1" max="3650" required></label>
        <label>最小体积 (MiB)<input v-model.number="draft.mib" type="number" min="0" max="1048576" required></label>
        <label><input v-model="draft.recursive" type="checkbox"> 包含子目录</label>
        <label><input v-model="draft.enabled" type="checkbox"> 启用此规则</label>
      </fieldset>
      <footer>
        <button class="btn-secondary" type="button" :disabled="busy" @click="draft=undefined; error=''">取消</button>
        <button class="btn-primary" :disabled="busy">保存规则</button>
      </footer>
    </form>
    <p v-if="error" role="alert">{{ error }}</p>
  </div>
</template>
<style scoped>
.rules { margin-bottom:18px; border-bottom:1px solid var(--border); padding-bottom:12px }
header,footer,.rule { display:flex; align-items:center; gap:10px; flex-wrap:wrap }
header { justify-content:space-between }
footer { justify-content:flex-end; margin-top:12px }
.rule { padding:10px 0; border-top:1px solid var(--border-subtle) }
.description { flex:1; min-width:170px; overflow-wrap:anywhere }
p { color:var(--text-secondary); font-size:var(--text-xs); margin:7px 0; line-height:1.7 }
form { background:var(--sunken); border-radius:8px; padding:14px; margin-top:12px }
fieldset { border:0; margin:0; padding:0; display:grid; grid-template-columns:repeat(5,minmax(0,1fr)); align-items:end; gap:12px }
.folder { grid-column:span 3 }
.extension :deep(.opt-trigger) { width:100%; margin-top:6px; height:32px }
input[type=checkbox] { accent-color:var(--accent) }
input:not([type=checkbox]) { display:block; margin-top:6px; width:100%; background:var(--panel-bg); border:1px solid var(--border); border-radius:6px; height:32px; padding:0 8px; color:var(--text) }
label:has(input[type=checkbox]) { align-self:center }
[role=alert] { color:var(--danger,var(--text)) }
@media(max-width:1050px){fieldset{grid-template-columns:repeat(2,minmax(0,1fr))}.folder{grid-column:span 1}}
</style>
