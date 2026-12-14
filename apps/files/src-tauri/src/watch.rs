//! Watches the folders that are on screen and tells the UI when one changes.

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};

struct Inner {
    watcher: RecommendedWatcher,
    dirs: HashSet<PathBuf>,
}

#[derive(Default)]
pub struct Watcher(Mutex<Option<Inner>>);

fn build(app: AppHandle) -> notify::Result<RecommendedWatcher> {
    let (tx, rx) = mpsc::channel::<PathBuf>();
    let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(event) = res else { return };
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        for path in event.paths {
            if let Some(parent) = path.parent() {
                let _ = tx.send(parent.to_path_buf());
            }
        }
    })?;
    // Collapse bursts (a big copy fires thousands of events) into one message.
    std::thread::spawn(move || {
        while let Ok(first) = rx.recv() {
            let mut changed: HashSet<String> = HashSet::new();
            changed.insert(first.to_string_lossy().into_owned());
            while let Ok(more) = rx.recv_timeout(Duration::from_millis(150)) {
                changed.insert(more.to_string_lossy().into_owned());
                if changed.len() > 64 {
                    break;
                }
            }
            let _ = app.emit("fs-changed", changed.into_iter().collect::<Vec<_>>());
        }
    });
    Ok(watcher)
}

#[tauri::command]
pub fn watch_dirs(app: AppHandle, state: State<Watcher>, dirs: Vec<String>) -> Result<(), String> {
    let mut guard = state.0.lock().unwrap();
    if guard.is_none() {
        let watcher = build(app).map_err(|e| e.to_string())?;
        *guard = Some(Inner { watcher, dirs: HashSet::new() });
    }
    let inner = guard.as_mut().unwrap();
    let wanted: HashSet<PathBuf> = dirs.into_iter().map(PathBuf::from).collect();
    for gone in inner.dirs.difference(&wanted) {
        let _ = inner.watcher.unwatch(gone);
    }
    let mut active = HashSet::new();
    for dir in wanted {
        if inner.dirs.contains(&dir) || inner.watcher.watch(&dir, RecursiveMode::NonRecursive).is_ok() {
            active.insert(dir);
        }
    }
    inner.dirs = active;
    Ok(())
}
