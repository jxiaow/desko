use crate::services::codex_bridge::environment::{capture, capture_with_input, environments};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Child, Command},
    time::Duration,
};
#[cfg(windows)]
#[path = "windows.rs"]
mod windows;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Target {
    Windows,
    Wsl { distro: String },
}

impl Target {
    fn wsl_distro(&self) -> Result<&str, String> {
        let Self::Wsl { distro } = self else {
            return Err("请选择 WSL 发行版".into());
        };
        if distro.is_empty()
            || distro.starts_with('-')
            || distro.contains(['\n', '\r', '\0'])
            || distro.len() > 256
        {
            return Err("WSL 发行版名称无效".into());
        }
        Ok(distro)
    }

    fn wsl_args(&self, action: &str) -> Result<Vec<OsString>, String> {
        let distro = self.wsl_distro()?;
        Ok([
            "--distribution",
            distro,
            "--cd",
            "~",
            "--exec",
            "bash",
            "-lc",
            "exec python3 -I -c \"$1\" \"$2\"",
            "desko-agy",
            include_str!("wsl.py"),
            action,
        ]
        .into_iter()
        .map(Into::into)
        .collect())
    }

    #[cfg(windows)]
    pub fn open_login(&self) -> Result<LoginSession, String> {
        use std::process::Stdio;

        let id = uuid::Uuid::new_v4().to_string();
        let base = quota_root(&crate::paths::profile_root());
        std::fs::create_dir_all(&base).map_err(|_| "无法创建 AGY 临时登录目录")?;
        let path = base.join(&id);
        std::fs::create_dir(&path).map_err(|_| "无法创建 AGY 临时登录目录")?;
        let home = QuotaHome(path);
        let mut command = match self {
            Self::Windows => {
                let mut command = background(&native_bin()?);
                command.arg("login")
                    .env("HOME", &home.0)
                    .env("USERPROFILE", &home.0)
                    .env("GEMINI_HOME", home.0.join(".gemini"))
                    .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1")
                    .env_remove("AGY_CLI_NONINTERACTIVE_HEADLESS");
                windows::apply_system_proxy(&mut command);
                command
            }
            Self::Wsl { .. } => {
                let mut command = background(Path::new("wsl.exe"));
                command.args([
                    "--distribution", self.wsl_distro()?, "--cd", "~", "--exec", "bash", "-lc",
                    include_str!("wsl_login.sh"), "desko-agy",
                ]).arg(&home.0);
                command
            }
        };
        for name in ["GEMINI_API_KEY", "GOOGLE_API_KEY", "GOOGLE_APPLICATION_CREDENTIALS", "AGY_ADC_AUTH"] {
            command.env_remove(name);
        }
        let child = command.current_dir(&home.0)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn()
            .map_err(|_| "无法启动 AGY 浏览器授权")?;
        Ok(LoginSession { id, child, home, browser_opened: false })
    }

    #[cfg(not(windows))]
    pub fn open_login(&self) -> Result<LoginSession, String> {
        Err("AGY 登录需要 Windows 桌面版 Desko".into())
    }

    fn wsl(&self, action: &str, input: Option<&Value>) -> Result<Value, String> {
        let mut command = background(Path::new("wsl.exe"));
        command.args(self.wsl_args(action)?);
        let bytes = input
            .map(serde_json::to_vec)
            .transpose()
            .map_err(|_| "无法为 WSL 准备 AGY 请求")?;
        let (output, success) = capture_with_input(command, Duration::from_secs(45), bytes)?;
        if !success {
            return Err("无法执行 WSL AGY 操作，请检查发行版、Bash 和 Python 3".into());
        }
        let line = output
            .split(|byte| *byte == b'\n')
            .rev()
            .find(|line| line.first() == Some(&b'{'))
            .ok_or("WSL 没有返回 AGY 状态，请检查发行版、Bash 和 Python 3")?;
        let result: Value = serde_json::from_slice(line).map_err(|_| "无法读取 WSL AGY 状态")?;
        if let Some(error) = result["error"].as_str() {
            return Err(error.into());
        }
        Ok(result)
    }

    pub fn status(&self) -> Result<Value, String> {
        match self {
            Self::Wsl { .. } => self.wsl("status", None),
            Self::Windows => native_status(),
        }
    }

    pub fn status_for_display(&self, background: bool) -> Result<Value, String> {
        if background && matches!(self, Self::Windows) && native_bin().is_err() {
            return Ok(json!({"version": "", "credential": null}));
        }
        self.status()
    }

    pub fn history_root(&self) -> Result<PathBuf, String> {
        match self {
            Self::Windows => Ok(gemini_home()?.join("antigravity-cli")),
            Self::Wsl { distro } => {
                if distro.contains(['/', '\\', ':']) || matches!(distro.as_str(), "." | "..") {
                    return Err("无效的 WSL 发行版".into());
                }
                let result = self.wsl("historyRoot", None)?;
                let root = result["path"]
                    .as_str()
                    .and_then(|path| path.strip_prefix('/'))
                    .filter(|path| {
                        !path.contains(['\\', ':'])
                            && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
                    })
                    .ok_or("无法读取 WSL AGY 数据目录")?;
                Ok(PathBuf::from(format!(r"\\wsl.localhost\{distro}"))
                    .join(root.replace('/', "\\")))
            }
        }
    }

    pub fn switch(&self, credential: &Value) -> Result<(), String> {
        match self {
            Self::Wsl { .. } => self.wsl("switch", Some(credential)).map(|_| ()),
            Self::Windows => native_switch(credential),
        }
    }

    pub fn quota(&self, account: &super::Account) -> Result<Value, String> {
        self.quota_for_credential(&account.id, &account.email, &account.credential)
    }

    pub fn quota_for_credential(&self, id: &str, email: &str, credential: &Value) -> Result<Value, String> {
        match self {
            Self::Wsl { .. } => self.wsl(
                "quota",
                Some(&json!({"id": id, "credential": credential})),
            ),
            Self::Windows => native_quota(id, email, credential),
        }
    }
}

pub fn targets() -> Value {
    environments()
}

pub fn account_targets(background: bool) -> Value {
    let mut inventory = if background { json!({"distros": []}) } else { targets() };
    match running_targets() {
        Ok(running) => {
            if background {
                inventory["distros"] = json!(running);
            }
            inventory["runningDistros"] = json!(running);
        }
        Err(error) => {
            inventory["runningDistros"] = json!([]);
            inventory["wslError"] = json!(error);
        }
    }
    inventory
}

pub fn running_targets() -> Result<Vec<String>, String> {
    if !cfg!(windows) {
        return Ok(Vec::new());
    }
    let mut command = background(Path::new("wsl.exe"));
    command.args(["--list", "--running", "--quiet"]);
    let (output, success) = capture(command, Duration::from_secs(10))?;
    if !success {
        return Err("未能读取运行中的 WSL 发行版".into());
    }
    Ok(crate::services::codex_bridge::environment::distro_names(&output))
}

fn background(program: &Path) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command.env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    command
}

fn native_bin() -> Result<PathBuf, String> {
    if !cfg!(windows) {
        return Err("Windows 原生 AGY 需要 Windows 桌面版 Desko".into());
    }
    let installed = std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("agy/bin"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    installed
        .into_iter()
        .chain(std::env::split_paths(&path))
        .map(|dir| dir.join("agy.exe"))
        .find(|path| path.is_absolute() && path.is_file())
        .ok_or_else(|| "未找到 Windows 原生 AGY CLI".into())
}

fn gemini_home() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("GEMINI_HOME").filter(|v| !v.is_empty()) {
        return Ok(path.into());
    }
    std::env::var_os("USERPROFILE")
        .map(|path| PathBuf::from(path).join(".gemini"))
        .ok_or_else(|| "无法定位 Windows 用户目录".into())
}

fn file_only() -> bool {
    std::env::var_os("AGY_CLI_FORCE_FILE_TOKEN_STORAGE").as_deref()
        == Some(std::ffi::OsStr::new("1"))
}

fn native_status() -> Result<Value, String> {
    let mut command = background(&native_bin()?);
    command.arg("--version");
    let (version, success) = capture(command, Duration::from_secs(8))?;
    if !success {
        return Err("无法读取 Windows AGY 版本".into());
    }
    #[cfg(windows)]
    let keyring = if file_only() { None } else { windows::read()? };
    #[cfg(not(windows))]
    let keyring: Option<String> = None;
    let preferred = match keyring {
        Some(credential) => Some(credential),
        None => super::read_file(&gemini_home()?.join(super::TOKEN_PATH))?,
    };
    let credential = preferred
        .map(|data| serde_json::from_str::<Value>(&data))
        .transpose()
        .map_err(|_| "Windows AGY 凭据格式无效")?;
    Ok(json!({"version": String::from_utf8_lossy(&version).trim(), "credential": credential}))
}

#[cfg(windows)]
fn native_switch(credential: &Value) -> Result<(), String> {
    let exe = native_bin()?;
    let mut tasklist = background(Path::new("tasklist.exe"));
    tasklist.args(["/FI", "IMAGENAME eq agy.exe", "/FO", "CSV", "/NH"]);
    let (processes, success) = capture(tasklist, Duration::from_secs(8))?;
    if !success {
        return Err("无法确认 Windows AGY 是否已退出".into());
    }
    if String::from_utf8_lossy(&processes)
        .to_ascii_lowercase()
        .contains("\"agy.exe\"")
    {
        return Err("请先退出 Windows 上运行中的 AGY 会话".into());
    }

    use codex_core::modules::atomic_write::{
        remove_file_locked, write_secret_string_atomic as write,
    };
    let path = gemini_home()?.join(super::TOKEN_PATH);
    let file = super::read_file(&path)?;
    let use_keyring = !file_only();
    let system = if use_keyring { windows::read()? } else { None };
    let serialized = serde_json::to_string(credential).map_err(|_| "AGY 凭据格式无效")?;
    if use_keyring {
        windows::write(Some(&serialized))?;
    }
    let update = (|| -> Result<(), String> {
        write(&path, &serialized)?;
        if (use_keyring && windows::read()?.as_deref() != Some(serialized.as_str()))
            || super::read_file(&path)?.as_deref() != Some(serialized.as_str())
        {
            return Err("Windows AGY 凭据回读与目标账号不符".into());
        }
        let mut help = background(&exe);
        help.arg("--help");
        let (output, _) = capture(help, Duration::from_secs(8))?;
        let can_check_identity = String::from_utf8_lossy(&output)
            .lines()
            .any(|line| line.split_whitespace().next() == Some("login"));
        if can_check_identity {
            let mut command = background(&exe);
            command.args(["login", "--status"]);
            let (output, success) = capture(command, Duration::from_secs(8))?;
            let email = super::email(credential).ok_or("缺少目标账号身份")?;
            let confirmed = String::from_utf8_lossy(&output).lines().any(|line| {
                line.trim()
                    .strip_prefix("Signed in as ")
                    .and_then(|tail| tail.split_whitespace().next())
                    .is_some_and(|found| found.eq_ignore_ascii_case(&email))
            });
            if !success || !confirmed {
                return Err("Windows AGY 未确认目标账号".into());
            }
        }
        Ok(())
    })();
    if let Err(error) = update {
        let restore = match super::read_file(&path) {
            Ok(current) if current.as_deref() == Some(serialized.as_str()) => match file {
                Some(previous) => write(&path, &previous),
                None => remove_file_locked(&path).map(|_| ()),
            },
            Ok(current) if current == file => Ok(()),
            _ => Err("登录文件已发生其他改动".to_owned()),
        };
        let restore_system = if !use_keyring {
            Ok(())
        } else {
            match windows::read() {
                Ok(current) if current.as_deref() == Some(serialized.as_str()) => {
                    windows::write(system.as_deref())
                }
                Ok(current) if current == system => Ok(()),
                _ => Err("系统凭据已发生其他改动".to_owned()),
            }
        };
        if restore.is_err() || restore_system.is_err() {
            return Err(format!(
                "{error}。部分 Windows 凭据未能恢复，请检查 AGY 登录状态"
            ));
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(not(windows))]
fn native_switch(_credential: &Value) -> Result<(), String> {
    Err("Windows 原生 AGY 需要 Windows 桌面版 Desko".into())
}

fn quota_base() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|root| PathBuf::from(root).join("Desko").join("agy-quota"))
}

fn quota_root(profile: &Path) -> PathBuf {
    quota_base()
        .and_then(|root| profile.file_name().map(|name| root.join(name)))
        .unwrap_or_else(|| profile.join("agy-quota"))
}

fn clean_quota_children(root: &Path, prefix: &str) -> std::io::Result<()> {
    match std::fs::symlink_metadata(root) {
        Ok(metadata) if !metadata.is_dir() => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let mut cleanup_error = None;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let valid = name.to_str().and_then(|name| name.strip_prefix(prefix))
            .is_some_and(|id| id.len() == 36 && uuid::Uuid::parse_str(id).is_ok());
        if valid && entry.file_type()?.is_dir() {
            if let Err(error) = std::fs::remove_dir_all(entry.path()) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    cleanup_error.get_or_insert(error);
                }
            }
        }
    }
    cleanup_error.map_or(Ok(()), Err)
}

pub(crate) fn clean_quota_homes(profile: &Path) -> Result<(), String> {
    clean_quota_children(profile, ".agy-")
        .and_then(|_| clean_quota_children(&quota_root(profile), ""))
        .map_err(|error| format!("无法清理 AGY 临时凭据：{error}"))
}

pub(crate) fn clean_startup_quota_homes(profiles: &Path) {
    // Include profiles that are no longer active or have already been removed.
    for (base, prefix) in [(Some(profiles.to_path_buf()), ".agy-"), (quota_base(), "")] {
        let Some(base) = base else { continue };
        for entry in std::fs::read_dir(base).into_iter().flatten().flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let result = if prefix.is_empty() {
                clean_quota_children(&entry.path(), "")
            } else {
                clean_quota_children(&entry.path(), prefix)
                    .and_then(|_| clean_quota_children(&entry.path().join("agy-quota"), ""))
            };
            if let Err(error) = result {
                eprintln!("无法清理 AGY 临时凭据：{error}");
            }
        }
    }
}

struct QuotaHome(PathBuf);
impl Drop for QuotaHome {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!("无法清理 AGY 临时凭据：{error}");
            }
        }
    }
}

pub struct LoginSession {
    pub id: String,
    child: Child,
    home: QuotaHome,
    browser_opened: bool,
}

impl LoginSession {
    pub fn ready(&mut self) -> Result<bool, String> {
        match self.child.try_wait().map_err(|_| "无法读取 AGY 登录状态")? {
            Some(status) if status.success() => return Ok(true),
            Some(_) => return Err("AGY 授权未完成，请重新打开登录".into()),
            None => {}
        }
        if !self.browser_opened {
            if let Some(value) = super::read_file(&self.home.0.join("browser-url"))? {
                let url = reqwest::Url::parse(value.trim()).map_err(|_| "无法解析 AGY 授权地址")?;
                if url.scheme() != "https" || url.host_str() != Some("accounts.google.com")
                    || !url.username().is_empty() || url.password().is_some()
                    || url.port().is_some() || !url.path().starts_with("/o/oauth2/")
                {
                    return Err("AGY 返回了意外的授权地址".into());
                }
                open::that(url.as_str()).map_err(|_| "无法打开默认浏览器")?;
                self.browser_opened = true;
            }
        }
        Ok(false)
    }

    pub fn credential(&mut self) -> Result<Value, String> {
        if !self.ready()? {
            return Err("请先在浏览器完成授权".into());
        }
        let path = self.home.0.join(".gemini").join(super::TOKEN_PATH);
        let credential = super::read_file(&path)?.ok_or("AGY 未生成隔离登录凭据，请重新登录")?;
        serde_json::from_str(&credential).map_err(|_| "AGY 登录凭据格式无效".into())
    }
}

impl Drop for LoginSession {
    fn drop(&mut self) {
        if self.child.try_wait().is_ok_and(|status| status.is_none()) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn native_quota(id: &str, email: &str, credential: &Value) -> Result<Value, String> {
    let exe = native_bin()?;
    let root =
        QuotaHome(quota_root(&crate::paths::profile_root()).join(uuid::Uuid::new_v4().to_string()));
    let gemini = root.0.join(".gemini");
    let token = gemini.join(super::TOKEN_PATH);
    let install = gemini.join("antigravity-cli/installation_id");
    use codex_core::modules::atomic_write::write_secret_string_atomic as write;
    write(&token, &credential.to_string())?;
    write(&install, id)?;
    let mut cmd = background(&exe);
    #[cfg(windows)]
    windows::apply_system_proxy(&mut cmd);
    cmd.args(["usage", "--json"])
        .current_dir(&root.0)
        .env("HOME", &root.0)
        .env("USERPROFILE", &root.0)
        .env("GEMINI_HOME", &gemini)
        .env("TMP", &root.0)
        .env("TEMP", &root.0)
        .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1")
        .env("AGY_CLI_NONINTERACTIVE_HEADLESS", "1");
    for key in [
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "AGY_ADC_AUTH",
    ] {
        cmd.env_remove(key);
    }
    let (output, success) = capture(cmd, Duration::from_secs(35))?;
    let log = super::read_file(&gemini.join("antigravity-cli/cli.log"))?.unwrap_or_default();
    if !success {
        return Err(super::quota_error(&log).into());
    }
    let identity = log.lines().rev().find_map(|line| {
        let (_, email) = line.split_once("applyAuthResult: email=")?;
        email
            .split(|ch: char| ch.is_whitespace() || ch == ',')
            .next()
    });
    if !identity.is_some_and(|found| found.eq_ignore_ascii_case(email))
        || !log.contains("Using file-based token storage")
    {
        return Err("无法确认 AGY 使用了所选账号的隔离凭据".into());
    }
    let usage: Value = serde_json::from_slice(&output).map_err(|_| "AGY 额度响应格式未知")?;
    let mut credential: Value =
        serde_json::from_str(&super::read_file(&token)?.ok_or("AGY 额度查询后凭据缺失")?)
            .map_err(|_| "AGY 查看额度后的凭据格式无效")?;
    if !credential.is_object() {
        return Err("AGY 查看额度后的凭据格式无效".into());
    }
    credential["id_token_email"] = json!(email);
    Ok(json!({"usage": usage, "credential": credential}))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_cleanup_removes_quota_homes_and_leaves_other_directories() {
        let profiles = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let profile = profiles.join("inactive");
        let id = uuid::Uuid::new_v4();
        let legacy = profile.join(format!(".agy-{id}"));
        let quota = profile.join("agy-quota").join(id.to_string());
        let unrelated = profile.join(".agy-work");
        for path in [&legacy, &quota, &unrelated] {
            std::fs::create_dir_all(path).unwrap();
        }
        clean_quota_children(&profile, ".agy-").unwrap();
        clean_quota_children(&profile.join("agy-quota"), "").unwrap();
        assert!(!legacy.exists());
        assert!(!quota.exists());
        assert!(unrelated.is_dir());
        std::fs::remove_dir_all(profiles).unwrap();
    }
}
