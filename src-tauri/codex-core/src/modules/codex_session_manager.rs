// Codex 会话列表、token 统计与回收站：desko 切片。
// 读侧使用 desko 的默认目录和 WSL 来源。回收站操作只处理默认目录，
// 并通过本地索引回写同步官方会话目录。
// 导入导出簇（zip）不落地。详见 docs/design/codex/07-session-list-port.md §4 与 08 §7。
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

use crate::modules;

#[path = "codex_usage_cache.rs"]
mod usage_cache;
#[path = "codex_usage_pricing.rs"]
mod usage_pricing;

const DEFAULT_INSTANCE_ID: &str = "__default__";

const DEFAULT_INSTANCE_NAME: &str = "默认实例";

const SESSION_INDEX_FILE: &str = "session_index.jsonl";

const SESSION_DIRS: [&str; 2] = ["sessions", "archived_sessions"];

// 留底目录住在 desko 自己的数据目录，不在 ~/.codex 里；名字带 desko 前缀，不与上游 cockpit-tools 的废纸篓混读。
const SESSION_TRASH_ROOT_DIR: &str = "desko-codex-session-trash";

const SESSION_INDEX_ACTIVITY_DRIFT_SECONDS: i64 = 3_600;

const ROLLOUT_ACTIVITY_READ_CHUNK_BYTES: usize = 64 * 1024;

const ROLLOUT_ACTIVITY_MAX_SCAN_BYTES: u64 = 4 * 1024 * 1024;

const CONTENT_SEARCH_READ_CHUNK_BYTES: usize = 64 * 1024;

const SESSION_PREVIEW_SIZE: usize = 80;

// 用量图要顺序读满整份 rollout（真机 73 份合计 965 MB），缓冲给到 256 KB 而不是别处的 64 KB。
const USAGE_READ_CHUNK_BYTES: usize = 256 * 1024;

/// `turn_context` 之前就来了一条快照时没有模型名；这一档不进模型表，只进总量。
const UNKNOWN_MODEL_INDEX: usize = usize::MAX;

const UNKNOWN_MODEL_LABEL: &str = "未标注模型";


static SESSION_TRASH_MUTATION_LOCK: Mutex<()> = Mutex::new(());

static USAGE_SCAN_CACHE: LazyLock<Mutex<HashMap<PathBuf, Arc<UsageFileEntry>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const ROLLOUT_DETAILS_CACHE_LIMIT: usize = 16_384;
static ROLLOUT_DETAILS_CACHE: LazyLock<Mutex<HashMap<PathBuf, Arc<RolloutDetails>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct SessionReadScope {
    home: PathBuf,
    auto_wsl: bool,
    wsl_dirs: Vec<String>,
}

impl SessionReadScope {
    fn current() -> Self {
        let config = modules::config::get_user_config();
        Self {
            home: modules::codex_account::get_codex_home(),
            auto_wsl: config.codex_usage_auto_wsl,
            wsl_dirs: config.codex_usage_extra_dirs,
        }
    }
}

#[derive(Debug)]
struct RolloutDetails {
    len: u64,
    modified_at: Option<SystemTime>,
    id: Option<String>,
    cwd: Option<String>,
    activity: OnceLock<Option<i64>>,
    fallback_title: OnceLock<Option<String>>,
    // 每个文件仅保留最近一次正文命中，随长度或修改时间变化自动失效。
    content_match: Mutex<Option<(Arc<str>, bool)>>,
}


#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexSessionLocation {
    pub instance_id: String,
    pub instance_name: String,
    pub environment: String,
    pub running: bool,
    pub wsl: bool,
}


#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexSessionRecord {
    pub session_id: String,
    pub title: String,
    pub cwd: String,
    /// 官方客户端项目名；前端分组标题优先使用它，缺失时回退到目录名。
    pub project_name: Option<String>,
    pub updated_at: Option<i64>,
    pub location_count: usize,
    pub locations: Vec<CodexSessionLocation>,
    /// conversation | external | subagent — vertical slice of #1510
    #[serde(default = "default_session_kind")]
    pub session_kind: String,
}


fn default_session_kind() -> String {
    "conversation".to_string()
}


/// Classify session for UI filters (conversation / external / subagent).
/// Empty title defaults to conversation so the default conversation filter
/// does not hide real chats that have not received a title yet.
pub fn classify_session_kind(title: &str, cwd: &str) -> String {
    let title_l = title.trim().to_ascii_lowercase();
    let cwd_l = cwd.trim().to_ascii_lowercase();
    if title_l.contains("subagent")
        || title_l.contains("sub-agent")
        || title_l.contains("agent run")
        || cwd_l.contains("/subagent")
        || cwd_l.contains("\\subagent")
        || cwd_l.contains("subagent/")
        || cwd_l.contains("subagent\\")
    {
        return "subagent".to_string();
    }
    if title_l.contains("external")
        || title_l.contains("imported")
        || title_l.contains("cli run")
        || cwd_l.contains("imported")
        || cwd_l.contains("/external")
        || cwd_l.contains("\\external")
    {
        return "external".to_string();
    }
    "conversation".to_string()
}


#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexSessionTokenStats {
    pub session_id: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    /// 官方把每轮重发的上下文全记进 input_tokens，缓存命中通常占九成以上；
    /// 不单独给这一位，界面读出来的数就对不上账单。
    pub cached_input_tokens: u64,
    pub cache_write_input_tokens: u64,
    pub reasoning_output_tokens: u64,
    pub request_count: u64,
    /// 按模型标准 API 单价估算；任一请求的模型未定价时为 None。
    pub estimated_cost_usd: Option<f64>,
}


/// rollout 里 `event_msg/token_count` 的累计或本次用量六项。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct RolloutTokenUsage {
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub cache_write_input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_output_tokens: u64,
    pub total_tokens: u64,
}


#[derive(Debug, Clone, Default)]
pub struct CodexSessionSearchFilter {
    pub title_query: Option<String>,
    pub content_query: Option<String>,
}


#[derive(Debug, Clone)]
struct CodexSyncInstance {
    id: String,
    name: String,
    data_dir: PathBuf,
    last_pid: Option<u32>,
}


#[derive(Debug, Clone)]
struct ThreadSnapshot {
    id: String,
    title: String,
    cwd: String,
    /// 官方客户端可重命名的项目名（工作目录所属项目），缺失时由前端回退到目录名。
    project_name: Option<String>,
    fallback_title: Option<String>,
    updated_at: Option<i64>,
    rollout_path: PathBuf,
    details: Option<Arc<RolloutDetails>>,
    session_index_entry: JsonValue,
    source_root: PathBuf,
}


struct RolloutFile {
    path: PathBuf,
    len: u64,
    modified_at: Option<SystemTime>,
}


fn u64_at(obj: &JsonValue, key: &str) -> u64 {
    obj.get(key).and_then(|value| value.as_u64()).unwrap_or(0)
}


pub type SessionPreview<'a> = &'a mut dyn FnMut(Vec<CodexSessionRecord>);

pub fn list_sessions_across_instances(
    title_query: Option<String>,
    content_query: Option<String>,
) -> Result<Vec<CodexSessionRecord>, String> {
    list_sessions_with_preview(title_query, content_query, None)
}

pub fn list_sessions_with_preview(
    title_query: Option<String>,
    content_query: Option<String>,
    on_preview: Option<SessionPreview<'_>>,
) -> Result<Vec<CodexSessionRecord>, String> {
    list_sessions_from_scope(&SessionReadScope::current(), title_query, content_query, on_preview)
}

fn list_sessions_from_scope(
    scope: &SessionReadScope,
    title_query: Option<String>,
    content_query: Option<String>,
    on_preview: Option<SessionPreview<'_>>,
) -> Result<Vec<CodexSessionRecord>, String> {
    let filter = CodexSessionSearchFilter {
        title_query: normalize_search_query(title_query),
        content_query: normalize_content_search_query(content_query),
    };
    let process_entries = modules::process::collect_codex_process_entries();
    let mut session_map = HashMap::<String, CodexSessionRecord>::new();
    let has_search_filter = filter.title_query.is_some() || filter.content_query.is_some();
    let mut matched_session_ids = HashSet::<String>::new();
    let mut preview = on_preview.filter(|_| !has_search_filter);
    let matcher = filter.content_query.as_deref().map(ContentMatcher::new);

    // 先读取默认目录，WSL 唤起、发现及慢速共享目录不会阻塞已有本机会话的预览。
    for instance in read_instances(scope) {
        let location = CodexSessionLocation {
            instance_id: instance.id.clone(),
            instance_name: instance.name.clone(),
            environment: modules::codex_session_wsl::usage_environment(&instance.data_dir),
            running: is_instance_running(&instance, &process_entries),
            wsl: modules::codex_session_wsl::is_wsl_path(&instance.data_dir),
        };
        let preview_requested = preview.is_some();
        let mut publish = |batch: &[ThreadSnapshot]| {
            if let Some(send) = preview.take() {
                let mut recent = HashMap::new();
                for snapshot in batch {
                    merge_session(&mut recent, snapshot, &location);
                }
                send(sorted_sessions(recent.into_values().collect()));
            }
        };
        let snapshots = reading_optional_instance(&instance, load_session_snapshots(
            &instance, true, preview_requested.then_some(&mut publish),
        ))?;

        if has_search_filter {
            let check = |snapshot: &ThreadSnapshot| {
                if matched_session_ids.contains(&snapshot.id) {
                    Ok(true)
                } else {
                    matches_session_search_filter(snapshot, &filter, matcher.as_ref())
                }
            };
            let matches = if matcher.is_some() {
                map_rollout_files(&snapshots, check)?
            } else {
                snapshots.iter().map(check).collect()
            };
            for (snapshot, result) in snapshots.iter().zip(matches) {
                if !matched_session_ids.contains(&snapshot.id) && reading_optional_instance(&instance, result)? {
                    matched_session_ids.insert(snapshot.id.clone());
                }
            }
        }
        for snapshot in &snapshots {
            merge_session(&mut session_map, snapshot, &location);
        }
    }

    Ok(sorted_sessions(session_map.into_values()
        .filter(|session| !has_search_filter || matched_session_ids.contains(&session.session_id))
        .collect()))
}

fn merge_session(
    session_map: &mut HashMap<String, CodexSessionRecord>,
    snapshot: &ThreadSnapshot,
    location: &CodexSessionLocation,
) {
    let session_kind = classify_session_kind(&snapshot.title, &snapshot.cwd);
    let title = snapshot.fallback_title.as_ref().unwrap_or(&snapshot.title);
    let entry =
        session_map
            .entry(snapshot.id.clone())
            .or_insert_with(|| CodexSessionRecord {
                session_id: snapshot.id.clone(),
                title: title.clone(),
                cwd: snapshot.cwd.clone(),
                project_name: snapshot.project_name.clone(),
                updated_at: snapshot.updated_at,
                location_count: 0,
                locations: Vec::new(),
                session_kind,
            });

    if entry.updated_at.is_none() {
        entry.updated_at = snapshot.updated_at;
    }
    if (entry.title.trim().is_empty() || entry.title == entry.session_id)
        && title != &snapshot.id
    {
        entry.title = title.clone();
    }
    if entry.cwd.trim().is_empty() {
        entry.cwd = snapshot.cwd.clone();
    }
    if entry.project_name.is_none() {
        entry.project_name = snapshot.project_name.clone();
    }

    entry.locations.push(location.clone());
    entry.location_count = entry.locations.len();
}

fn sorted_sessions(mut sessions: Vec<CodexSessionRecord>) -> Vec<CodexSessionRecord> {
    sessions.sort_by(|left, right| {
        right
            .updated_at
            .unwrap_or_default()
            .cmp(&left.updated_at.unwrap_or_default())
            .then_with(|| left.cwd.cmp(&right.cwd))
            .then_with(|| left.title.cmp(&right.title))
            .then_with(|| left.session_id.cmp(&right.session_id))
    });
    sessions
}


fn normalize_search_query(value: Option<String>) -> Option<String> {
    value
        .map(|item| item.trim().to_lowercase())
        .filter(|item| !item.is_empty())
}


fn normalize_content_search_query(value: Option<String>) -> Option<String> {
    value
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
}


fn matches_session_search_filter(
    snapshot: &ThreadSnapshot,
    filter: &CodexSessionSearchFilter,
    matcher: Option<&ContentMatcher>,
) -> Result<bool, String> {
    if let Some(query) = filter.title_query.as_deref() {
        let title = snapshot.fallback_title.as_ref().unwrap_or(&snapshot.title);
        if !text_contains_query(title, query) && !text_contains_query(&snapshot.id, query) {
            return Ok(false);
        }
    }

    let Some(matcher) = matcher else { return Ok(true) };
    if let Some(details) = snapshot.details.as_ref() {
        let cached = details.content_match.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((query, matched)) = cached.as_ref() {
            if query == &matcher.query {
                return Ok(*matched);
            }
        }
    }
    let matched = matcher.search(&snapshot.rollout_path)?;
    if let Some(details) = snapshot.details.as_ref() {
        let mut cached = details.content_match.lock().unwrap_or_else(|e| e.into_inner());
        *cached = Some((matcher.query.clone(), matched));
    }
    Ok(matched)
}


fn text_contains_query(value: &str, query: &str) -> bool {
    value.to_lowercase().contains(query)
}

struct ContentMatcher {
    query: Arc<str>,
    pattern: Option<regex::bytes::Regex>,
}

impl ContentMatcher {
    fn new(query: &str) -> Self {
        // 正文按原始字节匹配。仅纯 ASCII 关键词忽略大小写，不把用户输入解释成正则。
        let pattern = regex::bytes::RegexBuilder::new(&regex::escape(query))
            .unicode(!query.is_ascii())
            .case_insensitive(query.is_ascii())
            .build().ok();
        Self { query: Arc::from(query), pattern }
    }

    fn search(&self, path: &Path) -> Result<bool, String> {
        let mut file = File::open(path)
            .map_err(|error| format!("打开 rollout 文件失败 ({}): {}", path.display(), error))?;
        let query = self.query.as_bytes();
        if query.is_empty() { return Ok(true) }
        // 每轮只搬运可能跨块的尾部。过长关键词超出正则编译限制时仍保留字节搜索。
        let mut chunk = vec![0u8; CONTENT_SEARCH_READ_CHUNK_BYTES + query.len() - 1];
        let mut carried = 0;
        loop {
            let n = file.read(&mut chunk[carried..carried + CONTENT_SEARCH_READ_CHUNK_BYTES])
                .map_err(|error| format!("读取 rollout 文件失败 ({}): {}", path.display(), error))?;
            if n == 0 { return Ok(false) }
            let data = &chunk[..carried + n];
            let matched = match &self.pattern {
                Some(pattern) => pattern.is_match(data),
                None => raw_bytes_contains_normalized_query(data, query, query.is_ascii()),
            };
            if matched { return Ok(true) }
            let end = data.len();
            carried = end.min(query.len() - 1);
            chunk.copy_within(end - carried..end, 0);
        }
    }
}


fn raw_bytes_contains_normalized_query(
    value: &[u8],
    query: &[u8],
    ascii_case_insensitive: bool,
) -> bool {
    if query.is_empty() {
        return true;
    }
    if ascii_case_insensitive {
        return ascii_case_insensitive_contains(value, query);
    }
    value.windows(query.len()).any(|window| window == query)
}


fn ascii_case_insensitive_contains(value: &[u8], query: &[u8]) -> bool {
    if query.is_empty() {
        return true;
    }
    if query.len() > value.len() {
        return false;
    }

    value.windows(query.len()).any(|window| {
        window
            .iter()
            .zip(query.iter())
            .all(|(left, right)| left.eq_ignore_ascii_case(right))
    })
}


pub fn get_session_token_stats_across_instances(
    session_ids: Vec<String>,
) -> Result<Vec<CodexSessionTokenStats>, String> {
    session_token_stats_in_scope(&SessionReadScope::current(), session_ids)
}

fn session_token_stats_in_scope(
    scope: &SessionReadScope,
    session_ids: Vec<String>,
) -> Result<Vec<CodexSessionTokenStats>, String> {
    let requested_ids = session_ids
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect::<HashSet<_>>();
    if requested_ids.is_empty() {
        return Ok(Vec::new());
    }

    let instances = collect_read_instances(scope)?;
    let pricing = usage_pricing::snapshot();
    let mut stats_by_session_id = HashMap::<String, CodexSessionTokenStats>::new();
    let mut seen_events = HashMap::new();
    let mut missing_price = false;

    for instance in &instances {
        let paths = reading_optional_instance(
            instance,
            usage_rollout_entries(std::slice::from_ref(&instance.data_dir)),
        )?;
        let entries = map_rollout_files(&paths, |file| -> Result<_, String> {
            let details = cached_rollout_details(file, None)?;
            let Some(id) = details.id.as_ref().filter(|id| requested_ids.contains(*id)) else {
                return Ok(None);
            };
            let entry = load_usage_events_with_metadata(&file.path, file.len, file.modified_at)?;
            Ok((entry.session_id.as_ref() == Some(id)).then(|| (id.clone(), entry)))
        })?;
        for entry in entries {
            let Some((id, entry)) = reading_optional_instance(instance, entry)? else {
                continue;
            };
            let entry = unique_usage_events(entry, &mut seen_events);
            if entry.events.is_empty() {
                continue;
            }
            missing_price |= entry.models.iter().any(|model| !pricing.contains_key(model));
            // 同一会话的分页文件全部累加，与用量页共享增量，排除续接历史。
            let stats = stats_by_session_id.entry(id.clone()).or_insert_with(|| {
                CodexSessionTokenStats {
                    session_id: id.clone(),
                    estimated_cost_usd: Some(0.0),
                    ..CodexSessionTokenStats::default()
                }
            });
            for event in &entry.events {
                stats.input_tokens += event.usage.input_tokens;
                stats.cached_input_tokens += event.usage.cached_input_tokens;
                stats.cache_write_input_tokens += event.usage.cache_write_input_tokens;
                stats.output_tokens += event.usage.output_tokens;
                stats.reasoning_output_tokens += event.usage.reasoning_output_tokens;
                stats.total_tokens += event.usage.total_tokens;
                stats.estimated_cost_usd = stats.estimated_cost_usd
                    .zip(entry.models.get(event.model_index)
                        .and_then(|model| estimate_usage_cost(model, event.usage, &pricing)))
                    .map(|(total, cost)| total + cost);
            }
            stats.request_count += entry.events.len() as u64;
        }
    }

    if missing_price { usage_pricing::request_refresh(true); }
    let mut stats = stats_by_session_id.into_values().collect::<Vec<_>>();
    stats.sort_by(|left, right| left.session_id.cmp(&right.session_id));
    Ok(stats)
}


/// 「用量」图的一桶：本地日、小时（key 为 Unix 秒）或模型。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexUsageBucket {
    pub key: String,
    pub label: String,
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub request_count: u64,
    pub estimated_cost_usd: Option<f64>,
}


#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexUsageTotals {
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub cache_write_input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_output_tokens: u64,
    pub total_tokens: u64,
    pub request_count: u64,
    pub session_count: u64,
    pub file_count: u64,
    pub estimated_cost_usd: Option<f64>,
}

impl Default for CodexUsageTotals {
    fn default() -> Self {
        Self {
            input_tokens: 0,
            cached_input_tokens: 0,
            cache_write_input_tokens: 0,
            output_tokens: 0,
            reasoning_output_tokens: 0,
            total_tokens: 0,
            request_count: 0,
            session_count: 0,
            file_count: 0,
            estimated_cost_usd: Some(0.0),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexSessionUsageReport {
    pub totals: CodexUsageTotals,
    pub by_day: Vec<CodexUsageBucket>,
    pub by_hour: Vec<CodexUsageBucket>,
    pub by_model: Vec<CodexUsageBucket>,
    pub model_sessions: HashMap<String, Vec<CodexUsageSession>>,
    pub from_timestamp: Option<i64>,
    pub to_timestamp: Option<i64>,
    pub scan_millis: u64,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub windows: HashMap<String, CodexSessionUsageReport>,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub by_environment: HashMap<String, CodexSessionUsageReport>,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub by_directory: HashMap<String, CodexSessionUsageReport>,
}

/// 当前窗口内、单个模型在某条会话中的增量；key 为会话 ID，label 为会话标题。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexUsageSession {
    #[serde(flatten)]
    pub usage: CodexUsageBucket,
    pub cwd: String,
    pub last_used_at: i64,
    pub wsl: bool,
}

/// 一条 `token_count` 快照差出来的本轮用量；模型存下标，免得每份缓存都复制一遍字符串
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct UsageEvent {
    cumulative: RolloutTokenUsage,
    timestamp: i64,
    usage: RolloutTokenUsage,
    model_index: usize,
}


#[derive(Debug, Clone, Serialize, Deserialize)]
struct UsageFileEntry {
    file_len: u64,
    modified_at: Option<SystemTime>,
    session_id: Option<String>,
    cwd: String,
    models: Vec<String>,
    events: Vec<UsageEvent>,
}


/// 完整事件序列相同的复制文件只统计一次。不同分段仍保留，不能按时间戳
/// 随意删掉差分不同的快照，否则来源路径排序会改变总量。
fn unique_usage_events(
    entry: Arc<UsageFileEntry>,
    seen: &mut HashMap<String, Vec<Arc<UsageFileEntry>>>,
) -> Arc<UsageFileEntry> {
    let Some(id) = entry.session_id.as_ref() else { return entry; };
    let files = seen.entry(id.clone()).or_default();
    let duplicate = files.iter().any(|prior| {
        prior.events.len() == entry.events.len() && prior.events.iter().zip(&entry.events).all(|(a, b)| {
            a.timestamp == b.timestamp && a.cumulative == b.cumulative && a.usage == b.usage
                && prior.models.get(a.model_index) == entry.models.get(b.model_index)
        })
    });
    if duplicate {
        let mut filtered = (*entry).clone();
        filtered.events.clear();
        return Arc::new(filtered);
    }
    files.push(Arc::clone(&entry));
    entry
}

/// 额外目录只参与用量扫描，不改变账号凭据、会话管理与回收站的目录。
pub fn normalize_usage_extra_dirs(dirs: Vec<String>) -> Result<Vec<String>, String> {
    let mut normalized = Vec::new();
    for dir in dirs {
        let dir = dir.trim();
        if dir.is_empty() {
            continue;
        }
        if !Path::new(dir).is_absolute() {
            return Err(format!("请填写 Desko 所在系统可访问的绝对路径: {}", dir));
        }
        if !normalized.iter().any(|existing| existing == dir) {
            normalized.push(dir.to_string());
        }
    }
    Ok(normalized)
}

/// 现扫现算；默认 CODEX_HOME 与手动配置的额外目录合并后按路径去重。
fn usage_rollout_files(config: &modules::config::UserConfig) -> Result<Vec<PathBuf>, String> {
    let mut data_dirs = vec![modules::codex_account::get_codex_home()];
    for dir in &config.codex_usage_extra_dirs {
        let path = PathBuf::from(dir);
        let metadata = fs::metadata(&path)
            .map_err(|error| format!("无法访问额外统计目录 ({}): {}", path.display(), error))?;
        if !metadata.is_dir() {
            return Err(format!("额外统计路径不是目录: {}", path.display()));
        }
        data_dirs.push(path);
    }
    let mut files = usage_rollout_files_in_dirs(&data_dirs)?;
    if config.codex_usage_auto_wsl {
        for dir in modules::codex_session_wsl::discover_usage_dirs() {
            match usage_rollout_files_in_dirs(std::slice::from_ref(&dir)) {
                Ok(discovered) => files.extend(discovered),
                Err(error) => modules::logger::log_warn(&format!("跳过无法读取的 WSL 用量目录: {}", error)),
            }
        }
    }
    let mut seen = HashSet::new();
    files.retain(|path| seen.insert(modules::codex_session_wsl::path_key(path)));
    files.sort();
    Ok(files)
}

fn usage_rollout_files_in_dirs(data_dirs: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    Ok(usage_rollout_entries(data_dirs)?.into_iter().map(|file| file.path).collect())
}

fn usage_rollout_entries(data_dirs: &[PathBuf]) -> Result<Vec<RolloutFile>, String> {
    let mut files = Vec::new();
    let mut seen_roots = HashSet::new();
    let mut seen_files = HashSet::new();
    for data_dir in data_dirs {
        for dir_name in SESSION_DIRS {
            let root = data_dir.join(dir_name);
            let canonical_root = match fs::canonicalize(&root) {
                Ok(root) => root,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("无法访问统计目录 ({}): {}", root.display(), error)),
            };
            if !seen_roots.insert(modules::codex_session_wsl::path_key(&canonical_root)) {
                continue;
            }
            // 根目录只规范化一次。遍历不跟随符号链接，子路径已经位于真实根下，
            // 无需为每份日志再次跨 WSL 查询 canonicalize。
            for file in list_rollout_files(&canonical_root)? {
                if seen_files.insert(modules::codex_session_wsl::path_key(&file.path)) {
                    files.push(file);
                }
            }
        }
    }
    files.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}


fn load_usage_events(rollout_path: &Path) -> Result<Arc<UsageFileEntry>, String> {
    let metadata = fs::metadata(rollout_path)
        .map_err(|error| format!("读取会话文件信息失败 ({}): {}", rollout_path.display(), error))?;
    load_usage_events_with_metadata(rollout_path, metadata.len(), metadata.modified().ok())
}

fn load_usage_events_with_metadata(
    rollout_path: &Path, file_len: u64, modified_at: Option<SystemTime>,
) -> Result<Arc<UsageFileEntry>, String> {
    {
        let cache = USAGE_SCAN_CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(entry) = cache.get(rollout_path) {
            if entry.file_len == file_len && modified_at.is_some() && entry.modified_at == modified_at {
                return Ok(Arc::clone(entry));
            }
        }
    }
    // 磁盘与网络文件读取不持有全局缓存锁。
    let entry = if let Some(entry) = usage_cache::read(rollout_path, file_len, modified_at) {
        Arc::new(entry)
    } else {
        let entry = scan_usage_events(rollout_path, file_len, modified_at)?;
        usage_cache::write(rollout_path, &entry);
        Arc::new(entry)
    };
    USAGE_SCAN_CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(rollout_path.to_path_buf(), Arc::clone(&entry));
    Ok(entry)
}

/// 最多四个读取线程；输出仍按路径原序排列，聚合与副本去重不受完成顺序影响。
fn load_usage_entries(paths: &[PathBuf]) -> Result<Vec<Arc<UsageFileEntry>>, String> {
    map_rollout_files(paths, |path| load_usage_events(path))?.into_iter().collect()
}

/// Bound concurrent I/O and preserve the original path order for deduplication and ties.
fn map_rollout_files<P: Sync, T: Send>(
    paths: &[P],
    read: impl Fn(&P) -> T + Sync,
) -> Result<Vec<T>, String> {
    map_rollout_files_with_limit(paths, 4, read)
}

fn map_rollout_files_with_limit<P: Sync, T: Send>(
    paths: &[P],
    limit: usize,
    read: impl Fn(&P) -> T + Sync,
) -> Result<Vec<T>, String> {
    let workers = std::thread::available_parallelism().map_or(1, usize::from).min(limit).min(paths.len());
    if workers <= 1 {
        return Ok(paths.iter().map(|path| read(path)).collect());
    }
    std::thread::scope(|scope| {
        let read = &read;
        let handles: Vec<_> = (0..workers).map(|worker| {
            scope.spawn(move || paths.iter().enumerate().skip(worker).step_by(workers)
                .map(|(index, path)| (index, read(path))).collect::<Vec<_>>())
        }).collect();
        let mut results = Vec::with_capacity(paths.len());
        let mut panicked = false;
        for handle in handles {
            match handle.join() {
                Ok(rows) => results.extend(rows),
                Err(_) => panicked = true,
            }
        }
        if panicked {
            return Err("读取会话文件后台任务失败".to_string());
        }
        results.sort_unstable_by_key(|(index, _)| *index);
        Ok(results.into_iter().map(|(_, result)| result).collect())
    })
}

/// 顺序读满整份 rollout：模型跟着 `session_meta`/`turn_context` 走，
/// 首条优先取本次用量以排除续接历史，其余累计快照与上一条相减。
fn scan_usage_events(
    rollout_path: &Path,
    file_len: u64,
    modified_at: Option<SystemTime>,
) -> Result<UsageFileEntry, String> {
    let file = File::open(rollout_path)
        .map_err(|error| format!("打开会话文件失败 ({}): {}", rollout_path.display(), error))?;
    let mut reader = BufReader::with_capacity(USAGE_READ_CHUNK_BYTES, file.take(file_len));

    let mut models: Vec<String> = Vec::new();
    let mut session_id = None;
    let mut cwd = String::new();
    let mut model_indexes = HashMap::<String, usize>::new();
    let mut current_model: Option<usize> = None;
    let mut previous: Option<RolloutTokenUsage> = None;
    let mut events: Vec<UsageEvent> = Vec::new();

    // 复用大行缓冲：工具输出可能每行数 MB，避免每行重新分配。
    let mut line = String::new();
    let mut line_number = 0;
    loop {
        line.clear();
        line_number += 1;
        if reader.read_line(&mut line).map_err(|error| {
            format!("读取会话文件失败 ({} 第 {} 行): {}", rollout_path.display(), line_number, error)
        })? == 0 {
            break;
        }
        if line.is_empty() {
            continue;
        }
        // 一份 rollout 几百 MB，逐行都过 JSON 会白读三遍全文；先按子串筛掉九成行。
        if !line.contains("\"token_count\"")
            && !line.contains("\"session_meta\"")
            && !line.contains("\"turn_context\"")
        {
            continue;
        }

        let Ok(parsed) = serde_json::from_str::<JsonValue>(line.trim()) else {
            continue;
        };
        match parsed.get("type").and_then(JsonValue::as_str) {
            Some("session_meta") | Some("turn_context") => {
                if parsed.get("type").and_then(JsonValue::as_str) == Some("session_meta") && session_id.is_none() {
                    session_id = session_meta_id(&parsed);
                    cwd = session_meta_cwd(&parsed).unwrap_or_default();
                }
                if let Some(model) = parsed
                    .get("payload")
                    .and_then(|payload| payload.get("model"))
                    .and_then(JsonValue::as_str)
                {
                    current_model = Some(intern_model(
                        &normalize_usage_model(model), &mut models, &mut model_indexes,
                    ));
                }
            }
            Some("event_msg") => {
                let payload = parsed.get("payload");
                if payload.and_then(|value| value.get("type")).and_then(JsonValue::as_str)
                    != Some("token_count")
                {
                    continue;
                }
                // info 为 null 的快照只带额度，不带用量；跳过但保留 previous。
                let Some(info) = payload
                    .and_then(|value| value.get("info"))
                    .filter(|info| !info.is_null())
                else {
                    continue;
                };
                let Some(usage) = info.get("total_token_usage")
                    .filter(|usage| usage.get("total_tokens").and_then(JsonValue::as_u64).is_some()) else {
                    continue;
                };
                if let Some(model) = info
                    .get("model")
                    .or_else(|| info.get("model_name"))
                    .or_else(|| payload.and_then(|value| value.get("model")))
                    .and_then(JsonValue::as_str)
                {
                    current_model = Some(intern_model(
                        &normalize_usage_model(model), &mut models, &mut model_indexes,
                    ));
                }
                let Some(timestamp) = parse_rollout_line_timestamp_seconds(&parsed) else {
                    continue;
                };
                let cumulative = parse_rollout_usage(usage);
                let delta = if previous.is_none() || previous.is_some_and(|p| cumulative.total_tokens < p.total_tokens) {
                    // IDE 续接的文件会沿用历史累计，首条累计不是这次请求的用量。
                    // 后续仍以累计做差，重复快照不会重复计费；旧格式缺 last 时兼容原口径。
                    info.get("last_token_usage")
                        .filter(|usage| usage.get("total_tokens").and_then(JsonValue::as_u64).is_some())
                        .map(parse_rollout_usage)
                        .unwrap_or_else(|| usage_delta(previous, cumulative))
                } else {
                    usage_delta(previous, cumulative)
                };
                previous = Some(cumulative);
                if delta.total_tokens == 0 {
                    continue;
                }
                events.push(UsageEvent {
                    cumulative,
                    timestamp,
                    usage: delta,
                    model_index: current_model.unwrap_or(UNKNOWN_MODEL_INDEX),
                });
            }
            _ => {}
        }
    }

    Ok(UsageFileEntry {
        file_len,
        modified_at,
        session_id,
        cwd,
        models,
        events,
    })
}

/// 与 cockpit-tools 的会话估算口径一致：标准 USD / 百万 Token，推理不重复计费。
/// 每轮统计用同一份可更新价格，不把金额写进 Token 解析缓存。
fn estimate_usage_cost(model: &str, usage: RolloutTokenUsage, prices: &usage_pricing::Prices) -> Option<f64> {
    let [input, cached, output] = prices.get(model)?;
    let cached_tokens = usage.cached_input_tokens.min(usage.input_tokens);
    Some(((usage.input_tokens - cached_tokens) as f64 * input
        + cached_tokens as f64 * cached
        + usage.output_tokens as f64 * output) / 1_000_000.0)
}

fn normalize_usage_model(raw: &str) -> String {
    // 支持带 YYYY-MM-DD / YYYYMMDD 日期版本的模型名，未知型号保持未定价。
    static DATE_SUFFIX: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"-(?:[0-9]{4}-[0-9]{2}-[0-9]{2}|[0-9]{8})$")
            .expect("模型日期后缀正则格式正确")
    });
    let model = raw.trim().rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    DATE_SUFFIX.replace(&model, "").into_owned()
}


fn intern_model(
    model: &str,
    models: &mut Vec<String>,
    model_indexes: &mut HashMap<String, usize>,
) -> usize {
    if let Some(index) = model_indexes.get(model) {
        return *index;
    }
    let index = models.len();
    models.push(model.to_string());
    model_indexes.insert(model.to_string(), index);
    index
}


fn parse_rollout_usage(usage: &JsonValue) -> RolloutTokenUsage {
    RolloutTokenUsage {
        input_tokens: u64_at(usage, "input_tokens"),
        cached_input_tokens: u64_at(usage, "cached_input_tokens"),
        cache_write_input_tokens: u64_at(usage, "cache_write_input_tokens"),
        output_tokens: u64_at(usage, "output_tokens"),
        reasoning_output_tokens: u64_at(usage, "reasoning_output_tokens"),
        total_tokens: u64_at(usage, "total_tokens"),
    }
}


/// 累计快照做差。真机 73 份文件里没有一次回落，回落分支（换 thread / 压缩后重开累计）按 0 记账，
/// 绝不产生负柱；这也保证「按天求和」与「会话」档那条会话合计同账。
fn usage_delta(
    previous: Option<RolloutTokenUsage>,
    current: RolloutTokenUsage,
) -> RolloutTokenUsage {
    let Some(previous) = previous else {
        return current;
    };
    RolloutTokenUsage {
        input_tokens: current.input_tokens.saturating_sub(previous.input_tokens),
        cached_input_tokens: current
            .cached_input_tokens
            .saturating_sub(previous.cached_input_tokens),
        cache_write_input_tokens: current
            .cache_write_input_tokens
            .saturating_sub(previous.cache_write_input_tokens),
        output_tokens: current.output_tokens.saturating_sub(previous.output_tokens),
        reasoning_output_tokens: current
            .reasoning_output_tokens
            .saturating_sub(previous.reasoning_output_tokens),
        total_tokens: current.total_tokens.saturating_sub(previous.total_tokens),
    }
}


fn local_usage_keys(timestamp: i64) -> Option<(String, i64, String)> {
    let local = Local.timestamp_opt(timestamp, 0).single()?;
    let midnight = local.date_naive().and_hms_opt(0, 0, 0)?;
    // 部分时区在零点跳时，从当天第一个有效本地时刻起算。
    let day_start = (0..1440).find_map(|minute| {
        Local.from_local_datetime(&(midnight + chrono::Duration::minutes(minute))).earliest()
    })?.timestamp();
    // 以实际经过的小时分桶：夏令时回拨的两个同名小时有各自的时间戳。
    let hour = day_start + (timestamp - day_start).div_euclid(3600) * 3600;
    let label = Local.timestamp_opt(hour, 0).single()?.format("%H:%M").to_string();
    Some((local.format("%Y-%m-%d").to_string(), hour, label))
}


pub fn query_session_usage(
    from_timestamp: Option<i64>,
    to_timestamp: Option<i64>,
) -> Result<CodexSessionUsageReport, String> {
    query_session_usage_with_config(from_timestamp, to_timestamp, &modules::config::get_user_config())
}

/// 四个时间范围共享目录遍历、文件解析和标题索引，窗口内部仍独立计数。
pub fn query_session_usage_windows(
    from_timestamp: Option<i64>,
    to_timestamp: Option<i64>,
    windows: HashMap<String, Option<i64>>,
) -> Result<CodexSessionUsageReport, String> {
    query_session_usage_windows_with_config(
        from_timestamp,
        to_timestamp,
        windows,
        &modules::config::get_user_config(),
    )
}

fn query_session_usage_with_config(
    from_timestamp: Option<i64>,
    to_timestamp: Option<i64>,
    config: &modules::config::UserConfig,
) -> Result<CodexSessionUsageReport, String> {
    query_session_usage_windows_with_config(from_timestamp, to_timestamp, HashMap::new(), config)
}

fn query_session_usage_windows_with_config(
    from_timestamp: Option<i64>,
    to_timestamp: Option<i64>,
    windows: HashMap<String, Option<i64>>,
    config: &modules::config::UserConfig,
) -> Result<CodexSessionUsageReport, String> {
    if windows.len() > 4
        || windows
            .keys()
            .any(|key| !matches!(key.as_str(), "today" | "week" | "month" | "all"))
    {
        return Err("用量统计窗口无效".into());
    }
    let started = Instant::now();
    let pricing = usage_pricing::snapshot();
    let mut display_contexts = HashMap::new();
    let mut accumulators = windows
        .into_iter()
        .filter(|(_, from)| *from != from_timestamp)
        .map(|(key, from)| (key, UsageWindowAccumulator::new(from)))
        .collect::<HashMap<_, _>>();
    accumulators.insert(String::new(), UsageWindowAccumulator::new(from_timestamp));

    let mut seen_events = HashMap::new();
    let mut missing_price = false;
    let paths = usage_rollout_files(config)?;
    let entries = load_usage_entries(&paths)?;
    for (path, entry) in paths.into_iter().zip(entries) {
        let entry = unique_usage_events(entry, &mut seen_events);
        missing_price |= entry.models.iter().any(|model| !pricing.contains_key(model));
        let path = path.as_path();
        let data_dir = path
            .ancestors()
            .find(|parent| {
                parent
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| SESSION_DIRS.contains(&name))
            })
            .and_then(Path::parent)
            .unwrap_or_else(|| Path::new(""));
        let environment = modules::codex_session_wsl::usage_environment(data_dir);
        let wsl = environment != "本机";
        let cwd = entry.cwd.trim();
        let mut display_info = None;
        let mut display = || {
            display_info.get_or_insert_with(|| {
                let session_id = entry
                    .session_id
                    .clone()
                    .unwrap_or_else(|| format!("file:{}", path.display()));
                // 按来源目录读取展示信息，额外目录及 WSL 会话也能找到自己的标题。
                let (display, index) = display_contexts
                    .entry(data_dir.to_path_buf())
                    .or_insert_with(|| {
                        (
                            modules::codex_session_display::SessionDisplayContext::load(data_dir),
                            read_session_index_map(data_dir).unwrap_or_default(),
                        )
                    });
                let index_title = index.get(&session_id).and_then(session_index_title);
                let title = display
                    .resolve_title(&session_id, index_title.as_deref())
                    .or_else(|| first_rollout_user_title(path))
                    .unwrap_or_else(|| session_id.clone());
                (session_id, title)
            }).clone()
        };
        for accumulator in accumulators.values_mut() {
            accumulator.add_file(&entry, to_timestamp, &pricing, wsl, &mut display);
            let from_timestamp = accumulator.from_timestamp;
            let environment_accumulator = accumulator.by_environment
                .entry(environment.clone())
                .or_insert_with(|| UsageWindowAccumulator::new(from_timestamp));
            environment_accumulator.add_file(&entry, to_timestamp, &pricing, wsl, &mut display);
            if !cwd.is_empty() && !entry.events.is_empty() {
                environment_accumulator.by_directory
                    .entry(cwd.to_owned())
                    .or_insert_with(|| UsageWindowAccumulator::new(from_timestamp))
                    .add_file(&entry, to_timestamp, &pricing, wsl, &mut display);
            }
        }
    }

    if missing_price { usage_pricing::request_refresh(true); }
    let scan_millis = started.elapsed().as_millis() as u64;
    let mut reports = accumulators
        .into_iter()
        .map(|(key, accumulator)| (key, accumulator.finish(to_timestamp, scan_millis)))
        .collect::<HashMap<_, _>>();
    let mut report = reports
        .remove("")
        .expect("primary usage window is always present");
    report.windows = reports;
    Ok(report)
}

struct UsageWindowAccumulator {
    from_timestamp: Option<i64>,
    by_day: HashMap<String, CodexUsageBucket>,
    by_hour: HashMap<i64, CodexUsageBucket>,
    by_model: HashMap<String, CodexUsageBucket>,
    model_sessions: HashMap<String, HashMap<String, CodexUsageSession>>,
    totals: CodexUsageTotals,
    active_sessions: HashSet<String>,
    by_environment: HashMap<String, UsageWindowAccumulator>,
    by_directory: HashMap<String, UsageWindowAccumulator>,
}

impl UsageWindowAccumulator {
    fn new(from_timestamp: Option<i64>) -> Self {
        Self {
            from_timestamp,
            by_day: HashMap::new(),
            by_hour: HashMap::new(),
            by_model: HashMap::new(),
            model_sessions: HashMap::new(),
            totals: CodexUsageTotals::default(),
            active_sessions: HashSet::new(),
            by_environment: HashMap::new(),
            by_directory: HashMap::new(),
        }
    }

    fn add_file(
        &mut self,
        entry: &UsageFileEntry,
        to_timestamp: Option<i64>,
        pricing: &usage_pricing::Prices,
        wsl: bool,
        display: &mut impl FnMut() -> (String, String),
    ) {
        let UsageWindowAccumulator {
            from_timestamp,
            by_day,
            by_hour,
            by_model,
            model_sessions,
            totals,
            active_sessions,
            ..
        } = self;
        let from_timestamp = *from_timestamp;
        totals.file_count += 1;
        let mut file_models = HashMap::new();
        if accumulate_usage_entry(
            entry,
            from_timestamp,
            to_timestamp,
            by_day,
            by_hour,
            &mut file_models,
            totals,
            pricing,
        ) {
            let (session_id, title) = display();
            active_sessions.insert(session_id.clone());
            let mut latest_by_model = HashMap::<&str, i64>::new();
            for event in entry.events.iter().filter(|event| {
                !from_timestamp.is_some_and(|from| event.timestamp < from)
                    && !to_timestamp.is_some_and(|to| event.timestamp >= to)
            }) {
                let model = entry
                    .models
                    .get(event.model_index)
                    .map(String::as_str)
                    .unwrap_or("unknown");
                let latest = latest_by_model.entry(model).or_insert(event.timestamp);
                *latest = (*latest).max(event.timestamp);
            }
            for (model, bucket) in file_models {
                merge_usage_bucket(
                    by_model
                        .entry(model.clone())
                        .or_insert_with(|| new_bucket(model.clone(), bucket.label.clone())),
                    &bucket,
                );
                let last_used_at = latest_by_model
                    .get(model.as_str())
                    .copied()
                    .unwrap_or_default();
                let session = model_sessions
                    .entry(model)
                    .or_default()
                    .entry(session_id.clone())
                    .or_insert_with(|| CodexUsageSession {
                        usage: new_bucket(session_id.clone(), title.clone()),
                        cwd: entry.cwd.clone(),
                        last_used_at,
                        wsl: false,
                    });
                session.wsl |= wsl;
                session.last_used_at = session.last_used_at.max(last_used_at);
                merge_usage_bucket(&mut session.usage, &bucket);
            }
        }
    }

    fn finish(self, to_timestamp: Option<i64>, scan_millis: u64) -> CodexSessionUsageReport {
        let Self {
            from_timestamp,
            by_day,
            by_hour,
            by_model,
            model_sessions,
            mut totals,
            active_sessions,
            by_environment,
            by_directory,
        } = self;

        totals.session_count = active_sessions.len() as u64;

        let mut by_day = by_day.into_values().collect::<Vec<_>>();
        by_day.sort_by(|left, right| left.key.cmp(&right.key));
        let mut by_hour = by_hour.into_iter().collect::<Vec<_>>();
        by_hour.sort_by_key(|(timestamp, _)| *timestamp);
        let mut by_model = by_model.into_values().collect::<Vec<_>>();
        by_model.sort_by(|left, right| {
            right
                .total_tokens
                .cmp(&left.total_tokens)
                .then_with(|| left.key.cmp(&right.key))
        });

        CodexSessionUsageReport {
            totals,
            by_day,
            by_hour: by_hour.into_iter().map(|(_, bucket)| bucket).collect(),
            by_model,
            model_sessions: model_sessions
                .into_iter()
                .map(|(model, sessions)| {
                    let mut sessions = sessions.into_values().collect::<Vec<_>>();
                    sessions.sort_by(|left, right| {
                        right
                            .usage
                            .total_tokens
                            .cmp(&left.usage.total_tokens)
                            .then_with(|| left.usage.key.cmp(&right.usage.key))
                    });
                    (model, sessions)
                })
                .collect(),
            from_timestamp,
            to_timestamp,
            scan_millis,
            windows: HashMap::new(),
            by_environment: by_environment.into_iter()
                .map(|(key, accumulator)| (key, accumulator.finish(to_timestamp, scan_millis)))
                .collect(),
            by_directory: by_directory.into_iter()
                .map(|(key, accumulator)| (key, accumulator.finish(to_timestamp, scan_millis)))
                .collect(),
        }
    }
}

/// 一份 rollout 的事件灌进桶里；返回这条会话在窗口内是否真的有过用量。
/// 差分链在扫描阶段就已经算完，这里只按窗口挑事件——窗口从中间起，首桶拿到的仍是当天真实增量。
fn accumulate_usage_entry(
    entry: &UsageFileEntry,
    from_timestamp: Option<i64>,
    to_timestamp: Option<i64>,
    by_day: &mut HashMap<String, CodexUsageBucket>,
    by_hour: &mut HashMap<i64, CodexUsageBucket>,
    by_model: &mut HashMap<String, CodexUsageBucket>,
    totals: &mut CodexUsageTotals,
    pricing: &usage_pricing::Prices,
) -> bool {
    let mut counted = false;

    for event in &entry.events {
        if from_timestamp.is_some_and(|from| event.timestamp < from) {
            continue;
        }
        if to_timestamp.is_some_and(|to| event.timestamp >= to) {
            continue;
        }
        counted = true;
        let cost = entry.models.get(event.model_index)
            .and_then(|model| estimate_usage_cost(model, event.usage, pricing));
        totals.input_tokens += event.usage.input_tokens;
        totals.cached_input_tokens += event.usage.cached_input_tokens;
        totals.cache_write_input_tokens += event.usage.cache_write_input_tokens;
        totals.output_tokens += event.usage.output_tokens;
        totals.reasoning_output_tokens += event.usage.reasoning_output_tokens;
        totals.total_tokens += event.usage.total_tokens;
        totals.request_count += 1;
        totals.estimated_cost_usd = totals.estimated_cost_usd
            .zip(cost)
            .map(|(total, cost)| total + cost);

        let Some((day, hour, hour_label)) = local_usage_keys(event.timestamp) else {
            continue;
        };
        let model_label = model_label_of(entry, event.model_index);
        let model_key = if event.model_index == UNKNOWN_MODEL_INDEX {
            "unknown".to_string()
        } else {
            model_label.clone()
        };

        add_to_bucket(
            by_day
                .entry(day.clone())
                .or_insert_with(|| new_bucket(day.clone(), day)),
            event.usage,
            cost,
        );
        add_to_bucket(
            by_hour
                .entry(hour)
                .or_insert_with(|| new_bucket(hour.to_string(), hour_label)),
            event.usage,
            cost,
        );
        add_to_bucket(
            by_model
                .entry(model_key.clone())
                .or_insert_with(|| new_bucket(model_key, model_label)),
            event.usage,
            cost,
        );
    }

    counted
}


fn new_bucket(key: String, label: String) -> CodexUsageBucket {
    CodexUsageBucket {
        key,
        label,
        input_tokens: 0,
        cached_input_tokens: 0,
        output_tokens: 0,
        total_tokens: 0,
        request_count: 0,
        estimated_cost_usd: Some(0.0),
    }
}


fn add_to_bucket(bucket: &mut CodexUsageBucket, usage: RolloutTokenUsage, cost: Option<f64>) {
    bucket.input_tokens += usage.input_tokens;
    bucket.cached_input_tokens += usage.cached_input_tokens;
    bucket.output_tokens += usage.output_tokens;
    bucket.total_tokens += usage.total_tokens;
    bucket.request_count += 1;
    bucket.estimated_cost_usd = bucket.estimated_cost_usd.zip(cost).map(|(total, cost)| total + cost);
}

fn merge_usage_bucket(target: &mut CodexUsageBucket, source: &CodexUsageBucket) {
    target.input_tokens += source.input_tokens;
    target.cached_input_tokens += source.cached_input_tokens;
    target.output_tokens += source.output_tokens;
    target.total_tokens += source.total_tokens;
    target.request_count += source.request_count;
    target.estimated_cost_usd = target.estimated_cost_usd.zip(source.estimated_cost_usd)
        .map(|(total, cost)| total + cost);
}

fn model_label_of(entry: &UsageFileEntry, model_index: usize) -> String {
    entry
        .models
        .get(model_index)
        .cloned()
        .unwrap_or_else(|| UNKNOWN_MODEL_LABEL.to_string())
}



// desko 侧唯一改写点：上游在这里枚举 instance store 里的多实例，desko 只有官方默认目录一份。
// 两个入口桩都不能用——`get_default_codex_home()` 返空路径、`load_instance_store()` 返 Err——
// 所以沿用 rev5 切号收尾的口径：直接取 `codex_account::get_codex_home()`（CODEX_HOME 或 ~/.codex）。
fn collect_instances() -> Result<Vec<CodexSyncInstance>, String> {
    Ok(vec![CodexSyncInstance {
        id: DEFAULT_INSTANCE_ID.to_string(),
        name: DEFAULT_INSTANCE_NAME.to_string(),
        data_dir: modules::codex_account::get_codex_home(),
        last_pid: None,
    }])
}


fn collect_read_instances(scope: &SessionReadScope) -> Result<Vec<CodexSyncInstance>, String> {
    Ok(read_instances(scope).collect())
}

fn read_instances(scope: &SessionReadScope) -> impl Iterator<Item = CodexSyncInstance> + '_ {
    std::iter::once(CodexSyncInstance {
        id: DEFAULT_INSTANCE_ID.to_string(),
        name: DEFAULT_INSTANCE_NAME.to_string(),
        data_dir: scope.home.clone(),
        last_pid: None,
    }).chain(std::iter::once_with(|| optional_instances(scope)).flatten())
}

fn optional_instances(scope: &SessionReadScope) -> Vec<CodexSyncInstance> {
    use modules::codex_session_wsl::{discover_usage_dirs, is_wsl_path, path_key};

    let mut instances = Vec::new();
    if !cfg!(windows) {
        return instances;
    }
    let mut dirs: Vec<_> = scope.wsl_dirs.iter()
        .map(PathBuf::from)
        .filter(|path| is_wsl_path(path))
        .collect();
    if scope.auto_wsl {
        dirs.extend(discover_usage_dirs());
    }
    let mut seen = HashSet::from([path_key(&scope.home)]);
    for data_dir in dirs {
        let key = path_key(&data_dir);
        if seen.insert(key.clone()) {
            instances.push(CodexSyncInstance {
                id: key.to_string_lossy().into_owned(),
                name: "WSL".to_string(),
                data_dir,
                last_pid: None,
            });
        }
    }
    instances
}

fn reading_optional_instance<T: Default>(
    instance: &CodexSyncInstance,
    result: Result<T, String>,
) -> Result<T, String> {
    match result {
        Err(error) if instance.id != DEFAULT_INSTANCE_ID => {
            modules::logger::log_warn(&format!("跳过无法读取的 WSL 会话目录: {}", error));
            Ok(T::default())
        }
        result => result,
    }
}

fn system_time_from_unix_seconds(value: Option<i64>) -> Option<SystemTime> {
    let seconds = value?;
    if seconds < 0 {
        return None;
    }
    UNIX_EPOCH.checked_add(Duration::from_secs(seconds as u64))
}


fn is_instance_running(
    instance: &CodexSyncInstance,
    process_entries: &[(u32, Option<String>)],
) -> bool {
    let codex_home = if instance.id == DEFAULT_INSTANCE_ID { None } else { instance.data_dir.to_str() };
    modules::process::resolve_codex_pid_from_entries(instance.last_pid, codex_home, process_entries)
        .is_some()
}


fn load_thread_snapshots(instance: &CodexSyncInstance) -> Result<Vec<ThreadSnapshot>, String> {
    load_session_snapshots(instance, false, None)
}

fn load_session_snapshots(
    instance: &CodexSyncInstance,
    include_fallback_titles: bool,
    mut preview: Option<&mut dyn FnMut(&[ThreadSnapshot])>,
) -> Result<Vec<ThreadSnapshot>, String> {
    let session_index_map = read_session_index_map(&instance.data_dir)?;
    let display_context = modules::codex_session_display::SessionDisplayContext::load(&instance.data_dir);
    let mut snapshots = Vec::new();
    for dir_name in SESSION_DIRS {
        let root_dir = instance.data_dir.join(dir_name);
        if !root_dir.exists() {
            continue;
        }
        let mut files = list_rollout_files(&root_dir)?;
        let read = |file: &RolloutFile| -> Result<Option<ThreadSnapshot>, String> {
            let path = &file.path;
            let title_for_id = |id: &str| {
                let index_title = session_index_map.get(id).and_then(session_index_title);
                display_context.resolve_title(id, index_title.as_deref())
            };
            let details = if include_fallback_titles {
                cached_rollout_details(file, Some(&title_for_id))?
            } else {
                // 回收站写操作仍按当前文件实际内容确认来源，不使用读侧缓存。
                Arc::new(read_rollout_details(file, None)?)
            };
            let Some(id) = details.id.as_ref() else {
                return Ok(None);
            };
            let cwd = details.cwd.as_deref().unwrap_or("未知工作目录");
            let index_entry = session_index_map.get(id);
            let title = title_for_id(id).unwrap_or_else(|| id.clone());
            let fallback_title = if include_fallback_titles && title == *id {
                details.fallback_title.get_or_init(|| first_rollout_user_title(path)).clone()
            } else {
                None
            };

            Ok(Some(ThreadSnapshot {
                id: id.clone(),
                cwd: cwd.to_string(),
                project_name: display_context.project_name_for_cwd(cwd),
                fallback_title,
                updated_at: resolve_thread_snapshot_updated_at_seconds(index_entry, path, &details),
                rollout_path: path.to_path_buf(),
                details: Some(Arc::clone(&details)),
                session_index_entry: index_entry.cloned()
                    .unwrap_or_else(|| json!({ "id": id, "thread_name": title })),
                title,
                source_root: instance.data_dir.clone(),
            }))
        };
        // 初次加载先展示最近写入的一批。完整结果恢复原来的路径顺序，
        // 保持同一会话多份日志时的标题、时间与来源优先级。
        let begin = snapshots.len();
        let split = if preview.is_some() {
            files.sort_unstable_by_key(|file| std::cmp::Reverse(file.modified_at));
            SESSION_PREVIEW_SIZE.min(files.len())
        } else { 0 };
        // WSL 文件由网络重定向器转发，短读时并行覆盖往返延迟。整文件统计仍限制四路。
        let limit = if modules::codex_session_wsl::is_wsl_path(&root_dir) { 8 } else { 4 };
        for batch in [&files[..split], &files[split..]] {
            if batch.is_empty() { continue; }
            for row in map_rollout_files_with_limit(batch, limit, read)? {
                if let Some(snapshot) = row? {
                    snapshots.push(snapshot);
                }
            }
            if snapshots.len() > begin {
                if let Some(send) = preview.take() {
                    send(&snapshots[begin..snapshots.len().min(begin + SESSION_PREVIEW_SIZE)]);
                }
            }
        }
        if split != 0 {
            snapshots[begin..].sort_unstable_by(|a, b| a.rollout_path.cmp(&b.rollout_path));
        }
    }
    Ok(snapshots)
}

#[cfg(test)]
fn load_rollout_details(path: &Path) -> Result<Arc<RolloutDetails>, String> {
    let metadata = fs::metadata(path).map_err(|e| e.to_string())?;
    cached_rollout_details(&RolloutFile {
        path: path.to_path_buf(), len: metadata.len(), modified_at: metadata.modified().ok(),
    }, None)
}

type TitleLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

fn cached_rollout_details(file: &RolloutFile, title: Option<TitleLookup<'_>>) -> Result<Arc<RolloutDetails>, String> {
    let RolloutFile { path, len, modified_at } = file;
    let key = modules::codex_session_wsl::path_key(path);
    // Windows 统计路径经 canonicalize 带扩展前缀。统一本地盘缓存键，不改变实际打开的路径。
    #[cfg(windows)]
    let key = key.to_str().and_then(|path| path.strip_prefix(r"\\?\"))
        .filter(|path| path.as_bytes().get(1) == Some(&b':'))
        .map(PathBuf::from).unwrap_or(key);
    if modified_at.is_some() {
        let cache = ROLLOUT_DETAILS_CACHE.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(details) = cache.get(&key) {
            if details.len == *len && details.modified_at == *modified_at {
                return Ok(Arc::clone(details));
            }
        }
    }

    let details = Arc::new(read_rollout_details(file, title)?);
    if modified_at.is_some() {
        let mut cache = ROLLOUT_DETAILS_CACHE.lock().unwrap_or_else(|error| error.into_inner());
        if cache.len() < ROLLOUT_DETAILS_CACHE_LIMIT || cache.contains_key(&key) {
            cache.insert(key, Arc::clone(&details));
        }
    }
    Ok(details)
}


fn read_rollout_details(file: &RolloutFile, title: Option<TitleLookup<'_>>) -> Result<RolloutDetails, String> {
    let path = &file.path;
    let handle = File::open(path)
        .map_err(|error| format!("打开 rollout 文件失败 ({}): {}", path.display(), error))?;
    let mut reader = BufReader::new(handle);
    let (meta, offset) = read_session_header(path, &mut reader)?;
    let details = RolloutDetails {
        len: file.len,
        modified_at: file.modified_at,
        id: meta.as_ref().and_then(session_meta_id),
        cwd: meta.as_ref().and_then(session_meta_cwd),
        activity: OnceLock::new(),
        fallback_title: OnceLock::new(),
        content_match: Mutex::new(None),
    };
    // 同一个句柄接着读首条用户消息和尾部时间，避免跨 WSL 多次重新打开文件。
    if let (Some(title), Some(id)) = (title, details.id.as_deref()) {
        if title(id).is_none_or(|name| name == id) {
            let limit = TITLE_SCAN_BYTES.saturating_sub(offset);
            details.fallback_title.get_or_init(|| user_title_from_reader((&mut reader).take(limit)));
        }
        details.activity.get_or_init(|| read_activity_from_file(reader.get_mut(), file.len));
    }
    Ok(details)
}

fn list_rollout_files(root_dir: &Path) -> Result<Vec<RolloutFile>, String> {
    let mut result = Vec::new();
    // NTFS 目录项在写句柄关闭前可能一直保留旧长度和时间，导致追加的消息和用量命中旧缓存。
    // WSL 共享目录仍复用枚举结果，避免逐个文件跨系统查询属性。
    let use_entry_metadata = !cfg!(windows) || modules::codex_session_wsl::is_wsl_path(root_dir);
    let entries = fs::read_dir(root_dir)
        .map_err(|error| format!("读取目录失败 ({}): {}", root_dir.display(), error))?;

    for entry in entries {
        let entry =
            entry.map_err(|error| format!("读取目录项失败 ({}): {}", root_dir.display(), error))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| format!("读取文件类型失败 ({}): {}", path.display(), error))?;
        if file_type.is_dir() {
            result.extend(list_rollout_files(&path)?);
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let file_name = path
            .file_name()
            .and_then(|item| item.to_str())
            .unwrap_or_default();
        if file_name.starts_with("rollout-") && file_name.ends_with(".jsonl") {
            let metadata = if use_entry_metadata { entry.metadata() } else { fs::metadata(&path) }
                .map_err(|error| format!("读取会话文件信息失败 ({}): {}", path.display(), error))?;
            result.push(RolloutFile {
                path, len: metadata.len(), modified_at: metadata.modified().ok(),
            });
        }
    }

    result.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(result)
}


fn read_rollout_session_meta(path: &Path) -> Result<Option<JsonValue>, String> {
    let file = fs::File::open(path)
        .map_err(|error| format!("打开 rollout 文件失败 ({}): {}", path.display(), error))?;
    read_session_header(path, BufReader::new(file)).map(|(meta, _)| meta)
}

fn read_session_header(path: &Path, mut reader: impl BufRead) -> Result<(Option<JsonValue>, u64), String> {
    let mut line = String::new();
    let mut offset = 0;
    loop {
        line.clear();
        let n = reader.read_line(&mut line)
            .map_err(|error| format!("读取 rollout 文件失败 ({}): {}", path.display(), error))?;
        if n == 0 {
            return Ok((None, offset));
        }
        offset += n as u64;
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            let meta = serde_json::from_str::<JsonValue>(trimmed).ok()
                .filter(|row| row.get("type").and_then(JsonValue::as_str) == Some("session_meta"));
            return Ok((meta, offset));
        }
    }
}


// Read a bounded prefix only when the client's databases and index have no title.
const TITLE_SCAN_BYTES: u64 = 256 * 1024;
fn first_rollout_user_title(path: &Path) -> Option<String> {
    user_title_from_reader(BufReader::new(File::open(path).ok()?.take(TITLE_SCAN_BYTES)))
}

fn user_title_from_reader(reader: impl BufRead) -> Option<String> {
    for line in reader.lines().map_while(Result::ok) {
        if !line.contains(r#""user_message""#) && !line.contains(r#""user""#) {
            continue;
        }
        let Ok(event) = serde_json::from_str::<JsonValue>(&line) else {
            continue;
        };
        let Some(payload) = event.get("payload") else {
            continue;
        };
        let text = match (event.get("type").and_then(JsonValue::as_str), payload.get("type").and_then(JsonValue::as_str)) {
            (Some("event_msg"), Some("user_message")) => payload.get("message").and_then(JsonValue::as_str),
            (Some("response_item"), Some("message")) if payload.get("role").and_then(JsonValue::as_str) == Some("user") => {
                payload.get("content").and_then(JsonValue::as_array)
                    .into_iter().flatten()
                    .filter_map(|item| item.get("text").and_then(JsonValue::as_str))
                    .find(|text| is_user_title_text(text))
            }
            _ => None,
        };
        if let Some(title) = text.filter(|text| is_user_title_text(text))
            .and_then(modules::codex_session_display::truncate_client_title)
        {
            return Some(title);
        }
    }
    None
}

fn is_user_title_text(text: &str) -> bool {
    let text = text.trim_start();
    !text.is_empty()
        && !["<environment_context>", "<user_instructions>", "<system-reminder>",
            "# AGENTS.md instructions", "<permissions instructions>"]
            .iter().any(|prefix| text.starts_with(prefix))
}

fn session_meta_id(meta: &JsonValue) -> Option<String> {
    meta.get("payload")
        .and_then(|payload| payload.get("id").or_else(|| payload.get("session_id")))
        .and_then(JsonValue::as_str)
        .map(str::to_string)
        .or_else(|| {
            meta.get("id")
                .or_else(|| meta.get("session_id"))
                .and_then(JsonValue::as_str)
                .map(str::to_string)
        })
}


fn session_meta_cwd(meta: &JsonValue) -> Option<String> {
    meta.get("payload")
        .and_then(|payload| payload.get("cwd"))
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}


fn read_session_index_map(root_dir: &Path) -> Result<HashMap<String, JsonValue>, String> {
    let path = root_dir.join(SESSION_INDEX_FILE);
    if !path.exists() {
        return Ok(HashMap::new());
    }

    let content = fs::read_to_string(&path).map_err(|error| {
        format!(
            "读取 session_index.jsonl 失败 ({}): {}",
            path.display(),
            error
        )
    })?;
    let mut entries = HashMap::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<JsonValue>(trimmed) else {
            continue;
        };
        let Some(id) = parsed.get("id").and_then(JsonValue::as_str) else {
            continue;
        };
        entries.insert(id.to_string(), parsed);
    }

    Ok(entries)
}


fn session_index_title(entry: &JsonValue) -> Option<String> {
    ["thread_name", "threadName", "title", "name"]
        .iter()
        .filter_map(|key| entry.get(*key))
        .find_map(|value| value.as_str().map(str::trim))
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}


fn parse_session_index_updated_at_seconds(entry: &JsonValue) -> Option<i64> {
    [
        "updated_at",
        "updatedAt",
        "last_updated_at",
        "lastUpdatedAt",
    ]
    .iter()
    .filter_map(|key| entry.get(*key))
    .find_map(parse_json_timestamp_seconds)
}


fn resolve_thread_snapshot_updated_at_seconds(
    session_index_entry: Option<&JsonValue>,
    rollout_path: &Path,
    details: &RolloutDetails,
) -> Option<i64> {
    let indexed = session_index_entry.and_then(parse_session_index_updated_at_seconds);
    let activity = *details.activity.get_or_init(|| read_rollout_activity_seconds(rollout_path, details.len));
    let resolved = match (indexed, activity) {
        (Some(indexed), Some(activity))
            if indexed.abs_diff(activity) > SESSION_INDEX_ACTIVITY_DRIFT_SECONDS as u64 =>
        {
            Some(activity)
        }
        (Some(indexed), _) => Some(indexed),
        (None, Some(activity)) => Some(activity),
        (None, None) => None,
    };
    resolved.or_else(|| system_time_seconds(details.modified_at?))
}


fn rollout_file_activity_seconds(path: &Path) -> Option<i64> {
    read_rollout_activity_seconds(path, fs::metadata(path).ok()?.len())
}

fn read_rollout_activity_seconds(path: &Path, file_len: u64) -> Option<i64> {
    read_activity_from_file(&mut File::open(path).ok()?, file_len)
}

fn read_activity_from_file(file: &mut File, file_len: u64) -> Option<i64> {
    let mut offset = file_len;
    let mut scanned_bytes = 0u64;
    let mut pending_prefix = Vec::new();

    while offset > 0 && scanned_bytes < ROLLOUT_ACTIVITY_MAX_SCAN_BYTES {
        let remaining_scan = ROLLOUT_ACTIVITY_MAX_SCAN_BYTES - scanned_bytes;
        let chunk_size = if scanned_bytes == 0 { 8 * 1024 } else { ROLLOUT_ACTIVITY_READ_CHUNK_BYTES };
        let chunk_len = chunk_size
            .min(offset as usize)
            .min(remaining_scan as usize);
        if chunk_len == 0 {
            break;
        }
        offset -= chunk_len as u64;
        scanned_bytes += chunk_len as u64;

        // 顺便读取前一个字节判断是否换行，省掉一次跨文件系统的 seek/read。
        let extra = usize::from(offset != 0);
        file.seek(SeekFrom::Start(offset - extra as u64)).ok()?;
        let mut chunk = vec![0u8; chunk_len + extra];
        file.read_exact(&mut chunk).ok()?;
        let starts_on_line_boundary = extra == 0 || chunk[0] == b'\n';
        if extra != 0 { chunk.remove(0); }
        chunk.extend_from_slice(&pending_prefix);

        let parse_from_index = if starts_on_line_boundary {
            pending_prefix.clear();
            0
        } else if let Some(newline_index) = chunk.iter().position(|byte| *byte == b'\n') {
            pending_prefix = chunk[..newline_index].to_vec();
            newline_index + 1
        } else {
            pending_prefix = chunk;
            continue;
        };

        if let Some(timestamp) = parse_latest_rollout_activity_seconds(&chunk[parse_from_index..]) {
            return Some(timestamp);
        }
    }

    if offset == 0 && !pending_prefix.is_empty() {
        parse_latest_rollout_activity_seconds(&pending_prefix)
    } else {
        None
    }
}


fn parse_latest_rollout_activity_seconds(content: &[u8]) -> Option<i64> {
    for line in content.split(|byte| *byte == b'\n').rev() {
        let raw = String::from_utf8_lossy(line);
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<JsonValue>(trimmed) else {
            continue;
        };
        if let Some(timestamp) = parse_rollout_line_timestamp_seconds(&parsed) {
            return Some(timestamp);
        }
    }

    None
}


fn parse_rollout_line_timestamp_seconds(value: &JsonValue) -> Option<i64> {
    value
        .get("timestamp")
        .or_else(|| value.get("time"))
        .or_else(|| value.get("created_at"))
        .or_else(|| value.get("createdAt"))
        .and_then(parse_json_timestamp_seconds)
        .or_else(|| {
            value
                .get("payload")
                .and_then(|payload| {
                    payload
                        .get("timestamp")
                        .or_else(|| payload.get("time"))
                        .or_else(|| payload.get("created_at"))
                        .or_else(|| payload.get("createdAt"))
                })
                .and_then(parse_json_timestamp_seconds)
        })
}


fn parse_json_timestamp_seconds(value: &JsonValue) -> Option<i64> {
    match value {
        JsonValue::Number(number) => number.as_i64().map(normalize_codex_timestamp_seconds),
        JsonValue::String(text) => DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|value| value.timestamp())
            .or_else(|| {
                text.parse::<i64>()
                    .ok()
                    .map(normalize_codex_timestamp_seconds)
            }),
        _ => None,
    }
}


fn normalize_codex_timestamp_seconds(timestamp: i64) -> i64 {
    if timestamp > 10_000_000_000_000 {
        timestamp / 1_000_000
    } else if timestamp > 10_000_000_000 {
        timestamp / 1_000
    } else {
        timestamp
    }
}


fn rollout_file_modified_seconds(path: &Path) -> Option<i64> {
    system_time_seconds(fs::metadata(path).ok()?.modified().ok()?)
}

fn system_time_seconds(time: SystemTime) -> Option<i64> {
    i64::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_secs()).ok()
}


// ==== S2 写侧切片：会话回收站与打开位置 ====
// 上游 trash 簇（codex_session_manager.rs:761-1075、2232-3190）搬入，唯一删改是去掉官方 app-server：
// desko 的 codex_official_app_server 是裁剪桩，所以「官方 thread/delete + 侧栏元数据重建」整步不成立，
// 删除只剩文件法（先留底 → 删原 rollout → 重写 session_index.jsonl），与上游官方删除失败时的兜底分支同路。
// 详见 docs/design/codex/08-token-stats-and-entry-audit.md §7。

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexSessionTrashSummary {
    pub requested_session_count: usize,
    pub trashed_session_count: usize,
    pub trashed_instance_count: usize,
    pub trash_dirs: Vec<String>,
    pub message: String,
}


#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexTrashedSessionLocation {
    pub instance_id: String,
    pub instance_name: String,
}


#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexTrashedSessionRecord {
    pub session_id: String,
    pub title: String,
    pub cwd: String,
    pub deleted_at: Option<i64>,
    pub size_bytes: u64,
    pub location_count: usize,
    pub locations: Vec<CodexTrashedSessionLocation>,
}


#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexSessionRestoreSummary {
    pub requested_session_count: usize,
    pub restored_session_count: usize,
    pub restored_instance_count: usize,
    pub message: String,
}


#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexSessionTrashDeleteSummary {
    pub requested_session_count: usize,
    pub deleted_session_count: usize,
    pub deleted_entry_count: usize,
    pub freed_size_bytes: u64,
    pub message: String,
}


#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrashedSessionManifest {
    session_id: String,
    title: String,
    cwd: String,
    instance_id: String,
    instance_name: String,
    instance_root: PathBuf,
    original_rollout_path: PathBuf,
    relative_rollout_path: String,
    session_index_entry: JsonValue,
    deleted_at: Option<String>,
}


#[derive(Debug, Clone)]
struct TrashedSessionEntry {
    entry_dir: PathBuf,
    manifest: TrashedSessionManifest,
}


/// 原子移动选中会话到 desko 回收站，然后更新索引；不对活跃文件执行 copy/delete。
pub fn move_sessions_to_trash_across_instances(
    session_ids: Vec<String>,
) -> Result<CodexSessionTrashSummary, String> {
    let _guard = SESSION_TRASH_MUTATION_LOCK.lock()
        .map_err(|_| "会话回收站操作锁已损坏".to_string())?;
    let requested_ids = session_ids
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect::<HashSet<_>>();
    if requested_ids.is_empty() {
        return Err(String::from("请至少选择一条会话"));
    }

    let instances = collect_instances()?;
    let trash_root = create_trash_root_dir()?;
    let mut trashed_session_ids = HashSet::new();
    let mut trashed_instance_count = 0usize;

    for instance in &instances {
        let snapshots = load_thread_snapshots(instance)?
            .into_iter()
            .filter(|snapshot| requested_ids.contains(&snapshot.id))
            .collect::<Vec<_>>();
        if snapshots.is_empty() {
            continue;
        }

        trash_snapshots_for_instance(instance, &trash_root, &snapshots)?;
        trashed_instance_count += 1;
        for snapshot in snapshots {
            trashed_session_ids.insert(snapshot.id);
        }
    }

    if trashed_instance_count == 0 {
        return Ok(CodexSessionTrashSummary {
            requested_session_count: requested_ids.len(),
            trashed_session_count: 0,
            trashed_instance_count: 0,
            trash_dirs: Vec::new(),
            message: String::from("所选会话在当前 Codex 目录中不存在，无需处理"),
        });
    }

    Ok(CodexSessionTrashSummary {
        requested_session_count: requested_ids.len(),
        trashed_session_count: trashed_session_ids.len(),
        trashed_instance_count,
        trash_dirs: vec![trash_root.to_string_lossy().to_string()],
        message: format!(
            "已将 {} 条会话移到回收站，并从官方会话目录移除；Codex 若在运行，需重启后其侧栏才同步",
            trashed_session_ids.len()
        ),
    })
}

pub fn list_trashed_sessions_across_instances() -> Result<Vec<CodexTrashedSessionRecord>, String> {
    let entries = load_trash_entries()?;
    let mut session_map = HashMap::<String, CodexTrashedSessionRecord>::new();

    for entry in entries {
        let deleted_at = parse_deleted_at(entry.manifest.deleted_at.as_deref());
        let record = session_map
            .entry(entry.manifest.session_id.clone())
            .or_insert_with(|| CodexTrashedSessionRecord {
                session_id: entry.manifest.session_id.clone(),
                title: entry.manifest.title.clone(),
                cwd: entry.manifest.cwd.clone(),
                deleted_at,
                size_bytes: 0,
                location_count: 0,
                locations: Vec::new(),
            });

        if deleted_at.unwrap_or_default() > record.deleted_at.unwrap_or_default() {
            record.deleted_at = deleted_at;
        }
        if record.title.trim().is_empty() {
            record.title = entry.manifest.title.clone();
        }
        if record.cwd.trim().is_empty() {
            record.cwd = entry.manifest.cwd.clone();
        }

        record.locations.push(CodexTrashedSessionLocation {
            instance_id: entry.manifest.instance_id.clone(),
            instance_name: entry.manifest.instance_name.clone(),
        });
        record.location_count = record.locations.len();
        record.size_bytes = record
            .size_bytes
            .saturating_add(calculate_path_size(&entry.entry_dir).unwrap_or(0));
    }

    let mut sessions = session_map.into_values().collect::<Vec<_>>();
    sessions.sort_by(|left, right| {
        right
            .deleted_at
            .unwrap_or_default()
            .cmp(&left.deleted_at.unwrap_or_default())
            .then_with(|| left.cwd.cmp(&right.cwd))
            .then_with(|| left.title.cmp(&right.title))
    });
    Ok(sessions)
}

pub fn delete_trashed_sessions_across_instances(
    session_ids: Vec<String>,
) -> Result<CodexSessionTrashDeleteSummary, String> {
    let _guard = SESSION_TRASH_MUTATION_LOCK.lock()
        .map_err(|_| "会话回收站操作锁已损坏".to_string())?;
    let requested_ids = session_ids
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect::<HashSet<_>>();
    if requested_ids.is_empty() {
        return Err(String::from("请至少选择一条会话"));
    }

    let entries = load_trash_entries()?
        .into_iter()
        .filter(|entry| requested_ids.contains(&entry.manifest.session_id))
        .collect::<Vec<_>>();

    if entries.is_empty() {
        return Ok(CodexSessionTrashDeleteSummary {
            requested_session_count: requested_ids.len(),
            deleted_session_count: 0,
            deleted_entry_count: 0,
            freed_size_bytes: 0,
            message: String::from("所选会话在回收站中不存在，无需删除"),
        });
    }

    let (deleted_session_ids, deleted_entry_count, freed_size_bytes) =
        delete_trash_entries(&entries)?;
    Ok(CodexSessionTrashDeleteSummary {
        requested_session_count: requested_ids.len(),
        deleted_session_count: deleted_session_ids.len(),
        deleted_entry_count,
        freed_size_bytes,
        message: format!(
            "已永久删除 {} 条回收站会话，释放约 {}",
            deleted_session_ids.len(),
            format_bytes(freed_size_bytes)
        ),
    })
}

pub fn empty_session_trash_across_instances() -> Result<CodexSessionTrashDeleteSummary, String> {
    let _guard = SESSION_TRASH_MUTATION_LOCK.lock()
        .map_err(|_| "会话回收站操作锁已损坏".to_string())?;
    let entries = match load_trash_entries() {
        Ok(entries) => entries,
        Err(error) => {
            modules::logger::log_warn(&format!(
                "清空 Codex 会话回收站前读取清单失败，将直接清理回收站目录: {}",
                error
            ));
            Vec::new()
        }
    };
    let requested_session_ids = entries
        .iter()
        .map(|entry| entry.manifest.session_id.clone())
        .collect::<HashSet<_>>();

    let mut freed_size_bytes = 0u64;
    let mut removed_root_count = 0usize;
    for root in get_session_trash_roots_for_read()? {
        if !root.exists() {
            continue;
        }
        freed_size_bytes = freed_size_bytes.saturating_add(calculate_path_size(&root).unwrap_or(0));
        remove_path_recursively(&root)?;
        removed_root_count += 1;
    }

    Ok(CodexSessionTrashDeleteSummary {
        requested_session_count: requested_session_ids.len(),
        deleted_session_count: requested_session_ids.len(),
        deleted_entry_count: entries.len(),
        freed_size_bytes,
        message: if removed_root_count == 0 {
            String::from("回收站为空，无需清理")
        } else {
            format!(
                "已清空 Codex 会话回收站，永久删除 {} 条会话，释放约 {}",
                requested_session_ids.len(),
                format_bytes(freed_size_bytes)
            )
        },
    })
}

pub fn restore_sessions_from_trash_across_instances(
    session_ids: Vec<String>,
) -> Result<CodexSessionRestoreSummary, String> {
    let _guard = SESSION_TRASH_MUTATION_LOCK.lock()
        .map_err(|_| "会话回收站操作锁已损坏".to_string())?;
    let requested_ids = session_ids
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect::<HashSet<_>>();
    if requested_ids.is_empty() {
        return Err(String::from("请至少选择一条会话"));
    }

    let entries = load_trash_entries()?
        .into_iter()
        .filter(|entry| requested_ids.contains(&entry.manifest.session_id))
        .collect::<Vec<_>>();

    if entries.is_empty() {
        return Ok(CodexSessionRestoreSummary {
            requested_session_count: requested_ids.len(),
            restored_session_count: 0,
            restored_instance_count: 0,
            message: String::from("所选会话在回收站中不存在，无需恢复"),
        });
    }

    let mut restored_session_ids = HashSet::new();
    let mut restored_instance_ids = HashSet::new();

    for entry in &entries {
        restore_trashed_session_entry(entry)?;
        restored_session_ids.insert(entry.manifest.session_id.clone());
        restored_instance_ids.insert(entry.manifest.instance_id.clone());
    }

    Ok(CodexSessionRestoreSummary {
        requested_session_count: requested_ids.len(),
        restored_session_count: restored_session_ids.len(),
        restored_instance_count: restored_instance_ids.len(),
        message: format!(
            "已恢复 {} 条会话；Codex 若在运行，需重启后其侧栏才显示",
            restored_session_ids.len()
        ),
    })
}

/// 定位这条会话的 rollout JSONL。
pub fn resolve_session_rollout_path(session_id: String) -> Result<PathBuf, String> {
    let session_id = session_id.trim().to_string();
    if session_id.is_empty() {
        return Err(String::from("请选择一条会话"));
    }
    let scope = SessionReadScope::current();
    resolve_latest_session_rollout(&collect_read_instances(&scope)?, &session_id)
}

fn resolve_latest_session_rollout(instances: &[CodexSyncInstance], session_id: &str) -> Result<PathBuf, String> {
    let mut best: Option<(PathBuf, i64)> = None;
    for instance in instances {
        let candidates = reading_optional_instance(instance, find_session_rollouts(instance, session_id))?;
        for (path, updated_at) in candidates {
            if best.as_ref().is_none_or(|(_, current)| updated_at > *current) {
                best = Some((path, updated_at));
            }
        }
    }
    best.map(|(path, _)| path).ok_or_else(|| "未找到该会话文件".to_string())
}

fn find_session_rollouts(instance: &CodexSyncInstance, session_id: &str) -> Result<Vec<(PathBuf, i64)>, String> {
    let mut matches = Vec::new();
    for dir_name in SESSION_DIRS {
        let root = instance.data_dir.join(dir_name);
        if !root.exists() {
            continue;
        }
        let paths = list_rollout_files(&root)?;
        let details = map_rollout_files(&paths, |file| cached_rollout_details(file, None))?;
        for (file, details) in paths.into_iter().zip(details) {
            let details = details?;
            if details.id.as_deref() == Some(session_id) {
                matches.push((file.path, details));
            }
        }
    }
    if matches.is_empty() {
        return Ok(Vec::new());
    }
    let index = read_session_index_map(&instance.data_dir)?;
    Ok(matches.into_iter().map(|(path, details)| {
        let updated_at = resolve_thread_snapshot_updated_at_seconds(index.get(session_id), &path, &details);
        (path, updated_at.unwrap_or_default())
    }).collect())
}


fn trash_snapshots_for_instance(
    instance: &CodexSyncInstance,
    trash_root: &Path,
    snapshots: &[ThreadSnapshot],
) -> Result<(), String> {
    // Move the file identity, not a copied snapshot: an active append handle must
    // continue writing to the retained file. Cross-volume moves fail safely.
    for snapshot in snapshots {
        move_snapshot_rollout_to_trash(instance, trash_root, snapshot)?;
    }
    rewrite_session_index_without_ids(&instance.data_dir, snapshots)
}

fn create_trash_root_dir() -> Result<PathBuf, String> {
    let root = get_session_trash_base_dir()?.join(format!("{}-{}", Utc::now().format("%Y%m%d-%H%M%S"), uuid::Uuid::new_v4()));
    fs::create_dir_all(&root)
        .map_err(|error| format!("创建会话回收站目录失败 ({}): {}", root.display(), error))?;
    Ok(root)
}

fn get_session_trash_base_dir() -> Result<PathBuf, String> {
    Ok(modules::account::get_data_dir()?.join(SESSION_TRASH_ROOT_DIR))
}

fn get_session_trash_roots_for_read() -> Result<Vec<PathBuf>, String> {
    Ok(vec![get_session_trash_base_dir()?])
}

/// Atomically move a rollout into its own recovery entry. Never copy + unlink:
/// that loses messages appended between the two operations.
fn move_snapshot_rollout_to_trash(
    instance: &CodexSyncInstance,
    trash_root: &Path,
    snapshot: &ThreadSnapshot,
) -> Result<(), String> {
    if !snapshot.rollout_path.exists() {
        return Ok(());
    }

    let relative_path = snapshot
        .rollout_path
        .strip_prefix(&snapshot.source_root)
        .map_err(|_| "会话文件不在实例目录内，已保留原文件".to_string())?;
    if relative_path.components().any(|component| !matches!(component, std::path::Component::Normal(_))) {
        return Err("会话相对路径无效，已保留原文件".into());
    }
    let entry_dir = trash_root.join(format!(
        "{}--{}--{}",
        sanitize_for_file_name(&instance.id),
        sanitize_for_file_name(&snapshot.id),
        uuid::Uuid::new_v4()
    ));
    let file_target = entry_dir.join("files").join(relative_path);
    if let Some(parent) = file_target.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            format!("创建回收站会话目录失败 ({}): {}", parent.display(), error)
        })?;
    }

    let manifest = json!({
        "sessionId": snapshot.id,
        "title": snapshot.title,
        "cwd": snapshot.cwd,
        "instanceId": instance.id,
        "instanceName": instance.name,
        "instanceRoot": instance.data_dir,
        "originalRolloutPath": snapshot.rollout_path,
        "relativeRolloutPath": relative_path.to_string_lossy(),
        "sessionIndexEntry": snapshot.session_index_entry,
        "deletedAt": Utc::now().to_rfc3339(),
    });

    fs::create_dir_all(&entry_dir)
        .map_err(|error| format!("创建回收站条目失败 ({}): {}", entry_dir.display(), error))?;
    let manifest_path = entry_dir.join("manifest.json");
    let manifest_content = format!(
        "{}\n",
        serde_json::to_string_pretty(&manifest)
            .map_err(|error| format!("序列化会话回收站清单失败: {}", error))?
    );
    modules::atomic_write::write_string_atomic(&manifest_path, &manifest_content).map_err(
        |error| {
            format!(
                "写入会话回收站清单失败 ({}): {}",
                entry_dir.display(),
                error
            )
        },
    )?;
    move_rollout_without_replacing(&snapshot.rollout_path, &file_target).map_err(|error| {
        // Only this newly allocated manifest/empty directory may be removed on
        // failure. The source file is deliberately left intact, including when
        // the directories are on different volumes or a writer denies sharing.
        let _ = fs::remove_dir_all(&entry_dir);
        format!("无法安全移动会话到回收站，原文件已保留（请关闭占用程序，并确保回收站与会话位于同一磁盘）: {}", error)
    })
}

/// Preserve the open file identity, and atomically refuse an existing target.
/// A normal std::fs::rename may replace a file created after an exists check.
fn move_rollout_without_replacing(source: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVE_FILE_FLAGS};
        // canonicalize the parent to obtain Windows' extended-length prefix;
        // recovery paths include UUIDs and can exceed the legacy MAX_PATH.
        let wide_path = |path: &Path| -> std::io::Result<Vec<u16>> {
            let name = path.file_name().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "rollout path has no file name"))?;
            let parent = path.parent().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "rollout path has no parent"))?;
            Ok(fs::canonicalize(parent)?.join(name).as_os_str().encode_wide().chain(Some(0)).collect())
        };
        let source = wide_path(source)?;
        let target = wide_path(target)?;
        // Neither REPLACE_EXISTING nor COPY_ALLOWED: same-volume move or refusal.
        unsafe { MoveFileExW(PCWSTR(source.as_ptr()), PCWSTR(target.as_ptr()), MOVE_FILE_FLAGS(0)) }
            .map_err(|_| std::io::Error::last_os_error())
    }
    #[cfg(not(windows))]
    {
        // hard_link atomically claims an absent destination on the same volume.
        // Both names point to the same inode, so active appends cannot be lost.
        fs::hard_link(source, target)?;
        if let Err(error) = fs::remove_file(source) {
            let _ = fs::remove_file(target);
            return Err(error);
        }
        Ok(())
    }
}

fn rewrite_session_index_without_ids(
    root_dir: &Path,
    snapshots: &[ThreadSnapshot],
) -> Result<(), String> {
    let path = root_dir.join(SESSION_INDEX_FILE);
    if !path.exists() {
        return Ok(());
    }

    let removed_ids = snapshots
        .iter()
        .map(|snapshot| snapshot.id.as_str())
        .collect::<HashSet<_>>();
    let content = fs::read_to_string(&path).map_err(|error| {
        format!(
            "读取 session_index.jsonl 失败 ({}): {}",
            path.display(),
            error
        )
    })?;
    let retained = content
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return false;
            }
            match serde_json::from_str::<JsonValue>(trimmed) {
                Ok(value) => value
                    .get("id")
                    .and_then(JsonValue::as_str)
                    .map(|id| !removed_ids.contains(id))
                    .unwrap_or(true),
                Err(_) => true,
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    let final_content = if retained.is_empty() {
        String::new()
    } else {
        format!("{}\n", retained)
    };
    modules::atomic_write::write_string_atomic(&path, &final_content).map_err(|error| {
        format!(
            "重写 session_index.jsonl 失败 ({}): {}",
            path.display(),
            error
        )
    })?;
    Ok(())
}

fn parse_deleted_at(value: Option<&str>) -> Option<i64> {
    let parsed = value.and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())?;
    Some(parsed.timestamp())
}

fn load_trash_entries() -> Result<Vec<TrashedSessionEntry>, String> {
    let mut entries = Vec::new();
    for root in get_session_trash_roots_for_read()? {
        entries.append(&mut load_trash_entries_from_root(&root)?);
    }

    entries.sort_by(|left, right| {
        parse_deleted_at(right.manifest.deleted_at.as_deref())
            .unwrap_or_default()
            .cmp(&parse_deleted_at(left.manifest.deleted_at.as_deref()).unwrap_or_default())
            .then_with(|| left.manifest.session_id.cmp(&right.manifest.session_id))
            .then_with(|| left.manifest.instance_id.cmp(&right.manifest.instance_id))
    });
    Ok(entries)
}

fn load_trash_entries_from_root(root: &Path) -> Result<Vec<TrashedSessionEntry>, String> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    if session_restore_link(&fs::symlink_metadata(root).map_err(|error| error.to_string())?) {
        return Err("会话回收站根目录不能是链接".into());
    }

    let mut entries = Vec::new();
    let batch_dirs = fs::read_dir(root)
        .map_err(|error| format!("读取会话回收站目录失败 ({}): {}", root.display(), error))?;
    for batch_dir in batch_dirs {
        let batch_dir = batch_dir.map_err(|error| {
            format!("读取会话回收站目录项失败 ({}): {}", root.display(), error)
        })?;
        let batch_path = batch_dir.path();
        let metadata = fs::symlink_metadata(&batch_path).map_err(|error| error.to_string())?;
        if !metadata.is_dir() || session_restore_link(&metadata) {
            continue;
        }

        let entry_dirs = fs::read_dir(&batch_path).map_err(|error| {
            format!(
                "读取会话回收站批次目录失败 ({}): {}",
                batch_path.display(),
                error
            )
        })?;
        for entry in entry_dirs {
            let entry = entry.map_err(|error| {
                format!(
                    "读取会话回收站条目失败 ({}): {}",
                    batch_path.display(),
                    error
                )
            })?;
            let entry_path = entry.path();
            let metadata = fs::symlink_metadata(&entry_path).map_err(|error| error.to_string())?;
            if !metadata.is_dir() || session_restore_link(&metadata) {
                continue;
            }

            let manifest_path = entry_path.join("manifest.json");
            if !manifest_path.exists() {
                continue;
            }
            if session_restore_link(&fs::symlink_metadata(&manifest_path).map_err(|error| error.to_string())?) {
                continue;
            }
            let files_root = entry_path.join("files");
            let metadata = match fs::symlink_metadata(&files_root) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.to_string()),
            };
            if !metadata.is_dir() || session_restore_link(&metadata) { continue; }
            let manifest_content = fs::read_to_string(&manifest_path).map_err(|error| {
                format!(
                    "读取会话回收站清单失败 ({}): {}",
                    manifest_path.display(),
                    error
                )
            })?;
            let manifest = serde_json::from_str::<TrashedSessionManifest>(&manifest_content)
                .map_err(|error| {
                    format!(
                        "解析会话回收站清单失败 ({}): {}",
                        manifest_path.display(),
                        error
                    )
                })?;
            let relative = Path::new(&manifest.relative_rollout_path);
            if relative.as_os_str().is_empty()
                || relative.components().any(|part| !matches!(part, std::path::Component::Normal(_)))
            {
                continue;
            }
            let trashed_rollout_path = entry_path
                .join("files")
                .join(PathBuf::from(&manifest.relative_rollout_path));
            if !trashed_rollout_path.exists()
                && list_trash_restore_files(&entry_path.join("files"))?.is_empty()
            {
                continue;
            }
            entries.push(TrashedSessionEntry {
                entry_dir: entry_path,
                manifest,
            });
        }
    }

    Ok(entries)
}

include!("codex_session_trash_restore.rs");

fn rollout_session_id(path: &Path) -> Result<Option<String>, String> {
    Ok(read_rollout_session_meta(path)?.and_then(|meta| session_meta_id(&meta)))
}

fn format_session_index_updated_at(seconds: i64) -> String {
    Utc.timestamp_opt(seconds, 0)
        .single()
        .unwrap_or_else(Utc::now)
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
}

fn build_restored_session_index_entry(
    entry: &TrashedSessionEntry,
    rollout_path: &Path,
) -> JsonValue {
    let mut restored = entry.manifest.session_index_entry.clone();
    if !restored.is_object() {
        restored = json!({});
    }
    let Some(object) = restored.as_object_mut() else {
        return json!({
            "id": entry.manifest.session_id.clone(),
            "thread_name": entry.manifest.title.clone(),
        });
    };
    object.insert(
        "id".to_string(),
        JsonValue::String(entry.manifest.session_id.clone()),
    );
    if !entry.manifest.title.trim().is_empty() {
        object
            .entry("thread_name".to_string())
            .or_insert_with(|| JsonValue::String(entry.manifest.title.clone()));
    }
    if let Some(updated_at) = rollout_file_activity_seconds(rollout_path)
        .or_else(|| rollout_file_modified_seconds(rollout_path))
    {
        object.insert(
            "updated_at".to_string(),
            JsonValue::String(format_session_index_updated_at(updated_at)),
        );
    }
    restored
}

fn delete_trash_entries(
    entries: &[TrashedSessionEntry],
) -> Result<(HashSet<String>, usize, u64), String> {
    let mut deleted_session_ids = HashSet::new();
    let mut deleted_entry_count = 0usize;
    let mut freed_size_bytes = 0u64;

    for entry in entries {
        freed_size_bytes =
            freed_size_bytes.saturating_add(calculate_path_size(&entry.entry_dir).unwrap_or(0));
        remove_path_recursively(&entry.entry_dir)?;
        cleanup_empty_trash_ancestors(&entry.entry_dir);
        deleted_session_ids.insert(entry.manifest.session_id.clone());
        deleted_entry_count += 1;
    }

    Ok((deleted_session_ids, deleted_entry_count, freed_size_bytes))
}

fn calculate_path_size(path: &Path) -> Result<u64, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("读取路径大小失败 ({}): {}", path.display(), error))?;
    let file_type = metadata.file_type();
    if file_type.is_file() || file_type.is_symlink() || !file_type.is_dir() {
        return Ok(metadata.len());
    }

    let mut total = metadata.len();
    for entry in
        fs::read_dir(path).map_err(|error| format!("读取目录大小失败 ({}): {}", path.display(), error))?
    {
        let entry = entry
            .map_err(|error| format!("读取目录项大小失败 ({}): {}", path.display(), error))?;
        total = total.saturating_add(calculate_path_size(&entry.path())?);
    }
    Ok(total)
}

fn remove_path_recursively(path: &Path) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "读取待删除路径失败 ({}): {}",
                path.display(),
                error
            ))
        }
    };
    let file_type = metadata.file_type();
    if file_type.is_dir() && !file_type.is_symlink() {
        fs::remove_dir_all(path)
            .map_err(|error| format!("删除目录失败 ({}): {}", path.display(), error))
    } else {
        fs::remove_file(path).map_err(|error| format!("删除文件失败 ({}): {}", path.display(), error))
    }
}

fn format_bytes(value: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * KB;
    const GB: f64 = 1024.0 * MB;
    let value = value as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{} B", value as u64)
    }
}

fn cleanup_empty_trash_ancestors(entry_dir: &Path) {
    let mut current = entry_dir.parent();
    while let Some(dir) = current {
        if dir
            .file_name()
            .and_then(|value| value.to_str())
            == Some(SESSION_TRASH_ROOT_DIR)
        {
            break;
        }
        let is_empty = fs::read_dir(dir)
            .ok()
            .and_then(|mut iterator| iterator.next().transpose().ok())
            .flatten()
            .is_none();
        if !is_empty {
            break;
        }
        if fs::remove_dir(dir).is_err() {
            break;
        }
        current = dir.parent();
    }
}

fn sanitize_for_file_name(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_session_kind_detects_subagent_and_external() {
        assert_eq!(
            super::classify_session_kind("subagent run", "/tmp"),
            "subagent"
        );
        assert_eq!(
            super::classify_session_kind("imported external", "/x"),
            "external"
        );
        assert_eq!(
            super::classify_session_kind("My chat", "/proj"),
            "conversation"
        );
        // Untitled chats must remain visible under the default conversation filter.
        assert_eq!(
            super::classify_session_kind("", "/Users/me/project"),
            "conversation"
        );
        assert_eq!(super::classify_session_kind("   ", "/tmp"), "conversation");
        assert_eq!(
            super::classify_session_kind("task", "/Users/me/.codex/subagent/work"),
            "subagent"
        );
    }


    #[test]
    fn usage_invalid_snapshots_preserve_baseline_and_all_fields() {
        let dir = make_temp_dir("usage-invalid-baseline");
        let first = usage_snapshot_line("2026-10-11T02:00:00Z", 100, 80, 10);
        for malformed in [JsonValue::Null, json!({}), json!({"total_tokens": "bad"})] {
            let mut broken: JsonValue = serde_json::from_str(&first).unwrap();
            broken["payload"]["info"]["total_token_usage"] = malformed;
            let mut last: JsonValue = serde_json::from_str(&usage_snapshot_line(
                "2026-10-11T03:00:00Z", 120, 90, 15,
            )).unwrap();
            last["payload"]["info"]["total_token_usage"]["cache_write_input_tokens"] = json!(4);
            last["payload"]["info"]["total_token_usage"]["reasoning_output_tokens"] = json!(3);
            let entry = scan_usage_lines(&dir, &[first.clone(), broken.to_string(), last.to_string()]);
            assert_eq!(entry.events.len(), 2);
            assert_eq!(entry.events.iter().map(|e| e.usage.total_tokens).sum::<u64>(), 135);
            assert_eq!(entry.events[1].usage.input_tokens, 20);
            assert_eq!(entry.events[1].usage.cached_input_tokens, 10);
            assert_eq!(entry.events[1].usage.cache_write_input_tokens, 4);
            assert_eq!(entry.events[1].usage.output_tokens, 5);
            assert_eq!(entry.events[1].usage.reasoning_output_tokens, 3);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn usage_identical_copies_are_counted_once_without_dropping_different_segments() {
        let dir = make_temp_dir("usage-copies");
        let header = json!({"type":"session_meta","payload":{"id":"same","model":"gpt-5.4"}}).to_string();
        let first = usage_snapshot_line("2026-10-11T02:00:00Z", 100, 80, 10);
        let next = usage_snapshot_line("2026-10-11T03:00:00Z", 120, 90, 15);
        let entry = Arc::new(scan_usage_lines(&dir, &[header.clone(), first.clone()]));
        let continued = Arc::new(scan_usage_lines(&dir, &[header, first, next]));
        let mut seen = HashMap::new();
        assert_eq!(unique_usage_events(Arc::clone(&entry), &mut seen).events.len(), 1);
        assert!(unique_usage_events(entry, &mut seen).events.is_empty());
        let remainder = unique_usage_events(continued, &mut seen);
        // 部分重放不是完整复制；不能因遍历顺序选用不同的快照差分。
        assert_eq!(remainder.events.len(), 2);
        let mut reverse = HashMap::new();
        let first = unique_usage_events(Arc::clone(&remainder), &mut reverse);
        assert_eq!(first.events.len(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn usage_parallel_load_preserves_order_contents_and_errors() {
        let dir = make_temp_dir("usage-parallel");
        let mut paths = Vec::new();
        for i in 0..12 {
            let path = dir.join(format!("rollout-{i}.jsonl"));
            let header = json!({"type":"session_meta","payload":{"id":format!("session-{i}"),"model":"gpt-5.4"}}).to_string();
            fs::write(&path, format!("{}\n{}\n", header,
                usage_snapshot_line("2026-10-11T02:00:00Z", 100 + i, 80, 10))).unwrap();
            paths.push(path);
        }
        paths.reverse();
        let loaded = load_usage_entries(&paths).unwrap();
        assert_eq!(loaded.len(), paths.len());
        for (entry, path) in loaded.iter().zip(&paths) {
            let metadata = fs::metadata(path).unwrap();
            let serial = scan_usage_events(path, metadata.len(), metadata.modified().ok()).unwrap();
            assert_eq!(serde_json::to_value(entry.as_ref()).unwrap(), serde_json::to_value(serial).unwrap());
        }
        assert!(load_usage_entries(&[]).unwrap().is_empty());
        assert_eq!(load_usage_entries(&paths[..1]).unwrap().len(), 1);
        paths.push(dir.join("missing.jsonl"));
        assert!(load_usage_entries(&paths).unwrap_err().contains("missing.jsonl"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn usage_counter_reset_uses_valid_last_usage_without_charging_history() {
        let dir = make_temp_dir("usage-reset-last");
        let first = usage_snapshot_line("2026-10-11T02:00:00Z", 100, 80, 10);
        let mut reset: JsonValue = serde_json::from_str(&usage_snapshot_line("2026-10-11T03:00:00Z", 40, 30, 5)).unwrap();
        reset["payload"]["info"]["last_token_usage"] = json!({"input_tokens":20,"cached_input_tokens":10,"output_tokens":2,"total_tokens":22});
        let entry = scan_usage_lines(&dir, &[first, reset.to_string()]);
        assert_eq!(entry.events.iter().map(|e| e.usage.total_tokens).sum::<u64>(), 132);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn usage_cache_shares_unchanged_events_and_reloads_appended_or_truncated_files() {
        let dir = make_temp_dir("usage-cache-refresh");
        let path = dir.join("rollout-cache.jsonl");
        fs::write(&path, usage_snapshot_line("2026-10-11T02:00:00Z", 100, 80, 10)).unwrap();
        let first = load_usage_events(&path).unwrap();
        assert!(Arc::ptr_eq(&first, &load_usage_events(&path).unwrap()));
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, "\n{}", usage_snapshot_line("2026-10-11T03:00:00Z", 120, 90, 15)).unwrap();
        drop(file);
        let appended = load_usage_events(&path).unwrap();
        assert!(!Arc::ptr_eq(&first, &appended));
        assert_eq!(appended.events.iter().map(|e| e.usage.total_tokens).sum::<u64>(), 135);
        fs::write(&path, "{}").unwrap();
        assert!(load_usage_events(&path).unwrap().events.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "只读本机日志，仅输出聚合数与耗时，不输出内容"]
    fn live_usage_audit_and_timing() {
        let config = modules::config::get_user_config();
        let discovery_started = Instant::now();
        let files = usage_rollout_files(&config).unwrap();
        let discovery_ms = discovery_started.elapsed().as_millis();
        println!("usage discovery: files={} discovery_ms={}", files.len(), discovery_ms);
        let bytes: u64 = files.iter().map(|path| fs::metadata(path).unwrap().len()).sum();
        USAGE_SCAN_CACHE.lock().unwrap().clear();
        let started = Instant::now();
        let cold = query_session_usage_windows_with_config(None, None, HashMap::new(), &config).unwrap();
        let cold_ms = started.elapsed().as_millis();
        USAGE_SCAN_CACHE.lock().unwrap().clear();
        let started = Instant::now();
        let disk = query_session_usage_windows_with_config(None, None, HashMap::new(), &config).unwrap();
        let disk_ms = started.elapsed().as_millis();
        let started = Instant::now();
        let warm = query_session_usage_windows_with_config(None, None, HashMap::new(), &config).unwrap();
        let warm_ms = started.elapsed().as_millis();
        for report in [&cold, &disk, &warm] {
            for buckets in [&report.by_day, &report.by_hour, &report.by_model] {
                assert_eq!(buckets.iter().map(|b| b.total_tokens).sum::<u64>(), report.totals.total_tokens);
                assert_eq!(buckets.iter().map(|b| b.input_tokens).sum::<u64>(), report.totals.input_tokens);
                assert_eq!(buckets.iter().map(|b| b.cached_input_tokens).sum::<u64>(), report.totals.cached_input_tokens);
                assert_eq!(buckets.iter().map(|b| b.output_tokens).sum::<u64>(), report.totals.output_tokens);
                assert_eq!(buckets.iter().map(|b| b.request_count).sum::<u64>(), report.totals.request_count);
            }
            for bucket in &report.by_model {
                assert_eq!(report.model_sessions[&bucket.key].iter().map(|s| s.usage.total_tokens).sum::<u64>(), bucket.total_tokens);
            }
        }
        // 正在进行的会话会在两次扫描之间写入，分别对账而不要求快照相等。
        println!("usage audit: files={} MiB={} cold_ms={} disk_ms={} warm_ms={} tokens={} requests={} cost={:?}",
            files.len(), bytes / 1024 / 1024, cold_ms, disk_ms, warm_ms, cold.totals.total_tokens,
            cold.totals.request_count, cold.totals.estimated_cost_usd);
    }

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let unique = uuid::Uuid::new_v4();
        let base_dir =
            std::env::temp_dir().join(format!("{}-{}-{}", prefix, std::process::id(), unique));
        if base_dir.exists() {
            fs::remove_dir_all(&base_dir).expect("cleanup old temp dir");
        }
        fs::create_dir_all(&base_dir).expect("create temp dir");
        base_dir
    }

    fn write_rollout(path: &Path, session_id: &str, marker: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create rollout parent");
        }
        fs::write(
            path,
            format!(
                "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{}\",\"cwd\":\"/tmp/project\",\"model_provider\":\"relay\"}}}}\n{{\"type\":\"event\",\"timestamp\":\"2026-06-02T01:02:03Z\",\"payload\":{{\"marker\":\"{}\"}}}}\n",
                session_id, marker
            ),
        )
        .expect("write rollout");
    }

    #[test]
    fn preview_keeps_complete_list_order_and_search_checks_every_copy_after_append() {
        let root = make_temp_dir("codex-list-preview");
        let scope = SessionReadScope { home: root.clone(), auto_wsl: false, wsl_dirs: Vec::new() };
        let list = |title: Option<&str>, body: Option<&str>, preview: Option<SessionPreview<'_>>| {
            list_sessions_from_scope(&scope, title.map(str::to_owned), body.map(str::to_owned), preview).unwrap()
        };
        for i in 0..SESSION_PREVIEW_SIZE + 4 {
            write_rollout(&root.join(format!("sessions/rollout-{i:04}.jsonl")), &format!("id-{i}"), "unchanged");
        }
        let archive = root.join("archived_sessions/rollout-copy.jsonl");
        write_rollout(&archive, "id-1", "copy");
        fs::write(root.join(SESSION_INDEX_FILE), r#"{"id":"id-1","thread_name":"Archive Example"}"#).unwrap();
        let mut previews = Vec::new();
        let complete = list(None, None, Some(&mut |rows| previews.push(rows)));
        assert_eq!(previews.len(), 1);
        assert_eq!(previews[0].len(), SESSION_PREVIEW_SIZE);
        assert_eq!(complete.len(), SESSION_PREVIEW_SIZE + 4);
        let ordinary = list(None, None, None);
        assert_eq!(serde_json::to_value(complete).unwrap(), serde_json::to_value(ordinary).unwrap());

        let by_title = list(Some("EXAMPLE"), None, Some(&mut |_| panic!("no search previews")));
        assert_eq!(by_title.len(), 1);
        assert_eq!(by_title[0].location_count, 2);
        assert!(list(None, Some("hello.+world"), None).is_empty());
        assert!(list(None, Some("hello.+world"), None).is_empty());
        let mut writer = fs::OpenOptions::new().append(true).open(&archive).unwrap();
        writeln!(writer, "{}", json!({"message": "HELLO.+world"})).unwrap();
        drop(writer);
        let matches = list(None, Some("hello.+world"), Some(&mut |_| panic!("no search previews")));
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].session_id, "id-1");
        assert_eq!(matches[0].location_count, 2);
        assert!(list(None, Some("hello.+worldZ"), None).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn live_rollout_refreshes_search_activity_and_tokens_before_writer_closes() {
        let root = make_temp_dir("codex-live-rollout");
        let scope = SessionReadScope { home: root.clone(), auto_wsl: false, wsl_dirs: Vec::new() };
        let path = root.join("sessions/rollout-live.jsonl");
        write_rollout(&path, "live", "initial");
        let search = || list_sessions_from_scope(&scope, None, Some("new prompt".into()), None).unwrap();
        let stats = || session_token_stats_in_scope(&scope, vec!["live".into()]).unwrap();
        assert!(search().is_empty());
        assert!(stats().is_empty());

        // 模拟 Codex 保持写句柄打开。每次追加后先检查对应的缓存，避免其他读取刷新目录项。
        let mut writer = fs::OpenOptions::new().append(true).open(&path).unwrap();
        let timestamp = "2026-06-02T02:02:03Z";
        writeln!(writer, "{}", json!({
            "type":"event_msg", "timestamp":timestamp,
            "payload":{"type":"user_message","message":"new prompt"}
        })).unwrap();
        writer.flush().unwrap();
        let matches = search();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].title, "new prompt");
        assert_eq!(matches[0].updated_at, Some(DateTime::parse_from_rfc3339(timestamp).unwrap().timestamp()));

        writeln!(writer, "{}", usage_snapshot_line("2026-06-02T03:02:03Z", 100, 80, 10)).unwrap();
        writer.flush().unwrap();
        let totals = stats();
        assert_eq!(totals.len(), 1);
        assert_eq!(totals[0].total_tokens, 110);
        drop(writer);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn preview_title_uses_bounded_prefix_and_respects_index_updates() {
        let root = make_temp_dir("codex-list-title");
        let scope = SessionReadScope { home: root.clone(), auto_wsl: false, wsl_dirs: Vec::new() };
        let path = root.join("sessions/rollout-original.jsonl");
        write_rollout(&path, "fixture", "ignored");
        let mut writer = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(writer, "{}", json!({"type":"event_msg","payload":{"type":"user_message","message":"first   prompt"}})).unwrap();
        drop(writer);
        let list = |query: &str| list_sessions_from_scope(&scope, Some(query.into()), None, None).unwrap();
        assert_eq!(list("first prompt")[0].title, "first prompt");
        fs::write(root.join(SESSION_INDEX_FILE), r#"{"id":"fixture","thread_name":"新标题"}"#).unwrap();
        assert!(list("first prompt").is_empty());
        assert_eq!(list("新标题")[0].title, "新标题");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "Synthetic local/WSL timing test. Set DESKO_SESSION_BENCH_TEMP to test a different filesystem."]
    fn session_list_and_search_timing() {
        let root = std::env::var_os("DESKO_SESSION_BENCH_TEMP")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join(format!("desko-session-bench-{}", uuid::Uuid::new_v4()));
        let dir = root.join("sessions");
        fs::create_dir_all(&dir).unwrap();
        let padding = "x".repeat(64 * 1024);
        for i in 0..1600 {
            let id = format!("session-{i}");
            let body = format!(
                "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"cwd\":\"/projects/demo\"}}}}\n\
                 {{\"type\":\"event_msg\",\"payload\":{{\"type\":\"user_message\",\"message\":\"demo {i}\"}}}}\n\
                 {{\"type\":\"event_msg\",\"payload\":{{\"message\":\"{padding}\"}}}}\n\
                 {{\"type\":\"event_msg\",\"timestamp\":\"2026-06-02T01:02:03Z\"}}\n");
            fs::write(dir.join(format!("rollout-{id}.jsonl")), body).unwrap();
        }
        let instance = CodexSyncInstance {
            id: DEFAULT_INSTANCE_ID.into(), name: "test".into(),
            data_dir: root.clone(), last_pid: None,
        };
        let start = Instant::now();
        let mut preview = Duration::ZERO;
        let cold = load_session_snapshots(&instance, true, Some(&mut |rows| {
            assert_eq!(rows.len(), SESSION_PREVIEW_SIZE);
            preview = start.elapsed();
        })).unwrap();
        assert_eq!(cold.len(), 1600);
        assert!(cold.iter().all(|s| s.fallback_title.as_deref().is_some_and(|v| v.starts_with("demo "))));
        let first = start.elapsed();
        let start = Instant::now();
        let warm = load_session_snapshots(&instance, true, None).unwrap();
        assert_eq!(warm.len(), 1600);
        let second = start.elapsed();
        let filter = CodexSessionSearchFilter { title_query: None, content_query: Some("Missing-Query".into()) };
        let search = || {
            let start = Instant::now();
            let matcher = ContentMatcher::new(filter.content_query.as_deref().unwrap());
            let results = map_rollout_files(&warm, |snapshot| matches_session_search_filter(snapshot, &filter, Some(&matcher))).unwrap();
            assert!(results.into_iter().all(|result| !result.unwrap()));
            start.elapsed()
        };
        println!("1600 rollouts, 100 MiB: preview={preview:?} first={first:?} warm={second:?} search={:?} repeat={:?}", search(), search());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rollout_details_reuse_title_and_activity_until_file_changes() {
        let root = make_temp_dir("codex-rollout-read-cache");
        let path = root.join("rollout-test.jsonl");
        write_rollout(&path, "session-1", "original");
        let first = load_rollout_details(&path).unwrap();
        assert_eq!(first.id.as_deref(), Some("session-1"));
        assert_eq!(first.fallback_title.get_or_init(|| first_rollout_user_title(&path)), &None);
        let updated = resolve_thread_snapshot_updated_at_seconds(None, &path, &first).unwrap();
        assert!(first.activity.get().is_some());
        assert!(Arc::ptr_eq(&first, &load_rollout_details(&path).unwrap()));
        #[cfg(windows)]
        {
            let canonical = fs::canonicalize(&path).unwrap();
            assert!(Arc::ptr_eq(&first, &load_rollout_details(&canonical).unwrap()));
        }

        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, "{}", json!({
            "type":"event_msg", "timestamp":"2026-06-02T02:02:03Z",
            "payload":{"type":"user_message","message":"新会话标题"}
        })).unwrap();
        drop(file);
        let second = load_rollout_details(&path).unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(second.fallback_title.get_or_init(|| first_rollout_user_title(&path)).as_deref(), Some("新会话标题"));
        assert_eq!(resolve_thread_snapshot_updated_at_seconds(None, &path, &second), Some(updated + 3600));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn opening_a_listed_session_uses_newer_copy_in_another_root() {
        let root = make_temp_dir("codex-session-open-latest");
        let path = root.join("sessions/rollout-original.jsonl");
        write_rollout(&path, "opened", "original");
        let optional_root = root.join("extra");
        let instance = |id: &str, data_dir: PathBuf| CodexSyncInstance {
            id: id.into(), name: id.into(), data_dir, last_pid: None,
        };
        let main = instance(DEFAULT_INSTANCE_ID, root.clone());
        let extra = instance("extra", optional_root.clone());
        let instances = [main, extra];
        assert_eq!(resolve_latest_session_rollout(&instances, "opened").unwrap(), path);

        let newer = optional_root.join("sessions/rollout-newer.jsonl");
        write_rollout(&newer, "opened", "newer");
        let mut file = fs::OpenOptions::new().append(true).open(&newer).unwrap();
        use std::io::Write as _;
        writeln!(file, "{}", json!({"timestamp":"2099-12-31T00:00:00Z","type":"event_msg","payload":{"type":"user_message"}})).unwrap();
        drop(file);
        assert_eq!(resolve_latest_session_rollout(&instances, "opened").unwrap(), newer);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rollout_title_skips_injected_context_and_tool_output() {
        let temp = make_temp_dir("codex-title-fallback");
        let path = temp.join("rollout.jsonl");
        let lines = [
            json!({"type":"response_item","payload":{"type":"message","role":"user","content":[
                {"type":"input_text","text":"<environment_context>cwd: /var/tmp</environment_context>"}
            ]}}),
            json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[
                {"type":"output_text","text":"assistant message"}
            ]}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":"检查   下载路径"}}),
        ];
        fs::write(&path, lines.map(|line| line.to_string()).join("\n")).unwrap();
        assert_eq!(first_rollout_user_title(&path).as_deref(), Some("检查 下载路径"));
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn usage_sources_merge_extra_homes_and_archives_without_recounting_path_aliases() {
        let root = make_temp_dir("codex-extra-usage-sources");
        let default_home = root.join("default");
        let extra_home = root.join("extra");
        for (home, session_dir, id, input) in [
            (&default_home, "sessions", "native", 100),
            (&extra_home, "archived_sessions", "wsl", 200),
        ] {
            let dir = home.join(session_dir).join("2026/10/16");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(format!("rollout-{}.jsonl", id)), [
                json!({"type":"session_meta","payload":{"id":id,"model":"gpt-5.4"}}).to_string(),
                usage_snapshot_line("2026-10-16T01:00:00Z", input, 0, 10),
            ].join("\n")).unwrap();
            fs::write(dir.join("unrelated.jsonl"), "{}").unwrap();
        }
        let files = usage_rollout_files_in_dirs(&[
            default_home.clone(), extra_home.clone(), default_home.join("."),
            extra_home.join("../extra"), root.join("missing-default"),
        ]).unwrap();
        assert_eq!(files.len(), 2);
        let entries = files.iter().map(|path| load_usage_events(path).unwrap()).collect::<Vec<_>>();
        assert_eq!(entries.iter().flat_map(|entry| &entry.events).map(|event| event.usage.total_tokens).sum::<u64>(), 320);
        assert_eq!(entries.iter().filter_map(|entry| entry.session_id.as_deref()).collect::<HashSet<_>>(), HashSet::from(["native", "wsl"]));

        let dirs = normalize_usage_extra_dirs(vec![
            format!(" {} ", extra_home.display()), String::new(), extra_home.to_string_lossy().to_string(),
        ]).unwrap();
        assert_eq!(dirs, vec![extra_home.to_string_lossy().to_string()]);
        assert!(normalize_usage_extra_dirs(vec!["relative/.codex".into()]).is_err());
        #[cfg(windows)]
        assert!(normalize_usage_extra_dirs(vec![r"\\wsl.localhost\Ubuntu\home\user\.codex".into()]).is_ok());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "只读真实 WSL 目录，验证自动发现与手动路径别名合并"]
    fn live_wsl_sources_do_not_recount_manual_aliases() {
        let homes = modules::codex_session_wsl::discover_usage_dirs();
        assert!(!homes.is_empty());
        let mut config = modules::config::UserConfig {
            codex_usage_auto_wsl: false,
            codex_usage_extra_dirs: homes.iter().map(|home| home.to_string_lossy().replace("wsl.localhost", "wsl$")).collect(),
            ..Default::default()
        };
        let manual = usage_rollout_files(&config).unwrap();
        assert!(!manual.is_empty());
        config.codex_usage_auto_wsl = true;
        let automatic = usage_rollout_files(&config).unwrap();
        assert_eq!(automatic.len(), manual.len());
        println!("默认目录与 WSL 合并后共 {} 份 rollout，手动别名未重复计入", automatic.len());
    }

    #[test]
    fn resolve_thread_snapshot_updated_at_prefers_rollout_activity_when_index_is_stale() {
        let base_dir = make_temp_dir("codex-session-updated-at-drift-test");
        let rollout_path = base_dir.join("rollout-session-1.jsonl");
        write_rollout(&rollout_path, "session-1", "activity");
        let stale_index = json!({
            "id": "session-1",
            "thread_name": "Old index",
            "updated_at": "2024-01-01T00:00:00.000000Z",
        });

        assert_eq!(
            resolve_thread_snapshot_updated_at_seconds(Some(&stale_index), &rollout_path, &load_rollout_details(&rollout_path).unwrap()),
            Some(1_780_362_123)
        );

        fs::remove_dir_all(&base_dir).expect("cleanup temp dir");
    }

    #[test]
    fn resolve_thread_snapshot_updated_at_keeps_index_when_close_to_rollout_activity() {
        let base_dir = make_temp_dir("codex-session-updated-at-index-test");
        let rollout_path = base_dir.join("rollout-session-1.jsonl");
        write_rollout(&rollout_path, "session-1", "activity");
        let current_index = json!({
            "id": "session-1",
            "thread_name": "Current index",
            "updated_at": "2026-06-02T01:30:00.000000Z",
        });

        assert_eq!(
            resolve_thread_snapshot_updated_at_seconds(Some(&current_index), &rollout_path, &load_rollout_details(&rollout_path).unwrap()),
            Some(1_780_363_800)
        );

        fs::remove_dir_all(&base_dir).expect("cleanup temp dir");
    }

    #[test]
    fn conversation_search_matches_raw_keyword_anywhere_in_rollout() {
        let base_dir = make_temp_dir("codex-session-keyword-search-test");
        let rollout_path = base_dir.join("rollout-keyword.jsonl");
        fs::write(
            &rollout_path,
            concat!(
                "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call_output\",\"output\":\"needle only appears in command output\"}}\n",
                "{\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"中文关键字\"}}\n",
            ),
        )
        .expect("write rollout");

        assert!(
            ContentMatcher::new("NEEDLE ONLY").search(&rollout_path)
                .expect("search ascii keyword")
        );
        assert!(
            ContentMatcher::new("中文关键字").search(&rollout_path)
                .expect("search unicode keyword")
        );
        assert!(
            !ContentMatcher::new("missing").search(&rollout_path)
                .expect("search missing keyword")
        );

        fs::remove_dir_all(&base_dir).expect("cleanup temp dir");
    }

    #[test]
    fn conversation_search_matches_keyword_across_read_chunks() {
        let base_dir = make_temp_dir("codex-session-keyword-chunk-test");
        let rollout_path = base_dir.join("rollout-keyword.jsonl");
        let mut content = vec![b'a'; CONTENT_SEARCH_READ_CHUNK_BYTES - 3];
        content.extend_from_slice(b"Sea");
        content.extend_from_slice(b"rchable");
        fs::write(&rollout_path, content).expect("write rollout");

        assert!(
            ContentMatcher::new("searchable").search(&rollout_path)
                .expect("search chunked keyword")
        );

        fs::remove_dir_all(&base_dir).expect("cleanup temp dir");
    }

    #[test]
    fn trash_round_trip_keeps_a_copy_then_restores_file_and_index() {
        let base_dir = make_temp_dir("codex-session-trash-test");
        let instance_dir = base_dir.join("codex");
        let source_root = instance_dir.join("sessions").join("2026").join("10");
        let rollout_path = source_root.join("rollout-session-1.jsonl");
        let sibling_path = source_root.join("rollout-session-2.jsonl");
        write_rollout(&rollout_path, "session-1", "keep me");
        write_rollout(&sibling_path, "session-2", "leave me");
        let index_path = instance_dir.join(SESSION_INDEX_FILE);
        fs::write(
            &index_path,
            format!(
                "{}\n{}\n",
                json!({ "id": "session-1", "thread_name": "第一条" }),
                json!({ "id": "session-2", "thread_name": "第二条" })
            ),
        )
        .expect("write session index");

        let instance = CodexSyncInstance {
            id: DEFAULT_INSTANCE_ID.to_string(),
            name: DEFAULT_INSTANCE_NAME.to_string(),
            data_dir: instance_dir.clone(),
            last_pid: None,
        };
        let snapshot = ThreadSnapshot {
            id: "session-1".to_string(),
            title: "第一条".to_string(),
            cwd: "/tmp/project".to_string(),
            project_name: None,
            fallback_title: None,
            details: None,
            updated_at: None,
            rollout_path: rollout_path.clone(),
            session_index_entry: json!({ "id": "session-1", "thread_name": "第一条" }),
            source_root: source_root.clone(),
        };
        let trash_base_dir = base_dir.join(SESSION_TRASH_ROOT_DIR);
        let trash_batch_dir = trash_base_dir.join("20261012-000000");
        fs::create_dir_all(&trash_batch_dir).expect("create trash batch dir");

        trash_snapshots_for_instance(&instance, &trash_batch_dir, std::slice::from_ref(&snapshot))
            .expect("move session to trash");

        // 官方目录里这条已经没了，索引也只留兄弟那条
        assert!(!rollout_path.exists(), "原始 rollout 应已移除");
        assert!(sibling_path.exists(), "不该动到没选中的会话");
        let index_after_trash = fs::read_to_string(&index_path).expect("read index after trash");
        assert!(!index_after_trash.contains("session-1"));
        assert!(index_after_trash.contains("session-2"));

        let entries = load_trash_entries_from_root(&trash_base_dir).expect("load trash entries");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].manifest.session_id, "session-1");
        assert_eq!(
            entries[0].manifest.relative_rollout_path,
            "rollout-session-1.jsonl"
        );
        assert!(primary_trash_rollout_path(&entries[0]).exists(), "留底文件必须还在");

        restore_trashed_session_entry(&entries[0]).expect("restore session");
        assert!(rollout_path.exists(), "会话文件应回到原位置");
        let index_after_restore = fs::read_to_string(&index_path).expect("read index after restore");
        assert!(index_after_restore.contains("session-1"));
        assert!(index_after_restore.contains("session-2"));
        assert!(
            load_trash_entries_from_root(&trash_base_dir)
                .expect("reload trash entries")
                .is_empty(),
            "恢复后回收站条目应清掉"
        );

        fs::remove_dir_all(&base_dir).expect("cleanup temp dir");
    }

    #[test]
    fn rewrite_session_index_keeps_unparsable_lines_and_the_rest() {
        let base_dir = make_temp_dir("codex-session-index-rewrite-test");
        let index_path = base_dir.join(SESSION_INDEX_FILE);
        fs::write(
            &index_path,
            format!(
                "{}\nnot json at all\n{}\n",
                json!({ "id": "gone" }),
                json!({ "id": "kept" })
            ),
        )
        .expect("write index");
        let snapshots = vec![ThreadSnapshot {
            id: "gone".to_string(),
            title: String::new(),
            cwd: String::new(),
            project_name: None,
            fallback_title: None,
            details: None,
            updated_at: None,
            rollout_path: base_dir.join("missing.jsonl"),
            session_index_entry: JsonValue::Null,
            source_root: base_dir.clone(),
        }];

        rewrite_session_index_without_ids(&base_dir, &snapshots).expect("rewrite index");

        let retained = fs::read_to_string(&index_path).expect("read index");
        assert!(!retained.contains("\"gone\""));
        assert!(retained.contains("\"kept\""));
        // 读不懂的行原样留着：不能因为一行坏掉就把整份索引重写空
        assert!(retained.contains("not json at all"));

        fs::remove_dir_all(&base_dir).expect("cleanup temp dir");
    }

    fn usage_snapshot_line(timestamp: &str, input: u64, cached: u64, output: u64) -> String {
        json!({
            "timestamp": timestamp,
            "type": "event_msg",
            "payload": {
                "type": "token_count",
                "info": {
                    "total_token_usage": {
                        "input_tokens": input,
                        "cached_input_tokens": cached,
                        "cache_write_input_tokens": 0,
                        "output_tokens": output,
                        "reasoning_output_tokens": 0,
                        "total_tokens": input + output
                    }
                }
            }
        })
        .to_string()
    }

    #[test]
    fn session_and_usage_billing_share_models_cache_discount_and_request_deduplication() {
        let _lock = modules::test_support::env_lock().lock().unwrap();
        struct ResetHome(Option<std::ffi::OsString>);
        impl Drop for ResetHome {
            fn drop(&mut self) {
                match &self.0 {
                    Some(value) => std::env::set_var("CODEX_HOME", value),
                    None => std::env::remove_var("CODEX_HOME"),
                }
            }
        }
        let _reset = ResetHome(std::env::var_os("CODEX_HOME"));
        let config = modules::config::UserConfig { codex_usage_auto_wsl: false, ..Default::default() };
        let root = make_temp_dir("codex-session-billing");
        let dir = root.join("sessions");
        fs::create_dir_all(&dir).unwrap();
        // 续接的文件首条累计中已有历史用量，本次请求仅为 100 万输入 / 10 万输出。
        let mut first: JsonValue = serde_json::from_str(&usage_snapshot_line(
            "2026-10-11T02:00:00Z", 10_000_000, 8_000_000, 1_000_000,
        )).unwrap();
        first["payload"]["info"]["last_token_usage"] = json!({
            "input_tokens": 1_000_000, "cached_input_tokens": 800_000,
            "cache_write_input_tokens": 0, "output_tokens": 100_000,
            "reasoning_output_tokens": 0, "total_tokens": 1_100_000
        });
        let lines = [
            json!({"type":"session_meta","payload":{"id":"billing","cwd":"C:\\billing","model":"openai/gpt-5.4-2026-03-05"}}).to_string(),
            first.to_string(),
            first.to_string(),
            usage_model_line("turn_context", "gpt-5.4-mini"),
            usage_snapshot_line("2026-10-11T03:00:00Z", 10_500_000, 8_400_000, 1_050_000),
            // CLI / IDE 的重复快照不能再加金额或请求数。
            usage_snapshot_line("2026-10-11T03:00:01Z", 10_500_000, 8_400_000, 1_050_000),
            r#"{"timestamp":"2026-10-11T03:00:02Z","type":"event_msg","payload":{"type":"token_count","info":null}}"#.to_string(),
        ];
        let path = dir.join("rollout-billing.jsonl");
        fs::write(&path, lines.join("\n")).unwrap();
        fs::write(root.join(SESSION_INDEX_FILE), json!({"id":"billing","thread_name":"Billing session"}).to_string()).unwrap();
        std::env::set_var("CODEX_HOME", &root);
        let scope = SessionReadScope { home: root.clone(), auto_wsl: false, wsl_dirs: Vec::new() };
        let stats = session_token_stats_in_scope(&scope, vec!["billing".into()]).unwrap();
        let report = query_session_usage_with_config(None, None, &config).unwrap();
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].request_count, 2);
        assert_eq!(stats[0].input_tokens, 1_500_000);
        assert_eq!(stats[0].cached_input_tokens, 1_200_000);
        assert_eq!(stats[0].output_tokens, 150_000);
        assert_eq!(stats[0].total_tokens, 1_650_000);
        assert_eq!(report.totals.request_count, stats[0].request_count);
        assert!((stats[0].estimated_cost_usd.unwrap() - 2.53).abs() < 1e-10);
        assert_eq!(report.totals.estimated_cost_usd, stats[0].estimated_cost_usd);
        assert_eq!(report.totals.total_tokens, stats[0].total_tokens);
        let environment = modules::codex_session_wsl::usage_environment(&root);
        let directory = &report.by_environment[&environment].by_directory["C:\\billing"];
        assert_eq!(directory.totals.total_tokens, report.totals.total_tokens);
        assert_eq!(directory.totals.estimated_cost_usd, report.totals.estimated_cost_usd);
        assert_eq!(directory.by_hour[0].total_tokens, report.by_hour[0].total_tokens);
        assert!((report.by_day.iter().map(|row| row.estimated_cost_usd.unwrap()).sum::<f64>() - 2.53).abs() < 1e-10);
        assert!((report.by_hour.iter().map(|row| row.estimated_cost_usd.unwrap()).sum::<f64>() - 2.53).abs() < 1e-10);
        assert!((report.by_model.iter().map(|row| row.estimated_cost_usd.unwrap()).sum::<f64>() - 2.53).abs() < 1e-10);
        for model in &report.by_model {
            let sessions = &report.model_sessions[&model.key];
            assert_eq!(sessions.len(), 1);
            assert_eq!(sessions[0].usage.key, "billing");
            assert_eq!(sessions[0].usage.label, "Billing session");
            assert_eq!(sessions[0].cwd, "C:\\billing");
            assert_eq!(sessions[0].usage.total_tokens, model.total_tokens);
            assert_eq!(sessions[0].usage.cached_input_tokens, model.cached_input_tokens);
            assert_eq!(sessions[0].usage.request_count, model.request_count);
            assert_eq!(sessions[0].usage.estimated_cost_usd, model.estimated_cost_usd);
        }
        let wire = serde_json::to_value(&report).unwrap();
        assert_eq!(wire["modelSessions"]["gpt-5.4"][0]["key"], "billing");
        assert_eq!(wire["modelSessions"]["gpt-5.4"][0]["totalTokens"], 1_100_000);
        // 缓存必须限制在输入以内；推理已在输出内，不再叠加。
        let usage = RolloutTokenUsage { input_tokens: 100, cached_input_tokens: 200,
            cache_write_input_tokens: 0, output_tokens: 10, reasoning_output_tokens: 8, total_tokens: 110 };
        assert!((estimate_usage_cost("gpt-5.4", usage, &usage_pricing::BUILTIN).unwrap() - 0.000175).abs() < 1e-10);
        // 时间窗口只筛选增量，不能把前一天的累计按新模型再次计价。
        let from = DateTime::parse_from_rfc3339("2026-10-11T02:30:00Z").unwrap().timestamp();
        let filtered = query_session_usage_with_config(Some(from), None, &config).unwrap();
        assert_eq!(filtered.totals.request_count, 1);
        assert!((filtered.totals.estimated_cost_usd.unwrap() - 0.33).abs() < 1e-10);
        assert!(!filtered.model_sessions.contains_key("gpt-5.4"));
        assert_eq!(filtered.model_sessions["gpt-5.4-mini"][0].usage.total_tokens, 550_000);
        let directory = &filtered.by_environment[&environment].by_directory["C:\\billing"];
        assert_eq!(directory.model_sessions["gpt-5.4-mini"][0].usage.total_tokens, 550_000);
        assert!(!directory.model_sessions.contains_key("gpt-5.4"));

        // 批量窗口与各自单独查询完全同账，包含会话数、模型、金额和截止边界。
        let to = DateTime::parse_from_rfc3339("2026-10-11T03:30:00Z").unwrap().timestamp();
        let windows = HashMap::from([
            ("today".into(), Some(from)),
            ("week".into(), Some(from - 6 * 86400)),
            ("month".into(), Some(from - 29 * 86400)),
            ("all".into(), None),
        ]);
        let batch = super::query_session_usage_windows_with_config(None, Some(to), windows.clone(), &config).unwrap();
        assert_eq!(batch.windows.len(), 3);
        for (key, start) in windows {
            let actual = if key == "all" { &batch } else { &batch.windows[&key] };
            let expected = query_session_usage_with_config(start, Some(to), &config).unwrap();
            let mut actual = serde_json::to_value(actual).unwrap();
            let mut expected = serde_json::to_value(expected).unwrap();
            for value in [&mut actual, &mut expected] {
                value.as_object_mut().unwrap().remove("scanMillis");
                value.as_object_mut().unwrap().remove("windows");
                if let Some(environments) = value["byEnvironment"].as_object_mut() {
                    for report in environments.values_mut() {
                        report.as_object_mut().unwrap().remove("scanMillis");
                        if let Some(directories) = report.get_mut("byDirectory").and_then(JsonValue::as_object_mut) {
                            for directory in directories.values_mut() {
                                directory.as_object_mut().unwrap().remove("scanMillis");
                            }
                        }
                    }
                }
            }
            assert_eq!(actual, expected, "window {key}");
        }
        assert!(super::query_session_usage_windows_with_config(None, None,
            HashMap::from([("arbitrary-window".into(), None)]), &config).is_err());

        // 同一线程换分页文件后，会话页必须继续累加，不能只拿其中一个文件。
        let mut continued: JsonValue = serde_json::from_str(&usage_snapshot_line(
            "2026-10-11T03:30:00Z", 10_500_000, 8_400_000, 1_050_000,
        )).unwrap();
        continued["payload"]["info"]["last_token_usage"] = json!({"total_tokens": 0});
        fs::write(dir.join("rollout-billing-part2.jsonl"), [
            json!({"type":"session_meta","payload":{"id":"billing","model":"gpt-5.4-mini"}}).to_string(),
            continued.to_string(),
            usage_snapshot_line("2026-10-11T04:00:00Z", 10_600_000, 8_480_000, 1_060_000),
        ].join("\n")).unwrap();
        let combined = session_token_stats_in_scope(&scope, vec!["billing".into()]).unwrap();
        let report = query_session_usage_with_config(None, None, &config).unwrap();
        assert_eq!(combined.len(), 1);
        assert_eq!(combined[0].request_count, 3);
        assert_eq!(combined[0].input_tokens, 1_600_000);
        assert_eq!(combined[0].cached_input_tokens, 1_280_000);
        assert_eq!(combined[0].output_tokens, 160_000);
        assert_eq!(combined[0].total_tokens, 1_760_000);
        assert!((combined[0].estimated_cost_usd.unwrap() - 2.596).abs() < 1e-10);
        assert_eq!(report.totals.estimated_cost_usd, combined[0].estimated_cost_usd);
        assert_eq!(report.totals.total_tokens, combined[0].total_tokens);
        assert_eq!(report.totals.file_count, 2);
        assert_eq!(report.totals.session_count, 1);
        let mini = &report.model_sessions["gpt-5.4-mini"];
        assert_eq!(mini.len(), 1);
        assert_eq!(mini[0].usage.total_tokens, 660_000);
        assert_eq!(mini[0].usage.request_count, 2);
        assert_eq!(mini[0].last_used_at, DateTime::parse_from_rfc3339("2026-10-11T04:00:00Z").unwrap().timestamp());
        for buckets in [&report.by_day, &report.by_hour, &report.by_model] {
            assert!((buckets.iter().map(|row| row.estimated_cost_usd.unwrap()).sum::<f64>() - 2.596).abs() < 1e-10);
        }
        // 额外来源保留自己的标题与目录；没有模型的用量也必须能追溯。
        let extra_home = root.join("extra");
        fs::create_dir_all(extra_home.join("archived_sessions")).unwrap();
        fs::write(extra_home.join(SESSION_INDEX_FILE), json!({"id":"extra","thread_name":"Extra session"}).to_string()).unwrap();
        fs::write(extra_home.join("archived_sessions/rollout-extra.jsonl"), [
            json!({"type":"session_meta","payload":{"id":"extra","cwd":"/home/user/demo"}}).to_string(),
            usage_snapshot_line("2026-10-11T05:00:00Z", 100, 80, 10),
        ].join("\n")).unwrap();
        let extra_config = modules::config::UserConfig {
            codex_usage_extra_dirs: vec![extra_home.to_string_lossy().to_string()], ..config
        };
        let report = query_session_usage_with_config(None, None, &extra_config).unwrap();
        let unknown = &report.model_sessions["unknown"][0];
        assert_eq!(unknown.usage.key, "extra");
        assert_eq!(unknown.usage.label, "Extra session");
        assert_eq!(unknown.cwd, "/home/user/demo");
        assert_eq!(unknown.usage.total_tokens, 110);
        assert_eq!(unknown.usage.estimated_cost_usd, None);
        for model in &report.by_model {
            assert_eq!(report.model_sessions[&model.key].iter().map(|session| session.usage.total_tokens).sum::<u64>(), model.total_tokens);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn usage_resumed_zero_snapshot_sets_baseline_without_charging_history() {
        let dir = make_temp_dir("codex-resumed-zero");
        let mut first: JsonValue = serde_json::from_str(&usage_snapshot_line(
            "2026-10-11T02:00:00Z", 1_000_000, 800_000, 100_000,
        )).unwrap();
        first["payload"]["info"]["last_token_usage"] = json!({
            "input_tokens": 0, "cached_input_tokens": 0,
            "cache_write_input_tokens": 0, "output_tokens": 0,
            "reasoning_output_tokens": 0, "total_tokens": 0
        });
        let entry = scan_usage_lines(&dir, &[
            usage_model_line("turn_context", "gpt-5.4"),
            first.to_string(),
            first.to_string(),
            usage_snapshot_line("2026-10-11T03:00:00Z", 1_100_000, 880_000, 110_000),
        ]);
        assert_eq!(entry.events.len(), 1);
        assert_eq!(entry.events[0].usage.input_tokens, 100_000);
        assert_eq!(entry.events[0].usage.cached_input_tokens, 80_000);
        assert_eq!(entry.events[0].usage.output_tokens, 10_000);
        assert!((estimate_usage_cost("gpt-5.4", entry.events[0].usage, &usage_pricing::BUILTIN).unwrap() - 0.22).abs() < 1e-10);

        // 缺少有效的本次用量时，旧记录继续使用累计值。
        for last in [JsonValue::Null, json!({})] {
            first["payload"]["info"]["last_token_usage"] = last;
            let legacy = scan_usage_lines(&dir, &[first.to_string()]);
            assert_eq!(legacy.events.len(), 1);
            assert_eq!(legacy.events[0].usage.input_tokens, 1_000_000);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn usage_prices_new_models_from_cached_tokens_without_rescanning_logs() {
        let dir = make_temp_dir("codex-dynamic-prices");
        let source = dir.join("rollout-usage-1.jsonl");
        let lines = [
            usage_model_line("turn_context", "gpt-future"),
            usage_snapshot_line("2026-10-27T01:00:00Z", 1_000_000, 800_000, 100_000),
        ];
        fs::write(&source, format!("{}\n", lines.join("\n"))).unwrap();
        let cached = load_usage_events(&source).unwrap();
        let restored = usage_cache::read(&source, cached.file_len, cached.modified_at).unwrap();
        assert!(!serde_json::to_string(&restored).unwrap().contains("estimated_cost_usd"));
        let mut prices = (**usage_pricing::BUILTIN).clone();
        for expected in [None, Some(2.34), Some(4.68)] {
            if let Some(cost) = expected {
                let factor = cost / 2.34;
                prices.insert("gpt-future".into(), [3.0 * factor, 0.3 * factor, 15.0 * factor]);
            }
            let current = load_usage_events(&source).unwrap();
            assert!(Arc::ptr_eq(&cached, &current));
            let mut totals = CodexUsageTotals::default();
            let (mut days, mut hours, mut models) = (HashMap::new(), HashMap::new(), HashMap::new());
            accumulate_usage_entry(&current, None, None, &mut days, &mut hours, &mut models, &mut totals, &prices);
            match expected {
                Some(cost) => assert!((totals.estimated_cost_usd.unwrap() - cost).abs() < 1e-10),
                None => assert_eq!(totals.estimated_cost_usd, None),
            }
            let mut disk_totals = CodexUsageTotals::default();
            let (mut days, mut hours, mut models) = (HashMap::new(), HashMap::new(), HashMap::new());
            accumulate_usage_entry(&restored, None, None, &mut days, &mut hours, &mut models, &mut disk_totals, &prices);
            assert_eq!(disk_totals.estimated_cost_usd, totals.estimated_cost_usd);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn usage_cost_prices_terra_and_keeps_mixed_model_totals_priced() {
        let dir = make_temp_dir("codex-terra-billing");
        let entry = scan_usage_lines(&dir, &[
            usage_model_line("turn_context", "OpenAI/GPT-6.1-TERRA-20261027"),
            usage_snapshot_line("2026-10-27T01:00:00Z", 1_000_000, 800_000, 100_000),
            usage_model_line("turn_context", "gpt-6.1-sol"),
            usage_snapshot_line("2026-10-27T02:00:00Z", 2_000_000, 1_600_000, 200_000),
        ]);
        let mut totals = CodexUsageTotals::default();
        let (mut days, mut hours, mut models) = (HashMap::new(), HashMap::new(), HashMap::new());
        accumulate_usage_entry(&entry, None, None, &mut days, &mut hours, &mut models, &mut totals, &usage_pricing::BUILTIN);
        // Terra: 200k 净输入 × $1 + 800k 缓存 × $0.05 + 100k 输出 × $5 = $0.74。
        assert!((models["gpt-6.1-terra"].estimated_cost_usd.unwrap() - 0.74).abs() < 1e-10);
        assert_eq!(totals.request_count, 2);
        assert!((totals.estimated_cost_usd.unwrap() - 2.22).abs() < 1e-10);
        assert!((days.values().map(|day| day.estimated_cost_usd.unwrap()).sum::<f64>() - 2.22).abs() < 1e-10);
        assert!((hours.values().map(|hour| hour.estimated_cost_usd.unwrap()).sum::<f64>() - 2.22).abs() < 1e-10);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn usage_cost_keeps_unpriced_models_distinct_from_zero() {
        assert_eq!(CodexUsageTotals::default().estimated_cost_usd, Some(0.0));
        let dir = make_temp_dir("codex-unpriced-billing");
        let entry = scan_usage_lines(&dir, &[
            usage_model_line("turn_context", "gpt-6.1-sol"),
            usage_snapshot_line("2026-10-11T02:00:00Z", 100, 80, 5),
            usage_model_line("turn_context", "custom/未知模型"),
            usage_snapshot_line("2026-10-11T03:00:00Z", 150, 120, 9),
        ]);
        let mut totals = CodexUsageTotals::default();
        let (mut days, mut hours, mut models) = (HashMap::new(), HashMap::new(), HashMap::new());
        accumulate_usage_entry(&entry, None, None, &mut days, &mut hours, &mut models, &mut totals, &usage_pricing::BUILTIN);
        assert_eq!(totals.request_count, 2);
        assert_eq!(totals.estimated_cost_usd, None);
        assert_eq!(days.values().next().unwrap().estimated_cost_usd, None);
        assert!(models["gpt-6.1-sol"].estimated_cost_usd.unwrap() > 0.0);
        assert_eq!(models["未知模型"].estimated_cost_usd, None);
        assert_eq!(normalize_usage_model("OpenAI/GPT-6.1-SOL-20261001"), "gpt-6.1-sol");
        fs::remove_dir_all(dir).unwrap();
    }

    fn usage_model_line(kind: &str, model: &str) -> String {
        json!({ "type": kind, "payload": { "model": model } }).to_string()
    }

    fn scan_usage_lines(dir: &Path, lines: &[String]) -> UsageFileEntry {
        let path = dir.join("rollout-usage-1.jsonl");
        fs::write(&path, format!("{}\n", lines.join("\n"))).expect("写入用量 rollout");
        let metadata = fs::metadata(&path).expect("读 rollout 信息");
        let entry = super::scan_usage_events(&path, metadata.len(), metadata.modified().ok())
            .expect("扫用量");
        fs::remove_file(&path).expect("清理 rollout");
        entry
    }

    #[test]
    fn usage_day_buckets_sum_back_to_final_cumulative() {
        let dir = make_temp_dir("codex-usage-sum");
        let entry = scan_usage_lines(
            &dir,
            &[
                usage_model_line("session_meta", "gpt-test"),
                usage_snapshot_line("2026-10-11T02:00:00.000Z", 100, 80, 5),
                // info 为 null 的快照只带额度，跳过但不能断掉差分链
                r#"{"timestamp":"2026-10-11T02:00:05.000Z","type":"event_msg","payload":{"type":"token_count","info":null}}"#.to_string(),
                usage_snapshot_line("2026-10-11T03:00:00.000Z", 150, 120, 9),
                r#"{"type":"response_item","payload":{"type":"message"}}"#.to_string(),
                // 与上一条完全相同：本轮没有用量，不该进轮次计数
                usage_snapshot_line("2026-10-11T03:10:00.000Z", 150, 120, 9),
            ],
        );

        let mut by_day = HashMap::<String, CodexUsageBucket>::new();
        let mut by_hour = HashMap::<i64, CodexUsageBucket>::new();
        let mut by_model = HashMap::<String, CodexUsageBucket>::new();
        let mut totals = CodexUsageTotals::default();
        assert!(accumulate_usage_entry(&entry, None, None, &mut by_day, &mut by_hour, &mut by_model, &mut totals, &usage_pricing::BUILTIN));

        // 图的账必须等于「会话」档那条累计值，否则同屏两个数互相打脸
        assert_eq!(totals.input_tokens, 150);
        assert_eq!(totals.cached_input_tokens, 120);
        assert_eq!(totals.output_tokens, 9);
        assert_eq!(totals.total_tokens, 159);
        assert_eq!(totals.request_count, 2);
        let day_total = by_day
            .values()
            .map(|bucket| bucket.total_tokens)
            .sum::<u64>();
        assert_eq!(day_total, 159);
        assert_eq!(
            by_day
                .values()
                .map(|bucket| bucket.request_count)
                .sum::<u64>(),
            2
        );
        fs::remove_dir_all(&dir).expect("cleanup temp dir");
    }

    #[test]
    fn usage_model_follows_turn_context_and_splits_buckets() {
        let dir = make_temp_dir("codex-usage-model");
        let entry = scan_usage_lines(
            &dir,
            &[
                usage_model_line("session_meta", "gpt-sol"),
                usage_snapshot_line("2026-10-11T02:00:00.000Z", 100, 80, 5),
                usage_snapshot_line("2026-10-11T02:05:00.000Z", 130, 110, 7),
                usage_model_line("turn_context", "gpt-luna"),
                usage_snapshot_line("2026-10-11T02:10:00.000Z", 180, 160, 12),
            ],
        );

        let mut by_day = HashMap::<String, CodexUsageBucket>::new();
        let mut by_hour = HashMap::<i64, CodexUsageBucket>::new();
        let mut by_model = HashMap::<String, CodexUsageBucket>::new();
        let mut totals = CodexUsageTotals::default();
        accumulate_usage_entry(&entry, None, None, &mut by_day, &mut by_hour, &mut by_model, &mut totals, &usage_pricing::BUILTIN);

        assert_eq!(by_model.len(), 2);
        // 头两条快照都还是 gpt-sol：累计起算那一条整笔归它
        assert_eq!(by_model["gpt-sol"].total_tokens, 137);
        assert_eq!(by_model["gpt-sol"].input_tokens, 130);
        assert_eq!(by_model["gpt-sol"].request_count, 2);
        assert_eq!(by_model["gpt-luna"].total_tokens, 55);
        assert_eq!(by_model["gpt-luna"].cached_input_tokens, 50);
        fs::remove_dir_all(&dir).expect("cleanup temp dir");
    }

    #[test]
    fn usage_cumulative_drop_clamps_to_zero() {
        let dir = make_temp_dir("codex-usage-drop");
        let entry = scan_usage_lines(
            &dir,
            &[
                usage_model_line("session_meta", "gpt-sol"),
                usage_snapshot_line("2026-10-11T02:00:00.000Z", 100, 80, 5),
                // 换 thread 后累计重开：回落那一条只能记 0，绝不能出负数
                usage_snapshot_line("2026-10-11T03:00:00.000Z", 40, 30, 2),
                usage_snapshot_line("2026-10-11T04:00:00.000Z", 60, 50, 4),
            ],
        );

        let mut by_day = HashMap::<String, CodexUsageBucket>::new();
        let mut by_hour = HashMap::<i64, CodexUsageBucket>::new();
        let mut by_model = HashMap::<String, CodexUsageBucket>::new();
        let mut totals = CodexUsageTotals::default();
        accumulate_usage_entry(&entry, None, None, &mut by_day, &mut by_hour, &mut by_model, &mut totals, &usage_pricing::BUILTIN);

        assert_eq!(totals.input_tokens, 120);
        assert_eq!(totals.output_tokens, 7);
        assert_eq!(totals.request_count, 2);
        assert_eq!(by_model.values().map(|b| b.total_tokens).sum::<u64>(), 127);
        fs::remove_dir_all(&dir).expect("cleanup temp dir");
    }

    #[test]
    fn usage_window_filters_events_not_the_delta_chain() {
        let dir = make_temp_dir("codex-usage-window");
        let yesterday = "2026-10-10T23:00:00.000Z";
        let today = "2026-10-11T01:00:00.000Z";
        let entry = scan_usage_lines(
            &dir,
            &[
                usage_model_line("session_meta", "gpt-sol"),
                usage_snapshot_line(yesterday, 1_000, 900, 20),
                usage_snapshot_line(today, 1_500, 1_300, 35),
            ],
        );

        let from = super::parse_json_timestamp_seconds(
            &serde_json::json!("2026-10-11T00:00:00.000Z"),
        )
        .expect("窗口起点");
        let mut by_day = HashMap::<String, CodexUsageBucket>::new();
        let mut by_hour = HashMap::<i64, CodexUsageBucket>::new();
        let mut by_model = HashMap::<String, CodexUsageBucket>::new();
        let mut totals = CodexUsageTotals::default();
        assert!(accumulate_usage_entry(
            &entry,
            Some(from),
            None,
            &mut by_day,
            &mut by_hour,
            &mut by_model,
            &mut totals,
            &usage_pricing::BUILTIN,
        ));

        // 差分是整条链算完再按窗口挑事件，所以窗口内首桶拿到的是当天真实增量 515，不是 1535
        assert_eq!(by_day.len(), 1);
        assert_eq!(
            by_day
                .values()
                .next()
                .expect("窗口内那一天")
                .total_tokens,
            515
        );
        assert_eq!(totals.input_tokens, 500);
        fs::remove_dir_all(&dir).expect("cleanup temp dir");
    }

    #[test]
    fn usage_hour_buckets_use_event_time_and_preserve_totals() {
        let dir = make_temp_dir("codex-usage-hours");
        let at = |hour, minute| Local.with_ymd_and_hms(2026, 10, 13, hour, minute, 0)
            .earliest().expect("有效的本地时间");
        let entry = scan_usage_lines(&dir, &[
            usage_snapshot_line(&at(8, 15).to_rfc3339(), 100, 80, 5),
            usage_snapshot_line(&at(8, 45).to_rfc3339(), 130, 110, 7),
            usage_snapshot_line(&at(9, 15).to_rfc3339(), 180, 160, 12),
            usage_snapshot_line(&at(10, 0).to_rfc3339(), 240, 180, 20),
        ]);
        let mut by_day = HashMap::<String, CodexUsageBucket>::new();
        let mut by_hour = HashMap::<i64, CodexUsageBucket>::new();
        let mut by_model = HashMap::<String, CodexUsageBucket>::new();
        let mut totals = CodexUsageTotals::default();
        accumulate_usage_entry(&entry, Some(at(8, 0).timestamp()), Some(at(10, 0).timestamp()),
            &mut by_day, &mut by_hour, &mut by_model, &mut totals, &usage_pricing::BUILTIN);
        assert_eq!(by_hour.len(), 2);
        assert_eq!(by_hour[&at(8, 0).timestamp()].total_tokens, 137);
        assert_eq!(by_hour[&at(8, 0).timestamp()].request_count, 2);
        assert_eq!(by_hour[&at(9, 0).timestamp()].total_tokens, 55);
        assert_eq!(by_hour.values().map(|bucket| bucket.total_tokens).sum::<u64>(), totals.total_tokens);
        assert_eq!(by_hour.values().map(|bucket| bucket.input_tokens).sum::<u64>(), totals.input_tokens);
        assert_eq!(by_hour.values().map(|bucket| bucket.cached_input_tokens).sum::<u64>(), totals.cached_input_tokens);
        assert_eq!(totals.request_count, 3);
        fs::remove_dir_all(&dir).expect("cleanup temp dir");
    }

    fn trash_fixture(label: &str) -> (PathBuf, CodexSyncInstance, PathBuf) {
        let root = make_temp_dir(label);
        let home = root.join("codex");
        fs::create_dir_all(&home).unwrap();
        let trash = root.join(SESSION_TRASH_ROOT_DIR);
        let batch = trash.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&batch).unwrap();
        (root, CodexSyncInstance {
            id: DEFAULT_INSTANCE_ID.into(), name: DEFAULT_INSTANCE_NAME.into(),
            data_dir: home, last_pid: None,
        }, batch)
    }

    #[test]
    fn move_never_replaces_an_existing_rollout() {
        let root = make_temp_dir("codex-no-replace");
        let source = root.join("source.jsonl");
        let target = root.join("target.jsonl");
        fs::write(&source, "source-version").unwrap();
        fs::write(&target, "target-version").unwrap();
        assert!(super::move_rollout_without_replacing(&source, &target).is_err());
        assert_eq!(fs::read_to_string(source).unwrap(), "source-version");
        assert_eq!(fs::read_to_string(target).unwrap(), "target-version");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn trash_rejects_a_rollout_outside_its_source_root() {
        let (root, instance, batch) = trash_fixture("codex-outside-source");
        let path = instance.data_dir.join("sessions/rollout-live.jsonl");
        write_rollout(&path, "live", "retained");
        let mut snapshots = load_thread_snapshots(&instance).unwrap();
        snapshots[0].source_root = root.join("different-root");
        assert!(trash_snapshots_for_instance(&instance, &batch, &snapshots).is_err());
        assert!(fs::read_to_string(path).unwrap().contains("retained"));
        assert!(fs::read_dir(batch).unwrap().next().is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn trash_preserves_messages_from_an_open_writer_after_the_move() {
        let (root, instance, batch) = trash_fixture("codex-live-writer");
        let path = instance.data_dir.join("sessions/rollout-live.jsonl");
        write_rollout(&path, "live", "before");
        let mut writer = fs::OpenOptions::new().append(true).open(&path).unwrap();
        let snapshots = load_thread_snapshots(&instance).unwrap();
        trash_snapshots_for_instance(&instance, &batch, &snapshots).unwrap();
        writer.write_all(b"{\"type\":\"event_msg\",\"payload\":\"MESSAGE_AFTER_MOVE\"}\n").unwrap();
        writer.sync_all().unwrap();
        drop(writer);
        assert!(!path.exists());
        let entries = load_trash_entries_from_root(&root.join(SESSION_TRASH_ROOT_DIR)).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(fs::read_to_string(&primary_trash_rollout_path(&entries[0])).unwrap().contains("MESSAGE_AFTER_MOVE"));
        restore_trashed_session_entry(&entries[0]).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("MESSAGE_AFTER_MOVE"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn same_session_id_in_multiple_rollouts_keeps_every_version() {
        let (root, instance, batch) = trash_fixture("codex-multiple-rollouts");
        let first = instance.data_dir.join("sessions/rollout-a.jsonl");
        let second = instance.data_dir.join("archived_sessions/rollout-b.jsonl");
        write_rollout(&first, "same-id", "FIRST_VERSION");
        write_rollout(&second, "same-id", "SECOND_VERSION");
        let snapshots = load_thread_snapshots(&instance).unwrap();
        trash_snapshots_for_instance(&instance, &batch, &snapshots).unwrap();
        let entries = load_trash_entries_from_root(&root.join(SESSION_TRASH_ROOT_DIR)).unwrap();
        assert_eq!(entries.len(), 2);
        assert_ne!(entries[0].entry_dir, entries[1].entry_dir);
        for entry in &entries { restore_trashed_session_entry(entry).unwrap(); }
        assert!(fs::read_to_string(first).unwrap().contains("FIRST_VERSION"));
        assert!(fs::read_to_string(second).unwrap().contains("SECOND_VERSION"));
        assert!(load_trash_entries_from_root(&root.join(SESSION_TRASH_ROOT_DIR)).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_never_discards_a_different_version_with_the_same_id() {
        let (root, instance, batch) = trash_fixture("codex-restore-conflict");
        let path = instance.data_dir.join("sessions/rollout-a.jsonl");
        write_rollout(&path, "same-id", "BACKUP_VERSION");
        trash_snapshots_for_instance(&instance, &batch, &load_thread_snapshots(&instance).unwrap()).unwrap();
        let entries = load_trash_entries_from_root(&root.join(SESSION_TRASH_ROOT_DIR)).unwrap();
        write_rollout(&path, "same-id", "LIVE_VERSION");
        assert!(restore_trashed_session_entry(&entries[0]).is_err());
        assert!(fs::read_to_string(&path).unwrap().contains("LIVE_VERSION"));
        assert!(fs::read_to_string(&primary_trash_rollout_path(&entries[0])).unwrap().contains("BACKUP_VERSION"));
        // Legacy entries may already contain more than one rollout behind one
        // manifest. Never recursively delete those remaining recovery copies.
        let legacy_extra = entries[0].entry_dir.join("files/sessions/rollout-extra.jsonl");
        write_rollout(&legacy_extra, "same-id", "LEGACY_EXTRA");
        fs::remove_file(&path).unwrap();
        restore_trashed_session_entry(&entries[0]).unwrap();
        assert!(!legacy_extra.exists());
        assert!(fs::read_to_string(&path).unwrap().contains("BACKUP_VERSION"));
        assert!(fs::read_to_string(instance.data_dir.join("sessions/rollout-extra.jsonl")).unwrap().contains("LEGACY_EXTRA"));
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn incompatible_writer_leaves_the_original_session_intact() {
        use std::os::windows::fs::OpenOptionsExt;
        let (root, instance, batch) = trash_fixture("codex-exclusive-writer");
        let path = instance.data_dir.join("sessions/rollout-a.jsonl");
        write_rollout(&path, "locked", "UNCHANGED");
        let snapshots = load_thread_snapshots(&instance).unwrap();
        let writer = fs::OpenOptions::new().append(true).share_mode(1).open(&path).unwrap();
        assert!(trash_snapshots_for_instance(&instance, &batch, &snapshots).is_err());
        drop(writer);
        assert!(fs::read_to_string(path).unwrap().contains("UNCHANGED"));
        assert!(load_trash_entries_from_root(&root.join(SESSION_TRASH_ROOT_DIR)).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    include!("codex_session_trash_restore_tests.rs");
}
