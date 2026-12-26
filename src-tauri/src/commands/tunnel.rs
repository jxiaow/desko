//! 内网穿透的命令层：二进制获取、授权与建隧道的幂等续做、cloudflared 子进程起停与运行态回填。
//!
//! 独立运行只保留 Windows 上用户指定的连接器，授权和配置子进程仍跟随应用退出。
//! 连接器身份由进程句柄核验，pidfile 仅用于判断其是否已注册到边缘。
//! 起停要等子进程回话，一律 async：同步命令跑在主线程，轮询 sleep 会冻结窗口消息泵。
//!
//! 授权与建隧道这一段的进度不从远端查（cloudflared 没有 dry-run，也没有"这条域名归不归我"的问法），
//! 而是由本机已有的特征推导：凭据文件在不在、隧道 ID 记没记、凭据有没有归位、子域登记成没成。
//! 中断后重进走的是同一套推导，因此续做的判据只有"文件与记录齐不齐"，没有"上次走到哪"这种会话态。

use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use fileshare_core::config::PublicPolicy;

use crate::db::TunnelService;
use crate::error::AppError;
use crate::services::tunnel_service::{
    self, BinaryDto, ProcessJob, ProvisionFacts, RunStatus, SplitReport, TunnelPlan, TunnelRow,
};
use crate::AppState;

/// 隧道 ID：由授权与建隧道流程写入
const META_TUNNEL_ID: &str = "tunnel_id";
const META_TUNNEL_NAME: &str = "tunnel_name";
/// 唯一一种 desko 自己在请求链路上的服务：只有它挂出去时能强制公网策略
const PRESET_FILESHARE: &str = "fileshare";
/// 公网口令的长度档。下限不是审美：这条门直接对着公网，短一位就少十分之一的爆破代价
const PUBLIC_PW_MIN: usize = 8;
const PUBLIC_PW_MAX: usize = 64;
/// 一张小到不值得维护的常见弱口令表：只收"整串就是它"的形态，不做子串匹配
const WEAK_PUBLIC_PASSWORDS: [&str; 12] = [
    "password", "password1", "passw0rd", "abc123456", "iloveyou", "admin123", "qwertyui",
    "letmein1", "monkey123", "12345678", "11111111", "00000000",
];
/// 从起到认作「注册成功」的等待上限。注册要走外网 TLS，给足，但按钮不能转到天荒地老。
const START_TIMEOUT_MS: u64 = 20_000;
/// 进程死掉时附带的日志尾巴长度：cloudflared 自己的原因比我们的猜测有用
const LOG_TAIL_BYTES: usize = 600;
/// 授权等人去浏览器里点，给足五分钟；到点杀掉进程，别留一个挂着等回调的 cloudflared。
const LOGIN_TIMEOUT_MS: u64 = 300_000;
/// 一次性 CLI（列表/建隧道/指路由）的兜底超时
const CLI_TIMEOUT_MS: u64 = 60_000;
/// `create` 时隧道 ID 还不存在，凭据先落这个名，拿到 ID 后归位成 `<id>.json`
const STAGED_CREDS: &str = "staged.json";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusDto {
    /// 本机有没有可启动的隧道。没有，页面的启动钮就该说清为什么是灰的
    pub bound: bool,
    pub background: bool,
    pub supports_background: bool,
    #[serde(flatten)]
    pub run: RunStatus,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LoginDto {
    /// idle | waiting | authorized | timeout
    pub state: &'static str,
    pub url: Option<String>,
    pub seconds_left: u64,
    /// 授权子进程最后说了什么。早退又没落凭据时，这句就是唯一的原因；
    /// 它自己解释得清（标签页被关、zone 选不了、token 创建被拒），我们替它猜只会猜错。
    pub note: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvisionDto {
    /// no-binary | not-authorized | no-tunnel | missing-credentials | no-services | not-routed | ready
    pub step: &'static str,
    pub message: String,
    pub tunnel_name: Option<String>,
    pub tunnel_id: Option<String>,
    /// 服务表规模。`unroutedCount > 0` 时界面给的出口就是「应用」，不是重新建隧道
    pub service_count: usize,
    pub unrouted_count: usize,
    /// 凭据文件在不在。进度文案会从最早的空缺说起，界面上那一行却要说自己这一格的状态
    pub authorized: bool,
    /// 刚才按名查到的那条隧道不在本机记录里。界面据此才给出「接管」，
    /// 别的失败（网络、解析）不许借用这一格，否则用户会把重复建隧道点成认别人。
    pub name_taken: bool,
}

#[cfg(windows)]
use tunnel_service::runner::{self, LiveProc};

#[cfg(not(windows))]
struct LiveProc {
    child: Child,
    _job: ProcessJob,
}

#[cfg(not(windows))]
impl LiveProc {
    fn new(child: Child, job: ProcessJob, _: &Path) -> Result<Self, AppError> {
        Ok(Self { child, _job: job })
    }
    fn pid(&self) -> u32 { self.child.id() }
    fn alive(&mut self) -> Result<bool, AppError> {
        self.child.try_wait().map(|v| v.is_none()).map_err(|e| AppError::Tunnel(e.to_string()))
    }
    fn stop(&mut self) -> Result<(), AppError> {
        self.child.kill().and_then(|_| self.child.wait()).map(|_| ())
            .map_err(|e| AppError::Tunnel(format!("无法停止隧道：{e}")))
    }
}

fn background() -> bool {
    #[cfg(windows)]
    { runner::enabled(&root()) }
    #[cfg(not(windows))]
    { false }
}

/// 在途的授权子进程。`url` 与 `tail` 由一条读线程填，界面轮询取。
struct LoginProc {
    child: Child,
    url: Arc<Mutex<Option<String>>>,
    tail: Arc<Mutex<String>>,
    started: std::time::Instant,
    fallback_cert: PathBuf,
    _job: ProcessJob,
}

pub struct TunnelState {
    live: Mutex<Option<LiveProc>>,
    login: Mutex<Option<LoginProc>>,
    /// 启动串行闸：并发 `tunnel_start` 若都先过判活再各自 spawn，会出现两条 connector
    /// 同写 pidfile、抢 metrics 端口，后登记的那条靠 Drop 才杀掉前一条。
    starting: Mutex<()>,
}

impl Default for TunnelState {
    fn default() -> Self {
        TunnelState {
            live: Mutex::new(None),
            login: Mutex::new(None),
            starting: Mutex::new(()),
        }
    }
}

fn root() -> PathBuf {
    crate::paths::profile_root()
}

// ── 进程判活 ─────────────────────────────────────────────────

/// 只在 live 锁内接管和清退。即使重新打开后直接点停止、编辑或撤销，也能操作原进程。
fn live_process(state: &TunnelState) -> Result<std::sync::MutexGuard<'_, Option<LiveProc>>, AppError> {
    let mut guard = state.live.lock().map_err(|_| AppError::Tunnel("读取隧道进程失败".into()))?;
    if let Some(live) = guard.as_mut() {
        if !live.alive()? {
            guard.take();
            tunnel_service::clear_runtime_files(&root());
        }
    }
    #[cfg(windows)]
    if guard.is_none() {
        *guard = runner::recover(&root())?;
    }
    Ok(guard)
}

fn live_pid(app: &AppHandle) -> Result<Option<u32>, AppError> {
    Ok(live_process(&app.state::<AppState>().tunnel)?.as_ref().map(LiveProc::pid))
}

fn kill_process(app: &AppHandle) -> Result<(), AppError> {
    let state = app.state::<AppState>();
    let mut guard = live_process(&state.tunnel)?;
    if let Some(live) = guard.as_mut() {
        live.stop()?;
        guard.take();
        #[cfg(windows)]
        if background() { runner::set_background(&root(), None, true)?; }
    }
    tunnel_service::clear_runtime_files(&root());
    Ok(())
}

/// 旧进程必须在数据库或模块入口切换之前退出。持有启动锁直到变更完成。
pub(crate) fn stop_for_change<'a>(app: &AppHandle, state: &'a AppState) -> Result<std::sync::MutexGuard<'a, ()>, AppError> {
    let guard = state.tunnel.starting.try_lock()
        .map_err(|_| AppError::Tunnel("隧道正在变更，请稍后再试".into()))?;
    kill_process(app)?;
    Ok(guard)
}

/// 桌面和 Web 共用此入口。停止失败时保留入口，用户仍可重试。
pub(crate) fn disable(app: &AppHandle) -> Result<(), AppError> {
    let state = app.state::<AppState>();
    let _guard = stop_for_change(app, &state)?;
    meta_set(app, "tunnel_enabled", "false")
}

// ── 起停 ─────────────────────────────────────────────────────

fn tunnel_id(app: &AppHandle) -> Option<String> {
    let state = app.state::<AppState>();
    let raw = match state.db.lock() {
        Ok(db) => db.get_meta(META_TUNNEL_ID).ok().flatten().unwrap_or_default(),
        Err(_) => return None,
    };
    let id = raw.trim().to_string();
    (!id.is_empty()).then_some(id)
}

fn require_credentials(root: &Path, tunnel_id: &str) -> Result<(), AppError> {
    if !tunnel_service::cert_path(root).is_file() {
        return Err(AppError::Tunnel("本机还没有 Cloudflare 授权凭据，无法启动隧道".to_string()));
    }
    if !tunnel_service::creds_path(root, tunnel_id).is_file() {
        return Err(AppError::Tunnel("本机缺少隧道凭据，请在接入配置中找回".into()));
    }
    Ok(())
}

fn start_inner(app: &AppHandle, approved: ApprovedTunnel) -> Result<StatusDto, AppError> {
    // 判活与登记之间隔着下载/起进程，全程占住启动闸；并发的第二路 start
    // 等闸放行后看到的已是活进程，直接回状态。
    let state = app.state::<AppState>();
    let _start_guard = state
        .tunnel
        .starting
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let rows = approved_services(app, &approved)?;
    if rows.iter().any(|s| !s.routed) {
        apply_locked(app, &approved.tunnel_id, &rows)?;
    }
    start_locked(app)
}

// 调用方持有 starting：配置替换、启动、停止共享同一把进程编排锁。
fn start_locked(app: &AppHandle) -> Result<StatusDto, AppError> {
    if live_pid(app)?.is_some() {
        return status_inner(app);
    }
    let root = root();
    let tunnel_id = tunnel_id(app)
        .ok_or_else(|| AppError::Tunnel("还没有可启动的隧道：需要先完成授权与创建".to_string()))?;
    require_credentials(&root, &tunnel_id)?;
    // 失败的配置替换可能留下旧 YAML；手动启动也必须从当前服务表重建。
    let rules = ingress_rules(app)?;
    if rules.is_empty() {
        return Err(AppError::Tunnel("请先添加并应用本地服务映射".into()));
    }
    tunnel_service::write_config(&root, &tunnel_id, &rules)?;
    // 开门之前先把公网面的门槛重新说一遍：隧道停过、配置件被别的路径重建过，
    // 都不该出现"隧道在跑、公网门槛却还是上一次的"这种两套话
    sync_public(app)?;

    let program = tunnel_service::ensure_binary(&root)?;
    std::fs::create_dir_all(tunnel_service::tunnel_root(&root))
        .map_err(|e| AppError::Tunnel(format!("创建运行目录失败: {}", e)))?;
    // 上一会话的 pidfile 存在过不代表这一次连上了
    tunnel_service::clear_runtime_files(&root);

    let args = tunnel_service::build_run_args(&root, &tunnel_id, tunnel_service::CONNECTOR_LABEL);
    let job = ProcessJob::new()?;
    let child = tunnel_service::spawn_runner(&program, &args, &job)?;
    {
        let state = app.state::<AppState>();
        let Ok(mut guard) = state.tunnel.live.lock() else {
            tunnel_service::kill_child(child);
            return Err(AppError::Database("lock error".to_string()));
        };
        *guard = Some(LiveProc::new(child, job, &root)?);
    }

    // 只等两件事：pidfile 出现 = 注册成功；进程退出 = 别再假装在启动
    let step = 200;
    let mut waited = 0;
    while waited < START_TIMEOUT_MS {
        let Some(pid) = live_pid(app)? else {
            let tail = tunnel_service::tail_log(&root, LOG_TAIL_BYTES).unwrap_or_default();
            return Err(AppError::Tunnel(if tail.is_empty() {
                "隧道进程启动后立即退出，请检查网络出站是否被拦截".to_string()
            } else {
                format!("隧道进程已退出：{}", tail)
            }));
        };
        if tunnel_service::registered_pid(&root) == Some(pid) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(step));
        waited += step;
    }
    status_inner(app)
}

fn status_inner(app: &AppHandle) -> Result<StatusDto, AppError> {
    let run = tunnel_service::read_status(&root(), live_pid(app)?);
    Ok(StatusDto {
        bound: tunnel_id(app).is_some(),
        background: background(),
        supports_background: cfg!(windows),
        run,
    })
}

// ── 授权与建隧道（P2）───────────────────────────────────────

fn meta_get(app: &AppHandle, key: &str) -> Option<String> {
    let state = app.state::<AppState>();
    let db = state.db.lock().ok()?;
    let raw = db.get_meta(key).ok().flatten().unwrap_or_default();
    let value = raw.trim().to_string();
    (!value.is_empty()).then_some(value)
}

fn meta_set(app: &AppHandle, key: &str, value: &str) -> Result<(), AppError> {
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    db.set_meta(key, value)
}

/// 一次性 CLI 也要给 `TUNNEL_ORIGIN_CERT`：与 `--origincert` 双保险，
/// 因为 `login` 那一侧只有环境变量这条通道可试。
fn run_cli(root: &Path, args: &[String]) -> Result<String, AppError> {
    let program = tunnel_service::ensure_binary(root)?;
    let cert = tunnel_service::cert_path(root).display().to_string();
    tunnel_service::run_cli(
        &program,
        args,
        &[("TUNNEL_ORIGIN_CERT", cert.as_str())],
        std::time::Duration::from_millis(CLI_TIMEOUT_MS),
    )
}

fn require_authorized(root: &Path) -> Result<(), AppError> {
    if tunnel_service::cert_path(root).exists() {
        return Ok(());
    }
    Err(AppError::Tunnel(
        "还没有完成 Cloudflare 授权：本机没有可用的账号凭据".to_string(),
    ))
}

/// 隧道名会进命令行与远端记录，先在本机挡掉明显不合法的输入，
/// 而不是把 cloudflared 的英文原文糊给用户。
fn valid_tunnel_name(name: &str) -> Result<String, AppError> {
    let n = name.trim();
    if n.is_empty() || n.len() > 64 {
        return Err(AppError::Tunnel("隧道名不能为空，且不超过 64 个字符".to_string()));
    }
    if !n
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(AppError::Tunnel("隧道名只能用字母、数字、连字符和下划线".to_string()));
    }
    // 名字在 create / list --name 里坐在参数末位，`-x` 开头会被 Go 的 flag 解析吃掉
    if n.starts_with('-') {
        return Err(AppError::Tunnel("隧道名不能以连字符开头，否则会被当成命令行开关".to_string()));
    }
    Ok(n.to_string())
}

/// 子域会直接写进 DNS 与配置文件：只收完整主机名，协议、端口、路径一律拒。
fn valid_hostname(host: &str) -> Result<String, AppError> {
    let h = host.trim().to_ascii_lowercase();
    let ok = !h.is_empty()
        && h.len() <= 253
        && h.contains('.')
        && !h.starts_with('.')
        && !h.ends_with('.')
        && h.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    if !ok {
        return Err(AppError::Tunnel(
            "公网子域要写成完整主机名（例如 tunnel.example.com），不要带协议和路径".to_string(),
        ));
    }
    Ok(h)
}

fn provision_inner(app: &AppHandle) -> ProvisionDto {
    let root = root();
    let id = tunnel_id(app);
    let (service_count, unrouted_count) = match service_counts(app) {
        Ok(pair) => pair,
        Err(_) => (0, 0),
    };
    let facts = ProvisionFacts {
        binary: tunnel_service::binary_status(&root).installed,
        authorized: tunnel_service::cert_path(&root).exists(),
        has_tunnel_id: id.is_some(),
        credentials: id
            .as_ref()
            .map(|i| tunnel_service::creds_path(&root, i).exists())
            .unwrap_or(false),
        has_services: service_count > 0,
        all_routed: service_count > 0 && unrouted_count == 0,
    };
    let (step, message) = tunnel_service::provision_step(&facts);

    ProvisionDto {
        step,
        message,
        tunnel_name: meta_get(app, META_TUNNEL_NAME),
        tunnel_id: id,
        service_count,
        unrouted_count,
        authorized: facts.authorized,
        name_taken: false,
    }
}

fn service_counts(app: &AppHandle) -> Result<(usize, usize), AppError> {
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    let list = db.list_tunnel_services()?;
    let unrouted = list.iter().filter(|s| !s.routed).count();
    Ok((list.len(), unrouted))
}

fn take_login(app: &AppHandle) -> Option<LoginProc> {
    let state = app.state::<AppState>();
    take_login_state(&state.tunnel)
}

fn take_login_state(state: &TunnelState) -> Option<LoginProc> {
    let taken = match state.login.lock() {
        Ok(mut guard) => guard.take(),
        Err(_) => None,
    };
    taken
}

fn login_snapshot(state: &TunnelState) -> Option<LoginDto> {
    let guard = state.login.lock().ok()?;
    let proc = guard.as_ref()?;
    let url = proc.url.lock().ok().and_then(|g| g.clone());
    let elapsed = proc.started.elapsed().as_millis() as u64;
    Some(LoginDto {
        state: "waiting",
        url,
        seconds_left: LOGIN_TIMEOUT_MS.saturating_sub(elapsed) / 1000,
        note: None,
    })
}

/// 授权子进程此刻的输出尾巴（取走进程之前读，杀完就没得读了）
fn login_tail(state: &TunnelState) -> Option<String> {
    let guard = state.login.lock().ok()?;
    let text = guard.as_ref()?.tail.lock().ok()?.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// 授权进程自己退了（用户没点开、被系统拦了都算），凭据又没落位——
/// 不能继续报 waiting 到 5 分钟，把「去授权」按钮白白藏掉。
fn login_child_exited(state: &TunnelState) -> bool {
    let Ok(mut guard) = state.login.lock() else { return false };
    match guard.as_mut() {
        Some(proc) => !matches!(proc.child.try_wait(), Ok(None)),
        None => false,
    }
}

/// 授权完成的判据是凭据文件出现，不是命令退出码 —— 它退出时可能什么都没写到。
/// 真 `login` 的默认写入位置由子进程专用 home 隔离，只领取本次登录自己的凭据。
fn cert_arrived(root: &Path, state: &TunnelState) -> bool {
    if tunnel_service::cert_path(root).exists() { return true; }
    let Ok(login) = state.login.lock() else { return false };
    // 重启后进程句柄已丢失，但本档案登录目录里的凭据仍应领取；不读取用户外部 ~/.cloudflared。
    let fallback = login.as_ref().map(|proc| proc.fallback_cert.clone())
        .unwrap_or_else(|| tunnel_service::fallback_cert_path(root));
    tunnel_service::adopt_stray_cert(root, &fallback)
}

fn login_status_inner(app: &AppHandle) -> LoginDto {
    let state = app.state::<AppState>();
    let _guard = state.tunnel.starting.lock().unwrap_or_else(|p| p.into_inner());
    login_status(&root(), &state.tunnel)
}

fn login_status(root: &Path, state: &TunnelState) -> LoginDto {
    if cert_arrived(root, state) {
        // 凭据到手，授权进程自己就会退；仍活着就收掉，不留挂着等回调的进程
        if let Some(proc) = take_login_state(state) {
            tunnel_service::kill_child(proc.child);
        }
        return LoginDto { state: "authorized", url: None, seconds_left: 0, note: None };
    }
    let tail = login_tail(state);
    match login_snapshot(state) {
        Some(dto) => {
            if dto.seconds_left == 0 {
                if let Some(proc) = take_login_state(state) {
                    tunnel_service::kill_child(proc.child);
                }
                return LoginDto { state: "timeout", url: dto.url, seconds_left: 0, note: tail };
            }
            if login_child_exited(state) {
                // 早退且没写出凭据：当场收尸，把它最后那句一起带回，用户可以立刻重来一轮
                if let Some(proc) = take_login_state(state) {
                    tunnel_service::kill_child(proc.child);
                }
                let note = tail.or_else(|| Some("授权进程没等到回调就退了，本机没有落凭据".to_string()));
                return LoginDto { state: "timeout", url: dto.url, seconds_left: 0, note };
            }
            dto
        }
        None => LoginDto { state: "idle", url: None, seconds_left: 0, note: None },
    }
}

fn login_start_inner(app: &AppHandle) -> Result<LoginDto, AppError> {
    let state = app.state::<AppState>();
    let _guard = state.tunnel.starting.lock().unwrap_or_else(|p| p.into_inner());
    if cert_arrived(&root(), &state.tunnel) {
        return Ok(login_status(&root(), &state.tunnel));
    }
    if let Some(dto) = login_snapshot(&state.tunnel) {
        return Ok(dto);
    }
    let root = root();
    std::fs::create_dir_all(tunnel_service::secret_dir(&root))
        .map_err(|e| AppError::Tunnel(format!("创建凭据目录失败: {}", e)))?;
    let program = tunnel_service::ensure_binary(&root)?;
    let home = tunnel_service::login_home(&root);
    std::fs::create_dir_all(&home)
        .map_err(|e| AppError::Tunnel(format!("创建登录目录失败: {e}")))?;
    let fallback_cert = tunnel_service::fallback_cert_path(&root);
    if fallback_cert.exists() {
        std::fs::remove_file(&fallback_cert)
            .map_err(|e| AppError::Tunnel(format!("清理上次登录暂存凭据失败: {e}")))?;
    }
    let envs = tunnel_service::build_login_envs(&root);
    let envs: Vec<_> = envs.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect();
    let args = tunnel_service::build_login_args(&root);
    let job = ProcessJob::new()?;
    let (child, stdout) =
        tunnel_service::spawn_login(&program, &args, &envs, &job)?;

    track_login(&root, &state.tunnel, child, stdout, job)
}

fn track_login(
    root: &Path,
    state: &TunnelState,
    child: Child,
    stdout: std::process::ChildStdout,
    job: ProcessJob,
) -> Result<LoginDto, AppError> {
    let url: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let tail: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    {
        let sink = Arc::clone(&url);
        let tail_sink = Arc::clone(&tail);
        std::thread::spawn(move || {
            use std::io::BufRead;
            // 一路读到 EOF：抓到 URL 就丢下管道，等于把子进程后面说的话全扔了，
            // 而它失败那一次说的正是界面上唯一有用的原因。
            let reader = std::io::BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if let Some(found) = tunnel_service::auth_url_from_line(&line) {
                    if let Ok(mut slot) = sink.lock() {
                        if slot.is_none() {
                            *slot = Some(found);
                        }
                    }
                }
                if let Ok(mut buf) = tail_sink.lock() {
                    *buf = tunnel_service::push_tail(&buf, &line);
                }
            }
        });
    }
    // stdout 已被读线程接管；这里只留进程句柄与输出槽
    let Ok(mut guard) = state.login.lock() else {
        tunnel_service::kill_child(child);
        return Err(AppError::Database("lock error".to_string()));
    };
    *guard = Some(LoginProc {
        child,
        url,
        tail,
        started: std::time::Instant::now(),
        fallback_cert: tunnel_service::fallback_cert_path(root),
        _job: job,
    });
    // 状态读取会再次获取 login；登记完进程必须先释放，Mutex 不支持同线程重入。
    drop(guard);
    Ok(login_status(root, state))
}

/// 凭据丢了不必重建隧道：`tunnel token` 能把同一隧道 ID 的凭据再吐一份。
/// 走暂存名再归位，与 `create` 同一条路径，避免两处各写一遍 `<id>.json` 的命名规则。
fn fetch_credentials(id: &str) -> Result<(), AppError> {
    let root = root();
    if tunnel_service::creds_path(&root, id).exists() {
        return Ok(());
    }
    let staged = tunnel_service::secret_dir(&root).join(STAGED_CREDS);
    // create 半途而废时凭据就在暂存名上，先认它，白跑一次远端取凭据是最差的续做
    if staged.exists() {
        return tunnel_service::place_credentials(&root, &staged, id).map(|_| ());
    }
    run_cli(&root, &tunnel_service::build_token_args(&root, id, &staged))?;
    tunnel_service::place_credentials(&root, &staged, id)?;
    Ok(())
}

/// 凭据动作（create / token 补取）共用同一个暂存名 staged.json，
/// 并发交错会把彼此的暂存文件互踩——整体串行。
/// fetch_credentials 只在 ensure_tunnel_inner 里被调，闸只上在这一头。
static PROVISION_LOCK: Mutex<()> = Mutex::new(());

/// 建隧道，或把本机记录里那条续上。
///
/// 有本地记录就只补本机缺的那一格，不再按名问远端 —— 同名重建与误认他处的隧道都出自这一次多余的回答。
/// 没有记录时按名查：查不到才新建；查得到但本机没记录，默认拒绝，`adopt` 才认下（用户明确知道那条就是本机的）。
fn ensure_tunnel_inner(app: &AppHandle, raw_name: &str, adopt: bool) -> Result<ProvisionDto, AppError> {
    let _provision_guard = PROVISION_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let name = valid_tunnel_name(raw_name)?;
    let root = root();
    require_authorized(&root)?;

    if let Some(id) = tunnel_id(app) {
        fetch_credentials(&id)?;
        return Ok(provision_inner(app));
    }

    let listed = run_cli(&root, &tunnel_service::build_list_args(&root, Some(&name)))?;
    let rows: Vec<TunnelRow> = tunnel_service::parse_tunnel_list(&listed)?;
    match tunnel_service::plan_named_tunnel(&rows, adopt) {
        TunnelPlan::Adopt(id) => {
            meta_set(app, META_TUNNEL_ID, &id)?;
            meta_set(app, META_TUNNEL_NAME, &name)?;
            fetch_credentials(&id)?;
            return Ok(provision_inner(app));
        }
        TunnelPlan::NameTaken(id) => {
            return Ok(ProvisionDto {
                name_taken: true,
                message: tunnel_service::name_taken_message(&id),
                ..provision_inner(app)
            });
        }
        TunnelPlan::Create => {}
    }

    let staged = tunnel_service::secret_dir(&root).join(STAGED_CREDS);
    let created = run_cli(&root, &tunnel_service::build_create_args(&root, &name, &staged))?;
    let row = tunnel_service::parse_created(&created)?;
    // 远端已经有了这条隧道，先把 ID 落下：凭据归位万一失败，下次进来读到的就是
    // "凭据缺失"而不是"没建过"，续做才不会走向第二次 create。
    meta_set(app, META_TUNNEL_ID, &row.id)?;
    meta_set(app, META_TUNNEL_NAME, &row.name)?;
    tunnel_service::place_credentials(&root, &staged, &row.id)?;
    Ok(provision_inner(app))
}

/// 桌面和 Web 都必须提交用户看到的整张表。监听状态会随目标进程变化，不参与确认。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedTunnel {
    tunnel_id: String,
    services: Vec<ServiceDto>,
}

fn validate_approval(
    root: &Path, id: &str, rows: &[TunnelService], approved: &ApprovedTunnel,
) -> Result<(), AppError> {
    if id != approved.tunnel_id || rows.len() != approved.services.len()
        || rows.iter().zip(&approved.services).any(|(row, seen)| {
            row.id != seen.id || row.hostname != seen.hostname || row.port != seen.port
                || row.routed != seen.routed || row.label != seen.label || row.preset != seen.preset
                || row.public_read_only != seen.public_read_only
                || !row.public_password_sha256.is_empty() != seen.has_public_password
        })
    {
        return Err(AppError::Tunnel("隧道或映射已变化，请重新核对域名和端口后再应用".into()));
    }
    // route dns 会覆盖已有记录，先确认本机具备启动所需的两份凭据。
    require_credentials(root, id)
}

/// 调用方持有 starting。服务的增删改和策略变更也使用同一把锁。
fn approved_services(app: &AppHandle, approved: &ApprovedTunnel) -> Result<Vec<TunnelService>, AppError> {
    if meta_get(app, "tunnel_enabled").as_deref() != Some("true") {
        return Err(AppError::Tunnel("请先启用内网穿透".into()));
    }
    let id = tunnel_id(app)
        .ok_or_else(|| AppError::Tunnel("还没有隧道：先建一条，再挂服务".to_string()))?;
    let state = app.state::<AppState>();
    let rows = state.db.lock().map_err(|_| AppError::Database("lock error".into()))?.list_tunnel_services()?;
    validate_approval(&root(), &id, &rows, approved)?;
    Ok(rows)
}

fn ingress_rules(app: &AppHandle) -> Result<Vec<tunnel_service::IngressRule>, AppError> {
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    applied_rules(db.list_tunnel_services()?)
}

// 即使同一域名在 Cloudflare 还留有旧记录，未确认应用的端口也不能提前公开。
fn applied_rules(rows: Vec<TunnelService>) -> Result<Vec<tunnel_service::IngressRule>, AppError> {
    let mut rules = Vec::new();
    for s in rows.into_iter().filter(|s| s.routed) {
        let port = u16::try_from(s.port)
            .map_err(|_| AppError::Tunnel(format!("{} 的端口不在可写的范围", s.hostname)))?;
        rules.push(tunnel_service::IngressRule { hostname: s.hostname, port });
    }
    Ok(rules)
}

/// 调用方持有 starting，仅同步已经应用的映射。
fn sync_config_locked(app: &AppHandle, stopped: bool) -> Result<(), AppError> {
    let Some(id) = tunnel_id(app) else { return Ok(()) };
    let rules = ingress_rules(app)?;
    if stopped {
        tunnel_service::write_config(&root(), &id, &rules)?;
        if !rules.is_empty() { start_locked(app)?; }
        return Ok(());
    }
    let was_alive = live_pid(app)?.is_some();
    let root = root();
    tunnel_service::apply_config_change(&root, &id, &rules,
        || if was_alive { kill_process(app) } else { Ok(()) },
        || {
            if was_alive && !rules.is_empty() { start_locked(app)?; }
            Ok(())
        })
}

/// 只将已经登记成功的子域写入运行配置。
///
/// 逐条而非一次：`route dns` 的失败原因（这个 zone 不在这个账号、记录被别人占着）只有子域能对上号，
/// 而且前面几条已经成功了 —— 整批回滚反而会把好的那几条也说不清。停在哪条就报哪条，
/// 已指的保持 `routed`，再点一次只补剩下的。
fn apply_inner(app: &AppHandle, approved: ApprovedTunnel) -> Result<ProvisionDto, AppError> {
    let state = app.state::<AppState>();
    let _guard = state.tunnel.starting.lock().unwrap_or_else(|p| p.into_inner());
    let rows = approved_services(app, &approved)?;
    apply_locked(app, &approved.tunnel_id, &rows)?;
    Ok(provision_inner(app))
}

fn apply_locked(app: &AppHandle, id: &str, rows: &[TunnelService]) -> Result<(), AppError> {
    if rows.is_empty() {
        return Err(AppError::Tunnel(
            "还没有登记要挂出去的本地服务：先添加一项".to_string(),
        ));
    }
    let naked: Vec<_> = rows.iter()
        .filter(|s| s.preset == PRESET_FILESHARE && s.public_password_sha256.is_empty())
        .map(|s| s.hostname.as_str())
        .collect();
    if !naked.is_empty() {
        return Err(AppError::Tunnel(format!(
            "先给「{}」设公网口令——Desko 不把没设口令的服务挂上公网",
            naked.join("」「")
        )));
    }
    sync_public(app)?;
    let result = apply_pending_routes(app, &root(), id, rows);
    // 部分成功时也要把已完成的映射同步给运行中的进程。
    sync_config_locked(app, false)?;
    result
}

fn apply_pending_routes(app: &AppHandle, root: &Path, id: &str, rows: &[TunnelService]) -> Result<(), AppError> {
    for svc in rows.iter().filter(|s| !s.routed) {
        run_cli(root, &tunnel_service::build_route_args(root, id, &svc.hostname))
            .map_err(|e| AppError::Tunnel(format!("{} 没能指到这条隧道：{}", svc.hostname, e)))?;
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
        // 登记期间若映射被修改，旧地址的结果不应覆盖新映射的待应用状态。
        if db.get_tunnel_service(&svc.id)?.is_some_and(|row| row.hostname == svc.hostname && row.port == svc.port) {
            db.set_tunnel_service_routed(&svc.id, true)?;
        }
    }
    Ok(())
}

/// 劈流探测：这条隧道现在有几处在服役。读的是边缘侧的活 connector 列表 ——
/// 本机 DNS 返 fake-IP，进程表也看不见别处的副本，只有这个说真话。
fn probe_inner(app: &AppHandle) -> Result<SplitReport, AppError> {
    let root = root();
    require_authorized(&root)?;
    let id = tunnel_id(app).ok_or_else(|| AppError::Tunnel("还没有隧道可查".to_string()))?;
    let out = run_cli(&root, &tunnel_service::build_info_args(&root, &id))?;
    let live = tunnel_service::live_connectors(&tunnel_service::parse_connectors(&out)?);
    let ours = status_inner(app)?.run.running;
    Ok(tunnel_service::split_report(ours, live.len()))
}

// ── 服务表（一条隧道挂 N 条「公网子域 → 本机端口」）────────────

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ServiceDto {
    pub id: String,
    pub hostname: String,
    pub port: i64,
    pub label: String,
    /// fileshare 时界面才给「口令/只读」那套开关，其余条目 desko 不在请求链路上
    pub preset: String,
    pub routed: bool,
    /// 这一刻本机端口在不在听。列表如实标，不假装"登记了就一定通"
    pub listening: bool,
    /// 公网侧有没有设口令。摘要本身不出后端，界面只需要知道"设过没有"
    pub has_public_password: bool,
    pub public_read_only: bool,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 探活只敲 127.0.0.1 字面量：这台机器的系统解析器对 localhost 返 fake-IP，
/// 用它探活等于每次都被自己骗。
fn port_listening(port: i64) -> bool {
    let Ok(port) = u16::try_from(port) else { return false };
    let addr = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port));
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(250)).is_ok()
}

fn valid_port(port: i64) -> Result<u16, AppError> {
    if !(1..=65535).contains(&port) {
        return Err(AppError::Tunnel("本机端口要写 1 到 65535 之间的数字".to_string()));
    }
    Ok(port as u16)
}

fn service_dto(s: TunnelService) -> ServiceDto {
    let listening = port_listening(s.port);
    let has_public_password = !s.public_password_sha256.is_empty();
    ServiceDto {
        id: s.id,
        hostname: s.hostname,
        port: s.port,
        label: s.label,
        preset: s.preset,
        routed: s.routed,
        listening,
        has_public_password,
        public_read_only: s.public_read_only,
    }
}

fn list_services_inner(app: &AppHandle) -> Result<Vec<ServiceDto>, AppError> {
    let state = app.state::<AppState>();
    let rows = state
        .db
        .lock()
        .map_err(|_| AppError::Database("lock error".to_string()))?
        .list_tunnel_services()?;
    // TCP 探测可能达 250ms/行，放锁后再做，别让主线程在等锁时冻住窗口
    Ok(rows.into_iter().map(service_dto).collect())
}

/// 子域撞车要说清撞的是哪一条：同一份子域名下有两行 ingress，指到哪个端口由 cloudflared 的排序决定
fn require_hostname_free(db: &crate::db::Database, host: &str, except_id: &str) -> Result<(), AppError> {
    if let Some(hit) = db.get_tunnel_service_by_hostname(host)? {
        if hit.id != except_id {
            return Err(AppError::Tunnel(format!(
                "{} 已经挂在「{}」上了，一个子域只能指一个端口",
                host, hit.label
            )));
        }
    }
    Ok(())
}

fn add_service_inner(
    app: &AppHandle,
    raw_host: &str,
    port: i64,
    raw_label: &str,
    preset: &str,
    password: Option<&str>,
) -> Result<Vec<ServiceDto>, AppError> {
    let host = valid_hostname(raw_host)?;
    let port = valid_port(port)?;
    let label = {
        let l = raw_label.trim();
        if l.is_empty() { host.clone() } else { l.to_string() }
    };
    let preset = preset.trim().to_ascii_lowercase();
    let public_password_sha256 = match password.map(str::trim).filter(|s| !s.is_empty()) {
        Some(pw) if preset == PRESET_FILESHARE => {
            valid_public_password(pw)?;
            fileshare_core::auth::sha256_hex(pw)
        }
        Some(_) => return Err(AppError::Tunnel("第三方服务请自行设置访问权限".into())),
        None => String::new(),
    };
    let now = now_ms();
    let row = TunnelService {
        id: uuid::Uuid::new_v4().to_string(),
        hostname: host,
        port: port as i64,
        label,
        preset,
        routed: false,
        public_password_sha256,
        public_read_only: true,
        created_at: now,
        updated_at: now,
    };
    let state = app.state::<AppState>();
    let _guard = state.tunnel.starting.lock().unwrap_or_else(|p| p.into_inner());
    {
        let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
        require_hostname_free(&db, &row.hostname, "")?;
        db.create_tunnel_service(&row)?;
    }
    // 新增映射均为待应用状态，不影响正在运行的连接器。
    sync_public(app)?;
    drop(_guard);
    list_services_inner(app)
}

fn update_service_inner(
    app: &AppHandle,
    id: &str,
    raw_host: &str,
    port: i64,
    raw_label: &str,
) -> Result<Vec<ServiceDto>, AppError> {
    let host = valid_hostname(raw_host)?;
    let port = valid_port(port)?;
    let state = app.state::<AppState>();
    let _guard = state.tunnel.starting.lock().unwrap_or_else(|p| p.into_inner());
    let mut row = {
        let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
        require_hostname_free(&db, &host, id)?;
        db.get_tunnel_service(id)?
            .ok_or_else(|| AppError::Tunnel("这条服务已经不在了".to_string()))?
    };
    let changed = row.hostname != host || row.port != port as i64;
    let restart = changed && row.routed && live_pid(app)?.is_some();
    if restart { kill_process(app)?; }
    row.hostname = host;
    row.port = port as i64;
    let label = raw_label.trim();
    if !label.is_empty() { row.label = label.to_string(); }
    row.updated_at = now_ms();
    state.db.lock().map_err(|_| AppError::Database("lock error".into()))?.update_tunnel_service(&row)?;
    sync_config_locked(app, restart)?;
    sync_public(app)?;
    drop(_guard);
    list_services_inner(app)
}

fn remove_service_inner(app: &AppHandle, id: &str) -> Result<Vec<ServiceDto>, AppError> {
    let state = app.state::<AppState>();
    let _guard = state.tunnel.starting.lock().unwrap_or_else(|p| p.into_inner());
    remove_mapping(&state, id, || {
        let running = live_pid(app)?.is_some();
        if running { kill_process(app)?; }
        Ok(running)
    }, |restart| sync_config_locked(app, restart))?;
    // 删一条要把传输进程的域名白名单一起收窄，否则那个子域虽然不再有人指过来，
    // 进程却还留着"认它"的规矩——第二真相就是这么长出来的
    sync_public(app)?;
    drop(_guard);
    list_services_inner(app)
}

fn remove_mapping(
    state: &AppState, id: &str,
    stop: impl FnOnce() -> Result<bool, AppError>,
    sync: impl FnOnce(bool) -> Result<(), AppError>,
) -> Result<(), AppError> {
    let row = state.db.lock().map_err(|_| AppError::Database("lock error".into()))?
        .get_tunnel_service(id)?;
    let Some(row) = row else { return Ok(()) };
    // 待应用的服务未进入 ingress，删除时不要打断其他服务的连接。
    let restart = row.routed && stop()?;
    state.db.lock().map_err(|_| AppError::Database("lock error".into()))?.delete_tunnel_service(id)?;
    if row.routed { sync(restart)?; }
    Ok(())
}

// ── 公网策略（服务表 → 传输进程的 public 投影）──────────────

/// 服务表 → 传输进程读的那份 `public`。只有 desko 自己起的服务进得来：第三方本机端口
/// 不在我们的请求链路上，把它的子域塞给传输进程等于让它去认领一个不归它的面。
/// 摘要为空下发成 `None`，传输进程对那条整站拒 —— 宁可拒客，也不把裸门端出去。
///
/// 读不到表就当作"没有公网面"：这个投影是局域网传输启动路径顺带要用的，
/// 公网那一侧算不出来不该让本机的服务起不来。
pub fn public_projection(app: &AppHandle) -> Vec<PublicPolicy> {
    let state = app.state::<AppState>();
    let Ok(db) = state.db.lock() else { return Vec::new() };
    let Ok(rows) = db.list_tunnel_services() else { return Vec::new() };
    project_policies(rows)
}

fn project_policies(rows: impl IntoIterator<Item = TunnelService>) -> Vec<PublicPolicy> {
    rows.into_iter()
        .filter(|s| s.preset == PRESET_FILESHARE)
        .map(|s| PublicPolicy {
            hostname: s.hostname,
            password_sha256: (!s.public_password_sha256.is_empty()).then_some(s.public_password_sha256),
            read_only: s.public_read_only,
        })
        .collect()
}

/// 把投影下发给传输进程。跟着 `sync_config` 走：ingress 和 `public` 说的是同一批子域，
/// 两边都落完才算一次变更写完
fn sync_public(app: &AppHandle) -> Result<(), AppError> {
    crate::commands::fileshare::write_public_policies(app, public_projection(app))
}

/// 公网口令下限拦一道：长度、字符多样性、整串命中常见弱口令表、单调 ±1 序列。
/// 只做"整串"判断，不做子串匹配——那会把正常口令连带判死，给用户添堵而不是添锁
fn valid_public_password(pw: &str) -> Result<(), AppError> {
    let chars: Vec<char> = pw.chars().collect();
    let len = chars.len();
    if len < PUBLIC_PW_MIN || len > PUBLIC_PW_MAX {
        return Err(AppError::Tunnel(format!(
            "公网口令要 {} 到 {} 个字符，当前 {} 个",
            PUBLIC_PW_MIN, PUBLIC_PW_MAX, len
        )));
    }
    if WEAK_PUBLIC_PASSWORDS.contains(&pw.to_ascii_lowercase().as_str()) {
        return Err(AppError::Tunnel("这个口令太常见，公网侧挡不住脚本".to_string()));
    }
    if chars.iter().collect::<std::collections::HashSet<_>>().len() < 4 {
        return Err(AppError::Tunnel("公网口令至少要有 4 种不同的字符".to_string()));
    }
    let stepped = chars.windows(2).all(|w| {
        let d = w[1] as i32 - w[0] as i32;
        d == 1 || d == -1
    });
    if stepped {
        return Err(AppError::Tunnel("连续或重复的数字（如 12345678）在公网侧形同未设置".to_string()));
    }
    Ok(())
}

/// 一条服务一份公网设置。口令留空 = 不改口令、只动只读位——摘要不回前端，
/// 界面上没有"当前口令"可供原样提交，这是同一个原因
fn set_service_policy_inner(
    app: &AppHandle,
    id: &str,
    raw_password: &str,
    read_only: bool,
) -> Result<Vec<ServiceDto>, AppError> {
    let pw = raw_password.trim();
    if !pw.is_empty() {
        valid_public_password(pw)?;
    }
    let replacement = (!pw.is_empty()).then(|| fileshare_core::auth::sha256_hex(pw));
    let state = app.state::<AppState>();
    let _guard = state.tunnel.starting.lock().unwrap_or_else(|p| p.into_inner());
    {
        let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
        let row = db
            .get_tunnel_service(id)?
            .ok_or_else(|| AppError::Tunnel("这条服务已经不在了".to_string()))?;
        if row.preset != PRESET_FILESHARE {
            return Err(AppError::Tunnel(format!(
                "「{}」是本机别的服务，Desko 不在它的请求链路上，设不了公网策略",
                row.label
            )));
        }
        let digest = replacement.unwrap_or_else(|| row.public_password_sha256.clone());
        if digest.is_empty() {
            return Err(AppError::Tunnel(
                "公网侧必须有口令：这条门直接对着外面".to_string(),
            ));
        }
        db.set_tunnel_service_policy(id, &digest, read_only)?;
    }
    sync_public(app)?;
    drop(_guard);
    list_services_inner(app)
}

/// 撤销本机授权：停进程、收在途授权子进程、删掉本地凭据材料。
/// 保留 META 隧道记录与服务表——同一账号重新授权后可走 `fetch_credentials` 恢复。
fn clear_credentials(root: &Path, id: Option<&str>) -> Result<(), AppError> {
    let mut paths = vec![tunnel_service::cert_path(root), tunnel_service::fallback_cert_path(root),
        tunnel_service::secret_dir(root).join(STAGED_CREDS)];
    if let Some(id) = id { paths.push(tunnel_service::creds_path(root, id)); }
    for path in paths {
        match std::fs::remove_file(path) {
            Ok(()) => {},
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(AppError::Tunnel(format!("删除本机授权凭据失败: {error}"))),
        }
    }
    Ok(())
}

fn revoke_inner(app: &AppHandle) -> Result<ProvisionDto, AppError> {
    let state = app.state::<AppState>();
    let _guard = state.tunnel.starting.lock().unwrap_or_else(|p| p.into_inner());
    // 先收在途授权：避免删完凭据后浏览器回调又写回一份
    if let Some(proc) = take_login(app) {
        tunnel_service::kill_child(proc.child);
    }
    // 停隧道并清运行时痕迹；不停就删凭据是最坏的那种"已撤销却还在公网面亮着"
    kill_process(app)?;
    let root = root();
    #[cfg(windows)]
    runner::set_background(&root, None, false)?;

    clear_credentials(&root, tunnel_id(app).as_deref())?;
    Ok(provision_inner(app))
}

// ── 命令 ─────────────────────────────────────────────────────

/// 现在处到哪一步。只由本机凭据、隧道 ID、凭据文件与子域记录推导，不碰远端。
#[tauri::command]
pub async fn tunnel_provision_status(app: AppHandle) -> Result<ProvisionDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || provision_inner(&app))
        .await
        .map_err(|e| AppError::Tunnel(format!("读取进度失败: {}", e)))
}

/// 起授权。它会自己拉浏览器并阻塞等回调，所以这里的返回不代表授权已完成 ——
/// 完成与否只看 `tunnel_login_status` / `tunnel_provision_status`。
#[tauri::command]
pub async fn tunnel_login_start(app: AppHandle) -> Result<LoginDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || login_start_inner(&app))
        .await
        .map_err(|e| AppError::Tunnel(format!("授权任务失败: {}", e)))?
}

#[tauri::command]
pub async fn tunnel_login_status(app: AppHandle) -> Result<LoginDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || login_status_inner(&app))
        .await
        .map_err(|e| AppError::Tunnel(format!("读取授权状态失败: {}", e)))
}

#[tauri::command]
pub async fn tunnel_authorized_domain(app: AppHandle) -> Result<crate::services::tunnel_domain_service::DomainDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        login_status_inner(&app);
        crate::services::tunnel_domain_service::authorized_domain(&root())
    }).await.map_err(|e| AppError::Tunnel(format!("读取主域名任务失败: {e}")))?
}

#[tauri::command]
pub async fn tunnel_login_cancel(app: AppHandle) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(proc) = take_login(&app) {
            tunnel_service::kill_child(proc.child);
        }
        Ok(())
    })
    .await
    .map_err(|e| AppError::Tunnel(format!("取消授权失败: {}", e)))?
}

/// 按名建隧道；本机已有记录时只补本机缺的那一格。
/// `adopt = true` 只来自界面上那句"确认那条就是本机"的显式选择。
#[tauri::command]
pub async fn tunnel_ensure_tunnel(
    name: String,
    adopt: bool,
    app: AppHandle,
) -> Result<ProvisionDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || ensure_tunnel_inner(&app, &name, adopt))
        .await
        .map_err(|e| AppError::Tunnel(format!("建隧道任务失败: {}", e)))?
}

/// 把服务表推到公网：重写配置 + 逐条登记子域。带覆盖语义，重复点不会产生第二份记录。
#[tauri::command]
pub async fn tunnel_apply(approved: ApprovedTunnel, app: AppHandle) -> Result<ProvisionDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || apply_inner(&app, approved))
        .await
        .map_err(|e| AppError::Tunnel(format!("应用服务失败: {}", e)))?
}

/// 劈流探测：这条隧道现在有几处在服役。
#[tauri::command]
pub async fn tunnel_probe_connectors(app: AppHandle) -> Result<SplitReport, AppError> {
    tauri::async_runtime::spawn_blocking(move || probe_inner(&app))
        .await
        .map_err(|e| AppError::Tunnel(format!("探测任务失败: {}", e)))?
}

#[tauri::command]
pub async fn tunnel_binary_status() -> Result<BinaryDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || tunnel_service::binary_status(&root()))
        .await
        .map_err(|e| AppError::Tunnel(format!("读取程序状态失败: {}", e)))
}

#[tauri::command]
pub async fn tunnel_fetch_binary() -> Result<BinaryDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = root();
        tunnel_service::ensure_binary(&root)?;
        Ok(tunnel_service::binary_status(&root))
    })
    .await
    .map_err(|e| AppError::Tunnel(format!("获取任务失败: {}", e)))?
}

#[tauri::command]
pub async fn tunnel_status(app: AppHandle) -> Result<StatusDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || status_inner(&app))
        .await
        .map_err(|e| AppError::Tunnel(format!("读取运行状态失败: {}", e)))?
}

#[tauri::command]
pub async fn tunnel_start(approved: ApprovedTunnel, app: AppHandle) -> Result<StatusDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || start_inner(&app, approved))
        .await
        .map_err(|e| AppError::Tunnel(format!("启动任务失败: {}", e)))?
}

/// 停当前会话的隧道。设置总开关（入口显隐）不在这里动，与局域网传输同一套语义
#[tauri::command]
pub async fn tunnel_stop(app: AppHandle) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _guard = state.tunnel.starting.lock().unwrap_or_else(|p| p.into_inner());
        kill_process(&app)
    })
    .await
    .map_err(|e| AppError::Tunnel(format!("停止隧道失败: {}", e)))?
}

/// 撤销本机授权。只删本地凭据材料，远端隧道与 DNS 记录不动（见文档"不做：远端资源回收"）。
#[tauri::command]
pub async fn tunnel_revoke(app: AppHandle) -> Result<ProvisionDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || revoke_inner(&app))
        .await
        .map_err(|e| AppError::Tunnel(format!("撤销授权失败: {}", e)))?
}

/// 服务列表：每条附带"本机这个端口此刻在不在听"。探测要连 TCP，放 async 别冻窗口。
#[tauri::command]
pub async fn tunnel_list_services(app: AppHandle) -> Result<Vec<ServiceDto>, AppError> {
    tauri::async_runtime::spawn_blocking(move || list_services_inner(&app))
        .await
        .map_err(|e| AppError::Tunnel(format!("读取服务列表失败: {}", e)))?
}

#[tauri::command]
pub async fn tunnel_add_service(
    hostname: String,
    port: i64,
    label: String,
    preset: String,
    password: Option<String>,
    app: AppHandle,
) -> Result<Vec<ServiceDto>, AppError> {
    tauri::async_runtime::spawn_blocking(move || add_service_inner(&app, &hostname, port, &label, &preset, password.as_deref()))
        .await
        .map_err(|e| AppError::Tunnel(format!("登记服务失败: {}", e)))?
}

#[tauri::command]
pub async fn tunnel_update_service(
    id: String,
    hostname: String,
    port: i64,
    label: String,
    app: AppHandle,
) -> Result<Vec<ServiceDto>, AppError> {
    tauri::async_runtime::spawn_blocking(move || update_service_inner(&app, &id, &hostname, port, &label))
        .await
        .map_err(|e| AppError::Tunnel(format!("修改服务失败: {}", e)))?
}

/// 删掉一条服务只是本机的事：远端的 DNS 记录和隧道本身都不动（见文档"不做：远端资源回收"）。
#[tauri::command]
pub async fn tunnel_remove_service(id: String, app: AppHandle) -> Result<Vec<ServiceDto>, AppError> {
    tauri::async_runtime::spawn_blocking(move || remove_service_inner(&app, &id))
        .await
        .map_err(|e| AppError::Tunnel(format!("移除服务失败: {}", e)))?
}

/// 设一条服务的公网策略（口令 + 只读）。口令留空表示不改口令、只动只读位；
/// 这条服务还没设过口令时留空会被拒。改完即下发，服务进程一个轮询周期内生效。
#[tauri::command]
pub async fn tunnel_set_service_policy(
    id: String,
    password: String,
    read_only: bool,
    app: AppHandle,
) -> Result<Vec<ServiceDto>, AppError> {
    tauri::async_runtime::spawn_blocking(move || set_service_policy_inner(&app, &id, &password, read_only))
        .await
        .map_err(|e| AppError::Tunnel(format!("保存公网设置失败: {}", e)))?
}

// 仅桌面端有权列出进程或改变隧道退出行为，不经 Web 桥接。
#[cfg(windows)]
fn require_local_access(app: &AppHandle) -> Result<(), AppError> {
    let state = app.state::<AppState>();
    if state.master_key.lock().map_err(|_| AppError::NotUnlocked)?.is_none() {
        return Err(AppError::NotUnlocked);
    }
    if meta_get(app, "tunnel_enabled").as_deref() != Some("true") {
        return Err(AppError::Tunnel("请先启用内网穿透".into()));
    }
    Ok(())
}

#[tauri::command]
pub async fn tunnel_set_background(app: AppHandle, enabled: bool) -> Result<StatusDto, AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(windows)]
        {
            let state = app.state::<AppState>();
            let _guard = state.tunnel.starting.lock().unwrap_or_else(|p| p.into_inner());
            require_local_access(&app)?;
            let mut live = live_process(&state.tunnel)?;
            runner::set_background(&root(), live.as_mut(), enabled)?;
            drop(live);
            status_inner(&app)
        }
        #[cfg(not(windows))]
        {
            let _ = (app, enabled);
            Err(AppError::Tunnel("独立运行仅在 Windows 可用".into()))
        }
    }).await.map_err(|e| AppError::Tunnel(format!("设置独立运行失败：{e}")))?
}

#[tauri::command]
pub async fn tunnel_discover_ports(app: AppHandle) -> Result<serde_json::Value, AppError> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            require_local_access(&app)?;
            tunnel_service::ports::list().map(|rows| serde_json::json!(rows))
        })
        .await.map_err(|e| AppError::Tunnel(format!("读取本机监听端口失败：{e}")))?
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Ok(serde_json::json!([]))
    }
}

pub fn stop_for_exit(app: &AppHandle) {
    if !background() {
        let _ = kill_process(app);
    }
    if let Some(proc) = take_login(app) {
        tunnel_service::kill_child(proc.child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_recovers_its_own_staged_certificate_after_restart_and_revoke_clears_both_locations() {
        let root = std::env::temp_dir().join(format!("desko-login-restart-{}", uuid::Uuid::new_v4()));
        let fallback = tunnel_service::fallback_cert_path(&root);
        std::fs::create_dir_all(fallback.parent().unwrap()).unwrap();
        std::fs::write(&fallback, "our-cert").unwrap();
        assert_eq!(login_status(&root, &TunnelState::default()).state, "authorized");
        assert!(!fallback.exists());
        assert_eq!(std::fs::read_to_string(tunnel_service::cert_path(&root)).unwrap(), "our-cert");
        // 撤销时暂存目录也必须清理，否则下一轮状态查询会把授权恢复回来。
        std::fs::write(&fallback, "our-cert").unwrap();
        clear_credentials(&root, None).unwrap();
        assert!(!fallback.exists());
        assert_eq!(login_status(&root, &TunnelState::default()).state, "idle");
        clear_credentials(&root, None).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    fn begin_mock_login(mode: &str) -> (PathBuf, Arc<TunnelState>) {
        let root = std::env::temp_dir().join(format!("desko-login-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let state = Arc::new(TunnelState::default());
        let job = ProcessJob::new().unwrap();
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../scripts/mock-cloudflared.mjs");
        let mut args = vec![script.display().to_string()];
        args.extend(tunnel_service::build_login_args(&root));
        let mut envs = tunnel_service::build_login_envs(&root);
        envs.extend([
            ("DESKO_MOCK_STATE".into(), root.display().to_string()),
            ("DESKO_MOCK_LOGIN".into(), mode.into()),
            ("DESKO_MOCK_DELAY".into(), "600".into()),
        ]);
        let envs: Vec<_> = envs.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect();
        let (child, stdout) = tunnel_service::spawn_login(Path::new("node"), &args, &envs, &job).unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        let worker_root = root.clone();
        let worker_state = Arc::clone(&state);
        std::thread::spawn(move || {
            let result = track_login(&worker_root, &worker_state, child, stdout, job);
            let _ = send.send(result);
        });
        let dto = receive.recv_timeout(std::time::Duration::from_secs(3))
            .expect("授权进程登记后必须返回，不能持有 login 锁重入状态读取").unwrap();
        assert_eq!(dto.state, "waiting");
        (root, state)
    }

    #[test]
    fn login_start_returns_and_waiting_login_can_be_polled_and_cancelled() {
        let (root, state) = begin_mock_login("never");
        assert_eq!(login_status(&root, &state).state, "waiting");
        let proc = take_login_state(&state).expect("取消必须能取走授权进程");
        tunnel_service::kill_child(proc.child);
        drop(proc._job);
        assert_eq!(login_status(&root, &state).state, "idle");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn browser_authorization_is_adopted_and_repeated_polls_return_authorized() {
        let (root, state) = begin_mock_login("write-home");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if login_status(&root, &state).state == "authorized" { break; }
            assert!(std::time::Instant::now() < deadline, "浏览器授权完成后应领取凭据");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(tunnel_service::cert_path(&root).exists());
        assert!(!tunnel_service::fallback_cert_path(&root).exists());
        assert!(state.login.try_lock().unwrap().is_none());
        assert_eq!(login_status(&root, &state).state, "authorized");
        std::fs::remove_dir_all(root).unwrap();
    }

    fn row(preset: &str, host: &str, digest: &str, read_only: bool) -> TunnelService {
        TunnelService {
            id: host.to_string(),
            hostname: host.to_string(),
            port: 8421,
            label: host.to_string(),
            preset: preset.to_string(),
            routed: true,
            public_password_sha256: digest.to_string(),
            public_read_only: read_only,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn pending_ports_stay_out_of_the_running_config() {
        let mut pending = row("", "old.example.com", "", true);
        pending.routed = false;
        let rules = applied_rules(vec![row("", "ok.example.com", "", true), pending]).unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].hostname, "ok.example.com");
    }

    #[test]
    fn approval_requires_current_routes_and_both_local_credentials() {
        let root = std::env::temp_dir().join(format!("desko-approval-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(tunnel_service::secret_dir(&root)).unwrap();
        std::fs::write(tunnel_service::cert_path(&root), "certificate").unwrap();
        let approved: ApprovedTunnel = serde_json::from_value(serde_json::json!({
            "tunnelId": "tunnel-a",
            "services": [{
                "id": "docs.example.com", "hostname": "docs.example.com", "port": 8421,
                "label": "docs.example.com", "preset": "", "routed": false,
                "listening": true, "hasPublicPassword": false, "publicReadOnly": true
            }]
        })).unwrap();
        let mut rows = vec![row("", "docs.example.com", "", true)];
        rows[0].routed = false;
        let check = |rows: &[TunnelService]| validate_approval(&root, "tunnel-a", rows, &approved);
        assert!(check(&rows).unwrap_err().user_message().contains("缺少隧道凭据"));
        std::fs::write(tunnel_service::creds_path(&root, "tunnel-a"), "credentials").unwrap();
        check(&rows).unwrap();
        assert!(validate_approval(&root, "tunnel-b", &rows, &approved).is_err());
        for changed in [
            TunnelService { hostname: "new.example.com".into(), ..rows[0].clone() },
            TunnelService { port: 9000, ..rows[0].clone() },
            TunnelService { routed: true, ..rows[0].clone() },
            TunnelService { public_read_only: false, ..rows[0].clone() },
        ] {
            assert!(check(&[changed]).unwrap_err().user_message().contains("重新核对"));
        }
        rows.push(row("", "new.example.com", "", true));
        assert!(check(&rows).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn removing_pending_service_leaves_active_connector_untouched() {
        let state = crate::test_state();
        let live = row("", "live.example.com", "", true);
        let mut pending = row("", "pending.example.com", "", true);
        pending.routed = false;
        {
            let db = state.db.lock().unwrap();
            db.create_tunnel_service(&live).unwrap();
            db.create_tunnel_service(&pending).unwrap();
        }
        remove_mapping(&state, &pending.id,
            || panic!("待应用映射不应停止连接器"),
            |_| panic!("待应用映射不应重写运行配置")).unwrap();
        let rows = state.db.lock().unwrap().list_tunnel_services().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, live.id);

        // 已应用的服务仍须在删除前停进程，停止失败时保留记录。
        let result = remove_mapping(&state, &live.id,
            || Err(AppError::Tunnel("停止失败".into())),
            |_| panic!("停止失败不应继续同步"));
        assert!(result.is_err());
        assert!(state.db.lock().unwrap().get_tunnel_service(&live.id).unwrap().is_some());
    }

    #[test]
    fn third_party_rows_never_reach_the_sidecar() {
        // 传输进程只该认领自己那条面：把别家子域下发过去，等于让它去答一个不归它的 Host
        let got = project_policies(vec![
            row(PRESET_FILESHARE, "files.example.com", "abcd", true),
            row("", "dbg.example.com", "abcd", false),
        ]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].hostname, "files.example.com");
        assert_eq!(got[0].password_sha256.as_deref(), Some("abcd"));
        assert!(got[0].read_only);
    }

    #[test]
    fn a_row_without_a_password_is_still_sent_but_as_none() {
        // 这条不送也会被当成陌生域名拒掉，但那样来客读到的是"这个域名不归我"；
        // 如实送一条 None 过去，拒的才是那句说得清的话：这条还没设公网口令
        let got = project_policies(vec![row(PRESET_FILESHARE, "naked.example.com", "", false)]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].password_sha256, None);
    }

    #[test]
    fn weak_public_passwords_are_refused() {
        for bad in [
            "sesame", // 太短
            "Password", // 常见表
            "aaaaaaaa", // 一种字符
            "12345678", // 顺子，也在常见表里
            "abcdefgh", // 顺子
            "87654321", // 倒子
        ] {
            assert!(valid_public_password(bad).is_err(), "{bad} 不该过");
        }
        assert!(valid_public_password("tr0ubador-9").is_ok());
        assert!(valid_public_password(&"k".repeat(65)).is_err(), "上限也要拦");
    }
}
