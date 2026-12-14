//! Administrator rights, privileges, and the settings that live in the registry.

use crate::ffi::*;
use std::ptr::{null, null_mut};
use tauri::AppHandle;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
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
const RUN_NAME: &str = "ShiftEsc";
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
    let result = unsafe { ShellExecuteW(null_mut(), wide("runas").as_ptr(), wide(&exe).as_ptr(), wide("--elevated").as_ptr(), null(), 1) };
    if result <= 32 {
        return Err("Windows didn't start it. The prompt was probably declined.".into());
    }
    app.exit(0);
    Ok(())
}

/// Whether a process may be ended, frozen or slowed: not this app, and not the kernel's own
/// two (pid 0, the idle process, and pid 4, System).
pub fn may_touch(pid: u32) -> bool {
    pid > 4 && pid != std::process::id()
}

/// Whether Windows itself goes down with this process (csrss, wininit, some services).
/// Ending or freezing one is a blue screen, so nothing here may do either.
pub fn critical(pid: u32) -> bool {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut flag = 0;
        let ok = IsProcessCritical(handle, &mut flag) != 0;
        CloseHandle(handle);
        ok && flag != 0
    }
}

/// The file a running process was started from, when Windows will say.
pub fn image_path(pid: u32) -> Option<String> {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len) != 0;
        CloseHandle(handle);
        ok.then(|| String::from_utf16_lossy(&path[..len as usize]))
    }
}

/// Whether another copy of this app is running under `pid`.
pub fn is_this_app(pid: u32) -> bool {
    let name = |path: String| path.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
    pid != std::process::id() && image_path(pid).map(name).is_some_and(|file| exe_path().ok().map(name) == Some(file))
}

/// Freezes or thaws every thread of a process. A process Windows depends on is never frozen.
pub fn suspend_pid(pid: u32, suspended: bool) -> bool {
    if suspended && critical(pid) {
        return false;
    }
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
    let pids: Vec<u32> = pids.into_iter().filter(|p| may_touch(*p)).collect();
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
    let done = pids.iter().filter(|pid| may_touch(**pid)).filter(|pid| set_efficiency_of(**pid, on).map_err(|e| error = Some(e)).is_ok()).count() as u32;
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
                if cloaked == 0
                    && GetWindowRect(above, &mut rect) != 0
                    && rect.left <= mine.left
                    && rect.top <= mine.top
                    && rect.right >= mine.right
                    && rect.bottom >= mine.bottom
                {
                    return true;
                }
            }
            above = GetWindow(above, GW_HWNDPREV);
        }
        false
    }
}

/// Opens Windows' own storage clean-up, for what ShiftEsc deliberately leaves alone.
#[tauri::command]
pub fn open_storage_settings() {
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide("ms-settings:storagesense").as_ptr(), null(), null(), 1) };
}

pub fn set_priority_of(pid: u32, level: &str) -> Result<(), String> {
    let class = match level {
        "low" => 0x40,
        "below" => 0x4000,
        "normal" => 0x20,
        "above" => 0x8000,
        "high" => 0x80,
        _ => return Err("unknown priority".into()),
    };
    if !may_touch(pid) {
        return Err("it is part of Windows".into());
    }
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
    /// Task Manager is replaced, but by a copy of this app that is somewhere else or gone.
    /// Until that is put right, nothing opens where Task Manager should.
    taskmgr_stale: bool,
}

/// What Windows starts in place of Task Manager, when anything.
fn taskmgr_debugger() -> Option<String> {
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(TASKMGR_KEY).and_then(|k| k.get_value("Debugger")).ok()
}

/// Whether a `Debugger` value starts this app, at this path or another.
fn is_ours(debugger: &str) -> bool {
    let file = debugger.trim().trim_matches('"').rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
    file == "shiftesc.exe" || file == "helm-monitor.exe"
}

/// Whether a `Debugger` value starts the copy that is running now.
fn points_here(debugger: &str, exe: &str) -> bool {
    debugger.trim().trim_matches('"').eq_ignore_ascii_case(exe)
}

/// Run at every start. The registry holds the full path of the app that replaces Task
/// Manager; if this app has since moved, that path opens nothing. With administrator rights
/// the path is corrected, without them it is only logged and the settings page offers the fix.
pub fn repair_taskmgr_hook() {
    let (Some(debugger), Ok(exe)) = (taskmgr_debugger(), exe_path()) else { return };
    if !is_ours(&debugger) || points_here(&debugger, &exe) {
        return;
    }
    match set_replace_taskmgr(true) {
        Ok(()) => crate::log::log_info!("Task Manager replacement pointed at {debugger}; now points at this copy"),
        Err(e) => crate::log::log_warn!("Task Manager replacement points at {debugger}, not this copy, and could not be corrected: {e}"),
    }
}

#[tauri::command]
pub fn system_hooks() -> SystemHooks {
    let run: Option<String> = RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY).and_then(|k| k.get_value(RUN_NAME)).ok();
    let debugger = taskmgr_debugger().filter(|d| is_ours(d));
    let here = exe_path().ok();
    SystemHooks {
        autostart: run.is_some(),
        replaces_taskmgr: debugger.is_some(),
        taskmgr_stale: debugger.is_some_and(|d| here.is_none_or(|exe| !points_here(&d, &exe))),
    }
}

#[tauri::command]
pub fn set_autostart(on: bool) -> Result<(), String> {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_READ | KEY_WRITE).map_err(|e| e.to_string())?;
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

/// Whether `exe` sits under Program Files, which only administrators can write to. The
/// folder's place comes from the machine's registry, not from the environment, which any
/// program can change for the ones it starts.
fn installed_for_all_users(exe: &str) -> bool {
    let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion") else { return false };
    ["ProgramFilesDir", "ProgramFilesDir (x86)", "ProgramW6432Dir"].iter().filter_map(|name| key.get_value::<String, _>(name).ok()).any(|dir| under(exe, &dir))
}

/// Whether `path` is inside `dir`, compared by whole folder names and without regard to case.
fn under(path: &str, dir: &str) -> bool {
    let dir = dir.trim_end_matches(['\\', '/']).to_lowercase();
    let path = path.to_lowercase();
    !dir.is_empty() && path.strip_prefix(&dir).is_some_and(|rest| rest.starts_with(['\\', '/']))
}

/// For the uninstaller: undoes what this app registered with Windows, so nothing points at
/// a file that is about to be deleted. Giving Task Manager back needs administrator rights;
/// without them this starts itself again with them and waits. Returns whether Task Manager
/// is its own again, so the uninstaller can stop when it is not.
pub fn unhook() -> bool {
    let _ = set_autostart(false);
    let hooked = || taskmgr_debugger().is_some_and(|d| is_ours(&d));
    if !hooked() {
        return true;
    }
    if elevated() {
        return set_replace_taskmgr(false).is_ok();
    }
    let Ok(exe) = exe_path() else { return false };
    let (exe, verb, args) = (HSTRING::from(exe), HSTRING::from("runas"), HSTRING::from("--unhook"));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: 0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut info).is_ok() && !info.hProcess.is_invalid() {
            WaitForSingleObject(info.hProcess, 30_000);
            let _ = windows::Win32::Foundation::CloseHandle(info.hProcess);
        }
    }
    // A declined prompt leaves the hook in place.
    !hooked()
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
        // The value is read by everything that opens Task Manager, administrators included.
        // Pointing it into a folder any program can write to would hand them those rights.
        if !installed_for_all_users(&exe_path()?) {
            return Err("ShiftEsc has to be installed for all users first. From this folder, other programs could replace it".into());
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernel_and_this_app_are_off_limits() {
        assert!(!may_touch(0));
        assert!(!may_touch(4));
        assert!(!may_touch(std::process::id()));
        assert!(may_touch(u32::MAX));
    }

    #[test]
    fn unknown_priorities_are_refused() {
        assert_eq!(set_priority_of(u32::MAX, "realtime"), Err("unknown priority".to_string()));
        assert_eq!(set_priority_of(4, "high"), Err("it is part of Windows".to_string()));
    }

    #[test]
    fn only_web_links_open() {
        assert!(open_url("file:///C:/Windows/System32/calc.exe".into()).is_err());
        assert!(open_url("http://example.com".into()).is_err());
        assert!(open_url("calc.exe".into()).is_err());
    }

    #[test]
    fn recognises_its_own_task_manager_hook() {
        assert!(is_ours(r#""C:\Program Files\ShiftEsc\shiftesc.exe""#));
        assert!(is_ours(r"C:\old\helm-monitor.exe"));
        assert!(!is_ours(r#""C:\Tools\procexp64.exe""#));
        assert!(!is_ours(r"C:\not-shiftesc.exe.bak"));
        assert!(points_here(r#""C:\Apps\ShiftEsc.exe""#, r"c:\apps\shiftesc.exe"));
        assert!(!points_here(r#""C:\Old\shiftesc.exe""#, r"C:\Apps\shiftesc.exe"));
    }

    #[test]
    fn inside_a_folder_means_whole_folder_names() {
        assert!(under(r"C:\Program Files\ShiftEsc\shiftesc.exe", r"C:\Program Files"));
        assert!(under(r"c:\program files\ShiftEsc\shiftesc.exe", r"C:\Program Files\"));
        assert!(!under(r"C:\Program Files Fake\shiftesc.exe", r"C:\Program Files"));
        assert!(!under(r"C:\Program Files", r"C:\Program Files"));
        assert!(!under(r"C:\Users\me\shiftesc.exe", ""));
    }

    #[test]
    fn windows_own_processes_are_never_frozen() {
        // Pid 4 can't be opened without rights, and an unknown pid is not critical.
        assert!(!critical(u32::MAX));
        assert!(!suspend_pid(u32::MAX, true));
    }

    #[test]
    fn a_dev_build_may_not_replace_task_manager() {
        // The test binary runs from the build folder, which is not Program Files.
        assert!(!installed_for_all_users(&exe_path().unwrap()));
    }
}
