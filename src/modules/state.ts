import { isWebRuntime } from '../services/runtime'
import { computed, reactive } from 'vue'
import { settingsApi } from '../services/api/settings'
import { MODULE_GROUPS, MODULES, moduleById, type ModuleId } from './registry'

export const WEB_MODULE_IDS = ['notes', 'entries', 'files', 'mfa', 'fileshare', 'tunnel', 'codex'] as const
const WEB_MODULES = new Set<ModuleId>(WEB_MODULE_IDS)
const availableInRuntime = (id: ModuleId) => !isWebRuntime() || WEB_MODULES.has(id)

/** 模块一律默认关：库里没写过这个键就没有侧栏入口，落地页交给 /start 空态。 */
export const moduleFlags = reactive<Record<ModuleId, boolean>>(
  Object.fromEntries(MODULES.map((m) => [m.id, false])) as Record<ModuleId, boolean>
)

let loaded = false

function parseFlag(raw: string): boolean {
  return raw === 'true'
}

/** bootstrap 阶段跑一次：路由、侧栏、设置页都必须在挂载前就看到终态开关 */
export async function loadModuleFlags(): Promise<void> {
  if (loaded) return
  // Browser module settings require a login; keep every route closed until then.
  if (isWebRuntime()) return
  await Promise.all(
    MODULES.filter(m => availableInRuntime(m.id)).map(async (m) => {
      try {
        moduleFlags[m.id] = parseFlag(await settingsApi.getSetting(m.settingKey))
      } catch {
        /* 读不到就按注册表缺省 */
      }
    })
  )
  loaded = true
}

export async function refreshWebModuleFlags(): Promise<void> {
  const flags = await Promise.all(WEB_MODULE_IDS.map(async id => {
    const module = moduleById(id)
    return [id, parseFlag(await settingsApi.getSetting(module.settingKey))] as const
  }))
  for (const [id, on] of flags) moduleFlags[id] = on
}

export function isModuleEnabled(id: ModuleId): boolean {
  return availableInRuntime(id) && moduleFlags[id]
}

export const enabledModules = computed(() => MODULES.filter((m) => isModuleEnabled(m.id)))

/** 设置页按语义分组展示当前运行时可用的全部模块。 */
export const allModuleGroups = computed(() =>
  MODULE_GROUPS.map((g) => ({
    id: g.id,
    label: g.label,
    modules: MODULES.filter((m) => availableInRuntime(m.id) && m.group === g.id),
  })).filter((group) => group.modules.length)
)

/** 桌面与浏览器共用分组，启停模块后同时更新各处导航。 */
export const moduleGroups = computed(() =>
  MODULE_GROUPS.map((g) => ({
    id: g.id,
    label: g.label,
    modules: enabledModules.value.filter((m) => m.group === g.id),
  })).filter((group) => group.modules.length)
)
export const webModuleGroups = moduleGroups

/** 落地页：启用模块里排最前的那个；全关时没有页面可去，交给空态壳 */
export function landingPath(): string | null {
  const first = enabledModules.value[0]
  return first ? '/' + first.id : null
}

export async function setModuleEnabled(id: ModuleId, on: boolean): Promise<void> {
  if (!availableInRuntime(id)) throw new Error('此模块仅在桌面版可用')
  const m = moduleById(id)
  const prev = moduleFlags[id]
  moduleFlags[id] = on
  loaded = true
  try {
    await settingsApi.setSetting(m.settingKey, on.toString())
  } catch (e) {
    // 写设置失败：扳回开关，别让侧栏出现一个没落库的入口
    moduleFlags[id] = prev
    throw e
  }
  if (!on && m.onDisable) {
    try {
      await m.onDisable()
    } catch {
      /* 停不掉由作业对象/端口超时兜底，不打断关开关这个动作 */
    }
  }
}

/** 解锁后只给启用的模块补它那份数据；关掉的模块连一次 invoke 都不该发 */
export async function bootEnabledModules(): Promise<void> {
  await Promise.all(enabledModules.value.map((m) => m.boot?.()))
}

/** 关闭过的模块也可能有待保存内容和敏感缓存，锁定时一并处理。 */
export async function flushModulesBeforeLock(): Promise<void> {
  await Promise.all(MODULES.filter(m => availableInRuntime(m.id)).map(m => m.beforeLock?.()))
}

/** 锁定：各模块收回会话态，不受当前开关影响。 */
export function lockEnabledModules(): void {
  for (const m of MODULES) m.onLock?.()
}
