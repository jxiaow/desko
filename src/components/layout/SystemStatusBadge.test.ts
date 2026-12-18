import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { ref, shallowRef } from 'vue'
import SystemStatusBadge from './SystemStatusBadge.vue'

const pushMock = vi.fn(() => Promise.resolve())
const state = vi.hoisted(() => ({
  liveRunning: false,
  diskLow: [] as string[],
  diskLimits: {} as Record<string, number>,
  diskError: undefined as string | undefined,
}))

const liveRef = ref(false)
const diskAlertsRef = shallowRef<{ limits: Record<string, number>; low: string[]; error?: string }>({
  limits: {},
  low: [],
})

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: pushMock }),
}))

vi.mock('../../modules/state', () => ({
  enabledModules: {
    get value() {
      return [
        {
          id: 'fileshare',
          title: '文件传输',
          icon: 'navLan',
          live: () => liveRef.value,
        },
        {
          id: 'disk',
          title: '磁盘空间',
          icon: 'disk',
        },
      ]
    },
  },
}))

vi.mock('../../services/diskMonitor', () => ({
  get diskAlerts() {
    return diskAlertsRef
  },
}))

describe('SystemStatusBadge', () => {
  beforeEach(() => {
    pushMock.mockClear()
    liveRef.value = false
    diskAlertsRef.value = { limits: {}, low: [] }
    state.liveRunning = false
    state.diskLow = []
    state.diskLimits = {}
    state.diskError = undefined
  })

  it('无运行态服务且无磁盘预警时不渲染', () => {
    const wrapper = mount(SystemStatusBadge, {
      global: { stubs: { PopoverMenu: { template: '<div><slot /></div>' } } },
    })
    expect(wrapper.find('.sys-status-pill').exists()).toBe(false)
  })

  it('存在后台运行服务时展示胶囊并支持点击跳转', async () => {
    liveRef.value = true
    const wrapper = mount(SystemStatusBadge, {
      global: { stubs: { PopoverMenu: { template: '<div class="stub-pop"><slot /></div>' } } },
    })
    const pill = wrapper.find('.sys-status-pill')
    expect(pill.exists()).toBe(true)
    expect(pill.text()).toContain('文件传输运行中')

    await pill.trigger('click')
    const row = wrapper.find('.sys-row')
    expect(row.exists()).toBe(true)
    await row.trigger('click')
    expect(pushMock).toHaveBeenCalledWith({ name: 'fileshare' })
  })

  it('存在低空间磁盘预警时优先高亮并支持直达磁盘模块', async () => {
    diskAlertsRef.value = { limits: { 'C:\\': 20 }, low: ['C:\\'] }
    const wrapper = mount(SystemStatusBadge, {
      global: { stubs: { PopoverMenu: { template: '<div class="stub-pop"><slot /></div>' } } },
    })
    const pill = wrapper.find('.sys-status-pill')
    expect(pill.exists()).toBe(true)
    expect(pill.classes()).toContain('is-alert')
    expect(pill.text()).toContain('C:\\ 空间不足')

    await pill.trigger('click')
    await wrapper.find('.sys-row').trigger('click')
    expect(pushMock).toHaveBeenCalledWith({ name: 'disk' })
  })
})
