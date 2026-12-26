//! 主窗口锁定时接管已运行的额度定时器。没有可从锁屏调用的账号查询命令。
use crate::{db::Database, services::antigravity as agy, AppState};
use codex_core::modules::{codex_account, codex_quota};
use serde::Deserialize;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::async_runtime::{spawn, JoinHandle};

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveTimers {
    codex: Option<CodexTimer>,
    agy_distro: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum CodexTimer {
    Page,
    Hud,
}

#[derive(Default)]
pub(crate) struct Jobs {
    codex: Option<JoinHandle<()>>,
    agy: Option<JoinHandle<()>>,
    rows: Arc<Mutex<Vec<agy::Account>>>,
}

pub(super) fn interval(db: &Database, module: &str) -> Option<Duration> {
    if db.get_meta(&format!("{module}_enabled")).ok()?? != "true" {
        return None;
    }
    let minutes = match module {
        "codex" => db
            .get_meta("codex_quota_auto_refresh_minutes")
            .ok()?
            .and_then(|s| s.parse().ok())
            .filter(|n| matches!(n, 0 | 5 | 10 | 30)),
        "antigravity" => db
            .get_meta("antigravity_quota_settings")
            .ok()?
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v["interval"].as_u64())
            .filter(|n| matches!(n, 0 | 5 | 10 | 15 | 30 | 60)),
        _ => return None,
    }
    .unwrap_or(10);
    (minutes > 0).then(|| Duration::from_secs(minutes * 60))
}

fn ticker(period: Duration) -> tokio::time::Interval {
    let mut timer = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    timer
}

async fn codex_loop(period: Duration, owner: CodexTimer) {
    let mut timer = ticker(period);
    loop {
        timer.tick().await;
        // 当前账号已有挂件单独刷新。只走后台队列，遵守分组策略，不触发切号。
        let ids = tauri::async_runtime::spawn_blocking(move || {
            let hud = codex_core::get_app_handle().is_some_and(|app| {
                use tauri::Manager;
                super::hud::authorize_locked_hud(
                    app,
                    &app.state::<AppState>(),
                    super::hud::HudLockedSource::Codex,
                )
                .is_ok()
            });
            if !hud && matches!(owner, CodexTimer::Hud) {
                return Vec::new();
            }
            let current = if hud {
                codex_account::get_current_account().map(|a| a.id)
            } else {
                None
            };
            codex_account::list_accounts()
                .into_iter()
                .filter(codex_quota::supports_quota_refresh)
                .map(|a| a.id)
                .filter(|id| Some(id) != current.as_ref())
                .collect::<Vec<_>>()
        })
        .await;
        if let Ok(ids) = ids {
            if !ids.is_empty() {
                let _ = codex_quota::refresh_quotas_for_account_ids_in_background(&ids, true).await;
            }
        }
    }
}

async fn agy_loop(period: Duration, distro: String, rows: Arc<Mutex<Vec<agy::Account>>>) {
    let mut timer = ticker(period);
    loop {
        timer.tick().await;
        if !distro.is_empty() {
            let running = tauri::async_runtime::spawn_blocking(agy::runtime::running_targets).await;
            if !matches!(running, Ok(Ok(names)) if names.contains(&distro)) {
                continue;
            }
        }
        let count = rows.lock().unwrap().len();
        for index in 0..count {
            let _guard = super::antigravity::OPERATION.lock().await;
            let target = if distro.is_empty() {
                agy::runtime::Target::Windows
            } else {
                agy::runtime::Target::Wsl {
                    distro: distro.clone(),
                }
            };
            let (id, email, credential) = {
                let accounts = rows.lock().unwrap();
                let Some(row) = accounts.get(index) else {
                    return;
                };
                (row.id.clone(), row.email.clone(), row.credential.clone())
            };
            if let Ok(result) =
                super::antigravity::query_quota(target, id, email, &credential, || Ok(())).await
            {
                // 解锁可在 CLI 请求尚未返回时取走这一批，不允许回填下一次会话。
                let mut accounts = rows.lock().unwrap();
                let Some(row) = accounts.get_mut(index) else {
                    return;
                };
                super::antigravity::apply_quota(row, &credential, result);
            }
        }
    }
}

impl Jobs {
    pub fn start(state: &AppState, key: &[u8], timers: ActiveTimers) {
        if timers.codex.is_none() && timers.agy_distro.is_none() {
            return;
        }
        let Ok(db) = state.db.lock() else { return };
        let Ok(mut jobs) = state.locked_quota.lock() else {
            return;
        };
        if jobs.codex.is_some() || jobs.agy.is_some() {
            return;
        }
        if let Some(owner) = timers.codex {
            if let Some(period) = interval(&db, "codex") {
                jobs.codex = Some(spawn(codex_loop(period, owner)));
            }
        }
        if let (Some(distro), Some(period)) = (timers.agy_distro, interval(&db, "antigravity")) {
            let Ok(mut rows) = agy::load(&db, key) else {
                return;
            };
            rows.retain(|row| !row.deleted);
            if rows.is_empty() {
                return;
            }
            // 不保留主密钥、备注或旧额度。解锁后只合并成功刷新的行。
            for row in &mut rows {
                row.name = String::new();
                row.note = String::new();
                row.tags = Vec::new();
                row.quota = None;
            }
            jobs.rows = Arc::new(Mutex::new(rows));
            jobs.agy = Some(spawn(agy_loop(period, distro, jobs.rows.clone())));
        }
    }

    fn take_agy_results(&mut self) -> Vec<agy::Account> {
        if let Some(task) = self.agy.take() {
            task.abort();
        }
        let mut rows = self.rows.lock().unwrap_or_else(|error| error.into_inner());
        std::mem::take(&mut *rows)
    }

    pub fn stop(&mut self, module: &str) {
        match module {
            "codex" => {
                if let Some(task) = self.codex.take() {
                    task.abort();
                }
            }
            "antigravity" => {
                self.take_agy_results();
            }
            _ => {}
        }
    }

    pub fn resume(&mut self, db: &Database, key: &[u8]) {
        self.stop("codex");
        let pending = self.take_agy_results();
        if !pending.iter().any(|row| row.quota.is_some()) || interval(db, "antigravity").is_none() {
            return;
        }
        let Ok(mut accounts) = agy::load(db, key) else {
            return;
        };
        let mut changed = false;
        for row in pending.into_iter().filter(|row| row.quota.is_some()) {
            if let Some(account) = accounts
                .iter_mut()
                .find(|a| !a.deleted && a.id == row.id && a.email == row.email)
            {
                account.credential = row.credential;
                account.quota = row.quota;
                changed = true;
            }
        }
        if changed && agy::save(db, key, &accounts).is_err() {
            eprintln!("锁定期间的 AGY 额度未能保存");
        }
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.stop("codex");
        self.stop("antigravity");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_running_enabled_timers_are_handed_over() {
        let state = crate::test_state();
        let key = [3; 32];
        let timers = || serde_json::from_value(json!({"codex":"page","agyDistro":""})).unwrap();
        Jobs::start(&state, &key, timers());
        assert!(state.locked_quota.lock().unwrap().codex.is_none());
        {
            let db = state.db.lock().unwrap();
            db.set_meta("codex_enabled", "true").unwrap();
            db.set_meta("codex_quota_auto_refresh_minutes", "0")
                .unwrap();
            db.set_meta("antigravity_enabled", "true").unwrap();
            db.set_meta("antigravity_quota_settings", r#"{"interval":0}"#)
                .unwrap();
            assert_eq!(interval(&db, "antigravity"), None);
        }
        Jobs::start(&state, &key, timers());
        assert!(state.locked_quota.lock().unwrap().codex.is_none());
        state
            .db
            .lock()
            .unwrap()
            .set_meta("codex_quota_auto_refresh_minutes", "5")
            .unwrap();
        Jobs::start(&state, &key, ActiveTimers::default());
        assert!(state.locked_quota.lock().unwrap().codex.is_none());
        Jobs::start(&state, &key, timers());
        let mut jobs = state.locked_quota.lock().unwrap();
        assert!(jobs.codex.is_some());
        assert!(jobs.agy.is_none());
        jobs.stop("codex");
        assert!(jobs.codex.is_none());
    }

    #[test]
    fn agy_updates_stay_in_memory_until_unlock_and_preserve_account_metadata() {
        let state = crate::test_state();
        let key = [7; 32];
        let account = |id: &str, deleted| agy::Account {
            id: id.into(),
            email: format!("{id}@example.invalid"),
            deleted,
            credential: json!({"token":{"access_token":"a","refresh_token":"r"}}),
            name: "fixture".into(),
            tags: vec!["test".into()],
            note: "private".into(),
            quota: None,
        };
        {
            let db = state.db.lock().unwrap();
            db.set_meta("antigravity_enabled", "true").unwrap();
            agy::save(&db, &key, &[account("one", false), account("two", true)]).unwrap();
        }
        Jobs::start(
            &state,
            &key,
            ActiveTimers {
                codex: None,
                agy_distro: Some(String::new()),
            },
        );
        let mut jobs = state.locked_quota.lock().unwrap();
        assert!(jobs.agy.is_some());
        {
            let mut rows = jobs.rows.lock().unwrap();
            assert_eq!(rows.len(), 1);
            assert!(rows[0].note.is_empty() && rows[0].tags.is_empty());
            let previous = rows[0].credential.clone();
            super::super::antigravity::apply_quota(
                &mut rows[0],
                &previous,
                (json!({"updatedAt":123}), None),
            );
        }
        let db = state.db.lock().unwrap();
        assert!(agy::load(&db, &key).unwrap()[0].quota.is_none());
        let old_worker = jobs.rows.clone();
        jobs.resume(&db, &key);
        assert!(old_worker.lock().unwrap().is_empty());
        assert!(jobs.agy.is_none());
        assert!(jobs.rows.lock().unwrap().is_empty());
        let rows = agy::load(&db, &key).unwrap();
        assert_eq!(rows[0].note, "private");
        assert_eq!(rows[0].quota, Some(json!({"updatedAt":123})));
        assert!(rows[1].deleted && rows[1].quota.is_none());
    }
}
