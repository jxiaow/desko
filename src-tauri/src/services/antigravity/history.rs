// Local AGY CLI transcripts. Account quota and transcript usage are independent.
use super::runtime::{running_targets, targets, Target};
use chrono::{DateTime, Local, TimeZone};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

const TRANSCRIPT: &str = ".system_generated/logs/transcript.jsonl";
const MAX_TRANSCRIPT_EXPORT: u64 = 64 * 1024 * 1024;
const PAGE_SIZE: usize = 100;

#[derive(Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Tokens {
    fresh: u64,
    cached: u64,
    output: u64,
    requests: u64,
}

impl Tokens {
    fn add(&mut self, other: Self) {
        self.fresh = self.fresh.saturating_add(other.fresh);
        self.cached = self.cached.saturating_add(other.cached);
        self.output = self.output.saturating_add(other.output);
        self.requests = self.requests.saturating_add(other.requests);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    id: String,
    source: String,
    title: String,
    project: String,
    updated_at: i64,
    has_transcript: bool,
    tokens: Tokens,
}

struct Source {
    name: String,
    root: PathBuf,
}

fn sources(inventory: Value) -> (Vec<Source>, Vec<String>) {
    let mut roots = Vec::new();
    let mut errors = Vec::new();
    if let Some(error) = inventory["wslError"].as_str() {
        errors.push(error.to_owned());
    }
    let names = std::iter::once("Windows").chain(
        inventory["distros"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str),
    );
    for name in names {
        let target = if name == "Windows" {
            Target::Windows
        } else {
            Target::Wsl {
                distro: name.into(),
            }
        };
        match target.history_root() {
            Ok(root) => roots.push(Source {
                name: name.into(),
                root,
            }),
            Err(error) => errors.push(format!("{name}：{error}")),
        }
    }
    (roots, errors)
}

fn stamp(value: &Value) -> Option<i64> {
    DateTime::parse_from_rfc3339(value.as_str()?)
        .ok()
        .map(|time| time.timestamp())
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn json_file(path: &Path) -> Value {
    read_json_file(path).unwrap_or_default()
}

fn read_json_file(path: &Path) -> io::Result<Value> {
    match File::open(path) {
        Ok(file) => serde_json::from_reader(BufReader::new(file.take(16 * 1024 * 1024)))
            .map_err(io::Error::from),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Value::Null),
        Err(error) => Err(error),
    }
}

fn transcript(root: &Path, id: &str) -> PathBuf {
    root.join("brain").join(id).join(TRANSCRIPT)
}

fn read_rows(path: &Path, mut receive: impl FnMut(Value) -> bool) -> io::Result<()> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut line = Vec::new();
    loop {
        line.clear();
        let count = reader
            .by_ref()
            .take(MAX_TRANSCRIPT_EXPORT + 1)
            .read_until(b'\n', &mut line)?;
        if count == 0 {
            break;
        }
        if count as u64 > MAX_TRANSCRIPT_EXPORT {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "AGY 会话单行超过 64 MiB"));
        }
        if let Ok(row) = serde_json::from_slice::<Value>(&line) {
            if !receive(row) {
                break;
            }
        }
    }
    Ok(())
}

fn tokens(row: &Value) -> Option<Tokens> {
    if row["type"] != "PLANNER_RESPONSE" {
        return None;
    }
    let fresh = row["input_tokens"].as_u64();
    let cached = row["cache_read_tokens"].as_u64();
    let output = row["output_tokens"].as_u64();
    if fresh.is_none() && cached.is_none() && output.is_none() {
        return None;
    }
    Some(Tokens {
        fresh: fresh.unwrap_or_default(),
        cached: cached.unwrap_or_default(),
        output: output.unwrap_or_default(),
        requests: 1,
    })
}

fn modified(path: &Path) -> io::Result<i64> {
    let time = match path.metadata().and_then(|info| info.modified()) {
        Ok(time) => time,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    Ok(time.duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64))
}

fn ids(root: &Path) -> io::Result<BTreeMap<String, i64>> {
    let mut all = BTreeMap::new();
    for dir in ["conversations", "brain"] {
        let entries = match fs::read_dir(root.join(dir)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if dir == "conversations" && path.extension().and_then(|s| s.to_str()) != Some("db") {
                continue;
            }
            let name = if dir == "brain" {
                path.file_name()
            } else {
                path.file_stem()
            };
            let Some(id) = name
                .and_then(|s| s.to_str())
                .filter(|id| uuid::Uuid::parse_str(id).is_ok())
            else {
                continue;
            };
            let timestamp = if dir == "brain" {
                modified(&path.join(TRANSCRIPT))?
            } else {
                modified(&path)?
            };
            if timestamp == 0 {
                continue;
            }
            let previous = all.entry(id.to_owned()).or_insert(timestamp);
            *previous = (*previous).max(timestamp);
        }
    }
    Ok(all)
}

fn items(query: Option<&str>, roots: &[Source], errors: &mut Vec<String>) -> Value {
    let mut sessions = Vec::new();
    let mut usage = Vec::new();
    let mut matches = Vec::new();
    for source in roots {
        let files = match ids(&source.root) {
            Ok(files) => files,
            Err(_) => {
                errors.push(format!("{}：无法读取 AGY 会话目录", source.name));
                continue;
            }
        };
        let metadata = json_file(&source.root.join("cache/conversation_metadata.json"));
        let last = json_file(&source.root.join("cache/last_conversations.json"));
        let workspaces: HashMap<_, _> = last
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(project, id)| Some((id.as_str()?, project.as_str())))
            .collect();
        let mut unreadable = 0;
        for (id, modified) in files {
            let entry = &metadata["conversations"][&id];
            if entry["is_internal"] == true {
                continue;
            }
            let summary = &entry["summary"];
            let path = transcript(&source.root, &id);
            if let Some(query) = query {
                let mut found = false;
                let result = read_rows(&path, |row| {
                    found = matches!(text(&row["type"]), "USER_INPUT" | "PLANNER_RESPONSE")
                        && text(&row["content"]).to_lowercase().contains(query);
                    !found
                });
                if result.is_err_and(|error| error.kind() != io::ErrorKind::NotFound) {
                    unreadable += 1;
                }
                if found {
                    matches.push(json!([source.name, id]));
                }
                continue;
            }
            let mut title = [text(&summary["Title"]), text(&summary["Preview"])]
                .into_iter()
                .find(|title| !title.trim().is_empty())
                .unwrap_or_default()
                .to_owned();
            let mut totals = Tokens::default();
            let mut buckets: BTreeMap<(i64, String), Tokens> = BTreeMap::new();
            let has_transcript = match read_rows(&path, |row| {
                if title.is_empty() && row["type"] == "USER_INPUT" {
                    title = text(&row["content"])
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(140)
                        .collect();
                }
                if let Some(tokens) = tokens(&row) {
                    totals.add(tokens);
                    if let Some(at) = stamp(&row["created_at"]) {
                        let model = row["model"]
                            .as_str()
                            .filter(|text| !text.is_empty())
                            .unwrap_or("未知模型");
                        buckets
                            .entry((at.div_euclid(60) * 60, model.into()))
                            .or_default()
                            .add(tokens);
                    }
                }
                true
            }) {
                Ok(()) => true,
                Err(error) => {
                    if error.kind() != io::ErrorKind::NotFound {
                        unreadable += 1;
                    }
                    false
                }
            };
            let workspace = summary["WorkspaceURIs"]
                .as_array()
                .and_then(|uris| uris.first())
                .and_then(Value::as_str);
            let project = workspace
                .and_then(|uri| tauri::Url::parse(uri).ok())
                .filter(|uri| uri.scheme() == "file")
                .map(|uri| {
                    uri.to_file_path()
                        .ok()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_else(|| uri.path().to_owned())
                })
                .or_else(|| workspace.map(str::to_owned))
                .or_else(|| workspaces.get(id.as_str()).map(|path| (*path).to_owned()))
                .unwrap_or_default();
            usage.extend(buckets.into_iter().map(|((at, model), tokens)| {
                json!({
                    "at": at, "model": model, "source": source.name, "id": id, "tokens": tokens
                })
            }));
            sessions.push(Session {
                id,
                source: source.name.clone(),
                title: title.chars().take(180).collect(),
                project,
                updated_at: stamp(&summary["UpdatedAt"])
                    .or_else(|| stamp(&entry["last_modified_time"]))
                    .unwrap_or(modified)
                    .max(modified),
                has_transcript,
                tokens: totals,
            });
        }
        if unreadable > 0 {
            errors.push(format!("{}：{unreadable} 个会话记录无法读取", source.name));
        }
    }
    sessions.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.source.cmp(&b.source))
            .then_with(|| a.id.cmp(&b.id))
    });
    json!({"sessions": sessions, "usage": usage, "matches": matches, "errors": errors})
}

pub fn index(query: Option<String>) -> Value {
    let (roots, mut errors) = sources(targets());
    let query = query
        .map(|q| {
            q.trim()
                .chars()
                .take(256)
                .collect::<String>()
                .to_lowercase()
        })
        .filter(|q| !q.is_empty());
    items(query.as_deref(), &roots, &mut errors)
}

pub fn today_usage() -> Result<Value, String> {
    let now = Local::now();
    let midnight = now.date_naive().and_hms_opt(0, 0, 0).ok_or("无法计算本地零点")?;
    let start = (0..1440)
        .find_map(|minute| Local.from_local_datetime(&(midnight + chrono::Duration::minutes(minute))).earliest())
        .ok_or("无法计算本地零点")?
        .timestamp();
    let inventory = running_targets();
    let discovery_failed = inventory.is_err();
    Ok(today_usage_for(
        inventory.unwrap_or_default(),
        discovery_failed,
        start,
        now.timestamp(),
        |target| target.history_root(),
    ))
}

fn today_usage_for(
    distros: Vec<String>,
    discovery_failed: bool,
    start: i64,
    end: i64,
    history_root: impl Fn(Target) -> Result<PathBuf, String>,
) -> Value {
    let mut readings = BTreeMap::new();
    let mut failures = Vec::new();
    let targets = std::iter::once(("Windows".to_owned(), Target::Windows))
        .chain(distros.into_iter().map(|distro| (distro.clone(), Target::Wsl { distro })));
    for (source, target) in targets {
        let total = history_root(target)
            .and_then(|root| daily_tokens(&root, start, end).map_err(|error| error.to_string()));
        match total {
            Ok(tokens) => {
                readings.insert(source, tokens);
            }
            Err(_) => failures.push(source),
        }
    }
    json!({"sources": readings, "failedSources": failures, "discoveryFailed": discovery_failed})
}

fn daily_tokens(root: &Path, start: i64, end: i64) -> io::Result<u64> {
    let files = ids(root)?;
    let metadata = read_json_file(&root.join("cache/conversation_metadata.json"))?;
    let mut total = Tokens::default();
    for (id, updated) in files {
        if updated < start || metadata["conversations"][&id]["is_internal"] == true {
            continue;
        }
        let result = read_rows(&transcript(root, &id), |row| {
            if stamp(&row["created_at"]).is_some_and(|at| at >= start && at <= end) {
                if let Some(value) = tokens(&row) {
                    total.add(value);
                }
            }
            true
        });
        if let Err(error) = result {
            if error.kind() != io::ErrorKind::NotFound {
                return Err(error);
            }
        }
    }
    Ok(total.fresh.saturating_add(total.cached).saturating_add(total.output))
}

fn session_transcript(target: Target, id: &str) -> Result<PathBuf, String> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err("无效的 AGY 会话 ID".into());
    }
    Ok(transcript(&target.history_root()?, id))
}

pub fn read_transcript(target: Target, id: &str) -> Result<String, String> {
    let path = session_transcript(target, id)?;
    let file = File::open(&path).map_err(|_| "无法打开此 AGY 会话记录")?;
    let mut content = String::new();
    file.take(MAX_TRANSCRIPT_EXPORT + 1)
        .read_to_string(&mut content)
        .map_err(|_| "无法读取此 AGY 会话记录")?;
    if content.len() as u64 > MAX_TRANSCRIPT_EXPORT {
        return Err("会话记录超出 64 MiB，无法导出".into());
    }
    Ok(content)
}

pub fn messages(target: Target, id: &str, offset: usize) -> Result<Value, String> {
    let mut records = Vec::new();
    let mut skipped = 0;
    let mut more = false;
    read_rows(&session_transcript(target, id)?, |row| {
        let role = match text(&row["type"]) {
            "USER_INPUT" => "user",
            "PLANNER_RESPONSE" => "assistant",
            _ => return true,
        };
        let content = text(&row["content"]);
        if content.trim().is_empty() { return true; }
        if skipped < offset { skipped += 1; return true; }
        if records.len() == PAGE_SIZE { more = true; return false; }
        records.push(json!({"role": role, "content": content.chars().take(32_000).collect::<String>(), "at": stamp(&row["created_at"])}));
        true
    }).map_err(|_| "无法读取此 AGY 会话的本地记录")?;
    Ok(json!({"next": more.then(|| offset + records.len()), "messages": records}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_transcripts_and_keeps_fresh_and_cached_tokens_separate() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let id = "12345678-0000-0000-0000-000000000000";
        let path = transcript(&dir, id);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, concat!(
            "{\"type\":\"USER_INPUT\",\"content\":\"A real task\"}\n",
            "{\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-10T11:30:00Z\",\"model\":\"gemini\",\"content\":\"Answer\",\"input_tokens\":12,\"cache_read_tokens\":40,\"output_tokens\":6}\n",
            "{incomplete file",
        )).unwrap();
        let oversized = json!({"type": "PLANNER_RESPONSE", "model": "gemini",
            "created_at": "2026-12-10T11:30:00Z", "content": "x".repeat(3 * 1024 * 1024) + "needle",
            "output_tokens": 7});
        use std::io::Write;
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, "\n{oversized}").unwrap();
        drop(file);
        let roots = [Source {
            name: "Windows".into(),
            root: dir.clone(),
        }];
        let report = items(None, &roots, &mut Vec::new());
        assert_eq!(report["sessions"][0]["title"], "A real task");
        assert_eq!(
            report["usage"][0]["tokens"],
            json!({"fresh":12,"cached":40,"output":13,"requests":2})
        );
        let matched = items(Some("answer"), &roots, &mut Vec::new());
        assert_eq!(matched["matches"], json!([["Windows", id]]));
        assert_eq!(items(Some("needle"), &roots, &mut Vec::new())["matches"], json!([["Windows", id]]));
        let report = today_usage_for(vec!["no-python".into()], false, 0, i64::MAX, |target| match target {
            Target::Windows => Ok(dir.clone()),
            Target::Wsl { .. } => Err("Python unavailable".into()),
        });
        assert_eq!(report["sources"], json!({"Windows": 65}));
        assert_eq!(report["failedSources"], json!(["no-python"]));
        fs::remove_dir_all(dir).unwrap();
    }
}
