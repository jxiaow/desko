import {
  codexAdditionalQuotaWindows,
  codexCredits,
  codexQuotaWindows,
  type CodexQuotaAccount,
} from './codexQuota'

export type CodexHudSkin = 'bunny' | 'penguin' | 'snail' | 'cat' | 'pulse'
export type HudSource = 'codex' | 'antigravity'
export type HudDisplayMode = HudSource | 'both'
export const hudSourceName = (source?: HudSource) => source === 'antigravity' ? 'AGY' : 'Codex'

export interface CodexHudWindow {
  label: string
  percentage: number
  unlimited?: boolean
  resetAt?: number | null
}

export interface CodexHudState {
  skin: CodexHudSkin
  source?: HudSource
  accountLabel?: string | null
  envBadge?: string | null
  theme: { theme: string; base: 'light' | 'dark'; accent: string; atmosphere: boolean }
  primary: CodexHudWindow | null
  secondary: CodexHudWindow | null
  placeholder: string | null
  locked?: boolean
  severe: boolean
  stale: boolean
  placeholderAlert: boolean
  today: { tokens: number; costUsd: number | null } | null
  updatedAt: number | null
  comparison?: HudReading[]
}

export type HudReading = Pick<CodexHudState, 'primary' | 'secondary' | 'today' | 'severe' | 'stale' | 'placeholder' | 'accountLabel' | 'envBadge'> & { source: HudSource }

export function formatHudReset(resetAt?: number | null, nowMs = Date.now()): string {
  if (resetAt == null || !Number.isFinite(resetAt)) return ''
  const diffSec = Math.max(0, Math.round(resetAt - nowMs / 1000))
  if (diffSec < 60) return '即将重置'
  const minutes = Math.ceil(diffSec / 60)
  if (minutes < 60) return `${minutes} 分钟后重置`
  const hours = Math.floor(minutes / 60)
  const remMin = minutes % 60
  if (hours < 24) return remMin > 0 ? `${hours} 小时 ${remMin} 分后重置` : `${hours} 小时后重置`
  const days = Math.floor(hours / 24)
  const remHours = hours % 24
  return remHours > 0 ? `${days} 天 ${remHours} 小时后重置` : `${days} 天后重置`
}

export function compareHudReadings(codex: CodexHudState, agy: CodexHudState): CodexHudState {
  return {
    ...codex,
    severe: codex.severe || agy.severe,
    stale: codex.stale || agy.stale,
    placeholderAlert: codex.placeholderAlert || agy.placeholderAlert,
    comparison: ([['codex', codex], ['antigravity', agy]] as const).map(([source, reading]) => ({
      source,
      accountLabel: reading.accountLabel,
      envBadge: reading.envBadge,
      primary: reading.primary,
      secondary: reading.secondary,
      today: reading.today,
      severe: reading.severe,
      stale: reading.stale,
      placeholder: reading.placeholder,
    })),
  }
}

export interface CodexHudEventPayload {
  state: CodexHudState
  reveal: boolean
  /** 允许自发的小动作（生活场景与打盹）；缺省按允许处理 */
  ambient?: boolean
  /** 固定展开由设置控制，重建窗口后仍保留。 */
  pinned?: boolean
}

export const HUD_SKINS = [
  { id: 'bunny', name: '兔子', desc: '双耳显示两档额度' },
  { id: 'penguin', name: '企鹅', desc: '肚皮显示主额度' },
  { id: 'snail', name: '蜗牛', desc: '螺壳显示主额度' },
  { id: 'cat', name: '小猫', desc: '胸口能量槽显示主额度' },
  { id: 'pulse', name: '双环', desc: '极简仪表环显示两档额度' },
] as const

export const DEFAULT_HUD_SKIN: CodexHudSkin = 'bunny'

export function isHudSkin(value: string): value is CodexHudSkin {
  return HUD_SKINS.some((skin) => skin.id === value)
}

/** 招牌动作：sprite 里每个动作一组 keyframes，触发方只认这些 id。 */
export type CodexHudMove =
  | 'bow' | 'fold' | 'flap' | 'stretch' | 'tangle' | 'tuck'
  | 'hop' | 'waddle' | 'peek' | 'doze' | 'bounce' | 'wiggle' | 'spin'

/** 时长只在这一处定义：CSS 的 `--mv-dur` 和收尾定时器同源，不会漂拍。 */
export const HUD_MOVE_MS: Record<CodexHudMove, number> = {
  bow: 1150,
  fold: 1350,
  flap: 1600,
  stretch: 1600,
  tangle: 1400,
  tuck: 1900,
  hop: 1400,
  waddle: 1800,
  peek: 1600,
  doze: 3200,
  bounce: 420,
  wiggle: 450,
  spin: 500,
}

/** 生活场景池：按顺序轮转，点角色推进一步，不掷骰子。 */
export const HUD_LIFE_MOVES: Record<CodexHudSkin, CodexHudMove[]> = {
  bunny: ['bow', 'hop', 'fold'],
  penguin: ['waddle', 'flap', 'peek'],
  snail: ['stretch', 'tangle', 'tuck'],
  cat: ['hop', 'bow', 'fold'],
  pulse: ['spin', 'bounce', 'wiggle'],
}

/** 见底 / 刷新失败那一下：蜗牛缩壳，另几款用各自「收一下」或震动提示。 */
export const HUD_ALERT_MOVES: Record<CodexHudSkin, CodexHudMove> = {
  bunny: 'fold',
  penguin: 'flap',
  snail: 'tuck',
  cat: 'fold',
  pulse: 'wiggle',
}

/** 打盹不进生活池，由导演按 `HUD_DOZE_EVERY` 插入。 */
export const HUD_DOZE_MOVE: CodexHudMove = 'doze'
export const HUD_DOZE_EVERY = 5
export const HUD_FIRST_SCENE_MS = 3000
export const HUD_SCENE_GAPS_MS = [7000, 11000, 8000, 14000, 10000]
export const HUD_DOZE_GAP_MS = 18000

function hudMinutesLabel(minutes: number | null | undefined): string {
  if (!minutes || !Number.isFinite(minutes) || minutes <= 0) return '5h'
  if (minutes % 10080 === 0) {
    const count = minutes / 10080
    return count === 1 ? 'w' : `${count}w`
  }
  if (minutes % 1440 === 0) {
    const count = minutes / 1440
    return count === 1 ? 'd' : `${count}d`
  }
  if (minutes % 60 === 0) return `${minutes / 60}h`
  return `${Math.ceil(minutes)}m`
}

export interface CodexHudSource {
  account: CodexQuotaAccount | null
  skin: CodexHudSkin
  theme: CodexHudState['theme']
  today: CodexHudState['today']
}

/** 只保留签需要的聚合值；账号、邮箱、路径和原始错误都不进快照。 */
export function buildCodexHudSnapshot(source: CodexHudSource): CodexHudState {
  const { account } = source
  const state: CodexHudState = {
    skin: source.skin,
    theme: source.theme,
    primary: null,
    secondary: null,
    placeholder: null,
    severe: false,
    stale: false,
    placeholderAlert: false,
    today: source.today,
    updatedAt: account?.usage_updated_at ?? null,
  }

  if (!account) {
    state.placeholder = '暂无账号'
    return state
  }

  const standard = codexQuotaWindows(account, { applyWeeklyBlock: false })
    .sort((a, b) => a.percentage - b.percentage)
  const primary = standard[0]
  if (primary) {
    state.primary = {
      label: hudQuotaLabel(primary.id, account),
      percentage: primary.percentage,
      resetAt: primary.resetTime,
    }
    const secondary = standard[1]
    if (secondary) {
      state.secondary = {
        label: hudQuotaLabel(secondary.id, account),
        percentage: secondary.percentage,
        resetAt: secondary.resetTime,
      }
    }
    state.severe = primary.percentage <= 9
    state.stale = !!account.quota_error
    return state
  }

  const additional = codexAdditionalQuotaWindows(account)[0]
  if (additional) {
    state.primary = { label: '额外', percentage: additional.percentage }
    state.severe = additional.percentage <= 9
    state.stale = !!account.quota_error
    return state
  }

  const credits = codexCredits(account)
  if (credits && (credits.percentage !== null || credits.unlimited)) {
    state.primary = {
      label: 'Credits',
      percentage: credits.percentage ?? 100,
      ...(credits.unlimited ? { unlimited: true } : {}),
    }
    state.severe = credits.percentage !== null && credits.percentage <= 9
    state.stale = !!account.quota_error
    return state
  }

  if (account.quota_error) {
    state.placeholder = '额度获取失败'
    state.placeholderAlert = true
  } else if (account.authorization_status?.trim().toLowerCase() === 'pending') {
    state.placeholder = '待授权'
  } else if (account.auth_mode === 'apikey') {
    state.placeholder = '按量计费'
  } else {
    state.placeholder = '暂无额度'
  }
  return state
}

/** 签上只有两个字宽的位置；id 是稳定来源，不去解析中文 label */
export function hudQuotaLabel(id: string, account: CodexQuotaAccount): string {
  if (id.startsWith('additional:')) return '额外'
  if (id === 'credits') return 'Credits'
  if (account.auth_mode === 'apikey') return '额度'
  if (id === 'weekly') return hudMinutesLabel(account.quota?.weekly_window_minutes ?? 10080)
  return hudMinutesLabel(account.quota?.hourly_window_minutes ?? 300)
}

/** 签上只放拉丁短标签（`5h` / `w` / `2w`），读屏要中文全称，别念成「w额度」。 */
export function hudWindowAria(label: string): string {
  const match = /^(\d*)([wdhm])$/.exec(label)
  if (!match) return `${label}额度`
  const unit = match[2] === 'w' ? '周' : match[2] === 'd' ? '天' : match[2] === 'h' ? '小时' : '分钟'
  return `${match[1] ? `${match[1]} ` : ''}${unit}额度`
}

export function formatHudCost(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value) || value < 0) return '未定价'
  if (value === 0) return '≈$0'
  if (value < 0.01) return value < 0.0005 ? '≈<$0.001' : `≈$${value.toFixed(3)}`
  if (value < 1_000) return `≈$${value.toFixed(2)}`
  if (value < 1_000_000) return `≈$${(value / 1_000).toFixed(1).replace(/\.0$/, '')}k`
  return `≈$${(value / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`
}

export function hudAriaLabel(state: CodexHudState): string {
  if (state.comparison) {
    const details = state.comparison.map(reading => hudAriaLabel({
      ...state, ...reading, locked: undefined, stale: state.locked ? false : reading.stale, comparison: undefined,
    })).join('；')
    return state.locked ? `应用已锁定；${details}` : details
  }
  const parts: string[] = []
  if (state.locked && state.placeholder !== '应用已锁定') parts.push('应用已锁定')
  if (state.primary) {
    const primary = state.primary.unlimited ? '不限额' : `${state.primary.percentage}%`
    parts.push(`${hudWindowAria(state.primary.label)} ${primary}`)
    if (state.secondary) {
      const secondary = state.secondary.unlimited ? '不限额' : `${state.secondary.percentage}%`
      parts.push(`${hudWindowAria(state.secondary.label)} ${secondary}`)
    }
    if (state.severe) parts.push('额度偏低')
    if (state.stale && !state.locked) parts.push('刷新失败，显示缓存')
  } else if (state.placeholder) {
    parts.push(state.placeholder)
  }
  if (state.today) {
    const cost = state.source === 'antigravity' ? '' : `，${formatHudCost(state.today.costUsd)}`
    parts.push(`今日 ${state.today.tokens.toLocaleString('zh-CN')} tok${cost}`)
  } else {
    parts.push(state.locked && state.stale ? '今日用量刷新失败' : '今日用量暂无')
  }
  return `${hudSourceName(state.source)} 桌面挂件：${parts.join('；')}`
}
