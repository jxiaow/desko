import { createApp } from 'vue'
import './styles/global.css'
import './styles/workspace-themes.css'
import './styles/hud.css'
import CodexHudApp from './components/codex/hud/CodexHudApp.vue'
import NoteReminderHud from './components/notes/NoteReminderHud.vue'

document.documentElement.setAttribute('data-layout', 'workspace')
const reminderWindow = new URLSearchParams(location.search).get('mode') === 'reminders'
if (reminderWindow) document.title = '待办提醒'
createApp(reminderWindow ? NoteReminderHud : CodexHudApp).mount('#app')
