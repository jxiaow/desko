//! Standalone integration checks. Never traverse an existing user directory.
use disk_core::{rules::Rule, scan};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("DiskPilot-{}-{nonce}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove disposable fixture");
    }
}

fn old(path: &Path) {
    let file = fs::File::create_new(path).unwrap();
    file.set_len(42).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(40 * 86400))
        .unwrap();
}

#[test]
fn scan_tree_cancel_and_compare() {
    let fixture = Fixture::new();
    let root = &fixture.0;
    let dev = root.join("开发 项目/MoxuBuild/target/debug/incremental");
    fs::create_dir_all(&dev).unwrap();
    for i in 0..100 {
        let dir = dev.join(format!("module-{i}"));
        fs::create_dir(&dir).unwrap();
        for j in 0..100 {
            fs::write(dir.join(format!("{j}.o")), b"fixture!").unwrap();
        }
    }
    let mut calls = 0;
    assert!(scan(root, root, &[], |n| {
        calls += 1;
        if n >= 2048 {
            Err("cancel".into())
        } else {
            Ok(())
        }
    })
    .is_err());
    assert!(calls >= 2);
    let start = Instant::now();
    let (before, items, tree) = scan(root, root, &[], |_| Ok(())).unwrap();
    let duration = start.elapsed();
    assert_eq!(tree.branch(0).unwrap().count, 10000);
    assert_eq!(tree.branch(0).unwrap().total, 80000);
    assert!(items.is_empty());
    assert_eq!(before.skipped, 0);
    let mut id = 0;
    for name in ["开发 项目", "MoxuBuild", "target", "debug", "incremental"] {
        let branch = tree.branch(id).unwrap();
        assert_eq!(branch.children[0].name, name);
        id = branch.children[0].id;
    }
    assert_eq!(tree.branch(id).unwrap().children.len(), 100);
    fs::write(dev.join("new.o"), [1u8; 4096]).unwrap();
    let (after, _, _) = scan(root, root, &[], |_| Ok(())).unwrap();
    assert_eq!(
        after.caches.values().sum::<u64>() - before.caches.values().sum::<u64>(),
        4096
    );
    println!("10,000 files, 105 folders, scan only: {duration:?}");
}

#[test]
fn restricted_rule_and_changed_files() {
    let fixture = Fixture::new();
    let root = &fixture.0;
    let logs = root.join("应用日志");
    fs::create_dir_all(logs.join(".git")).unwrap();
    let keep = logs.join("keep.log");
    let selected = logs.join("selected.LOG");
    let changed = logs.join("changed.log");
    for path in [
        &keep,
        &selected,
        &changed,
        &logs.join(".git/history.log"),
        &logs.join("important.zip"),
        &root.join("outside.log"),
    ] {
        old(path)
    }
    fs::write(logs.join("recent.log"), "recent").unwrap();
    let rule = Rule {
        name: "logs".into(),
        folder: logs.clone(),
        extension: "log".into(),
        days: 30,
        mib: 0,
        recursive: true,
        enabled: true,
    };
    let (_, items, _) = scan(root, &root.join("Temp"), &[rule], |_| Ok(())).unwrap();
    assert_eq!(items.len(), 3);
    for path in [&keep, &selected, &changed] {
        assert!(items.iter().any(|item| item.path == *path))
    }
    fs::write(&changed, "changed").unwrap();
    #[cfg(windows)]
    {
        use disk_core::windows::remove;
        let candidate = |path: &Path| items.iter().find(|item| item.path == path).unwrap();
        assert!(remove(candidate(&changed)).is_none());
        assert!(remove(candidate(&selected)).is_some());
        assert!(!selected.exists());
    }
    assert!(keep.exists() && changed.exists() && logs.join(".git/history.log").exists());
    assert!(
        logs.join("important.zip").exists()
            && root.join("outside.log").exists()
            && logs.join("recent.log").exists()
    );
}

#[test]
fn dependency_intermediates_require_cargo_layout_hash_and_age() {
    let fixture = Fixture::new();
    let root = &fixture.0;
    let deps = root.join("target/release/deps");
    fs::create_dir_all(&deps).unwrap();
    fs::write(root.join("Cargo.toml"), "").unwrap();
    let file = deps.join("libdemo-123456789abcdef0.rlib");
    old(&file);
    old(&deps.join("libdemo-123456789abcdef0.dll"));
    old(&deps.join("libunhashed.rlib"));
    fs::write(deps.join("libfresh-123456789abcdef0.rmeta"), "new").unwrap();
    let preview = || scan(root, &root.join("Temp"), &[], |_| Ok(())).unwrap().1;
    assert!(preview().is_empty());
    fs::write(root.join("target/release/.cargo-lock"), "").unwrap();
    let items = preview();
    assert_eq!(items.len(), 2);
    assert!(items.iter().any(|item| item.kind == "Rust 近期构建文件"));
    let original = items.iter().find(|item| item.path == file).unwrap();
    assert_eq!(original.kind, "Rust 依赖中间文件");
    #[cfg(windows)]
    {
        let lock = fs::File::open(root.join("target/release/.cargo-lock")).unwrap();
        assert!(disk_core::windows::remove(original).is_none());
        drop(lock);
        assert!(disk_core::windows::remove(original).is_some());
        assert!(deps.join("libdemo-123456789abcdef0.dll").exists());
    }
}

#[cfg(windows)]
#[test]
fn offline_probe_rechecks_occupied_image_without_scanning() {
    use disk_core::windows::wsl::Image;
    let fixture = Fixture::new();
    let path = fixture.0.join("ext4.vhdx");
    assert!(Image::preview(&path).is_err());
    // Test only the offline file check, never invoke VHD operations on the fixture.
    let held = fs::File::create(&path).unwrap();
    assert!(Image::preview(&path).is_err());
    drop(held);
    if let Err(error) = Image::preview(&path) {
        panic!("idle probe failed: {error}");
    }
    fs::hard_link(&path, fixture.0.join("second.vhdx")).unwrap();
    assert!(Image::preview(&path).is_err());
}

#[test]
fn detached_cargo_cache_needs_build_markers() {
    let f = Fixture::new();
    let profile = f.0.join("MoxuBuild/target/debug");
    let deps = profile.join("deps");
    fs::create_dir_all(&deps).unwrap();
    fs::write(profile.join(".cargo-lock"), "").unwrap();
    for name in [
        "libcore-0123456789abcdef.rlib",
        "libcore-0123456789abcdef.dll",
        "run.exe",
        "private.pdb",
    ] {
        fs::write(deps.join(name), "data").unwrap();
    }
    let preview = || scan(&f.0, &f.0.join("Temp"), &[], |_| Ok(())).unwrap().1;
    assert!(preview().is_empty());
    fs::create_dir(profile.join(".fingerprint")).unwrap();
    fs::create_dir(profile.join("build")).unwrap();
    let items = preview();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, "Rust 近期构建文件");
}

#[cfg(windows)]
#[test]
fn recycle_rejects_virtual_disks_and_changed_directories() {
    use disk_core::windows::RecycleItem;
    let f = Fixture::new();
    let dir = f.0.join("folder");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("test.txt");
    fs::write(&path, "123").unwrap();
    let inspect = || RecycleItem::inspect(&dir, true, 3, || Ok(()));
    let first = inspect().unwrap();
    fs::rename(&path, dir.join("new.txt")).unwrap();
    assert!(first != inspect().unwrap());
    fs::rename(dir.join("new.txt"), dir.join("ext4.vhdx")).unwrap();
    assert!(inspect().is_err());
}

#[test]
fn custom_cargo_root_and_partial_cleanup_need_strong_markers() {
    let f = Fixture::new();
    let target = f.0.join("target/service");
    let profile = target.join("release");
    let deps = profile.join("deps");
    let session =
        profile.join("incremental/demo-123/s-hp9c07p3wq-10j0j3j-5sgnovnhiw4w8qsh9c57990a6");
    for folder in [
        &session,
        &deps,
        &profile.join("build"),
        &profile.join(".fingerprint"),
    ] {
        fs::create_dir_all(folder).unwrap();
    }
    for file in [profile.join(".cargo-lock"), target.join(".rustc_info.json")] {
        fs::write(file, "").unwrap();
    }
    old(&deps.join("libdemo-123456789abcdef0.rlib"));
    let object = session.join("divvdu9zlntptf1e0i58rn18e.o");
    old(&object);
    old(&session.join("metadata.rmeta"));
    old(&session.join("not-a-compiler-object.obj"));
    old(&session.join("keep.rmeta"));
    let preview = || scan(&f.0, &f.0.join("temp"), &[], |_| Ok(())).unwrap();
    assert!(preview().1.is_empty());
    fs::write(target.join("CACHEDIR.TAG"), "").unwrap();
    assert_eq!(preview().1.len(), 1);
    let lock = session.with_file_name("s-hp9c07p3wq-10j0j3j.lock");
    fs::write(&lock, "").unwrap();
    let working = session.with_file_name("s-hp9c07p3wq-10j0j3j-working");
    fs::create_dir(&working).unwrap();
    old(&working.join("metadata.rmeta"));
    let (snap, items, _) = preview();
    assert_eq!(snap.caches.len(), 2);
    assert_eq!(items.len(), 3);
    assert_eq!(
        items
            .iter()
            .filter(|it| it.kind == "Rust 增量构建产物")
            .count(),
        2
    );
    let candidate = items.iter().find(|it| it.path == object).unwrap();
    fs::remove_file(lock).unwrap();
    assert_eq!(preview().1.len(), 1);
    #[cfg(windows)]
    assert!(disk_core::windows::remove(candidate).is_none());
    assert!(candidate.path.exists());
}

#[test]
fn recent_incremental_is_opt_in_and_only_generated_objects_match() {
    let f = Fixture::new();
    let profile = f.0.join("MoxuBuild/target/debug");
    let session = profile.join("incremental/moxu-123/s-a-b");
    fs::create_dir_all(&session).unwrap();
    fs::create_dir(profile.join(".fingerprint")).unwrap();
    fs::create_dir(profile.join("build")).unwrap();
    fs::write(profile.join(".cargo-lock"), "").unwrap();
    for file in [
        "dep-graph.bin",
        "abcdef1234567890abcdef.o",
        "private.o",
        "my.exe",
        "notes.md",
    ] {
        fs::write(session.join(file), "data").unwrap();
    }
    let items = scan(&f.0, &f.0.join("Temp"), &[], |_| Ok(())).unwrap().1;
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|x| x.kind == "Rust 近期增量缓存"));
}

#[test]
fn expired_log_in_temp_uses_one_builtin_rule() {
    let f = Fixture::new();
    let path = f.0.join("old.log");
    let file = fs::File::create(&path).unwrap();
    file.set_len(100).unwrap();
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(9 * 86400))
        .unwrap();
    drop(file);
    fs::write(f.0.join("new.log"), "keep").unwrap();
    let rule = disk_core::rules::Rule {
        name: "log".into(),
        folder: f.0.clone(),
        extension: "log".into(),
        mib: 0,
        days: 7,
        recursive: true,
        enabled: true,
    };
    let items = scan(&f.0, &f.0, &[rule], |_| Ok(())).unwrap().1;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, "临时诊断文件");
}

#[test]
fn msvc_debug_symbols_require_dep_info_and_cargo_layout() {
    let f = Fixture::new();
    let deps = f.0.join("target/debug/deps");
    fs::create_dir_all(&deps).unwrap();
    fs::write(f.0.join("Cargo.toml"), "").unwrap();
    fs::write(deps.parent().unwrap().join(".cargo-lock"), "").unwrap();
    for name in [
        "demo_core_0123456789abcdef.pdb",
        "private_0123456789abcdef.pdb",
        "demo_core_0123456789abcdef.exe",
        "demo_core-0123456789abcdef.d",
        "demo_core.pdb",
    ] {
        fs::write(deps.join(name), "test").unwrap();
    }
    let items = scan(&f.0, &f.0.join("Temp"), &[], |_| Ok(())).unwrap().1;
    assert_eq!(items.len(), 2);
    assert!(items
        .iter()
        .any(|item| item.path.ends_with("demo_core_0123456789abcdef.pdb")));
}

#[test]
fn batch_removes_generated_objects_before_their_validation_marker() {
    let f = Fixture::new();
    let session = f.0.join("target/debug/incremental/demo/s-final");
    fs::create_dir_all(&session).unwrap();
    fs::write(f.0.join("Cargo.toml"), "").unwrap();
    fs::write(f.0.join("target/debug/.cargo-lock"), "").unwrap();
    for file in [
        "dep-graph.bin",
        "abcdef0123456789.obj",
        "abcdef0123456789.o",
    ] {
        fs::write(session.join(file), "data").unwrap();
    }
    let mut items = scan(&f.0, &f.0.join("Temp"), &[], |_| Ok(())).unwrap().1;
    items.sort_by_key(|item| item.is_build_marker());
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].required_marker().as_ref(), Some(&items[2].path));
    #[cfg(windows)]
    for item in items {
        disk_core::windows::remove_checked(&item).unwrap();
    }
}

#[cfg(windows)]
#[test]
fn manual_delete_checks_files_and_never_recurses_into_new_content() {
    use disk_core::windows::{direct_files, RecycleItem};
    let f = Fixture::new();
    let folder = f.0.join("personal");
    fs::create_dir_all(folder.join("nested")).unwrap();
    let file = folder.join("small.txt");
    fs::write(&file, "abc").unwrap();
    fs::write(folder.join("nested/other.txt"), "def").unwrap();
    let rows = direct_files(&folder, || Ok(())).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, file);
    let plan = RecycleItem::inspect(&folder, true, 6, || Ok(())).unwrap();
    assert!(plan.delete_confirmed(|| Err("cancel".into())).is_err());
    let new = folder.join("unseen.txt");
    fs::write(&new, "keep").unwrap();
    assert!(plan.delete_confirmed(|| Ok(())).is_err());
    assert!(new.exists());
    let changed = RecycleItem::inspect(&new, false, 4, || Ok(())).unwrap();
    fs::write(&new, "changed").unwrap();
    assert!(changed.delete_confirmed(|| Ok(())).is_err());
    assert!(new.exists());
    let plan = RecycleItem::inspect(&folder, true, 13, || Ok(())).unwrap();
    plan.delete_confirmed(|| Ok(())).unwrap();
    assert!(!folder.exists());
}
