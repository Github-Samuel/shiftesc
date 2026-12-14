#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod auto;
mod browsers;
mod clean;
mod detail;
mod ffi;
mod finder;
mod gpu;
mod history;
mod junk;
mod log;
mod machine;
mod net;
mod places;
mod procs;
mod programs;
mod sampler;
mod services;
mod startup;
mod store;
mod system;
mod windows;

use sampler::Control;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

fn main() {
    // Libraries loaded by name come from this app's folder and System32 only, never from
    // the current folder or PATH, which hold places any program can write to.
    const LOAD_LIBRARY_SEARCH_DEFAULT_DIRS: u32 = 0x1000;
    unsafe { ffi::SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) };
    // Run by the uninstaller, with administrator rights: give Task Manager back and leave.
    if std::env::args().any(|a| a == "--unhook") {
        std::process::exit(if system::unhook() { 0 } else { 1 });
    }
    // An elevated restart begins while the copy it replaces is still closing, and the
    // single-instance check would hand over to that copy and quit.
    if std::env::args().any(|a| a == "--elevated") {
        std::thread::sleep(Duration::from_millis(900));
    }
    let ctl = Arc::new(Control::default());
    let for_thread = ctl.clone();
    let auto_clean = clean::AutoState::default();
    let schedule = junk::ScheduleState::default();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| windows::show_main(app)))
        .plugin(tauri_plugin_notification::init())
        .manage(ctl)
        .manage(auto_clean)
        .manage(schedule)
        .manage(finder::FinderState::default())
        .manage(auto::EngineState::default())
        .register_asynchronous_uri_scheme_protocol("thumb", |_ctx, request, responder| {
            helm_common::thumb_protocol(request, responder);
        })
        .setup(move |app| {
            log::init(&app.path().app_log_dir()?);
            // A crash must not leave apps frozen by game mode: thaw them on the way down.
            if let Some(dir) = store::dir(app.handle()) {
                let logged = std::panic::take_hook();
                std::panic::set_hook(Box::new(move |info| {
                    logged(info);
                    auto::recover(&dir);
                }));
            }
            system::repair_taskmgr_hook();
            // As administrator, ending and freezing work the same from the first click as
            // after a memory clean, which is what used to switch this on.
            if system::elevated() {
                system::enable_privilege("SeDebugPrivilege");
            }
            let file = app.path().app_data_dir()?.join("history.json");
            app.manage(history::HistoryState::new(history::History::load(file, sampler::now_secs())));
            windows::tray(app.handle())?;
            let handle = app.handle().clone();
            // What ShiftEsc does on its own must work before, and without, the window.
            *app.state::<auto::EngineState>().lock().unwrap() = auto::Engine::load(&handle);
            let auto_clean = app.state::<clean::AutoState>().inner().clone();
            *auto_clean.lock().unwrap() = store::load(&handle, "auto-clean");
            let schedule = app.state::<junk::ScheduleState>().inner().clone();
            *schedule.lock().unwrap() = store::load(&handle, "junk-schedule");
            let to_tray: bool = store::load(&handle, "tray");
            let ctl = app.state::<Arc<Control>>();
            ctl.close_to_tray.store(to_tray, Ordering::Relaxed);
            // Started by Windows at sign-in with "Close to the tray" on: stay out of the way.
            if to_tray && std::env::args().any(|a| a == "--autostart") {
                ctl.hidden.store(true, Ordering::Relaxed);
            } else {
                windows::create_main(&handle)?;
            }
            std::thread::Builder::new().name("shiftesc-sampler".into()).spawn({
                let handle = handle.clone();
                move || sampler::run(handle, for_thread)
            })?;
            std::thread::Builder::new().name("shiftesc-auto-clean".into()).spawn({
                let handle = handle.clone();
                move || clean::watcher(handle, auto_clean)
            })?;
            std::thread::Builder::new().name("shiftesc-junk".into()).spawn(move || junk::watcher(handle, schedule))?;
            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            let ctl = app.state::<Arc<Control>>();
            match (window.label(), event) {
                // Closing to the tray lets the window go entirely, which gives back its memory.
                ("main", WindowEvent::Destroyed) if ctl.close_to_tray.load(Ordering::Relaxed) => {
                    ctl.hidden.store(true, Ordering::Relaxed);
                    // Once the browser engine has let go, hand back what this process no longer touches.
                    std::thread::spawn(|| {
                        std::thread::sleep(Duration::from_secs(3));
                        unsafe { ffi::K32EmptyWorkingSet(ffi::GetCurrentProcess()) };
                    });
                }
                ("main", WindowEvent::Destroyed) => app.exit(0),
                ("mini", WindowEvent::Destroyed) => {
                    ctl.mini.store(false, Ordering::Relaxed);
                    let _ = app.emit("mini", false);
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            sampler::set_interval,
            sampler::set_paused,
            sampler::set_hidden,
            sampler::hello,
            sampler::draw_when_covered,
            sampler::timings,
            sampler::set_close_to_tray,
            machine::machine,
            machine::disks,
            actions::end_processes,
            actions::reveal,
            actions::show_properties,
            windows::toggle_mini,
            windows::mini_open,
            windows::open_main,
            detail::details,
            history::history,
            auto::set_automation,
            auto::game_state,
            auto::set_game_mode,
            clean::free_memory,
            clean::set_auto_clean,
            junk::scan_junk,
            junk::clean_junk,
            junk::set_junk_schedule,
            browsers::browsers,
            browsers::clean_browsers,
            finder::measure_folder,
            finder::find_duplicates,
            finder::stop_search,
            finder::recycle,
            programs::programs,
            programs::uninstall_program,
            startup::startup_impact,
            history::hogs,
            system::set_efficiency,
            system::open_storage_settings,
            startup::startup_apps,
            startup::set_startup,
            services::services,
            services::control_service,
            services::set_service_start,
            system::is_elevated,
            system::relaunch_elevated,
            system::set_suspended,
            system::set_priority,
            system::open_url,
            system::system_hooks,
            system::set_autostart,
            system::set_replace_taskmgr,
        ])
        .build(tauri::generate_context!())
        .expect("failed to start ShiftEsc")
        .run(|app, event| {
            // With the window closed to the tray nothing is open, which normally ends the app.
            if let RunEvent::ExitRequested { api, code, .. } = &event {
                if code.is_none() && app.state::<Arc<Control>>().close_to_tray.load(Ordering::Relaxed) {
                    api.prevent_exit();
                }
            }
            if let RunEvent::Exit = event {
                // Nothing may stay frozen once ShiftEsc is gone.
                app.state::<auto::EngineState>().lock().unwrap().stop_game(None);
                log::log_info!("closed");
                app.state::<history::HistoryState>().lock().unwrap().save();
            }
        });
}
