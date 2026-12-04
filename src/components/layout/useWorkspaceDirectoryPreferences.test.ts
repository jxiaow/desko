import { beforeEach, expect, it, vi } from 'vitest'
import { settingsApi } from '../../services/api/settings'
import { useWorkspaceDirectoryPreferences } from './useWorkspaceDirectoryPreferences'

vi.mock('../../services/api/settings', () => ({ settingsApi: { getSetting: vi.fn(), setSetting: vi.fn() } }))

beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(settingsApi.getSetting).mockResolvedValue('')
  vi.mocked(settingsApi.setSetting).mockResolvedValue(undefined)
})

it.each(['', '{', 'null', '[]', 'false'])('无有效目录偏好 %s 时默认收起', async saved => {
  vi.mocked(settingsApi.getSetting).mockResolvedValue(saved)
  const preferences = useWorkspaceDirectoryPreferences()
  await preferences.restore()
  expect(preferences.open.value).toEqual({})
  expect(settingsApi.setSetting).not.toHaveBeenCalled()
})

it('仅恢复有目录的模块与布尔值，不在读取时回写', async () => {
  vi.mocked(settingsApi.getSetting).mockResolvedValue('{"notes":true,"entries":false,"unknown":true}')
  const preferences = useWorkspaceDirectoryPreferences()
  await preferences.restore()
  expect(preferences.open.value).toEqual({ entries: false })
  vi.mocked(settingsApi.getSetting).mockResolvedValue('{"notes":"true","entries":null}')
  await preferences.restore()
  expect(preferences.open.value).toEqual({})
  expect(settingsApi.setSetting).not.toHaveBeenCalled()
})

it('读取失败仍可打开并保存目录', async () => {
  vi.mocked(settingsApi.getSetting).mockRejectedValue(new Error('unavailable'))
  const preferences = useWorkspaceDirectoryPreferences()
  await preferences.restore()
  await preferences.setVisible('entries', true)
  expect(preferences.open.value.entries).toBe(true)
  expect(settingsApi.setSetting).toHaveBeenCalledWith('workspace_directory_open', '{"entries":true}')
})

it('快速开关串行保存，后续操作不会被较早的写入覆盖', async () => {
  let finishFirst!: () => void
  vi.mocked(settingsApi.setSetting).mockImplementationOnce(() => new Promise(resolve => { finishFirst = resolve }))
  const preferences = useWorkspaceDirectoryPreferences()
  const first = preferences.setVisible('entries', true)
  const second = preferences.setVisible('entries', false)
  const third = preferences.setVisible('entries', true)
  await vi.waitFor(() => expect(settingsApi.setSetting).toHaveBeenCalledTimes(1))
  expect(preferences.open.value).toEqual({ entries: true })
  finishFirst()
  await Promise.all([first, second, third])
  expect(vi.mocked(settingsApi.setSetting).mock.calls).toEqual([
    ['workspace_directory_open', '{"entries":true}'],
    ['workspace_directory_open', '{"entries":false}'],
    ['workspace_directory_open', '{"entries":true}'],
  ])
})

it('一次保存失败不阻断后续保存，也不回滚当前展开状态', async () => {
  vi.mocked(settingsApi.setSetting).mockRejectedValueOnce(new Error('unavailable'))
  const preferences = useWorkspaceDirectoryPreferences()
  await expect(preferences.setVisible('entries', true)).rejects.toThrow('unavailable')
  expect(preferences.open.value.entries).toBe(true)
  await preferences.setVisible('entries', false)
  expect(settingsApi.setSetting).toHaveBeenLastCalledWith('workspace_directory_open', '{"entries":false}')
})

it('展开和固定状态分别恢复，不会把旧展开设置当成固定', async () => {
  vi.mocked(settingsApi.getSetting).mockImplementation(async key => key === 'workspace_directory_open' ? '{"entries":true}' : '')
  const preferences = useWorkspaceDirectoryPreferences()
  await preferences.restore()
  expect(preferences.open.value).toEqual({ entries: true })
  expect(preferences.pinned.value).toEqual({})
  vi.mocked(settingsApi.getSetting).mockImplementation(async key => key === 'workspace_directory_pinned' ? '{"entries":true}' : '')
  await preferences.restore()
  expect(preferences.open.value).toEqual({})
  expect(preferences.pinned.value).toEqual({ entries: true })
})

it('手动关闭不会清除收藏目录的固定状态', async () => {
  const preferences = useWorkspaceDirectoryPreferences()
  await preferences.setPinned('entries', true)
  await preferences.setVisible('entries', false)
  expect(preferences.pinned.value.entries).toBe(true)
  expect(settingsApi.setSetting).toHaveBeenCalledWith('workspace_directory_pinned', '{"entries":true}')
  await preferences.setPinned('entries', false)
  expect(settingsApi.setSetting).toHaveBeenLastCalledWith('workspace_directory_pinned', '{"entries":false}')
})

it('固定保存失败不阻断随后取消固定或打开目录', async () => {
  const preferences = useWorkspaceDirectoryPreferences()
  vi.mocked(settingsApi.setSetting).mockRejectedValueOnce(new Error('unavailable'))
  await expect(preferences.setPinned('entries', true)).rejects.toThrow('unavailable')
  await preferences.setVisible('entries', true)
  await preferences.setPinned('entries', false)
  expect(preferences.pinned.value.entries).toBe(false)
  expect(settingsApi.setSetting).toHaveBeenLastCalledWith('workspace_directory_pinned', '{"entries":false}')
})
