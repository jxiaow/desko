<script setup lang="ts">
import OptionSelect from "../shared/OptionSelect.vue"
import { nextTick, onMounted, ref } from 'vue'
import { diskAlerts, refreshDiskMonitor } from '../../services/diskMonitor'
import { takeRuleFolder, saveDiskRules, savingRules as busy } from '../../services/diskSettings'
import { useToastStore } from '../../stores/toast'
import { open } from '@tauri-apps/plugin-dialog'
import { disk, type CleanupRule } from '../../services/api/disk'

const toast = useToastStore()
const initialFolder = takeRuleFolder()
const nameInput = ref<HTMLInputElement>()
const drives = ref<string[]>([])
const driveError = ref('')
const savingLimit = ref(false)
const options = [0,5,10,20,50,100].map(value => ({value, label:value ? '低于 ' + value + ' GiB' : '关闭'}))
onMounted(async () => {
  try {
    drives.value = Object.keys(await disk<Record<string, [number, number]>>('drives'))
    if (!drives.value.length) driveError.value = '未找到可用的本地磁盘'
  } catch (e) { driveError.value = String(e) }
})
async function setLimit(drive: string, limit: number) {
  if (savingLimit.value) return
  savingLimit.value = true
  try { await refreshDiskMonitor([drive, limit]) }
  finally { savingLimit.value = false }
}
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
    if (initialFolder && rules.value.length < 32) {
      edit()
      draft.value!.folder = initialFolder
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
  void nextTick(() => nameInput.value?.focus())
}
async function browse() {
  try {
    const chosen = await open({ directory: true, multiple: false, title: '选择清理规则目录' })
    if (chosen && draft.value) draft.value.folder = chosen
  } catch (e) { error.value = String(e) }
}
async function save(next: CleanupRule[]) {
  error.value = ''
  try {
    rules.value = await saveDiskRules(next)
    draft.value = undefined
    removing.value = -1
    toast.showToast('规则已保存，下次扫描时生效')
  } catch (e) { error.value = String(e) }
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
  <div class="disk-settings">
    <h4 class="settings-section-label">剩余空间提醒</h4>
    <div class="group-content">
      <div v-for="drive in drives" :key="drive" class="setting-item">
        <div class="setting-info"><span class="setting-name">{{ drive }}</span></div>
        <OptionSelect :aria-label="drive + ' 剩余空间提醒'" :model-value="diskAlerts.limits[drive] ?? 0"
          :disabled="savingLimit" :options="options" :menu-width="162" @update:model-value="setLimit(drive,Number($event))"/>
      </div>
      <div v-if="!drives.length" class="setting-item">{{ driveError || '正在读取磁盘…' }}</div>
    </div>
    <p v-if="diskAlerts.error" role="alert">{{ diskAlerts.error }}</p>
    <p>解锁期间每 5 分钟检查一次，低于设定值时提醒。</p>
    <h4 class="settings-section-label">自定义清理规则 · {{ rules.length }} / 32</h4>
    <div class="group-content">
      <template v-if="!draft">
        <div class="setting-item">
          <div class="setting-info">
            <span class="setting-name">按目录和文件类型筛选</span>
            <span class="setting-desc">下次扫描时生效，匹配的文件仍需手动勾选。</span>
          </div>
          <button class="btn-secondary" :disabled="busy || loading || rules.length >= 32" @click="edit()">新建规则</button>
        </div>
        <div v-for="(rule, i) in rules" :key="rule.name" class="setting-item rule">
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
            <label><input type="checkbox" :checked="rule.enabled" :disabled="busy"
              @change="save(rules.map((r, index) => index === i ? { ...r, enabled: !r.enabled } : r))"> 启用</label>
            <button class="btn-secondary" :disabled="busy" @click="edit(i)">编辑</button>
            <button class="btn-secondary" :disabled="busy" @click="removing=i">移除</button>
          </template>
        </div>
      </template>
      <form v-if="draft" @submit.prevent="submit">
        <fieldset :disabled="busy">
          <label>规则名称<input ref="nameInput" v-model="draft.name" type="text" required maxlength="40" placeholder="例如 编译日志"></label>
          <div class="folder">
            <label>目标目录<input v-model="draft.folder" type="text" required placeholder="C:\Dev\Logs"></label>
            <button class="btn-secondary" type="button" @click="browse">选择目录</button>
          </div>
          <div class="extension">文件类型<OptionSelect aria-label="文件类型" :model-value="draft.extension" @update:model-value="draft.extension = String($event)"
            :options="[{value:'log',label:'日志 .log'}, {value:'tmp',label:'临时文件 .tmp'}, {value:'cache',label:'缓存 .cache'}, {value:'trace',label:'跟踪文件 .trace'}]" :menu-width="176"/></div>
          <label>未修改天数 ≥<input v-model.number="draft.days" type="number" min="1" max="3650" required></label>
          <label>最小体积 (MiB)<input v-model.number="draft.mib" type="number" min="0" max="1048576" required></label>
          <div class="checks">
            <label><input v-model="draft.recursive" type="checkbox"> 包含子目录</label>
            <label><input v-model="draft.enabled" type="checkbox"> 启用此规则</label>
          </div>
        </fieldset>
        <footer>
          <button class="btn-secondary" type="button" :disabled="busy" @click="draft=undefined; error=''">取消</button>
          <button class="btn-primary" :disabled="busy">保存规则</button>
        </footer>
      </form>
    </div>
    <p v-if="rules.length && !draft">优先匹配内置规则，再按上方顺序匹配。每个文件只计入一次。</p>
    <p v-if="error" role="alert">{{ error }}</p>
  </div>
</template>
<style scoped>
.disk-settings { font-size:var(--text-sm) }
.setting-item :deep(.opt-trigger) { width:138px }
footer,.rule { display:flex; align-items:center; gap:10px; flex-wrap:wrap }
footer { justify-content:flex-end; margin-top:12px }
.rule p {margin:2px 0 0}
.description { flex:1; min-width:170px; overflow-wrap:anywhere }
p { color:var(--text-secondary); font-size:var(--text-xs); margin:7px 0; line-height:1.7 }
form { padding:14px }
fieldset { min-width:0; border:0; margin:0; padding:0; display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); align-items:end; gap:12px }
.folder,.checks { display:flex; align-items:end; gap:8px; grid-column:span 2 }
.folder label { flex:1; min-width:0 }
.folder button { height:32px }
.checks { grid-column:1/-1; gap:18px; flex-wrap:wrap }
fieldset > label { min-width:0 }
.extension :deep(.opt-trigger) { width:100%; margin-top:6px; height:32px }
input[type=checkbox] { accent-color:var(--accent) }
input:not([type=checkbox]) { display:block; margin-top:6px; width:100%; background:var(--input-bg); border:1px solid var(--border); border-radius:6px; height:32px; padding:0 8px; color:var(--text) }
label:has(input[type=checkbox]) { align-self:center }
[role=alert] { color:var(--danger,var(--text)) }

</style>
