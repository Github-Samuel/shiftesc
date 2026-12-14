//! Apps that start with Windows: the Run keys and the Startup folders.
//!
//! Turning one off writes the same `StartupApproved` flag Task Manager and Settings use,
//! so the entry itself stays and can be turned back on from any of them.

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use winreg::enums::{RegType, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, KEY_WRITE};
use winreg::{RegKey, RegValue, HKEY};

const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

struct Source {
    id: &'static str,
    hive: HKEY,
    /// Registry key listing the entries, or `None` for a Startup folder.
    run: Option<&'static str>,
    approved: &'static str,
    label: &'static str,
}

const SOURCES: [Source; 5] = [
    Source {
        id: "user",
        hive: HKEY_CURRENT_USER,
        run: Some(r"Software\Microsoft\Windows\CurrentVersion\Run"),
        approved: "Run",
        label: "Your account",
    },
    Source {
        id: "machine",
        hive: HKEY_LOCAL_MACHINE,
        run: Some(r"Software\Microsoft\Windows\CurrentVersion\Run"),
        approved: "Run",
        label: "All users",
    },
    Source {
        id: "machine32",
        hive: HKEY_LOCAL_MACHINE,
        run: Some(r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"),
        approved: "Run32",
        label: "All users (32-bit)",
    },
    Source { id: "folder", hive: HKEY_CURRENT_USER, run: None, approved: "StartupFolder", label: "Your Startup folder" },
    Source { id: "folder-all", hive: HKEY_LOCAL_MACHINE, run: None, approved: "StartupFolder", label: "Shared Startup folder" },
];

#[derive(Serialize)]
pub struct StartupApp {
    id: String,
    name: String,
    command: String,
    /// The file to take the icon from and to show in the file manager.
    path: String,
    source: &'static str,
    enabled: bool,
    /// Changing it writes under HKEY_LOCAL_MACHINE.
    admin: bool,
}

fn folder(source: &Source) -> Option<PathBuf> {
    let base = if source.hive == HKEY_CURRENT_USER { "APPDATA" } else { "ProgramData" };
    Some(PathBuf::from(std::env::var_os(base)?).join(r"Microsoft\Windows\Start Menu\Programs\Startup"))
}

fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else { break };
        let name = &rest[start + 1..start + 1 + len];
        out.push_str(&rest[..start]);
        match std::env::var(name) {
            Ok(value) => out.push_str(&value),
            Err(_) => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out + rest
}

/// The program a startup command runs, without its arguments.
fn program(command: &str) -> String {
    let command = expand_env(command.trim());
    if let Some(quoted) = command.strip_prefix('"') {
        return quoted.split('"').next().unwrap_or_default().to_string();
    }
    match command.to_lowercase().find(".exe") {
        Some(end) => command[..end + 4].to_string(),
        None => command.split(' ').next().unwrap_or_default().to_string(),
    }
}

fn is_enabled(approved: &Option<RegKey>, name: &str) -> bool {
    // An odd first byte means off. No value at all means nobody has turned it off.
    approved
        .as_ref()
        .and_then(|k| k.get_raw_value(name).ok())
        .and_then(|v| v.bytes.first().copied())
        .is_none_or(|b| b % 2 == 0)
}

#[tauri::command(async)]
pub fn startup_apps() -> Vec<StartupApp> {
    let mut apps = Vec::new();
    for source in &SOURCES {
        let hive = RegKey::predef(source.hive);
        let approved = hive.open_subkey_with_flags(format!(r"{APPROVED}\{}", source.approved), KEY_READ | KEY_WOW64_64KEY).ok();
        let admin = source.hive == HKEY_LOCAL_MACHINE;
        let mut add = |name: String, command: String, path: String| {
            apps.push(StartupApp {
                id: format!("{}|{name}", source.id),
                enabled: is_enabled(&approved, &name),
                name,
                command,
                path,
                source: source.label,
                admin,
            })
        };
        match source.run {
            Some(run) => {
                let Ok(key) = hive.open_subkey_with_flags(run, KEY_READ | KEY_WOW64_64KEY) else { continue };
                for (name, value) in key.enum_values().flatten() {
                    if name.is_empty() || !matches!(value.vtype, RegType::REG_SZ | RegType::REG_EXPAND_SZ) {
                        continue;
                    }
                    let Ok(command) = key.get_value::<String, _>(&name) else { continue };
                    let path = program(&command);
                    add(name, command, path);
                }
            }
            None => {
                let Some(dir) = folder(source) else { continue };
                let Ok(entries) = std::fs::read_dir(&dir) else { continue };
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.eq_ignore_ascii_case("desktop.ini") {
                        continue;
                    }
                    let path = entry.path().to_string_lossy().into_owned();
                    add(name, path.clone(), path);
                }
            }
        }
    }
    scheduled_tasks(&mut apps);
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// The text between `<tag>` and `</tag>`, when both are there.
fn between<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let start = xml.find(&format!("<{tag}>"))? + tag.len() + 2;
    Some(&xml[start..start + xml[start..].find(&format!("</{tag}>"))?])
}

/// Adds scheduled tasks that run at sign-in or at boot. Windows' own tasks are left out:
/// there are hundreds and turning them off breaks things.
fn scheduled_tasks(apps: &mut Vec<StartupApp>) {
    let Some(root) = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join(r"System32\Tasks")) else { return };
    let mut pending = vec![root.clone()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if entry.file_name() != "Microsoft" {
                    pending.push(path);
                }
                continue;
            }
            // Task files are UTF-16 XML.
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            let xml = String::from_utf16_lossy(&units);
            if !xml.contains("<LogonTrigger") && !xml.contains("<BootTrigger") {
                continue;
            }
            let Some(command) = between(&xml, "Command") else { continue };
            let task = format!(r"\{}", path.strip_prefix(&root).unwrap_or(&path).to_string_lossy());
            apps.push(StartupApp {
                id: format!("task|{task}"),
                name: entry.file_name().to_string_lossy().into_owned(),
                command: format!("{command} {}", between(&xml, "Arguments").unwrap_or_default()).trim().to_string(),
                path: program(command),
                source: "Scheduled task",
                enabled: !between(&xml, "Settings").is_some_and(|s| s.contains("<Enabled>false</Enabled>")),
                admin: true,
            });
        }
    }
}

#[tauri::command]
pub fn set_startup(id: String, enabled: bool) -> Result<(), String> {
    let (source_id, name) = id.split_once('|').ok_or("unknown entry")?;
    if source_id == "task" {
        let output = std::process::Command::new("schtasks")
            .args(["/change", "/tn", name, if enabled { "/enable" } else { "/disable" }])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| e.to_string())?;
        return if output.status.success() { Ok(()) } else { Err("Windows refused, most tasks need administrator rights".into()) };
    }
    let source = SOURCES.iter().find(|s| s.id == source_id).ok_or("unknown entry")?;
    let (key, _) = RegKey::predef(source.hive)
        .create_subkey_with_flags(format!(r"{APPROVED}\{}", source.approved), KEY_READ | KEY_WRITE | KEY_WOW64_64KEY)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => "it applies to all users, so it needs administrator rights".to_string(),
            _ => e.to_string(),
        })?;
    let mut bytes = vec![0u8; 12];
    bytes[0] = if enabled { 2 } else { 3 };
    key.set_raw_value(name, &RegValue { bytes, vtype: RegType::REG_BINARY }).map_err(|e| e.to_string())
}

/// What one app cost while Windows was starting, as Windows itself measured it.
#[derive(Serialize)]
pub struct Impact {
    /// The program's full path, lower case.
    path: String,
    cpu_ms: u64,
    disk_bytes: u64,
}

/// The number between `<tag ...>` and `</tag>` in `xml`.
fn reading(xml: &str, tag: &str) -> u64 {
    let Some(start) = xml.find(&format!("<{tag}")) else { return 0 };
    let rest = &xml[start..];
    let Some(open) = rest.find('>') else { return 0 };
    rest[open + 1..].split('<').next().and_then(|n| n.trim().parse().ok()).unwrap_or(0)
}

fn parse_impact(xml: &str) -> Vec<Impact> {
    let mut all: Vec<Impact> = Vec::new();
    for block in xml.split("<Process ").skip(1) {
        let Some(path) = block.split("Name=\"").nth(1).and_then(|rest| rest.split('"').next()) else { continue };
        let path = path.to_lowercase();
        // Microseconds of processor and bytes of disk.
        let (cpu_ms, disk_bytes) = (reading(block, "CpuUsage") / 1000, reading(block, "DiskUsage"));
        match all.iter_mut().find(|i| i.path == path) {
            Some(found) => {
                found.cpu_ms += cpu_ms;
                found.disk_bytes += disk_bytes;
            }
            None => all.push(Impact { path, cpu_ms, disk_bytes }),
        }
    }
    all
}

/// Each startup app's cost at the last start of Windows. Windows keeps these records where
/// only an administrator can read them.
#[tauri::command(async)]
pub fn startup_impact() -> Result<Vec<Impact>, String> {
    let dir = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("no Windows folder")?).join(r"System32\wdi\LogFiles\StartupInfo");
    let newest = std::fs::read_dir(&dir)
        .map_err(|_| "admin".to_string())?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("xml")))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .ok_or("Windows hasn't measured a startup yet.")?;
    let bytes = std::fs::read(newest.path()).map_err(|_| "admin".to_string())?;
    // The file is UTF-16 with a byte-order mark.
    let units: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    Ok(parse_impact(String::from_utf16_lossy(&units).trim_start_matches('\u{feff}')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_records_are_read() {
        let xml = r#"<?xml version="1.0"?><StartupData>
<Process Name="C:\Program Files\App\App.exe" PID="10" StartedInTraceSec="3.1">
<StartTime>2026/01/01:10:00:00.1</StartTime><CommandLine><![CDATA["C:\Program Files\App\App.exe" -x]]></CommandLine>
<DiskUsage Units="bytes">5000000</DiskUsage><CpuUsage Units="us">1500000</CpuUsage></Process>
<Process Name="C:\Program Files\App\App.exe" PID="11"><DiskUsage Units="bytes">1</DiskUsage><CpuUsage Units="us">2000</CpuUsage></Process>
<Process Name="C:\Other\o.exe" PID="12"><CpuUsage Units="us">900</CpuUsage></Process>
</StartupData>"#;
        let all = parse_impact(xml);
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].path.as_str(), all[0].cpu_ms, all[0].disk_bytes), (r"c:\program files\app\app.exe", 1502, 5000001));
        assert_eq!((all[1].cpu_ms, all[1].disk_bytes), (0, 0));
    }
}
