#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod fsops;
mod scan;
mod shell;
mod watch;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager};

/// Cancellable background jobs, keyed by an id the UI picks.
/// Starting a job under an id that is still running cancels the old one.
#[derive(Default)]
pub struct Jobs(Mutex<HashMap<String, Arc<AtomicBool>>>);

impl Jobs {
    pub fn start(&self, id: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        if let Some(old) = self.0.lock().unwrap().insert(id.to_string(), flag.clone()) {
            old.store(true, Ordering::Relaxed);
        }
        flag
    }

    pub fn cancel(&self, id: &str) {
        if let Some(flag) = self.0.lock().unwrap().remove(id) {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub fn finish(&self, id: &str, flag: &Arc<AtomicBool>) {
        let mut map = self.0.lock().unwrap();
        if map.get(id).is_some_and(|cur| Arc::ptr_eq(cur, flag)) {
            map.remove(id);
        }
    }
}

#[tauri::command]
fn cancel_job(jobs: tauri::State<Jobs>, id: String) {
    jobs.cancel(&id);
}

#[tauri::command]
fn initial_path() -> Option<String> {
    std::env::args().nth(1)
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
            if let Some(path) = argv.get(1) {
                let _ = app.emit("open-path", path.clone());
            }
        }))
        .manage(Jobs::default())
        .manage(watch::Watcher::default())
        .register_asynchronous_uri_scheme_protocol("thumb", |_ctx, request, responder| {
            helm_common::thumb_protocol(request, responder);
        })
        .invoke_handler(tauri::generate_handler![
            cancel_job,
            initial_path,
            fsops::list_dir,
            fsops::path_kind,
            fsops::details,
            fsops::create_dir,
            fsops::create_file,
            fsops::rename_path,
            fsops::delete_paths,
            fsops::count_conflicts,
            fsops::transfer,
            fsops::read_text,
            fsops::hash_file,
            fsops::zip_create,
            fsops::zip_extract,
            scan::search,
            scan::folder_sizes,
            watch::watch_dirs,
            shell::drives,
            shell::places,
            shell::open_path,
            shell::open_with,
            shell::show_properties,
            shell::open_terminal,
            shell::open_in_editor,
            shell::clipboard_set_files,
            shell::clipboard_get_files,
            shell::load_state,
            shell::save_state,
            shell::get_folder_handler,
            shell::set_folder_handler,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start Helm");
}
