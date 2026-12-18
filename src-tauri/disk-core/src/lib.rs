//! Read-only inventory. Cleanup receives only entries from the current in-memory scan.
mod generated;
pub mod rules;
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
}

impl Candidate {
    // Markers are needed by remove_checked even when the user selects the whole group.
    pub fn is_build_marker(&self) -> bool {
        self.kind.starts_with("Rust ")
            && (self.path.ends_with("dep-graph.bin")
                || self.path.extension().is_some_and(|ext| ext == "d"))
    }
    pub fn required_marker(&self) -> Option<PathBuf> {
        let dir = self.path.parent()?;
        match self.path.extension()?.to_str()? {
            "o" | "obj" => Some(dir.join("dep-graph.bin")),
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
        "incremental" | "deps" | "build" if parent.parent()?.ends_with("target") => {
            Some(if name == "incremental" {
                "Rust 增量缓存"
            } else {
                "Rust 构建产物"
            })
        }
        _ => generated::category(path),
    }
}

// Only finalized compiler cache files in conventional Cargo project layouts.
fn cargo_profile(path: &Path) -> Option<&Path> {
    let session = path.parent()?;
    let inc = session.parent()?.parent()?;
    let profile = inc.parent()?;
    let file = path.file_name()?.to_str()?;
    if session.file_name()?.to_str()?.starts_with("s-")
        && !session.file_name()?.to_str()?.ends_with("-working")
        && inc.ends_with("incremental")
        && (cargo_layout(profile)
            || (profile.parent()?.ends_with("target")
                && (profile.ends_with("debug") || profile.ends_with("release"))
                && profile.parent()?.parent()?.join("Cargo.toml").is_file()))
        && (matches!(
            file,
            "dep-graph.bin" | "query-cache.bin" | "work-products.bin"
        ) || (file
            .strip_suffix(".o")
            .or_else(|| file.strip_suffix(".obj"))
            .is_some_and(|stem| {
                stem.len() >= 16 && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
            && session.join("dep-graph.bin").is_file()
            && cargo_layout(profile)))
    {
        Some(profile)
    } else {
        None
    }
}

// Cargo dependency intermediates only. Never include executables, DLLs or final outputs.
fn cargo_layout(profile: &Path) -> bool {
    let Some(target) = profile.parent() else {
        return false;
    };
    target.ends_with("target")
        && (profile.ends_with("debug") || profile.ends_with("release"))
        && profile.join(".cargo-lock").is_file()
        && !rules::protected(profile)
        && (target
            .parent()
            .is_some_and(|root| root.join("Cargo.toml").is_file())
            || (profile.join(".fingerprint").is_dir()
                && (target.join(".rustc_info.json").is_file()
                    || target.join("CACHEDIR.TAG").is_file()
                    || profile.join("build").is_dir())))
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

fn local_cache(path: &Path, local: &Path) -> Option<&'static str> {
    let file = path.file_name()?.to_str()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    let ext = ext.as_deref().unwrap_or("");
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    let dir = path.parent()?;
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
            if path.starts_with(root.join("CachedData"))
                || dir == root.join("CachedExtensionVSIXs")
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
    if matches!(
        next,
        "GrShaderCache" | "ShaderCache" | "GraphiteDawnCache"
    ) {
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
    if dependency_profile(path).is_some() {
        return Some(if age < 1 {
            "Rust 近期构建文件"
        } else {
            "Rust 依赖中间文件"
        });
    }
    if let Some(profile) = cargo_profile(path) {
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
            "Chrome 网页缓存" | "Edge 网页缓存" | "编辑器缓存" | "GPU 着色器缓存" => 1,
            "应用崩溃转储" | "npm 下载缓存" | "npm 运行日志" => 30,
            _ => 7,
        };
        return (age >= min_age).then_some(kind);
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
        return Some("临时文件");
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
        let index = if self.items.len() < MAX_ITEMS {
            self.items.push(item);
            self.items.len() - 1
        } else {
            let std::cmp::Reverse((_, index)) = self.sizes.pop().unwrap();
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
    rules::validate(rules)?;
    let mut tree = Tree::new();
    let mut snap = Snapshot::default();
    let mut candidates = Candidates::default();
    #[cfg(windows)]
    let local = windows::resolved_local_app_data();
    #[cfg(not(windows))]
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let mut stack = vec![(root.to_owned(), 0, None::<String>, None::<String>)];
    let mut count = 0;
    while let Some((dir, node, top, category)) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if dir == root => return Err(e.to_string()),
            Err(_) => {
                tree.unreadable(node);
                snap.skipped += 1;
                continue;
            }
        };
        for entry in entries {
            if count % 1024 == 0 {
                check(count)?
            }
            count += 1;
            let Ok((path, meta)) = entry.and_then(|e| Ok((e.path(), e.metadata()?))) else {
                snap.skipped += 1;
                continue;
            };
            if !plain(&meta) {
                snap.skipped += 1;
                continue;
            }
            if meta.is_dir() {
                let top = top.clone().unwrap_or_else(|| path.display().to_string());
                let group = category
                    .clone()
                    .or_else(|| cache(&path).map(|n| format!("{n} · {}", path.display())));
                let child = tree.add(node, &path);
                stack.push((path, child, Some(top), group));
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
                if let Ok(modified) = meta.modified() {
                    let builtin = eligible(&path, temp, local.as_deref(), modified);
                    let rule = if builtin.is_none() {
                        rules.iter().find(|r| r.matches(&path, size, modified))
                    } else {
                        None
                    };
                    if let Some(kind) = builtin
                        .map(str::to_string)
                        .or_else(|| rule.map(|r| format!("规则 · {}", r.name)))
                    {
                        #[cfg(windows)]
                        let Some(identity) = windows::preview_identity(&path) else {
                            continue;
                        };
                        candidates.push(Candidate {
                            node,
                            cache_key: category.clone(),
                            #[cfg(windows)]
                            identity,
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
    check(count)?;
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
                cache_key: None,
                path: "item".into(),
                bytes,
                kind: "test".into(),
                modified: SystemTime::now(),
                rule: None,
                #[cfg(windows)]
                identity: [0; 3],
            });
        }
        assert!(!list.accepts(1));
        assert_eq!(list.items.len(), MAX_ITEMS);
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
            classify("Google/Chrome/User Data/Default/Cache/Cache_Data/f_0001ab", 1),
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
        let old = SystemTime::now() - Duration::from_secs(8 * 86400);
        for path in [
            root.join("old.tmp"),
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
        let (snap, list, tree) = scan(&root, &root, &[], |_| Ok(())).unwrap();
        let branch = tree.branch(0).unwrap();
        assert_eq!((branch.total, branch.direct, branch.count), (67, 35, 6));
        let nested = tree.branch(branch.children[0].id).unwrap();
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
