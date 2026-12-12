import { ref, shallowRef, watch, type Ref } from 'vue'
import { agyAction, agySessionKey, type AgyHistory, type AgyInventory } from '../../services/api/antigravity'
import { codexApi } from '../../services/api/codex'
import { fileshareApi } from '../../services/api/fileshare'
import { mfaApi } from '../../services/api/mfa'
import { matchesFields, searchTerms } from '../../utils/search'
import type { SearchMode } from '../../composables/useListFilter'
import type { RecordModule, WorkspaceHit } from './workspaceSearch'

type Source = 'mfa' | 'fileshare' | 'codex' | 'antigravity'
type Scope = RecordModule | 'actions' | 'all'

// 只提取可展示的字段，不保留验证码、令牌、正文匹配片段等原始应答。
async function records(source: Source, sessions: boolean, body = ''): Promise<WorkspaceHit[]> {
  if (source === 'mfa') {
    return (await mfaApi.codes()).map(({ id, issuer, label }) => ({
      id, module: source, kind: '验证码', icon: 'sidebarMfa', title: issuer || label, caption: issuer ? label : '',
    }))
  }
  if (source === 'fileshare') {
    return (await fileshareApi.messages()).map(m => ({
      id: m.id, module: source, kind: '传输', icon: 'sidebarFileshare',
      title: m.kind === 'file' ? m.name : m.text, caption: (m.dir === 'app' ? '电脑发出' : '网页发出') + ' · ' + m.time,
    }))
  }
  if (source === 'codex') {
    if (sessions) {
      return (await codexApi.listSessions(undefined, body)).map(s => ({
        id: s.sessionId, module: source, kind: 'Codex 会话', session: true, icon: 'sidebarCodex',
        title: s.title || '未命名会话', caption: s.projectName || '',
      }))
    }
    return (await codexApi.list()).map(a => ({
      id: a.id, module: source, kind: 'Codex 账号', icon: 'sidebarCodex', title: a.account_name || a.email,
      caption: [a.account_name && a.email, ...(a.tags ?? [])].filter(Boolean).join(' · '),
    }))
  }
  if (sessions) {
    const report = await agyAction<AgyHistory>('history', body ? { query: body.toLowerCase() } : {})
    const matches = new Set(report.matches.map(([source, id]) => agySessionKey(source, id)))
    return report.sessions.filter(s => !body || matches.has(agySessionKey(s.source, s.id))).map(s => ({
      id: agySessionKey(s.source, s.id), module: source, kind: 'AGY 会话', session: true, icon: 'terminal',
      title: s.title || s.id, caption: s.source,
    }))
  }
  const inventory = await agyAction<AgyInventory>('list')
  return inventory.accounts.filter(a => !a.deleted).map(a => ({
    id: a.id, module: source, kind: 'AGY 账号', icon: 'terminal', title: a.name || a.email,
    caption: [a.name && a.email, ...(a.tags ?? [])].filter(Boolean).join(' · '),
  }))
}

/** 面板关闭即释放缓存。正文扫描只在用户明确选择后发起。 */
export function useSearchSources(query: Ref<string>, scope: Ref<Scope>, mode: Ref<SearchMode>, scopes: Ref<Scope[]>) {
  const cache = new Map<string, Promise<WorkspaceHit[]>>()
  const hits = shallowRef<WorkspaceHit[]>([])
  const pending = ref(false)
  const failed = ref<Source[]>([])
  watch([query, scope, mode, scopes], ([value, selected, kind, enabled], _, cleanup) => {
    const terms = searchTerms(value)
    const sources = (['mfa', 'fileshare', 'codex', 'antigravity'] as const)
      .filter(key => enabled.includes(key) && (selected === 'all' || selected === key))
    hits.value = []
    failed.value = []
    pending.value = !!terms.length && !!sources.length
    if (!pending.value) return
    let stale = false
    const timer = window.setTimeout(() => {
      const jobs = sources.flatMap(source => {
        const both = source === 'codex' || source === 'antigravity'
        const types = !both ? [false] : selected === 'all' ? [false, true] : [kind !== 'account']
        return types.map(async sessions => {
          const key = source + (sessions ? '-sessions' : '')
          const body = selected !== 'all' && sessions && kind === 'content' ? value.trim() : ''
          let request = body ? undefined : cache.get(key)
          if (!request) {
            request = records(source, sessions, body)
            if (!body) cache.set(key, request)
          }
          try {
            const rows = await request
            return body ? rows : rows.filter(row => matchesFields(terms, row.title, row.caption))
          } catch {
            if (cache.get(key) === request) cache.delete(key)
            if (!stale && !failed.value.includes(source)) failed.value.push(source)
            return []
          }
        })
      })
      let remaining = jobs.length
      for (const job of jobs) {
        void job.then(rows => {
          if (stale) return
          hits.value = [...hits.value, ...rows]
          pending.value = --remaining > 0
        })
      }
    }, selected === 'all' ? 180 : 240)
    cleanup(() => { stale = true; window.clearTimeout(timer) })
  }, { immediate: true })
  return { hits, pending, failed }
}
