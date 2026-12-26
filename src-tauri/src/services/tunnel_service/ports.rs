//! 只读本机 IPv4 监听表，不连接候选端口或探测其他设备。
use super::{runner::image_name, AppError, METRICS_PORT};
use std::{collections::BTreeMap, mem::size_of};
use windows::Win32::{
    Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::AF_INET,
    System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
};

#[derive(serde::Serialize)]
pub struct Listener {
    port: u16,
    process: String,
}

fn process_name(pid: u32) -> String {
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return String::new();
    };
    let path = image_name(handle);
    unsafe {
        let _ = CloseHandle(handle);
    }
    path.ok()
        .and_then(|p| p.file_stem().map(|v| v.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

fn candidates(rows: &[MIB_TCPROW_OWNER_PID]) -> Vec<Listener> {
    let mut ports = BTreeMap::new();
    let mut names = BTreeMap::new();
    for row in rows {
        let port = u16::from_be(row.dwLocalPort as u16);
        // 生成的 ingress 只会访问 127.0.0.1，排除仅绑定物理网卡和系统端口。
        if !matches!(row.dwLocalAddr.to_ne_bytes(), [0, 0, 0, 0] | [127, 0, 0, 1])
            || row.dwOwningPid <= 4
            || matches!(port, 0 | METRICS_PORT)
        {
            continue;
        }
        let process = names
            .entry(row.dwOwningPid)
            .or_insert_with(|| process_name(row.dwOwningPid));
        if process.eq_ignore_ascii_case("cloudflared")
            || process.eq_ignore_ascii_case("desko-fileshare")
        {
            continue;
        }
        ports.insert(
            port,
            Listener {
                port,
                process: process.clone(),
            },
        );
    }
    ports.into_values().collect()
}

pub fn list() -> Result<Vec<Listener>, AppError> {
    let mut table = vec![0u32; 1024];
    for _ in 0..4 {
        let mut bytes = (table.len() * size_of::<u32>()) as u32;
        let result = unsafe {
            GetExtendedTcpTable(
                Some(table.as_mut_ptr().cast()),
                &mut bytes,
                false,
                AF_INET.0.into(),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if result == ERROR_INSUFFICIENT_BUFFER.0 {
            table.resize((bytes as usize).div_ceil(4), 0);
            continue;
        }
        if result != ERROR_SUCCESS.0 {
            return Err(AppError::Tunnel(format!(
                "读取本机监听端口失败（{result}）"
            )));
        }
        let count = table[0] as usize;
        // MIB_TCPTABLE_OWNER_PID 由一个 DWORD 计数和等对齐的 DWORD 结构体数组组成。
        if count > (table.len() - 1) * 4 / size_of::<MIB_TCPROW_OWNER_PID>() {
            break;
        }
        let rows = unsafe { std::slice::from_raw_parts(table[1..].as_ptr().cast(), count) };
        return Ok(candidates(rows));
    }
    Err(AppError::Tunnel("端口列表已变化，请重新获取".into()))
}

#[test]
fn finds_loopback_listener_and_drops_it_after_close() {
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = socket.local_addr().unwrap().port();
    assert!(list()
        .unwrap()
        .iter()
        .any(|row| row.port == port && !row.process.is_empty()));
    drop(socket);
    assert!(!list().unwrap().iter().any(|row| row.port == port));
}
