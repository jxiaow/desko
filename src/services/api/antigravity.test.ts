import { describe, expect, it } from 'vitest'
import { agyQuotaModelRemaining, agyQuotaRemaining, agyQuotaWindows, type AgyAccount } from './antigravity'

function makeAccount(groups: NonNullable<AgyAccount['quota']>['groups']): AgyAccount {
  return {
    id: 'acc-1',
    email: 'dev@example.com',
    deleted: false,
    quota: { groups, updatedAt: 1_700_000_000_000 },
  }
}

describe('antigravity quota selection', () => {
  it('prefers Gemini 5h and weekly buckets over lower third-party model buckets', () => {
    const account = makeAccount([
      {
        name: 'Claude and GPT models',
        buckets: [
          { id: 'hourly', name: '5h', window: '5h', remaining: 0.05, resetTime: '2026-12-13T12:00:00Z' },
          { id: 'weekly', name: '7d', window: 'weekly', remaining: 0, resetTime: '2026-12-20T00:00:00Z' },
        ],
      },
      {
        name: 'Gemini Models',
        buckets: [
          { id: 'hourly', name: '5h', window: '5h', remaining: 0.82, resetTime: '2026-12-13T14:00:00Z' },
          { id: 'weekly', name: '7d', window: 'weekly', remaining: 0.91, resetTime: '2026-12-20T00:00:00Z' },
        ],
      },
    ])

    expect(agyQuotaWindows(account)).toEqual([
      { id: '5h', name: '5h', window: '5h', remaining: 0.82, resetTime: '2026-12-13T14:00:00Z' },
      { id: 'weekly', name: '7d', window: 'weekly', remaining: 0.91, resetTime: '2026-12-20T00:00:00Z' },
    ])
    expect(agyQuotaRemaining(account)).toBe(0.82)
  })

  it('does not mix third-party weekly quota when Gemini only exposes 5h', () => {
    const account = makeAccount([
      {
        name: 'Gemini Models',
        buckets: [
          { id: 'hourly', name: '5h', window: '5h', remaining: 0.75, resetTime: null },
        ],
      },
      {
        name: 'Claude and GPT models',
        buckets: [
          { id: 'hourly', name: '5h', window: '5h', remaining: 0.1, resetTime: null },
          { id: 'weekly', name: '7d', window: 'weekly', remaining: 0.2, resetTime: null },
        ],
      },
    ])

    expect(agyQuotaWindows(account)).toEqual([
      { id: '5h', name: '5h', window: '5h', remaining: 0.75, resetTime: null },
    ])
  })

  it('takes the lowest remaining across multiple Gemini groups', () => {
    const account = makeAccount([
      {
        name: 'Gemini Pro',
        buckets: [
          { id: 'hourly', name: '5h', window: '5h', remaining: 0.6, resetTime: null },
          { id: 'weekly', name: '7d', window: 'weekly', remaining: 0.8, resetTime: null },
        ],
      },
      {
        name: 'Gemini Flash',
        buckets: [
          { id: 'hourly', name: '5h', window: '5h', remaining: 0.9, resetTime: null },
          { id: 'weekly', name: '7d', window: 'weekly', remaining: 0.5, resetTime: null },
        ],
      },
    ])

    expect(agyQuotaWindows(account).map(bucket => [bucket.id, bucket.remaining])).toEqual([
      ['5h', 0.6],
      ['weekly', 0.5],
    ])
  })

  it('falls back to available groups when no Gemini group or bucket exists', () => {
    const account = makeAccount([
      {
        name: 'Default Models',
        buckets: [
          { id: 'hourly', name: '5h', window: '5h', remaining: 0.4, resetTime: null },
          { id: 'weekly', name: '7d', window: 'weekly', remaining: 0.7, resetTime: null },
        ],
      },
    ])

    expect(agyQuotaWindows(account).map(bucket => [bucket.id, bucket.remaining])).toEqual([
      ['5h', 0.4],
      ['weekly', 0.7],
    ])
    expect(agyQuotaRemaining(account)).toBe(0.4)
  })

  it('prefers Gemini buckets by id or name for model-level fallback quotas', () => {
    const account = makeAccount([
      {
        name: '模型额度',
        buckets: [
          { id: 'claude-3-7', name: 'Claude', window: null, remaining: 0.1, resetTime: null },
          { id: 'gemini-2.5-pro', name: 'Gemini 2.5 Pro', window: null, remaining: 0.72, resetTime: null },
        ],
      },
    ])

    expect(agyQuotaModelRemaining(account)).toBe(0.72)
  })
})
