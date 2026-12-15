//! Restrict maintenance to registered WSL2 images on local fixed drives.
use super::*;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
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
        let meta = fs::symlink_metadata(path)
            .map_err(|e| format!("无法读取注册路径（{e}），请检查磁盘位置和访问权限"))?;
        if !meta.is_file() || !plain(&meta) {
            return Err("不支持链接、离线文件或云占位文件".into());
        }
        let image = Self::inspect(path)
            .ok_or("无法验证磁盘真实路径或唯一标识，请检查权限、链接及占用状态")?;
        image.idle()?;
        Ok(image)
    }

    fn idle(&self) -> Result<(), String> {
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

    fn verify(&self, name: &str) -> Result<(), String> {
        let current = distributions()
            .remove(name)
            .filter(|path| path == &self.path)
            .and_then(|p| Self::inspect(&p))
            .ok_or("发行版或磁盘不可用，请重新检测")?;
        if current.id != self.id
            || current.length != self.length
            || current.modified != self.modified
        {
            return Err("虚拟磁盘已变化，请在停止 WSL 后重新检测".into());
        }
        Ok(())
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
