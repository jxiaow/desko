<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { isWebRuntime } from '../../services/runtime'
import { useAuthStore } from '../../stores/auth'
import AuthLandscape from './AuthLandscape.vue'
import BrandLogo from '../shared/BrandLogo.vue'
import AppIcon from '../shared/AppIcon.vue'

const emit = defineEmits<{ unlockComplete: [] }>()
const auth = useAuthStore()
const webRuntime = isWebRuntime()
const idleLocked = computed(() => !webRuntime && auth.appState === 'idle-locked')

const unlockPwd = ref('')
const unlockErr = ref('')
const unlocking = ref(false)
const stackEl = ref<HTMLElement | null>(null)
const revealed = ref(false)

const onUnlockSuccess = () => {
  emit('unlockComplete')
}

// ---------- 实时时钟与日期 ----------
const weekDays = ['星期日', '星期一', '星期二', '星期三', '星期四', '星期五', '星期六']
const currentTime = ref('')
const currentDate = ref('')
let clockTimer: number | null = null

const updateClock = () => {
  const now = new Date()
  const hours = String(now.getHours()).padStart(2, '0')
  const minutes = String(now.getMinutes()).padStart(2, '0')
  const month = now.getMonth() + 1
  const date = now.getDate()
  const day = weekDays[now.getDay()]
  currentTime.value = `${hours}:${minutes}`
  currentDate.value = `${month}月${date}日 ${day}`
}

// ---------- 题词库与逐字错峰补间 ----------
const quotes = [
  '博观而约取，厚积而薄发。',
  '山重水复疑无路，柳暗花明又一村。',
  '流水不争先，争的是滔滔不绝。',
  '静以修身，俭以养德，非淡泊无以明志，非宁静无以致远。',
  '星光不问赶路人，时光不负有心人。',
  '日日行，不怕千万里；常常做，不怕千万事。',
  '行远自迩，登高自卑。',
  '不弛于空想，不骛于虚声。',
  '慢品人间烟火气，闲观万事岁月长。',
  '知不足而奋进，望远山而力行。',
]

const quoteIndex = ref(Math.floor(Math.random() * quotes.length))
/** pending = 新一句还没上台（字符停在隐态），in/out 决定往哪个方向补间 */
const quotePhase = ref<'pending' | 'in' | 'out'>('pending')
const currentQuote = ref(quotes[quoteIndex.value])
/** inline-block 会把纯空格折掉，占位符得用不换行空格 */
const quoteChars = computed(() =>
  [...currentQuote.value].map((c) => (c === ' ' ? '\u00A0' : c)))
let quoteTimer: number | null = null
let quoteSwap: number | null = null

const enterQuote = () => {
  nextTick(() => requestAnimationFrame(() => requestAnimationFrame(() => { quotePhase.value = 'in' })))
}

/** 逐字错峰换句：旧句 12ms/字离场，新句重挂后 24ms/字进场 */
const rotateQuote = () => {
  if (quotePhase.value !== 'in') return
  quotePhase.value = 'out'
  quoteSwap = window.setTimeout(() => {
    quoteIndex.value = (quoteIndex.value + 1) % quotes.length
    currentQuote.value = quotes[quoteIndex.value]
    quotePhase.value = 'pending'
    enterQuote()
  }, 340)
}

/** 报错时解锁中枢 X 轴轻晃（0.35s）；WAAPI 直接驱动，不重建 DOM，输入焦点不丢 */
const shake = () => {
  if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) return
  stackEl.value?.animate?.(
    [
      { transform: 'translateX(0)' },
      { transform: 'translateX(-5px)' },
      { transform: 'translateX(4px)' },
      { transform: 'translateX(-3px)' },
      { transform: 'translateX(2px)' },
      { transform: 'translateX(0)' },
    ],
    { duration: 350, easing: 'cubic-bezier(0.36, 0.07, 0.19, 0.97)' },
  )
}

const doUnlock = async () => {
  if (unlocking.value) return
  unlocking.value = true
  unlockErr.value = ''
  try {
    if (idleLocked.value) await auth.resumeIdleLock(onUnlockSuccess)
    else await auth.unlock(unlockPwd.value, onUnlockSuccess)
  } catch (e: any) {
    const message = String(e?.message ?? e)
    unlockErr.value = message === '密码错误' ? '主密码错误，请重试' : message
    shake()
  } finally {
    unlocking.value = false
  }
}

onMounted(() => {
  updateClock()
  clockTimer = window.setInterval(updateClock, 1000)
  enterQuote()
  quoteTimer = window.setInterval(rotateQuote, 10000)
})

onUnmounted(() => {
  if (clockTimer) clearInterval(clockTimer)
  if (quoteTimer) clearInterval(quoteTimer)
  if (quoteSwap) clearTimeout(quoteSwap)
})
</script>

<template>
  <main class="unlock-page auth-page">
    <AuthLandscape />
    <div class="lock-stack" ref="stackEl">
      <header v-if="!webRuntime" class="lock-clock">
        <div class="lock-time" aria-label="当前时间">{{ currentTime }}</div>
        <div class="lock-date">{{ currentDate }}</div>
      </header>
      <h1 v-else class="lock-title">Desko 登录</h1>

      <button v-if="!webRuntime" class="lock-quote" type="button" aria-label="切换题词" title="点击切换题词" @click="rotateQuote">
        <span class="auth-sr-only">{{ currentQuote }}</span>
        <span aria-hidden="true">「&nbsp;</span>
        <span
          v-for="(ch, i) in quoteChars"
          :key="`${quoteIndex}-${i}`"
          class="quote-ch"
          :class="quotePhase"
          :style="{ transitionDelay: `${quotePhase === 'out' ? i * 12 : i * 24}ms` }"
          aria-hidden="true"
        >{{ ch }}</span>
        <span aria-hidden="true">&nbsp;」</span>
      </button>

      <form class="lock-form" :aria-busy="unlocking" @submit.prevent="doUnlock">
        <div v-if="!idleLocked" class="auth-password-field">
          <input
            v-model="unlockPwd"
            class="unlock-input"
            :type="revealed ? 'text' : 'password'"
            :placeholder="webRuntime ? '输入桌面主密码' : '输入主密码解锁...'"
            aria-label="主密码"
            :aria-describedby="unlockErr ? 'unlock-error' : undefined"
            autocomplete="current-password"
            @input="unlockErr = ''"
            autofocus
          />
          <button
            type="button"
            :aria-label="revealed ? '隐藏密码' : '显示密码'"
            :data-tip="revealed ? '隐藏密码' : '显示密码'"
            @click="revealed = !revealed"
          >
            <AppIcon :name="revealed ? 'eyeOff' : 'eye'" />
          </button>
        </div>
        <button class="unlock-btn auth-submit" type="submit" :aria-label="webRuntime ? '登录' : idleLocked ? '继续使用' : '解锁'" :disabled="unlocking">
          {{ unlocking ? (webRuntime ? '正在登录…' : '正在解锁…') : (webRuntime ? '登录' : idleLocked ? '继续使用' : '解锁案头 Desko') }}
        </button>
        <div class="unlock-error-slot auth-error-slot" aria-live="polite"><span id="unlock-error" class="unlock-error">{{ unlockErr }}</span></div>
      </form>

      <footer v-if="webRuntime" class="lock-brand"><span class="brand-mark" aria-hidden="true"><BrandLogo /></span><span>案头 Desko · 本地加密保护</span></footer>
    </div>
  </main>
</template>

<style scoped>
.lock-stack {
  width: min(380px, 92%);
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 22px;
  padding-bottom: 24px;
  text-align: center;
}
.lock-time {
  font: 550 clamp(60px, 7vw, 82px)/1 var(--font-ui);
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.04em;
}
.lock-date { margin-top: 8px; font-size: 14px; color: var(--text-secondary); letter-spacing: 0.04em; }
.lock-title { font-size: 18px; font-weight: 600; }
.lock-quote {
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  font-size: 13px;
  letter-spacing: 0.06em;
  opacity: 0.85;
  text-wrap: balance;
}
.auth-sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
.lock-form { width: min(320px, 100%); display: grid; gap: 12px; }
.lock-quote + .lock-form { margin-top: 6px; }
.unlock-btn { font-size: var(--text-content); }
.lock-title + .lock-form .auth-error-slot { position: static; min-height: 18px; margin-top: 0; }
.lock-brand { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: var(--text-xs); }
.lock-brand .brand-mark { width: 24px; height: 24px; }
.quote-ch {
  display: inline-block;
  opacity: 0;
  transform: translateY(4px);
  transition: opacity 260ms ease, transform 260ms ease;
}
.quote-ch.in { opacity: 1; transform: none; }
.quote-ch.out { transform: translateY(-4px); }
@media (prefers-reduced-motion: reduce) {
  .quote-ch, .quote-ch.in, .quote-ch.out { opacity: 1; transform: none; transition: none; }
}
</style>
