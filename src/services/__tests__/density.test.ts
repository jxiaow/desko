import { afterEach, expect, it, vi } from 'vitest'
import { chooseDensity, density, initializeDensity } from '../density'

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
  vi.spyOn(Storage.prototype, 'getItem').mockImplementation(blocked)
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(blocked)
  initializeDensity()
  expect(density.value).toBe('comfortable')
  expect(chooseDensity('compact')).toBe(false)
  expect(density.value).toBe('compact')
  expect(document.documentElement.dataset.density).toBe('compact')
})
