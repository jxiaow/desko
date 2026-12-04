use crate::db::{FileShortcut, CreateFileShortcutInput};
use crate::error::AppError;
use crate::services;
use crate::services::file_service;
use crate::AppState;
use crate::command_state::CommandState as State;

#[tauri::command]
pub fn list_file_shortcuts(state: State<AppState>) -> Result<Vec<FileShortcut>, AppError> {
    let _key = services::get_master_key(&state)?;
    let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    db.list_file_shortcuts()
}

#[tauri::command]
pub fn create_file_shortcut(state: State<AppState>, input: CreateFileShortcutInput) -> Result<FileShortcut, AppError> {
    let _key = services::get_master_key(&state)?;
    let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    file_service::create_file_shortcut(&db, input)
}

#[tauri::command]
pub fn delete_file_shortcut(state: State<AppState>, id: String) -> Result<(), AppError> {
    let _key = services::get_master_key(&state)?;
    let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    db.delete_file_shortcut(&id)
}

#[tauri::command]
pub fn update_file_shortcut(state: State<AppState>, id: String, name: Option<String>, path: Option<String>, shortcut_type: Option<String>, notes: Option<String>) -> Result<(), AppError> {
    let _key = services::get_master_key(&state)?;
    let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
    db.update_file_shortcut(&id, name.as_deref(), path.as_deref(), shortcut_type.as_deref(), notes.as_deref())
}

#[tauri::command]
pub fn open_file(path: String) -> Result<(), AppError> {
    open::that(&path).map_err(|e| AppError::Io(format!("无法打开: {}", e)))?;
    Ok(())
}

#[tauri::command]
pub async fn reveal_file_shortcut(path: String) -> Result<(), AppError> {
    tauri_plugin_opener::reveal_item_in_dir(path)
        .map_err(|e| AppError::Io(format!("无法在资源管理器定位: {}", e)))
}

/// Windows Terminal 的候选落点：便携版、商店版（App Execution Alias 目录）、裸名走 PATH。
/// 便携版 `wt.exe` 常常不在 PATH 里，只 `Command::new("wt.exe")` 会漏掉它，从而一路回退到 cmd。
fn wt_candidates() -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        v.push(format!(r"{local}\Programs\WindowsTerminal\wt.exe"));
        v.push(format!(r"{local}\Microsoft\WindowsApps\wt.exe"));
    }
    v.push("wt.exe".to_string());
    v
}

/// 依次尝试拉起 Windows Terminal，成功返回 true。带路径的候选先确认真的在，
/// 免得 CreateProcess 报错；裸名交给 PATH 解析。
fn try_spawn_wt(dir: &std::path::Path) -> bool {
    for cand in wt_candidates() {
        if cand != "wt.exe" && !std::path::Path::new(&cand).is_file() {
            continue;
        }
        match std::process::Command::new(&cand).arg("-d").arg(dir).spawn() {
            Ok(_) => return true,
            Err(e) => {
                // ERROR_ELEVATION_REQUIRED(740)：目标被标成需要提权运行
                // （UAC manifest 或 RUNASADMIN 兼容性标记），CreateProcess 直启
                // 会被拒。改走 ShellExecute（cmd start），由系统决定是否弹 UAC。
                if e.raw_os_error() == Some(740) && spawn_wt_via_start(&cand, dir) {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(windows)]
fn spawn_wt_via_start(exe: &str, dir: &std::path::Path) -> bool {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("cmd.exe");
    // 路径里不可能有引号字符，包进带引号参数是安全的
    cmd.args(["/c", "start", "", exe, "-d"])
        .arg(dir)
        .creation_flags(0x0800_0000); // CREATE_NO_WINDOW：别闪出控制台
    cmd.spawn().is_ok()
}

#[cfg(not(windows))]
fn spawn_wt_via_start(_exe: &str, _dir: &std::path::Path) -> bool {
    false
}

fn spawn_cmd(dir: &std::path::Path) -> std::io::Result<std::process::Child> {
    let mut cmd = std::process::Command::new("cmd.exe");
    cmd.current_dir(dir);
    // 强制新控制台窗口：GUI 宿主（尤其 tauri dev 从控制台起）会把自己的控制台
    // 继承给 cmd，导致"点了没反应"。CREATE_NEW_CONSOLE 保证一定弹出可见窗口。
    #[cfg(windows)]
    {
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, CREATE_NEW_CONSOLE);
    }
    cmd.spawn()
}

#[tauri::command]
pub fn open_terminal(state: State<AppState>, path: String) -> Result<(), AppError> {
    let target = std::path::PathBuf::from(&path);
    // 目录快捷方式进自己，文件快捷方式进它所在的目录
    let dir = if target.is_dir() {
        target
    } else {
        target
            .parent()
            .ok_or_else(|| AppError::Io("路径里没有可进入的目录".to_string()))?
            .to_path_buf()
    };

    let pref = {
        let db = state.db.lock().map_err(|_| AppError::Database("lock error".to_string()))?;
        db.get_meta("terminal").ok().flatten().unwrap_or_default()
    };

    // cmd：只拉经典控制台。wt：只认 Windows Terminal，找不到就明确报错，不再偷偷弹 cmd。
    // auto（默认）：优先 wt，起不来回退 cmd，保证任何机器都能打开终端。
    if pref != "cmd" {
        if try_spawn_wt(&dir) {
            return Ok(());
        }
        if pref == "wt" {
            return Err(AppError::Io(
                "未找到 Windows Terminal（便携版或商店版都没探测到），可在「设置 · 文件快捷」改用命令提示符".to_string(),
            ));
        }
    }

    spawn_cmd(&dir).map_err(|e| AppError::Io(format!("无法打开终端: {}", e)))?;
    Ok(())
}

/// Relaunch a captured Codex CLI without a shell interpreter. WT treats ';' as
/// a command delimiter, so commands containing it use a new console directly.
pub(crate) fn spawn_wt_command(dir: &std::path::Path, exe: &std::path::Path, args: &[std::ffi::OsString]) -> Result<(), String> {
    let terminal_safe = !dir.to_string_lossy().contains(';') && !exe.to_string_lossy().contains(';')
        && args.iter().all(|arg| !arg.to_string_lossy().contains(';'));
    if terminal_safe {
        for candidate in wt_candidates() {
            if candidate != "wt.exe" && !std::path::Path::new(&candidate).is_file() { continue; }
            let mut command = std::process::Command::new(&candidate);
            command.args(["-w", "new", "-d"]).arg(dir).arg(exe).args(args);
            match command.spawn() {
                Ok(_) => return Ok(()),
                Err(error) if error.raw_os_error() == Some(740) => {
                    #[cfg(windows)] {
                        use windows::{core::PCWSTR, Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL}};
                        let parameters = [std::ffi::OsString::from("-w"), "new".into(), "-d".into(), dir.as_os_str().into(), exe.as_os_str().into()]
                            .into_iter().chain(args.iter().cloned()).map(|arg| quote_windows_argument(&arg.to_string_lossy())).collect::<Vec<_>>().join(" ");
                        let file = candidate.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
                        let parameters = parameters.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
                        let result = unsafe { ShellExecuteW(None, windows::core::w!("open"), PCWSTR(file.as_ptr()), PCWSTR(parameters.as_ptr()), None, SW_SHOWNORMAL) };
                        if result.0 as isize > 32 { return Ok(()); }
                    }
                }
                Err(_) => {}
            }
        }
    }
    codex_core::modules::codex_clients::spawn_new_console(dir, exe, args)
}
#[cfg(windows)]
fn quote_windows_argument(value: &str) -> String {
    let mut quoted = String::from("\"");
    let mut slashes = 0;
    for c in value.chars() {
        if c == '\\' { slashes += 1; continue; }
        if c == '"' { quoted.extend(std::iter::repeat_n('\\', slashes * 2 + 1)); }
        else { quoted.extend(std::iter::repeat_n('\\', slashes)); }
        quoted.push(c); slashes = 0;
    }
    quoted.extend(std::iter::repeat_n('\\', slashes * 2));
    quoted.push('"'); quoted
}

#[cfg(all(test,windows))]
mod codex_terminal_tests {
    use super::quote_windows_argument;
    #[test]
    fn captured_argv_quotes_empty_quotes_backslashes_and_shell_metacharacters() {
        assert_eq!(quote_windows_argument(""), "\"\"");
        assert_eq!(quote_windows_argument("hello world"), "\"hello world\"");
        assert_eq!(quote_windows_argument("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote_windows_argument(r"C:\work dir\"), "\"C:\\work dir\\\\\"");
        assert_eq!(quote_windows_argument("$(secret) & <input>"), "\"$(secret) & <input>\"");
    }
}
