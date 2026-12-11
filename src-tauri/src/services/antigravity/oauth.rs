use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;

const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USERINFO: &str = "https://www.googleapis.com/oauth2/v2/userinfo";
struct OAuthClient {
    id: String,
    secret: String,
}

impl OAuthClient {
    fn new(id: &str, secret: &str) -> Self {
        Self { id: id.into(), secret: secret.into() }
    }
}

fn select_client(saved_id: Option<&str>, configured_id: &str, configured_secret: &str) -> Result<OAuthClient, String> {
    let configured_id = configured_id.trim();
    let configured_secret = configured_secret.trim();
    if configured_id.is_empty() || configured_secret.is_empty() {
        return Err("请先在 AGY CLI 登录并导入当前登录，或配置签发此令牌的 OAuth 客户端".into());
    }
    if saved_id.is_some_and(|id| id != configured_id) {
        return Err("此账号使用了其他 OAuth 客户端，请在 AGY CLI 中重新登录后导入".into());
    }
    Ok(OAuthClient::new(configured_id, configured_secret))
}

fn oauth_client(saved_id: Option<&str>) -> Result<OAuthClient, String> {
    select_client(
        saved_id,
        &std::env::var("DESKO_AGY_OAUTH_CLIENT_ID").unwrap_or_default(),
        &std::env::var("DESKO_AGY_OAUTH_CLIENT_SECRET").unwrap_or_default(),
    )
}

fn client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| "无法创建 Google OAuth 请求".into())
}

pub async fn identify(mut credential: Value) -> Result<Value, String> {
    let token = super::token(&credential)?;
    if super::email(&credential).is_none() {
        let access = token["access_token"].as_str().ok_or("凭据缺少访问令牌")?;
        let identity = client()?
            .get(USERINFO)
            .bearer_auth(access)
            .send()
            .await
            .map_err(|_| "无法访问 Google 账号信息")?
            .error_for_status()
            .map_err(|_| "无法读取账号身份，请在 AGY 内重新登录后导入")?
            .json::<Value>()
            .await
            .map_err(|_| "Google 账号信息格式未知")?;
        credential["id_token_email"] = identity["email"].clone();
        super::email(&credential).ok_or("Google 未返回有效的邮箱")?;
    }
    Ok(credential)
}

async fn exchange(oauth: &OAuthClient, parameters: &[(&str, &str)]) -> Result<Value, String> {
    let mut form = vec![
        ("client_id", oauth.id.trim()),
        ("client_secret", oauth.secret.trim()),
    ];
    form.extend_from_slice(parameters);
    client()?
        .post(TOKEN_URL)
        .header(
            reqwest::header::USER_AGENT,
            "vscode/1.X.X (Antigravity/4.3.0)",
        )
        .form(&form)
        .send()
        .await
        .map_err(|_| "Google OAuth 请求失败，请检查网络")?
        .error_for_status()
        .map_err(|err| {
            format!(
                "Google 拒绝授权请求（{}）",
                err.status().map_or(0, |s| s.as_u16())
            )
        })?
        .json()
        .await
        .map_err(|_| "Google OAuth 响应格式未知".into())
}

async fn from_oauth(response: Value, refresh: Option<&str>, client_id: &str) -> Result<Value, String> {
    let seconds = response["expires_in"]
        .as_i64()
        .unwrap_or_default()
        .clamp(0, 86400);
    let expiry = chrono::Utc::now() + chrono::Duration::seconds(seconds);
    identify(json!({"auth_method": "consumer", "id_token": response["id_token"], "oauth_client_id": client_id, "token": {
        "access_token": response["access_token"], "refresh_token": response["refresh_token"].as_str().or(refresh),
        "expiry": expiry.to_rfc3339(), "expires_in": seconds,
        "token_type": response["token_type"].as_str().unwrap_or("Bearer")
    }})).await
}

pub async fn refresh_token(refresh: &str, saved_id: Option<&str>) -> Result<Value, String> {
    refresh_with_client(&oauth_client(saved_id)?, refresh).await
}

async fn refresh_with_client(oauth: &OAuthClient, refresh: &str) -> Result<Value, String> {
    let response = exchange(
        oauth,
        &[("grant_type", "refresh_token"), ("refresh_token", refresh)],
    )
    .await?;
    from_oauth(response, Some(refresh), &oauth.id).await
}

pub async fn import_token(refresh: &str, expected_email: Option<&str>, client_id: Option<&str>) -> Result<Value, String> {
    let credential = refresh_token(refresh, client_id).await?;
    if expected_email.map(str::trim).filter(|email| !email.is_empty()).is_some_and(|expected| {
        !super::email(&credential).is_some_and(|email| email.eq_ignore_ascii_case(expected))
    }) {
        return Err("Google 返回的账号与导入文件中的邮箱不符".into());
    }
    Ok(credential)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_exchange_requires_a_matching_configured_client() {
        assert_eq!(select_client(None, "custom", "fixture").unwrap().id, "custom");
        assert_eq!(select_client(Some("custom"), "custom", "fixture").unwrap().id, "custom");
        assert!(select_client(Some("previous"), "custom", "fixture").is_err());
        assert!(select_client(None, "", "").is_err());
        assert!(select_client(None, "custom", "").is_err());
    }
}
