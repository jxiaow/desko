// @vitest-environment jsdom
import { describe, expect, it } from 'vitest'
import { Editor, Extension } from '@tiptap/core'
import StarterKit from '@tiptap/starter-kit'
import { Plugin, PluginKey } from '@tiptap/pm/state'
import { deleteEmptyMiddleListItem, mergeAdjacentLists } from './noteLists'

const NoteListContinuity = Extension.create({
  name: 'noteListContinuity',
  priority: 200,
  addKeyboardShortcuts() {
    return {
      Backspace: ({ editor }) => {
        const tr = deleteEmptyMiddleListItem(editor.state)
        if (!tr) return false
        editor.view.dispatch(tr)
        return true
      },
    }
  },
  addProseMirrorPlugins() {
    return [
      new Plugin({
        key: new PluginKey('noteListContinuity'),
        appendTransaction(transactions, _oldState, newState) {
          if (!transactions.some(tr => tr.docChanged)) return null
          return mergeAdjacentLists(newState)
        },
      }),
    ]
  },
})

function createEditor(content: string) {
  const el = document.createElement('div')
  document.body.appendChild(el)
  const editor = new Editor({
    element: el,
    extensions: [StarterKit.configure({ trailingNode: false }), NoteListContinuity],
    content,
  })
  return {
    editor,
    cleanup: () => {
      editor.destroy()
      el.remove()
    },
  }
}

function findTextPos(editor: Editor, text: string): number {
  let found = -1
  editor.state.doc.descendants((node, pos) => {
    if (node.isText && node.text === text) found = pos
  })
  return found
}

function pressKey(editor: Editor, key: string) {
  editor.view.someProp('handleKeyDown', fn => fn(editor.view, new KeyboardEvent('keydown', { key })))
}

describe('noteLists', () => {
  it('deletes an empty middle ordered list item on Backspace and keeps remaining items in one continuous list', () => {
    const { editor, cleanup } = createEditor('<ol><li><p>第一项</p></li><li><p>第二项</p></li><li><p>第三项</p></li><li><p>第四项</p></li></ol>')
    try {
      const pos = findTextPos(editor, '第二项')
      editor.commands.setTextSelection({ from: pos, to: pos + 3 })
      editor.commands.deleteSelection()
      pressKey(editor, 'Backspace')

      expect(editor.getHTML()).toBe('<ol><li><p>第一项</p></li><li><p>第三项</p></li><li><p>第四项</p></li></ol>')
      expect(editor.state.selection.from).toBe(findTextPos(editor, '第一项') + 3)
    } finally {
      cleanup()
    }
  })

  it('merges split ordered lists back into one continuous list when a middle item is lifted and backspaced', () => {
    const { editor, cleanup } = createEditor('<ol><li><p>一</p></li><li><p>二</p></li><li><p>三</p></li><li><p>四</p></li></ol>')
    try {
      const pos = findTextPos(editor, '二')
      editor.commands.setTextSelection(pos)
      pressKey(editor, 'Backspace')
      expect(editor.getHTML()).toBe('<ol><li><p>一</p></li></ol><p>二</p><ol><li><p>三</p></li><li><p>四</p></li></ol>')

      pressKey(editor, 'Backspace')
      expect(editor.getHTML()).toBe('<ol><li><p>一二</p></li><li><p>三</p></li><li><p>四</p></li></ol>')
    } finally {
      cleanup()
    }
  })

  it('keeps default exit behavior when pressing Backspace on an empty last list item', () => {
    const { editor, cleanup } = createEditor('<ol><li><p>一</p></li><li><p></p></li></ol>')
    try {
      const firstEnd = findTextPos(editor, '一') + 1
      editor.commands.setTextSelection(firstEnd + 4)
      pressKey(editor, 'Backspace')

      expect(editor.getHTML()).toBe('<ol><li><p>一</p></li></ol><p></p>')
    } finally {
      cleanup()
    }
  })

  it('merges adjacent ordered lists even when the following list has a custom start attribute', () => {
    const { editor, cleanup } = createEditor('<ol><li><p>一</p></li></ol><p>间隔</p><ol start="3"><li><p>三</p></li><li><p>四</p></li></ol>')
    try {
      const pos = findTextPos(editor, '间隔')
      editor.commands.setTextSelection({ from: pos, to: pos + 2 })
      editor.commands.deleteSelection()
      pressKey(editor, 'Backspace')

      expect(editor.getHTML()).toBe('<ol><li><p>一</p></li><li><p>三</p></li><li><p>四</p></li></ol>')
    } finally {
      cleanup()
    }
  })
})
