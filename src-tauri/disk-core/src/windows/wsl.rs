//! Restrict maintenance to registered WSL2 images on local fixed drives.
use super::*;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::Vhd::*;
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

pub fn distributions() -> BTreeMap<String, PathBuf> {
    let mut result = BTreeMap::new();
    let Ok(root) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Lxss")
    else {
        return result;
    };
    for id in root.enum_keys().flatten() {
        let Ok(key) = root.open_subkey(id) else {
            continue;
        };
        if key.get_value::<u32, _>("Version").ok() != Some(2) {
            continue;
        }
        let (Ok(name), Ok(base)) = (
            key.get_value::<String, _>("DistributionName"),
            key.get_value::<String, _>("BasePath"),
        ) else {
            continue;
        };
        if name.is_empty() || name.starts_with('-') || name.chars().any(char::is_control) {
            continue;
        }
        let base = base.strip_prefix(r"\\?\").unwrap_or(&base);
        let path = Path::new(base);
        if !path.is_absolute()
            || !matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        {
            continue;
        }
        let filename = key
            .get_value::<String, _>("VhdFileName")
            .unwrap_or_else(|_| "ext4.vhdx".into());
        if Path::new(&filename)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("vhdx"))
            && !filename.contains(['/', '\\', ':'])
            && !filename.chars().any(char::is_control)
        {
            result.insert(name, path.join(filename));
        }
    }
    result
}

pub struct Image {
    path: PathBuf,
    id: [u32; 3],
    length: u64,
    modified: SystemTime,
}
impl Image {
    // A mounted VHDX is usually held open. Avoid advertising maintenance
    // before the stronger, handle-based loaded-state check at execution.
    pub fn preview(path: &Path) -> Result<Self, String> {
        let image = Self::registered_image(path)?;
        image.idle()?;
        Ok(image)
    }

    pub fn registered_image(path: &Path) -> Result<Self, String> {
        let meta = fs::symlink_metadata(path)
            .map_err(|e| format!("无法读取注册路径（{e}），请检查磁盘位置和访问权限"))?;
        if !meta.is_file() || !plain(&meta) {
            return Err("不支持链接、离线文件或云占位文件".into());
        }
        let image = Self::inspect(path)
            .ok_or("无法验证磁盘真实路径或唯一标识，请检查权限、链接及占用状态")?;
        Ok(image)
    }

    pub fn idle(&self) -> Result<(), String> {
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&self.path)
            .map_err(|e| match e.raw_os_error() {
                Some(32 | 33) => {
                    "磁盘正被占用。请保存工作、退出 Docker Desktop 并手动停止 WSL 后重新检测。"
                        .to_string()
                }
                Some(5) => {
                    "Windows 拒绝访问，请检查当前账户对虚拟磁盘的读写权限（错误 5）".to_string()
                }
                _ => format!("无法独占读取虚拟磁盘（{e}）"),
            })?;
        if identity(&file) != Some(self.id) {
            return Err("虚拟磁盘已替换，请重新检测".into());
        }
        Ok(())
    }

    fn inspect(path: &Path) -> Option<Self> {
        let meta = fs::symlink_metadata(path).ok()?;
        if !meta.is_file() || !plain(&meta) {
            return None;
        }
        let mut expected = std::ffi::OsString::from(r"\\?\");
        expected.push(path);
        if !fs::canonicalize(path)
            .ok()?
            .as_os_str()
            .eq_ignore_ascii_case(&expected)
        {
            return None;
        }
        Some(Self {
            path: path.into(),
            id: preview_identity(path)?,
            length: meta.len(),
            modified: meta.modified().ok()?,
        })
    }

    pub fn refresh(&self, name: &str) -> Result<Self, String> {
        let current = distributions()
            .remove(name)
            .filter(|path| path == &self.path)
            .and_then(|p| Self::inspect(&p))
            .ok_or("发行版或磁盘不可用，请重新检测")?;
        if current.id != self.id {
            return Err("虚拟磁盘已替换，请重新检测".into());
        }
        Ok(current)
    }

    fn verify(&self, name: &str) -> Result<(), String> {
        let current = self.refresh(name)?;
        if current.length != self.length || current.modified != self.modified {
            return Err("虚拟磁盘已变化，请在停止 WSL 后重新检测".into());
        }
        Ok(())
    }

    pub fn trim_and_compact(
        &self,
        name: &str,
        check: impl Fn() -> Result<(), String>,
    ) -> Result<(u64, u64), String> {
        self.trim_with_progress(name, check, |_| {})
    }

    pub fn trim_with_progress(
        &self,
        name: &str,
        check: impl Fn() -> Result<(), String>,
        progress: impl Fn(&str),
    ) -> Result<(u64, u64), String> {
        // A running guest can change length and timestamps. Keep the registration,
        // canonical path and file ID pinned until we can take a fresh offline preview.
        self.refresh(name)?;
        let before = allocated(&self.path).ok_or("无法读取虚拟磁盘占用")?;
        prepare_guest(name, |args, step, timeout| {
            check()?;
            self.refresh(name)?;
            progress(step.split('（').next().unwrap_or(step));
            run_wsl(args, step, timeout)
        })?;
        progress("等待虚拟磁盘离线");
        let start = Instant::now();
        loop {
            check()?;
            let current = self.refresh(name)?;
            match current.idle() {
                Ok(()) => {
                    progress("压缩虚拟磁盘");
                    let (_, after) = current.compact(name, &check)?;
                    return Ok((before, after));
                }
                Err(e) if start.elapsed() >= Duration::from_secs(45) => {
                    return Err(format!("已执行 TRIM，等待磁盘离线超时。{e}"));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(500)),
            }
        }
    }

    pub fn compact(
        &self,
        name: &str,
        check: impl Fn() -> Result<(), String>,
    ) -> Result<(u64, u64), String> {
        self.verify(name)?;
        self.idle()?;
        let before = allocated(&self.path).ok_or("无法读取虚拟磁盘占用")?;
        let kind = VIRTUAL_STORAGE_TYPE {
            DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_VHDX,
            VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
        };
        let params = OPEN_VIRTUAL_DISK_PARAMETERS {
            Version: OPEN_VIRTUAL_DISK_VERSION_2,
            ..Default::default()
        };
        let mut raw = std::ptr::null_mut();
        // Version 2 requests management access with GetInfoOnly and ReadOnly both false.
        let status = unsafe {
            OpenVirtualDisk(
                &kind,
                wide(&self.path).as_ptr(),
                VIRTUAL_DISK_ACCESS_NONE,
                OPEN_VIRTUAL_DISK_FLAG_NONE,
                &params,
                &mut raw,
            )
        };
        os_result(status)?;
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut info = GET_VIRTUAL_DISK_INFO {
            Version: GET_VIRTUAL_DISK_INFO_IS_LOADED,
            ..Default::default()
        };
        let mut len = std::mem::size_of_val(&info) as u32;
        os_result(unsafe {
            GetVirtualDiskInformation(
                handle.as_raw_handle(),
                &mut len,
                &mut info,
                std::ptr::null_mut(),
            )
        })?;
        if unsafe { info.Anonymous.IsLoaded } != 0 {
            return Err("虚拟磁盘仍在使用，请先保存工作并手动停止 WSL".into());
        }
        self.verify(name)?;
        check()?;
        let params = COMPACT_VIRTUAL_DISK_PARAMETERS {
            Version: COMPACT_VIRTUAL_DISK_VERSION_1,
            ..Default::default()
        };
        os_result(unsafe {
            CompactVirtualDisk(
                handle.as_raw_handle(),
                COMPACT_VIRTUAL_DISK_FLAG_NONE,
                &params,
                std::ptr::null(),
            )
        })?;
        drop(handle);
        Ok((
            before,
            allocated(&self.path).ok_or("压缩已完成，请重新检测查看结果")?,
        ))
    }
}

fn prepare_guest(
    name: &str,
    mut run: impl FnMut(&[&str], &str, u64) -> Result<(), String>,
) -> Result<(), String> {
    let exec = [
        "--distribution",
        name,
        "--user",
        "root",
        "--cd",
        "/",
        "--exec",
    ];
    run(&[&exec[..], &["/bin/sync"]].concat(), "同步文件系统", 60)?;
    run(
        &[&exec[..], &["/usr/sbin/fstrim", "/"]].concat(),
        "执行 fstrim（请检查 util-linux 和根分区的 TRIM 支持）",
        600,
    )?;
    run(&["--terminate", name], "停止所选发行版", 90)
}

fn run_wsl(args: &[&str], step: &str, timeout: u64) -> Result<(), String> {
    let exe = PathBuf::from(std::env::var_os("SystemRoot").ok_or("找不到 Windows 目录")?)
        .join("System32/wsl.exe");
    let mut child = Command::new(exe)
        .args(args)
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{step}失败：{e}"))?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| format!("{step}失败：{e}"))? {
            return status
                .success()
                .then_some(())
                .ok_or_else(|| format!("{step}失败（{status}），未进行离线压缩。"));
        }
        if start.elapsed() > Duration::from_secs(timeout) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{step}超时，请检查发行版状态，未进行离线压缩。"));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn trim_is_scoped_and_failure_does_not_terminate() {
    for fail in [true, false] {
        let mut calls = Vec::new();
        let result = prepare_guest("My Ubuntu", |args, _, _| {
            calls.push(args.join(" "));
            if fail && calls.len() == 2 {
                return Err("trim".into());
            }
            Ok(())
        });
        assert_eq!(result.is_err(), fail);
        assert_eq!(calls.len(), if fail { 2 } else { 3 });
        assert!(calls[0].ends_with("--exec /bin/sync"));
        assert!(calls[1].ends_with("--exec /usr/sbin/fstrim /"));
        if !fail {
            assert_eq!(calls[2], "--terminate My Ubuntu");
        }
    }
}

fn os_result(code: u32) -> Result<(), String> {
    match code {
        0 => Ok(()),
        5 => Err("Windows 拒绝访问虚拟磁盘，请检查磁盘权限和系统虚拟磁盘管理权限（错误 5）".into()),
        32 => Err("虚拟磁盘被占用，请先手动停止 WSL".into()),
        _ => Err(format!(
            "虚拟磁盘操作失败（{}）",
            std::io::Error::from_raw_os_error(code as i32)
        )),
    }
}
