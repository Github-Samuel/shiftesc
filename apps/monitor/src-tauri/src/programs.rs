//! Installed desktop programs, as Windows lists them, and starting their uninstallers.

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::process::Command;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
use winreg::{RegKey, HKEY};

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The three places programs register themselves: for everyone (64- and 32-bit) and for this user.
const PLACES: [(&str, HKEY, u32); 3] = [("m64", HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), ("m32", HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY), ("user", HKEY_CURRENT_USER, 0)];

#[derive(Serialize)]
pub struct Program {
    /// Where it is registered, so uninstalling reads the command from Windows, not from the window.
    id: String,
    name: String,
    version: String,
    publisher: String,
    /// What the installer said it takes. Zero when it didn't say.
    bytes: u64,
    /// YYYY-MM-DD, or empty.
    installed: String,
    /// A file to take the icon from.
    icon: String,
}

fn open(place: &str) -> Option<RegKey> {
    let (_, root, view) = PLACES.iter().find(|(id, _, _)| *id == place)?;
    RegKey::predef(*root).open_subkey_with_flags(UNINSTALL, KEY_READ | view).ok()
}

fn text(key: &RegKey, name: &str) -> String {
    key.get_value::<String, _>(name).unwrap_or_default().trim().to_string()
}

fn number(key: &RegKey, name: &str) -> u32 {
    key.get_value::<u32, _>(name).unwrap_or(0)
}

/// How to start the uninstaller registered under `key`.
fn command(key: &RegKey, name: &str) -> String {
    let given = text(key, "UninstallString");
    // Windows Installer packages often register "change" (/I); removing is /X with the same id.
    if number(key, "WindowsInstaller") == 1 && name.starts_with('{') {
        return format!("MsiExec.exe /X{name}");
    }
    given
}

#[tauri::command(async)]
pub fn programs() -> Vec<Program> {
    let mut all: Vec<Program> = Vec::new();
    for (place, _, _) in PLACES {
        let Some(list) = open(place) else { continue };
        for entry in list.enum_keys().flatten() {
            let Ok(key) = list.open_subkey(&entry) else { continue };
            let name = text(&key, "DisplayName");
            // Parts of other programs and Windows updates register here too.
            if name.is_empty() || number(&key, "SystemComponent") == 1 || !text(&key, "ParentKeyName").is_empty() || command(&key, &entry).is_empty() {
                continue;
            }
            let version = text(&key, "DisplayVersion");
            if all.iter().any(|p| p.name == name && p.version == version) {
                continue;
            }
            let date = text(&key, "InstallDate");
            let installed = if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) { format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..]) } else { String::new() };
            // "C:\App\app.exe,0": the number picks an icon inside the file.
            let icon = text(&key, "DisplayIcon");
            let icon = icon.rsplit_once(',').filter(|(_, index)| index.trim().parse::<i32>().is_ok()).map(|(file, _)| file).unwrap_or(&icon).trim_matches('"').to_string();
            all.push(Program { id: format!("{place}|{entry}"), name, version, publisher: text(&key, "Publisher"), bytes: number(&key, "EstimatedSize") as u64 * 1024, installed, icon });
        }
    }
    all.sort_by_key(|p| p.name.to_lowercase());
    all
}

/// Starts the program's own uninstaller, which asks whatever it needs to ask.
#[tauri::command(async)]
pub fn uninstall_program(id: String) -> Result<(), String> {
    let (place, entry) = id.split_once('|').ok_or("unknown program")?;
    let key = open(place).and_then(|list| list.open_subkey(entry).ok()).ok_or("It is no longer installed.")?;
    let run = command(&key, entry);
    if run.is_empty() {
        return Err("It has no uninstaller.".into());
    }
    // The command is a whole command line, quotes and all, so cmd gets it as written.
    Command::new("cmd").raw_arg(format!("/C \"{run}\"")).creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ()).map_err(|e| e.to_string())
}
