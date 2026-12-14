//! Installed desktop programs, as Windows lists them, and starting their uninstallers.

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::process::Command;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
use winreg::{RegKey, HKEY};

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

/// The three places programs register themselves: for everyone (64- and 32-bit) and for this user.
const PLACES: [(&str, HKEY, u32); 3] =
    [("m64", HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), ("m32", HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY), ("user", HKEY_CURRENT_USER, 0)];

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
            let installed = if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) {
                format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..])
            } else {
                String::new()
            };
            // "C:\App\app.exe,0": the number picks an icon inside the file.
            let icon = text(&key, "DisplayIcon");
            let icon = icon
                .rsplit_once(',')
                .filter(|(_, index)| index.trim().parse::<i32>().is_ok())
                .map(|(file, _)| file)
                .unwrap_or(&icon)
                .trim_matches('"')
                .to_string();
            all.push(Program {
                id: format!("{place}|{entry}"),
                name,
                version,
                publisher: text(&key, "Publisher"),
                bytes: number(&key, "EstimatedSize") as u64 * 1024,
                installed,
                icon,
            });
        }
    }
    all.sort_by_key(|p| p.name.to_lowercase());
    all
}

/// Splits a registered command line into the program and the rest, the way Windows does
/// when it starts one: a quoted program ends at its closing quote, and an unquoted one is
/// the shortest run of words that names a file (`C:\Program Files\App\remove.exe /S`).
/// `exists` says whether a path is a file, so the rule can be tested without real files.
fn split_command(line: &str, exists: impl Fn(&str) -> bool) -> Option<(String, String)> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let (program, args) = rest.split_once('"')?;
        return (!program.is_empty()).then(|| (program.to_string(), args.trim().to_string()));
    }
    let breaks: Vec<usize> = line.match_indices(' ').map(|(at, _)| at).chain([line.len()]).collect();
    for at in &breaks {
        let candidate = &line[..*at];
        if exists(candidate) || (!candidate.to_lowercase().ends_with(".exe") && exists(&format!("{candidate}.exe"))) {
            return Some((candidate.to_string(), line[*at..].trim().to_string()));
        }
    }
    // Not a path on disk: a program Windows finds by name, such as MsiExec.exe.
    let first = breaks.first().copied().filter(|at| *at > 0)?;
    Some((line[..first].to_string(), line[first..].trim().to_string()))
}

/// Whether an unquoted command can only mean `program`: nothing before the program's own
/// file name has a space in it, so no shorter reading exists.
fn unambiguous(line: &str, program: &str) -> bool {
    line.trim().starts_with(program) && !program.rsplit_once(['\\', '/']).is_some_and(|(folder, _)| folder.contains(' '))
}

/// Starts the program's own uninstaller, which asks whatever it needs to ask.
#[tauri::command(async)]
pub fn uninstall_program(id: String) -> Result<(), String> {
    let (place, entry) = id.split_once('|').ok_or("unknown program")?;
    // Any program can write this user's list without asking. Run with administrator rights,
    // a command from it would be a way for that program to gain them.
    if place == "user" && crate::system::elevated() {
        return Err("It is installed for your account only. Start ShiftEsc without administrator rights to remove it.".into());
    }
    let key = open(place).and_then(|list| list.open_subkey(entry).ok()).ok_or("It is no longer installed.")?;
    let run = command(&key, entry);
    let (program, args) = split_command(&run, |path| std::path::Path::new(path).is_file()).ok_or("It has no uninstaller.")?;
    // An unquoted path with spaces is a guess at where the program's name ends, and the
    // shortest guess wins: `D:\Games Dir\remove.exe` would start a planted `D:\Games.exe`.
    if crate::system::elevated()
        && !run.trim_start().starts_with('"')
        && run.trim().contains(' ')
        && std::path::Path::new(&program).is_absolute()
        && !unambiguous(&run, &program)
    {
        return Err("Its uninstall command is ambiguous. Remove it from Windows' Settings instead.".into());
    }
    // Started directly, not through cmd: nothing in the command is read as shell syntax.
    Command::new(program).raw_arg(args).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::split_command;

    fn split(line: &str, files: &[&str]) -> Option<(String, String)> {
        split_command(line, |path| files.iter().any(|f| f.eq_ignore_ascii_case(path)))
    }

    fn pair(program: &str, args: &str) -> Option<(String, String)> {
        Some((program.to_string(), args.to_string()))
    }

    #[test]
    fn quoted_program() {
        assert_eq!(split(r#""C:\Program Files\App\unins000.exe" /SILENT"#, &[]), pair(r"C:\Program Files\App\unins000.exe", "/SILENT"));
        assert_eq!(split(r#""C:\App\remove.exe""#, &[]), pair(r"C:\App\remove.exe", ""));
    }

    #[test]
    fn unquoted_path_with_spaces() {
        let files = [r"C:\Program Files\App\remove.exe"];
        assert_eq!(split(r"C:\Program Files\App\remove.exe /S /keep", &files), pair(r"C:\Program Files\App\remove.exe", "/S /keep"));
        assert_eq!(split(r"C:\Program Files\App\remove /S", &files), pair(r"C:\Program Files\App\remove", "/S"));
    }

    #[test]
    fn program_found_by_name() {
        assert_eq!(split("MsiExec.exe /X{1234-ABCD}", &[]), pair("MsiExec.exe", "/X{1234-ABCD}"));
        assert_eq!(split("rundll32.exe", &[]), pair("rundll32.exe", ""));
    }

    #[test]
    fn shell_syntax_stays_an_argument() {
        // Through cmd this would have run calc; started directly it is only a strange argument.
        assert_eq!(split(r#""C:\App\remove.exe" & calc.exe"#, &[]), pair(r"C:\App\remove.exe", "& calc.exe"));
    }

    #[test]
    fn spaces_in_an_unquoted_folder_are_ambiguous() {
        use super::unambiguous;
        assert!(unambiguous(r"C:\Apps\remove.exe /S", r"C:\Apps\remove.exe"));
        assert!(!unambiguous(r"D:\Games Dir\remove.exe /S", r"D:\Games Dir\remove.exe"));
        assert!(!unambiguous(r"C:\Program Files\App\remove.exe", r"C:\Program Files\App\remove.exe"));
    }

    #[test]
    fn nothing_to_run() {
        assert_eq!(split("", &[]), None);
        assert_eq!(split("   ", &[]), None);
        assert_eq!(split(r#""" /S"#, &[]), None);
        assert_eq!(split(r#""C:\unterminated"#, &[]), None);
    }
}
