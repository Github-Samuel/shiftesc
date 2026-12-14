//! Windows calls the `windows` crate features in use here do not cover.
#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

use std::ffi::c_void;

pub type HANDLE = *mut c_void;
pub type BOOL = i32;

#[repr(C)]
#[derive(Default)]
pub struct LUID {
    pub low: u32,
    pub high: i32,
}

#[repr(C)]
pub struct TOKEN_PRIVILEGES {
    pub count: u32,
    pub luid: LUID,
    pub attributes: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct SERVICE_STATUS {
    pub service_type: u32,
    pub current_state: u32,
    pub controls_accepted: u32,
    pub win32_exit_code: u32,
    pub service_exit_code: u32,
    pub check_point: u32,
    pub wait_hint: u32,
}

#[repr(C)]
pub struct ENUM_SERVICE_STATUS_PROCESSW {
    pub name: *const u16,
    pub display: *const u16,
    pub status: SERVICE_STATUS,
    pub pid: u32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct SHQUERYRBINFO {
    pub size: u32,
    pub bytes: i64,
    pub items: i64,
}

#[link(name = "kernel32")]
extern "system" {
    pub fn OpenProcess(access: u32, inherit: BOOL, pid: u32) -> HANDLE;
    pub fn CloseHandle(handle: HANDLE) -> BOOL;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn SetSystemFileCacheSize(min: usize, max: usize, flags: u32) -> BOOL;
    pub fn K32EmptyWorkingSet(process: HANDLE) -> BOOL;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn OpenProcessToken(process: HANDLE, access: u32, token: *mut HANDLE) -> BOOL;
    pub fn LookupPrivilegeValueW(system: *const u16, name: *const u16, luid: *mut LUID) -> BOOL;
    pub fn AdjustTokenPrivileges(token: HANDLE, disable_all: BOOL, new: *const TOKEN_PRIVILEGES, len: u32, previous: *mut c_void, returned: *mut u32) -> BOOL;
    pub fn ConvertSidToStringSidW(sid: *mut c_void, text: *mut *mut u16) -> BOOL;
    pub fn GetTokenInformation(token: HANDLE, class: u32, info: *mut c_void, len: u32, returned: *mut u32) -> BOOL;

    pub fn OpenSCManagerW(machine: *const u16, database: *const u16, access: u32) -> HANDLE;
    pub fn OpenServiceW(manager: HANDLE, name: *const u16, access: u32) -> HANDLE;
    pub fn CloseServiceHandle(handle: HANDLE) -> BOOL;
    pub fn EnumServicesStatusExW(
        manager: HANDLE,
        level: u32,
        service_type: u32,
        state: u32,
        buffer: *mut u8,
        size: u32,
        needed: *mut u32,
        returned: *mut u32,
        resume: *mut u32,
        group: *const u16,
    ) -> BOOL;
    pub fn QueryServiceConfigW(service: HANDLE, config: *mut u8, size: u32, needed: *mut u32) -> BOOL;
    pub fn QueryServiceStatus(service: HANDLE, status: *mut SERVICE_STATUS) -> BOOL;
    pub fn StartServiceW(service: HANDLE, argc: u32, argv: *const *const u16) -> BOOL;
    pub fn ControlService(service: HANDLE, control: u32, status: *mut SERVICE_STATUS) -> BOOL;
}

#[repr(C)]
#[derive(Default)]
pub struct PDH_FMT_COUNTERVALUE {
    pub status: u32,
    pub large: i64,
}

#[link(name = "pdh")]
extern "system" {
    pub fn PdhOpenQueryW(source: *const u16, user_data: usize, query: *mut HANDLE) -> u32;
    pub fn PdhAddEnglishCounterW(query: HANDLE, path: *const u16, user_data: usize, counter: *mut HANDLE) -> u32;
    pub fn PdhCollectQueryData(query: HANDLE) -> u32;
    pub fn PdhGetFormattedCounterValue(counter: HANDLE, format: u32, kind: *mut u32, value: *mut PDH_FMT_COUNTERVALUE) -> u32;
}

#[repr(C)]
pub struct PDH_FMT_COUNTERVALUE_ITEM_W {
    pub name: *const u16,
    pub value: PDH_FMT_COUNTERVALUE,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MIB_TCPROW_OWNER_PID {
    pub state: u32,
    pub local_addr: u32,
    pub local_port: u32,
    pub remote_addr: u32,
    pub remote_port: u32,
    pub pid: u32,
}

#[link(name = "pdh")]
extern "system" {
    pub fn PdhGetFormattedCounterArrayW(counter: HANDLE, format: u32, size: *mut u32, count: *mut u32, items: *mut PDH_FMT_COUNTERVALUE_ITEM_W) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn SetPriorityClass(process: HANDLE, class: u32) -> BOOL;
    pub fn QueryFullProcessImageNameW(process: HANDLE, flags: u32, name: *mut u16, size: *mut u32) -> BOOL;
    pub fn LoadLibraryExW(name: *const u16, file: HANDLE, flags: u32) -> HANDLE;
    pub fn SetDefaultDllDirectories(flags: u32) -> BOOL;
    pub fn GetSystemWindowsDirectoryW(buffer: *mut u16, size: u32) -> u32;
    pub fn IsProcessCritical(process: HANDLE, critical: *mut BOOL) -> BOOL;
    pub fn GetProcAddress(module: HANDLE, name: *const u8) -> *const c_void;
    pub fn GetProcessHandleCount(process: HANDLE, count: *mut u32) -> BOOL;
    pub fn GetPriorityClass(process: HANDLE) -> u32;
    pub fn K32EnumProcessModulesEx(process: HANDLE, modules: *mut HANDLE, size: u32, needed: *mut u32, filter: u32) -> BOOL;
    pub fn K32GetModuleFileNameExW(process: HANDLE, module: HANDLE, name: *mut u16, size: u32) -> u32;
}

#[link(name = "iphlpapi")]
extern "system" {
    pub fn GetExtendedTcpTable(table: *mut u8, size: *mut u32, sorted: BOOL, family: u32, class: u32, reserved: u32) -> u32;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn ChangeServiceConfigW(
        service: HANDLE,
        service_type: u32,
        start_type: u32,
        error_control: u32,
        binary: *const u16,
        group: *const u16,
        tag: *mut u32,
        dependencies: *const u16,
        account: *const u16,
        password: *const u16,
        display: *const u16,
    ) -> BOOL;
}

#[link(name = "ntdll")]
extern "system" {
    pub fn NtSetSystemInformation(class: i32, info: *mut c_void, len: u32) -> i32;
    pub fn NtQuerySystemInformation(class: i32, info: *mut c_void, len: u32, returned: *mut u32) -> i32;
    pub fn NtSuspendProcess(process: HANDLE) -> i32;
    pub fn NtResumeProcess(process: HANDLE) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub fn SHQueryRecycleBinW(root: *const u16, info: *mut SHQUERYRBINFO) -> i32;
    pub fn SHEmptyRecycleBinW(window: HANDLE, root: *const u16, flags: u32) -> i32;
    pub fn ShellExecuteW(window: HANDLE, verb: *const u16, file: *const u16, parameters: *const u16, directory: *const u16, show: i32) -> isize;
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq)]
pub struct GUID {
    pub a: u32,
    pub b: u16,
    pub c: u16,
    pub d: [u8; 8],
}

#[repr(C)]
pub struct SHFILEOPSTRUCTW {
    pub hwnd: HANDLE,
    pub func: u32,
    pub from: *const u16,
    pub to: *const u16,
    pub flags: u16,
    pub aborted: BOOL,
    pub mappings: *mut c_void,
    pub title: *const u16,
}

#[link(name = "user32")]
extern "system" {
    pub fn GetWindow(window: HANDLE, which: u32) -> HANDLE;
    pub fn IsWindowVisible(window: HANDLE) -> BOOL;
    pub fn IsIconic(window: HANDLE) -> BOOL;
    pub fn GetWindowRect(window: HANDLE, rect: *mut RECT) -> BOOL;
    pub fn GetWindowLongPtrW(window: HANDLE, index: i32) -> isize;
}

#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmGetWindowAttribute(window: HANDLE, attribute: u32, value: *mut c_void, size: u32) -> i32;
}

#[link(name = "powrprof")]
extern "system" {
    pub fn PowerGetActiveScheme(root: HANDLE, scheme: *mut *mut GUID) -> u32;
    pub fn PowerSetActiveScheme(root: HANDLE, scheme: *const GUID) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn SetProcessInformation(process: HANDLE, class: i32, info: *const c_void, size: u32) -> BOOL;
    pub fn LocalFree(memory: HANDLE) -> HANDLE;
    pub fn GetFileInformationByHandle(file: HANDLE, info: *mut c_void) -> BOOL;
    pub fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, free: *mut u64) -> BOOL;
}

#[link(name = "shell32")]
extern "system" {
    pub fn SHFileOperationW(op: *mut SHFILEOPSTRUCTW) -> i32;
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Reads a NUL-terminated UTF-16 string Windows handed back.
///
/// # Safety
/// `p` must be null or point at a NUL-terminated UTF-16 string.
pub unsafe fn from_wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0;
    while *p.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
}

/// The last Windows error as a short sentence fragment.
pub fn last_error() -> String {
    let e = std::io::Error::last_os_error();
    match e.raw_os_error() {
        Some(5) => "it needs administrator rights".into(),
        _ => e.to_string(),
    }
}
