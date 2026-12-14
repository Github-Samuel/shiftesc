//! Windows services: list them, start, stop and restart them.

use crate::ffi::*;
use serde::Serialize;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

const SC_MANAGER_CONNECT: u32 = 0x1;
const SC_MANAGER_ENUMERATE_SERVICE: u32 = 0x4;
const SERVICE_QUERY_CONFIG: u32 = 0x1;
const SERVICE_QUERY_STATUS: u32 = 0x4;
const SERVICE_START: u32 = 0x10;
const SERVICE_STOP: u32 = 0x20;
const SERVICE_WIN32: u32 = 0x30;
const SERVICE_STATE_ALL: u32 = 0x3;
const SERVICE_CONTROL_STOP: u32 = 1;
const STATE_STOPPED: u32 = 1;
const STATE_RUNNING: u32 = 4;
const ERROR_MORE_DATA: i32 = 234;

#[derive(Serialize)]
pub struct Service {
    name: String,
    display: String,
    /// "running", "stopped", "starting", "stopping" or "paused".
    state: &'static str,
    /// "auto", "manual", "disabled" or "" when Windows won't say.
    start: &'static str,
    pid: u32,
}

/// Closes a service handle when it goes out of scope.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

fn manager(access: u32) -> Result<Handle, String> {
    let handle = unsafe { OpenSCManagerW(null(), null(), access) };
    if handle.is_null() {
        Err(last_error())
    } else {
        Ok(Handle(handle))
    }
}

fn open(manager: &Handle, name: &str, access: u32) -> Result<Handle, String> {
    let handle = unsafe { OpenServiceW(manager.0, wide(name).as_ptr(), access) };
    if handle.is_null() {
        Err(last_error())
    } else {
        Ok(Handle(handle))
    }
}

fn state_name(state: u32) -> &'static str {
    match state {
        1 => "stopped",
        2 => "starting",
        3 => "stopping",
        4 => "running",
        5 => "starting",
        _ => "paused",
    }
}

fn start_type(manager: &Handle, name: *const u16) -> &'static str {
    let handle = unsafe { OpenServiceW(manager.0, name, SERVICE_QUERY_CONFIG) };
    if handle.is_null() {
        return "";
    }
    let service = Handle(handle);
    // u64s keep the buffer aligned for the struct Windows writes into it.
    let mut buffer = [0u64; 1024];
    let mut needed = 0u32;
    if unsafe { QueryServiceConfigW(service.0, buffer.as_mut_ptr() as _, 8192, &mut needed) } == 0 {
        return "";
    }
    // QUERY_SERVICE_CONFIGW starts with dwServiceType then dwStartType.
    match (buffer[0] >> 32) as u32 {
        0..=2 => "auto",
        3 => "manual",
        4 => "disabled",
        _ => "",
    }
}

#[tauri::command(async)]
pub fn services() -> Result<Vec<Service>, String> {
    let manager = manager(SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE)?;
    let mut out = Vec::new();
    let mut buffer = vec![0u64; 32 * 1024];
    let mut resume = 0u32;
    loop {
        let (mut needed, mut count) = (0u32, 0u32);
        let ok = unsafe {
            EnumServicesStatusExW(
                manager.0,
                0,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                buffer.as_mut_ptr() as _,
                (buffer.len() * 8) as u32,
                &mut needed,
                &mut count,
                &mut resume,
                null(),
            )
        };
        let more = ok == 0 && std::io::Error::last_os_error().raw_os_error() == Some(ERROR_MORE_DATA);
        if ok == 0 && !more {
            return Err(last_error());
        }
        let entries = unsafe { std::slice::from_raw_parts(buffer.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize) };
        for entry in entries {
            out.push(Service {
                name: unsafe { from_wide(entry.name) },
                display: unsafe { from_wide(entry.display) },
                state: state_name(entry.status.current_state),
                start: start_type(&manager, entry.name),
                pid: entry.pid,
            });
        }
        if !more {
            break;
        }
    }
    out.sort_by_key(|s| s.display.to_lowercase());
    Ok(out)
}

fn wait_for(service: &Handle, state: u32) -> bool {
    let started = Instant::now();
    let mut status = SERVICE_STATUS::default();
    while started.elapsed() < Duration::from_secs(15) {
        if unsafe { QueryServiceStatus(service.0, &mut status) } == 0 {
            return false;
        }
        if status.current_state == state {
            return true;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    false
}

/// `action` is "start", "stop" or "restart".
#[tauri::command(async)]
pub fn control_service(name: String, action: String) -> Result<(), String> {
    let manager = manager(SC_MANAGER_CONNECT)?;
    let service = open(&manager, &name, SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS)?;
    if action != "start" {
        let mut status = SERVICE_STATUS::default();
        if unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) } == 0 {
            return Err(last_error());
        }
        if !wait_for(&service, STATE_STOPPED) {
            return Err("it didn't stop in time".into());
        }
    }
    if action != "stop" {
        if unsafe { StartServiceW(service.0, 0, null_mut()) } == 0 {
            return Err(last_error());
        }
        if !wait_for(&service, STATE_RUNNING) {
            return Err("it didn't start in time".into());
        }
    }
    Ok(())
}

/// `start` is "auto", "manual" or "disabled".
#[tauri::command(async)]
pub fn set_service_start(name: String, start: String) -> Result<(), String> {
    const SERVICE_CHANGE_CONFIG: u32 = 0x2;
    const NO_CHANGE: u32 = 0xFFFF_FFFF;
    let kind = match start.as_str() {
        "auto" => 2,
        "manual" => 3,
        "disabled" => 4,
        _ => return Err("unknown start type".into()),
    };
    let manager = manager(SC_MANAGER_CONNECT)?;
    let service = open(&manager, &name, SERVICE_CHANGE_CONFIG)?;
    let ok = unsafe { ChangeServiceConfigW(service.0, NO_CHANGE, kind, NO_CHANGE, null(), null(), null_mut(), null(), null(), null(), null()) };
    if ok == 0 {
        Err(last_error())
    } else {
        Ok(())
    }
}
