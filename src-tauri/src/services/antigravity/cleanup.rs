//! Older AGY versions stored temporary homes under each profile. New sessions
//! use LOCALAPPDATA. Only enqueue exact, already-observed temporary homes.
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

static UNRESOLVED: AtomicUsize = AtomicUsize::new(0);

pub(super) fn unresolved() -> bool {
    UNRESOLVED.load(Ordering::Acquire) != 0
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

fn remove(path: &Path) -> io::Result<()> {
    if !directory(path)? {
        return Ok(());
    }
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
    UNRESOLVED.fetch_add(1, Ordering::AcqRel);
    if let Err(e) = std::thread::Builder::new()
        .name("agy-cleanup".into())
        .spawn(move || {
            let mut original = Some(first);
            let outcome = retry(
                || match original.take() {
                    Some(e) => Err(e),
                    None => remove(&path),
                },
                &[150, 600, 1800],
            );
            match outcome {
                Ok(()) => {
                    UNRESOLVED.fetch_sub(1, Ordering::AcqRel);
                }
                Err(e) => eprintln!("AGY 临时目录仍未清理，启动时将重试：{e}"),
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
        UNRESOLVED.fetch_add(1, Ordering::AcqRel);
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
