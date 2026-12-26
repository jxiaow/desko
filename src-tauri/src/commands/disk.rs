//! Native main window only. No command accepts a deletion path from the UI.
use serde::Deserialize;
use serde_json::Value;
use tauri::WebviewWindow;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    Folder(usize),
    File([usize; 2]),
    Large(usize),
    Cache(String),
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Request {
    Drives,
    Reveal {
        token: String,
        target: Target,
    },
    Files {
        token: String,
        id: usize,
    },
    PrepareRecycle {
        token: String,
        targets: Vec<Target>,
        #[serde(default)]
        classified: bool,
        #[serde(default)]
        permanent: bool,
    },
    Recycle {
        token: String,
        ticket: String,
        #[serde(default)]
        permanent: bool,
    },
    Branch {
        token: String,
        id: usize,
    },
    Rules,
    SaveRules {
        rules: Vec<disk_core::rules::Rule>,
    },
    History {
        drive: String,
    },
    Scan {
        drive: String,
        #[serde(default, rename = "startStopped")]
        start_stopped: bool,
    },
    CleanGuest {
        token: String,
        distro: String,
        scopes: Vec<String>,
    },
    CompactGuest {
        token: String,
        distro: String,
    },
    Cancel,
    Progress,
    CleanupProgress {
        token: String,
    },
    Clean {
        token: String,
        indices: Vec<usize>,
    },
    Wsl {
        distro: Option<String>,
    },
    LinuxCache {
        distro: String,
    },
    CleanLinux {
        token: String,
    },
    Distros,
    ProbeWsl,
    Compact {
        token: String,
        distro: String,
        #[serde(default)]
        trim: bool,
    },
    Monitor {
        setting: Option<(String, u32)>,
    },
}

#[tauri::command]
pub async fn disk_action(window: WebviewWindow, request: Request) -> Result<Value, String> {
    if window.label() != "main" {
        return Err("仅限主窗口".into());
    }
    #[cfg(not(windows))]
    {
        let _ = request;
        Err("仅支持 Windows 桌面版".into())
    }
    #[cfg(windows)]
    tauri::async_runtime::spawn_blocking(move || native::run(window, request))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(windows)]
pub(crate) use native::{invalidate, spawn_locked_monitor};

#[cfg(windows)]
mod native {
    use super::*;
    use crate::AppState;
    use disk_core::{
        rules::{self, Rule},
        tree::Tree,
        windows, Candidate, Snapshot,
    };
    use rusqlite::Connection;
    use serde_json::json;
    use std::collections::{BTreeMap, BTreeSet};
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        sync::{
            atomic::{AtomicU64, Ordering},
            Mutex,
        },
        time::{Duration, Instant},
    };
    use tauri::Manager;
    use tauri_plugin_notification::NotificationExt;
    use windows::wsl::{distributions, Image};

    static WARNED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

    fn check_enabled(state: &AppState) -> Result<(), String> {
        let db = state.db.lock().map_err(|_| "读取设置失败")?;
        if db.get_meta("disk_enabled").ok().flatten().as_deref() != Some("true") {
            return Err("磁盘空间模块已关闭".into());
        }
        Ok(())
    }

    fn needs_locked_monitor(state: &AppState) -> bool {
        state.master_key.lock().is_ok_and(|key| key.is_none())
            && state.lock_epoch.load(Ordering::Acquire) > 0
            && check_enabled(state).is_ok()
    }

    // 锁屏后前端清除盘符和阈值。后台只检查容量、发通知，不开放 disk_action。
    pub(crate) fn spawn_locked_monitor(app: tauri::AppHandle) {
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(300));
            let state = app.state::<AppState>();
            if needs_locked_monitor(&state) {
                if let Err(error) = monitor(&app, None, || check_enabled(&state)) {
                    eprintln!("磁盘空间提醒检查失败：{error}");
                }
            }
        });
    }

    #[cfg(test)]
    #[test]
    fn only_an_enabled_monitor_takes_over_after_lock() {
        let state = crate::test_state();
        state.db.lock().unwrap().set_meta("disk_enabled", "true").unwrap();
        assert!(!needs_locked_monitor(&state));
        *state.master_key.lock().unwrap() = Some(vec![1; 32]);
        crate::commands::auth::clear_keys(&state).unwrap();
        assert!(needs_locked_monitor(&state));
        state.db.lock().unwrap().set_meta("disk_enabled", "false").unwrap();
        assert!(!needs_locked_monitor(&state));
        state.db.lock().unwrap().set_meta("disk_enabled", "true").unwrap();
        *state.master_key.lock().unwrap() = Some(vec![1; 32]);
        assert!(!needs_locked_monitor(&state));
    }

    fn monitor(
        app: &tauri::AppHandle,
        setting: Option<(String, u32)>,
        check: impl Fn() -> Result<(), String>,
    ) -> Result<Value, String> {
        let mut warned = WARNED.lock().map_err(|_| "无法读取提醒状态")?;
        let db = Connection::open(crate::paths::profile_root().join("disk-history.sqlite"))
            .map_err(|e| e.to_string())?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS alerts(drive TEXT PRIMARY KEY, gib INTEGER NOT NULL)",
        )
        .map_err(|e| e.to_string())?;
        if let Some((drive, gib)) = setting {
            if gib > 65536 || !windows::drives().contains_key(&drive) {
                return Err("无效磁盘或提醒阈值".into());
            }
            if gib == 0 {
                db.execute("DELETE FROM alerts WHERE drive=?", [&drive])
            } else {
                db.execute("INSERT OR REPLACE INTO alerts VALUES(?,?)", (&drive, gib))
            }
            .map_err(|e| e.to_string())?;
            warned.remove(&drive);
        }
        let mut stmt = db
            .prepare("SELECT drive,gib FROM alerts")
            .map_err(|e| e.to_string())?;
        let limits = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<BTreeMap<_, _>, _>>()
            .map_err(|e| e.to_string())?;
        let mut low = Vec::new();
        let mut error = None;
        if !limits.is_empty() {
            let drives = windows::drives();
            for (drive, &limit) in &limits {
                let Some(&(_, free)) = drives.get(drive) else {
                    continue;
                };
                if free >= u64::from(limit) << 30 {
                    warned.remove(drive);
                    continue;
                }
                low.push(drive);
                if !warned.contains(drive) {
                    check()?;
                    match app
                        .notification()
                        .builder()
                        .title("Desko 磁盘空间不足")
                        .body(format!(
                            "{drive} 剩余 {:.1} GiB，低于 {limit} GiB",
                            free as f64 / 1073741824.0
                        ))
                        .show()
                    {
                        Ok(()) => {
                            warned.insert(drive.clone());
                        }
                        Err(e) => error = Some(e.to_string()),
                    }
                }
            }
        }
        Ok(json!({"limits":limits,"low":low,"error":error}))
    }

    struct Preview {
        guests: BTreeMap<String, GuestPlan>,
        generation: u64,
        token: String,
        epoch: u64,
        items: Vec<Candidate>,
        tree: Tree,
        drive: std::path::PathBuf,
        caches: BTreeMap<String, u64>,
        files: BTreeMap<usize, Vec<(std::path::PathBuf, u64, bool)>>,
        pending: Option<(String, bool, Vec<(windows::RecycleItem, bool)>)>,
    }
    impl Preview {
        fn resolve(&self, target: Target) -> Option<(std::path::PathBuf, bool, u64)> {
            match target {
                Target::Folder(id) => Some((
                    self.tree.folder(&self.drive, id)?,
                    true,
                    self.tree.branch(id)?.total,
                )),
                Target::File([id, index]) => {
                    let (path, size, _) = self.files.get(&id)?.get(index)?;
                    Some((path.clone(), false, *size))
                }
                Target::Large(index) => {
                    let (path, size) = self.tree.large.get(index)?;
                    if path.contains(char::REPLACEMENT_CHARACTER) {
                        return None;
                    }
                    Some((path.into(), false, *size))
                }
                Target::Cache(key) => {
                    let size = *self.caches.get(&key)?;
                    let (_, path) = key.split_once(" · ")?;
                    if path.contains(char::REPLACEMENT_CHARACTER) {
                        return None;
                    }
                    Some((path.into(), true, size))
                }
            }
        }
    }

    // Keep Explorer's native warnings, including the warning when the bin cannot fit the item.
    // Never retry a failed Shell operation with a filesystem delete.
    fn recycle(paths: Vec<std::path::PathBuf>) -> Result<(), String> {
        use ::windows::{
            core::HSTRING,
            Win32::{System::Com::*, UI::Shell::*},
        };
        std::thread::spawn(move || unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(|e| e.to_string())?;
            let result = (|| -> ::windows::core::Result<bool> {
                let operation: IFileOperation =
                    CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
                operation.SetOperationFlags(
                    FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_WANTNUKEWARNING,
                )?;
                for path in &paths {
                    let item: IShellItem =
                        SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
                    operation.DeleteItem(&item, None)?;
                }
                operation.PerformOperations()?;
                Ok(!operation.GetAnyOperationsAborted()?.as_bool())
            })();
            CoUninitialize();
            match result {
                Ok(true)
                    if paths
                        .iter()
                        .all(|path| matches!(path.try_exists(), Ok(false))) =>
                {
                    Ok(())
                }
                Ok(_) => Err("回收操作已取消或未完成，请检查文件状态".to_string()),
                Err(e) => Err(format!("Windows 回收操作失败：{e}")),
            }
        })
        .join()
        .map_err(|_| "无法调用 Windows 回收站".to_string())?
    }

    struct Offline {
        generation: u64,
        token: String,
        epoch: u64,
        images: BTreeMap<String, (Image, bool)>,
    }
    static OFFLINE: Mutex<Option<Offline>> = Mutex::new(None);
    static PREVIEW: Mutex<Option<Preview>> = Mutex::new(None);
    // PREVIEW stays locked for the entire deletion. Publish counters separately
    // so the UI can read them without competing for the deletion ticket.
    struct CleanupProgress {
        token: String,
        epoch: u64,
        generation: u64,
        index: usize,
        processed: usize,
        bytes: u64,
    }
    static CLEANUP: Mutex<Option<CleanupProgress>> = Mutex::new(None);
    #[derive(Default, serde::Serialize)]
    struct ScanStatus {
        count: u64,
        totals: BTreeMap<String, u64>,
        folders: usize,
        guest: Option<String>,
        step: Option<String>,
    }
    static SCAN: Mutex<Option<ScanStatus>> = Mutex::new(None);
    static GENERATION: AtomicU64 = AtomicU64::new(0);

    pub(crate) fn invalidate() {
        GENERATION.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut slot) = OFFLINE.try_lock() {
            *slot = None;
        }
        if let Ok(mut slot) = PREVIEW.try_lock() {
            *slot = None;
        }
    }

    fn cleanup_rules(update: Option<Vec<Rule>>) -> Result<Vec<Rule>, String> {
        let db = Connection::open(crate::paths::profile_root().join("disk-history.sqlite"))
            .map_err(|e| e.to_string())?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS cleanup_rules(id INTEGER PRIMARY KEY CHECK(id=1), data TEXT NOT NULL)").map_err(|e|e.to_string())?;
        if let Some(rules) = update {
            rules::validate(&rules)?;
            let drives = windows::drives();
            for r in rules.iter().filter(|r| r.enabled) {
                let fixed = drives.keys().any(|root| {
                    r.folder
                        .to_string_lossy()
                        .get(..3)
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(root))
                });
                if !fixed || !r.folder.is_dir() {
                    return Err(format!("{} 需要现有的本地固定磁盘目录", r.name));
                }
                let canonical = std::fs::canonicalize(&r.folder).map_err(|e| e.to_string())?;
                let expected = format!(r"\\?\{}", r.folder.display());
                if !canonical
                    .as_os_str()
                    .eq_ignore_ascii_case(std::ffi::OsStr::new(&expected))
                {
                    return Err(format!(
                        "{} 请选择目录的真实路径，不支持链接或重定向",
                        r.name
                    ));
                }
            }
            let data = serde_json::to_string(&rules).map_err(|e| e.to_string())?;
            db.execute("INSERT OR REPLACE INTO cleanup_rules VALUES(1,?)", [data])
                .map_err(|e| e.to_string())?;
            return Ok(rules);
        }
        use rusqlite::OptionalExtension;
        let data: Option<String> = db
            .query_row("SELECT data FROM cleanup_rules WHERE id=1", [], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|e| e.to_string())?;
        serde_json::from_str(data.as_deref().unwrap_or("[]")).map_err(|e| e.to_string())
    }

    fn history(drive: &str, save: Option<&Snapshot>) -> Result<Vec<Snapshot>, String> {
        let db = Connection::open(crate::paths::profile_root().join("disk-history.sqlite"))
            .map_err(|e| e.to_string())?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS snapshots(id INTEGER PRIMARY KEY, drive TEXT, data TEXT)",
        )
        .map_err(|e| e.to_string())?;
        if let Some(s) = save {
            let payload = serde_json::to_string(s).map_err(|e| e.to_string())?;
            db.execute(
                "INSERT INTO snapshots(drive,data) VALUES(?,?)",
                (drive, payload),
            )
            .map_err(|e| e.to_string())?;
            db.execute("DELETE FROM snapshots WHERE drive=?1 AND id NOT IN (SELECT id FROM snapshots WHERE drive=?1 ORDER BY id DESC LIMIT 90)",[drive]).map_err(|e|e.to_string())?;
        }
        let mut q = db
            .prepare("SELECT data FROM snapshots WHERE drive=? ORDER BY id DESC LIMIT 90")
            .map_err(|e| e.to_string())?;
        let rows = q
            .query_map([drive], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.map(|r| {
            serde_json::from_str(&r.map_err(|e| e.to_string())?).map_err(|e| e.to_string())
        })
        .collect()
    }

    type Digests = BTreeMap<String, String>;
    fn take_digests(report: &mut Value) -> Result<Digests, String> {
        let digests: Digests =
            serde_json::from_value(report["digests"].take()).map_err(|_| "WSL 校验失败")?;
        if digests.iter().any(|(label, hash)| {
            !matches!(label.as_str(), "/var/tmp" | "~/.cache")
                || hash.len() != 64
                || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        }) {
            return Err("WSL 校验失败".into());
        }
        Ok(digests)
    }

    struct LinuxPlan {
        distro: String,
        token: String,
        digests: Digests,
        epoch: u64,
        generation: u64,
    }
    static LINUX: Mutex<Option<LinuxPlan>> = Mutex::new(None);

    // Guest tickets live alongside the Windows directory index. Recycling or
    // cleaning rotates the token but preserves the pinned images for later steps.
    struct GuestPlan {
        image: Option<Image>,
        digests: Digests,
        row: Value,
    }

    impl GuestPlan {
        fn apply_cleanup(&mut self, result: &mut Value) -> Result<(), String> {
            let rows = self.row["report"]["rows"]
                .as_array_mut()
                .ok_or("Linux 清单已失效")?;
            let mut stale = 0;
            for update in result["rows"].as_array_mut().ok_or("Linux 清理结果异常")? {
                let label = update["label"]
                    .as_str()
                    .ok_or("Linux 清理范围无效")?
                    .to_owned();
                let row = rows
                    .iter_mut()
                    .find(|r| r["label"] == label)
                    .ok_or("Linux 清理范围已变化")?;
                self.digests.remove(&label);
                if update["stale"] == true {
                    stale += 1;
                    row["stale"] = json!(true);
                    continue;
                }
                row["count"] = update["count"].take();
                row["bytes"] = update["bytes"].take();
                row["skipped"] = update["skipped"].take();
                if let Some(hash) = update["digest"]
                    .take()
                    .as_str()
                    .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    self.digests.insert(label, hash.to_owned());
                }
            }
            result["stale"] = json!(stale);
            result["guest"] = self.row.clone();
            Ok(())
        }
    }

    fn guest_rows(plans: &BTreeMap<String, GuestPlan>) -> Vec<&Value> {
        plans.values().map(|g| &g.row).collect()
    }

    fn running_distros() -> Option<BTreeSet<String>> {
        let exe =
            std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/wsl.exe");
        let mut child = Command::new(exe)
            .args(["--list", "--running", "--quiet"])
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let start = Instant::now();
        while child.try_wait().ok()?.is_none() {
            if start.elapsed() > Duration::from_secs(8) {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let result = child.wait_with_output().ok()?;
        if !result.status.success() {
            return None;
        }
        let data = result.stdout;
        let names = if data.contains(&0) {
            String::from_utf16_lossy(
                &data
                    .chunks_exact(2)
                    .map(|s| u16::from_le_bytes([s[0], s[1]]))
                    .collect::<Vec<_>>(),
            )
        } else {
            String::from_utf8(data).ok()?
        };
        Some(
            names
                .trim_start_matches('\u{feff}')
                .lines()
                .map(|s| s.trim().to_owned())
                .collect(),
        )
    }

    fn scan_guests(
        drive: &str,
        start_stopped: bool,
        check: impl Fn() -> Result<(), String>,
    ) -> Result<BTreeMap<String, GuestPlan>, String> {
        let mut plans = BTreeMap::new();
        let mut registrations = distributions();
        registrations.retain(|_, path| {
            path.to_string_lossy()
                .get(..3)
                .is_some_and(|d| d.eq_ignore_ascii_case(drive))
        });
        if registrations.is_empty() {
            return Ok(plans);
        }
        let mut offline = OFFLINE.try_lock().map_err(|_| "WSL 任务进行中")?;
        *offline = None;
        for (name, path) in registrations {
            check()?;
            if let Some(status) = SCAN.lock().map_err(|_| "无法读取进度")?.as_mut() {
                status.guest = Some(name.clone());
            }
            let mut row =
                json!({"name":name,"path":path,"bytes":windows::allocated(&path),"canTrim":false});
            let mut digests = Digests::new();
            let mut image = match Image::registered_image(&path) {
                Ok(image) => Some(image),
                Err(e) => {
                    row["note"] = json!(e);
                    None
                }
            };
            if name.to_ascii_lowercase().starts_with("docker-desktop") {
                row["note"] = json!("Docker 管理的发行版，仅统计占用");
                image = None;
            } else if let Some(disk) = &image {
                row["canTrim"] = json!(true);
                let running = if start_stopped {
                    None
                } else {
                    running_distros().map(|names| names.contains(&name))
                };
                check()?;
                if !start_stopped && running != Some(true) {
                    row["note"] = json!(if running.is_none() {
                        "未确定运行状态，未启动检查"
                    } else {
                        "已停止，未启动检查"
                    });
                } else {
                    let report = disk
                        .refresh(&name)
                        .and_then(|_| linux_cache(&name, None, &check));
                    check()?;
                    match report {
                        Ok(mut report) => {
                            if let Ok(verified) = take_digests(&mut report) {
                                digests = verified;
                                row["report"] = report;
                            } else {
                                row["note"] = json!("无法验证 Linux 扫描结果");
                            }
                        }
                        Err(error) => row["note"] = json!(error),
                    }
                }
            }
            plans.insert(
                name,
                GuestPlan {
                    image,
                    digests,
                    row,
                },
            );
        }
        Ok(plans)
    }

    fn linux_cache(
        name: &str,
        expected: Option<&Digests>,
        check: impl Fn() -> Result<(), String>,
    ) -> Result<Value, String> {
        if !distributions().contains_key(name) {
            return Err("请选择已注册的 WSL 2 发行版".into());
        }
        let exe =
            std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("找不到 Windows 目录")?)
                .join("System32/wsl.exe");
        let mut cmd = Command::new(exe);
        cmd.args([
            "--distribution",
            name,
            "--exec",
            "/usr/bin/python3",
            "-I",
            "-S",
            "-c",
            include_str!("disk_wsl.py"),
        ]);
        if let Some(digests) = expected {
            if digests.is_empty() {
                return Err("没有可清理的 Linux 缓存".into());
            }
            for (label, hash) in digests {
                cmd.arg(format!("{hash}:{label}"));
            }
        }
        let mut child = cmd
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let start = Instant::now();
        while child.try_wait().map_err(|e| e.to_string())?.is_none() {
            if expected.is_none() {
                if let Err(error) = check() {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            }
            if start.elapsed() > Duration::from_secs(90) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("WSL 操作超时，请重新检查内部空间".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err("缓存已变化或无法检查，请确认发行版有 Python 3 后重新分析".into());
        }
        serde_json::from_slice(&output.stdout).map_err(|_| "WSL 返回的数据无效".into())
    }

    // Explicit user action only: querying df can start the default distribution.
    fn wsl(distro: Option<String>) -> Result<Value, String> {
        let exe =
            std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("找不到 Windows 目录")?)
                .join("System32/wsl.exe");
        let mut cmd = Command::new(exe);
        if let Some(name) = distro {
            if !distributions().contains_key(&name) {
                return Err("找不到所选 WSL 2 发行版".into());
            }
            cmd.args(["--distribution", &name]);
        }
        let mut child = cmd
            .args(["--exec", "/bin/df", "-Pk", "/"])
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let start = Instant::now();
        while child.try_wait().map_err(|e| e.to_string())?.is_none() {
            if start.elapsed() > Duration::from_secs(15) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("WSL 查询超时".into());
            }
            std::thread::sleep(Duration::from_millis(100))
        }
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err("无法读取发行版，请检查 WSL 和 df".into());
        }
        let (total, used, free) = disk_core::parse_df(&output.stdout).ok_or("WSL 输出格式异常")?;
        Ok(json!({"total":total,"used":used,"free":free}))
    }

    pub fn run(window: WebviewWindow, request: Request) -> Result<Value, String> {
        let state = window.state::<AppState>();
        let epoch = state.lock_epoch.load(Ordering::Acquire);
        let generation = GENERATION.load(Ordering::Acquire);
        let check = || -> Result<(), String> {
            let key = state.master_key.lock().map_err(|_| "应用已锁定")?;
            if key.is_none() || state.lock_epoch.load(Ordering::Acquire) != epoch {
                return Err("应用已锁定".into());
            }
            if generation != GENERATION.load(Ordering::Acquire) {
                return Err("扫描已取消".into());
            }
            check_enabled(&state)
        };
        check()?;

        let response = match request {
            Request::Rules => json!(cleanup_rules(None)?),
            Request::SaveRules { rules } => {
                let mut slot = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                let saved = cleanup_rules(Some(rules))?;
                *slot = None;
                json!(saved)
            }
            Request::Branch { token, id } => {
                let slot = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                let preview = slot
                    .as_ref()
                    .filter(|p| p.token == token && p.epoch == epoch && p.generation == generation)
                    .ok_or("目录索引已失效，请重新扫描")?;
                json!(preview.tree.branch(id).ok_or("找不到目录")?)
            }
            Request::CleanupProgress { token } => {
                let progress = CLEANUP.lock().map_err(|_| "无法读取清理进度")?;
                match progress.as_ref() {
                    Some(p)
                        if p.token == token && p.epoch == epoch && p.generation == generation =>
                    {
                        json!({"index":p.index,"processed":p.processed,"bytes":p.bytes})
                    }
                    _ => Value::Null,
                }
            }
            Request::Progress => json!(&*SCAN.lock().map_err(|_| "无法读取扫描进度")?),
            Request::Cancel => {
                GENERATION.fetch_add(1, Ordering::AcqRel);
                return Ok(Value::Null);
            }
            Request::Drives => json!(windows::drives()),
            Request::History { drive } => {
                let snapshots = history(&drive, None)?;
                let slot = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                if let Some(p) = slot.as_ref().filter(|p| {
                    p.drive == std::path::Path::new(&drive)
                        && p.epoch == epoch
                        && p.generation == generation
                }) {
                    json!({"history":snapshots,"token":p.token,"items":p.items,"root":p.tree.branch(0),
                        "large":p.tree.large,"caches":p.caches,"tempFolders":p.tree.temp_folders(),
                        "guests":guest_rows(&p.guests)})
                } else {
                    json!(snapshots)
                }
            }
            Request::LinuxCache { distro } => {
                let mut slot = OFFLINE.try_lock().map_err(|_| "虚拟磁盘任务进行中")?;
                *slot = None;
                let mut plan = LINUX.try_lock().map_err(|_| "WSL 检查中")?;
                *plan = None;
                let mut result = linux_cache(&distro, None, check)?;
                let digests = take_digests(&mut result)?;
                let token = uuid::Uuid::new_v4().to_string();
                result["token"] = json!(token);
                *plan = Some(LinuxPlan {
                    distro,
                    digests,
                    token,
                    epoch,
                    generation,
                });
                result
            }
            Request::CleanLinux { token } => {
                let mut slot = OFFLINE.try_lock().map_err(|_| "虚拟磁盘任务进行中")?;
                *slot = None;
                let plan = LINUX
                    .try_lock()
                    .map_err(|_| "WSL 检查中")?
                    .take()
                    .filter(|plan| {
                        plan.epoch == epoch && plan.generation == generation && plan.token == token
                    })
                    .ok_or("请重新分析 Linux 缓存")?;
                check()?;
                let mut result = linux_cache(&plan.distro, Some(&plan.digests), check)?;
                let stale = result["rows"]
                    .as_array()
                    .ok_or("Linux 清理结果异常")?
                    .iter()
                    .filter(|r| r["stale"] == true)
                    .count();
                result["stale"] = json!(stale);
                result["rows"] = Value::Null;
                result
            }
            Request::Wsl { distro } => {
                let mut slot = OFFLINE.try_lock().map_err(|_| "虚拟磁盘任务进行中")?;
                *slot = None;
                wsl(distro)?
            }
            Request::ProbeWsl => {
                // Resolve paths from the current user's registration, never from the renderer.
                let mut slot = OFFLINE.try_lock().map_err(|_| "虚拟磁盘任务进行中")?;
                *slot = None;
                let token = uuid::Uuid::new_v4().to_string();
                let mut images = BTreeMap::new();
                let mut rows = Vec::new();
                let drives = windows::drives();
                for (name, path) in distributions() {
                    check()?;
                    let fixed = drives.keys().any(|drive| {
                        path.to_string_lossy()
                            .get(..3)
                            .is_some_and(|root| root.eq_ignore_ascii_case(drive))
                    });
                    let status = if fixed {
                        Image::registered_image(&path)
                    } else {
                        Err("所在磁盘不可用或不是本地固定磁盘".into())
                    };
                    let reason = match status {
                        Ok(image) => {
                            let reason = image.idle().err();
                            images.insert(name.clone(), (image, reason.is_none()));
                            reason
                        }
                        Err(error) => Some(error),
                    };
                    rows.push(json!({"name":name, "path":path, "reason":reason, "canTrim":images.contains_key(&name)}));
                }
                check()?;
                let result = json!({"token":token,"rows":rows});
                *slot = Some(Offline {
                    epoch,
                    generation,
                    token,
                    images,
                });
                result
            }
            Request::Distros => json!(distributions()),
            Request::Monitor { setting } => monitor(window.app_handle(), setting, check)?,
            Request::Compact {
                token,
                distro,
                trim,
            } => {
                let _disk = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                let mut slot = OFFLINE.try_lock().map_err(|_| "磁盘任务进行中")?;
                let (image, idle) = slot
                    .as_mut()
                    .filter(|p| p.token == token && p.epoch == epoch && p.generation == generation)
                    .and_then(|p| p.images.remove(&distro))
                    .ok_or("压缩预览失效，请重新检测")?;
                let (before, after) = if trim {
                    *slot = None;
                    *LINUX.try_lock().map_err(|_| "WSL 检查中")? = None;
                    image.trim_and_compact(&distro, check)?
                } else if idle {
                    image.compact(&distro, check)?
                } else {
                    return Err("请先停止发行版并重新检测".into());
                };
                json!({"before":before,"after":after})
            }
            Request::CleanGuest {
                token,
                distro,
                scopes,
            } => {
                let mut slot = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                let guest = slot
                    .as_mut()
                    .filter(|p| p.token == token && p.epoch == epoch && p.generation == generation)
                    .and_then(|p| p.guests.get_mut(&distro))
                    .ok_or("WSL 扫描已失效，请重新扫描")?;
                if scopes.is_empty()
                    || scopes.len() > 2
                    || scopes
                        .iter()
                        .any(|s| !matches!(s.as_str(), "/var/tmp" | "~/.cache"))
                {
                    return Err("请选择有效的 Linux 缓存范围".into());
                }
                let mut offline = OFFLINE.try_lock().map_err(|_| "WSL 任务进行中")?;
                *offline = None;
                guest
                    .image
                    .as_ref()
                    .ok_or("虚拟磁盘不可用")?
                    .refresh(&distro)?;
                let mut selected = Digests::new();
                for scope in scopes {
                    let hash = guest
                        .digests
                        .get(&scope)
                        .ok_or("此范围已失效，请重新扫描 Linux 缓存")?;
                    if selected.insert(scope, hash.clone()).is_some() {
                        return Err("重复的 Linux 清理范围".into());
                    }
                }
                check()?;
                let mut result = linux_cache(&distro, Some(&selected), check)?;
                guest.apply_cleanup(&mut result)?;
                result
            }
            Request::CompactGuest { token, distro } => {
                let mut slot = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                let guest = slot
                    .as_mut()
                    .filter(|p| p.token == token && p.epoch == epoch && p.generation == generation)
                    .and_then(|p| p.guests.get_mut(&distro))
                    .ok_or("WSL 扫描已失效，请重新扫描")?;
                let mut offline = OFFLINE.try_lock().map_err(|_| "WSL 任务进行中")?;
                *offline = None;
                *LINUX.try_lock().map_err(|_| "WSL 检查中")? = None;
                if guest.row["canTrim"] != true {
                    return Err("压缩预览已失效，请重新扫描".into());
                }
                let image = guest.image.as_ref().ok_or("压缩预览已失效，请重新扫描")?;
                guest.row["canTrim"] = json!(false);
                guest.row["note"] = json!("压缩预览已使用。清理剩余缓存可能重新启动发行版。");
                let (before, after) = image.trim_with_progress(&distro, check, |step| {
                    if let Ok(mut status) = SCAN.lock() {
                        status.get_or_insert_with(ScanStatus::default).step = Some(step.into());
                    }
                })?;
                guest.row["bytes"] = json!(after);
                json!({"before":before,"after":after,"guest":guest.row})
            }
            Request::Scan {
                drive,
                start_stopped,
            } => {
                let mut slot = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                *slot = None;
                *SCAN.lock().map_err(|_| "无法初始化进度")? = Some(ScanStatus::default());
                if !windows::drives().contains_key(&drive) {
                    return Err("请选择本地固定磁盘".into());
                }
                let rules = cleanup_rules(None)?;
                let (mut snap, items, tree) = disk_core::scan_at(
                    std::path::Path::new(&drive),
                    &windows::resolved_temp_dir(),
                    &rules,
                    std::time::SystemTime::now(),
                    |n, totals| {
                        if let Ok(mut status) = SCAN.lock() {
                            if let Some(status) = status.as_mut() {
                                status.count = n;
                                status.totals.clone_from(totals);
                            }
                        }
                        check()
                    },
                )?;
                let folders = tree.temp_folders();
                if let Some(status) = SCAN.lock().map_err(|_| "无法读取进度")?.as_mut() {
                    status.folders = folders
                        .iter()
                        .filter(|f| f.installer || f.test.is_some())
                        .count();
                    status.totals.clear();
                    for item in &items {
                        *status.totals.entry(item.kind.clone()).or_default() += item.bytes;
                    }
                }
                let guests = scan_guests(&drive, start_stopped, &check)?;
                (snap.total, snap.free) = *windows::drives().get(&drive).ok_or("磁盘不可用")?;
                snap.at = chrono::Utc::now().timestamp_millis() as u64;
                let token = uuid::Uuid::new_v4().to_string();
                check()?;
                let result = json!({"history":history(&drive,Some(&snap))?,"items":items,"token":token,"root":tree.branch(0),"large":tree.large,"tempFolders":folders,"guests":guest_rows(&guests)});
                *slot = Some(Preview {
                    guests,
                    generation,
                    token,
                    epoch,
                    items,
                    tree,
                    drive: drive.into(),
                    caches: snap.caches,
                    pending: None,
                    files: BTreeMap::new(),
                });
                result
            }
            Request::Files { token, id } => {
                let mut slot = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                let preview = slot
                    .as_mut()
                    .filter(|p| p.token == token && p.epoch == epoch && p.generation == generation)
                    .ok_or("预览已失效，请重新扫描")?;
                let path = if id == 0 {
                    preview.drive.clone()
                } else {
                    preview
                        .tree
                        .folder(&preview.drive, id)
                        .ok_or("无法访问该目录")?
                };
                let rows = match preview.files.entry(id) {
                    std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::btree_map::Entry::Vacant(e) => {
                        e.insert(windows::direct_files(&path, &check)?)
                    }
                };
                json!(rows)
            }
            Request::Reveal { token, target } => {
                let slot = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                let preview = slot
                    .as_ref()
                    .filter(|p| p.token == token && p.epoch == epoch && p.generation == generation)
                    .ok_or("预览已失效，请重新扫描")?;
                let (path, _, _) = preview.resolve(target).ok_or("扫描结果中找不到此项目")?;
                tauri_plugin_opener::reveal_item_in_dir(&path).map_err(|e| e.to_string())?;
                Value::Null
            }
            Request::PrepareRecycle {
                token,
                targets,
                permanent,
                classified,
            } => {
                let mut slot = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                let preview = slot
                    .as_mut()
                    .filter(|p| p.token == token && p.epoch == epoch && p.generation == generation)
                    .ok_or("预览已失效，请重新扫描")?;
                preview.pending = None;
                // Large batches are restricted to classified temporary directories,
                // with the same preflight and confirmation checks for every path.
                let reviewed_batch = classified && !permanent && {
                    let ids: BTreeSet<_> = preview
                        .tree
                        .temp_folders()
                        .iter()
                        .filter(|r| r.installer || r.test.is_some())
                        .map(|r| r.id)
                        .collect();
                    targets
                        .iter()
                        .all(|t| matches!(t, Target::Folder(id) if ids.contains(id)))
                };
                if classified && !reviewed_batch {
                    return Err("临时目录已变化，请重新扫描".into());
                }
                if targets.is_empty() || (targets.len() > 100 && !reviewed_batch) {
                    return Err("每次可处理 1 至 100 个项目".into());
                }
                let mut pending: Vec<(windows::RecycleItem, bool)> = vec![];
                let mut rows = vec![];
                let mut skipped = vec![];
                let mut seen = BTreeSet::new();
                for target in targets {
                    let (path, directory, size) =
                        preview.resolve(target).ok_or("扫描结果中找不到此项目")?;
                    if !seen.insert(path.clone())
                        || (!reviewed_batch
                            && pending.iter().any(|(item, _)| {
                                item.path.starts_with(&path) || path.starts_with(&item.path)
                            }))
                    {
                        return Err("列表中存在重复项目或包含关系，请只选择上级目录".into());
                    }
                    let profile = crate::paths::profile_root();
                    if profile.starts_with(&path) || path.starts_with(&profile) {
                        return Err("不能移除 Desko 档案".into());
                    }
                    let item = match windows::RecycleItem::inspect_for_tree(
                        &path,
                        directory,
                        size,
                        Some(&preview.tree),
                        &check,
                    ) {
                        Ok(item) => item,
                        Err(reason) if reviewed_batch => {
                            check()?;
                            skipped.push(json!({"path":path,"reason":reason}));
                            continue;
                        }
                        Err(reason) => return Err(format!("{} · {reason}", path.display())),
                    };
                    rows.push(json!({"path":path,"bytes":item.bytes,"files":item.files}));
                    pending.push((item, directory));
                }
                let ticket = uuid::Uuid::new_v4().to_string();
                let result = json!({"ticket":ticket,"rows":rows,"skipped":skipped});
                if !pending.is_empty() {
                    preview.pending = Some((ticket, permanent, pending));
                }
                result
            }
            Request::Recycle {
                token,
                ticket,
                permanent,
            } => {
                let mut slot = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                let preview = slot
                    .as_mut()
                    .filter(|p| p.token == token && p.epoch == epoch && p.generation == generation)
                    .ok_or("预览已失效，请重新扫描")?;
                let (_, _, pending) = preview
                    .pending
                    .take()
                    .filter(|(id, mode, _)| *id == ticket && *mode == permanent)
                    .ok_or("请重新检查要移除的项目")?;
                for (item, directory) in &pending {
                    if windows::RecycleItem::inspect_for_tree(
                        &item.path,
                        *directory,
                        item.bytes,
                        Some(&preview.tree),
                        &check,
                    )? != *item
                    {
                        return Err("确认期间项目已发生变化，请重新扫描".into());
                    }
                }
                check()?;
                let result = if permanent {
                    pending
                        .iter()
                        .try_for_each(|(item, _)| item.delete_confirmed(&check))
                } else {
                    recycle(pending.iter().map(|(item, _)| item.path.clone()).collect())
                };
                check()?;
                let mut removed = BTreeMap::new();
                for (item, directory) in &pending {
                    if result.is_ok() {
                        removed.insert(item.path.clone(), (!*directory).then_some(item.bytes));
                    } else {
                        item.collect_missing(&mut removed);
                    }
                }
                preview.files.clear();
                preview.tree.apply_manual(
                    &preview.drive,
                    &removed,
                    &mut preview.caches,
                    |id, dir| {
                        let files = windows::direct_files(dir, &check).ok()?;
                        let stats = (files.iter().map(|row| row.1).sum(), files.len() as u64);
                        preview.files.insert(id, files);
                        Some(stats)
                    },
                );
                preview.token = uuid::Uuid::new_v4().to_string();
                preview
                    .items
                    .retain(|item| !item.path.ancestors().any(|p| removed.contains_key(p)));
                json!({"root":preview.tree.branch(0),"token":preview.token,"items":preview.items,
                    "large":preview.tree.large,"caches":preview.caches,"tempFolders":preview.tree.temp_folders(),"error":result.err(),
                    "changed":!removed.is_empty()})
            }
            Request::Clean { token, mut indices } => {
                let mut slot = PREVIEW.try_lock().map_err(|_| "磁盘任务进行中")?;
                let preview = slot
                    .as_mut()
                    .filter(|p| p.token == token && p.epoch == epoch && p.generation == generation)
                    .ok_or("预览已失效，请重新扫描")?;
                indices.sort_unstable();
                indices.dedup();
                if indices.is_empty() || indices.iter().any(|&i| i >= preview.items.len()) {
                    return Err("所选文件无效".into());
                }
                indices.sort_by_key(|&i| preview.items[i].cleanup_order());
                let mut batch =
                    windows::CleanupBatch::new(indices.iter().map(|&i| &preview.items[i]));
                let mut keep = BTreeSet::new();
                let mut removed = Vec::new();
                let mut bytes = 0u64;
                let selected = indices.len();
                let mut failures = Vec::new();
                let mut failed = BTreeSet::new();
                *CLEANUP.lock().map_err(|_| "无法初始化清理进度")? = Some(CleanupProgress {
                    token,
                    epoch,
                    generation,
                    index: indices[0],
                    processed: 0,
                    bytes: 0,
                });
                for (position, &i) in indices.iter().enumerate() {
                    if check().is_err() {
                        break;
                    }
                    let item = &preview.items[i];
                    let result = if keep.contains(&item.path) {
                        Err("已保留重试需要的构建索引，请关闭占用程序后重试".into())
                    } else {
                        batch.remove(item)
                    };
                    match result {
                        Ok(released) => {
                            removed.push(i);
                            bytes += released;
                        }
                        Err(reason) => {
                            failures.push(json!({"path":item.path,"reason":reason}));
                            if let Some(marker) = item.required_marker() {
                                keep.insert(marker);
                            }
                            if batch.retryable(item) {
                                failed.insert(i);
                            }
                        }
                    }
                    if let Ok(mut progress) = CLEANUP.lock() {
                        if let Some(p) = progress.as_mut() {
                            p.processed = position + 1;
                            p.index = indices.get(position + 1).copied().unwrap_or(i);
                            p.bytes = bytes;
                        }
                    }
                }
                if let Ok(mut progress) = CLEANUP.lock() {
                    *progress = None;
                }
                preview.tree.apply_cleanup(
                    removed.iter().map(|&i| &preview.items[i]),
                    &mut preview.caches,
                );
                // File and large-file indices may have shifted. Revoke all old tickets.
                preview.files.clear();
                preview.pending = None;
                preview.token = uuid::Uuid::new_v4().to_string();
                let retry_indices = batch.retain_pending(&mut preview.items, &removed, &failed);
                json!({"removed":removed.len(),"bytes":bytes,"skipped":selected-removed.len(),
                    "failures":failures,"items":preview.items,"retryIndices":retry_indices,"token":preview.token,
                    "root":preview.tree.branch(0),"large":preview.tree.large,"caches":preview.caches,"tempFolders":preview.tree.temp_folders()})
            }
        };
        check()?;
        Ok(response)
    }
}
