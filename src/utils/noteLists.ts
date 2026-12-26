import type { Node as PMNode } from '@tiptap/pm/model'
import { Selection, type EditorState, type Transaction } from '@tiptap/pm/state'

const LIST_TYPES = new Set(['orderedList', 'bulletList', 'taskList'])
const LIST_ITEM_TYPES = new Set(['listItem', 'taskItem'])

function canMergeLists(prev: PMNode, next: PMNode): boolean {
  if (prev.type !== next.type || !LIST_TYPES.has(prev.type.name)) return false
  if (prev.type.name === 'orderedList') {
    return (prev.attrs.type ?? null) === (next.attrs.type ?? null)
  }
  return true
}

/**
 * Merge directly adjacent lists of the same kind (e.g. two `<ol>`s left behind
 * after lifting/deleting a middle item) so numbering continues without gaps or resets.
 */
export function mergeAdjacentLists(state: EditorState): Transaction | null {
  const joinPositions: number[] = []

  const scan = (node: PMNode, basePos: number) => {
    let offset = basePos
    let prev: PMNode | null = null
    for (let i = 0; i < node.childCount; i++) {
      const child = node.child(i)
      if (prev && canMergeLists(prev, child)) {
        joinPositions.push(offset)
      }
      if (!child.isLeaf && !child.isTextblock) {
        scan(child, offset + 1)
      }
      offset += child.nodeSize
      prev = child
    }
  }

  scan(state.doc, 0)
  if (!joinPositions.length) return null

  const tr = state.tr
  for (let i = joinPositions.length - 1; i >= 0; i--) {
    const pos = joinPositions[i]
    if (tr.doc.resolve(pos).parentOffset > 0) {
      try {
        tr.join(pos)
      } catch {
        // Ignore if schema constraints disallow joining at this boundary.
      }
    }
  }
  return tr.docChanged ? tr : null
}

/**
 * On Backspace inside an empty middle list item (e.g. item 2 of 1, 2, 3, 4),
 * remove the empty item and move the caret to the end of the previous item
 * instead of splitting the list into two separate lists.
 */
export function deleteEmptyMiddleListItem(state: EditorState): Transaction | null {
  const { selection } = state
  if (!selection.empty) return null
  const { $from } = selection
  if ($from.parentOffset !== 0 || $from.depth < 2) return null

  const paragraph = $from.parent
  if (paragraph.type.name !== 'paragraph' || paragraph.content.size !== 0) return null

  const itemDepth = $from.depth - 1
  const listItem = $from.node(itemDepth)
  if (!LIST_ITEM_TYPES.has(listItem.type.name) || listItem.childCount !== 1) return null

  const listDepth = itemDepth - 1
  const list = $from.node(listDepth)
  if (!LIST_TYPES.has(list.type.name)) return null

  const itemIndex = $from.index(listDepth)
  // Keep default lift behavior on the first or last item so users can exit a list.
  if (itemIndex <= 0 || itemIndex >= list.childCount - 1) return null

  const itemStart = $from.before(itemDepth)
  const itemEnd = $from.after(itemDepth)
  const tr = state.tr.delete(itemStart, itemEnd)
  const targetPos = Math.max(1, itemStart - 1)
  tr.setSelection(Selection.near(tr.doc.resolve(targetPos), -1))
  return tr.scrollIntoView()
}
