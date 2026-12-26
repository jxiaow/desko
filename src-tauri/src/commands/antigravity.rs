use crate::{
    services::antigravity::{
        self as agy,
        runtime::{self, Target},
    },
    AppState,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::atomic::Ordering,
};
use tauri::{AppHandle, Manager, WebviewWindow};

const ENABLED: &str = "antigravity_enabled";
pub(super) static OPERATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static STATUS_SWITCH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static LOGIN_SESSION: std::sync::Mutex<Option<(u64, runtime::LoginSession)>> =
    std::sync::Mutex::new(None);

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Request {
    List { #[serde(default)] background: bool },
    CleanupStatus,
    TodayUsage,
    History {
        query: Option<String>,
    },
    Messages {
        target: Target,
        id: String,
        offset: usize,
    },
    ExportSession {
        target: Target,
        id: String,
        path: String,
    },
    Status {
        target: Target,
        #[serde(default)]
        background: bool,
    },
    OpenLogin {
        target: Target,
    },
    LoginStatus {
        #[serde(rename = "loginId")]
        login_id: String,
    },
    CancelLogin {
        #[serde(rename = "loginId")]
        login_id: String,
    },
    UpdateAccount {
        id: String,
        name: String,
        note: String,
        tags: Vec<String>,
    },
    ImportLocal {
        target: Target,
        id: Option<String>,
        #[serde(rename = "loginId")]
        login_id: Option<String>,
    },
    ImportFile {
        path: String,
    },
    ImportJson {
        content: String,
    },
    Export {
        id: Option<String>,
        #[serde(default)]
        ids: Vec<String>,
        path: String,
    },
    Recycle {
        id: Option<String>,
        #[serde(default)]
        ids: Vec<String>,
    },
    Restore {
        id: Option<String>,
        #[serde(default)]
        ids: Vec<String>,
    },
    Delete {
        id: Option<String>,
        #[serde(default)]
        ids: Vec<String>,
    },
    Quota {
        id: String,
        target: Target,
    },
    Switch {
        id: String,
        target: Target,
    },
}

#[cfg(test)]
fn authorize(state: &AppState) -> Result<(), String> {
    vault(state, |_, _| Ok(()))
}

fn vault<T>(
    state: &AppState,
    run: impl FnOnce(&crate::db::Database, &[u8]) -> Result<T, String>,
) -> Result<T, String> {
    let key = state.master_key.lock().map_err(|_| "应用已锁定")?;
    let key = key.as_deref().ok_or("应用已锁定")?;
    let db = state
        .db
        .lock()
        .map_err(|_| "无法读取 Antigravity 模块设置")?;
    if db
        .get_meta(ENABLED)
        .map_err(|e| e.user_message())?
        .as_deref()
        != Some("true")
    {
        return Err("请先在设置中开启 Antigravity 模块".into());
    }
    run(&db, key)
}

fn alive(state: &AppState, epoch: u64) -> Result<(), String> {
    vault(state, |_, _| check_epoch(state, epoch))
}

fn close_login(epoch: u64, id: &str) {
    let Ok(mut login) = LOGIN_SESSION.lock() else { return };
    if login.as_ref().is_some_and(|(owner, session)| *owner == epoch && session.id == id) {
        let session = login.take();
        drop(login);
        drop(session);
    }
}

fn with_login<T>(
    epoch: u64,
    id: &str,
    action: impl FnOnce(&mut runtime::LoginSession) -> Result<T, String>,
) -> Result<T, String> {
    let mut login = LOGIN_SESSION.lock().map_err(|_| "无法读取 AGY 登录状态")?;
    let (_, session) = login.as_mut()
        .filter(|(owner, session)| *owner == epoch && session.id == id)
        .ok_or("本次 AGY 登录已结束，请重新打开登录")?;
    action(session)
}

fn check_epoch(state: &AppState, epoch: u64) -> Result<(), String> {
    if state.lock_epoch.load(Ordering::Acquire) != epoch {
        return Err("Antigravity 操作已随 Desko 会话结束".into());
    }
    Ok(())
}

async fn write_export(app: AppHandle, epoch: u64, path: String, content: String) -> Result<(), String> {
    worker(move || {
        let destination = Path::new(&path);
        if !destination.is_absolute() || destination.file_name().is_none() {
            return Err("请选择有效的保存路径".into());
        }
        let state = app.state::<AppState>();
        codex_core::modules::atomic_write::write_secret_export_atomic(destination, &content, |staged, destination| {
            vault(&state, |_, _| {
                check_epoch(&state, epoch)?;
                std::fs::rename(staged, destination).map_err(|error| format!("无法保存导出文件：{error}"))
            })
        })
    }).await
}

async fn worker<T: Send + 'static>(
    run: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(run)
        .await
        .map_err(|_| "Antigravity 操作中断")?
}

fn get(accounts: &[agy::Account], id: &str) -> Result<usize, String> {
    accounts
        .iter()
        .position(|account| account.id == id)
        .ok_or_else(|| "未找到 AGY 账号".into())
}

fn update(
    state: &AppState,
    run: impl FnOnce(&mut Vec<agy::Account>) -> Result<(), String>,
) -> Result<Value, String> {
    vault(state, |db, key| {
        let mut accounts = agy::load(db, key)?;
        run(&mut accounts)?;
        agy::save(db, key, &accounts)?;
        Ok(agy::public(&accounts))
    })
}

fn save_import(
    state: &AppState,
    run: impl FnOnce(&mut Vec<agy::Account>) -> Result<Vec<String>, String>,
) -> Result<Value, String> {
    let mut imported_ids = Vec::new();
    let accounts = update(state, |accounts| {
        imported_ids = run(accounts)?;
        Ok(())
    })?;
    Ok(json!({"accounts": accounts, "importedIds": imported_ids}))
}

fn accounts(state: &AppState) -> Result<Vec<agy::Account>, String> {
    vault(state, agy::load)
}

fn active<'a>(accounts: &'a mut [agy::Account], id: &str) -> Result<&'a mut agy::Account, String> {
    let index = get(accounts, id)?;
    let account = &mut accounts[index];
    if account.deleted {
        return Err("请先从回收站恢复此账号".into());
    }
    Ok(account)
}

fn selection(
    accounts: &[agy::Account],
    id: Option<String>,
    ids: Vec<String>,
) -> Result<Vec<usize>, String> {
    let requested = id
        .into_iter()
        .chain(ids)
        .collect::<std::collections::HashSet<_>>();
    if requested.is_empty() {
        return Err("请选择要操作的账号".into());
    }
    let indices: Vec<_> = accounts
        .iter()
        .enumerate()
        .filter_map(|(index, row)| requested.contains(&row.id).then_some(index))
        .collect();
    if indices.len() != requested.len() {
        return Err("部分 AGY 账号不存在，请刷新后重试".into());
    }
    Ok(indices)
}

async fn import_json(state: &AppState, epoch: u64, content: String) -> Result<Value, String> {
    if content.len() > 2 * 1024 * 1024 {
        return Err("导入的 JSON 超出 2 MiB".into());
    }
    let value: Value = serde_json::from_str(content.trim_start_matches('\u{feff}'))
        .map_err(|_| "导入内容不是有效的 JSON")?;
    let rows = match value {
        Value::Array(rows) => rows,
        row => vec![row],
    };
    if rows.is_empty() || rows.len() > 100 {
        return Err("一次可导入 1 到 100 个 AGY 账号".into());
    }
    let mut credentials = Vec::new();
    for (index, mut row) in rows.into_iter().enumerate() {
        alive(state, epoch)?;
        let row_error = |error: &str| format!("第 {} 个账号：{error}", index + 1);
        let labels: Option<agy::AccountLabels> = row
            .as_object_mut()
            .and_then(|fields| fields.remove("desko_account"))
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| row_error("账号备注格式无效"))?;
        let metadata: agy::ImportMetadata = if labels.is_none() && row.get("email").is_some() {
            serde_json::from_value(row.clone()).map_err(|_| row_error("账号邮箱、备注或标签格式无效"))?
        } else {
            Default::default()
        };
        if metadata.pending_oauth {
            return Err(row_error("该账号仍待授权，请先在 AGY 中登录后导入"));
        }
        let refresh = row
            .get("refresh_token")
            .or_else(|| row.get("refreshToken"))
            .and_then(Value::as_str);
        if row.get("token").is_none() {
            if let Some(refresh) = refresh {
                if refresh.trim().is_empty() {
                    return Err(row_error("缺少有效的刷新令牌"));
                }
                credentials.push((
                    agy::oauth::import_token(
                        refresh.trim(), metadata.email.as_deref(), row["oauth_client_id"].as_str(),
                    )
                        .await.map_err(|error| row_error(&error))?,
                    labels,
                    metadata,
                ));
                continue;
            }
        }
        for credential in agy::from_export(row).map_err(|error| row_error(&error))? {
            credentials.push((credential, labels.clone(), metadata.clone()));
        }
    }
    alive(state, epoch)?;
    save_import(state, |accounts| {
        check_epoch(state, epoch)?;
        let mut imported = Vec::with_capacity(credentials.len());
        for (credential, labels, metadata) in credentials {
            let id = agy::upsert(accounts, credential)?;
            let account = active(accounts, &id)?;
            if let Some(labels) = labels {
                labels.apply(account)?;
            } else {
                metadata.apply(account)?;
            }
            imported.push(id);
        }
        Ok(imported)
    })
}

pub(super) async fn query_quota(
    target: Target, id: String, email: String, previous: &Value,
    check: impl FnOnce() -> Result<(), String>,
) -> Result<(Value, Option<Value>), String> {
    let credential = previous.clone();
    let query_email = email.clone();
    let result = worker(move || target.quota_for_credential(&id, &query_email, &credential))
        .await.and_then(|value| {
            Ok((agy::quota(&value["usage"])?, Some(value["credential"].clone())))
        });
    check()?;
    match result {
        Ok(result) => Ok(result),
        Err(cli_error) => {
            let (mut quota, renewed) = agy::legacy_quota::refresh(&email, previous)
                .await.map_err(|fallback| format!("{cli_error}。{fallback}"))?;
            quota["cliWarning"] = json!(cli_error);
            Ok((quota, renewed))
        }
    }
}

pub(super) fn apply_quota(account: &mut agy::Account, previous: &Value, (quota, renewed): (Value, Option<Value>)) {
    if let Some(mut credential) = renewed.filter(|value| {
        account.credential == *previous
            && agy::email(value).as_deref() == Some(&account.email)
            && agy::token(value).is_ok()
    }) {
        agy::preserve_project_id(&mut credential, &account.credential);
        account.credential = credential;
    }
    account.quota = Some(quota);
}

#[tauri::command]
pub async fn antigravity_action(
    window: WebviewWindow,
    app: AppHandle,
    request: Request,
) -> Result<Value, String> {
    if window.label() != "main" {
        return Err("请在 Desko 主窗口管理 Antigravity".into());
    }
    let state = app.state::<AppState>();
    let epoch = state.lock_epoch.load(Ordering::Acquire);
    alive(&state, epoch)?;
    match request {
        Request::TodayUsage => {
            let usage = worker(agy::history::today_usage).await?;
            alive(&state, epoch)?;
            return Ok(usage);
        }
        Request::History { query } => {
            let report = worker(move || Ok(agy::history::index(query))).await?;
            alive(&state, epoch)?;
            return Ok(report);
        }
        Request::Messages { target, id, offset } => {
            let records = worker(move || agy::history::messages(target, &id, offset)).await?;
            alive(&state, epoch)?;
            return Ok(records);
        }
        Request::ExportSession { target, id, path } => {
            let content = worker(move || agy::history::read_transcript(target, &id)).await?;
            alive(&state, epoch)?;
            write_export(app.clone(), epoch, path, content).await?;
            return Ok(Value::Null);
        }
        Request::CleanupStatus => return Ok(json!(runtime::cleanup_pending())),
        Request::List { background } => {
            let targets = worker(move || {
                if !background { runtime::retry_cleanup(); }
                Ok(runtime::account_targets(background))
            }).await?;
            alive(&state, epoch)?;
            return Ok(json!({"accounts": agy::public(&accounts(&state)?), "targets": targets, "cleanupPending": runtime::cleanup_pending(), "cleanupScanFailed": runtime::cleanup_scan_failed()}));
        }
        Request::Status { target, background } => {
            let _guard = STATUS_SWITCH.lock().await;
            alive(&state, epoch)?;
            let result = worker(move || target.status_for_display(background)).await?;
            alive(&state, epoch)?;
            let credential = &result["credential"];
            let email = agy::email(credential).or_else(|| {
                let token = agy::token(credential).ok()?;
                accounts(&state)
                    .ok()?
                    .into_iter()
                    .find(|account| {
                        account.credential["token"]["refresh_token"] == token["refresh_token"]
                    })
                    .map(|account| account.email)
            });
            return Ok(
                json!({"version": result["version"], "email": email, "signedIn": !credential.is_null()}),
            );
        }
        _ => {}
    }
    let _operation = OPERATION.lock().await;
    alive(&state, epoch)?;
    match request {
        Request::UpdateAccount {
            id,
            name,
            note,
            tags,
        } => update(&state, |accounts| {
            agy::AccountLabels { name, note, tags }.apply(active(accounts, &id)?)
        }),
        Request::OpenLogin { target } => {
            let session = worker(move || target.open_login()).await?;
            alive(&state, epoch)?;
            let id = session.id.clone();
            worker(move || {
                let replaced = LOGIN_SESSION.lock().map_err(|_| "无法保存 AGY 登录状态")?
                    .replace((epoch, session));
                drop(replaced);
                Ok(())
            }).await?;
            let expires = id.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(300)).await;
                let _ = worker(move || {
                    close_login(epoch, &expires);
                    Ok(())
                }).await;
            });
            Ok(json!({"loginId": id}))
        }
        Request::CancelLogin { login_id } => {
            worker(move || {
                close_login(epoch, &login_id);
                Ok(())
            }).await?;
            Ok(Value::Null)
        }
        Request::LoginStatus { login_id } => {
            let ready = worker(move || with_login(epoch, &login_id, runtime::LoginSession::ready)).await?;
            Ok(json!({"ready": ready}))
        }
        Request::ImportLocal { target, id, login_id } => {
            let pending = login_id.clone();
            let credential = worker(move || {
                let Some(pending) = pending else { return Ok(target.status()?["credential"].clone()) };
                with_login(epoch, &pending, runtime::LoginSession::credential)
            }).await?;
            if credential.is_null() {
                return Err("选定环境内没有可导入的 AGY 登录".into());
            }
            let credential = agy::oauth::identify(credential).await?;
            alive(&state, epoch)?;
            let result = save_import(&state, |accounts| {
                check_epoch(&state, epoch)?;
                if let Some(id) = id.as_deref() {
                    let expected = &active(accounts, id)?.email;
                    if agy::email(&credential).as_deref() != Some(expected.as_str()) {
                        return Err(format!("请使用 {expected} 登录后重试"));
                    }
                }
                Ok(vec![agy::upsert(accounts, credential)?])
            })?;
            if let Some(login_id) = login_id {
                worker(move || {
                    close_login(epoch, &login_id);
                    Ok(())
                }).await?;
            }
            Ok(result)
        }
        Request::ImportFile { path } => {
            let content = worker(move || agy::read_file(Path::new(&path)))
                .await?
                .ok_or("导入文件不存在")?;
            import_json(&state, epoch, content).await
        }
        Request::ImportJson { content } => import_json(&state, epoch, content).await,
        Request::Export { id, ids, path } => {
            let accounts = accounts(&state)?;
            let selected = selection(&accounts, id, ids)?;
            let exported: Vec<_> = selected
                .into_iter()
                .map(|index| agy::export(&accounts[index]))
                .collect();
            let content =
                serde_json::to_string_pretty(&exported).map_err(|_| "无法导出 AGY 账号")?;
            write_export(app.clone(), epoch, path, content).await?;
            Ok(Value::Null)
        }
        Request::Recycle { id, ids } => update(&state, |accounts| {
            for index in selection(accounts, id, ids)? {
                accounts[index].deleted = true;
            }
            Ok(())
        }),
        Request::Restore { id, ids } => update(&state, |accounts| {
            for index in selection(accounts, id, ids)? {
                accounts[index].deleted = false;
            }
            Ok(())
        }),
        Request::Delete { id, ids } => update(&state, |accounts| {
            let selected = selection(accounts, id, ids)?;
            if selected.iter().any(|&index| !accounts[index].deleted) {
                return Err("请先将账号移入回收站".into());
            }
            for index in selected.into_iter().rev() {
                accounts.remove(index);
            }
            Ok(())
        }),
        Request::Quota { id, target } => {
            let accounts = accounts(&state)?;
            let account = accounts
                .into_iter()
                .find(|a| a.id == id && !a.deleted)
                .ok_or("未找到可查询额度的 AGY 账号")?;
            let result = query_quota(target, id.clone(), account.email, &account.credential,
                || alive(&state, epoch)).await?;
            alive(&state, epoch)?;
            update(&state, |accounts| {
                apply_quota(active(accounts, &id)?, &account.credential, result);
                Ok(())
            })
        }
        Request::Switch { id, target } => {
            let _guard = STATUS_SWITCH.lock().await;
            alive(&state, epoch)?;
            let handle = app.clone();
            worker(move || {
                let state = handle.state::<AppState>();
                // Validate the selection before interrupting an interactive CLI.
                alive(&state, epoch)?;
                agy::token(&active(&mut accounts(&state)?, &id)?.credential)?;
                if LOGIN_SESSION.lock().map_err(|_| "无法检查 AGY 登录状态")?.is_some() {
                    return Err("正在进行 AGY 授权，请先完成或取消授权".into());
                }
                target.stop_sessions()?;
                runtime::retry_cleanup();
                alive(&state, epoch)?;
                let current = target.status()?["credential"].clone();
                // A newer token from the same authorization can be kept after a successful switch.
                alive(&state, epoch)?;
                let (credential, outgoing) = vault(&state, |db, key| {
                    let mut accounts = agy::load(db, key)?;
                    let outgoing = accounts.iter().find(|row| agy::is_newer_local(row, &current))
                        .map(|row| (row.id.clone(), row.credential.clone()));
                    let requested = active(&mut accounts, &id)?;
                    let mut chosen = if outgoing.as_ref().is_some_and(|(id, _)| *id == requested.id) {
                        current.clone()
                    } else {
                        requested.credential.clone()
                    };
                    chosen["id_token_email"] = json!(requested.email);
                    agy::preserve_project_id(&mut chosen, &requested.credential);
                    Ok((chosen, outgoing))
                })?;
                alive(&state, epoch)?;
                target.switch(&credential)?;
                if let Some((id, previous)) = outgoing {
                    alive(&state, epoch)?;
                    update(&state, |accounts| {
                        if let Some(row) = accounts.iter_mut().find(|row| row.id == id && row.credential == previous) {
                            let mut latest = current;
                            agy::preserve_project_id(&mut latest, &previous);
                            row.credential = latest;
                            row.credential["id_token_email"] = json!(row.email);
                        }
                        Ok(())
                    })?;
                }
                Ok(json!({"email": agy::email(&credential)}))
            })
            .await
        }
        Request::List { .. }
        | Request::CleanupStatus
        | Request::Status { .. }
        | Request::TodayUsage
        | Request::History { .. }
        | Request::Messages { .. }
        | Request::ExportSession { .. } => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravity_bulk_selection_deduplicates_and_rejects_missing_accounts() {
        let make = |id: &str| agy::Account {
            id: id.to_owned(),
            email: format!("{id}@example.test"),
            credential: Value::Null,
            deleted: false,
            quota: None,
            name: String::new(),
            note: String::new(),
            tags: Vec::new(),
        };
        let accounts = vec![make("one"), make("two"), make("three")];
        assert_eq!(
            selection(
                &accounts,
                Some("two".into()),
                vec!["three".into(), "two".into()]
            )
            .unwrap(),
            [1, 2]
        );
        assert!(selection(&accounts, None, vec!["one".into(), "missing".into()]).is_err());
        assert!(selection(&accounts, None, Vec::new()).is_err());
    }

    #[test]
    fn antigravity_vault_requires_an_unlocked_independently_enabled_module() {
        let state = crate::test_state();
        state
            .db
            .lock()
            .unwrap()
            .set_meta("codex_enabled", "true")
            .unwrap();
        *state.master_key.lock().unwrap() = Some(vec![1; 32]);
        assert!(authorize(&state).is_err());
        state.db.lock().unwrap().set_meta(ENABLED, "true").unwrap();
        assert!(authorize(&state).is_ok());
        *state.master_key.lock().unwrap() = None;
        assert_eq!(authorize(&state), Err("应用已锁定".into()));
    }
}
