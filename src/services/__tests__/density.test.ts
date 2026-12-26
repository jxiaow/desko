import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { chooseDensity, density, initializeDensity } from '../density'

function createMemoryStorage(): Storage {
  const map = new Map<string, string>()
  return {
    get length() { return map.size },
    clear: () => map.clear(),
    getItem: (key: string) => map.get(key) ?? null,
    key: (index: number) => [...map.keys()][index] ?? null,
    removeItem: (key: string) => { map.delete(key) },
    setItem: (key: string, value: string) => { map.set(key, String(value)) },
  }
}

beforeEach(() => {
  if (typeof globalThis.localStorage?.getItem !== 'function') {
    Object.defineProperty(globalThis, 'localStorage', {
      value: createMemoryStorage(),
      configurable: true,
      writable: true,
    })
  }
})

afterEach(() => {
  vi.restoreAllMocks()
  localStorage.removeItem('desko.ui.density')
  initializeDensity()
  delete document.documentElement.dataset.density
})

it('restores compact spacing before the workspace renders', () => {
  localStorage.setItem('desko.ui.density', 'compact')
  initializeDensity()
  expect(density.value).toBe('compact')
  expect(document.documentElement.dataset.density).toBe('compact')
  expect(chooseDensity('comfortable')).toBe(true)
  expect(localStorage.getItem('desko.ui.density')).toBe('comfortable')
})

it('ignores an unknown density without changing stored data', () => {
  localStorage.setItem('desko.ui.density', 'other')
  initializeDensity()
  expect(document.documentElement.dataset.density).toBe('comfortable')
  expect(localStorage.getItem('desko.ui.density')).toBe('other')
})

it('keeps the interface usable when storage is unavailable', () => {
  const blocked = () => { throw new DOMException('Blocked', 'SecurityError') }
  // jsdom 的 Storage 实例使用命名属性，直接 spy 实例方法会变成写入同名键。
  const storage = localStorage instanceof Storage ? Storage.prototype : localStorage
  vi.spyOn(storage, 'getItem').mockImplementation(blocked)
  vi.spyOn(storage, 'setItem').mockImplementation(blocked)
  initializeDensity()
  expect(density.value).toBe('comfortable')
  expect(chooseDensity('compact')).toBe(false)
  expect(density.value).toBe('compact')
  expect(document.documentElement.dataset.density).toBe('compact')
})
