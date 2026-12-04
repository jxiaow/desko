import { expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { settingsApi } from '../../services/api/settings'
import WebSettingsDialog from './WebSettingsDialog.vue'
import { appearance, chooseTheme, chooseAccent } from '../../services/theme'

vi.mock('../../services/api/settings', () => ({ settingsApi: { setSetting: vi.fn(async () => {}) } }))

it('浏览器设置复用主题设置且退出只通知父级', async () => {
  setActivePinia(createPinia())
  const wrapper = mount(WebSettingsDialog)
  expect(wrapper.text()).not.toContain('备份')
  expect(wrapper.findAll('.theme-chip-name').map(name => name.text())).toEqual(['曜石深色', '瓷白浅色'])
  await chooseTheme('paper')
  vi.clearAllMocks()
  await wrapper.get('button[aria-label="曜石深色"]').trigger('click')
  await flushPromises()
  expect(settingsApi.setSetting).toHaveBeenCalledWith('theme', 'ink')
  await wrapper.get('.dialog-footer .btn-danger-soft').trigger('click')
  expect(wrapper.emitted('lock')).toHaveLength(1)
  wrapper.unmount()
})

it.each(['paper', 'ink'] as const)('%s 提供十二种强调色且只保存用户所选的颜色', async (theme) => {
  setActivePinia(createPinia())
  await chooseTheme(theme)
  await chooseAccent('rose')
  vi.clearAllMocks()
  const wrapper = mount(WebSettingsDialog)
  const accents = wrapper.findAll('input[type="radio"]')
  expect(accents).toHaveLength(12)
  expect(accents.filter(radio => (radio.element as HTMLInputElement).checked).map(radio => radio.attributes('aria-label'))).toEqual(['玫瑰'])
  expect(wrapper.text()).not.toContain('背景氛围')

  await wrapper.get('input[aria-label="青"]').trigger('change')
  await flushPromises()
  expect(appearance).toMatchObject({ theme, accent: 'teal' })
  expect(settingsApi.setSetting).toHaveBeenCalledExactlyOnceWith('accent', 'teal')
  wrapper.unmount()
})
