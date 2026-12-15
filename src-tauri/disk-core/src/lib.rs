//! Read-only inventory. Cleanup receives only entries from the current in-memory scan.
pub mod rules;
pub mod tree;
use rules::Rule;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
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
    pub path: PathBuf,
    pub bytes: u64,
    pub kind: String,
    #[serde(skip)]
    rule: Option<Rule>,
    #[serde(skip)]
    modified: SystemTime,
    #[cfg(windows)]
    #[serde(skip)]
    identity: [u32; 3],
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
        "playwright-report" | "test-results" | "allure-results" => Some("测试报告"),
        "incremental" | "deps" | "build" if parent.parent()?.ends_with("target") => {
            Some(if name == "incremental" {
                "Rust 增量缓存"
            } else {
                "Rust 构建产物"
            })
        }
        _ => None,
    }
}

// Only finalized compiler cache files in conventional Cargo project layouts.
fn cargo_profile(path: &Path) -> Option<&Path> {
    let session = path.parent()?;
    let inc = session.parent()?.parent()?;
    let profile = inc.parent()?;
    let target = profile.parent()?;
    let file = path.file_name()?.to_str()?;
    if session.file_name()?.to_str()?.starts_with("s-")
        && inc.ends_with("incremental")
        && (profile.ends_with("debug") || profile.ends_with("release"))
        && target.ends_with("target")
        && target.parent()?.join("Cargo.toml").is_file()
        && matches!(
            file,
            "dep-graph.bin" | "query-cache.bin" | "work-products.bin"
        )
    {
        Some(profile)
    } else {
        None
    }
}

fn eligible(path: &Path, temp: &Path, modified: SystemTime) -> Option<&'static str> {
    if modified.elapsed().ok()? < Duration::from_secs(7 * 86400) {
        return None;
    }
    if path.parent() == Some(temp) && path.extension()?.eq_ignore_ascii_case("tmp") {
        return Some("临时文件");
    }
    cargo_profile(path).map(|_| "Rust 增量缓存")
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
    let mut candidates = Vec::new();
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
            if size > 0 && candidates.len() < 5000 && path.to_str().is_some() {
                if let Ok(modified) = meta.modified() {
                    let builtin = eligible(&path, temp, modified);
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
    Ok((snap, candidates, tree))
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
        let (_, items, _) = scan(&root, &root, &[first, second], |_| Ok(())).unwrap();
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
