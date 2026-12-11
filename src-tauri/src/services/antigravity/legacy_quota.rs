// Google quota fallback adapted from Cockpit Tools v1.5.10, CC BY-NC-SA 4.0.
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use std::time::Duration;

const BASE_URL: &str = "https://daily-cloudcode-pa.googleapis.com";
const SUMMARY: &str = "v1internal:retrieveUserQuotaSummary";
const MODELS: &str = "v1internal:fetchAvailableModels";
const USER_AGENT: &str =
    "antigravity/2.25.0 (aidev_client; os_type=windows; arch=amd64; cl=1003475615)";

#[derive(Debug, PartialEq)]
enum Failure {
    Expired,
    Denied(&'static str),
    Unavailable(&'static str),
}

impl Failure {
    fn message(self) -> &'static str {
        match self {
            Self::Expired => "Google 登录已失效，请重新授权账号",
            Self::Denied(message) | Self::Unavailable(message) => message,
        }
    }
}

fn denial(body: &Value) -> Option<Failure> {
    let details = body["error"]["details"].as_array()?;
    details.iter().find_map(|detail| {
        let message = match detail["reason"].as_str()? {
            "VALIDATION_REQUIRED" => "Google 要求验证此账号，请在 AGY 中完成验证",
            "SUBSCRIPTION_REQUIRED" => "此账号需要支持 Antigravity 的订阅",
            "REGION_RESTRICTED" | "LOCATION_NOT_SUPPORTED" => "此账号所在地区不可用",
            _ => return None,
        };
        Some(Failure::Denied(message))
    })
}

async fn google(
    client: &Client,
    base: &str,
    endpoint: &str,
    access: &str,
    project: Option<&str>,
) -> Result<Value, Failure> {
    let payload = project
        .map(|id| json!({"project": id}))
        .unwrap_or_else(|| json!({}));
    let response = client
        .post(format!("{base}/{endpoint}"))
        .bearer_auth(access)
        .json(&payload)
        .send()
        .await
        .map_err(|_| Failure::Unavailable("无法连接 Google 的备用额度接口"))?;
    let status = response.status();
    if status == StatusCode::UNAUTHORIZED {
        return Err(Failure::Expired);
    }
    let body = response
        .json::<Value>()
        .await
        .map_err(|_| Failure::Unavailable("无法读取 Google 备用额度响应"))?;
    if let Some(failure) = denial(&body) {
        return Err(failure);
    }
    if !status.is_success() {
        return Err(Failure::Unavailable("Google 的备用额度接口未返回可用数据"));
    }
    Ok(body)
}

fn summary(body: &Value) -> Vec<Value> {
    body["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|group| {
            let name = group["displayName"]
                .as_str()
                .or_else(|| group["name"].as_str())?;
            let buckets: Vec<_> = group["buckets"]
                .as_array()?
                .iter()
                .filter_map(|bucket| {
                    let remaining = fraction(&bucket["remainingFraction"])?;
                    let id = bucket["bucketId"]
                        .as_str()
                        .filter(|id| !id.trim().is_empty())?;
                    if bucket["disabled"] == true {
                        return None;
                    }
                    Some(
                        json!({"id": id, "name": bucket["displayName"], "window": bucket["window"],
                "remaining": remaining, "resetTime": bucket["resetTime"]}),
                    )
                })
                .collect();
            (!buckets.is_empty()).then(|| json!({"name": name, "buckets": buckets}))
        })
        .collect()
}

fn fraction(value: &Value) -> Option<f64> {
    value.as_f64().filter(|value| (0.0..=1.0).contains(value))
}

fn models(body: &Value) -> Vec<Value> {
    let buckets: Vec<_> = body["models"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(id, model)| {
            if !id.contains("gemini") && !id.contains("claude") {
                return None;
            }
            let remaining = fraction(&model["quotaInfo"]["remainingFraction"])?;
            let name = model["displayName"]
                .as_str()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(id);
            Some(json!({"id": id, "name": name, "remaining": remaining,
            "resetTime": model["quotaInfo"]["resetTime"]}))
        })
        .collect();
    if buckets.is_empty() {
        Vec::new()
    } else {
        vec![json!({"name": "模型额度", "buckets": buckets})]
    }
}

async fn query(client: &Client, base: &str, credential: &Value) -> Result<Value, Failure> {
    let token = super::token(credential).map_err(|_| Failure::Expired)?;
    let access = token["access_token"].as_str().ok_or(Failure::Expired)?;
    let project = token["project_id"]
        .as_str()
        .map(str::trim)
        .filter(|id| !id.is_empty() && *id != "aicode-consumers");
    // The summary can return window quotas without a model-list request. If
    // it is unavailable, preserve real model quotas without assigning windows.
    let groups = match google(client, base, SUMMARY, access, project).await {
        Ok(body) => summary(&body),
        Err(error @ (Failure::Expired | Failure::Denied(_))) => return Err(error),
        Err(Failure::Unavailable(_)) => Vec::new(),
    };
    let groups = if groups.is_empty() {
        models(&google(client, base, MODELS, access, project).await?)
    } else {
        groups
    };
    if groups.is_empty() {
        return Err(Failure::Unavailable(
            "Google 的备用额度接口没有返回可显示的额度",
        ));
    }
    Ok(
        json!({"source": "google", "groups": groups, "updatedAt": chrono::Utc::now().timestamp_millis()}),
    )
}

pub async fn refresh(email: &str, credential: &Value) -> Result<(Value, Option<Value>), String> {
    let client = Client::builder()
        .user_agent(USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| "无法初始化 Google 备用额度请求")?;
    match query(&client, BASE_URL, credential).await {
        Ok(quota) => Ok((quota, None)),
        Err(Failure::Expired) => {
            let refresh = credential["token"]["refresh_token"]
                .as_str()
                .ok_or("AGY 登录已失效，请重新授权账号")?;
            let mut renewed =
                super::oauth::refresh_token(refresh, credential["oauth_client_id"].as_str()).await?;
            if super::email(&renewed).as_deref() != Some(email) {
                return Err("Google 返回的账号与所选账号不符".into());
            }
            if let Some(project) = credential["token"]["project_id"].as_str() {
                renewed["token"]["project_id"] = json!(project);
            }
            let quota = query(&client, BASE_URL, &renewed)
                .await
                .map_err(Failure::message)?;
            Ok((quota, Some(renewed)))
        }
        Err(error) => Err(error.message().into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn response(rows: Vec<(&'static str, u16, Value)>) -> Result<Value, Failure> {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr());
        let worker = tauri::async_runtime::spawn_blocking(move || {
            for (endpoint, status, payload) in rows {
                let request = server
                    .recv_timeout(Duration::from_secs(3))
                    .unwrap()
                    .unwrap();
                assert_eq!(request.url(), format!("/{endpoint}"));
                assert!(request.headers().iter().any(|header| {
                    header.field.equiv("Authorization")
                        && header.value.as_str() == "Bearer test-access"
                }));
                request
                    .respond(
                        tiny_http::Response::from_string(payload.to_string())
                            .with_status_code(status),
                    )
                    .unwrap();
            }
        });
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let result = query(
            &client,
            &base,
            &json!({"token": {
                "access_token": "test-access", "refresh_token": "test-refresh"
            }}),
        )
        .await;
        worker.await.unwrap();
        result
    }

    #[tokio::test]
    async fn antigravity_legacy_quota_reads_groups_and_preserves_explicit_zero() {
        let quota = response(vec![(
            SUMMARY,
            200,
            json!({"groups":[{"displayName":"Gemini","buckets":[
                {"bucketId":"gemini-5h","remainingFraction":0,"window":"5h"},
                {"bucketId":"unknown","window":"weekly"}
            ]}]}),
        )])
        .await
        .unwrap();
        assert_eq!(quota["source"], "google");
        let buckets = quota["groups"][0]["buckets"].as_array().unwrap();
        assert_eq!(buckets.len(), 1);
        assert_eq!(buckets[0]["remaining"].as_f64(), Some(0.0));
        assert_eq!(buckets[0]["window"], "5h");
    }

    #[tokio::test]
    async fn antigravity_legacy_quota_only_labels_known_windows() {
        let quota = response(vec![
            (SUMMARY, 503, json!({})),
            (
                MODELS,
                200,
                json!({"models": {
                    "gemini-test": {"quotaInfo": {"remainingFraction": 0.75}},
                    "claude-invalid": {"quotaInfo": {"remainingFraction": 2}},
                    "claude-unknown": {"quotaInfo": {}}
                }}),
            ),
        ])
        .await
        .unwrap();
        let buckets = quota["groups"][0]["buckets"].as_array().unwrap();
        assert_eq!(buckets.len(), 1);
        assert_eq!(buckets[0]["remaining"].as_f64(), Some(0.75));
        assert!(buckets[0]["window"].is_null());
    }

    #[tokio::test]
    async fn antigravity_legacy_quota_reports_google_verification() {
        let result = response(vec![(
            SUMMARY,
            403,
            json!({"error": {"details": [
                {"reason": "VALIDATION_REQUIRED"}
            ]}}),
        )])
        .await;
        assert!(matches!(result, Err(Failure::Denied(_))));
    }
}
