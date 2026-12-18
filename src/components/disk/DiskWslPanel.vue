<script setup lang="ts">
import OptionSelect from '../shared/OptionSelect.vue'
import { size } from '../../services/api/disk'

export interface WslOfflineRow {
  name: string
  path: string
  reason: string | null
}

export interface WslOfflineCheck {
  token: string
  rows: WslOfflineRow[]
}

export interface WslLinuxReport {
  token: string
  root: boolean
  rows: { label: string; total: number; count: number; bytes: number; skipped: number }[]
}

defineProps<{
  drive: string
  busy: boolean
  hasLatest: boolean
  latestWsl?: Record<string, number>
  distros: Record<string, string>
  distro: string
  wsl?: { total: number; used: number; free: number }
  linux?: WslLinuxReport
  linuxCount: number
  imageGap?: number
  offline?: WslOfflineCheck
}>()

const emit = defineEmits<{
  'update:distro': [value: string]
  'query-wsl': []
  'query-linux': []
  'confirm-clean-linux': []
  'copy-shutdown': []
  'probe-wsl': []
  compact: [name: string]
}>()
</script>

<template>
  <section aria-label="WSL 详情" class="wsl-panel">
    <div class="wsl-block">
      <h3>虚拟磁盘 · {{ drive }}</h3>
      <div v-for="(bytes, path) in latestWsl" :key="path" class="row">
        <span>{{ path }}</span>{{ size(bytes) }}
      </div>
      <p v-if="!hasLatest || !Object.keys(latestWsl ?? {}).length">
        {{ hasLatest ? '未检测到 ext4.vhdx。' : '扫描后显示 ext4.vhdx 文件。' }}
      </p>
    </div>

    <div class="wsl-block">
      <div class="heading">
        <h3>1 · 检查 Linux 内部空间</h3>
        <OptionSelect
          :model-value="distro"
          @update:model-value="emit('update:distro', String($event))"
          :disabled="busy"
          aria-label="WSL 发行版"
          :options="['', ...Object.keys(distros)].map(value => ({ value, label: value || '默认发行版' }))"
          :menu-width="220"
        />
        <button class="btn-secondary" :disabled="busy" @click="emit('query-wsl')">读取内部空间</button>
        <button class="btn-primary" :disabled="busy || !distro" @click="emit('query-linux')">分析 Linux 缓存</button>
      </div>
      <small>
        {{ distro ? '将启动 ' + distro : '请先选择发行版' }}。缓存分析需要 Python 3。若已停止 WSL，可跳过本步直接压缩。
      </small>
      <template v-if="linux">
        <div v-for="row in linux.rows" :key="row.label" class="row">
          <span>
            {{ row.label }} · {{ size(row.total) }}
            <small>可检查 {{ row.count }} 项 · {{ size(row.bytes) }} · 无法访问 {{ row.skipped }} 项</small>
          </span>
        </div>
        <p v-if="linux.root">当前为 root 用户，只展示占用。</p>
        <p v-else-if="!linuxCount">没有符合条件的缓存。其他文件和近期构建会保留。</p>
        <p v-else>
          仅列出至少 7 天前的 Rust 增量数据与 pip 下载缓存，每个目录最多 50,000 项。Linux 删除量不计入 Windows 可释放空间。
        </p>
        <button
          v-if="linuxCount && !linux.root"
          class="btn-secondary"
          :disabled="busy"
          @click="emit('confirm-clean-linux')"
        >
          清理 Linux 缓存
        </button>
      </template>
      <small v-if="imageGap != null">
        与上次扫描的虚拟磁盘占用相差 {{ size(imageGap) }}，含文件系统开销，实际回收量需压缩后确认。
      </small>
      <p v-if="wsl">总计 {{ size(wsl.total) }} · 已用 {{ size(wsl.used) }} · 可用 {{ size(wsl.free) }}</p>
    </div>

    <div class="wsl-block offline">
      <div class="heading">
        <h3>2 · 离线压缩</h3>
        <button class="btn-secondary" :disabled="busy" @click="emit('copy-shutdown')">复制停止命令</button>
        <button class="btn-secondary" :disabled="busy" @click="emit('probe-wsl')">重新检测</button>
      </div>
      <p>
        先备份并保存工作，退出 Docker Desktop。在终端执行 <code>wsl --shutdown</code> 会停止所有发行版。停止后点「重新检测」，无需重扫整盘。
      </p>
      <div v-for="row in offline?.rows" :key="row.name" class="row cache-row">
        <span>
          <strong>{{ row.name }}</strong> · {{ row.path }}
          <small v-if="row.reason">{{ row.reason }}</small>
        </span>
        <button
          v-if="row.reason === null"
          class="btn-secondary"
          :disabled="busy"
          @click="emit('compact', row.name)"
        >
          压缩虚拟磁盘
        </button>
      </div>
      <p v-if="offline && !offline.rows.length">
        未找到当前用户注册的 WSL 2 虚拟磁盘。请用 <code>wsl -l -v</code> 检查发行版和版本。
      </p>
      <p v-if="!offline && !busy">请在停止 WSL 后重新检测磁盘状态。</p>
    </div>
  </section>
</template>

<style scoped>
.wsl-panel {
  min-width: 0;
  margin-bottom: 14px;
  border-radius: 10px;
  border: 1px solid var(--border);
  background: var(--bg-surface);
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 22px;
  padding: 22px;
}
.wsl-block {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 12px;
}
.wsl-block :is(.heading, h3, p) {
  margin: 0;
}
.heading {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  justify-content: flex-start;
}
.wsl-block .heading h3 {
  margin-right: auto;
}
h3 {
  font-size: var(--text-base);
}
.row {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 40px;
  padding: 10px 12px;
  background: var(--sunken);
  border: 0;
  border-radius: 8px;
}
.row span {
  flex: 1;
  min-width: 0;
  user-select: text;
  overflow-wrap: anywhere;
}
.row strong {
  font-weight: 500;
}
.cache-row {
  flex-wrap: wrap;
}
.cache-row span {
  flex-basis: 180px;
}
.offline {
  padding: 18px;
  border: 1px solid var(--border);
  border-radius: 10px;
}
.offline code {
  display: inline-block;
  user-select: text;
  background: var(--sunken);
  padding: 2px 5px;
  border-radius: 4px;
}
.offline .row small {
  color: var(--warning);
}
small {
  color: var(--text-muted);
  font-size: var(--text-xs);
  line-height: 1.6;
}
.row small {
  display: block;
  margin-top: 4px;
}
p {
  color: var(--text-secondary);
  line-height: 1.7;
  overflow-wrap: anywhere;
}
</style>
