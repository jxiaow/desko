use super::*;
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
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
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
        || info.nNumberOfLinks != 1
    {
        return None;
    }
    Some([
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ])
}

pub(super) fn preview_identity(path: &Path) -> Option<[u32; 3]> {
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    identity(&file)
}

// Match the opened object against its original absolute path, including all parents.
// Delete via the checked handle so a later path swap cannot redirect deletion.
pub fn remove(item: &Candidate) -> Option<()> {
    let path = &item.path;
    if let Some(rule) = &item.rule {
        if !rule.matches(path, item.bytes, item.modified) {
            return None;
        }
    } else if eligible(
        path,
        &std::env::temp_dir(),
        std::env::var_os("LOCALAPPDATA").as_deref().map(Path::new),
        item.modified,
    )? != item.kind
    {
        return None;
    }
    let _guard = if let Some(profile) = cargo_profile(path).or_else(|| dependency_profile(path)) {
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(profile.join(".cargo-lock"))
            .ok()?;
        if !plain(&lock.metadata().ok()?) {
            return None;
        }
        Some(lock)
    } else {
        None
    };
    let file = fs::OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !plain(&meta)
        || !meta.is_file()
        || meta.len() != item.bytes
        || meta.modified().ok()? != item.modified
    {
        return None;
    }
    let mut expected: Vec<u16> = "\\\\?\\".encode_utf16().collect();
    expected.extend(path.as_os_str().encode_wide());
    let mut actual = vec![0; expected.len() + 1];
    let handle = file.as_raw_handle();
    let n =
        unsafe { GetFinalPathNameByHandleW(handle, actual.as_mut_ptr(), actual.len() as u32, 0) };
    if n as usize != expected.len() || actual[..expected.len()] != expected {
        return None;
    }
    if identity(&file)? != item.identity {
        return None;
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
            scan(&root, &root, &[], |_| Ok(()))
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
