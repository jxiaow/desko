import { sanitizeNoteHtml } from './sanitizeNoteHtml'
import { toggleNoteTask } from './toggleNoteTask'
import { describe, expect, it } from 'vitest'
import { completeNoteTask, noteTaskItems, openNoteTasks, readNoteTaskHtml } from './noteTasks'

const taskId = 'f3b97242-befa-4bc9-be8c-3468eee4c85b'
const html = `<ul data-type="taskList">
  <li data-type="taskItem" data-checked="true"><label><input type="checkbox" checked></label><div><p>已完成</p></div></li>
  <li data-type="taskItem"><p> </p></li>
  <li data-type="taskItem"><p>父任务</p><ul data-type="taskList">
    <li data-type="taskItem" data-task-id="${taskId}" data-checked="false"><label><input type="checkbox"></label><div><p>子<strong>任务</strong></p></div></li>
  </ul></li>
  <li data-type="taskItem"><p>父任务</p></li>
</ul>`

describe('未完成待办', () => {
  it('保留任务原序号，不合并同名任务，不重复嵌套内容', () => {
    expect(openNoteTasks(html)).toEqual([
      { index: 2, label: '父任务' },
      { index: 3, label: '子任务', taskId },
      { index: 4, label: '父任务' },
    ])
  })

  it('只勾选当前行，保留任务 ID 和嵌套待办的状态', () => {
    const [parent, child] = openNoteTasks(html)
    const checked = completeNoteTask(html, parent)!
    expect(openNoteTasks(checked).map(row => row.index)).toEqual([3, 4])
    const nested = noteTaskItems(readNoteTaskHtml(checked))[3]
    expect(nested.querySelector('input')?.checked).toBe(false)
    const updated = completeNoteTask(checked, child)!
    const item = noteTaskItems(readNoteTaskHtml(updated))[3]
    expect(item.querySelector('input')?.checked).toBe(true)
    expect(item.dataset.taskId).toBe(taskId)
    expect(item.dataset.checked).toBe('true')
    expect(completeNoteTask(updated, child)).toBeNull()
  })

  it('旧模板和编辑器混排时，勾选、原文显示与取消仍对应同一行', () => {
    const mixed = '<ul data-type="taskList"><li data-type="taskItem" data-checked="false"><p>旧版</p></li>' +
      '<li data-type="taskItem" data-checked="false"><label><input type="checkbox"></label><div><p>新版</p></div></li></ul>'
    const rendered = readNoteTaskHtml(sanitizeNoteHtml(mixed))
    expect(rendered.querySelectorAll('li > label > input[type="checkbox"]')).toHaveLength(2)
    const first = completeNoteTask(mixed, openNoteTasks(mixed)[0])!
    expect(readNoteTaskHtml(first).querySelector<HTMLInputElement>('input')?.checked).toBe(true)
    expect(openNoteTasks(toggleNoteTask(first, 0)!)).toHaveLength(2)
    expect(openNoteTasks(toggleNoteTask(mixed, 1)!)).toEqual([{ index: 0, label: '旧版' }])
  })

  it('任务位置、文字或 ID 变化时拒绝写入', () => {
    const row = openNoteTasks(html)[1]
    expect(completeNoteTask(html, { ...row, index: 10 })).toBeNull()
    expect(completeNoteTask(html, { ...row, label: '旧内容' })).toBeNull()
    expect(completeNoteTask(html, { ...row, taskId: undefined })).toBeNull()
  })
})
