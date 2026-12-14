//! Everything about one process that is too costly to read for all of them each second.

use crate::ffi::*;
use serde::Serialize;
use std::net::Ipv4Addr;
use std::ptr::null_mut;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const PROCESS_VM_READ: u32 = 0x0010;
const LIST_MODULES_ALL: u32 = 3;
const AF_INET: u32 = 2;
const TCP_TABLE_OWNER_PID_ALL: u32 = 5;

#[derive(Serialize)]
pub struct Connection {
    local: String,
    remote: String,
    state: &'static str,
}

fn endpoint(addr: u32, port: u32) -> String {
    format!("{}:{}", Ipv4Addr::from(addr.to_ne_bytes()), u16::from_be(port as u16))
}

/// The process's TCP connections over IPv4.
fn connections(pid: u32) -> Vec<Connection> {
    let mut size = 0u32;
    unsafe { GetExtendedTcpTable(null_mut(), &mut size, 0, AF_INET, TCP_TABLE_OWNER_PID_ALL, 0) };
    // u32s keep the buffer aligned for the rows; spare room covers connections opened meanwhile.
    let mut buffer = vec![0u32; size as usize / 4 + 256];
    size = (buffer.len() * 4) as u32;
    if unsafe { GetExtendedTcpTable(buffer.as_mut_ptr() as _, &mut size, 0, AF_INET, TCP_TABLE_OWNER_PID_ALL, 0) } != 0 {
        return Vec::new();
    }
    let count = (buffer[0] as usize).min((buffer.len() - 1) / 6);
    let rows = unsafe { std::slice::from_raw_parts(buffer.as_ptr().add(1) as *const MIB_TCPROW_OWNER_PID, count) };
    rows.iter()
        .filter(|row| row.pid == pid)
        .map(|row| Connection {
            local: endpoint(row.local_addr, row.local_port),
            remote: if row.state == 2 { String::new() } else { endpoint(row.remote_addr, row.remote_port) },
            state: match row.state {
                2 => "Listening",
                5 => "Connected",
                3 | 4 => "Connecting",
                _ => "Closing",
            },
        })
        .collect()
}

/// Full paths of the program and every library it has loaded.
fn modules(pid: u32) -> Vec<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
        if process.is_null() {
            return Vec::new();
        }
        let mut handles = vec![null_mut(); 2048];
        let mut needed = 0u32;
        let ok = K32EnumProcessModulesEx(process, handles.as_mut_ptr(), (handles.len() * 8) as u32, &mut needed, LIST_MODULES_ALL);
        let mut out = Vec::new();
        if ok != 0 {
            let mut name = [0u16; 520];
            for module in handles.iter().take((needed as usize / 8).min(handles.len())) {
                let len = K32GetModuleFileNameExW(process, *module, name.as_mut_ptr(), name.len() as u32) as usize;
                if len > 0 {
                    out.push(String::from_utf16_lossy(&name[..len]));
                }
            }
        }
        CloseHandle(process);
        out
    }
}

#[derive(Serialize)]
pub struct Details {
    exe: String,
    cmd: String,
    cwd: String,
    /// Seconds since 1970.
    started: u64,
    parent: u32,
    parent_name: String,
    handles: u32,
    priority: &'static str,
    modules: Vec<String>,
    connections: Vec<Connection>,
}

/// `deep` adds the loaded libraries and open connections, which take longer to read.
#[tauri::command(async)]
pub fn details(pid: u32, deep: bool) -> Option<Details> {
    let mut sys = System::new();
    let id = Pid::from_u32(pid);
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[id]), true, ProcessRefreshKind::everything());
    let p = sys.process(id)?;
    let parent = p.parent();
    if let Some(parent) = parent {
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[parent]), true, ProcessRefreshKind::nothing());
    }
    let p = sys.process(id)?;
    let (mut handles, mut class) = (0u32, 0u32);
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if !process.is_null() {
            GetProcessHandleCount(process, &mut handles);
            class = GetPriorityClass(process);
            CloseHandle(process);
        }
    }
    Some(Details {
        exe: p.exe().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default(),
        cmd: p.cmd().iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" "),
        cwd: p.cwd().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default(),
        started: p.start_time(),
        parent: parent.map(|x| x.as_u32()).unwrap_or(0),
        parent_name: parent.and_then(|x| sys.process(x)).map(|x| x.name().to_string_lossy().into_owned()).unwrap_or_default(),
        handles,
        priority: match class {
            0x40 => "Low",
            0x4000 => "Below normal",
            0x20 => "Normal",
            0x8000 => "Above normal",
            0x80 => "High",
            0x100 => "Realtime",
            _ => "",
        },
        modules: if deep { modules(pid) } else { Vec::new() },
        connections: if deep { connections(pid) } else { Vec::new() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_ports_are_read_in_network_order() {
        // Windows hands both over as they travel on the wire, whatever this machine's own order.
        let addr = u32::from_ne_bytes([192, 168, 1, 20]);
        assert_eq!(endpoint(addr, u32::from(443u16.to_be())), "192.168.1.20:443");
        assert_eq!(endpoint(u32::from_ne_bytes([127, 0, 0, 1]), u32::from(8080u16.to_be())), "127.0.0.1:8080");
        assert_eq!(endpoint(0, 0), "0.0.0.0:0");
        // Only the low half of the port field means anything.
        assert_eq!(endpoint(addr, 0xABCD_0000 | u32::from(65535u16.to_be())), "192.168.1.20:65535");
    }
}
