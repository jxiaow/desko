use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};
use reqwest::{Client, Url};
use serde_json::{json, Value};
use std::time::Duration;
use uuid::Uuid;

const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USERINFO: &str = "https://www.googleapis.com/oauth2/v2/userinfo";
const SCOPES: &str = concat!(
    "openid https://www.googleapis.com/auth/cloud-platform ",
    "https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/userinfo.profile ",
    "https://www.googleapis.com/auth/cclog https://www.googleapis.com/auth/experimentsandconfigs ",
    "https://www.googleapis.com/auth/aicode"
);

struct OAuthClient {
    id: String,
    secret: String,
}

fn oauth_client() -> Result<OAuthClient, String> {
    const ERROR: &str =
        "请设置 DESKO_AGY_OAUTH_CLIENT_ID 和 DESKO_AGY_OAUTH_CLIENT_SECRET 后重启 Desko";
    let id = std::env::var("DESKO_AGY_OAUTH_CLIENT_ID").map_err(|_| ERROR)?;
    let secret = std::env::var("DESKO_AGY_OAUTH_CLIENT_SECRET").map_err(|_| ERROR)?;
    if id.trim().is_empty() || secret.trim().is_empty() {
        return Err(ERROR.into());
    }
    Ok(OAuthClient { id, secret })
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

async fn from_oauth(response: Value, refresh: Option<&str>) -> Result<Value, String> {
    let seconds = response["expires_in"]
        .as_i64()
        .unwrap_or_default()
        .clamp(0, 86400);
    let expiry = chrono::Utc::now() + chrono::Duration::seconds(seconds);
    identify(json!({"auth_method": "consumer", "id_token": response["id_token"], "token": {
        "access_token": response["access_token"], "refresh_token": response["refresh_token"].as_str().or(refresh),
        "expiry": expiry.to_rfc3339(), "expires_in": seconds,
        "token_type": response["token_type"].as_str().unwrap_or("Bearer")
    }})).await
}

pub async fn import_refresh_token(refresh: &str) -> Result<Value, String> {
    let response = exchange(
        &oauth_client()?,
        &[("grant_type", "refresh_token"), ("refresh_token", refresh)],
    )
    .await?;
    from_oauth(response, Some(refresh)).await
}

fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub async fn login(still_authorized: impl Fn() -> bool + Send + 'static) -> Result<Value, String> {
    let oauth = oauth_client()?;
    let client_id = oauth.id.clone();
    let mut random = [0_u8; 32];
    OsRng.try_fill_bytes(&mut random).map_err(|_| "无法生成 Google OAuth 校验码")?;
    let verifier = URL_SAFE_NO_PAD.encode(random);
    let challenge = pkce_challenge(&verifier);
    let (code, redirect) =
        tauri::async_runtime::spawn_blocking(move || -> Result<(String, String), String> {
            let server =
                tiny_http::Server::http("127.0.0.1:0").map_err(|_| "无法监听本地授权回调")?;
            let port = server
                .server_addr()
                .to_ip()
                .ok_or("无法获取授权回调端口")?
                .port();
            let redirect = format!("http://127.0.0.1:{port}/oauth-callback");
            let state = Uuid::new_v4().to_string();
            let url = Url::parse_with_params(
                "https://accounts.google.com/o/oauth2/v2/auth",
                &[
                    ("client_id", client_id.trim()),
                    ("redirect_uri", &redirect),
                    ("response_type", "code"),
                    ("scope", SCOPES),
                    ("access_type", "offline"),
                    ("prompt", "consent"),
                    ("include_granted_scopes", "true"),
                    ("state", &state),
                    ("code_challenge", &challenge),
                    ("code_challenge_method", "S256"),
                ],
            )
            .map_err(|_| "无法构造 Google 授权地址")?;
            open::that(url.as_str()).map_err(|_| "无法打开默认浏览器")?;
            let deadline = std::time::Instant::now() + Duration::from_secs(180);
            while std::time::Instant::now() < deadline && still_authorized() {
                let Some(request) = server
                    .recv_timeout(Duration::from_millis(300))
                    .map_err(|_| "读取 Google 授权回调失败")?
                else {
                    continue;
                };
                let callback =
                    Url::parse(&format!("http://127.0.0.1:{port}{}", request.url())).ok();
                let response = callback
                    .filter(|url| url.path() == "/oauth-callback")
                    .and_then(|url| {
                        let params: std::collections::HashMap<_, _> =
                            url.query_pairs().into_owned().collect();
                        (params.get("state") == Some(&state)).then_some(params)
                    });
                if let Some(params) = response {
                    let message = if params.contains_key("code") {
                        "授权信息已收到，可以返回 Desko。"
                    } else {
                        "Google 授权未完成，可以返回 Desko。"
                    };
                    let header =
                        tiny_http::Header::from_bytes("Content-Type", "text/plain; charset=utf-8")
                            .unwrap();
                    let _ = request
                        .respond(tiny_http::Response::from_string(message).with_header(header));
                    return params
                        .get("code")
                        .cloned()
                        .map(|code| (code, redirect))
                        .ok_or("Google 授权已取消".into());
                }
                let _ = request.respond(tiny_http::Response::empty(404));
            }
            Err("Google 授权已取消或已超时".into())
        })
        .await
        .map_err(|_| "Google 授权任务中断")??;
    let response = exchange(
        &oauth,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
        ],
    )
    .await?;
    from_oauth(response, None).await
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_matches_rfc_7636_vector() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}
