// AGY credential and quota protocol adapted from Cockpit Tools v1.5.10
// https://github.com/jlcodes99/cockpit-tools (CC BY-NC-SA 4.0)
pub mod history;
pub mod legacy_quota;
pub mod oauth;
pub mod runtime;

use crate::{crypto, db::Database};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;

pub const ACCOUNTS_KEY: &str = "antigravity_accounts";
pub const TOKEN_PATH: &str = "antigravity-cli/antigravity-oauth-token";
const MAX_JSON: u64 = 2 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
pub struct Account {
    pub id: String,
    pub email: String,
    pub credential: Value,
    pub deleted: bool,
    pub quota: Option<Value>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Clone, Deserialize)]
pub struct AccountLabels {
    pub name: String,
    pub note: String,
    pub tags: Vec<String>,
}

impl AccountLabels {
    pub fn apply(self, account: &mut Account) -> Result<(), String> {
        let name = self.name.trim();
        let note = self.note.trim();
        let mut tags: Vec<_> = self
            .tags
            .into_iter()
            .map(|tag| tag.trim().to_owned())
            .filter(|tag| !tag.is_empty())
            .collect();
        tags.sort();
        tags.dedup();
        if name.chars().count() > 80
            || note.chars().count() > 500
            || tags.len() > 20
            || tags.iter().any(|tag| tag.chars().count() > 32)
        {
            return Err("名称最多 80 字，备注最多 500 字，标签最多 20 个且每个最多 32 字".into());
        }
        account.name = name.to_owned();
        account.note = note.to_owned();
        account.tags = tags;
        Ok(())
    }
}

#[derive(Clone, Default, Deserialize)]
pub struct ImportMetadata {
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default, alias = "pendingOAuth")]
    pub pending_oauth: bool,
    #[serde(default, alias = "notes", alias = "remark", alias = "account_note", alias = "accountNote")]
    note: Option<String>,
    #[serde(default)]
    tags: Option<Vec<String>>,
}

impl ImportMetadata {
    pub fn apply(self, account: &mut Account) -> Result<(), String> {
        if self.note.is_none() && self.tags.is_none() {
            return Ok(());
        }
        AccountLabels {
            name: account.name.clone(),
            note: self.note.unwrap_or_else(|| account.note.clone()),
            tags: self.tags.unwrap_or_else(|| account.tags.clone()),
        }.apply(account)
    }
}

pub fn token(value: &Value) -> Result<&Value, String> {
    if value
        .get("auth_method")
        .and_then(Value::as_str)
        .is_some_and(|method| method != "consumer")
    {
        return Err("当前仅支持 Google OAuth 账号".into());
    }
    value
        .get("token")
        .filter(|token| {
            ["access_token", "refresh_token"]
                .iter()
                .all(|field| token[field].as_str().is_some_and(|s| !s.trim().is_empty()))
        })
        .ok_or_else(|| "凭据缺少有效的 Google OAuth 令牌".to_owned())
}

pub fn email(value: &Value) -> Option<String> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let claims = || {
        let body = value["id_token"].as_str()?.split('.').nth(1)?;
        serde_json::from_slice::<Value>(&URL_SAFE_NO_PAD.decode(body).ok()?).ok()
    };
    let email = value["id_token_email"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| claims()?.get("email")?.as_str().map(str::to_owned))?;
    let (user, domain) = email.trim().split_once('@')?;
    (!user.is_empty()
        && !domain.is_empty()
        && email.len() <= 320
        && !email.chars().any(char::is_whitespace))
    .then(|| email.trim().to_ascii_lowercase())
}

pub fn read_file(path: &Path) -> Result<Option<String>, String> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("无法读取 AGY 文件".into()),
    };
    let mut text = String::new();
    file.take(MAX_JSON + 1)
        .read_to_string(&mut text)
        .map_err(|_| "无法读取 AGY 文件")?;
    if text.len() as u64 > MAX_JSON {
        return Err("AGY 文件超出 2 MiB".into());
    }
    Ok(Some(text))
}

pub fn load(db: &Database, key: &[u8]) -> Result<Vec<Account>, String> {
    let Some(sealed) = db.get_meta(ACCOUNTS_KEY).map_err(|e| e.user_message())? else {
        return Ok(Vec::new());
    };
    let data = serde_json::from_str(&sealed).map_err(|_| "AGY 账号库格式无效")?;
    let plaintext = crypto::decrypt_password(&data, key).map_err(|e| e.user_message())?;
    serde_json::from_str(&plaintext).map_err(|_| "AGY 账号库格式无效".to_owned())
}

pub fn save(db: &Database, key: &[u8], accounts: &[Account]) -> Result<(), String> {
    let data = serde_json::to_string(accounts).map_err(|_| "无法保存 AGY 账号")?;
    let encrypted = crypto::encrypt_password(&data, key).map_err(|e| e.user_message())?;
    let sealed = serde_json::to_string(&encrypted).map_err(|_| "无法保存 AGY 账号")?;
    db.set_meta(ACCOUNTS_KEY, &sealed)
        .map_err(|e| e.user_message())
}

/// Keep the saved project if the replacement OAuth tokens omit project metadata.
pub(crate) fn preserve_project_id(next: &mut Value, previous: &Value) {
    if next["token"]["project_id"].as_str().is_some_and(|id| !id.trim().is_empty()) {
        return;
    }
    if let Some(project) = previous["token"]["project_id"].as_str().filter(|id| !id.trim().is_empty()) {
        next["token"]["project_id"] = json!(project);
    }
}

pub fn upsert(accounts: &mut Vec<Account>, mut credential: Value) -> Result<String, String> {
    token(&credential)?;
    let email = email(&credential).ok_or("无法确认此凭据所属的 Google 账号")?;
    credential["id_token_email"] = json!(email);
    credential["auth_method"] = json!("consumer");
    if let Some(account) = accounts.iter_mut().find(|a| a.email == email) {
        preserve_project_id(&mut credential, &account.credential);
        if credential["oauth_client_id"].is_null()
            && credential["token"]["refresh_token"] == account.credential["token"]["refresh_token"]
        {
            if let Some(id) = account.credential["oauth_client_id"].as_str() {
                credential["oauth_client_id"] = json!(id);
            }
        }
        account.credential = credential;
        account.deleted = false;
        Ok(account.id.clone())
    } else {
        let id = uuid::Uuid::new_v4().to_string();
        accounts.push(Account {
            id: id.clone(),
            email: email.clone(),
            credential,
            deleted: false,
            quota: None,
            name: String::new(),
            note: String::new(),
            tags: Vec::new(),
        });
        Ok(id)
    }
}

pub fn public(accounts: &[Account]) -> Value {
    json!(accounts
        .iter()
        .map(
            |a| json!({"id": a.id, "email": a.email, "deleted": a.deleted, "quota": a.quota,
                        "name": a.name, "note": a.note, "tags": a.tags})
        )
        .collect::<Vec<_>>())
}

pub fn from_export(value: Value) -> Result<Vec<Value>, String> {
    let rows = match value {
        Value::Array(rows) => rows,
        value => vec![value],
    };
    if rows.is_empty() {
        return Err("文件里没有 AGY 账号".into());
    }
    rows.into_iter().map(|row| {
        let mut credentials = row;
        if credentials.get("email").is_some() {
            let expiry = credentials["token"]["expiry_timestamp"].as_i64()
                .and_then(|timestamp| chrono::DateTime::from_timestamp(timestamp, 0))
                .map(|time| time.to_rfc3339());
            let token = credentials.get("token").ok_or("导入文件缺少账号凭据")?;
            credentials = json!({"auth_method": "consumer", "id_token_email": credentials["email"],
                "id_token": token["id_token"], "oauth_client_id": credentials["oauth_client_id"], "token": {
                    "access_token": token["access_token"], "refresh_token": token["refresh_token"],
                    "token_type": token["token_type"].as_str().unwrap_or("Bearer"), "expiry": expiry,
                    "expires_in": token["expires_in"], "project_id": token["project_id"]
                }});
        }
        token(&credentials)?;
        email(&credentials).ok_or("导入文件缺少有效的账号身份")?;
        Ok(credentials)
    }).collect()
}

// Only merge a newer local access token from the same authorization.
pub fn is_newer_local(account: &Account, current: &Value) -> bool {
    let Ok(local) = token(current) else { return false };
    let saved = &account.credential["token"];
    let expiry = |token: &Value| token["expiry"].as_str()
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok());
    email(current).as_deref() == Some(&account.email)
        && local["refresh_token"] == saved["refresh_token"]
        && expiry(local).is_some_and(|local| expiry(saved).is_none_or(|saved| local > saved))
}

pub fn export(account: &Account) -> Value {
    let credential = &account.credential;
    let token = &credential["token"];
    let expiry = token["expiry"]
        .as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|time| time.timestamp())
        .unwrap_or_default();
    json!({"id": account.id, "email": account.email, "refresh_token": token["refresh_token"],
        "oauth_client_id": credential["oauth_client_id"],
        "notes": account.note, "tags": account.tags,
        "desko_account": {"name": account.name, "note": account.note, "tags": account.tags}, "token": {
        "access_token": token["access_token"], "refresh_token": token["refresh_token"],
        "token_type": token["token_type"].as_str().unwrap_or("Bearer"), "expiry_timestamp": expiry,
        "expires_in": token["expires_in"].as_i64().unwrap_or_default(), "id_token": credential["id_token"],
        "project_id": token["project_id"]
    }})
}

pub fn quota_error(log: &str) -> &'static str {
    let log = log.to_ascii_lowercase();
    if log.contains("validation_required") || log.contains("verification required") {
        "Google 要求验证此账号，请在 AGY 中完成验证后刷新"
    } else if log.contains("invalid_grant") || log.contains("not authenticated") {
        "AGY 登录已失效，请重新授权账号"
    } else if log.contains("eof") || log.contains("deadline exceeded") {
        "AGY 与 Google 的连接中断，请检查目标环境的网络后重试"
    } else {
        "AGY 额度查询失败，请检查 CLI 版本、账号和网络"
    }
}

pub fn quota(output: &Value) -> Result<Value, String> {
    let command = &output["command"];
    if output["status"] != "SUCCESS" || command["name"] != "usage" {
        return Err("AGY 未返回额度，请检查 CLI 版本、登录和网络后重试".into());
    }
    let groups = command["data"]["groups"]
        .as_array()
        .ok_or("AGY 额度响应格式未知")?;
    let groups: Vec<_> = groups
        .iter()
        .filter_map(|group| {
            let name = group["name"].as_str()?;
            let buckets: Vec<_> = group["buckets"]
                .as_array()?
                .iter()
                .filter_map(|bucket| {
                    let remaining = bucket["remaining_fraction"].as_f64()?;
                    let id = bucket["id"].as_str().filter(|id| !id.trim().is_empty())?;
                    if bucket["disabled"] == true || !(0.0..=1.0).contains(&remaining) {
                        return None;
                    }
                    Some(
                        json!({"id": id, "name": bucket["name"], "window": bucket["window"],
                "remaining": remaining, "resetTime": bucket["reset_time"]}),
                    )
                })
                .collect();
            (!buckets.is_empty()).then(|| json!({"name": name, "buckets": buckets}))
        })
        .collect();
    if groups.is_empty() {
        return Err("AGY 未返回可显示的额度".into());
    }
    Ok(json!({"groups": groups, "updatedAt": chrono::Utc::now().timestamp_millis()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_import_restores_notes_and_tags_without_replacing_the_saved_name() {
        let mut accounts = Vec::new();
        upsert(&mut accounts, json!({
            "id_token_email": "example@example.com",
            "token": {"access_token": "fixture", "refresh_token": "fixture"}
        })).unwrap();
        let account = &mut accounts[0];
        account.name = "Saved name".into();
        let metadata: ImportMetadata = serde_json::from_value(json!({
            "email": "example@example.com",
            "refresh_token": "fixture",
            "notes": "Imported note",
            "tags": ["work", "work"]
        })).unwrap();
        assert_eq!(metadata.email.as_deref(), Some("example@example.com"));
        metadata.apply(account).unwrap();
        assert_eq!(account.name, "Saved name");
        assert_eq!(account.note, "Imported note");
        assert_eq!(account.tags, ["work"]);
        ImportMetadata::default().apply(account).unwrap();
        assert_eq!(account.note, "Imported note");
        assert_eq!(account.tags, ["work"]);
    }

    #[test]
    fn account_json_roundtrips_without_exposing_credentials_in_list() {
        let row = json!({
            "email": "account@example.com",
            "token": {"access_token": "fake-access", "refresh_token": "fake-refresh", "expiry_timestamp": 1770000000, "project_id": "test-project"}
        });
        let mut accounts = Vec::new();
        for credential in from_export(row).unwrap() {
            upsert(&mut accounts, credential).unwrap();
        }
        accounts[0].note = "Imported note".into();
        accounts[0].tags = vec!["work".into()];
        let account = &accounts[0];
        assert_eq!(export(account)["token"]["expiry_timestamp"], 1770000000);
        assert_eq!(export(account)["token"]["refresh_token"], "fake-refresh");
        assert_eq!(export(account)["notes"], "Imported note");
        assert_eq!(export(account)["tags"], json!(["work"]));
        assert_eq!(from_export(export(account)).unwrap()[0]["token"]["project_id"], "test-project");
        assert!(public(&accounts)[0]["credential"].is_null());
        let db = Database::new(":memory:").unwrap();
        let key = [1; 32];
        save(&db, &key, &accounts).unwrap();
        assert!(!db
            .get_meta(ACCOUNTS_KEY)
            .unwrap()
            .unwrap()
            .contains("fake-refresh"));
        assert_eq!(load(&db, &key).unwrap()[0].email, "account@example.com");
    }

    #[test]
    fn reauthorization_keeps_project_when_tokens_omit_it() {
        let mut accounts = Vec::new();
        let credential = |refresh: &str| json!({
            "id_token_email": "test@example.com",
            "token": {"refresh_token": refresh, "access_token": "fixture"}
        });
        let mut first = credential("first");
        first["token"]["project_id"] = json!("assigned-project");
        let id = upsert(&mut accounts, first).unwrap();
        assert_eq!(upsert(&mut accounts, credential("renewed")).unwrap(), id);
        assert_eq!(accounts[0].credential["token"]["refresh_token"], "renewed");
        assert_eq!(accounts[0].credential["token"]["project_id"], "assigned-project");
    }

    #[test]
    fn newer_local_tokens_cannot_replace_a_different_authorization() {
        let credential = |refresh: &str, expiry: &str| json!({
            "id_token_email": "test@example.com",
            "token": {"refresh_token": refresh, "access_token": "fixture", "expiry": expiry}
        });
        let mut accounts = Vec::new();
        upsert(&mut accounts, credential("renewed", "2026-12-10T12:00:00Z")).unwrap();
        assert!(!is_newer_local(&accounts[0], &credential("previous", "2026-12-10T13:00:00Z")));
        assert!(!is_newer_local(&accounts[0], &credential("renewed", "2026-12-10T11:00:00Z")));
        assert!(is_newer_local(&accounts[0], &credential("renewed", "2026-12-10T13:00:00Z")));
    }

    #[test]
    fn agy_quota_keeps_zero_and_ignores_disabled_and_unavailable_windows() {
        let output = json!({"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{
            "name":"Gemini Models","buckets":[
                {"id":"weekly","name":"Weekly","window":"weekly","remaining_fraction":0},
                {"id":"5h","remaining_fraction":0.6,"disabled":true},
                {"id":"missing"}
            ]
        }]}}});
        let groups = quota(&output).unwrap()["groups"].clone();
        assert_eq!(groups[0]["buckets"].as_array().unwrap().len(), 1);
        assert_eq!(groups[0]["buckets"][0]["remaining"].as_f64(), Some(0.0));
    }
}
