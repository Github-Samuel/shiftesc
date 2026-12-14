//! Administrator rights, privileges, and the settings that live in the registry.

use crate::ffi::*;
use std::ptr::{null, null_mut};
use tauri::AppHandle;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE};
use winreg::RegKey;

const TOKEN_ADJUST_PRIVILEGES: u32 = 0x20;
const TOKEN_QUERY: u32 = 0x08;
const TOKEN_ELEVATION: u32 = 20;
const SE_PRIVILEGE_ENABLED: u32 = 2;
const ERROR_NOT_ALL_ASSIGNED: i32 = 1300;
const PROCESS_SUSPEND_RESUME: u32 = 0x0800;
const PROCESS_SET_INFORMATION: u32 = 0x0200;

/// Windows' built-in High performance power plan.
const HIGH_PERFORMANCE: GUID = GUID { a: 0x8c5e7fda, b: 0xe8bf, c: 0x4a96, d: [0x9a, 0x85, 0xa6, 0xe2, 0x3a, 0x8c, 0x63, 0x5c] };

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "Helm Monitor";
const TASKMGR_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe";

pub fn elevated() -> bool {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let (mut value, mut returned) = (0u32, 0u32);
        let ok = GetTokenInformation(token, TOKEN_ELEVATION, &mut value as *mut u32 as _, 4, &mut returned);
        CloseHandle(token);
        ok != 0 && value != 0
    }
}

/// Turns on a privilege this process holds but Windows leaves off, such as `SeDebugPrivilege`.
pub fn enable_privilege(name: &str) -> bool {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut luid = LUID::default();
        let found = LookupPrivilegeValueW(null(), wide(name).as_ptr(), &mut luid) != 0;
        let privileges = TOKEN_PRIVILEGES { count: 1, luid, attributes: SE_PRIVILEGE_ENABLED };
        let ok = found
            && AdjustTokenPrivileges(token, 0, &privileges, 0, null_mut(), null_mut()) != 0
            && std::io::Error::last_os_error().raw_os_error() != Some(ERROR_NOT_ALL_ASSIGNED);
        CloseHandle(token);
        ok
    }
}

fn exe_path() -> Result<String, String> {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn is_elevated() -> bool {
    elevated()
}

/// Starts this app again with administrator rights and closes this copy.
#[tauri::command]
pub fn relaunch_elevated(app: AppHandle) -> Result<(), String> {
    let exe = exe_path()?;
    let result = unsafe {
        ShellExecuteW(null_mut(), wide("runas").as_ptr(), wide(&exe).as_ptr(), wide("--elevated").as_ptr(), null(), 1)
    };
    if result <= 32 {
        return Err("Windows didn't start it. The prompt was probably declined.".into());
    }
    app.exit(0);
    Ok(())
}

/// Freezes or thaws every thread of a process.
pub fn suspend_pid(pid: u32, suspended: bool) -> bool {
    unsafe {
        let handle = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
        if handle.is_null() {
            return false;
        }
        let status = if suspended { NtSuspendProcess(handle) } else { NtResumeProcess(handle) };
        CloseHandle(handle);
        status >= 0
    }
}

#[tauri::command(async)]
pub fn set_suspended(pids: Vec<u32>, suspended: bool) -> Result<u32, String> {
    let me = std::process::id();
    let pids: Vec<u32> = pids.into_iter().filter(|p| *p != me && *p > 4).collect();
    if pids.is_empty() {
        return Err("it is part of Windows".into());
    }
    match pids.iter().filter(|pid| suspend_pid(**pid, suspended)).count() {
        0 => Err("Windows protects it".into()),
        done => Ok(done as u32),
    }
}

/// Efficiency mode: Windows runs the process at low priority on its efficient cores and
/// stops it from keeping the processor at full speed. It keeps working, only slower.
pub fn set_efficiency_of(pid: u32, on: bool) -> Result<(), String> {
    #[repr(C)]
    struct Throttling {
        version: u32,
        control: u32,
        state: u32,
    }
    const PROCESS_POWER_THROTTLING: i32 = 4;
    const EXECUTION_SPEED: u32 = 1;
    let info = Throttling { version: 1, control: EXECUTION_SPEED, state: if on { EXECUTION_SPEED } else { 0 } };
    unsafe {
        let handle = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if handle.is_null() {
            return Err(last_error());
        }
        let ok = SetProcessInformation(handle, PROCESS_POWER_THROTTLING, &info as *const Throttling as _, 12) != 0;
        let error = last_error();
        // Idle priority while it is on, normal again afterwards.
        SetPriorityClass(handle, if on { 0x40 } else { 0x20 });
        CloseHandle(handle);
        if ok {
            Ok(())
        } else {
            Err(error)
        }
    }
}

/// Turns efficiency mode on or off for each process and says how many took it.
#[tauri::command]
pub fn set_efficiency(pids: Vec<u32>, on: bool) -> Result<u32, String> {
    let mut error = None;
    let done = pids.iter().filter(|pid| set_efficiency_of(**pid, on).map_err(|e| error = Some(e)).is_ok()).count() as u32;
    match (done, error) {
        (0, Some(e)) => Err(e),
        _ => Ok(done),
    }
}

fn active_power_plan() -> Option<GUID> {
    unsafe {
        let mut scheme: *mut GUID = null_mut();
        if PowerGetActiveScheme(null_mut(), &mut scheme) != 0 || scheme.is_null() {
            return None;
        }
        let plan = *scheme;
        LocalFree(scheme as _);
        Some(plan)
    }
}

/// Switches to the High performance plan and returns the plan to go back to. Nothing when
/// it is already active or this PC doesn't have it.
pub fn raise_power_plan() -> Option<GUID> {
    let before = active_power_plan()?;
    if before == HIGH_PERFORMANCE || unsafe { PowerSetActiveScheme(null_mut(), &HIGH_PERFORMANCE) } != 0 {
        return None;
    }
    Some(before)
}

pub fn restore_power_plan(plan: &GUID) {
    unsafe { PowerSetActiveScheme(null_mut(), plan) };
}

/// Whether a window higher in the stack hides this one completely, so drawing it is wasted.
pub fn covered(window: HANDLE) -> bool {
    const GW_HWNDPREV: u32 = 3;
    const GWL_EXSTYLE: i32 = -20;
    // Overlays are see-through windows that span the screen; they hide nothing.
    const SEE_THROUGH: u32 = 0x80000 | 0x20;
    const DWMWA_CLOAKED: u32 = 14;
    unsafe {
        let mut mine = RECT::default();
        if IsIconic(window) != 0 || GetWindowRect(window, &mut mine) == 0 {
            return false;
        }
        let mut above = GetWindow(window, GW_HWNDPREV);
        for _ in 0..500 {
            if above.is_null() {
                break;
            }
            if IsWindowVisible(above) != 0 && IsIconic(above) == 0 && GetWindowLongPtrW(above, GWL_EXSTYLE) as u32 & SEE_THROUGH == 0 {
                let mut cloaked = 0u32;
                DwmGetWindowAttribute(above, DWMWA_CLOAKED, &mut cloaked as *mut u32 as _, 4);
                let mut rect = RECT::default();
                if cloaked == 0 && GetWindowRect(above, &mut rect) != 0 && rect.left <= mine.left && rect.top <= mine.top && rect.right >= mine.right && rect.bottom >= mine.bottom {
                    return true;
                }
            }
            above = GetWindow(above, GW_HWNDPREV);
        }
        false
    }
}

/// Opens Windows' own storage clean-up, for what Monitor deliberately leaves alone.
#[tauri::command]
pub fn open_storage_settings() {
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide("ms-settings:storagesense").as_ptr(), null(), null(), 1) };
}

pub fn set_priority_of(pid: u32, level: &str) -> Result<(), String> {
    let class = match level {
        "low" => 0x40,
        "below" => 0x4000,
        "above" => 0x8000,
        "high" => 0x80,
        _ => 0x20,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if handle.is_null() {
            return Err(last_error());
        }
        let ok = SetPriorityClass(handle, class) != 0;
        let error = last_error();
        CloseHandle(handle);
        if ok {
            Ok(())
        } else {
            Err(error)
        }
    }
}

#[tauri::command(async)]
pub fn set_priority(pid: u32, level: String) -> Result<(), String> {
    set_priority_of(pid, &level)
}

/// Opens a web page in the default browser.
#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("only web links can be opened".into());
    }
    let result = unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(&url).as_ptr(), null(), null(), 1) };
    if result > 32 {
        Ok(())
    } else {
        Err("no browser opened it".into())
    }
}

#[derive(serde::Serialize)]
pub struct SystemHooks {
    autostart: bool,
    replaces_taskmgr: bool,
}

#[tauri::command]
pub fn system_hooks() -> SystemHooks {
    let run: Option<String> = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value(RUN_NAME))
        .ok();
    let debugger: Option<String> = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(TASKMGR_KEY)
        .and_then(|k| k.get_value("Debugger"))
        .ok();
    SystemHooks {
        autostart: run.is_some(),
        replaces_taskmgr: debugger.is_some_and(|d| d.to_lowercase().contains("helm-monitor")),
    }
}

#[tauri::command]
pub fn set_autostart(on: bool) -> Result<(), String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_READ | KEY_WRITE)
        .map_err(|e| e.to_string())?;
    if on {
        // The flag lets it start straight into the tray when "Close to the tray" is on.
        key.set_value(RUN_NAME, &format!("\"{}\" --autostart", exe_path()?)).map_err(|e| e.to_string())
    } else {
        match key.delete_value(RUN_NAME) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

/// Makes Windows start this app wherever it would start Task Manager (Ctrl+Shift+Esc included).
#[tauri::command]
pub fn set_replace_taskmgr(on: bool) -> Result<(), String> {
    let admin = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::PermissionDenied => "it needs administrator rights".to_string(),
        _ => e.to_string(),
    };
    let root = RegKey::predef(HKEY_LOCAL_MACHINE);
    if on {
        let (key, _) = root.create_subkey(TASKMGR_KEY).map_err(admin)?;
        key.set_value("Debugger", &format!("\"{}\"", exe_path()?)).map_err(admin)
    } else {
        match root.open_subkey_with_flags(TASKMGR_KEY, KEY_READ | KEY_WRITE) {
            Ok(key) => match key.delete_value("Debugger") {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(admin(e)),
                _ => Ok(()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(admin(e)),
        }
    }
}
