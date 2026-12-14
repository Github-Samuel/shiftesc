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
    Source { id: "user", hive: HKEY_CURRENT_USER, run: Some(r"Software\Microsoft\Windows\CurrentVersion\Run"), approved: "Run", label: "Your account" },
    Source { id: "machine", hive: HKEY_LOCAL_MACHINE, run: Some(r"Software\Microsoft\Windows\CurrentVersion\Run"), approved: "Run", label: "All users" },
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
    // Lower-cased letter by letter in ASCII only, so the position found is a position in `command` too.
    match command.to_ascii_lowercase().find(".exe") {
        Some(end) => command[..end + 4].to_string(),
        None => command.split(' ').next().unwrap_or_default().to_string(),
    }
}

fn is_enabled(approved: &Option<RegKey>, name: &str) -> bool {
    flag_enabled(approved.as_ref().and_then(|k| k.get_raw_value(name).ok()).and_then(|v| v.bytes.first().copied()))
}

/// An odd first byte means off. No value at all means nobody has turned it off.
fn flag_enabled(first: Option<u8>) -> bool {
    first.is_none_or(|b| b % 2 == 0)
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

/// Text from a file Windows wrote as UTF-16.
fn utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    String::from_utf16_lossy(&units)
}

/// What a task's file says about it.
struct Task {
    command: String,
    path: String,
    enabled: bool,
}

/// Reads a task's XML. Nothing for a task that doesn't run at sign-in or at boot, or runs no program.
fn parse_task(xml: &str) -> Option<Task> {
    if !xml.contains("<LogonTrigger") && !xml.contains("<BootTrigger") {
        return None;
    }
    let command = between(xml, "Command")?;
    Some(Task {
        command: format!("{command} {}", between(xml, "Arguments").unwrap_or_default()).trim().to_string(),
        path: program(command),
        enabled: !between(xml, "Settings").is_some_and(|s| s.contains("<Enabled>false</Enabled>")),
    })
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
            let Some(task) = parse_task(&utf16(&bytes)) else { continue };
            let name = format!(r"\{}", path.strip_prefix(&root).unwrap_or(&path).to_string_lossy());
            apps.push(StartupApp {
                id: format!("task|{name}"),
                name: entry.file_name().to_string_lossy().into_owned(),
                command: task.command,
                path: task.path,
                source: "Scheduled task",
                enabled: task.enabled,
                admin: true,
            });
        }
    }
}

#[tauri::command]
pub fn set_startup(id: String, enabled: bool) -> Result<(), String> {
    let (source_id, name) = id.split_once('|').ok_or("unknown entry")?;
    if source_id == "task" {
        // A task's name is its path in the task library. Anything else would be read by
        // schtasks as another switch.
        if !name.starts_with('\\') || name.contains('"') {
            return Err("unknown entry".into());
        }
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
    Ok(parse_impact(utf16(&bytes).trim_start_matches('\u{feff}')))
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

    #[test]
    fn records_without_a_name_or_a_number_are_read_as_far_as_they_go() {
        assert!(parse_impact("").is_empty());
        assert!(parse_impact("<StartupData></StartupData>").is_empty());
        let xml = r#"<Process PID="1"><CpuUsage Units="us">5000</CpuUsage></Process>
<Process Name="C:\A\A.EXE"><CpuUsage Units="us">not a number</CpuUsage><DiskUsage Units="bytes"> 42 </DiskUsage></Process>
<Process Name="C:\B\b.exe"><CpuUsage Units="us">999999"#;
        let all = parse_impact(xml);
        assert_eq!(all.iter().map(|i| (i.path.as_str(), i.cpu_ms, i.disk_bytes)).collect::<Vec<_>>(), [(r"c:\a\a.exe", 0, 42), (r"c:\b\b.exe", 999, 0)]);
        assert_eq!(reading("<Other>5</Other>", "CpuUsage"), 0);
        assert_eq!(reading("<CpuUsage", "CpuUsage"), 0);
    }

    #[test]
    fn the_program_is_cut_out_of_a_startup_command() {
        assert_eq!(program(r#""C:\Program Files\App\app.exe" --minimized"#), r"C:\Program Files\App\app.exe");
        assert_eq!(program(r"  C:\Program Files\App\app.exe --minimized"), r"C:\Program Files\App\app.exe");
        assert_eq!(program(r"C:\Tools\APP.EXE /s"), r"C:\Tools\APP.EXE");
        assert_eq!(program(r"C:\Tools\app.exe"), r"C:\Tools\app.exe");
        assert_eq!(program("rundll32 shell32.dll,Control_RunDLL"), "rundll32");
        assert_eq!(program(r#""C:\never closed\app.exe"#), r"C:\never closed\app.exe");
        assert_eq!(program(""), "");
    }

    #[test]
    fn a_program_path_with_letters_that_change_size_in_lower_case_is_cut_in_the_right_place() {
        // A Turkish capital I with a dot is two bytes and its lower case three, the Kelvin sign
        // three and its lower case one: positions in the lower-cased text are not positions here.
        assert_eq!(program("C:\\\u{130}\u{15f}\\app.exe -silent"), "C:\\\u{130}\u{15f}\\app.exe");
        assert_eq!(program("C:\\\u{212a}\u{212a}\\a.exe\u{e9}\u{e9}"), "C:\\\u{212a}\u{212a}\\a.exe");
    }

    #[test]
    fn folders_named_between_percent_signs_are_filled_in() {
        let windows = std::env::var("SystemRoot").unwrap();
        assert_eq!(expand_env(r"%SystemRoot%\System32\x.exe"), format!(r"{windows}\System32\x.exe"));
        assert_eq!(expand_env("%systemroot%|%SystemRoot%"), format!("{windows}|{windows}"));
        // A name Windows doesn't know is left as written, and so is a lone percent sign.
        assert_eq!(expand_env(r"%HELM_TEST_NO_SUCH_NAME%\x.exe -a"), r"%HELM_TEST_NO_SUCH_NAME%\x.exe -a");
        assert_eq!(expand_env("app.exe --volume 100%"), "app.exe --volume 100%");
        assert_eq!(expand_env("%%"), "%%");
        assert_eq!(expand_env(""), "");
        assert_eq!(program(r"%SystemRoot%\System32\cmd.exe /c start"), format!(r"{windows}\System32\cmd.exe"));
    }

    #[test]
    fn text_between_tags_is_found_only_when_both_are_there() {
        assert_eq!(between("<a><Command>x.exe</Command></a>", "Command"), Some("x.exe"));
        assert_eq!(between("<Command></Command>", "Command"), Some(""));
        assert_eq!(between("<Command>x.exe", "Command"), None);
        assert_eq!(between("x.exe</Command>", "Command"), None);
        assert_eq!(between("<Commands>x</Commands>", "Command"), None);
    }

    fn task_xml(trigger: &str, settings: &str, exec: &str) -> String {
        format!("\u{feff}<?xml version=\"1.0\" encoding=\"UTF-16\"?><Task><Triggers>{trigger}</Triggers><Settings>{settings}</Settings><Actions><Exec>{exec}</Exec></Actions></Task>")
    }

    #[test]
    fn a_task_that_runs_at_sign_in_or_boot_is_read() {
        let task = parse_task(&task_xml(
            "<LogonTrigger><Enabled>true</Enabled></LogonTrigger>",
            "<Enabled>true</Enabled>",
            r#"<Command>"C:\Program Files\Up\updater.exe"</Command><Arguments>/silent /boot</Arguments>"#,
        ))
        .unwrap();
        assert_eq!(
            (task.command.as_str(), task.path.as_str(), task.enabled),
            (r#""C:\Program Files\Up\updater.exe" /silent /boot"#, r"C:\Program Files\Up\updater.exe", true)
        );
        let task = parse_task(&task_xml("<BootTrigger />", "<Hidden>true</Hidden><Enabled>false</Enabled>", r"<Command>C:\Tools\sync.exe</Command>")).unwrap();
        assert_eq!((task.command.as_str(), task.path.as_str(), task.enabled), (r"C:\Tools\sync.exe", r"C:\Tools\sync.exe", false));
        // A trigger switched off is not the task switched off.
        assert!(parse_task(&task_xml("<LogonTrigger><Enabled>false</Enabled></LogonTrigger>", "", "<Command>a.exe</Command>")).unwrap().enabled);
    }

    #[test]
    fn tasks_that_run_at_other_times_or_run_no_program_are_left_out() {
        assert!(
            parse_task(&task_xml("<TimeTrigger><StartBoundary>2026-01-01T03:00:00</StartBoundary></TimeTrigger>", "", "<Command>a.exe</Command>")).is_none()
        );
        assert!(parse_task(&task_xml("<LogonTrigger />", "", "")).is_none());
        assert!(parse_task("").is_none());
    }

    #[test]
    fn task_files_are_read_as_utf16() {
        let bytes: Vec<u8> = "\u{feff}<Command>caf\u{e9}.exe</Command>".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(between(&utf16(&bytes), "Command"), Some("caf\u{e9}.exe"));
        // A file cut off in the middle of a letter is read up to there.
        assert_eq!(utf16(&bytes[..bytes.len() - 1]), "\u{feff}<Command>caf\u{e9}.exe</Command");
        assert_eq!(utf16(&[]), "");
    }

    #[test]
    fn the_flag_windows_keeps_is_read_the_way_task_manager_writes_it() {
        assert!(flag_enabled(None));
        // 2 and 6 are on, 3 and 7 off.
        assert!(flag_enabled(Some(2)) && flag_enabled(Some(6)) && flag_enabled(Some(0)));
        assert!(!flag_enabled(Some(3)) && !flag_enabled(Some(7)) && !flag_enabled(Some(1)));
        assert!(is_enabled(&None, "anything"));
    }

    #[test]
    fn an_entry_that_is_not_ours_is_refused_before_anything_is_changed() {
        // Each of these is turned down while reading the id: no registry key, no schtasks.
        for id in ["", "no-separator", "nosuch|App", "USER|App", "|App", "task|NoLeadingBackslash", "task|", "task|/delete /tn \\x", "task|\\Evil\" /delete /f"]
        {
            assert_eq!(set_startup(id.into(), false), Err("unknown entry".into()), "{id:?}");
            assert_eq!(set_startup(id.into(), true), Err("unknown entry".into()), "{id:?}");
        }
    }

    #[test]
    fn every_source_has_its_own_id_and_none_is_called_task() {
        let mut ids: Vec<&str> = SOURCES.iter().map(|source| source.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), SOURCES.len());
        // "task|..." ids go to schtasks, and an id is split at its first bar.
        assert!(ids.iter().all(|id| *id != "task" && !id.contains('|')));
    }
}
