use crate::error::AppError;
use crate::services::{auth_service, auto_backup};
use crate::AppState;
use super::locked_quota::{ActiveTimers, Jobs};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Default)]
pub(crate) enum IdleLock {
    #[default]
    Unavailable,
    Available,
    Suspended(Vec<u8>),
}

#[tauri::command]
pub fn is_initialized(state: State<AppState>) -> Result<bool, AppError> {
    let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    db.is_initialized()
}

#[tauri::command]
pub async fn setup_master_password(app: AppHandle, password: String) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || setup_master_password_with_state(&app.state::<AppState>(), password))
        .await.map_err(|_| AppError::Crypto("初始化口令任务失败".into()))?
}

fn setup_master_password_with_state(state: &AppState, password: String) -> Result<(), AppError> {
    let _web_session = crate::web_access::SESSION_GATE.write().map_err(|_| AppError::Database("Web 会话状态无法读取".into()))?;
    let mut master_key = state.master_key.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    auth_service::setup_master_password(&db, &mut master_key, &password)?;
    *state.idle_lock.lock().map_err(|_| AppError::NotUnlocked)? = IdleLock::Available;
    state.lock_epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn unlock(app: AppHandle, password: String) -> Result<(), AppError> {
    let handle = app.clone();
    let warning = tauri::async_runtime::spawn_blocking(move || unlock_with_state(&handle.state::<AppState>(), password))
        .await.map_err(|_| AppError::Crypto("解锁任务失败".into()))??;
    if warning {
        // 明细可能包含坏数据的位置，不发到前端；仅告知保护升级没有完成。
        let _ = app.emit("auth-kdf-upgrade-warning", ());
    }
    Ok(())
}

/// 返回 true 表示认证成功，但旧格式的保护升级应在之后重试。
fn unlock_with_state(state: &AppState, password: String) -> Result<bool, AppError> {
    let _web_session = crate::web_access::SESSION_GATE.write().map_err(|_| AppError::Database("Web 会话状态无法读取".into()))?;
    let mut attempts = state.unlock_attempts.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    attempts.check(std::time::Instant::now())?;
    let mut master_key = state.master_key.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    let key = match auth_service::verify_password(&db, &password) {
        Ok(key) => key,
        Err(error) => {
            if matches!(error, AppError::WrongPassword) { attempts.failed(std::time::Instant::now()); }
            return Err(error);
        }
    };
    let mut warning = false;
    let next = if auth_service::kdf_iterations(&db, auth_service::META_KDF)? < crate::crypto::PASSWORD_ITERATIONS {
        let mut drafts = state.note_drafts.lock().map_err(|_| AppError::Database("lock error".into()))?;
        match auth_service::change_master_password_prepared(&db, &key, &password, &password,
            |new| drafts.rekeyed(&key, new)) {
            Ok((next, prepared)) => { *drafts = prepared; state.data_epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst); next }
            Err(error) => {
                // 只有再次验证库仍使用旧密钥时才允许降级为这次旧格式会话。
                // 若提交已改变密钥，绝不能把旧钥匙安装进新格式库。
                if auth_service::verify_password(&db, &password)? != key { return Err(error); }
                warning = true;
                key
            }
        }
    } else { key };
    *state.idle_lock.lock().map_err(|_| AppError::NotUnlocked)? = IdleLock::Available;
    state.locked_quota.lock().unwrap_or_else(|e| e.into_inner()).resume(&db, &next);
    *master_key = Some(next);
    auto_backup::clear_locked_job(state);
    attempts.reset();
    state.lock_epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(warning)
}

#[tauri::command]
pub fn lock(state: State<AppState>, timers: Option<ActiveTimers>) -> Result<(), AppError> {
    clear_keys_for_epoch(&state, None, timers.unwrap_or_default()).map(|_| ())
}

#[tauri::command]
pub fn lock_for_idle(state: State<AppState>, timers: Option<ActiveTimers>) -> Result<bool, AppError> {
    suspend_for_idle(&state, timers.unwrap_or_default())
}

fn suspend_for_idle(state: &AppState, timers: ActiveTimers) -> Result<bool, AppError> {
    let _web_session = crate::web_access::SESSION_GATE.write().map_err(|_| AppError::NotUnlocked)?;
    let mut master_key = state.master_key.lock().map_err(|_| AppError::NotUnlocked)?;
    let mut idle_lock = state.idle_lock.lock().map_err(|_| AppError::NotUnlocked)?;
    if !matches!(*idle_lock, IdleLock::Available) {
        return Ok(false);
    }
    let enabled = state.db.lock().map_err(|_| AppError::NotUnlocked)?
        .get_meta("idle_lock_passwordless")?.as_deref() == Some("true");
    if !enabled {
        return Ok(false);
    }
    let Some(key) = master_key.take() else { return Ok(false) };
    auto_backup::retain_for_lock(state, &key);
    Jobs::start(state, &key, timers);
    *idle_lock = IdleLock::Suspended(key);
    state.lock_epoch.fetch_add(1, Ordering::SeqCst);
    clear_secondary_keys(state);
    Ok(true)
}

#[tauri::command]
pub fn resume_idle_lock(state: State<AppState>) -> Result<bool, AppError> {
    resume_suspended_session(&state)
}

fn resume_suspended_session(state: &AppState) -> Result<bool, AppError> {
    let _web_session = crate::web_access::SESSION_GATE.write().map_err(|_| AppError::NotUnlocked)?;
    let mut master_key = state.master_key.lock().map_err(|_| AppError::NotUnlocked)?;
    let mut idle_lock = state.idle_lock.lock().map_err(|_| AppError::NotUnlocked)?;
    let IdleLock::Suspended(key) = &mut *idle_lock else { return Ok(false) };
    let db = state.db.lock().map_err(|_| AppError::NotUnlocked)?;
    state.locked_quota.lock().unwrap_or_else(|e| e.into_inner()).resume(&db, key);
    *master_key = Some(std::mem::take(key));
    auto_backup::clear_locked_job(state);
    *idle_lock = IdleLock::Available;
    Ok(true)
}

pub(crate) fn clear_keys(state: &AppState) -> Result<(), AppError> {
    clear_keys_for_epoch(state, None, ActiveTimers::default()).map(|_| ())
}

fn clear_keys_for_epoch(state: &AppState, expected: Option<u64>, timers: ActiveTimers) -> Result<bool, AppError> {
    let _web_session = crate::web_access::SESSION_GATE.write().map_err(|_| AppError::Database("Web 会话状态无法读取".into()))?;
    let mut master_key = state.master_key.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    if expected.is_some_and(|epoch| state.lock_epoch.load(std::sync::atomic::Ordering::SeqCst) != epoch) {
        return Ok(false);
    }
    // 闲置锁定升级为强制锁定时，沿用进入闲置锁定前授权的任务。
    if let Some(key) = master_key.take() {
        auto_backup::retain_for_lock(state, &key);
        Jobs::start(state, &key, timers);
    }
    *state.idle_lock.lock().map_err(|_| AppError::NotUnlocked)? = IdleLock::Unavailable;
    state.lock_epoch.fetch_add(1, Ordering::SeqCst);
    clear_secondary_keys(state);
    Ok(true)
}

fn clear_secondary_keys(state: &AppState) {
    #[cfg(windows)]
    super::disk::invalidate();
    if let Ok(mut backup_key) = state.backup_key.lock() {
        *backup_key = None;
    }
    // 锁定本身不重置失败计数，否则在冷却期调用 lock 就能绕过限流。
    crate::commands::note_lock::close_domain(state);
}

/// 给前端完成待保存小记的机会；WebView 无响应时两秒后仍由后端收回密钥。
pub(crate) fn request_lock(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    let epoch = {
        let _web_session = crate::web_access::SESSION_GATE.write().unwrap_or_else(|error| error.into_inner());
        let master_key = state.master_key.lock().unwrap_or_else(|error| error.into_inner());
        let mut idle_lock = state.idle_lock.lock().unwrap_or_else(|error| error.into_inner());
        if master_key.is_none() && !matches!(*idle_lock, IdleLock::Suspended(_)) {
            return;
        }
        // 主动锁定请求发出时即撤销免密恢复资格，防止与闲置计时器竞态。
        *idle_lock = IdleLock::Unavailable;
        state.lock_epoch.fetch_add(1, Ordering::SeqCst) + 1
    };
    if app.emit("tray-lock", serde_json::json!({"forced": false})).is_err() {
        let _ = clear_keys(&state);
        return;
    }
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let state = handle.state::<AppState>();
        if clear_keys_for_epoch(&state, Some(epoch), ActiveTimers::default()).unwrap_or(false) {
            let _ = handle.emit("tray-lock", serde_json::json!({"forced": true}));
        }
    });
}

#[tauri::command]
pub async fn change_master_password(app: AppHandle, old_password: String, new_password: String) -> Result<(), AppError> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move ||
        change_master_password_with_state(&handle.state::<AppState>(), old_password, new_password))
        .await.map_err(|_| AppError::Crypto("修改口令任务失败".into()))??;
    crate::web_access::revoke(&app);
    Ok(())
}

fn change_master_password_with_state(state: &AppState, old_password: String, new_password: String) -> Result<(), AppError> {
    let _web_session = crate::web_access::SESSION_GATE.write().map_err(|_| AppError::Database("Web 会话状态无法读取".into()))?;
    let mut master_key = state.master_key.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;

    let old_key = master_key.as_ref().ok_or(AppError::NotUnlocked)?;
    let mut drafts = state.note_drafts.lock().map_err(|_| AppError::Database("lock error".into()))?;
    let (new_key, next_drafts) = auth_service::change_master_password_prepared(&db, old_key, &old_password, &new_password,
        |new| drafts.rekeyed(old_key, new))?;
    *drafts = next_drafts;
    *master_key = Some(new_key);
    state.data_epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_lock_waits_for_the_web_command_read_lease() {
        let state = std::sync::Arc::new(crate::test_state());
        *state.master_key.lock().unwrap() = Some(vec![1; 32]);
        let read = crate::web_access::SESSION_GATE.read().unwrap();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let worker_state = state.clone();
        let worker = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            done_tx.send(clear_keys(&worker_state)).unwrap();
        });
        started_rx.recv().unwrap();
        assert!(matches!(done_rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
        assert!(state.master_key.lock().unwrap().is_some());
        drop(read);
        done_rx.recv_timeout(std::time::Duration::from_secs(15)).unwrap().unwrap();
        worker.join().unwrap();
        assert!(state.master_key.lock().unwrap().is_none());
    }

    #[test]
    fn expired_lock_request_cannot_clear_a_new_unlock_session() {
        let state = crate::test_state();
        *state.master_key.lock().unwrap() = Some(vec![1; 32]);
        state.lock_epoch.store(2, std::sync::atomic::Ordering::SeqCst);
        assert!(!clear_keys_for_epoch(&state, Some(1), ActiveTimers::default()).unwrap());
        assert!(state.master_key.lock().unwrap().is_some());
        assert!(clear_keys_for_epoch(&state, Some(2), ActiveTimers::default()).unwrap());
        assert!(state.master_key.lock().unwrap().is_none());
    }

    #[test]
    fn idle_lock_suspends_access_and_only_resumes_until_a_hard_lock() {
        let state = crate::test_state();
        assert!(!resume_suspended_session(&state).unwrap());
        setup_master_password_with_state(&state, "test-password".into()).unwrap();
        assert!(!suspend_for_idle(&state, ActiveTimers::default()).unwrap());
        state.db.lock().unwrap().set_meta("idle_lock_passwordless", "true").unwrap();
        let key = crate::services::get_master_key(&state).unwrap();
        *state.backup_key.lock().unwrap() = Some(vec![1; 32]);
        *state.note_key.lock().unwrap() = Some(vec![2; 32]);

        let previous = state.lock_epoch.load(Ordering::SeqCst);
        assert!(suspend_for_idle(&state, ActiveTimers::default()).unwrap());
        assert_ne!(state.lock_epoch.load(Ordering::SeqCst), previous);
        assert!(matches!(crate::services::get_master_key(&state), Err(AppError::NotUnlocked)));
        assert!(state.backup_key.lock().unwrap().is_none());
        assert!(state.note_key.lock().unwrap().is_none());
        assert!(!suspend_for_idle(&state, ActiveTimers::default()).unwrap());
        assert!(resume_suspended_session(&state).unwrap());
        assert_eq!(crate::services::get_master_key(&state).unwrap(), key);
        assert!(!resume_suspended_session(&state).unwrap());

        assert!(suspend_for_idle(&state, ActiveTimers::default()).unwrap());
        clear_keys(&state).unwrap();
        assert!(!resume_suspended_session(&state).unwrap());
        assert!(matches!(crate::services::get_master_key(&state), Err(AppError::NotUnlocked)));
    }

    #[test]
    fn idle_backup_survives_hard_lock_and_is_released_on_resume() {
        let state = crate::test_state();
        let master = vec![3; crate::crypto::KEY_LENGTH];
        {
            let db = state.db.lock().unwrap();
            db.set_meta("idle_lock_passwordless", "true").unwrap();
            crate::services::backup_service::set_backup_password(&db, &master, "test-backup").unwrap();
            crate::services::cloud_service::save_cfg(&db, &master, &crate::services::cloud_service::CloudCreds {
                server: "https://example.invalid/dav".into(), account: "fixture".into(), app_password: "fixture".into(),
            }).unwrap();
        }
        *state.master_key.lock().unwrap() = Some(master);
        *state.idle_lock.lock().unwrap() = IdleLock::Available;
        assert!(suspend_for_idle(&state, ActiveTimers::default()).unwrap());
        assert!(state.locked_backup.lock().unwrap().is_some());
        assert!(resume_suspended_session(&state).unwrap());
        assert!(state.locked_backup.lock().unwrap().is_none());

        assert!(suspend_for_idle(&state, ActiveTimers::default()).unwrap());
        clear_keys(&state).unwrap();
        assert!(state.locked_backup.lock().unwrap().is_some());
        assert!(!resume_suspended_session(&state).unwrap());
        assert!(state.master_key.lock().unwrap().is_none());
    }

    #[test]
    fn locking_does_not_bypass_unlock_cooldown() {
        let state = crate::test_state();
        let now = std::time::Instant::now();
        for _ in 0..5 { state.unlock_attempts.lock().unwrap().failed(now); }
        clear_keys(&state).unwrap();
        assert!(state.unlock_attempts.lock().unwrap().check(now).is_err());
    }
    #[test]
    fn legacy_unlock_with_a_broken_seal_keeps_the_old_session_and_reports_upgrade_warning() {
        use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
        let state = crate::test_state();
        let password = "legacy-password";
        let salt = crate::crypto::generate_salt();
        let old = crate::crypto::derive_key(password, &salt);
        {
            let db = state.db.lock().unwrap();
            db.set_meta_batch(&[("initialized", "true"), ("salt", &BASE64.encode(&salt)),
                ("verify_hash", &crate::crypto::compute_verify_hash(&old))]).unwrap();
            db.set_meta(crate::services::cloud_service::META_CFG, "broken seal").unwrap();
        }
        assert!(unlock_with_state(&state, password.into()).unwrap());
        assert_eq!(state.master_key.lock().unwrap().as_ref().unwrap(), &old);
        let db = state.db.lock().unwrap();
        assert_eq!(auth_service::kdf_iterations(&db, auth_service::META_KDF).unwrap(), crate::crypto::LEGACY_ITERATIONS);
        assert_eq!(auth_service::verify_password(&db, password).unwrap(), old);
    }

    #[test]
    fn changing_master_password_requires_an_active_session() {
        let state = crate::test_state();
        assert!(matches!(change_master_password_with_state(&state, "old".into(), "new".into()), Err(AppError::NotUnlocked)));
    }

    #[test]
    fn successful_legacy_unlock_upgrades_the_key_and_preserves_staged_edits() {
        use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
        let state = crate::test_state();
        let password = "legacy-password";
        let salt = crate::crypto::generate_salt();
        let old = crate::crypto::derive_key(password, &salt);
        let note = {
            let db = state.db.lock().unwrap();
            db.set_meta_batch(&[("initialized", "true"), ("salt", &BASE64.encode(&salt)),
                ("verify_hash", &crate::crypto::compute_verify_hash(&old))]).unwrap();
            crate::services::note_service::create_note(&db, crate::db::CreateNoteInput {
                title: "fixture".into(), content_html: "saved".into(), category: None,
            }).unwrap()
        };
        *state.master_key.lock().unwrap() = Some(old.clone());
        let input = crate::db::UpdateNoteInput { title: "fixture".into(), content_html: "staged edit".into(), category: None };
        crate::services::note_draft_service::stage(&state, vec![crate::services::note_draft_service::NoteDraft {
            id: note.id, input: input.clone(), base_revision: None,
        }]).unwrap();
        clear_keys(&state).unwrap();
        assert!(!unlock_with_state(&state, password.into()).unwrap());
        let key = state.master_key.lock().unwrap().clone().unwrap();
        assert_ne!(key, old);
        assert_eq!(auth_service::kdf_iterations(&state.db.lock().unwrap(), auth_service::META_KDF).unwrap(), crate::crypto::PASSWORD_ITERATIONS);
        assert_eq!(crate::services::note_draft_service::recover(&state).unwrap()[0].input, input);
    }

    #[test]
    fn an_earlier_lock_request_cannot_clear_a_newly_initialized_session() {
        let state = crate::test_state();
        state.lock_epoch.store(1, std::sync::atomic::Ordering::SeqCst);
        setup_master_password_with_state(&state, "new-password".into()).unwrap();
        assert!(!clear_keys_for_epoch(&state, Some(1), ActiveTimers::default()).unwrap());
        assert!(state.master_key.lock().unwrap().is_some());
    }

}
