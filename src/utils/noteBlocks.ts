import { Fragment, type Node as PMNode } from '@tiptap/pm/model'
import { Selection, TextSelection, type EditorState } from '@tiptap/pm/state'
import { closeHistory } from '@tiptap/pm/history'

export interface NoteBlock {
  pos: number
  depth: number
  index: number
  node: PMNode
  parent: PMNode
}

function isListItem(node: PMNode | null): boolean {
  return node?.type.name === 'listItem' || node?.type.name === 'taskItem'
}

/** Resolve a block boundary or a cursor inside a block to the nearest movable node. */
export function noteBlockAt(doc: PMNode, pos: number): NoteBlock | null {
  const $pos = doc.resolve(pos)
  const next = $pos.nodeAfter
  if (!$pos.textOffset && next && (!$pos.depth || isListItem(next))) {
    return { pos, node: next, parent: $pos.parent, depth: $pos.depth + 1, index: $pos.index() }
  }
  if (!$pos.depth) {
    const previous = $pos.nodeBefore
    return previous ? { pos: pos - previous.nodeSize, node: previous, parent: doc, depth: 1, index: $pos.index() - 1 } : null
  }
  let depth = $pos.depth
  while (depth > 1 && !isListItem($pos.node(depth))) depth--
  return {
    pos: $pos.before(depth),
    depth,
    node: $pos.node(depth),
    parent: $pos.node(depth - 1),
    index: $pos.index(depth - 1),
  }
}

const sibling = (source: NoteBlock, direction: -1 | 1): number | null => {
  const index = source.index + direction
  if (index < 0 || index >= source.parent.childCount) return null
  return direction === 1 ? source.pos + source.node.nodeSize : source.pos - source.parent.child(index).nodeSize
}

export function noteBlockNeighbor(doc: PMNode, source: NoteBlock, direction: -1 | 1): NoteBlock | null {
  const adjacent = sibling(source, direction)
  if (adjacent !== null) return noteBlockAt(doc, adjacent)
  // At the edge of a list, move past the neighboring document block.
  if (source.depth <= 1) return null
  const outer = noteBlockAt(doc, doc.resolve(source.pos).before(1))
  if (!outer) return null
  const outerNeighbor = sibling(outer, direction)
  return outerNeighbor === null ? null : noteBlockAt(doc, outerNeighbor)
}

export function noteBlockDropTarget(doc: PMNode, source: NoteBlock, target: NoteBlock): NoteBlock {
  if (target.depth === 1) return target
  if (isListItem(source.node) && target.node.type === source.node.type && target.parent.type === source.parent.type) return target
  return noteBlockAt(doc, doc.resolve(target.pos).before(1)) ?? target
}

export function moveNoteBlock(state: EditorState, source: NoteBlock, target: NoteBlock, after: boolean) {
  if (source.pos === target.pos) return null
  const $source = state.doc.resolve(source.pos)
  const unwrapSource = isListItem(source.node) && source.parent.childCount === 1
  const start = unwrapSource ? $source.before(source.depth - 1) : source.pos
  const end = unwrapSource ? $source.after(source.depth - 1) : source.pos + source.node.nodeSize
  const insertion = target.pos + (after ? target.node.nodeSize : 0)
  if (insertion >= start && insertion <= end) return null

  const needsList = target.depth === 1 && isListItem(source.node)
  const node = needsList ? source.parent.copy(Fragment.from(source.node)) : source.node
  const tr = closeHistory(state.tr.delete(start, end))
  const pos = tr.mapping.map(insertion)
  const $pos = tr.doc.resolve(pos)
  if ($pos.textOffset || !$pos.parent.canReplace($pos.index(), $pos.index(), Fragment.from(node))) return null
  tr.insert(pos, node)
  const blockStart = pos + Number(needsList)
  const { selection } = state
  if (selection instanceof TextSelection && selection.from > source.pos && selection.to < source.pos + source.node.nodeSize) {
    const shift = blockStart - source.pos
    tr.setSelection(TextSelection.create(tr.doc, selection.anchor + shift, selection.head + shift))
  } else {
    tr.setSelection(Selection.near(tr.doc.resolve(blockStart + 1)))
  }
  return tr.scrollIntoView()
}

function withoutReminderIds(node: PMNode): PMNode {
  if (node.isText) return node
  const children: PMNode[] = []
  node.forEach(child => children.push(withoutReminderIds(child)))
  const attrs = node.attrs.taskId ? { ...node.attrs, taskId: null } : node.attrs
  return node.type.create(attrs, children, node.marks)
}

export function duplicateNoteBlock(state: EditorState, block: NoteBlock) {
  const pos = block.pos + block.node.nodeSize
  const tr = closeHistory(state.tr.insert(pos, withoutReminderIds(block.node)))
  return tr.setSelection(Selection.near(tr.doc.resolve(pos + 1))).scrollIntoView()
}
