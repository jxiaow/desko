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
    let (_, items, _) = scan(root, root, &[rule], |_| Ok(())).unwrap();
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
    let preview = || scan(root, root, &[], |_| Ok(())).unwrap().1;
    assert!(preview().is_empty());
    fs::write(root.join("target/release/.cargo-lock"), "").unwrap();
    let items = preview();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].path, file);
    #[cfg(windows)]
    {
        let lock = fs::File::open(root.join("target/release/.cargo-lock")).unwrap();
        assert!(disk_core::windows::remove(&items[0]).is_none());
        drop(lock);
        assert!(disk_core::windows::remove(&items[0]).is_some());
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
