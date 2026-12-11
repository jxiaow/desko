use chrono::{NaiveDateTime, Utc};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::db::reminder_repo::NoteReminder;
use crate::error::AppError;
use crate::services::note_reminders::{self, ANCHOR_FORMAT, CHANGED_EVENT, OPEN_EVENT};
use crate::AppState;

const REMINDER_HUD: &str = "note-reminder-hud";
const HUD_SIZE: (f64, f64) = (224.0, 64.0);

#[tauri::command]
pub fn list_note_reminders(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<NoteReminder>, AppError> {
    let _key = crate::services::get_master_key(&state)?;
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?;
    db.list_reminders()
}

#[tauri::command]
pub fn save_note_reminder(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    note_id: String,
    task_id: String,
    anchor: String,
    rule: String,
) -> Result<(), AppError> {
    let master = state.master_key.lock().map_err(|_| AppError::NotUnlocked)?;
    if master.is_none() {
        return Err(AppError::NotUnlocked);
    }
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?;
    let note = db.get_note(&note_id)?.ok_or(AppError::EntryNotFound)?;
    let html = if let Some(lock) = db.get_note_lock(&note_id)? {
        let dek = crate::commands::note_lock::validated_dek(&state, &note_id, &lock)?;
        crate::commands::note_lock::read_cipher(&lock, &dek)?
    } else {
        note.content_html
    };
    let task = note_reminders::read_tasks(&html)
        .remove(&task_id)
        .ok_or_else(|| AppError::Setting("待办已更改，请重新打开提醒设置".into()))?;
    if task.checked && rule == "once" {
        return Err(AppError::Setting("请先取消勾选，再设置单次提醒".into()));
    }
    let now = Utc::now().timestamp_millis();
    let local = NaiveDateTime::parse_from_str(&anchor, ANCHOR_FORMAT)
        .map_err(|_| AppError::Setting("请选择有效的日期和时间".into()))?;
    if note_reminders::next_occurrence("once", local, now).is_none() {
        return Err(AppError::Setting("提醒时间需要晚于现在".into()));
    }
    let next_at = note_reminders::next_occurrence(&rule, local, now)
        .ok_or_else(|| AppError::Setting("请选择有效的重复规则".into()))?;
    db.save_reminder(
        &NoteReminder {
            note_id,
            task_id,
            rule,
            anchor,
            next_at: Some(next_at),
            pending_at: None,
        },
        task.checked,
    )?;
    changed(&app, db.pending_reminder_count()?);
    Ok(())
}

#[tauri::command]
pub fn remove_note_reminder(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    note_id: String,
    task_id: String,
) -> Result<(), AppError> {
    let _key = crate::services::get_master_key(&state)?;
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?;
    db.remove_reminder(&note_id, &task_id)?;
    changed(&app, db.pending_reminder_count()?);
    Ok(())
}

#[tauri::command]
pub fn complete_note_reminder(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    note_id: String,
    task_id: String,
    pending_at: i64,
) -> Result<(), AppError> {
    let _key = crate::services::get_master_key(&state)?;
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?;
    db.note_write_transaction(|| db.complete_reminder(&note_id, &task_id, pending_at))?;
    changed(&app, db.pending_reminder_count()?);
    Ok(())
}

fn changed(app: &AppHandle, count: usize) {
    let _ = app.emit(CHANGED_EVENT, count);
}

#[tauri::command]
pub fn note_reminders_badge(state: tauri::State<'_, AppState>) -> Result<usize, AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?;
    if db.get_meta("notes_enabled")?.as_deref() == Some("false") {
        return Ok(0);
    }
    db.pending_reminder_count()
}

#[tauri::command]
pub fn open_note_reminders(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    if !matches!(window.label(), REMINDER_HUD | "codex-hud") {
        return Err("请从桌面挂件打开待办提醒".into());
    }
    crate::show_main_window(&app);
    app.emit_to("main", OPEN_EVENT, ())
        .map_err(|error| error.to_string())
}

fn quota_hud_visible(app: &AppHandle) -> bool {
    app.get_webview_window("codex-hud")
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false)
}

fn create_reminder_hud(app: &AppHandle) -> tauri::Result<()> {
    if quota_hud_visible(app) || app.get_webview_window(REMINDER_HUD).is_some() {
        return Ok(());
    }
    let builder = WebviewWindowBuilder::new(
        app,
        REMINDER_HUD,
        WebviewUrl::App("hud.html?mode=reminders".into()),
    )
    .title("待办提醒")
    .inner_size(HUD_SIZE.0, HUD_SIZE.1)
    .transparent(true)
    .decorations(false)
    .shadow(false)
    .resizable(false)
    .skip_taskbar(true)
    .always_on_top(true)
    .focused(false)
    .visible(false);
    #[cfg(windows)]
    let builder = {
        let builder = builder.no_redirection_bitmap(true);
        match app
            .config()
            .app
            .windows
            .iter()
            .find(|window| window.label == "main")
            .and_then(|window| window.additional_browser_args.as_deref())
        {
            Some(args) => builder.additional_browser_args(args),
            None => builder,
        }
    };
    let window = builder.build()?;
    if let Ok(Some(monitor)) = window.primary_monitor() {
        let work = monitor.work_area();
        let scale = monitor.scale_factor();
        let inset = |length: f64, available: u32| {
            (available as i32 - ((length + 24.0) * scale).round() as i32).max(0)
        };
        let _ = window.set_position(PhysicalPosition::new(
            work.position.x + inset(HUD_SIZE.0, work.size.width),
            work.position.y + inset(HUD_SIZE.1, work.size.height),
        ));
    }
    window.show()
}

pub(crate) async fn sync_reminder_hud(app: &AppHandle, count: usize) {
    let standalone = app.get_webview_window(REMINDER_HUD);
    if count == 0 || quota_hud_visible(app) {
        if let Some(window) = standalone {
            let _ = window.destroy();
        }
        return;
    }
    if standalone.is_some() {
        return;
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    if app
        .run_on_main_thread(move || {
            let result = create_reminder_hud(&handle);
            let _ = tx.send(result);
        })
        .is_ok()
    {
        if let Ok(Err(error)) = rx.await {
            eprintln!("[待办提醒] 创建桌面挂件失败：{error}");
        }
    }
}
