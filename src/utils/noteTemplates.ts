export interface NoteTemplate {
  id: string
  name: string
  desc: string
  html: () => string
}

function todayLabel(): string {
  const now = new Date()
  const y = now.getFullYear()
  const m = String(now.getMonth() + 1).padStart(2, '0')
  const d = String(now.getDate()).padStart(2, '0')
  return `${y}-${m}-${d}`
}

export const NOTE_TEMPLATES: NoteTemplate[] = [
  {
    id: 'daily',
    name: '每日计划',
    desc: '今日重点待办与随手备忘',
    html: () => `<h1>${todayLabel()} 计划</h1>
<h2>今日重点</h2>
<ul data-type="taskList">
  <li data-type="taskItem" data-checked="false"><label><input type="checkbox"><span></span></label><div><p>优先完成的核心任务</p></div></li>
  <li data-type="taskItem" data-checked="false"><label><input type="checkbox"><span></span></label><div><p>待跟进事项</p></div></li>
</ul>
<h2>备忘与复盘</h2>
<p></p>`,
  },
  {
    id: 'meeting',
    name: '会议纪要',
    desc: '议题、关键结论与行动项',
    html: () => `<h1>会议纪要 · ${todayLabel()}</h1>
<p><strong>参与人：</strong></p>
<h2>关键结论</h2>
<ul>
  <li><p></p></li>
</ul>
<h2>行动项</h2>
<ul data-type="taskList">
  <li data-type="taskItem" data-checked="false"><label><input type="checkbox"><span></span></label><div><p></p></div></li>
</ul>`,
  },
  {
    id: 'troubleshoot',
    name: '问题排查',
    desc: '现象、复现、根因与修复记录',
    html: () => `<h1>问题排查：</h1>
<h2>现象与复现</h2>
<p></p>
<h2>根因分析</h2>
<p></p>
<h2>解决方案</h2>
<pre><code></code></pre>`,
  },
  {
    id: 'tech',
    name: '技术笔记',
    desc: '背景、核心要点与代码片段',
    html: () => `<h1>技术笔记：</h1>
<h2>核心要点</h2>
<ul>
  <li><p></p></li>
</ul>
<h2>参考代码 / 命令</h2>
<pre><code></code></pre>`,
  },
]
