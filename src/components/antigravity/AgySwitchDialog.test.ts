import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { agyAction } from '../../services/api/antigravity'
import AgySwitchDialog from './AgySwitchDialog.vue'

vi.mock('../../services/api/antigravity', async importOriginal => ({
  ...await importOriginal<typeof import('../../services/api/antigravity')>(),
  agyAction: vi.fn(),
}))
vi.mock('../../stores/toast', () => ({ useToastStore: () => ({ showToast: vi.fn() }) }))

let wrapper: VueWrapper
beforeEach(() => {
  vi.resetAllMocks()
  wrapper = mount(AgySwitchDialog, {
    props: {
      account: { id: 'test', email: 'test@example.invalid', deleted: false, quota: null },
      distros: ['Ubuntu', 'Debian'], statuses: {}, wslOnly: false, discoveryError: '', windowsError: '', loading: false, loadError: '',
    },
    global: { stubs: { Teleport: true } },
  })
})
afterEach(() => { if (wrapper.exists()) wrapper.unmount() })

it('锁定卸载后即使 Windows 请求成功也不会开始切换 WSL', async () => {
  let finishWindows!: () => void
  vi.mocked(agyAction).mockReturnValueOnce(new Promise(resolve => {
    finishWindows = () => resolve({ email: 'test@example.invalid' })
  }))
  await wrapper.get('.wsl-target input').setValue(true)
  await wrapper.get('.btn-danger').trigger('click')
  wrapper.unmount()
  finishWindows()
  await flushPromises()
  expect(agyAction).toHaveBeenCalledOnce()
  expect(wrapper.emitted('switched')).toBeUndefined()
})

it('Windows 切换失败时保留对话框，不会继续中断 WSL 任务', async () => {
  vi.mocked(agyAction).mockRejectedValueOnce(new Error('请检查权限'))
  await wrapper.get('.wsl-target input').setValue(true)
  await wrapper.get('.btn-danger').trigger('click')
  await flushPromises()
  expect(wrapper.get('[role=alert]').text()).toContain('未操作 WSL')
  expect(agyAction).toHaveBeenCalledOnce()
  expect(agyAction).toHaveBeenCalledWith('switch', { id: 'test', target: { kind: 'windows' } })
  expect(wrapper.emitted('close')).toBeUndefined()
})

it('已选发行版消失后不能自动换成其他发行版或 Windows', async () => {
  await wrapper.get('.wsl-target input').setValue(true)
  await wrapper.setProps({ distros: ['Debian'] })
  expect(wrapper.text()).toContain('重新选择')
  expect(wrapper.get('.btn-danger').attributes('disabled')).toBeDefined()
  await wrapper.get('.btn-danger').trigger('click')
  expect(agyAction).not.toHaveBeenCalled()
})
