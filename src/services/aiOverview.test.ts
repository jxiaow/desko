import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const {
  mockModuleFlags,
  mockCodexAccounts,
  mockCodexCurrent,
  mockCodexLoaded,
  mockCodexUsageToday,
  mockQuotaAlertThreshold,
  mockRefreshCodexAccounts,
  mockRefreshCodexQuotas,
  mockLoadCodexTodayUsage,
  mockAgyAction,
  mockAgyQuotaSettings,
} = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    mockModuleFlags: { codex: true, antigravity: true },
    mockCodexAccounts: ref<any[]>([]),
    mockCodexCurrent: ref<any>(null),
    mockCodexLoaded: ref(true),
    mockCodexUsageToday: ref<any>(null),
    mockQuotaAlertThreshold: ref(20),
    mockRefreshCodexAccounts: vi.fn().mockResolvedValue(undefined),
    mockRefreshCodexQuotas: vi.fn().mockResolvedValue(undefined),
    mockLoadCodexTodayUsage: vi.fn().mockResolvedValue(undefined),
    mockAgyAction: vi.fn(),
    mockAgyQuotaSettings: { interval: 10, threshold: 20 },
  }
})

vi.mock('../modules/state', () => ({
  moduleFlags: mockModuleFlags,
}))

vi.mock('./codexState', () => ({
  accounts: mockCodexAccounts,
  currentAccount: mockCodexCurrent,
  loaded: mockCodexLoaded,
  usageToday: mockCodexUsageToday,
  quotaAlertThreshold: mockQuotaAlertThreshold,
  refreshAccounts: mockRefreshCodexAccounts,
  refreshQuotas: mockRefreshCodexQuotas,
  loadTodayUsage: mockLoadCodexTodayUsage,
}))

vi.mock('./api/antigravity', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./api/antigravity')>()
  return {
    ...actual,
    agyAction: mockAgyAction,
    agyQuotaSettings: mockAgyQuotaSettings,
  }
})

import {
  agyOverview,
  aiLowestQuota,
  aiOverviewLastRefreshedAt,
  aiOverviewPlatforms,
  aiOverviewSevere,
  aiOverviewVisible,
  aiTodayTotalCostUsd,
  aiTodayTotalTokens,
  codexOverview,
  refreshAiOverview,
  resetAiOverview,
} from './aiOverview'

describe('aiOverview', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockModuleFlags.codex = true
    mockModuleFlags.antigravity = true
    mockCodexLoaded.value = true
    mockCodexAccounts.value = []
    mockCodexCurrent.value = null
    mockCodexUsageToday.value = null
    mockQuotaAlertThreshold.value = 20
    mockAgyQuotaSettings.threshold = 20
    resetAiOverview()
  })

  afterEach(() => {
    resetAiOverview()
  })

  it('aggregates today tokens, cost, and lowest quota across Codex and Antigravity', async () => {
    mockCodexCurrent.value = {
      id: 'codex-1',
      email: 'dev@example.com',
      account_name: 'Work Codex',
      auth_mode: 'oauth',
      quota: {
        hourly_window_present: true,
        hourly_percentage: 68,
        hourly_window_minutes: 300,
        weekly_window_present: true,
        weekly_percentage: 15,
        weekly_window_minutes: 10080,
      },
      quota_error: null,
      usage_updated_at: 1_700_000_000,
    }
    mockCodexAccounts.value = [mockCodexCurrent.value]
    mockCodexUsageToday.value = {
      totalTokens: 82_000,
      estimatedCostUsd: 0.42,
    }

    mockAgyAction.mockImplementation(async (action: string) => {
      if (action === 'todayUsage') {
        return { sources: { windows: 30_000, 'wsl:Ubuntu': 12_000 }, failedSources: [], discoveryFailed: false }
      }
      if (action === 'list') {
        return {
          accounts: [
            {
              id: 'agy-1',
              email: 'agy@example.com',
              deleted: false,
              quota: {
                updatedAt: Date.now(),
                groups: [
                  {
                    name: 'Gemini',
                    buckets: [
                      { id: 'g5h', name: 'Gemini 5h', window: '5h', remaining: 0.55, resetTime: null },
                      { id: 'gw', name: 'Gemini Weekly', window: 'weekly', remaining: 0.8, resetTime: null },
                    ],
                  },
                ],
              },
            },
          ],
          targets: { distros: ['Ubuntu'], runningDistros: ['Ubuntu'] },
        }
      }
      if (action === 'status') {
        return { version: '1.5.22', email: 'agy@example.com', signedIn: true }
      }
      return null
    })

    await refreshAiOverview(false)

    expect(aiOverviewVisible.value).toBe(true)
    expect(aiOverviewPlatforms.value).toHaveLength(2)
    expect(aiTodayTotalTokens.value).toBe(124_000)
    expect(aiTodayTotalCostUsd.value).toBe(0.42)
    expect(aiLowestQuota.value).toBe(15)
    expect(aiOverviewSevere.value).toBe(true)
    expect(codexOverview.value?.accountLabel).toBe('Work Codex')
    expect(agyOverview.value?.accountLabel).toBe('agy@example.com')
    expect(agyOverview.value?.todayTokens).toBe(42_000)
    expect(aiOverviewLastRefreshedAt.value).not.toBeNull()
  })

  it('requests live remote quotas when forceQuota is true', async () => {
    mockCodexCurrent.value = { id: 'codex-1', email: 'dev@example.com', auth_mode: 'oauth', quota: null }
    mockCodexAccounts.value = [mockCodexCurrent.value]
    mockAgyAction.mockImplementation(async (action: string) => {
      if (action === 'todayUsage') return { sources: { windows: 5_000 }, failedSources: [], discoveryFailed: false }
      if (action === 'list') {
        return {
          accounts: [{ id: 'agy-1', email: 'agy@example.com', deleted: false, quota: null }],
          targets: { distros: [], runningDistros: [] },
        }
      }
      if (action === 'status') return { version: '1.5.22', email: 'agy@example.com', signedIn: true }
      if (action === 'quota') {
        return [{
          id: 'agy-1',
          email: 'agy@example.com',
          deleted: false,
          quota: {
            updatedAt: Date.now(),
            groups: [{ name: 'Gemini', buckets: [{ id: 'g5h', name: '5h', window: '5h', remaining: 0.9, resetTime: null }] }],
          },
        }]
      }
      return null
    })

    await refreshAiOverview(true)

    expect(mockRefreshCodexAccounts).toHaveBeenCalledWith({ silent: true })
    expect(mockRefreshCodexQuotas).toHaveBeenCalledWith(['codex-1'], { silent: true })
    expect(mockLoadCodexTodayUsage).toHaveBeenCalledTimes(1)
    expect(mockAgyAction).toHaveBeenCalledWith('quota', { id: 'agy-1', target: { kind: 'windows' } })
    expect(agyOverview.value?.lowestPercentage).toBe(90)
  })

  it('clears cached AGY state on resetAiOverview', async () => {
    mockAgyAction.mockImplementation(async (action: string) => {
      if (action === 'todayUsage') return { sources: { windows: 10_000 }, failedSources: [], discoveryFailed: false }
      if (action === 'list') return { accounts: [], targets: { distros: [], runningDistros: [] } }
      if (action === 'status') return { version: '1.5.22', email: null, signedIn: false }
      return null
    })

    await refreshAiOverview(false)
    expect(agyOverview.value?.todayTokens).toBe(10_000)

    resetAiOverview()
    expect(agyOverview.value?.todayTokens).toBeNull()
    expect(aiOverviewLastRefreshedAt.value).toBeNull()
  })
})
