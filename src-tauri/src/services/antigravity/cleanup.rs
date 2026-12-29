//! Older AGY versions stored temporary homes under each profile. New sessions
//! use LOCALAPPDATA. Only enqueue exact, already-observed temporary homes.
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

// Retain exact failed homes so that a later switch or refresh can retry
// without walking a profile that may now contain an active login.
static PENDING: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

pub(super) fn unresolved() -> bool {
    !PENDING.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

fn finish(path: &Path) {
    PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(path);
}

pub(super) fn retry_pending() {
    let paths = PENDING.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for path in paths {
        if remove(&path).is_ok() {
            finish(&path);
        }
    }
}

fn directory(path: &Path) -> io::Result<bool> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Ok(false);
        }
    }
    Ok(metadata.is_dir() && !metadata.is_symlink())
}

// Windows may deny directory listing on its Content.IE5 compatibility
// junction. Unlink only the junction, never enumerate its target or change ACLs.
#[cfg(windows)]
fn unlink_cache_alias(home: &Path) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    let mut parent = home.to_owned();
    for part in ["AppData", "Local", "Microsoft", "Windows", "INetCache"] {
        parent.push(part);
        if !directory(&parent)? {
            return Ok(());
        }
    }
    let alias = parent.join("Content.IE5");
    if let Ok(meta) = fs::symlink_metadata(&alias) {
        if meta.file_attributes() & 0x400 != 0 && meta.file_attributes() & 0x10 != 0 {
            fs::remove_dir(alias)?;
        }
    }
    Ok(())
}

fn remove(path: &Path) -> io::Result<()> {
    if !directory(path)? {
        return Ok(());
    }
    #[cfg(windows)]
    unlink_cache_alias(path)?;
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn retry(mut attempt: impl FnMut() -> io::Result<()>, delays: &[u64]) -> io::Result<()> {
    let mut result = attempt();
    for &ms in delays {
        match &result {
            Err(e)
                if e.kind() == io::ErrorKind::PermissionDenied
                    || matches!(e.raw_os_error(), Some(32 | 33 | 145)) => {}
            _ => break,
        }
        std::thread::sleep(Duration::from_millis(ms));
        result = attempt();
    }
    result
}

pub(super) fn dispose(path: PathBuf) {
    let Err(first) = remove(&path) else { return };
    // A just-exited CLI or scanner can hold a handle briefly. Never wait for
    // that handle on the UI thread, change ACLs, or rescan for new sessions.
    if !PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(path.clone())
    {
        return;
    }
    if let Err(e) = std::thread::Builder::new()
        .name("agy-cleanup".into())
        .spawn(move || {
            let mut original = Some(first);
            let outcome = retry(
                || match original.take() {
                    Some(e) => Err(e),
                    None if PENDING
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .contains(&path) =>
                    {
                        remove(&path)
                    }
                    None => Ok(()),
                },
                &[150, 600, 1800, 5000, 15000],
            );
            match outcome {
                Ok(()) => {
                    finish(&path);
                }
                Err(e) => eprintln!("AGY 临时目录仍未清理，切换或刷新时将重试：{e}"),
            }
        })
    {
        eprintln!("AGY 临时目录清理无法安排重试：{e}");
    }
}

// Keep walking after an inaccessible entry. Propagate the first failure to
// explicit profile deletion, which must retain its profile on any error.
fn visit(root: &Path, mut action: impl FnMut(PathBuf) -> io::Result<()>) -> io::Result<()> {
    if !directory(root)? {
        return Ok(());
    }
    let entries = match fs::read_dir(root) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    let mut failure = None;
    for entry in entries {
        if let Err(e) = entry.and_then(|entry| action(entry.path())) {
            failure.get_or_insert(e);
        }
    }
    failure.map_or(Ok(()), Err)
}

pub(super) fn children(root: &Path, prefix: &str, strict: bool) -> io::Result<()> {
    visit(root, |path| {
        let valid = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix(prefix))
            .is_some_and(|id| id.len() == 36 && uuid::Uuid::parse_str(id).is_ok());
        if !valid {
            return Ok(());
        }
        if strict {
            retry(|| remove(&path), &[80, 200])
        } else {
            dispose(path);
            Ok(())
        }
    })
}

static SCAN_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn scan_failed() -> bool {
    SCAN_FAILED.load(std::sync::atomic::Ordering::Acquire)
}

pub(super) fn startup(profiles: &Path, base: Option<PathBuf>) {
    let legacy = visit(profiles, |profile| {
        if !directory(&profile)? {
            return Ok(());
        }
        let first = children(&profile, ".agy-", false);
        first.and(children(&profile.join("agy-quota"), "", false))
    });
    let local = base.map_or(Ok(()), |base| visit(&base, |p| children(&p, "", false)));
    if let Err(e) = legacy.and(local) {
        // An unreadable root is not a known temporary home. Never queue
        // the profile itself for deletion or retry a broad scan at runtime.
        SCAN_FAILED.store(true, std::sync::atomic::Ordering::Release);
        eprintln!("AGY 临时目录检查未完成：{e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_denied_and_sharing_errors_only() {
        let mut calls = 0;
        retry(
            || {
                calls += 1;
                match calls {
                    1 => Err(io::ErrorKind::PermissionDenied.into()),
                    2 => Err(io::Error::from_raw_os_error(32)),
                    _ => Ok(()),
                }
            },
            &[0, 0],
        )
        .unwrap();
        assert_eq!(calls, 3);
        let mut failures = 0;
        assert!(retry(
            || {
                failures += 1;
                Err(io::ErrorKind::PermissionDenied.into())
            },
            &[0, 0]
        )
        .is_err());
        assert_eq!(failures, 3);
        let mut other = 0;
        assert!(retry(
            || {
                other += 1;
                Err(io::ErrorKind::InvalidInput.into())
            },
            &[0, 0]
        )
        .is_err());
        assert_eq!(other, 1);
    }
    #[test]
    fn retry_removes_only_pending_homes_even_after_background_retries_end() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let stale = root.join(uuid::Uuid::new_v4().to_string());
        let live = root.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&stale).unwrap();
        fs::create_dir(&live).unwrap();
        PENDING.lock().unwrap().insert(stale.clone());
        retry_pending();
        assert!(!stale.exists() && live.is_dir());
        assert!(!PENDING.lock().unwrap().contains(&stale));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_known_temporary_homes() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&root).unwrap();
        let profile = root.join("profiles/default");
        let name = uuid::Uuid::new_v4().to_string();
        let legacy = profile.join(format!(".agy-{name}"));
        let local = root.join("local/default").join(&name);
        let fallback = profile.join("agy-quota").join(&name);
        let keep = profile.join(".agy-work");
        for path in [&legacy, &local, &fallback, &keep] {
            fs::create_dir_all(path).unwrap();
        }
        fs::write(keep.join("keep"), "fixture").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            &keep,
            profile.join(format!(".agy-{}", uuid::Uuid::new_v4())),
        )
        .unwrap();
        startup(&root.join("profiles"), Some(root.join("local")));
        assert!(!legacy.exists() && !local.exists() && !fallback.exists());
        assert!(keep.join("keep").is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn cache_alias_is_unlinked_without_touching_target() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let home = root.join("home");
        let cache = home.join("AppData/Local/Microsoft/Windows/INetCache");
        let keep = root.join("keep");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir(&keep).unwrap();
        fs::write(keep.join("marker"), "fixture").unwrap();
        let alias = cache.join("Content.IE5");
        assert!(std::process::Command::new("cmd.exe")
            .current_dir(&root)
            .args([
                "/d",
                "/c",
                "mklink",
                "/J",
                r"home\AppData\Local\Microsoft\Windows\INetCache\Content.IE5",
                "keep"
            ])
            .output()
            .unwrap()
            .status
            .success());
        unlink_cache_alias(&home).unwrap();
        assert!(fs::symlink_metadata(&alias).is_err());
        assert!(keep.join("marker").is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn temporary_lock_releases_without_a_restart() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&root).unwrap();
        let path = root.join("fixture");
        let held = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        dispose(root.clone());
        assert!(path.exists());
        drop(held);
        for _ in 0..80 {
            if !root.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("temporary home was not retried");
    }
}
