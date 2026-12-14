//! Windows integration: drives, opening things, clipboard, registry.

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use tauri::{AppHandle, Manager};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, ShellExecuteW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

#[derive(Serialize)]
pub struct Drive {
    path: String,
    label: String,
    fs: String,
    kind: u32, // 2 removable, 3 fixed, 4 network, 5 optical
    total: u64,
    free: u64,
}

#[tauri::command(async)]
pub fn drives() -> Vec<Drive> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let path = format!("{}:\\", (b'A' + i as u8) as char);
        let root = HSTRING::from(path.as_str());
        let kind = unsafe { GetDriveTypeW(&root) };
        let (mut label, mut fs) = ([0u16; 261], [0u16; 261]);
        let (mut total, mut free) = (0u64, 0u64);
        unsafe {
            let _ = GetVolumeInformationW(&root, Some(&mut label), None, None, None, Some(&mut fs));
            let _ = GetDiskFreeSpaceExW(&root, None, Some(&mut total), Some(&mut free));
        }
        out.push(Drive { path, label: wide_to_string(&label), fs: wide_to_string(&fs), kind, total, free });
    }
    out
}

#[derive(Serialize)]
pub struct Place {
    name: &'static str,
    icon: &'static str,
    path: String,
}

#[tauri::command]
pub fn places() -> Vec<Place> {
    let Ok(home) = std::env::var("USERPROFILE") else { return Vec::new() };
    let mut out = vec![Place { name: "Home folder", icon: "user", path: home.clone() }];
    for (name, icon, sub) in [
        ("Desktop", "desktop", "Desktop"),
        ("Downloads", "download", "Downloads"),
        ("Documents", "doc", "Documents"),
        ("Pictures", "image", "Pictures"),
        ("Music", "music", "Music"),
        ("Videos", "video", "Videos"),
    ] {
        let path = format!("{home}\\{sub}");
        if std::path::Path::new(&path).is_dir() {
            out.push(Place { name, icon, path });
        }
    }
    out
}

#[tauri::command]
pub fn open_path(path: String) -> Result<(), String> {
    let file = HSTRING::from(path.as_str());
    let dir = std::path::Path::new(&path)
        .parent()
        .map(|p| HSTRING::from(p.to_string_lossy().as_ref()))
        .unwrap_or_default();
    let code = unsafe { ShellExecuteW(None, w!("open"), &file, PCWSTR::null(), &dir, SW_SHOWNORMAL) };
    if code.0 as usize > 32 {
        Ok(())
    } else {
        // No app is set for this file type: fall back to the "Open with" picker.
        open_with(path)
    }
}

#[tauri::command]
pub fn open_with(path: String) -> Result<(), String> {
    Command::new("rundll32.exe")
        .args(["shell32.dll,OpenAs_RunDLL", &path])
        .spawn()
        .map(|_| ())
        .map_err(err)
}

#[tauri::command]
pub fn show_properties(path: String) -> Result<(), String> {
    let file = HSTRING::from(path.as_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        lpVerb: w!("properties"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(err)
}

#[tauri::command]
pub fn open_terminal(dir: String) -> Result<(), String> {
    if Command::new("wt.exe").args(["-d", &dir]).spawn().is_ok() {
        return Ok(());
    }
    Command::new("cmd.exe")
        .args(["/c", "start", "powershell.exe", "-NoExit"])
        .current_dir(&dir)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(err)
}

#[tauri::command]
pub fn open_in_editor(path: String) -> Result<(), String> {
    Command::new("cmd.exe")
        .args(["/c", "code", &path])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|_| "VS Code's `code` command isn't on PATH.".to_string())
}

#[tauri::command]
pub fn clipboard_set_files(paths: Vec<String>) -> Result<(), String> {
    use clipboard_win::{formats, Clipboard, Setter};
    let _clip = Clipboard::new_attempts(10).map_err(err)?;
    formats::FileList.write_clipboard(&paths).map_err(err)
}

#[tauri::command]
pub fn clipboard_get_files() -> Vec<String> {
    use clipboard_win::{formats, Clipboard, Getter};
    let Ok(_clip) = Clipboard::new_attempts(10) else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    let _ = formats::FileList.read_clipboard(&mut out);
    out
}

fn state_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(err)?;
    std::fs::create_dir_all(&dir).map_err(err)?;
    Ok(dir.join("state.json"))
}

#[tauri::command]
pub fn load_state(app: AppHandle) -> Option<String> {
    std::fs::read_to_string(state_file(&app).ok()?).ok()
}

#[tauri::command]
pub fn save_state(app: AppHandle, json: String) -> Result<(), String> {
    let file = state_file(&app)?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(err)?;
    std::fs::rename(&tmp, &file).map_err(err)
}

// ---- "Open folders with Helm" (per-user, reversible) ------------------------

const HANDLER_CLASSES: [&str; 2] = ["Directory", "Drive"];

#[tauri::command]
pub fn get_folder_handler() -> bool {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    hkcu.open_subkey("Software\\Classes\\Directory\\shell")
        .and_then(|k| k.get_value::<String, _>(""))
        .is_ok_and(|v| v == "helm")
}

#[tauri::command]
pub fn set_folder_handler(enabled: bool) -> Result<(), String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let exe = std::env::current_exe().map_err(err)?;
    for class in HANDLER_CLASSES {
        let shell_path = format!("Software\\Classes\\{class}\\shell");
        if enabled {
            let (shell, _) = hkcu.create_subkey(&shell_path).map_err(err)?;
            let (verb, _) = shell.create_subkey("helm").map_err(err)?;
            verb.set_value("", &"Open in Helm").map_err(err)?;
            let (cmd, _) = verb.create_subkey("command").map_err(err)?;
            cmd.set_value("", &format!("\"{}\" \"%1\"", exe.display())).map_err(err)?;
            shell.set_value("", &"helm").map_err(err)?;
        } else if let Ok(shell) = hkcu.open_subkey_with_flags(&shell_path, winreg::enums::KEY_ALL_ACCESS) {
            let _ = shell.delete_value("");
            let _ = shell.delete_subkey_all("helm");
        }
    }
    Ok(())
}

