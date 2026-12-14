//! Which folders may be cleaned.
//!
//! The cleaners find their folders through the environment (`%TEMP%`, `%LOCALAPPDATA%`),
//! which any program running as this user can change, and through names on disk, which any
//! such program can replace with a link to somewhere else. Run as administrator, a cleaner
//! that trusted either would delete wherever it was pointed. So a folder is only cleaned
//! when it is a real folder with no link on the way to it and, as administrator, only when
//! it is somewhere this user's leftovers can really be.

use crate::ffi::*;
use std::path::{Component, Path, PathBuf};
use std::ptr::null_mut;
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

const PROFILE_LIST: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList";

/// The path as Windows resolves it: long names, real case of the drive, links followed.
/// Two spellings of one folder give the same answer. Nothing when it doesn't exist.
pub fn real(path: &Path) -> Option<PathBuf> {
    let full = std::fs::canonicalize(path).ok()?;
    let text = full.to_string_lossy();
    // `\\?\C:\x` is how Windows hands back a resolved path; the plain form compares and shows better.
    Some(match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => PathBuf::from(format!(r"\\{share}")),
        None => PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text)),
    })
}

/// Whether `path` is `dir` or inside it, by whole folder names and without regard to case.
pub fn within(path: &Path, dir: &Path) -> bool {
    let lower = |p: &Path| p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect::<Vec<_>>();
    let (path, dir) = (lower(path), lower(dir));
    !dir.is_empty() && path.len() >= dir.len() && path[..dir.len()] == dir[..]
}

/// A folder that is really there: not a link or junction, and reached through none.
pub fn plain_dir(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let mut at = PathBuf::new();
    for part in path.components() {
        at.push(part);
        if matches!(part, Component::Prefix(_) | Component::RootDir) {
            continue;
        }
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
            _ => return false,
        }
    }
    true
}

/// The current user's id as Windows writes it (`S-1-5-21-...`).
fn user_sid() -> Option<String> {
    const TOKEN_QUERY: u32 = 0x08;
    const TOKEN_USER: u32 = 1;
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        // Aligned for the pointer the reply starts with.
        let mut buffer = [0u64; 32];
        let mut returned = 0u32;
        let ok = GetTokenInformation(token, TOKEN_USER, buffer.as_mut_ptr() as _, std::mem::size_of_val(&buffer) as u32, &mut returned) != 0;
        CloseHandle(token);
        if !ok {
            return None;
        }
        // TOKEN_USER begins with a pointer to the id.
        let sid = *(buffer.as_ptr() as *const *mut std::ffi::c_void);
        let mut text: *mut u16 = null_mut();
        if ConvertSidToStringSidW(sid, &mut text) == 0 || text.is_null() {
            return None;
        }
        let len = (0..).take_while(|i| *text.add(*i) != 0).count();
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text as _);
        Some(out)
    }
}

/// Replaces `%SystemDrive%` and `%SystemRoot%`, the only variables Windows uses in the
/// values read here, with the real Windows folder. The environment is not consulted.
fn expand(value: &str, windows: &Path) -> PathBuf {
    let drive = windows.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
    let lower = value.to_lowercase();
    if let Some(rest) = lower.strip_prefix("%systemdrive%").map(|r| &value[value.len() - r.len()..]) {
        return PathBuf::from(format!("{drive}{rest}"));
    }
    if let Some(rest) = lower.strip_prefix("%systemroot%").map(|r| &value[value.len() - r.len()..]) {
        return PathBuf::from(format!("{}{rest}", windows.display()));
    }
    PathBuf::from(value)
}

/// The Windows folder, from Windows, not from `%SystemRoot%`.
pub fn windows_dir() -> Option<PathBuf> {
    let mut buffer = [0u16; 260];
    let len = unsafe { GetSystemWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    (len > 0 && len < buffer.len()).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
}

/// Where this user's leftovers can be: their own profile, ProgramData and the Windows
/// folder. All three come from the part of the registry only administrators can change.
fn homes() -> Vec<PathBuf> {
    let Some(windows) = windows_dir() else { return Vec::new() };
    let list = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(PROFILE_LIST).ok();
    let read = |key: &RegKey, name: &str| key.get_value::<String, _>(name).ok().map(|v| expand(&v, &windows));
    let profile = user_sid().and_then(|sid| list.as_ref()?.open_subkey(sid).ok()).and_then(|key| read(&key, "ProfileImagePath"));
    let program_data = list.as_ref().and_then(|key| read(key, "ProgramData"));
    [Some(windows.clone()), profile, program_data].into_iter().flatten().filter_map(|dir| real(&dir)).collect()
}

/// Whether a folder found through the environment may be cleaned. Always: a real folder with
/// no link on the way. As administrator, also strictly inside one of `homes`, because then
/// a wrong folder is one this user could not have touched without this app.
pub fn cleanable(path: &Path) -> bool {
    cleanable_as(path, crate::system::elevated(), &homes())
}

fn cleanable_as(path: &Path, elevated: bool, homes: &[PathBuf]) -> bool {
    if !plain_dir(path) {
        return false;
    }
    if !elevated {
        return true;
    }
    let Some(real) = real(path) else { return false };
    homes.iter().any(|home| within(&real, home) && !within(home, &real))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shiftesc-places-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn junction(link: &Path, target: &Path) -> bool {
        std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(link).arg(target).output().is_ok_and(|o| o.status.success())
    }

    #[test]
    fn inside_means_whole_folder_names() {
        assert!(within(Path::new(r"C:\Users\Me\AppData\Local\Temp"), Path::new(r"c:\users\me")));
        assert!(within(Path::new(r"C:\Users\Me"), Path::new(r"C:\Users\Me")));
        assert!(!within(Path::new(r"C:\Users\Me2\Temp"), Path::new(r"C:\Users\Me")));
        assert!(!within(Path::new(r"C:\Users"), Path::new(r"C:\Users\Me")));
        assert!(!within(Path::new(r"C:\Users\Me"), Path::new("")));
    }

    #[test]
    fn registry_values_are_expanded_without_the_environment() {
        let windows = Path::new(r"C:\Windows");
        assert_eq!(expand(r"%SystemDrive%\ProgramData", windows), PathBuf::from(r"C:\ProgramData"));
        assert_eq!(expand(r"%systemroot%\ServiceProfiles\X", windows), PathBuf::from(r"C:\Windows\ServiceProfiles\X"));
        assert_eq!(expand(r"C:\Users\Me", windows), PathBuf::from(r"C:\Users\Me"));
    }

    #[test]
    fn this_users_profile_and_windows_are_found() {
        let homes = homes();
        let windows = real(&windows_dir().unwrap()).unwrap();
        assert!(homes.contains(&windows));
        assert!(user_sid().unwrap().starts_with("S-1-"));
        // The test's own temp folder is inside the profile, as it is on a normal PC and on CI.
        let temp = real(&std::env::temp_dir()).unwrap();
        assert!(homes.iter().any(|home| within(&temp, home)), "{temp:?} is in none of {homes:?}");
    }

    #[test]
    fn a_plain_folder_may_be_cleaned_and_a_missing_or_relative_one_may_not() {
        let dir = scratch("plain");
        assert!(plain_dir(&dir));
        assert!(!plain_dir(&dir.join("missing")));
        assert!(!plain_dir(Path::new("Temp")));
        std::fs::write(dir.join("file"), b"x").unwrap();
        assert!(!plain_dir(&dir.join("file")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_junction_or_anything_behind_one_is_refused() {
        let dir = scratch("link");
        let target = dir.join("target");
        std::fs::create_dir_all(target.join("inner")).unwrap();
        let link = dir.join("link");
        if !junction(&link, &target) {
            return;
        }
        assert!(!plain_dir(&link));
        assert!(!plain_dir(&link.join("inner")));
        assert!(plain_dir(&target.join("inner")));
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn as_administrator_only_folders_inside_a_home_are_cleaned() {
        let dir = scratch("homes");
        let (home, outside) = (dir.join("home"), dir.join("outside"));
        std::fs::create_dir_all(home.join("AppData").join("Temp")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let homes = vec![real(&home).unwrap()];
        assert!(cleanable_as(&home.join("AppData").join("Temp"), true, &homes));
        assert!(!cleanable_as(&outside, true, &homes), "TEMP pointed somewhere else");
        assert!(!cleanable_as(&home, true, &homes), "the profile itself is not a cache");
        assert!(!cleanable_as(&dir, true, &homes), "a folder above the profile");
        // Without administrator rights there is nothing to gain, so any real folder will do.
        assert!(cleanable_as(&outside, false, &homes));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_spellings_of_a_folder_resolve_to_one() {
        let dir = scratch("Real Spelling");
        let a = real(&dir).unwrap();
        let b = real(Path::new(&dir.to_string_lossy().to_uppercase())).unwrap();
        assert_eq!(a.to_string_lossy().to_lowercase(), b.to_string_lossy().to_lowercase());
        assert!(!a.to_string_lossy().starts_with(r"\\?\"));
        assert!(real(&dir.join("missing")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
