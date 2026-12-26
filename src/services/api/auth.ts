import { invoke } from '../transport'

export interface ActiveQuotaTimers {
  codex: 'page' | 'hud' | null
  agyDistro: string | null
}

export const authApi = {
  isInitialized: (): Promise<boolean> => invoke('is_initialized'),
  setupMasterPassword: (password: string): Promise<void> =>
    invoke('setup_master_password', { password }),
  unlock: (password: string): Promise<void> =>
    invoke('unlock', { password }),
  lock: (timers?: ActiveQuotaTimers): Promise<void> => timers ? invoke('lock', { timers }) : invoke('lock'),
  lockForIdle: (timers?: ActiveQuotaTimers): Promise<boolean> => timers ? invoke('lock_for_idle', { timers }) : invoke('lock_for_idle'),
  resumeIdleLock: (): Promise<boolean> => invoke('resume_idle_lock'),
  changeMasterPassword: (oldPassword: string, newPassword: string): Promise<void> =>
    invoke('change_master_password', { oldPassword, newPassword }),
}
