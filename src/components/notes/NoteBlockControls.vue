<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import type { Editor } from '@tiptap/core'
import type { Node as PMNode } from '@tiptap/pm/model'
import AppIcon from '../shared/AppIcon.vue'
import { noteDocumentStyle } from '../../services/noteTypography'
import PopoverMenu from '../shared/PopoverMenu.vue'
import { duplicateNoteBlock, moveNoteBlock, noteBlockAt, noteBlockDropTarget, noteBlockNeighbor, type NoteBlock } from '../../utils/noteBlocks'

const props = defineProps<{
  editor: Editor
  suppressed: boolean
  remindersEnabled: boolean
}>()
const emit = defineEmits<{ opened: []; remind: [pos: number] }>()

const overlay = ref<HTMLDivElement | null>(null)
const handle = ref<HTMLButtonElement | null>(null)
const hovered = ref<number | null>(null)
const selectionPos = ref<number | null>(null)
const menuOpen = ref(false)
const menuButton = ref<HTMLButtonElement | null>(null)
const position = ref<{ x: number; y: number }>()
const line = ref<{ x: number; y: number; width: number }>()
const dragging = shallowRef<{ source: NoteBlock; doc: PMNode } | null>(null)
let gesture: { id: number; source: NoteBlock; doc: PMNode; x: number; y: number } | null = null
let dragged = false
let scrollFrame = 0
const drop = shallowRef<{ target: NoteBlock; after: boolean } | null>(null)
const active = computed(() => {
  const pos = hovered.value ?? selectionPos.value
  return pos === null ? null : noteBlockAt(props.editor.state.doc, pos)
})
const canMove = (direction: -1 | 1) => {
  const source = active.value
  return !!source && !!noteBlockNeighbor(props.editor.state.doc, source, direction)
}
function layout() {
  const node = active.value && props.editor.view.nodeDOM(active.value.pos)
  const root = overlay.value
  if (!(node instanceof HTMLElement) || !root) {
    position.value = undefined
    return
  }
  const region = root.getBoundingClientRect()
  const rect = node.getBoundingClientRect()
  // For ordered/bullet list items, ::marker sits in the parent list's left padding;
  // anchor the handle outside the parent list edge so it never overlaps list numbers or bullets.
  const listAnchor = active.value?.node.type.name === 'listItem' && node.parentElement instanceof HTMLElement
    ? node.parentElement.getBoundingClientRect().left
    : rect.left
  position.value = { x: listAnchor - region.left - 24, y: rect.top - region.top }
}

function selectionChanged() {
  const state = props.editor.state
  selectionPos.value = noteBlockAt(state.doc, state.selection.from)?.pos ?? null
  layout()
}

function contentChanged() {
  hovered.value = null
  selectionChanged()
}

function blockAtElement(element: EventTarget | null, clientY?: number) {
  if (!(element instanceof Element)) return null
  const { view } = props.editor
  if (!view.dom.contains(element) || element === view.dom) return null
  let block: Element | null = element.closest('li')
  if (!block || !view.dom.contains(block)) {
    if ((element.tagName === 'OL' || element.tagName === 'UL') && clientY !== undefined) {
      const items = Array.from(element.children).filter(child => child.tagName === 'LI')
      block = items.find(item => {
        const itemRect = item.getBoundingClientRect()
        return clientY >= itemRect.top && clientY <= itemRect.bottom
      }) ?? null
      if (!block) return null
    } else {
      block = element
      while (block.parentElement && block.parentElement !== view.dom) block = block.parentElement
    }
  }
  const parent = block.parentNode
  if (!parent) return null
  const offset = Array.prototype.indexOf.call(parent.childNodes, block)
  return noteBlockAt(view.state.doc, view.posAtDOM(parent, offset, 1))
}

function pointerMove(event: PointerEvent) {
  if (menuOpen.value || dragging.value || props.suppressed) return
  const block = blockAtElement(event.target, event.clientY)
  if (block) hovered.value = block.pos
}
function resetHover() {
  if (!menuOpen.value && !dragging.value) hovered.value = null
}

function closeMenu(restoreFocus = false) {
  menuOpen.value = false
  if (restoreFocus) handle.value?.focus({ preventScroll: true })
}
async function openMenu() {
  if (menuOpen.value) { closeMenu(true); return }
  menuOpen.value = true
  emit('opened')
  await nextTick()
  menuButton.value?.parentElement?.querySelector<HTMLButtonElement>('button:not(:disabled)')?.focus({ preventScroll: true })
}

function move(direction: -1 | 1) {
  const source = active.value
  if (!source) return
  const { editor } = props
  const target = noteBlockNeighbor(editor.state.doc, source, direction)
  const tr = target && moveNoteBlock(editor.state, source, target, direction === 1)
  closeMenu()
  if (tr) editor.view.dispatch(tr)
  editor.view.focus()
}

function duplicate() {
  const block = active.value
  if (!block) return
  closeMenu()
  props.editor.view.dispatch(duplicateNoteBlock(props.editor.state, block))
  props.editor.view.focus()
}

function remind() {
  const block = active.value
  closeMenu()
  props.editor.view.focus()
  if (block) emit('remind', block.pos)
}

function startGesture(event: PointerEvent) {
  const source = active.value
  if (event.button !== 0 || !source) return
  dragged = false
  gesture = { id: event.pointerId, source, doc: props.editor.state.doc, x: event.clientX, y: event.clientY }
  handle.value?.setPointerCapture(event.pointerId)
  event.preventDefault()
}

function clearDrop() {
  drop.value = null
  line.value = undefined
}

function updateDrop(x: number, y: number) {
  const current = dragging.value
  const clicked = blockAtElement(document.elementFromPoint(x, y), y)
  if (!current || !clicked || current.doc !== props.editor.state.doc) { clearDrop(); return }
  const target = noteBlockDropTarget(props.editor.state.doc, current.source, clicked)
  const node = props.editor.view.nodeDOM(target.pos)
  const root = overlay.value
  if (!(node instanceof HTMLElement) || !root || target.pos === current.source.pos) { clearDrop(); return }
  const rect = node.getBoundingClientRect()
  const region = root.getBoundingClientRect()
  const after = y > (rect.top + rect.bottom) / 2
  drop.value = { target, after }
  line.value = { y: (after ? rect.bottom : rect.top) - region.top, x: rect.left - region.left, width: rect.width }
}

function updateGesture(event: PointerEvent) {
  if (!gesture || event.pointerId !== gesture.id) return
  if (!dragging.value) {
    if (Math.hypot(event.clientX - gesture.x, event.clientY - gesture.y) < 5) return
    dragged = true
    closeMenu()
    dragging.value = { source: gesture.source, doc: gesture.doc }
  }
  updateDrop(event.clientX, event.clientY)
  cancelAnimationFrame(scrollFrame)
  scrollFrame = requestAnimationFrame(() => scrollAtEdge(event.clientX, event.clientY))
}

function scrollAtEdge(x: number, y: number) {
  const scroller = overlay.value?.closest<HTMLElement>('.fs-scroll')
  if (!dragging.value || !scroller) return
  const rect = scroller.getBoundingClientRect()
  const edge = 32
  if (x < rect.left || x > rect.right || y < rect.top - edge || y > rect.bottom + edge) return
  const fromTop = Math.max(0, y - rect.top)
  const fromBottom = Math.max(0, rect.bottom - y)
  const speed = fromTop < edge ? -(edge - fromTop) / 3 : Math.max(0, edge - fromBottom) / 3
  const previous = scroller.scrollTop
  scroller.scrollTop += speed
  if (scroller.scrollTop === previous) return
  updateDrop(x, y)
  scrollFrame = requestAnimationFrame(() => scrollAtEdge(x, y))
}

function cancelGesture() {
  cancelAnimationFrame(scrollFrame)
  gesture = null
  dragging.value = null
  clearDrop()
}

function finishGesture(event: PointerEvent) {
  const current = dragging.value
  if (event.pointerId !== gesture?.id) return
  if (!current) { cancelGesture(); return }
  const { editor } = props
  updateDrop(event.clientX, event.clientY)
  const target = drop.value
  const tr = target && current.doc === editor.state.doc
    ? moveNoteBlock(editor.state, current.source, target.target, target.after)
    : null
  cancelGesture()
  if (tr) editor.view.dispatch(tr)
  editor.view.focus()
}

function activateHandle(event: MouseEvent) {
  if (dragged && event.detail) { dragged = false; return }
  void openMenu()
}

watch([active, overlay, noteDocumentStyle], layout, { flush: 'post' })
watch(() => props.suppressed, value => { if (value) closeMenu() })
const editorRoot = () => overlay.value?.parentElement
onMounted(() => {
  const root = editorRoot()
  root?.addEventListener('pointermove', pointerMove)
  root?.addEventListener('pointerleave', resetHover)
  props.editor.on('selectionUpdate', selectionChanged)
  props.editor.on('update', contentChanged)
  props.editor.on('focus', selectionChanged)
  window.addEventListener('resize', layout)
  selectionChanged()
})
onBeforeUnmount(() => {
  cancelAnimationFrame(scrollFrame)
  const root = editorRoot()
  root?.removeEventListener('pointermove', pointerMove)
  root?.removeEventListener('pointerleave', resetHover)
  props.editor.off('selectionUpdate', selectionChanged)
  props.editor.off('update', contentChanged)
  props.editor.off('focus', selectionChanged)
  window.removeEventListener('resize', layout)
})
</script>

<template>
  <div ref="overlay" class="note-block-controls">
    <button v-if="position && !suppressed" ref="handle" class="note-block-handle" type="button"
      aria-label="段落操作" aria-haspopup="dialog" :aria-expanded="menuOpen"
      :style="{ left: position.x + 'px', top: position.y + 'px' }"
      @click.stop="activateHandle"
      @pointerdown="startGesture" @pointermove="updateGesture" @pointerup="finishGesture"
      @pointercancel="cancelGesture" @lostpointercapture="cancelGesture">
      <span aria-hidden="true" class="note-block-grip"></span>
    </button>
    <div v-if="line" class="note-block-drop-line" aria-hidden="true"
      :style="{ left: line.x + 'px', top: line.y + 'px', width: line.width + 'px' }"></div>
    <PopoverMenu v-if="menuOpen" :anchor="handle" align="start" :width="172" role="dialog" aria-label="段落操作"
      @close="closeMenu(true)">
      <button ref="menuButton" class="pop-item" type="button" :disabled="!canMove(-1)" @click="move(-1)">上移段落</button>
      <button class="pop-item" type="button" :disabled="!canMove(1)" @click="move(1)">下移段落</button>
      <button class="pop-item" type="button" @click="duplicate">创建副本</button>
      <button v-if="remindersEnabled && active?.node.type.name === 'taskItem'" class="pop-item" type="button" @click="remind">
        <AppIcon name="clock" :size="13" />待办提醒
      </button>
    </PopoverMenu>
  </div>
</template>

<style scoped>
.note-block-controls { position: absolute; inset: 0; pointer-events: none; }
.note-block-handle {
  position: absolute;
  z-index: 2;
  pointer-events: auto;
  width: 22px;
  height: 24px;
  display: grid;
  place-items: center;
  padding: 0;
  border: 0;
  border-radius: 5px;
  background: var(--stage-bg, var(--bg-surface));
  color: var(--text-muted);
  cursor: grab;
  touch-action: none;
  opacity: 0;
}
.note-block-handle:active { cursor: grabbing; }
.note-block-handle:is(:hover, :focus-visible, [aria-expanded="true"]) { background: var(--hover-bg); color: var(--text); opacity: 1; }
:global(.note-editor:hover .note-block-handle), :global(.note-editor:focus-within .note-block-handle) { opacity: 1; }
.note-block-grip {
  width: 8px;
  height: 12px;
  background: radial-gradient(circle, currentColor 1px, transparent 1.4px) 0 0 / 4px 4px;
}
.note-block-drop-line { position: absolute; z-index: 2; height: 2px; background: var(--accent); }
</style>
