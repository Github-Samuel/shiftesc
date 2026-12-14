//! Small JSON files in the app's data folder, for choices that must outlive the window.
//!
//! The window keeps its settings itself, but it is not always loaded: in the tray only this
//! process runs, so everything it acts on alone is saved here as well.

use serde::de::DeserializeOwned;
use serde::Serialize;
use tauri::{AppHandle, Manager};

pub fn save<T: Serialize>(app: &AppHandle, name: &str, value: &T) {
    let Ok(dir) = app.path().app_data_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_vec(value) {
        let _ = std::fs::write(dir.join(format!("{name}.json")), json);
    }
}

pub fn load<T: DeserializeOwned + Default>(app: &AppHandle, name: &str) -> T {
    app.path()
        .app_data_dir()
        .ok()
        .and_then(|dir| std::fs::read(dir.join(format!("{name}.json"))).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}
