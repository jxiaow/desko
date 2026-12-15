//! Stop only the installed AGY CLI in this Windows logon. Keep the same
//! process handle from identification through exit, even if a PID is reused.
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::{
            CloseHandle, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, HANDLE, LUID, WAIT_OBJECT_0,
        },
        Security::{GetTokenInformation, TokenStatistics, TOKEN_QUERY, TOKEN_STATISTICS},
        System::{Diagnostics::ToolHelp::*, Threading::*},
    },
};

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn logon(process: HANDLE) -> Result<LUID, String> {
    let mut token = HANDLE::default();
    let mut stats = TOKEN_STATISTICS::default();
    let mut len = 0;
    unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &mut token).map_err(|_| "无法确认 AGY 登录会话")?;
        let token = Handle(token);
        GetTokenInformation(
            token.0,
            TokenStatistics,
            Some(std::ptr::addr_of_mut!(stats).cast()),
            std::mem::size_of_val(&stats) as u32,
            &mut len,
        )
        .map_err(|_| "无法确认 AGY 登录会话")?;
    }
    Ok(stats.AuthenticationId)
}

fn sessions(exe: &Path, stop: bool) -> Result<Vec<Handle>, String> {
    let expected = exe
        .canonicalize()
        .map_err(|_| "无法确认 Windows AGY 安装路径")?;
    let owner = logon(unsafe { GetCurrentProcess() })?;
    let snapshot = Handle(
        unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
            .map_err(|_| "无法检查 Windows AGY 会话")?,
    );
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = Vec::new();
    let mut next = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    loop {
        match next {
            Err(e) if e.code() == ERROR_NO_MORE_FILES.to_hresult() => break,
            Err(_) => return Err("无法完整检查 Windows AGY 会话".into()),
            Ok(()) => {}
        }
        let pid = entry.th32ProcessID;
        let name = String::from_utf16_lossy(
            entry
                .szExeFile
                .split(|v| *v == 0)
                .next()
                .unwrap_or_default(),
        );
        next = unsafe { Process32NextW(snapshot.0, &mut entry) };
        if !name.eq_ignore_ascii_case("agy.exe") {
            continue;
        }
        let mut access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        if stop {
            access |= PROCESS_TERMINATE;
        }
        let process = match unsafe { OpenProcess(access, false, pid) } {
            Ok(handle) => Handle(handle),
            Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => continue,
            Err(_) => return Err("无法检查 AGY 进程权限，账号未切换".into()),
        };
        if unsafe { WaitForSingleObject(process.0, 0) } == WAIT_OBJECT_0
            || logon(process.0)? != owner
        {
            continue;
        }
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        unsafe {
            QueryFullProcessImageNameW(
                process.0,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
        }
        .map_err(|_| "无法确认运行中的 AGY 路径，账号未切换")?;
        let actual = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
        if actual.canonicalize().as_ref().ok() != Some(&expected) {
            return Err("检测到不同安装路径的 AGY，未自动结束该进程，账号未切换".into());
        }
        found.push(process);
    }
    Ok(found)
}

pub(super) fn ensure_stopped(exe: &Path) -> Result<(), String> {
    if sessions(exe, false)?.is_empty() {
        Ok(())
    } else {
        Err("AGY 在切换期间重新启动，账号未切换，请重试".into())
    }
}

pub(super) fn stop(exe: &Path) -> Result<(), String> {
    let running = sessions(exe, true)?;
    // agy.exe shares its console with the user's shell. Never broadcast
    // Ctrl+C, close the terminal window or terminate a process tree.
    for handle in &running {
        unsafe {
            if WaitForSingleObject(handle.0, 0) != WAIT_OBJECT_0
                && TerminateProcess(handle.0, 1).is_err()
                && WaitForSingleObject(handle.0, 100) != WAIT_OBJECT_0
            {
                return Err("无法自动结束 Windows AGY，账号未切换，请检查进程权限".into());
            }
        }
    }
    let end = Instant::now() + Duration::from_secs(5);
    for handle in running {
        let ms = end.saturating_duration_since(Instant::now()).as_millis() as u32;
        if unsafe { WaitForSingleObject(handle.0, ms) } != WAIT_OBJECT_0 {
            return Err("等待 Windows AGY 退出超时，账号未切换".into());
        }
    }
    ensure_stopped(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "child of the scoped stop test"]
    fn agy_sleep_fixture() {
        std::thread::sleep(Duration::from_secs(25));
    }

    #[test]
    fn stop_only_the_verified_cli() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&root).unwrap();
        let exe = root.join("agy.exe");
        let original = std::env::current_exe().unwrap();
        std::fs::copy(&original, &exe).unwrap();
        let mut child = std::process::Command::new(&exe)
            .args(["--ignored", "agy_sleep_fixture"])
            .spawn()
            .unwrap();
        let check = (|| -> Result<(), String> {
            std::thread::sleep(Duration::from_millis(300));
            if ensure_stopped(&exe).is_ok()
                || stop(&original).is_ok()
                || child.try_wait().unwrap().is_some()
            {
                return Err("wrong installation matched or test process not found".into());
            }
            stop(&exe)?;
            ensure_stopped(&exe)?;
            if child.try_wait().unwrap().is_none() {
                return Err("fixture still running".into());
            }
            Ok(())
        })();
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(root);
        check.unwrap();
    }
}
