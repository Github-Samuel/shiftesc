//! Small JSON files in the app's data folder, for choices that must outlive the window.
//!
//! The window keeps its settings itself, but it is not always loaded: in the tray only this
//! process runs, so everything it acts on alone is saved here as well.

use crate::log::log_warn;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

/// The folder everything here is kept in.
pub fn dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok()
}

/// Replaces `file` with `bytes` in one step: a crash or power cut part-way leaves the old
/// file, never half of the new one.
pub fn write_atomic(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut temp = file.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let mut out = std::fs::File::create(&temp)?;
    out.write_all(bytes)?;
    out.sync_all()?;
    drop(out);
    std::fs::rename(&temp, file)
}

pub fn save_in<T: Serialize>(dir: &Path, name: &str, value: &T) {
    let file = dir.join(format!("{name}.json"));
    let result = serde_json::to_vec(value).map_err(std::io::Error::other).and_then(|json| write_atomic(&file, &json));
    if let Err(e) = result {
        log_warn!("could not save {}: {e}", file.display());
    }
}

/// Reads what `save_in` wrote. A missing file gives the default; one that can't be read as
/// `T` is set aside as `.bad` so the next save doesn't destroy the evidence.
pub fn load_from<T: DeserializeOwned + Default>(dir: &Path, name: &str) -> T {
    let file = dir.join(format!("{name}.json"));
    let Ok(bytes) = std::fs::read(&file) else { return T::default() };
    match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(e) => {
            log_warn!("{} is damaged ({e}), starting from the defaults", file.display());
            let _ = std::fs::rename(&file, dir.join(format!("{name}.json.bad")));
            T::default()
        }
    }
}

pub fn remove_in(dir: &Path, name: &str) {
    let _ = std::fs::remove_file(dir.join(format!("{name}.json")));
}

pub fn save<T: Serialize>(app: &AppHandle, name: &str, value: &T) {
    if let Some(dir) = dir(app) {
        save_in(&dir, name, value);
    }
}

pub fn load<T: DeserializeOwned + Default>(app: &AppHandle, name: &str) -> T {
    dir(app).map(|dir| load_from(&dir, name)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shiftesc-store-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn saves_and_loads() {
        let dir = temp("roundtrip");
        save_in(&dir, "list", &vec![1u32, 2, 3]);
        assert_eq!(load_from::<Vec<u32>>(&dir, "list"), vec![1, 2, 3]);
        assert!(!dir.join("list.json.tmp").exists(), "the temporary file is gone after a save");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_is_the_default() {
        let dir = temp("missing");
        assert_eq!(load_from::<Vec<u32>>(&dir, "nothing"), Vec::<u32>::new());
    }

    #[test]
    fn damaged_file_is_set_aside() {
        let dir = temp("damaged");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("list.json"), b"[1, 2,").unwrap();
        assert_eq!(load_from::<Vec<u32>>(&dir, "list"), Vec::<u32>::new());
        assert!(!dir.join("list.json").exists());
        assert_eq!(std::fs::read(dir.join("list.json.bad")).unwrap(), b"[1, 2,");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_replaces_the_old_file_whole() {
        let dir = temp("replace");
        save_in(&dir, "text", &"a much longer first value".to_string());
        save_in(&dir, "text", &"short".to_string());
        assert_eq!(load_from::<String>(&dir, "text"), "short");
        remove_in(&dir, "text");
        assert_eq!(load_from::<String>(&dir, "text"), "");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
