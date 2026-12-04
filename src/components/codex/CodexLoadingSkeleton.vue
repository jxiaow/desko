<script setup lang="ts">
defineProps<{ variant: 'sessions' | 'usage' }>()
</script>

<template>
  <div class="codex-skeleton" :class="variant" role="status" :aria-label="variant === 'sessions' ? '正在读取会话' : '正在统计用量'">
    <template v-if="variant === 'sessions'">
      <div class="skeleton-sessions-split" aria-hidden="true">
        <div class="skeleton-sessions-list">
          <div class="skeleton-dir-bar">
            <span class="bone dir-pill"></span>
          </div>
          <div class="skeleton-strip">
            <span class="bone strip-text"></span>
          </div>
          <div v-for="n in 3" :key="n" class="skeleton-project">
            <div class="skeleton-heading">
              <span class="bone title" :class="{ short: n === 2 }"></span>
            </div>
            <div class="skeleton-meta-row">
              <span class="bone chip-bone"></span>
              <span class="bone number"></span>
            </div>
          </div>
        </div>
        <div class="skeleton-sessions-detail">
          <div class="skeleton-detail-head">
            <span class="bone detail-title"></span>
            <div class="skeleton-detail-actions">
              <span class="bone action-pill"></span>
              <span class="bone action-pill"></span>
              <span class="bone action-pill short"></span>
            </div>
          </div>
          <div class="skeleton-detail-card">
            <span class="bone label"></span>
            <span class="bone token-bar"></span>
            <div class="skeleton-detail-metrics">
              <span v-for="n in 3" :key="n" class="bone metric"></span>
            </div>
          </div>
          <div class="skeleton-detail-rows">
            <div v-for="n in 4" :key="n" class="skeleton-kv">
              <span class="bone kv-key"></span>
              <span class="bone kv-val" :class="{ short: n % 2 === 0 }"></span>
            </div>
          </div>
        </div>
      </div>
    </template>
    <template v-else>
      <div class="rcard skeleton-summary" aria-hidden="true">
        <div class="skeleton-heading"><span class="bone label"></span><span class="bone caption"></span></div>
        <div class="skeleton-metrics"><span v-for="n in 4" :key="n" class="bone metric"></span></div>
        <span class="bone caption"></span>
      </div>
      <div class="rcard skeleton-chart" aria-hidden="true"><span class="bone label"></span><div class="bone plot"></div><span class="bone caption"></span></div>
      <div class="rcard skeleton-project" aria-hidden="true"><span class="bone label"></span><div v-for="n in 3" :key="n" class="loading-row"><span class="bone title"></span><span class="bone number"></span></div></div>
    </template>
  </div>
</template>

<style scoped>
.codex-skeleton { display: grid; gap: 10px; }
.codex-skeleton.sessions { display: flex; flex-direction: column; flex: 1; min-height: 0; gap: 0; }
.codex-skeleton > .rcard { margin: 0; }
.skeleton-summary, .skeleton-project, .skeleton-chart { padding: 16px 20px; }

.skeleton-sessions-split {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: 310px minmax(0, 1fr);
  background: var(--stage-bg);
}
.skeleton-sessions-list {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}
.skeleton-dir-bar {
  display: flex;
  align-items: center;
  height: 41px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--border);
}
.dir-pill { width: 104px; height: 24px; border-radius: 6px; }
.skeleton-strip {
  display: flex;
  align-items: center;
  height: 36px;
  padding: 8px 14px;
  border-bottom: 1px solid var(--border);
}
.strip-text { width: 62%; height: 11px; }
.sessions .skeleton-project {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px 14px;
  border-bottom: 1px solid var(--border-subtle);
}
.skeleton-meta-row { display: flex; align-items: center; gap: 8px; }
.chip-bone { width: 58px; height: 18px; border-radius: 5px; }

.skeleton-sessions-detail {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
  padding: 18px 22px;
  border-left: 1px solid var(--border-subtle);
}
.skeleton-detail-head {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding-bottom: 14px;
  border-bottom: 1px solid var(--border);
}
.detail-title { width: 46%; height: 18px; }
.skeleton-detail-actions { display: flex; gap: 8px; }
.action-pill { width: 84px; height: 26px; border-radius: 6px; }
.action-pill.short { width: 64px; }
.skeleton-detail-card {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--surface);
}
.token-bar { width: 100%; height: 8px; border-radius: 99px; }
.skeleton-detail-metrics { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 14px; }
.skeleton-detail-rows {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--surface);
  overflow: hidden;
}
.skeleton-kv {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 11px 14px;
}
.skeleton-kv + .skeleton-kv { border-top: 1px solid var(--border-subtle); }
.kv-key { width: 72px; height: 12px; }
.kv-val { width: 42%; height: 12px; }
.kv-val.short { width: 28%; }

@media (max-width: 899px) {
  .skeleton-sessions-split { grid-template-columns: 220px minmax(0, 1fr); }
}
@media (max-width: 720px) {
  .skeleton-sessions-split { grid-template-columns: minmax(0, 1fr); }
  .skeleton-sessions-detail { display: none; }
}

.usage .skeleton-summary { min-height: 158px; }
.skeleton-heading { display: flex; justify-content: space-between; gap: 24px; align-items: center; }
.skeleton-metrics { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 28px; margin: 22px 0; }
.bone { display: block; background: var(--chip-bg, var(--border)); border-radius: 5px; animation: codex-loading 1.1s ease-in-out infinite alternate; }
.label { width: 110px; height: 14px; }
.caption { width: 26%; height: 10px; }
.metric { width: 80%; height: 22px; }
.loading-row { display: flex; justify-content: space-between; gap: 24px; align-items: center; min-height: 48px; }
.skeleton-project .skeleton-heading { margin-bottom: 0; }
.title { width: 76%; height: 13px; }
.title.short { width: 58%; }
.number { width: 56px; height: 11px; }
.plot { height: 180px; margin: 16px 0 8px; opacity: .5; }
@keyframes codex-loading { from { opacity: .45; } to { opacity: .95; } }
@media (prefers-reduced-motion: reduce) { .bone { animation: none; } }
</style>
