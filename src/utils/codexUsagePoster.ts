import type { CodexSessionUsageReport, CodexUsageBucket } from '../services/api/codex'
import { formatTokenCount as compact, formatUsageCost, localDayKey, usageWindowFrom, type UsageRange } from './codexUsage'

export const USAGE_POSTER_SIZE = { width: 1200, height: 840 } as const
export type UsagePosterTheme = 'light' | 'dark'
type PosterBucket = Pick<CodexUsageBucket, 'inputTokens' | 'cachedInputTokens' | 'outputTokens' | 'totalTokens'>
export interface UsagePosterData {
  title: string
  period: string
  asOf: string
  filename: string
  totals: PosterBucket & { requestCount: number; sessionCount: number; estimatedCostUsd: number | null }
  points: { label: string; totalTokens: number }[]
  trendPeriod: string
}

const titles: Record<UsageRange, string> = { today: '今日用量', week: '近 7 天用量', month: '近 30 天用量', all: '全部用量' }
const bucket = (row: PosterBucket): PosterBucket => ({ inputTokens: row.inputTokens, cachedInputTokens: row.cachedInputTokens, outputTokens: row.outputTokens, totalTokens: row.totalTokens })

/** 分享快照只含汇总数据和同一统计时刻的最近七个自然日。 */
export function usagePosterData(
  report: CodexSessionUsageReport, range: UsageRange, updatedAt: number, weekBuckets?: readonly CodexUsageBucket[],
): UsagePosterData {
  const date = new Date(updatedAt)
  const day = localDayKey(date)
  const clock = date.toTimeString().slice(0, 5)
  const from = report.fromTimestamp ?? usageWindowFrom(range, date)
  const start = from == null ? '' : localDayKey(new Date(from * 1000))
  const trendStart = new Date(date)
  trendStart.setDate(date.getDate() - 6)
  const totalsByDay = new Map((weekBuckets ?? report.byDay).map(row => [row.key, row.totalTokens]))
  const points = Array.from({ length: 7 }, (_, index) => {
    const pointDate = new Date(trendStart)
    pointDate.setDate(trendStart.getDate() + index)
    const key = localDayKey(pointDate)
    return { label: key.slice(5), totalTokens: totalsByDay.get(key) ?? 0 }
  })
  return {
    title: titles[range],
    period: range === 'all' ? '全部本地会话记录' : range === 'today' ? `${day} · 本地时间` : `${start} — ${day}`,
    asOf: `${day} ${clock}`,
    filename: `Codex-${titles[range].replaceAll(' ', '')}-${day}.png`,
    totals: { ...bucket(report.totals), requestCount: report.totals.requestCount, sessionCount: report.totals.sessionCount, estimatedCostUsd: report.totals.estimatedCostUsd },
    points,
    trendPeriod: `${localDayKey(trendStart)} — ${day}`,
  }
}

const FONT = '"HarmonyOS Sans SC", "Segoe UI", "Microsoft YaHei", "PingFang SC", sans-serif'
const MONO = '"Cascadia Code", "JetBrains Mono", Consolas, "HarmonyOS Sans SC", monospace'

/** 预览、复制和保存共享同一份本地 PNG。 */
export async function renderUsagePoster(data: UsagePosterData, theme: UsagePosterTheme, showCost: boolean, accent?: string): Promise<Blob> {
  if (document.fonts) {
    const deadline = new Promise<void>(resolve => setTimeout(resolve, 1200))
    await Promise.race([document.fonts.load('600 48px "HarmonyOS Sans SC"').catch(() => undefined), deadline])
  }

  const canvas = document.createElement('canvas')
  const { width, height } = USAGE_POSTER_SIZE
  canvas.width = width
  canvas.height = height
  const ctx = canvas.getContext('2d')
  if (!ctx) throw new Error('无法生成图片，请重试')

  const dark = theme === 'dark'
  const ink = dark ? '#f4f6fb' : '#101318'
  const muted = dark ? '#aeb7c9' : '#586174'
  const line = dark ? 'rgba(255,255,255,.12)' : 'rgba(15,23,42,.12)'
  const mark = accent || (dark ? '#2dd4bf' : '#059669')
  const left = 68
  const right = width - left
  const contentWidth = right - left
  const text = (value: string, x: number, y: number, size: number, color = ink, weight = 400, align: CanvasTextAlign = 'left', family = FONT) => {
    ctx.fillStyle = color
    ctx.font = `${weight} ${size}px ${family}`
    ctx.textAlign = align
    ctx.fillText(value, x, y, contentWidth)
  }

  const base = ctx.createLinearGradient(0, 0, width, height)
  base.addColorStop(0, dark ? '#12151e' : '#ffffff')
  base.addColorStop(1, dark ? '#0b0d12' : '#f1f5f9')
  ctx.fillStyle = base
  ctx.fillRect(0, 0, width, height)
  const glow = ctx.createRadialGradient(right, 74, 0, right, 74, 530)
  glow.addColorStop(0, mark)
  glow.addColorStop(1, 'transparent')
  ctx.save()
  ctx.globalAlpha = dark ? .18 : .12
  ctx.fillStyle = glow
  ctx.fillRect(0, 0, width, height)
  ctx.restore()

  ctx.fillStyle = mark
  ctx.beginPath()
  ctx.roundRect(left, 55, 48, 48, 12)
  ctx.fill()
  text('D', left + 24, 89, 28, dark ? '#051412' : '#ffffff', 700, 'center')
  text('Desko · Codex', left + 68, 91, 34, ink, 700)
  text(data.title, right, 90, 29, muted, 600, 'right')

  text('总 Token', left, 177, 30, muted, 500)
  text(compact(data.totals.totalTokens), left, 287, 106, mark, 700, 'left', MONO)
  text(data.period, right, 275, 24, muted, 400, 'right')

  const cached = data.totals.cachedInputTokens
  const fresh = Math.max(0, data.totals.inputTokens - cached)
  const output = data.totals.outputTokens
  const total = fresh + cached + output
  ctx.save()
  ctx.beginPath()
  ctx.roundRect(left, 326, contentWidth, 17, 8)
  ctx.clip()
  ctx.fillStyle = line
  ctx.fillRect(left, 326, contentWidth, 17)
  let offset = left
  for (const [amount, color] of [[fresh, '#3b82f6'], [cached, mark], [output, '#f59e0b']] as const) {
    const segment = total ? contentWidth * amount / total : 0
    ctx.fillStyle = color
    ctx.fillRect(offset, 326, segment, 17)
    offset += segment
  }
  ctx.restore()

  const cacheRate = data.totals.inputTokens > 0 ? cached * 100 / data.totals.inputTokens : 0
  const { points } = data
  const peak = Math.max(1, ...points.map(point => point.totalTokens))
  const slot = contentWidth / Math.max(1, points.length)
  const barWidth = Math.min(84, slot * .63)
  const baseline = 565
  text('最近 7 日用量', left, 402, 27, muted, 500)
  text(data.trendPeriod, right, 402, 22, muted, 400, 'right', MONO)
  ctx.fillStyle = line
  ctx.fillRect(left, baseline, contentWidth, 2)
  points.forEach((point, i) => {
    const x = left + slot * (i + .5)
    const barHeight = 131 * point.totalTokens / peak
    if (barHeight > 0) {
      ctx.fillStyle = mark
      ctx.beginPath()
      ctx.roundRect(x - barWidth / 2, baseline - barHeight, barWidth, barHeight, Math.min(8, barHeight / 2))
      ctx.fill()
    }
    text(point.label, x, 599, 21, muted, 400, 'center', MONO)
  })

  const metrics = [
    ...(showCost ? [{ label: '估算金额', value: formatUsageCost(data.totals.estimatedCostUsd) }] : []),
    { label: '缓存命中率', value: `${cacheRate.toFixed(1)}%` },
    { label: '活跃会话', value: compact(data.totals.sessionCount) },
  ]
  metrics.forEach(({ label, value }, i) => {
    const x = left + i * contentWidth / metrics.length
    text(label, x, 670, 24, muted)
    text(value, x, 722, 42, ink, 600, 'left', MONO)
  })
  text('GENERATED BY DESKO', left, 786, 21, muted, 400, 'left', MONO)
  text(`${width} × ${height} PNG · ${data.asOf}`, right, 786, 21, muted, 400, 'right', MONO)

  return new Promise((resolve, reject) => canvas.toBlob(blob => blob ? resolve(blob) : reject(new Error('无法生成 PNG 图片，请重试')), 'image/png'))
}
