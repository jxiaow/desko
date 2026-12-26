<script setup lang="ts">
import { computed } from 'vue'
import { size, type GuestScan, type TempFolder, type ManualItem } from '../../services/api/disk'
import { keyFor } from './cleanupPlan'
import AppIcon from '../shared/AppIcon.vue'

const props = defineProps<{folders:TempFolder[]; guests:GuestScan[]; busy:boolean}>()
const chosen = defineModel<number[]>('chosen', {required:true})
const actions = defineModel<string[]>('actions', {required:true})
const emit = defineEmits<{reveal:[item:ManualItem]}>()
const distributions = computed(() => props.guests.map(guest => {
  const keys = guest.report?.root ? [] : (guest.report?.rows ?? [])
    .filter(row => row.count > 0 && !row.stale).map(row => keyFor(guest.name,row.label))
  if (guest.canTrim) keys.push(keyFor(guest.name,'trim'))
  return { guest, keys, count:keys.filter(key=>actions.value.includes(key)).length }
}))
function pickDistro(keys:string[], enabled:boolean) {
  const next = new Set(actions.value)
  for (const key of keys) enabled ? next.add(key) : next.delete(key)
  actions.value = [...next]
}
const groups = computed(() => {
  const picked = new Set(chosen.value)
  return ['VS 安装残留','Playwright','pytest'].map(label => {
    const rows = props.folders.filter(r => r.installer ? label==='VS 安装残留' : r.test===label)
    return {label, rows, bytes:rows.reduce((n,r)=>n+r.bytes,0), count:rows.filter(r=>picked.has(r.id)).length}
  }).filter(g=>g.rows.length)
})
function toggle(rows:TempFolder[], enable:boolean) {
  const ids = new Set(chosen.value)
  for (const row of rows) enable ? ids.add(row.id) : ids.delete(row.id)
  chosen.value = [...ids]
}
</script>

<template>
  <section v-if="groups.length" aria-label="临时目录与安装残留">
    <div class="head"><h3>临时目录与安装残留</h3><span>整目录移入回收站，暂不计入释放量</span></div>
    <div class="box">
      <div v-for="group in groups" :key="group.label" class="folder-group">
        <input type="checkbox" :aria-label="'选择类别 '+group.label" :checked="group.count===group.rows.length"
          :indeterminate="group.count>0 && group.count<group.rows.length" :disabled="busy"
          @change="toggle(group.rows,group.count!==group.rows.length)">
        <details>
          <summary>
            <span class="icon"><AppIcon name="folder" :size="19"/></span>
            <span class="name">{{ group.label }}<small>{{ group.rows[0].installer ? '闲置至少 48 小时，请先退出安装程序' : '闲置至少 7 天的测试目录，含空目录' }}</small></span>
            <span>{{ group.count }} / {{ group.rows.length }} 个</span>
            <b>{{ size(group.bytes) }}</b><AppIcon name="chevDown" :size="13"/>
          </summary>
          <div class="paths">
            <div class="entry" v-for="row in group.rows" :key="row.id">
              <label><input type="checkbox" v-model="chosen" :value="row.id" :disabled="busy">{{ row.path }}</label>
              <span>{{ size(row.bytes) }}</span>
              <button class="btn-secondary" :disabled="busy" @click="emit('reveal',{target:{folder:row.id},path:row.path,bytes:row.bytes})">定位</button>
            </div>
          </div>
        </details>
      </div>
    </div>
  </section>
  <section v-if="guests.length" aria-label="WSL Linux 子系统">
    <div class="head"><h3>WSL Linux 子系统</h3><span>先清理内部缓存，再压缩磁盘。按实际占用变化结算</span></div>
    <article class="box" v-for="{guest, keys, count} in distributions" :key="guest.name">
      <div class="entry guest">
        <input v-if="keys.length > 1" type="checkbox" :disabled="busy" :checked="count===keys.length"
          :indeterminate="count>0 && count<keys.length" :aria-label="'选择 '+guest.name+' 全部任务'+(guest.canTrim?'（含深度压缩）':'')"
          :title="guest.canTrim ? '选择此发行版的全部缓存和深度压缩' : '选择此发行版的全部可清理缓存'" @change="pickDistro(keys,count!==keys.length)">
        <span class="icon"><AppIcon name="code" :size="20"/></span>
        <span class="name">{{ guest.name }}<small>{{ guest.path }}</small><small v-if="keys.length>1 && guest.canTrim">整组选中包含深度压缩，将停止此发行版</small></span>
        <span v-if="guest.report">扫描时 Linux 已用 {{ size(guest.report.used) }}</span>
        <b v-if="guest.bytes!=null">磁盘占用 {{ size(guest.bytes) }}</b>
      </div>
      <p v-if="guest.note">{{ guest.note }}</p>
      <template v-if="guest.report">
        <p v-if="guest.report.root">当前为 root，仅统计内部占用。</p>
        <label v-for="row in guest.report.rows" :key="row.label" class="entry">
          <input type="checkbox" v-model="actions" :value="keyFor(guest.name,row.label)" :aria-label="guest.name+' '+row.label"
            :disabled="busy || guest.report.root || !row.count || row.stale">
          <span class="name">{{ row.label }}<small>扫描时共 {{ size(row.total) }} · 只删除至少 7 天的增量构建文件或 pip 缓存{{ row.skipped ? ' · 跳过 '+row.skipped+' 项' : '' }}</small></span>
          <span v-if="row.stale">内容已变化，请刷新结果</span>
          <template v-else><span>{{ row.count }} 项</span><b>{{ size(row.bytes) }}</b></template>
        </label>
        <details v-if="guest.report.projects?.length || guest.report.tempFolders?.length || guest.report.partial" class="inventory">
          <summary>查看项目和临时目录占用 · 仅统计 <AppIcon name="chevDown" :size="13"/></summary>
          <p v-for="row in guest.report.projects" :key="row.label">{{ row.label }} · {{ size(row.total) }} · 增量缓存 {{ size(row.incremental) }}</p>
          <p v-for="row in guest.report.tempFolders" :key="row.label">{{ row.label }} · {{ size(row.total) }}</p>
          <p v-if="guest.report.partial">部分目录未能完成统计。</p>
        </details>
      </template>
      <label v-if="guest.canTrim" class="entry">
        <input type="checkbox" v-model="actions" :value="keyFor(guest.name,'trim')" :aria-label="guest.name+' 深度压缩'" :disabled="busy">
        <span class="name">深度压缩<small>将启动并停止此发行版，请保存工作、退出 Docker Desktop。未保存的数据可能丢失。</small></span>
        <span>回收量待确认</span>
      </label>
    </article>
  </section>
</template>

<style scoped>
section { margin:0 0 16px }
.head,.folder-group,summary,.entry,.entry label {display:flex;align-items:center;gap:12px}
.head {justify-content:space-between;flex-wrap:wrap;margin:0 1px 8px;gap:5px}
h3,p {margin:0}
.box {background:var(--bg-surface);border:1px solid var(--border);border-radius:10px;overflow:hidden;margin-bottom:10px}
.entry,.folder-group {padding:12px 14px}
.folder-group {align-items:flex-start;padding-block:0}
.folder-group>input {margin-top:27px}
details,.name,.entry label {flex:1;min-width:0;overflow-wrap:anywhere}
summary {cursor:pointer;list-style:none;padding:12px 0}
summary::-webkit-details-marker {display:none}
.icon {color:var(--text-brand);background:var(--accent-soft);display:grid;place-items:center;width:34px;height:34px;border-radius:9px}
.name {font-weight:550}
small,p,.head span,.entry>span:not(.name,.icon),summary>span:not(.name,.icon) {font-size:var(--text-xs);color:var(--text-secondary);line-height:1.55;font-weight:400}
small {display:block;margin-top:4px}
p {padding:6px 14px 10px;overflow-wrap:anywhere}
.entry+.entry,.folder-group+.folder-group,.inventory {border-top:1px solid var(--border-subtle)}
.guest {background:var(--sunken);flex-wrap:wrap}
.guest .name {flex-basis:180px}
input {accent-color:var(--accent);flex-shrink:0}
label {cursor:pointer}
.paths {max-height:240px;overflow:auto}
.inventory {padding:0 14px;color:var(--text-secondary)}
b {font-variant-numeric:tabular-nums}
@media(max-width:760px){.icon{display:none}.entry,summary,.folder-group{gap:7px}.entry,.folder-group{padding-inline:9px}}
</style>
