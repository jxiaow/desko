use windows::{
    core::{w, PCWSTR, PWSTR},
    Win32::{
        Foundation::ERROR_NOT_FOUND,
        Security::Credentials::{
            CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
            CRED_TYPE_GENERIC,
        },
    },
};

const TARGET: PCWSTR = w!("gemini:antigravity");
const USER: PCWSTR = w!("antigravity");

pub fn read() -> Result<Option<String>, String> {
    let mut pointer = std::ptr::null_mut();
    match unsafe { CredReadW(TARGET, CRED_TYPE_GENERIC, None, &mut pointer) } {
        Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
        Err(_) => return Err("无法读取 Windows Credential Manager 的 Antigravity 凭据".into()),
        Ok(()) if pointer.is_null() => return Err("Windows 凭据为空".into()),
        Ok(()) => {}
    }
    let value = unsafe {
        let cred = &*pointer;
        let bytes = match cred.CredentialBlobSize {
            0 => Vec::new(),
            size => std::slice::from_raw_parts(cred.CredentialBlob, size as usize).to_vec(),
        };
        CredFree(pointer.cast());
        bytes
    };
    String::from_utf8(value)
        .map(Some)
        .map_err(|_| "Windows Antigravity 凭据编码无效".into())
}

pub fn write(value: Option<&str>) -> Result<(), String> {
    let Some(value) = value else {
        return match unsafe { CredDeleteW(TARGET, CRED_TYPE_GENERIC, None) } {
            Ok(()) => Ok(()),
            Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => Ok(()),
            Err(_) => Err("无法恢复 Windows Credential Manager 的 Antigravity 凭据".into()),
        };
    };
    if value.len() > 2560 {
        return Err("凭据超出 Windows Credential Manager 的大小限制".into());
    }
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(TARGET.0.cast_mut()),
        UserName: PWSTR(USER.0.cast_mut()),
        CredentialBlob: value.as_ptr().cast_mut(),
        CredentialBlobSize: value.len() as u32,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&credential, 0) }
        .map_err(|_| "无法写入 Windows Credential Manager 的 Antigravity 凭据".into())
}

/// Match the user's static Windows proxy for a Go child that otherwise only
/// reads HTTP_PROXY / HTTPS_PROXY. Explicit process settings take precedence.
pub fn apply_system_proxy(command: &mut std::process::Command) {
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };
    const SETTINGS: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");

    let mut enabled = 0_u32;
    let mut size = 4;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            SETTINGS,
            w!("ProxyEnable"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut enabled as *mut u32).cast()),
            Some(&mut size),
        )
    };
    if result.0 != 0 || enabled == 0 {
        return;
    }
    let read = |name: PCWSTR| -> Option<String> {
        let mut buffer = [0_u16; 2048];
        let mut size = (buffer.len() * 2) as u32;
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                SETTINGS,
                name,
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if result.0 != 0 {
            return None;
        }
        let end = buffer.iter().position(|value| *value == 0)?;
        String::from_utf16(&buffer[..end]).ok()
    };
    let Some(proxy) = read(w!("ProxyServer")).filter(|value| !value.trim().is_empty()) else {
        return;
    };
    for (scheme, variable) in [("http", "HTTP_PROXY"), ("https", "HTTPS_PROXY")] {
        if std::env::var_os(variable).is_some()
            || std::env::var_os(variable.to_ascii_lowercase()).is_some()
        {
            continue;
        }
        let value = if proxy.contains('=') {
            proxy
                .split(';')
                .filter_map(|entry| entry.split_once('='))
                .find_map(|(protocol, value)| {
                    protocol
                        .trim()
                        .eq_ignore_ascii_case(scheme)
                        .then_some(value.trim())
                })
        } else {
            Some(proxy.trim())
        };
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            let address = if value.contains("://") {
                value.to_owned()
            } else {
                format!("http://{value}")
            };
            command.env(variable, address);
        }
    }
    if std::env::var_os("NO_PROXY").is_none() && std::env::var_os("no_proxy").is_none() {
        if let Some(override_list) = read(w!("ProxyOverride")) {
            let ignored = override_list
                .split(';')
                .map(str::trim)
                .filter(|value| !value.is_empty() && *value != "<local>")
                .collect::<Vec<_>>()
                .join(",");
            command.env("NO_PROXY", ignored);
        }
    }
}
