use super::*;
use std::collections::BTreeSet;
use std::os::windows::{
    ffi::OsStrExt,
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use windows_sys::Win32::Storage::FileSystem::*;

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

pub fn drives() -> BTreeMap<String, (u64, u64)> {
    let mut result = BTreeMap::new();
    for letter in 'A'..='Z' {
        let root = format!("{letter}:\\");
        let name = wide(Path::new(&root));
        let (mut total, mut free) = (0, 0);
        // DRIVE_FIXED only. Never accept a caller-supplied arbitrary path.
        if unsafe {
            GetDriveTypeW(name.as_ptr()) == 3
                && GetDiskFreeSpaceExW(name.as_ptr(), std::ptr::null_mut(), &mut total, &mut free)
                    != 0
        } {
            result.insert(root, (total, free));
        }
    }
    result
}

pub fn allocated(path: &Path) -> Option<u64> {
    let mut high = 0;
    let low = unsafe { GetCompressedFileSizeW(wide(path).as_ptr(), &mut high) };
    (low != u32::MAX).then_some((high as u64) << 32 | low as u64)
}

fn identity(file: &fs::File) -> Option<[u32; 3]> {
    let (id, links) = file_id(file)?;
    (links == 1).then_some(id)
}

fn file_id(file: &fs::File) -> Option<([u32; 3], u32)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
        || info.nNumberOfLinks == 0
    {
        return None;
    }
    Some((
        [
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ],
        info.nNumberOfLinks,
    ))
}

pub(super) fn preview_identity(path: &Path) -> Option<[u32; 3]> {
    let (id, links) = preview_id(path)?;
    (links == 1).then_some(id)
}

fn preview_id(path: &Path) -> Option<([u32; 3], u32)> {
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    file_id(&file)
}

fn shared_object(path: &Path, local: &Path) -> bool {
    path.starts_with(local)
        && path
            .extension()
            .is_some_and(|ext| ext == "o" || ext == "obj")
        && path.parent().is_some_and(finalized_session)
        && cargo_profile(path).is_some_and(|profile| detached(profile, local))
}

pub(super) fn candidate_identity(
    path: &Path,
    local: Option<&Path>,
    kind: &mut String,
) -> Option<([u32; 3], u32)> {
    let (id, links) = preview_id(path)?;
    if links > 1 {
        if !kind.starts_with("Rust ") || !shared_object(path, local?) {
            return None;
        }
        *kind = "Rust 共享增量缓存".into();
    }
    Some((id, links))
}

// Run after top-N truncation. Every name must be present in this scan and in
// the same incremental directory. Attribute physical bytes only once.
pub(super) fn finish_link_groups(items: &mut Vec<Candidate>) {
    let mut groups = BTreeMap::new();
    for item in items.iter().filter(|i| i.links > 1) {
        let root = item.path.ancestors().nth(3).unwrap();
        let (first, count, valid) =
            groups
                .entry(item.identity)
                .or_insert((root.to_owned(), 0u32, true));
        *count += 1;
        *valid &= first == root;
    }
    items.retain(|item| {
        item.links == 1
            || groups
                .get(&item.identity)
                .is_some_and(|(_, count, valid)| *valid && *count == item.links)
    });
    for item in items.iter_mut().filter(|i| i.links > 1) {
        let (_, count, _) = groups.get_mut(&item.identity).unwrap();
        *count -= 1;
        let links = u64::from(item.links);
        item.bytes = item.file_size / links + u64::from(u64::from(*count) < item.file_size % links);
    }
}

pub struct CleanupBatch {
    remaining: BTreeMap<[u32; 3], u32>,
    checked_temp: BTreeMap<PathBuf, bool>,
}
impl CleanupBatch {
    pub fn new<'a>(selected: impl Iterator<Item = &'a Candidate>) -> Self {
        let mut remaining = BTreeMap::new();
        let mut groups = BTreeMap::new();
        for item in selected.filter(|i| i.links > 1) {
            let (links, paths) = groups
                .entry(item.identity)
                .or_insert((item.links, BTreeSet::new()));
            if preview_id(&item.path) == Some((item.identity, *links)) {
                paths.insert(&item.path);
            }
        }
        for (id, (links, paths)) in groups {
            if paths.len() == links as usize {
                remaining.insert(id, links);
            }
        }
        Self {
            remaining,
            checked_temp: BTreeMap::new(),
        }
    }
    pub fn remove(&mut self, item: &Candidate) -> Result<u64, String> {
        if let Some(scope) = &item.temp_scope {
            if !*self
                .checked_temp
                .entry(scope.root.clone())
                .or_insert_with(|| temp::permits_files(scope))
            {
                return Err("临时目录包含活动、锁或工作文件，请重新扫描".into());
            }
        }
        if item.links == 1 {
            remove_with_links(item, 1)?;
            return Ok(item.file_size);
        }
        let count = self
            .remaining
            .get_mut(&item.identity)
            .ok_or("共享缓存未全部选中或已变化，请重新扫描并选择整组")?;
        remove_with_links(item, *count)?;
        *count -= 1;
        Ok(if *count == 0 { item.file_size } else { 0 })
    }

    pub fn retryable(&self, item: &Candidate) -> bool {
        item.links == 1 || self.remaining.contains_key(&item.identity)
    }

    // Keep the original order and return retry indices in the new preview.
    pub fn retain_pending(
        &self,
        items: &mut Vec<Candidate>,
        removed: &[usize],
        failed: &BTreeSet<usize>,
    ) -> Vec<usize> {
        let deleted: BTreeSet<_> = removed.iter().copied().collect();
        let mut scopes = BTreeMap::new();
        let mut parents = BTreeSet::new();
        for &index in removed {
            let item = &items[index];
            if let (Some(scope), Some(parent)) = (&item.temp_scope, item.path.parent()) {
                if parents.insert(parent) {
                    scopes
                        .entry(scope.id)
                        .or_insert_with(|| scope.clone())
                        .record_deletion(parent);
                }
            }
        }
        let mut retry = Vec::new();
        let mut original = 0;
        let mut retained = 0;
        items.retain_mut(|item| {
            let keep = !deleted.contains(&original);
            if keep {
                if let Some(scope) = &mut item.temp_scope {
                    if let Some(updated) = scopes.get(&scope.id) {
                        *scope = updated.clone();
                    }
                }
                if failed.contains(&original) {
                    retry.push(retained);
                }
                retained += 1;
            }
            original += 1;
            keep
        });
        self.reconcile(items);
        retry
    }

    // Only account for links deleted through this batch. Never trust a smaller
    // link count observed on disk to relax the original selection checks.
    fn reconcile(&self, remaining: &mut [Candidate]) {
        let mut counts = self.remaining.clone();
        for item in remaining.iter_mut().filter(|i| i.links > 1) {
            let Some(&links) = self.remaining.get(&item.identity) else {
                continue;
            };
            if links == 0 || links == item.links {
                continue;
            }
            let index = counts.get_mut(&item.identity).unwrap();
            *index -= 1;
            item.links = links;
            item.bytes = item.file_size / u64::from(links)
                + u64::from(u64::from(*index) < item.file_size % u64::from(links));
        }
    }
}

// Match the opened object against its original absolute path, including all parents.
// Delete via the checked handle so a later path swap cannot redirect deletion.
pub fn remove(item: &Candidate) -> Option<()> {
    remove_checked(item).ok()
}

pub fn canonical_path(path: &Path) -> PathBuf {
    let Ok(canon) = fs::canonicalize(path) else {
        return path.to_path_buf();
    };
    let s = canon.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        canon
    }
}

pub fn resolved_temp_dir() -> PathBuf {
    canonical_path(&std::env::temp_dir())
}

pub fn resolved_local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|v| canonical_path(Path::new(&v)))
}

fn clear_readonly(file: &fs::File, attrs: u32) -> Result<(), String> {
    if attrs & FILE_ATTRIBUTE_READONLY == 0 {
        return Ok(());
    }
    let cleaned = attrs & !FILE_ATTRIBUTE_READONLY;
    let basic = FILE_BASIC_INFO {
        CreationTime: 0,
        LastAccessTime: 0,
        LastWriteTime: 0,
        ChangeTime: 0,
        FileAttributes: if cleaned == 0 {
            FILE_ATTRIBUTE_NORMAL
        } else {
            cleaned
        },
    };
    (unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileBasicInfo,
            (&basic as *const FILE_BASIC_INFO).cast(),
            std::mem::size_of_val(&basic) as u32,
        )
    } != 0)
        .then_some(())
        .ok_or_else(|| io_reason(std::io::Error::last_os_error()))
}

fn eq_wide_path(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(&x, &y)| {
            let norm = |c: u16| {
                if c == b'/' as u16 {
                    b'\\' as u16
                } else if (b'A' as u16..=b'Z' as u16).contains(&c) {
                    c + 32
                } else {
                    c
                }
            };
            norm(x) == norm(y)
        })
}

fn io_reason(err: std::io::Error) -> String {
    match err.raw_os_error() {
        Some(32 | 33) => "文件正在使用，请关闭相关应用后重试".into(),
        Some(5) => "访问被拒绝，请检查权限和只读属性".into(),
        Some(2 | 3) => "文件已不存在，请重新扫描".into(),
        _ => err.to_string(),
    }
}
pub fn remove_checked(item: &Candidate) -> Result<(), String> {
    if item
        .temp_scope
        .as_ref()
        .is_some_and(|scope| !temp::permits_files(scope))
    {
        return Err("临时目录已变化，请重新扫描".into());
    }
    if item.links != 1 {
        return Err("共享缓存需成组检查".into());
    }
    remove_with_links(item, 1)
}
fn remove_with_links(item: &Candidate, links: u32) -> Result<(), String> {
    let path = &item.path;
    let local = resolved_local_app_data();
    if (item.links > 1 || item.kind == "Rust 共享增量缓存")
        && !local.as_deref().is_some_and(|dir| shared_object(path, dir))
    {
        return Err("独立构建目录已变化，请重新扫描".into());
    }
    if let Some(rule) = &item.rule {
        if !rule.matches(path, item.bytes, item.modified) {
            return Err("文件状态或清理规则已变化，请重新扫描".into());
        }
    } else if eligible(path, &resolved_temp_dir(), local.as_deref(), item.modified).is_none() {
        return Err("文件状态或清理规则已变化，请重新扫描".into());
    }
    let mut guards = Vec::new();
    if let Some(profile) = cargo_profile(path)
        .or_else(|| dependency_profile(path))
        .or_else(|| {
            local
                .as_deref()
                .and_then(|dir| detached_dependency(path, dir))
        })
    {
        let standalone = local.as_deref().is_some_and(|dir| detached(profile, dir));
        for marker in [".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"] {
            if marker != ".cargo-lock" && !standalone {
                continue;
            }
            match fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(profile.join(marker))
            {
                Ok(lock) => {
                    if !plain(&lock.metadata().map_err(io_reason)?) {
                        return Err("文件状态或清理规则已变化，请重新扫描".into());
                    }
                    guards.push(lock)
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::NotFound
                        && (marker != ".cargo-lock" || (!standalone && !cargo_layout(profile))) => {
                }
                Err(e) => {
                    return Err(if matches!(e.raw_os_error(), Some(32 | 33)) {
                        "项目正在构建，请结束构建后重试".to_string()
                    } else {
                        io_reason(e)
                    });
                }
            }
        }
    }
    let file = fs::OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(io_reason)?;
    let meta = file.metadata().map_err(io_reason)?;
    if !plain(&meta)
        || !meta.is_file()
        || meta.len() != item.file_size
        || meta.modified().map_err(io_reason)? != item.modified
    {
        return Err("文件状态或清理规则已变化，请重新扫描".into());
    }
    if file_id(&file) != Some((item.identity, links))
        || (item.links > 1 && meta.permissions().readonly())
    {
        return Err("文件身份、硬链接数或只读状态已变化".into());
    }
    clear_readonly(&file, meta.file_attributes())?;
    dispose_checked(&file, path, item.identity, links)
}

fn dispose(file: &fs::File, path: &Path, id: [u32; 3]) -> Result<(), String> {
    dispose_checked(file, path, id, 1)
}
fn dispose_checked(file: &fs::File, path: &Path, id: [u32; 3], links: u32) -> Result<(), String> {
    let raw: Vec<u16> = path.as_os_str().encode_wide().collect();
    let prefix: Vec<u16> = "\\\\?\\".encode_utf16().collect();
    let expected = if raw.starts_with(&prefix) {
        raw
    } else {
        let mut full = prefix;
        full.extend(raw);
        full
    };
    let mut actual = vec![0u16; expected.len() + 1];
    let handle = file.as_raw_handle();
    let mut n =
        unsafe { GetFinalPathNameByHandleW(handle, actual.as_mut_ptr(), actual.len() as u32, 0) };
    if n as usize >= actual.len() {
        actual.resize(n as usize + 1, 0);
        n = unsafe {
            GetFinalPathNameByHandleW(handle, actual.as_mut_ptr(), actual.len() as u32, 0)
        };
    }
    if n == 0 || !eq_wide_path(&actual[..n as usize], &expected) {
        return Err("文件状态或清理规则已变化，请重新扫描".into());
    }
    if file_id(file) != Some((id, links)) {
        return Err("文件状态或清理规则已变化，请重新扫描".into());
    }
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    (unsafe {
        SetFileInformationByHandle(
            handle,
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    } != 0)
        .then_some(())
        .ok_or_else(|| io_reason(std::io::Error::last_os_error()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_temp_cleanup_allows_own_changes_but_rechecks_sibling_locks() {
        use std::os::windows::fs::FileTimesExt;
        let temp = resolved_temp_dir().join(format!("disk-batch-{}", std::process::id()));
        fs::create_dir(&temp).unwrap();
        let root = temp.join("idle");
        fs::create_dir(&root).unwrap();
        let old = SystemTime::now() - Duration::from_secs(10 * 86400);
        let age = |path: &Path| {
            fs::OpenOptions::new()
                .access_mode(FILE_WRITE_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)
                .unwrap()
                .set_times(fs::FileTimes::new().set_created(old).set_modified(old))
                .unwrap();
        };
        for file in ["first.tmp", "second.tmp", "third.tmp"] {
            let path = root.join(file);
            fs::write(&path, "test").unwrap();
            age(&path);
        }
        age(&root);
        let mut pending = scan(&temp, &temp, &[], |_| Ok(())).unwrap().1;
        pending.retain(|item| item.path.starts_with(&root));
        assert_eq!(pending.len(), 3);
        for _ in 0..2 {
            let mut batch = CleanupBatch::new(pending.iter().take(1));
            assert_eq!(batch.remove(&pending[0]).unwrap(), 4);
            assert!(batch
                .retain_pending(&mut pending, &[0], &BTreeSet::new())
                .is_empty());
        }
        let lock = root.join(".lock");
        fs::write(&lock, "locked").unwrap();
        age(&lock);
        age(&root);
        assert!(CleanupBatch::new(pending.iter())
            .remove(&pending[0])
            .is_err());
        assert!(pending[0].path.is_file());
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn detached_artifacts_require_build_markers_and_all_shared_names() {
        let local = resolved_local_app_data().unwrap();
        let root = local.join(format!("DeskoFixture-{}Build", std::process::id()));
        fs::create_dir(&root).unwrap();
        let profile = root.join("target/debug");
        let deps = profile.join("deps");
        let crate_dir = profile.join("incremental/crate-abc");
        for d in [
            &deps,
            &crate_dir,
            &profile.join(".fingerprint"),
            &profile.join("build"),
        ] {
            fs::create_dir_all(d).unwrap();
        }
        for f in [".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"] {
            fs::write(profile.join(f), "").unwrap();
        }
        let scan_items = || {
            scan(&root, &resolved_temp_dir(), &[], |_| Ok(()))
                .unwrap()
                .1
        };
        let exe = deps.join("demo-0123456789abcdef.exe");
        let dll = deps.join("demo-0123456789abcdef.dll.lib");
        let output = profile.join("demo-0123456789abcdef.exe");
        let anonymous = deps.join("demo.exe");
        for f in [&exe, &dll, &output, &anonymous] {
            fs::write(f, "test").unwrap();
        }
        assert!(scan_items().is_empty());
        fs::write(root.join("target/.rustc_info.json"), "{}").unwrap();
        let artifacts = scan_items();
        assert_eq!(artifacts.len(), 2);
        let guard = fs::File::open(profile.join(".cargo-artifact-lock")).unwrap();
        assert!(remove_checked(&artifacts[0]).is_err());
        drop(guard);
        let unselected = artifacts[0].clone();
        for item in artifacts {
            remove_checked(&item).unwrap();
        }
        assert!(output.is_file() && anonymous.is_file());
        let object = |suffix: &str| {
            let prefix = format!("s-hp9c07p3wq-{suffix}");
            let dir = crate_dir.join(format!("{prefix}-5sgnovnhiw4w8qsh9c57990a6"));
            fs::create_dir(&dir).unwrap();
            fs::write(crate_dir.join(format!("{prefix}.lock")), "").unwrap();
            dir.join("divvdu9zlntptf1e0i58rn18e.o")
        };
        let a = object("10j0j3j");
        let b = object("20j0j3j");
        fs::write(&a, "abcde").unwrap();
        fs::hard_link(&a, &b).unwrap();
        let items = scan_items();
        assert_eq!(items.len(), 2);
        assert_eq!(items.iter().map(|it| it.bytes).sum::<u64>(), 5);
        assert!(CleanupBatch::new(items.iter().take(1))
            .remove(&items[0])
            .is_err());
        let external = root.join("keep");
        fs::hard_link(&a, &external).unwrap();
        assert!(scan_items().is_empty());
        assert!(CleanupBatch::new(items.iter()).remove(&items[0]).is_err());
        fs::remove_file(external).unwrap();
        let mut batch = CleanupBatch::new(items.iter());
        assert_eq!(batch.remove(&items[0]).unwrap(), 0);
        let guard = fs::File::open(profile.join(".cargo-build-lock")).unwrap();
        assert!(batch.remove(&items[1]).is_err());
        drop(guard);
        let mut pending = vec![items[0].clone(), unselected.clone(), items[1].clone()];
        let retry = batch.retain_pending(&mut pending, &[0], &BTreeSet::from([2]));
        assert_eq!(retry, vec![1]);
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].path, unselected.path);
        assert_eq!(pending[1].bytes, 5);
        assert_eq!(pending[1].links, 1);
        let mut next = CleanupBatch::new(retry.iter().map(|&i| &pending[i]));
        assert_eq!(next.remove(&pending[retry[0]]).unwrap(), 5);
        assert!(!a.exists() && !b.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_deletes_the_original_idle_single_link_cache_file() {
        let root = std::env::temp_dir().join(format!("disk-clean-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let profile = root.join("target/debug");
        let dir = profile.join("incremental/crate/s-test");
        fs::create_dir_all(&dir).unwrap();
        fs::write(root.join("Cargo.toml"), "").unwrap();
        let lock = fs::File::create(profile.join(".cargo-lock")).unwrap();
        let path = dir.join("query-cache.bin");
        let old = SystemTime::now() - Duration::from_secs(8 * 86400);
        let create = || {
            let f = fs::File::create(&path).unwrap();
            f.set_len(16).unwrap();
            f.set_modified(old).unwrap();
        };
        create();
        let preview = || {
            scan(&root, &root.join("Temp"), &[], |_| Ok(()))
                .unwrap()
                .1
                .pop()
                .unwrap()
        };
        let original = preview();
        assert!(remove(&original).is_none());
        drop(lock);
        fs::rename(&path, dir.join("original")).unwrap();
        create();
        assert!(remove(&original).is_none());
        let current = preview();
        let link = dir.join("link");
        fs::hard_link(&path, &link).unwrap();
        assert!(remove(&current).is_none());
        fs::remove_file(link).unwrap();
        let reader = fs::File::open(&path).unwrap();
        assert!(remove(&current).is_none());
        drop(reader);
        assert!(remove(&current).is_some());
        assert!(!path.exists());
        fs::remove_dir_all(root).unwrap();
    }
}

pub mod wsl;

// The UI only gets a one-use ticket. Recheck the entire item before handing it to Explorer.
#[derive(PartialEq)]
pub struct RecycleItem {
    pub path: PathBuf,
    pub bytes: u64,
    pub files: u64,
    entries: BTreeMap<PathBuf, ([u32; 3], SystemTime, u64, bool)>,
}
// Resolve direct files lazily, so a full-volume scan need not retain every pathname.
pub fn direct_files(
    dir: &Path,
    check: impl Fn() -> Result<(), String>,
) -> Result<Vec<(PathBuf, u64, bool)>, String> {
    if fs::canonicalize(dir).map_err(io_reason)?.as_os_str()
        != std::ffi::OsStr::new(&format!(r"\\?\{}", dir.display()))
    {
        return Err("路径已重定向，请重新扫描".into());
    }
    let mut files = Vec::new();
    for (i, child) in fs::read_dir(dir).map_err(io_reason)?.enumerate() {
        if i % 256 == 0 {
            check()?;
        }
        let Ok(child) = child else { continue };
        let Ok(meta) = child.metadata() else { continue };
        let path = child.path();
        if meta.is_file() && plain(&meta) && path.to_str().is_some() {
            let protected =
                meta.file_attributes() & (FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_HIDDEN) != 0
                    || rules::protected(&path);
            files.push((path, meta.len(), protected));
        }
    }
    files.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    Ok(files)
}

impl RecycleItem {
    // After a cancelled or interrupted operation, count only paths confirmed
    // absent. A missing directory covers every descendant in the ticket.
    pub fn collect_missing(&self, removed: &mut BTreeMap<PathBuf, Option<u64>>) {
        let mut missing_dir: Option<&Path> = None;
        for (path, &(_, _, bytes, directory)) in &self.entries {
            if missing_dir.is_some_and(|parent| path.starts_with(parent)) {
                continue;
            }
            if matches!(path.try_exists(), Ok(false)) {
                removed.insert(path.clone(), (!directory).then_some(bytes));
                if directory {
                    missing_dir = Some(path);
                }
            }
        }
    }

    // Only remove the exact objects confirmed in the preview. Descendants sort
    // before parents in reverse path order. Windows refuses nonempty directories.
    pub fn delete_confirmed(&self, check: impl Fn() -> Result<(), String>) -> Result<(), String> {
        let directory = self.entries.get(&self.path).ok_or("确认记录无效")?.3;
        if Self::inspect(&self.path, directory, self.bytes, &check)? != *self {
            return Err("确认期间项目已发生变化，请重新扫描".into());
        }
        for (path, &(id, modified, len, directory)) in self.entries.iter().rev() {
            check()?;
            let file = fs::OpenOptions::new()
                .access_mode(DELETE | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES)
                .share_mode(if directory {
                    FILE_SHARE_READ | FILE_SHARE_WRITE
                } else {
                    0
                })
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)
                .map_err(io_reason)?;
            let meta = file.metadata().map_err(io_reason)?;
            if !plain(&meta)
                || meta.is_dir() != directory
                || meta.file_attributes() & FILE_ATTRIBUTE_SYSTEM != 0
                || (!directory
                    && (meta.len() != len || meta.modified().map_err(io_reason)? != modified))
            {
                return Err("文件已变化，已停止删除，请重新扫描".into());
            }
            clear_readonly(&file, meta.file_attributes())
                .map_err(|e| format!("{} · {e}", path.display()))?;
            dispose(&file, path, id).map_err(|e| format!("{} · {e}", path.display()))?;
        }
        Ok(())
    }

    pub fn inspect(
        path: &Path,
        directory: bool,
        expected: u64,
        check: impl Fn() -> Result<(), String>,
    ) -> Result<Self, String> {
        Self::inspect_for_tree(path, directory, expected, None, check)
    }

    pub fn inspect_for_tree(
        path: &Path,
        directory: bool,
        expected: u64,
        tree: Option<&Tree>,
        check: impl Fn() -> Result<(), String>,
    ) -> Result<Self, String> {
        let mut result = Self {
            path: path.into(),
            bytes: 0,
            files: 0,
            entries: BTreeMap::new(),
        };
        let user = std::env::var_os("USERPROFILE").map(|v| canonical_path(Path::new(&v)));
        if path.parent().is_none()
            || path.to_str().is_none()
            || path.components().count() < 3
            || user
                .as_ref()
                .is_some_and(|u| u.starts_with(path) || (path.parent() == Some(u) && directory))
        {
            return Err("不能移除磁盘根目录、用户目录或个人库根目录".into());
        }
        let temp = resolved_temp_dir();
        let inside_temp = path.starts_with(&temp) && path != temp;
        let review = tree
            .filter(|_| directory && inside_temp)
            .and_then(|t| t.review_kind(path));
        let now = SystemTime::now();
        if review
            .is_some_and(|kind| temp::classify(&temp, path) != Some(kind) || !kind.complete(path))
        {
            return Err("临时目录标识已变化，请重新扫描".into());
        }
        let mut pending = vec![path.to_owned()];
        while let Some(entry) = pending.pop() {
            if result.entries.len() % 256 == 0 {
                check()?
            }
            let meta = fs::symlink_metadata(&entry).map_err(io_reason)?;
            if review.is_some_and(|kind| !kind.allows(&entry, &meta, now)) {
                return Err("临时目录包含近期活动或工作文件，请重新扫描".into());
            }
            if entry == path && directory != meta.is_dir() {
                return Err("项目类型已变化，请重新扫描".into());
            }
            if !plain(&meta)
                || meta.file_attributes() & FILE_ATTRIBUTE_SYSTEM != 0
                || rules::protected(&entry)
                || entry.components().any(|part| {
                    (!inside_temp && part.as_os_str().eq_ignore_ascii_case("appdata"))
                        || matches!(
                            part.as_os_str()
                                .to_string_lossy()
                                .to_ascii_lowercase()
                                .as_str(),
                            ".cargo"
                                | ".aws"
                                | ".kube"
                                | ".config"
                                | "recovery"
                                | "boot"
                                | "efi"
                                | "windowsapps"
                                | "perflogs"
                                | "msocache"
                                | "target"
                                | ".cargo-lock"
                                | "ntuser.dat"
                        )
                })
                || entry.extension().is_some_and(|e| {
                    matches!(
                        e.to_string_lossy().to_ascii_lowercase().as_str(),
                        "vhdx" | "vhd" | "sys" | "vmdk" | "vdi" | "qcow2" | "avhdx"
                    )
                })
                || entry
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("Users"))
                || entry.to_str().is_none()
            {
                return Err(format!(
                    "包含受保护、链接或虚拟磁盘项目，无法移除：{}",
                    entry.display()
                ));
            }
            if entry == path {
                let actual = fs::canonicalize(&entry).map_err(io_reason)?;
                if !actual
                    .as_os_str()
                    .eq_ignore_ascii_case(std::ffi::OsStr::new(&format!(
                        r"\\?\{}",
                        entry.display()
                    )))
                {
                    return Err("路径已重定向，请重新扫描".into());
                }
            }
            let file = fs::OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES)
                .share_mode(if meta.is_dir() {
                    FILE_SHARE_READ | FILE_SHARE_WRITE
                } else {
                    0
                })
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                .open(&entry)
                .map_err(io_reason)?;
            let meta = file.metadata().map_err(io_reason)?;
            if !plain(&meta) {
                return Err("项目已变化".into());
            }
            let id = identity(&file).ok_or("包含硬链接或文件标识不可用")?;
            if meta.is_dir() {
                for child in fs::read_dir(&entry).map_err(io_reason)? {
                    pending.push(child.map_err(io_reason)?.path());
                }
            } else if meta.is_file() {
                result.bytes += meta.len();
                result.files += 1;
            } else {
                return Err("不支持此文件类型".into());
            }
            result.entries.insert(
                entry,
                (
                    id,
                    meta.modified().map_err(io_reason)?,
                    meta.len(),
                    meta.is_dir(),
                ),
            );
        }
        if result.bytes != expected {
            return Err("内容与扫描结果不符，请重新扫描".into());
        }
        Ok(result)
    }
}
