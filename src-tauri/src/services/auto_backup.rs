use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::backup::{self, container::Wrap, PackageInfo};
use crate::commands::backup::emit_progress;
use crate::db::Database;
use crate::error::AppError;
use crate::services::{attachment_service, backup_service, cloud_service};
use crate::AppState;

/// 定时备份间隔（分钟），0 = 关。这就是「自动备份」唯一的开关，界面上不再有第二把闸
pub const META_INTERVAL: &str = "auto_backup_interval";
/// 实时备份：写入平息 8 秒后立即补一轮，默认关
pub const META_REALTIME: &str = "auto_backup_realtime";

pub const DEFAULT_INTERVAL_MIN: i64 = 5;

pub fn interval_min(db: &Database) -> i64 {
    db.get_meta(META_INTERVAL)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| (0..=1440).contains(v))
        .unwrap_or(DEFAULT_INTERVAL_MIN)
}

pub fn realtime_on(db: &Database) -> bool {
    db.get_meta(META_REALTIME)
        .ok()
        .flatten()
        .as_deref()
        == Some("true")
}

/// 同一时刻只允许一个备份任务：手动、退出、定时三条路都从这里排队。
/// 备份要读库打包，叠第二个只会让两个都变慢，还可能同时轮转把包删重了。
pub struct BusyGuard<'a>(&'a AppState);

impl<'a> BusyGuard<'a> {
    pub fn try_acquire(state: &'a AppState) -> Option<Self> {
        state
            .backup_busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self(state))
    }
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.backup_busy.store(false, Ordering::SeqCst);
    }
}

/// 一次备份要用的东西，全部取成 owned：备份本体在后台线程跑，不能借任何锁
#[derive(Clone)]
pub struct Job {
    pub db_path: String,
    pub attachments: PathBuf,
    pub backups: PathBuf,
    pub dek: Vec<u8>,
    pub wrap: Wrap,
    cloud: Option<cloud_service::CloudCreds>,
}

/// 在收回主密钥之前，只为已启用的自动备份准备打包密钥和云凭据。
/// 调用方持有 master_key。准备失败不能阻止锁定，也不能沿用旧任务。
pub(crate) fn retain_for_lock(state: &AppState, master: &[u8]) {
    clear_locked_job(state);
    let Ok(db) = state.db.lock() else { return };
    if !cloud_service::auto_on(&db) {
        return;
    }
    match Job::from_unlocked(state, &db, master) {
        Ok(Some(job)) if job.cloud.is_some() => {
            *state.locked_backup.lock().unwrap_or_else(|e| e.into_inner()) = Some(job);
        }
        Ok(None) => {}
        _ => eprintln!("无法准备锁定期间的自动备份"),
    }
}

pub(crate) fn clear_locked_job(state: &AppState) {
    *state.locked_backup.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

impl Job {
    /// 手动备份、导出必须有桌面会话，不能借用定时任务的权限。
    pub fn prepare(state: &AppState) -> Result<Option<Job>, AppError> {
        let master = state.master_key.lock().map_err(|_| AppError::NotUnlocked)?;
        let key = master.as_deref().ok_or(AppError::NotUnlocked)?;
        let db = state.db.lock().map_err(|_| AppError::Database("lock error".into()))?;
        Self::from_unlocked(state, &db, key)
    }

    fn automatic(state: &AppState) -> Result<Option<Job>, AppError> {
        let master = state.master_key.lock().map_err(|_| AppError::NotUnlocked)?;
        let db = state.db.lock().map_err(|_| AppError::Database("lock error".into()))?;
        if !cloud_service::auto_on(&db) {
            return Ok(None);
        }
        if let Some(key) = master.as_deref() {
            return Self::from_unlocked(state, &db, key);
        }
        Ok(state.locked_backup.lock().map_err(|_| AppError::NotUnlocked)?.clone())
    }

    fn from_unlocked(state: &AppState, db: &Database, master: &[u8]) -> Result<Option<Job>, AppError> {
        let Ok(wrap) = backup_service::current_wrap(db) else { return Ok(None) };
        let mut cached = state.backup_key.lock().map_err(|_| AppError::Database("lock error".into()))?;
        if cached.is_none() {
            *cached = backup_service::unwrap_backup_key(db, master)?;
        }
        let dek = cached.clone().ok_or_else(|| AppError::Backup("尚未设置备份密码".into()))?;
        Ok(Some(Job {
            db_path: db.get_db_path(),
            attachments: attachment_service::attachments_dir(),
            backups: backup::backups_dir(&crate::paths::profile_root()),
            dek,
            wrap,
            // 云配置损坏时仍允许导出本地迁移包。
            cloud: cloud_service::load_cfg(db, master).ok().flatten(),
        }))
    }

    /// 打一个本地包。清理是同步之后的事（settle_local），传没传上云决定能删哪些
    pub fn package(&self, progress: &dyn Fn(&str, u8)) -> Result<PackageInfo, AppError> {
        backup::create_package(
            &self.db_path,
            &self.attachments,
            &self.backups,
            &self.dek,
            &self.wrap,
            env!("CARGO_PKG_VERSION"),
            progress,
        )
    }
}

/// 这一轮"上云"的结果，决定本地那份中转副本能不能删
pub enum SyncOutcome {
    /// 传完了，同步记录已落盘
    Done(cloud_service::SyncState),
    /// 失败了。没确认落到云端的包一份都不许删
    Failed(String),
}

/// 备份后的云端捎带。`force` = 用户当面点的「立即备份」：只要配了云端就传，
/// 不看自动同步开关；定时器那一档 force=false，开关关着等于这轮不上云。
pub fn sync_cloud(state: &AppState, job: &Job, progress: &dyn Fn(&str, u8), force: bool) -> SyncOutcome {
    let Some(cfg) = job.cloud.as_ref() else { return SyncOutcome::Failed("还没连接坚果云".into()) };
    let keep_remote = {
        let db = match state.db.lock() {
            Ok(db) => db,
            Err(e) => return SyncOutcome::Failed(format!("锁失败: {}", e)),
        };
        let enabled = if force { cloud_service::configured(&db) } else { cloud_service::auto_on(&db) };
        if !enabled {
            return SyncOutcome::Failed("云备份已关闭".into());
        }
        cloud_service::keep_remote(&db)
    };
    let record = cloud_service::load_state(&job.backups);
    match cloud_service::sync_core(cfg, &record, keep_remote, &job.backups, progress) {
        Ok(new_state) => match cloud_service::write_state(&job.backups, &new_state) {
            Ok(()) => SyncOutcome::Done(new_state),
            Err(e) => SyncOutcome::Failed(e.to_string()),
        },
        Err(e) => SyncOutcome::Failed(e.to_string()),
    }
}

/// 收拾本地：上了云的包只留最近几份兜底，没人引用的附件密文直接回收。
/// `record` 是这次同步**之后**的记录 —— 不在里面的包和密文一份都不许动。
pub fn settle_local(job: &Job, record: &cloud_service::SyncState) {
    backup::prune(&job.backups, &record.packages);
    backup::reclaim_enc(&job.backups, &job.attachments, &job.dek, &record.attachments);
}

/// 一轮的尾巴：上云 + 按结果收拾本地。失败原因回给调用方（定时器那档会 emit 给界面）
pub fn sync_and_settle(app: &AppHandle, job: &Job, progress: &dyn Fn(&str, u8), force: bool) -> SyncOutcome {
    let state = app.state::<AppState>();
    let outcome = sync_cloud(&state, job, progress, force);
    if let SyncOutcome::Done(record) = &outcome {
        settle_local(job, record);
    }
    outcome
}


/// 线程自己的状态：上一次成功备份时的数据指纹。
/// 放 sidecar 而不是放库 —— 写库等于"备份自己改动了 data.db"，下一轮就会判定
/// "用户改过数据"，于是再打一个包，自己追自己。
const WATCH_FILE: &str = ".watch-state.json";

#[derive(Serialize, serde::Deserialize, Default)]
struct Watch {
    /// 上次成功备份时的指纹。重启后拿它当基线，数据没动就不会白跑一轮。
    fingerprint: String,
}

pub fn watch_path(backups: &Path) -> PathBuf {
    backups.join(WATCH_FILE)
}

fn read_watch(backups: &Path) -> Watch {
    std::fs::read(watch_path(backups))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_watch(backups: &Path, w: &Watch) {
    if let Ok(json) = serde_json::to_vec(w) {
        let p = watch_path(backups);
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

const NORMAL_POLL: Duration = Duration::from_secs(20);
const REALTIME_POLL: Duration = Duration::from_secs(2);
/// 与官方插件一致：最后一次写入平息 8 秒才动手，避免边打字边打包
const QUIET: Duration = Duration::from_secs(8);
/// 两轮之间的最小间隔。定时间隔最小就是 1 分钟，所以这条实际只掐实时那一档：
/// 持续写作时最多一分钟打一个包、一次上云，而不是停手一次一个。
const ROUND_FLOOR: Duration = Duration::from_secs(60);
/// 本地有没传上云的东西 —— 查它要扫两遍目录，别每个 tick 都扫
const DEBT_CHECK: Duration = Duration::from_secs(30);

/// 后台自动备份线程：一轮 = 打包 + （开了自动同步就）上云。
/// 「有没有变更」看的是库与附件目录的 mtime/大小指纹，基线存在 sidecar 里。
pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last_fp: Option<String> = None;
        let mut dirty = false;
        let mut settled = Instant::now();
        let mut last_run: Option<Instant> = None;
        let mut last_debt = Instant::now();
        let mut has_debt = false;
        loop {
            let Cfg {
                auto,
                interval,
                realtime,
            } = read_cfg(&app);
            std::thread::sleep(if realtime { REALTIME_POLL } else { NORMAL_POLL });
            // 备份只服务于云同步：没连云、或定时选成「关闭」且没开停笔即备，就一个本地包都不产生。
            // 想换机走「迁移」里的单文件导出，那条路不需要定时轮替它攒包。
            if !auto {
                continue;
            }
            let Some((db_path, attachments, backups)) = paths(&app) else { continue };

            let fp = backup::fingerprint(&db_path, &attachments);
            let baseline = last_fp
                .clone()
                .unwrap_or_else(|| read_watch(&backups).fingerprint);
            if fp != baseline {
                last_fp = Some(fp);
                dirty = true;
                settled = Instant::now();
            } else {
                last_fp = Some(fp);
            }

            // 上一轮传云端失败了、本地还有没进记录的包/附件、或者中转区堆着该清理的：算欠账
            if has_debt || last_debt.elapsed() >= DEBT_CHECK {
                last_debt = Instant::now();
                let state = app.state::<AppState>();
                if let Ok(Some(job)) = Job::automatic(&state) {
                    has_debt = cloud_service::has_backlog_for(&backups, job.cloud.as_ref());
                }
            }
            if !dirty && !has_debt {
                continue;
            }

            let due_timer = interval > 0
                && last_run
                    .map(|t| t.elapsed() >= Duration::from_secs(interval as u64 * 60))
                    .unwrap_or(true);
            // 静默期只认真变更：欠账重传走定时那一档就够了
            let due_now = realtime && dirty && settled.elapsed() >= QUIET;
            if !(due_timer || due_now) {
                continue;
            }
            if last_run.map(|t| t.elapsed() < ROUND_FLOOR).unwrap_or(false) {
                continue;
            }

            match run_round(&app, dirty) {
                Ok(true) => {
                    last_run = Some(Instant::now());
                    if dirty {
                        dirty = false;
                        // 打包会碰库（WAL checkpoint），基线必须跑完之后重取，
                        // 否则下一轮把"自己干的活"当成用户改过数据
                        let after = backup::fingerprint(&db_path, &attachments);
                        write_watch(&backups, &Watch { fingerprint: after.clone() });
                        last_fp = Some(after);
                    }
                }
                // 跑失败也别立刻重试，等下一个周期；欠账标记会让它下一轮补上云
                Err(e) => {
                    eprintln!("auto backup round failed: {}", e);
                    last_run = Some(Instant::now());
                }
                Ok(false) => {}
            }
        }
    });
}

struct Cfg {
    /// 自动那一档开没开（= 配了云端 && 定时或停笔至少有一个）
    auto: bool,
    interval: i64,
    realtime: bool,
}

fn read_cfg(app: &AppHandle) -> Cfg {
    let state = app.state::<AppState>();
    let Ok(db) = state.db.lock() else {
        return Cfg { auto: false, interval: 0, realtime: false };
    };
    Cfg {
        auto: cloud_service::auto_on(&db),
        interval: interval_min(&db),
        realtime: realtime_on(&db),
    }
}

fn paths(app: &AppHandle) -> Option<(String, PathBuf, PathBuf)> {
    let state = app.state::<AppState>();
    let db = state.db.lock().ok()?;
    let data_dir = crate::paths::profile_root();
    Some((
        db.get_db_path(),
        attachment_service::attachments_dir(),
        backup::backups_dir(&data_dir),
    ))
}

/// 跑一轮：打包 → 上云 → 收拾本地。package=false 时只补上云（欠账重传/清理）。
/// 调用方已经保证云端在用（`cloud_service::enabled`），所以这里一定会上云。
/// 返回 true = 真的做了事；false = 这轮跳过（未授权/没密码/已有任务在跑）
fn run_round(app: &AppHandle, package: bool) -> Result<bool, AppError> {
    let state = app.state::<AppState>();
    let Some(_guard) = BusyGuard::try_acquire(&state) else {
        return Ok(false);
    };
    let Some(job) = Job::automatic(&state)? else {
        return Ok(false);
    };
    if package {
        let info = job.package(&|t: &str, p: u8| emit_progress(app, "pack", t, p))?;
        let _ = app.emit("auto-backup", info);
    }
    if let SyncOutcome::Failed(err) =
        sync_and_settle(app, &job, &|t: &str, p: u8| emit_progress(app, "upload", t, p), false)
    {
        // 释放版没有控制台，光 eprintln 等于把失败吞了：抛给界面，下一轮还会补传
        eprintln!("auto cloud sync failed: {}", err);
        let _ = app.emit("auto-backup-note", err);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::auth::clear_keys;

    fn configured_state() -> AppState {
        let state = crate::test_state();
        let master = vec![7; crate::crypto::KEY_LENGTH];
        {
            let db = state.db.lock().unwrap();
            backup_service::set_backup_password(&db, &master, "fixture-backup").unwrap();
            cloud_service::save_cfg(&db, &master, &cloud_service::CloudCreds {
                server: "https://example.invalid/dav".into(),
                account: "fixture".into(),
                app_password: "fixture-secret".into(),
            }).unwrap();
        }
        *state.master_key.lock().unwrap() = Some(master);
        state
    }

    #[test]
    fn locked_scheduler_can_package_but_manual_commands_stay_locked() {
        let state = configured_state();
        let before = Job::prepare(&state).unwrap().unwrap();
        clear_keys(&state).unwrap();
        clear_keys(&state).unwrap();
        assert!(state.master_key.lock().unwrap().is_none());
        assert!(state.backup_key.lock().unwrap().is_none());
        assert!(matches!(Job::prepare(&state), Err(AppError::NotUnlocked)));
        let mut job = Job::automatic(&state).unwrap().unwrap();
        assert_eq!(job.dek, before.dek);
        assert_eq!(job.cloud.as_ref().unwrap().account, "fixture");

        let root = std::env::temp_dir().join(format!("desko-locked-{}", uuid::Uuid::new_v4()));
        job.attachments = root.join("attachments");
        job.backups = root.join("backups");
        job.db_path = root.join("data.db").to_string_lossy().into_owned();
        std::fs::create_dir_all(&job.attachments).unwrap();
        drop(Database::new(&job.db_path).unwrap());
        let info = job.package(&|_, _| {}).unwrap();
        let package = job.backups.join(info.name);
        assert!(backup::container::unpack(&package, &before.dek).is_ok());
        assert!(cloud_service::has_backlog_for(&job.backups, job.cloud.as_ref()));
        let mut record = cloud_service::SyncState::default();
        record.target = cloud_service::target_id(job.cloud.as_ref().unwrap()).unwrap();
        record.packages.push(package.file_name().unwrap().to_string_lossy().into_owned());
        cloud_service::write_state(&job.backups, &record).unwrap();
        assert!(matches!(sync_cloud(&state, &job, &|_, _| {}, false), SyncOutcome::Done(_)));
        assert!(!cloud_service::has_backlog_for(&job.backups, job.cloud.as_ref()));
        std::fs::remove_dir_all(root).unwrap();

        clear_locked_job(&state);
        assert!(Job::automatic(&state).unwrap().is_none());
    }

    #[test]
    fn disabled_or_unconfigured_backups_never_keep_credentials() {
        let state = configured_state();
        state.db.lock().unwrap().set_meta(META_INTERVAL, "0").unwrap();
        clear_keys(&state).unwrap();
        assert!(state.locked_backup.lock().unwrap().is_none());
        state.db.lock().unwrap().set_meta(META_REALTIME, "true").unwrap();
        assert!(Job::automatic(&state).unwrap().is_none());

        *state.master_key.lock().unwrap() = Some(vec![7; crate::crypto::KEY_LENGTH]);
        clear_keys(&state).unwrap();
        assert!(Job::automatic(&state).unwrap().is_some());
        state.db.lock().unwrap().set_meta(cloud_service::META_CFG, "").unwrap();
        assert!(Job::automatic(&state).unwrap().is_none());
    }
}
