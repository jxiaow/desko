<script setup lang="ts">
import { onMounted, onBeforeUnmount, ref, watch } from 'vue'

const props = defineProps<{ scanning?: boolean; fraction?: number; done?: boolean; warning?: boolean }>()
const canvas = ref<HTMLCanvasElement>()
let finishAt = 0
const tau = Math.PI * 2
function waves(c: CanvasRenderingContext2D, w: number, h: number, t: number) {
  for (let side of [0, 1]) {
    c.save()
    if (side) {
      c.translate(w, 0)
      c.scale(-1, 1)
    }
    const g = c.createLinearGradient(0, 0, w * 0.46, 0)
    g.addColorStop(0, side ? '#557dff' : '#418dff')
    g.addColorStop(0.42, side ? '#57dfff' : '#8b9aff')
    g.addColorStop(1, '#398af000')
    c.strokeStyle = g
    for (let j = 0; j < 32; j++) {
      c.beginPath()
      c.globalAlpha = 0.14 + 0.21 * Math.pow(Math.sin(j * 0.154), 6)
      for (let k = 0; k <= 100; k++) {
        let u = k / 100,
          x = u * w * 0.43,
          y =
            h *
            (0.66 +
              0.14 * Math.sin(7 * u + side * 2 + t * 0.56 + j * 0.042) +
              0.15 * Math.sin(4 * u - 1 + j * 0.073 + side * 0.7) +
              0.21 * (j / 31 - 0.5))
        c.lineTo(x, y)
      }
      c.stroke()
    }
    c.restore()
  }
}
function orbit(c: CanvasRenderingContext2D, w: number, h: number, t: number, now: number) {
  const done = props.done,
    frac = done ? 1 : (props.fraction ?? 0),
    r = Math.min(123, h * 0.32, w * 0.28),
    a = done ? Math.min(1, (now - finishAt) / 850) : 0
  c.translate(w / 2, h / 2)
  const color = props.warning && done ? '#ffbf71' : done ? '#59f8cc' : '#63cfff'
  function line(radius: number, start: number, end: number, col: string, width: number) {
    c.strokeStyle = col
    c.lineWidth = width
    c.beginPath()
    c.arc(0, 0, radius, start, end)
    c.stroke()
  }
  c.globalCompositeOperation = 'lighter'
  for (let j = 0; j < 24; j++) {
    c.beginPath()
    c.strokeStyle = done ? color + '19' : j < 12 ? '#397eff32' : '#45eedc22'
    c.lineWidth = 1
    for (let k = 0; k <= 224; k++) {
      let b = (tau * k) / 224,
        rr =
          r +
          14 +
          Math.sin(b * 3 + t * 2 + j * 0.17) * (10 - 7 * a) +
          Math.sin(b * 5 - t * 1.4 + j * 0.08) * (5 - 4 * a)
      c.lineTo(rr * Math.cos(b), rr * Math.sin(b))
    }
    c.stroke()
  }
  for (let i = 0; i < 170; i++) {
    let f = (i * 0.618 + t * 0.21) % 1,
      b = i * 13.5 + t * 0.26 + f * f * 1.4,
      rr = r + 18 + (1 - f) * (1 - f) * w * 0.45 + a * 100
    c.globalAlpha = Math.sin(f * Math.PI) * 0.8 * (1 - a) * (Math.sin(b) * rr > r ? 0.22 : 1)
    c.fillStyle = i % 3 ? '#579bff' : '#58e9fa'
    c.beginPath()
    c.arc(rr * Math.cos(b), rr * Math.sin(b), 0.65 + (i % 4) * 0.31, 0, tau)
    c.fill()
  }
  c.globalAlpha = 1
  c.globalCompositeOperation = 'source-over'
  line(r, 0, tau, '#36465c', 3)
  c.shadowBlur = 13
  c.shadowColor = color
  c.lineCap = 'round'
  // The scanner has no denominator. Sweep a fixed arc without implying a percentage.
  if (props.scanning) {
    const head = t * 3
    for (let i = 1; i <= 48; i++) {
      c.globalAlpha = i / 48
      line(r, head + (i - 1) / 16, head + i / 16, color, 4)
    }
    line(r, head + 2.98, head + 3.02, 'white', 7)
    return
  }
  line(r, -Math.PI / 2, tau * frac - Math.PI / 2, color, 4)
  if (!done) line(r, tau * frac - Math.PI / 2 - 0.02, tau * frac - Math.PI / 2 + 0.02, 'white', 7)
}

let raf = 0,
  last = -Infinity
const motion = matchMedia('(prefers-reduced-motion: reduce)')
let visible = false
function draw(now: number) {
  const el = canvas.value
  if (!el || !visible) return
  const still = motion.matches || (props.done && now - finishAt >= 850)
  if (!still) raf = requestAnimationFrame(draw)
  if (!still && now - last < (props.fraction == null ? 50 : 30)) return
  last = now
  const c = el.getContext('2d')
  if (!c) return
  const w = el.clientWidth,
    h = el.clientHeight,
    d = Math.min(devicePixelRatio, 2)
  if (el.width !== Math.round(w * d) || el.height !== Math.round(h * d)) {
    el.width = Math.round(w * d)
    el.height = Math.round(h * d)
  }
  c.save()
  c.setTransform(d, 0, 0, d, 0, 0)
  c.clearRect(0, 0, w, h)
  const t = motion.matches ? 0 : now / 1000
  if (!props.scanning && props.fraction == null) waves(c, w, h, t)
  else orbit(c, w, h, t, motion.matches ? finishAt + 900 : now)
  c.restore()
}
function refresh() {
  cancelAnimationFrame(raf)
  last = -Infinity
  if (visible) raf = requestAnimationFrame(draw)
}
watch(
  () => props.done,
  () => {
    finishAt = performance.now()
    refresh()
  },
)
watch(
  () => props.fraction,
  () => {
    if (motion.matches) refresh()
  },
)
const observer = new IntersectionObserver(([entry]) => {
  visible = entry.isIntersecting
  refresh()
})
const resize = new ResizeObserver(refresh)
onMounted(() => {
  observer.observe(canvas.value!)
  resize.observe(canvas.value!)
  motion.addEventListener('change', refresh)
})
onBeforeUnmount(() => {
  visible = false
  observer.disconnect()
  resize.disconnect()
  motion.removeEventListener('change', refresh)
  cancelAnimationFrame(raf)
})
</script>
<template><canvas ref="canvas" aria-hidden="true" /></template>
<style scoped>
canvas {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
}
</style>
