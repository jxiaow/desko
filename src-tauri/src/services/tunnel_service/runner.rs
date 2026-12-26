//! Windows 独立运行。当前档案的本地文件既是开关，也是跨启动的进程凭据。
//! cloudflared.pid 只指示边缘注册，绝不能用作结束进程的依据。
use super::{bin_dir, tunnel_root, AppError, ProcessJob, BIN_FILE, PINNED_VERSION};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs, io,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    process::Child,
};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, FILETIME, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::*,
    },
};

#[derive(Serialize, Deserialize)]
struct Identity {
    pid: u32,
    created: u64,
    version: String,
}

fn marker(root: &Path) -> PathBuf {
    tunnel_root(root).join("background.json")
}

pub fn enabled(root: &Path) -> bool {
    marker(root).is_file()
}

fn io_error(error: io::Error) -> AppError {
    AppError::Tunnel(format!("无法读写独立运行记录：{error}"))
}

fn save(root: &Path, identity: Option<&Identity>) -> Result<(), AppError> {
    fs::create_dir_all(tunnel_root(root)).map_err(io_error)?;
    let tmp = marker(root).with_extension("tmp");
    let bytes = serde_json::to_vec(&identity).map_err(|e| AppError::Tunnel(e.to_string()))?;
    fs::write(&tmp, bytes).map_err(io_error)?;
    fs::rename(tmp, marker(root)).map_err(io_error)
}

fn created_at(handle: HANDLE) -> Result<u64, AppError> {
    let mut created = FILETIME::default();
    unsafe {
        GetProcessTimes(
            handle,
            &mut created,
            &mut FILETIME::default(),
            &mut FILETIME::default(),
            &mut FILETIME::default(),
        )
    }
    .map_err(|e| AppError::Tunnel(format!("无法核对隧道启动时间：{e}")))?;
    Ok((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

pub(super) fn image_name(handle: HANDLE) -> Result<PathBuf, AppError> {
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .map_err(|e| AppError::Tunnel(format!("无法核对程序路径：{e}")))?;
    Ok(PathBuf::from(OsString::from_wide(&buf[..len as usize])))
}

pub struct LiveProc {
    process: OwnedHandle,
    job: Option<ProcessJob>,
    identity: Identity,
}

impl LiveProc {
    pub fn new(child: Child, job: ProcessJob, root: &Path) -> Result<Self, AppError> {
        // 此时作业仍有 KILL_ON_JOB_CLOSE，登记失败不会遗留无主进程。
        let identity = Identity {
            pid: child.id(),
            created: created_at(HANDLE(child.as_raw_handle()))?,
            version: PINNED_VERSION.to_owned(),
        };
        let mut runner = Self {
            process: child.into(),
            job: Some(job),
            identity,
        };
        if enabled(root) {
            set_background(root, Some(&mut runner), true)?;
        }
        Ok(runner)
    }

    pub fn pid(&self) -> u32 {
        self.identity.pid
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.process.as_raw_handle())
    }

    pub fn alive(&self) -> Result<bool, AppError> {
        match unsafe { WaitForSingleObject(self.handle(), 0) } {
            WAIT_OBJECT_0 => Ok(false),
            WAIT_TIMEOUT => Ok(true),
            _ => Err(AppError::Tunnel("无法读取隧道进程状态".into())),
        }
    }

    pub fn stop(&mut self) -> Result<(), AppError> {
        // 始终操作已核验的同一个句柄，避免 PID 在检查与停止之间被重用。
        if self.alive()? {
            unsafe {
                if TerminateProcess(self.handle(), 0).is_err() && self.alive()? {
                    return Err(AppError::Tunnel("无法停止隧道，请检查当前用户权限".into()));
                }
                if WaitForSingleObject(self.handle(), 5000) != WAIT_OBJECT_0 {
                    return Err(AppError::Tunnel("等待隧道进程退出超时".into()));
                }
            }
        }
        Ok(())
    }
}

pub fn set_background(
    root: &Path,
    runner: Option<&mut LiveProc>,
    on: bool,
) -> Result<(), AppError> {
    if on {
        save(root, runner.as_ref().map(|r| &r.identity))?;
        if let Some(job) = runner.and_then(|r| r.job.as_ref()) {
            if let Err(error) = job.set_kill_on_close(false) {
                let _ = fs::remove_file(marker(root));
                return Err(error);
            }
        }
    } else {
        if let Some(runner) = runner {
            if let Some(job) = &runner.job {
                job.set_kill_on_close(true)?;
            } else {
                let job = ProcessJob::new()?;
                job.assign_handle(runner.handle())?;
                runner.job = Some(job);
            }
        }
        match fs::remove_file(marker(root)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(io_error(e)),
            _ => {}
        }
    }
    Ok(())
}

pub fn recover(root: &Path) -> Result<Option<LiveProc>, AppError> {
    let bytes = match fs::read(marker(root)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_error(e)),
    };
    let Some(identity) = serde_json::from_slice::<Option<Identity>>(&bytes)
        .map_err(|_| AppError::Tunnel("独立运行记录损坏，请核对本机的 cloudflared 进程".into()))?
    else {
        return Ok(None);
    };
    let runner = reopen(root, identity)?;
    if runner.is_none() {
        // 连接器自行退出，保留用户的开关。
        save(root, None)?;
        super::clear_runtime_files(root);
    }
    Ok(runner)
}

fn open_process(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Result<Option<OwnedHandle>, AppError> {
    match unsafe { OpenProcess(access, false, pid) } {
        Ok(handle) => Ok(Some(unsafe { OwnedHandle::from_raw_handle(handle.0) })),
        Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => Ok(None),
        Err(e) => {
            return Err(AppError::Tunnel(format!(
                "无法接管独立隧道，请检查进程权限：{e}"
            )))
        }
    }
}

fn reopen(root: &Path, identity: Identity) -> Result<Option<LiveProc>, AppError> {
    // 重启后旧 PID 可能已分给高权限进程。先以只读权限排除复用，再申请管理权限。
    let Some(probe) = open_process(identity.pid, PROCESS_QUERY_LIMITED_INFORMATION)? else {
        return Ok(None);
    };
    if created_at(HANDLE(probe.as_raw_handle()))? != identity.created {
        return Ok(None);
    }
    let access = PROCESS_QUERY_LIMITED_INFORMATION
        | PROCESS_SYNCHRONIZE
        | PROCESS_TERMINATE
        | PROCESS_SET_QUOTA;
    let Some(process) = open_process(identity.pid, access)? else {
        return Ok(None);
    };
    let runner = LiveProc {
        process,
        job: None,
        identity,
    };
    if !runner.alive()? || created_at(runner.handle())? != runner.identity.created {
        return Ok(None);
    }
    let version = &runner.identity.version;
    if !version
        .split('.')
        .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(AppError::Tunnel("独立运行版本记录无效".into()));
    }
    let expected = bin_dir(root, version)
        .join(BIN_FILE)
        .canonicalize()
        .map_err(io_error)?;
    let actual = image_name(runner.handle())?
        .canonicalize()
        .map_err(io_error)?;
    if actual != expected {
        return Err(AppError::Tunnel(
            "程序路径不属于当前档案，已取消接管".into(),
        ));
    }
    Ok(Some(runner))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "isolated test connector"]
    fn background_fixture() {
        std::thread::sleep(std::time::Duration::from_secs(20));
    }

    #[test]
    fn detached_runner_is_recovered_without_trusting_the_registration_pid() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let program = bin_dir(&root, PINNED_VERSION).join(BIN_FILE);
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let spawn = || {
            let job = ProcessJob::new().unwrap();
            let child = super::super::spawn_runner(
                &program,
                &["--ignored".into(), "background_fixture".into()],
                &job,
            )
            .unwrap();
            LiveProc::new(child, job, &root).unwrap()
        };
        assert!(!enabled(&root));
        let mut live = spawn();
        let pid = live.pid();
        set_background(&root, Some(&mut live), true).unwrap();
        drop(live);
        fs::write(
            super::super::pidfile_path(&root),
            std::process::id().to_string(),
        )
        .unwrap();
        let mut recovered = recover(&root).unwrap().unwrap();
        assert_eq!(recovered.pid(), pid);
        assert!(recovered.alive().unwrap());

        let wrong = Identity {
            pid,
            created: recovered.identity.created + 1,
            version: PINNED_VERSION.to_string(),
        };
        assert!(reopen(&root, wrong).unwrap().is_none());
        let wrong_root = root.join("different-profile");
        assert!(reopen(
            &wrong_root,
            Identity {
                pid,
                created: recovered.identity.created,
                version: PINNED_VERSION.to_string()
            }
        )
        .is_err());
        assert!(recovered.alive().unwrap());
        recovered.stop().unwrap();
        assert!(recover(&root).unwrap().is_none());
        assert!(enabled(&root));

        // 独立模式下再次启动，重新接管并关闭独立运行会恢复默认生命周期。
        let next = spawn();
        let observer = next.process.try_clone().unwrap();
        drop(next);
        let mut adopted = recover(&root).unwrap().unwrap();
        set_background(&root, Some(&mut adopted), false).unwrap();
        drop(adopted);
        assert_eq!(
            unsafe { WaitForSingleObject(HANDLE(observer.as_raw_handle()), 5000) },
            WAIT_OBJECT_0
        );
        assert!(!enabled(&root));
        let _ = fs::remove_dir_all(root);
    }
}
