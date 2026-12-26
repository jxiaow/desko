//! Read-only inventory. Cleanup receives only entries from the current in-memory scan.
mod generated;
pub mod rules;
mod temp;
pub mod tree;
use rules::Rule;
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::time::Duration;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use tree::Tree;

#[cfg(windows)]
pub mod windows;

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Snapshot {
    pub at: u64,
    pub total: u64,
    pub free: u64,
    pub folders: BTreeMap<String, u64>,
    pub caches: BTreeMap<String, u64>,
    pub files: Vec<(String, u64)>,
    pub wsl: BTreeMap<String, u64>,
    pub skipped: u64,
}

#[derive(Serialize, Clone)]
pub struct Candidate {
    #[serde(skip)]
    node: usize,
    #[serde(skip)]
    temp_scope: Option<temp::Scope>,
    #[serde(skip)]
    cache_key: Option<String>,
    pub path: PathBuf,
    pub bytes: u64,
    pub kind: String,
    #[serde(skip)]
    rule: Option<Rule>,
    #[serde(rename = "ageDays", serialize_with = "age_days")]
    modified: SystemTime,
    #[cfg(windows)]
    #[serde(skip)]
    identity: [u32; 3],
    #[cfg(windows)]
    #[serde(skip)]
    links: u32,
    #[serde(skip)]
    file_size: u64,
}

impl Candidate {
    fn scan_bytes(&self) -> u64 {
        #[cfg(windows)]
        if self.links > 1 {
            return self.file_size / u64::from(self.links);
        }
        self.file_size
    }
    // Markers are needed by remove_checked even when the user selects the whole group.
    pub fn is_build_marker(&self) -> bool {
        self.kind.starts_with("Rust ")
            && (self.path.ends_with("dep-graph.bin")
                || self.path.extension().is_some_and(|ext| ext == "d"))
    }
    #[cfg(windows)]
    pub fn cleanup_order(&self) -> (bool, Option<[u32; 3]>) {
        (
            self.is_build_marker(),
            (self.links > 1).then_some(self.identity),
        )
    }
    pub fn required_marker(&self) -> Option<PathBuf> {
        let dir = self.path.parent()?;
        match self.path.extension()?.to_str()? {
            "o" | "obj" => Some(dir.join("dep-graph.bin")),
            "rmeta" if self.path.ends_with("metadata.rmeta") => Some(dir.join("dep-graph.bin")),
            "pdb" => {
                let (name, hash) = self.path.file_stem()?.to_str()?.rsplit_once('_')?;
                Some(dir.join(format!("{name}-{hash}.d")))
            }
            _ => None,
        }
    }
}

fn age_days<S: serde::Serializer>(modified: &SystemTime, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u64(modified.elapsed().unwrap_or_default().as_secs() / 86400)
}

fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Never descend through junctions, cloud placeholders or offline files.
        if meta.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

fn cache(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    let parent = path.parent()?;
    match name {
        "node_modules" => Some("Node.js"),
        ".gradle" => Some("Gradle"),
        ".hvigor" | ".ohpm" => Some("HarmonyOS"),
        "worktrees" if parent.ends_with(".codex") => Some("Codex 工作树"),
        "store" if parent.ends_with("pnpm") => Some("pnpm 存储"),
        "cache" if parent.ends_with(".hvigor") => Some("HarmonyOS"),
        "incremental" | "deps" | "build"
            if parent.parent()?.ends_with("target") || cargo_layout(parent) =>
        {
            Some(if name == "incremental" {
                "Rust 增量缓存"
            } else {
                "Rust 构建产物"
            })
        }
        _ => generated::category(path),
    }
}

// A previous partial cleanup can leave objects without dep-graph.bin. Require
// rustc's full session identifier and its matching sibling lock in that case.
fn finalized_session(session: &Path) -> bool {
    let Some(name) = session.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let mut parts = name.split('-');
    if parts.next() != Some("s")
        || ![10, 7, 25].into_iter().all(|len| {
            parts.next().is_some_and(|s| {
                s.len() == len
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
        })
        || parts.next().is_some()
    {
        return false;
    }
    let Some((prefix, _)) = name.rsplit_once('-') else {
        return false;
    };
    fs::symlink_metadata(session.with_file_name(format!("{prefix}.lock")))
        .is_ok_and(|m| m.is_file() && plain(&m))
}

fn cargo_profile(path: &Path) -> Option<&Path> {
    let session = path.parent()?;
    let inc = session.parent()?.parent()?;
    let profile = inc.parent()?;
    let file = path.file_name()?.to_str()?;
    let name = session.file_name()?.to_str()?;
    if !name.starts_with("s-") || name.ends_with("-working") || !inc.ends_with("incremental") {
        return None;
    }
    if matches!(
        file,
        "dep-graph.bin" | "query-cache.bin" | "work-products.bin"
    ) {
        let conventional = profile.parent()?.ends_with("target")
            && (profile.ends_with("debug") || profile.ends_with("release"))
            && !rules::protected(profile)
            && profile.parent()?.parent()?.join("Cargo.toml").is_file();
        return (conventional || cargo_layout(profile)).then_some(profile);
    }
    let object = file
        .strip_suffix(".o")
        .or_else(|| file.strip_suffix(".obj"));
    if file != "metadata.rmeta"
        && !object.is_some_and(|stem| {
            stem.len() >= 16 && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    if !session.join("dep-graph.bin").is_file() {
        if object.is_some_and(|s| {
            s.len() != 25
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }) || !finalized_session(session)
        {
            return None;
        }
    }
    cargo_layout(profile).then_some(profile)
}

// Extra Windows artifacts are only eligible in detached LocalAppData build roots.
fn detached(profile: &Path, local: &Path) -> bool {
    let Some(target) = profile.parent() else {
        return false;
    };
    let Some(root) = target.parent() else {
        return false;
    };
    root.parent() == Some(local)
        && root
            .file_name()
            .is_some_and(|s| s.to_string_lossy().to_ascii_lowercase().ends_with("build"))
        && target.ends_with("target")
        && ["Cargo.toml", ".git", "src", "package.json"]
            .iter()
            .all(|f| matches!(root.join(f).try_exists(), Ok(false)))
        && fs::symlink_metadata(target.join(".rustc_info.json"))
            .is_ok_and(|m| m.is_file() && plain(&m))
        && ["build", ".fingerprint"]
            .iter()
            .all(|d| fs::symlink_metadata(profile.join(d)).is_ok_and(|m| m.is_dir() && plain(&m)))
        && cargo_layout(profile)
}

fn detached_dependency<'a>(path: &'a Path, local: &Path) -> Option<&'a Path> {
    let deps = path.parent()?;
    if !deps.ends_with("deps") || !path.starts_with(local) {
        return None;
    }
    let file = path.file_name()?.to_str()?;
    let stem = [".dll.lib", ".dll.exp", ".dll", ".exe", ".lib", ".exp", ".o"]
        .iter()
        .find_map(|suffix| file.strip_suffix(suffix))?;
    let (name, hash) = stem.rsplit_once('-').or_else(|| stem.rsplit_once('_'))?;
    if name.is_empty()
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || hash.len() != 16
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let profile = deps.parent()?;
    detached(profile, local).then_some(profile)
}

fn cargo_layout(profile: &Path) -> bool {
    let Some(target) = profile.parent() else {
        return false;
    };
    if !(profile.ends_with("debug") || profile.ends_with("release"))
        || rules::protected(profile)
        || !fs::symlink_metadata(profile.join(".cargo-lock"))
            .is_ok_and(|m| m.is_file() && plain(&m))
    {
        return false;
    }
    let fingerprint = || profile.join(".fingerprint").is_dir();
    if target.ends_with("target") {
        return target
            .parent()
            .is_some_and(|root| root.join("Cargo.toml").is_file())
            || (fingerprint()
                && (target.join(".rustc_info.json").is_file()
                    || target.join("CACHEDIR.TAG").is_file()
                    || profile.join("build").is_dir()));
    }
    // Detached CARGO_TARGET_DIR: require both Cargo root markers.
    fingerprint()
        && target.join(".rustc_info.json").is_file()
        && target.join("CACHEDIR.TAG").is_file()
        && profile.join("build").is_dir()
}

fn dependency_profile(path: &Path) -> Option<&Path> {
    let deps = path.parent()?;
    if !deps.ends_with("deps") {
        return None;
    }
    let ext = path.extension()?.to_str()?;
    let stem = path.file_stem()?.to_str()?;
    // MSVC replaces the separator with an underscore in generated PDB names.
    // Verify the matching Cargo dep-info before treating such a file as disposable.
    let (name, hash) = if ext == "pdb" && !stem.contains('-') {
        let (name, hash) = stem.rsplit_once('_')?;
        if !deps.join(format!("{name}-{hash}.d")).is_file() {
            return None;
        }
        (name, hash)
    } else {
        stem.rsplit_once('-')?
    };
    let profile = deps.parent()?;
    if name.is_empty()
        || !matches!(ext, "rlib" | "rmeta" | "pdb" | "d")
        || (matches!(ext, "rlib" | "rmeta") && !name.starts_with("lib"))
        || hash.len() != 16
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        || !cargo_layout(profile)
    {
        return None;
    }
    Some(profile)
}

fn chromium_cache_file(file: &str) -> bool {
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    file.split_once('_')
        .is_some_and(|(key, stream)| hex(key, 16) && matches!(stream, "0" | "1" | "s"))
        || file.strip_prefix("f_").is_some_and(|h| hex(h, 6))
}

// Only Chromium data streams, never the profile itself or site storage.
fn embedded_cache(dir: &Path, local: &Path) -> bool {
    let Some(app_data) = local.parent().filter(|p| p.ends_with("AppData")) else {
        return false;
    };
    let Some(root) = dir.parent() else {
        return false;
    };
    let profile = if dir.ends_with("Cache/Cache_Data")
        || dir.ends_with("Code Cache/js")
        || dir.ends_with("Code Cache/wasm")
    {
        let Some(p) = root.parent() else { return false };
        p
    } else if dir.ends_with("GPUCache") {
        root
    } else {
        return false;
    };
    if rules::protected(profile) {
        return false;
    }
    if profile.starts_with(local) && profile.ends_with("EBWebView/Default") {
        return true;
    }
    if profile.starts_with(local.join("Packages"))
        && profile.ends_with("LocalCache/Roaming/Codex/web/Codex/Default")
    {
        return true;
    }
    profile
        .parent()
        .is_some_and(|p| p == app_data.join("Roaming"))
        && profile
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|app| {
                matches!(
                    app,
                    "com.qodercn.app.stable"
                        | "gemini"
                        | "Discord"
                        | "Slack"
                        | "Teams"
                        | "Postman"
                        | "Obsidian"
                )
            })
}

fn local_cache(path: &Path, local: &Path) -> Option<&'static str> {
    let file = path.file_name()?.to_str()?;
    // Most of the volume cannot match an AppData or user package rule.
    if !path.starts_with(local) {
        let app_data = local.parent().filter(|p| p.ends_with("AppData"))?;
        let relative = path.strip_prefix(app_data.parent()?).ok()?;
        if !relative.starts_with("AppData") && !relative.starts_with(".cargo") {
            return None;
        }
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    let ext = ext.as_deref().unwrap_or("");
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    let dir = path.parent()?;
    if chromium_cache_file(file) && embedded_cache(dir, local) {
        return Some("桌面应用网页缓存");
    }
    if let Some(app_data) = local.parent().filter(|p| p.ends_with("AppData")) {
        let roaming = app_data.join("Roaming");
        for app in ["Code", "Cursor", "Antigravity"] {
            let root = roaming.join(app);
            if chromium_cache_file(file)
                && [
                    "Cache/Cache_Data",
                    "Code Cache/js",
                    "Code Cache/wasm",
                    "GPUCache",
                    "DawnGraphiteCache",
                    "DawnWebGPUCache",
                ]
                .iter()
                .any(|suffix| dir == root.join(suffix))
            {
                return Some("编辑器缓存");
            }
            if path.starts_with(root.join("CachedData")) || dir == root.join("CachedExtensionVSIXs")
            {
                return Some("编辑器缓存");
            }
            if dir == root.join("Crashpad/reports") && ext == "dmp" {
                return Some("应用崩溃转储");
            }
        }
        if let Some(home) = app_data.parent() {
            if ext == "crate" && path.starts_with(home.join(".cargo/registry/cache")) {
                return Some("Cargo 包缓存");
            }
        }
    }
    if let Ok(relative) = path.strip_prefix(local.join("npm-cache/_cacache/content-v2/sha512")) {
        let fields: Vec<_> = relative.iter().filter_map(|v| v.to_str()).collect();
        if let [a, b, c] = fields.as_slice() {
            if hex(a, 2) && hex(b, 2) && hex(c, 124) {
                return Some("npm 下载缓存");
            }
        }
    }
    if dir == local.join("npm-cache/_logs")
        && file.ends_with("-debug-0.log")
        && file.starts_with(|c: char| c.is_ascii_digit())
    {
        return Some("npm 运行日志");
    }
    if path.starts_with(local.join("pip/Cache/wheels")) && ext == "whl" {
        return Some("Python 下载缓存");
    }
    if path.starts_with(local.join("uv/cache")) && matches!(ext, "whl" | "gz" | "zip") {
        return Some("Python 下载缓存");
    }
    if path.starts_with(local.join("Yarn/Cache")) && matches!(ext, "tgz" | "zip" | "metadata") {
        return Some("Yarn 下载缓存");
    }
    if path.starts_with(local.join("electron/Cache")) && matches!(ext, "zip" | "sha256") {
        return Some("Electron 下载缓存");
    }
    if path.starts_with(local.join("D3DSCache")) && matches!(ext, "cache" | "val" | "bin") {
        return Some("DirectX 着色器缓存");
    }
    if (path.starts_with(local.join("NVIDIA/DXCache"))
        || path.starts_with(local.join("NVIDIA/GLCache"))
        || path.starts_with(local.join("AMD/DxCache")))
        && matches!(ext, "bin" | "toc" | "cache" | "nvph" | "nvch")
    {
        return Some("GPU 着色器缓存");
    }
    if dir == local.join("CrashDumps") && ext == "dmp" {
        return Some("应用崩溃转储");
    }
    let mut parts = path.strip_prefix(local).ok()?.iter().map(|p| p.to_str());
    let kind = match (parts.next()??, parts.next()??, parts.next()??) {
        ("Google", "Chrome", "User Data") => "Chrome 网页缓存",
        ("Microsoft", "Edge", "User Data") => "Edge 网页缓存",
        _ => return None,
    };
    let next = parts.next()??;
    if matches!(next, "GrShaderCache" | "ShaderCache" | "GraphiteDawnCache") {
        let leaf = match (parts.next()?, parts.next()) {
            (Some("GPUCache"), Some(Some(f))) => f,
            (Some(f), None) => f,
            _ => return None,
        };
        return (leaf == file && parts.next().is_none() && chromium_cache_file(file))
            .then_some(kind);
    }
    let profile = next;
    if profile != "Default"
        && !profile
            .strip_prefix("Profile ")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let cache_leaf = match (parts.next()??, parts.next()??) {
        ("Cache", "Cache_Data") | ("Code Cache", "js" | "wasm") => parts.next()??,
        ("GPUCache" | "DawnGraphiteCache" | "DawnWebGPUCache", f) => f,
        _ => return None,
    };
    (cache_leaf == file && parts.next().is_none() && chromium_cache_file(file)).then_some(kind)
}

fn eligible(
    path: &Path,
    temp: &Path,
    local: Option<&Path>,
    modified: SystemTime,
) -> Option<&'static str> {
    let age = modified.elapsed().ok()?.as_secs() / 86400;
    if path
        .iter()
        .any(|p| p.eq_ignore_ascii_case(".codex") || p.eq_ignore_ascii_case("state-generic"))
    {
        return None;
    }
    if local
        .and_then(|dir| detached_dependency(path, dir))
        .is_some()
    {
        return Some("Rust 独立构建产物");
    }
    if dependency_profile(path).is_some() {
        return Some(if age < 1 {
            "Rust 近期构建文件"
        } else {
            "Rust 依赖中间文件"
        });
    }
    if let Some(profile) = cargo_profile(path) {
        if !profile.parent()?.ends_with("target")
            || path.ends_with("metadata.rmeta")
            || (path.extension().is_some_and(|e| e == "o" || e == "obj")
                && !path.parent()?.join("dep-graph.bin").is_file())
        {
            return Some("Rust 增量构建产物");
        }
        return if age >= 7 {
            Some("Rust 增量缓存")
        } else if cargo_layout(profile) {
            Some("Rust 近期增量缓存")
        } else {
            None
        };
    }
    if let Some(kind) = local.and_then(|l| local_cache(path, l)) {
        let min_age = match kind {
            "桌面应用网页缓存" => 2,
            "Chrome 网页缓存" | "Edge 网页缓存" | "编辑器缓存" | "GPU 着色器缓存" => {
                1
            }
            "应用崩溃转储" | "npm 下载缓存" | "npm 运行日志" => 30,
            _ => 7,
        };
        return (age >= min_age).then_some(kind);
    }
    if age < 7
        && age >= 2
        && path.parent() == Some(temp)
        && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("tmp"))
        && !rules::protected(path)
    {
        return Some("近期临时文件");
    }
    if age < 7 {
        return None;
    }
    if path.extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("tmp")
            || ext.eq_ignore_ascii_case("bak")
            || ext.eq_ignore_ascii_case("old")
            || ext.eq_ignore_ascii_case("chk")
            || ext.eq_ignore_ascii_case("cab")
            || ext.eq_ignore_ascii_case("msp")
    }) && path.starts_with(temp)
        && !rules::protected(path)
        && !path
            .strip_prefix(temp)
            .ok()?
            .iter()
            .any(|part| part.eq_ignore_ascii_case("target"))
    {
        return Some(
            if path.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("bak") || ext.eq_ignore_ascii_case("old")
            }) {
                "临时备份文件"
            } else {
                "临时文件"
            },
        );
    }
    if let Some(kind) = generated::classify(path, temp, local) {
        return Some(kind);
    }
    None
}

const MAX_ITEMS: usize = 50_000;
#[derive(Default)]
struct Candidates {
    items: Vec<Candidate>,
    totals: BTreeMap<String, u64>,
    sizes: std::collections::BinaryHeap<std::cmp::Reverse<(u64, usize)>>,
}
impl Candidates {
    fn accepts(&self, size: u64) -> bool {
        self.items.len() < MAX_ITEMS
            || self
                .sizes
                .peek()
                .is_some_and(|&std::cmp::Reverse((min, _))| size > min)
    }
    fn push(&mut self, item: Candidate) {
        let size = item.bytes;
        *self.totals.entry(item.kind.clone()).or_default() += item.scan_bytes();
        let index = if self.items.len() < MAX_ITEMS {
            self.items.push(item);
            self.items.len() - 1
        } else {
            let std::cmp::Reverse((_, index)) = self.sizes.pop().unwrap();
            let old = &self.items[index];
            if let Some(total) = self.totals.get_mut(&old.kind) {
                *total -= old.scan_bytes();
            }
            self.items[index] = item;
            index
        };
        self.sizes.push(std::cmp::Reverse((size, index)));
    }
}

fn trim(map: &mut BTreeMap<String, u64>) {
    let mut rows: Vec<_> = std::mem::take(map).into_iter().collect();
    rows.sort_unstable_by_key(|r| std::cmp::Reverse(r.1));
    map.extend(rows.into_iter().take(100));
}

pub fn scan(
    root: &Path,
    temp: &Path,
    rules: &[Rule],
    mut check: impl FnMut(u64) -> Result<(), String>,
) -> Result<(Snapshot, Vec<Candidate>, Tree), String> {
    scan_at(root, temp, rules, SystemTime::now(), |n, _| check(n))
}

pub fn scan_at(
    root: &Path,
    temp: &Path,
    rules: &[Rule],
    now: SystemTime,
    mut check: impl FnMut(u64, &BTreeMap<String, u64>) -> Result<(), String>,
) -> Result<(Snapshot, Vec<Candidate>, Tree), String> {
    rules::validate(rules)?;
    let mut tree = Tree::new();
    let mut snap = Snapshot::default();
    let mut candidates = Candidates::default();
    #[cfg(windows)]
    let local = windows::resolved_local_app_data();
    #[cfg(not(windows))]
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let mut stack = vec![(
        root.to_owned(),
        0,
        None::<String>,
        None::<String>,
        None::<(usize, temp::Kind)>,
    )];
    let mut count = 0;
    while let Some((dir, node, top, category, review)) = stack.pop() {
        let temp_id = review.map(|r| r.0);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if dir == root => return Err(e.to_string()),
            Err(_) => {
                tree.unreadable(node);
                tree.skip_temp(temp_id);
                snap.skipped += 1;
                continue;
            }
        };
        for entry in entries {
            if count % 1024 == 0 {
                check(count, &candidates.totals)?
            }
            count += 1;
            let Ok((path, meta)) = entry.and_then(|e| Ok((e.path(), e.metadata()?))) else {
                tree.skip_temp(temp_id);
                snap.skipped += 1;
                continue;
            };
            if !plain(&meta) {
                tree.skip_temp(temp_id);
                snap.skipped += 1;
                continue;
            }
            // Only surface whole temp folders when the entire subtree is idle,
            // readable and free of links. The manual removal preflight still applies.
            if review.is_some_and(|(_, kind)| !kind.allows(&path, &meta, now)) {
                tree.skip_temp(temp_id);
            }
            if meta.is_dir() {
                let top = top.clone().unwrap_or_else(|| path.display().to_string());
                let group = category
                    .clone()
                    .or_else(|| cache(&path).map(|n| format!("{n} · {}", path.display())));
                let child = tree.add(node, &path);
                let child_temp = review.or_else(|| {
                    if dir != temp && dir.parent() != Some(temp) {
                        return None;
                    }
                    let kind = temp::classify(temp, &path)?;
                    if !kind.allows(&path, &meta, now) {
                        return None;
                    }
                    tree.track_temp(child, &path, kind);
                    Some((child, kind))
                });
                stack.push((path, child, Some(top), group, child_temp));
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let size = meta.len();
            *snap
                .folders
                .entry(top.clone().unwrap_or_else(|| "根目录文件".into()))
                .or_default() += size;
            if let Some(group) = &category {
                *snap.caches.entry(group.clone()).or_default() += size
            }
            tree.file(node, size, &path);
            if path
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("ext4.vhdx"))
            {
                #[cfg(windows)]
                let size = windows::allocated(&path).unwrap_or(size);
                snap.wsl.insert(path.display().to_string(), size);
            }
            if size > 0 && candidates.accepts(size) && path.to_str().is_some() {
                // Classified folders are recycle-only. For ordinary temp trees
                // a rejected root must suppress built-ins AND custom rules.
                let temp_scope = if dir != temp && dir.starts_with(temp) {
                    let Some(id) = temp_id else { continue };
                    let Some(scope) = tree.file_scope(id) else {
                        continue;
                    };
                    Some((id, scope))
                } else {
                    None
                };
                if let Ok(modified) = meta.modified() {
                    let builtin = eligible(&path, temp, local.as_deref(), modified);
                    let rule = if builtin.is_none() {
                        rules.iter().find(|r| r.matches(&path, size, modified))
                    } else {
                        None
                    };
                    if let Some(mut kind) = builtin
                        .map(str::to_string)
                        .or_else(|| rule.map(|r| format!("规则 · {}", r.name)))
                    {
                        #[cfg(windows)]
                        let Some((identity, links)) =
                            windows::candidate_identity(&path, local.as_deref(), &mut kind)
                        else {
                            continue;
                        };
                        candidates.push(Candidate {
                            node,
                            temp_scope: temp_scope.map(|(id, root)| temp::Scope::new(id, root)),
                            cache_key: category.clone(),
                            #[cfg(windows)]
                            identity,
                            #[cfg(windows)]
                            links,
                            file_size: size,
                            path,
                            bytes: size,
                            kind,
                            rule: rule.cloned(),
                            modified,
                        });
                    }
                }
            }
        }
    }
    // Directory traversal order is unspecified. A later sibling (including
    // an unreadable directory) can invalidate an earlier candidate.
    candidates.items.retain(|item| {
        item.temp_scope
            .as_ref()
            .is_none_or(|scope| tree.file_scope(scope.id).is_some())
    });
    #[cfg(windows)]
    windows::finish_link_groups(&mut candidates.items);
    // The last animation frame must match the final list after exclusions.
    candidates.totals.clear();
    for item in &candidates.items {
        *candidates.totals.entry(item.kind.clone()).or_default() += item.bytes;
    }
    check(count, &candidates.totals)?;
    trim(&mut snap.folders);
    trim(&mut snap.caches);
    tree.finish();
    snap.files = tree.large.iter().take(50).cloned().collect();
    Ok((snap, candidates.items, tree))
}

/// Parse the final POSIX df -Pk / row. Ignore the localized heading.
pub fn parse_df(output: &[u8]) -> Option<(u64, u64, u64)> {
    let text = std::str::from_utf8(output).ok()?;
    let row = text.trim_end().lines().last()?;
    let mut fields = row.split_whitespace().rev();
    if fields.next()? != "/" || !fields.next()?.ends_with('%') {
        return None;
    }
    let mut bytes = || fields.next()?.parse::<u64>().ok()?.checked_mul(1024);
    let free = bytes()?;
    let used = bytes()?;
    let total = bytes()?;
    (total > 0 && used <= total && free <= total).then_some((total, used, free))
}

#[cfg(test)]
mod tests {
    #[test]
    fn wsl_root_only() {
        assert_eq!(
            super::parse_df(
                b"Filesystem blocks used available capacity mounted\n/dev/sdb 120 70 40 64% /\r\n"
            ),
            Some((122880, 71680, 40960))
        );
        for row in [
            "/dev/sda 12 3 9 25% /mnt/c",
            "no data",
            "/dev/sda 1 2 0 100% /",
            "/dev/sda 18446744073709551615 0 0 0% /",
        ] {
            assert!(super::parse_df(row.as_bytes()).is_none());
        }
    }

    use super::*;
    #[test]
    fn protected_temp_subtrees_never_leak_into_file_cleanup() {
        let temp = std::env::temp_dir().join(format!("disk-guard-{}", std::process::id()));
        fs::create_dir(&temp).unwrap();
        let old = SystemTime::now() - Duration::from_secs(9 * 86400);
        let write_old = |path: PathBuf| {
            let f = fs::File::create(path).unwrap();
            f.set_len(21).unwrap();
            f.set_modified(old).unwrap();
        };
        for sub in [
            "pytest-of-local/pytest-42",
            "playwright_chromiumdev_profile-abc123",
            "work",
        ] {
            let dir = temp.join(sub);
            fs::create_dir_all(dir.join("nested")).unwrap();
            for name in [
                "important.bak",
                "old.tmp",
                "nested/test.log",
                "nested/.lock",
                "nested/main.py",
            ] {
                write_old(dir.join(name));
            }
        }
        write_old(temp.join("outside.bak"));
        write_old(temp.join("outside.old"));
        let rule = Rule {
            name: "logs".into(),
            folder: temp.clone(),
            extension: "log".into(),
            days: 7,
            mib: 0,
            recursive: true,
            enabled: true,
        };
        for now in [
            SystemTime::now(),
            SystemTime::now() + Duration::from_secs(10 * 86400),
        ] {
            let (_, items, tree) = scan_at(
                &temp,
                &temp,
                std::slice::from_ref(&rule),
                now,
                |_, _| Ok(()),
            )
            .unwrap();
            assert!(tree.temp_folders().is_empty());
            assert_eq!(items.len(), 2);
            assert!(items
                .iter()
                .all(|item| item.kind == "临时备份文件"
                    && item.path.parent() == Some(temp.as_path())));
        }
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn test_review_includes_only_expired_profiles_and_individual_pytest_runs() {
        let temp = std::env::temp_dir().join(format!("disk-review-{}", std::process::id()));
        fs::create_dir(&temp).unwrap();
        let empty = temp.join("playwright_chromiumdev_profile-abCD12");
        let profile = temp.join("playwright_chromiumdev_profile-xyEF34");
        let unknown = temp.join("playwright_chromiumdev_profile-ABC123");
        let run = temp.join("pytest-of-local/pytest-17");
        let locked = run.with_file_name("pytest-18");
        let source = run.with_file_name("pytest-19");
        for dir in [
            &empty,
            &profile,
            &unknown,
            &run,
            &locked,
            &source,
            &run.with_file_name("pytest-current"),
        ] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(profile.join("Local State"), "{}").unwrap();
        fs::write(unknown.join("other"), "keep").unwrap();
        fs::write(locked.join(".lock"), "pid").unwrap();
        fs::write(source.join("main.rs"), "keep").unwrap();
        let read = |days| {
            scan_at(
                &temp,
                &temp,
                &[],
                SystemTime::now() + Duration::from_secs(days * 86400),
                |_, _| Ok(()),
            )
            .unwrap()
            .2
        };
        assert!(read(6u64).temp_folders().is_empty());
        let tree = read(8u64);
        let rows = tree.temp_folders();
        assert_eq!(rows.len(), 3);
        assert!(rows
            .iter()
            .any(|r| r.path == empty && r.bytes == 0 && r.test == Some("Playwright")));
        assert!(rows
            .iter()
            .any(|r| r.path == profile && r.test == Some("Playwright")));
        assert!(rows
            .iter()
            .any(|r| r.path == run && r.test == Some("pytest")));
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn temp_review_requires_a_quiet_complete_subtree_and_tracks_removal() {
        let temp = std::env::temp_dir().join(format!("disk-idle-{}", std::process::id()));
        let setup = temp.join("04kdryl0.ax3");
        fs::create_dir_all(setup.join("resources/app/ServiceHub")).unwrap();
        fs::create_dir_all(setup.join("payload")).unwrap();
        for name in ["setup.exe", "vs_installer.exe", "vs_installer.version.json"] {
            fs::write(setup.join(name), "fixture").unwrap();
        }
        let payload = setup.join("payload/chunk.dat");
        fs::File::create(&payload)
            .unwrap()
            .set_len(64 << 20)
            .unwrap();
        let read = || {
            scan_at(
                &temp,
                &temp,
                &[],
                SystemTime::now() + Duration::from_secs(2 * 86400 + 60),
                |_, _| Ok(()),
            )
            .unwrap()
        };
        assert!(scan(&temp, &temp, &[], |_| Ok(()))
            .unwrap()
            .2
            .temp_folders()
            .is_empty());
        let (_, items, mut tree) = read();
        assert!(items.is_empty());
        let folders = tree.temp_folders();
        assert_eq!(folders.len(), 1);
        assert!(folders[0].installer);
        assert_eq!(tree.folder(&temp, folders[0].id).unwrap(), setup);
        tree.apply_manual(
            &temp,
            &BTreeMap::from([(setup.clone(), None)]),
            &mut BTreeMap::new(),
            |_, _| None,
        );
        assert!(tree.temp_folders().is_empty());
        fs::File::options()
            .write(true)
            .open(&payload)
            .unwrap()
            .set_modified(SystemTime::now() + Duration::from_secs(3600))
            .unwrap();
        assert!(read().2.temp_folders().is_empty());
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn only_old_embedded_cache_streams_and_top_level_recent_tmp_are_reviewable() {
        let local = Path::new("user/AppData/Local");
        let temp = local.join("Temp");
        let check = |path: &str, days: u64| {
            eligible(
                Path::new(path),
                &temp,
                Some(local),
                SystemTime::now() - Duration::from_secs(days * 86400),
            )
        };
        for p in [
            "user/AppData/Local/app/EBWebView/Default/Cache/Cache_Data/1234567890abcdef_0",
            "user/AppData/Roaming/com.qodercn.app.stable/Code Cache/js/f_123abc",
            "user/AppData/Local/Packages/OpenAI.Codex_1/LocalCache/Roaming/Codex/web/Codex/Default/GPUCache/f_123abc",
        ] {
            assert_eq!(check(p, 2), Some("桌面应用网页缓存"));
            assert_eq!(check(p, 1), None);
        }
        assert_eq!(
            check("user/AppData/Local/Temp/one.tmp", 2),
            Some("近期临时文件")
        );
        for p in [
            "user/AppData/Local/Temp/sub/one.tmp",
            "user/AppData/Local/app/EBWebView/Default/Cache/Cache_Data/Cookies",
            "user/AppData/Local/app/EBWebView/Default/Service Worker/CacheStorage/f_123abc",
            "user/AppData/Local/.git/EBWebView/Default/GPUCache/f_123abc",
            "user/AppData/Roaming/unknown/Code Cache/js/f_123abc",
            "user/Documents/app/EBWebView/Default/GPUCache/f_123abc",
        ] {
            assert_eq!(check(p, 3), None, "{p}");
        }
    }

    #[test]
    fn overlapping_rules_produce_one_review_item() {
        let root = std::env::temp_dir().join(format!("disk-rule-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("build.log");
        let file = fs::File::create(&path).unwrap();
        file.set_len(22).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(40 * 86400))
            .unwrap();
        drop(file);
        let first = Rule {
            name: "构建".into(),
            folder: root.clone(),
            extension: "log".into(),
            mib: 0,
            days: 30,
            enabled: true,
            recursive: false,
        };
        let second = Rule {
            name: "日志".into(),
            ..first.clone()
        };
        let (_, items, _) = scan(&root, &root.join("Temp"), &[first, second], |_| Ok(())).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, "规则 · 构建");
        assert!(path.is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn large_files_not_limited_by_snapshot() {
        let mut tree = Tree::new();
        let min = 100 * 1024 * 1024;
        for i in 0..61 {
            tree.file(0, min + i, Path::new("large.zip"));
        }
        tree.file(0, min - 1, Path::new("small.zip"));
        tree.finish();
        assert_eq!(tree.large.len(), 61);
        assert_eq!(tree.large[0].1, min + 60);
        assert_eq!(tree.branch(0).unwrap().count, 62);
    }

    #[test]
    fn restrict_browser_cache_to_specific_user_and_data_files() {
        let local = Path::new("local");
        let cache = local.join("Google/Chrome/User Data/Default/Cache/Cache_Data");
        let file = "0123456789abcdef_0";
        assert_eq!(
            local_cache(&cache.join(file), local),
            Some("Chrome 网页缓存")
        );
        assert_eq!(
            local_cache(
                &local
                    .join("Microsoft/Edge/User Data/Profile 2/Code Cache/js")
                    .join(file),
                local
            ),
            Some("Edge 网页缓存")
        );
        for p in [
            cache.join("index"),
            cache.join("Cookies"),
            cache.join("sub").join(file),
            local
                .join("Google/Chrome/User Data/Default/Service Worker/CacheStorage")
                .join(file),
        ] {
            assert_eq!(local_cache(&p, local), None);
        }
        assert_eq!(local_cache(&cache.join(file), Path::new("other")), None);
        assert_eq!(
            eligible(
                &cache.join(file),
                Path::new("temp"),
                Some(local),
                SystemTime::now()
            ),
            None
        );
    }

    #[test]
    fn keep_large_late_entries() {
        let mut list = Candidates::default();
        for bytes in 1..=MAX_ITEMS as u64 + 1 {
            assert!(list.accepts(bytes));
            list.push(Candidate {
                node: 0,
                temp_scope: None,
                cache_key: None,
                path: "item".into(),
                bytes,
                kind: "test".into(),
                modified: SystemTime::now(),
                rule: None,
                #[cfg(windows)]
                identity: [0; 3],
                #[cfg(windows)]
                links: 1,
                file_size: bytes,
            });
        }
        assert!(!list.accepts(1));
        assert_eq!(list.items.len(), MAX_ITEMS);
        assert_eq!(
            list.totals["test"],
            list.items.iter().map(|r| r.bytes).sum::<u64>()
        );
        assert_eq!(list.items.iter().map(|r| r.bytes).min(), Some(2));
    }

    #[test]
    fn editor_cache_is_scoped_to_hashed_streams() {
        let local = Path::new("user/AppData/Local");
        let code = Path::new("user/AppData/Roaming/Code");
        for suffix in ["Cache/Cache_Data", "Code Cache/js", "Code Cache/wasm"] {
            assert_eq!(
                local_cache(&code.join(suffix).join("fe00000000000011_0"), local),
                Some("编辑器缓存")
            );
        }
        for suffix in [
            "User/fe00000000000011_0",
            "Cache/Cache_Data/index",
            "Cache/Cache_Data/profile_0",
            "Code Cache/js/fe00000000000011_7",
        ] {
            assert_eq!(local_cache(&code.join(suffix), local), None);
        }
    }

    #[test]
    fn caches_require_exact_roots_and_retention() {
        let local = Path::new("Local");
        let classify = |path: &str, days: u64| {
            eligible(
                &local.join(path),
                Path::new("Temp"),
                Some(local),
                SystemTime::now() - Duration::from_secs(days * 86400),
            )
        };
        let npm = format!(
            "npm-cache/_cacache/content-v2/sha512/ab/01/{}",
            "b".repeat(124)
        );
        assert_eq!(classify(&npm, 30), Some("npm 下载缓存"));
        assert_eq!(classify(&npm, 29), None);
        assert_eq!(
            classify("npm-cache/_logs/2026-01-01-debug-0.log", 30),
            Some("npm 运行日志")
        );
        assert_eq!(classify("npm-cache/_logs/keep.log", 90), None);
        assert_eq!(
            classify("D3DSCache/demo.cache", 7),
            Some("DirectX 着色器缓存")
        );
        assert_eq!(
            classify("D3DSCache/a1b2c3d4/shader.val", 7),
            Some("DirectX 着色器缓存")
        );
        assert_eq!(classify("D3DSCache/demo.cache", 6), None);
        assert_eq!(classify("Other/D3DSCache/demo.cache", 7), None);
        assert_eq!(
            classify(
                "Google/Chrome/User Data/Default/Cache/Cache_Data/f_0001ab",
                1
            ),
            Some("Chrome 网页缓存")
        );
        assert_eq!(
            classify("NVIDIA/DXCache/abc.bin", 1),
            Some("GPU 着色器缓存")
        );
        assert_eq!(
            classify("pip/Cache/wheels/ab/cd/demo-1.0.whl", 7),
            Some("Python 下载缓存")
        );
    }

    #[test]
    fn windows_blockfile_and_dev_caches_match() {
        let local = Path::new("user/AppData/Local");
        assert_eq!(
            local_cache(
                &Path::new("user/AppData/Roaming/Antigravity/Cache/Cache_Data/f_0000ff"),
                local
            ),
            Some("编辑器缓存")
        );
        assert_eq!(
            local_cache(
                &Path::new("user/AppData/Roaming/Code/CachedData/abc123/v8.code"),
                local
            ),
            Some("编辑器缓存")
        );
        assert_eq!(
            local_cache(
                &Path::new("user/.cargo/registry/cache/index.crates.io-123/serde-1.0.crate"),
                local
            ),
            Some("Cargo 包缓存")
        );
        assert_eq!(
            local_cache(
                &local.join("Microsoft/Edge/User Data/GrShaderCache/GPUCache/f_000012"),
                local
            ),
            Some("Edge 网页缓存")
        );
    }

    #[test]
    fn inventory_and_preview() {
        let root = std::env::temp_dir().join(format!("disk-core-{}", std::process::id()));
        let dir = root.join("MoxuBuild/target/debug/incremental/crate/s-test");
        fs::create_dir_all(&dir).unwrap();
        fs::write(root.join("MoxuBuild/Cargo.toml"), "").unwrap();
        fs::create_dir(root.join("Temp")).unwrap();
        let old = SystemTime::now() - Duration::from_secs(8 * 86400);
        for path in [
            root.join("Temp/old.tmp"),
            root.join("keep.zip"),
            dir.join("dep-graph.bin"),
            dir.join("secret.tmp"),
        ] {
            let f = fs::File::create(path).unwrap();
            f.set_len(16).unwrap();
            f.set_modified(old).unwrap();
        }
        fs::write(root.join("new.tmp"), "new").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, root.join("cycle")).unwrap();
        let (snap, list, tree) = scan(&root, &root.join("Temp"), &[], |_| Ok(())).unwrap();
        let branch = tree.branch(0).unwrap();
        assert_eq!((branch.total, branch.direct, branch.count), (67, 19, 6));
        let nested = tree
            .branch(
                branch
                    .children
                    .iter()
                    .find(|r| r.name == "MoxuBuild")
                    .unwrap()
                    .id,
            )
            .unwrap();
        assert_eq!(nested.children[0].name, "target");
        assert_eq!(nested.children[0].bytes, 32);
        assert!(tree.branch(99999).is_none());
        assert_eq!(list.len(), 2);
        assert!(list
            .iter()
            .all(|c| c.modified.elapsed().unwrap().as_secs() > 604800));
        assert_eq!(snap.caches.values().sum::<u64>(), 32);
        assert_eq!(snap.folders.values().sum::<u64>(), 67);
        assert!(scan(&root, &root, &[], |_| Err("cancel".into())).is_err());
        for c in list {
            assert!(c.path.exists())
        }
        fs::remove_dir_all(root).unwrap();
    }
}
