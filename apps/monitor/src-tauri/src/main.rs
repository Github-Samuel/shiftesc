#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auto;
mod browsers;
mod clean;
mod detail;
mod ffi;
mod finder;
mod gpu;
mod history;
mod junk;
mod net;
mod procs;
mod programs;
mod store;
mod services;
mod startup;
mod system;

use serde::Serialize;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sysinfo::{Disks, System};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, RunEvent, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How often to sample while nothing is on screen. History, alerts and rules still need readings.
const BACKGROUND_MS: u64 = 5000;

struct Control {
    interval_ms: AtomicU64,
    paused: AtomicBool,
    /// The main window is minimized or in the tray.
    hidden: AtomicBool,
    /// The mini monitor is open, so readings are on screen even when the main window isn't.
    mini: AtomicBool,
    close_to_tray: AtomicBool,
    /// pid -> parent pid from the latest sample, for ending whole trees.
    parents: Mutex<HashMap<u32, u32>>,
    /// Keep sending readings to the window even when another window covers it. For testing.
    draw_covered: AtomicBool,
    /// The interface just loaded and needs every process's name again.
    resend: AtomicBool,
    /// Milliseconds the last sample spent in each step, for tuning.
    timings: Mutex<Vec<(&'static str, f32)>>,
}

#[derive(Serialize)]
struct Proc {
    pid: u32,
    parent: u32,
    /// Share of the whole machine, 0-100.
    cpu: f32,
    mem: u64,
    /// Bytes per second.
    read: u64,
    write: u64,
    /// Share of the graphics card, 0-100, and bytes of its memory.
    gpu: f32,
    gpu_mem: u64,
    threads: u32,
}

#[derive(Serialize)]
struct Sample {
    t: u64,
    cpu: f32,
    cores: Vec<f32>,
    mem_used: u64,
    mem_total: u64,
    mem_available: u64,
    /// Standby memory: cached data Windows gives up the moment an app asks.
    mem_cached: u64,
    mem_free: u64,
    swap_used: u64,
    swap_total: u64,
    disk_read: u64,
    disk_write: u64,
    net_down: u64,
    net_up: u64,
    gpu: Option<gpu::GpuSample>,
    procs: Vec<Proc>,
    /// Pid, name and file path of each process the interface hasn't seen before. Sending
    /// these once instead of every second keeps the message small.
    named: Vec<(u32, String, String)>,
}

/// The few readings the mini monitor shows.
#[derive(Serialize, Clone)]
struct Vitals {
    cpu: f32,
    mem: f32,
    gpu: Option<f32>,
    gpu_temp: Option<f32>,
    net: u64,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn sampler(app: AppHandle, ctl: Arc<Control>) {
    let mut sys = System::new();
    let mut net = net::Net::new();
    net.since_last();
    let mut tracker = procs::Tracker::default();
    sys.refresh_cpu_usage();
    tracker.refresh(1.0, 1.0);
    let standby = clean::Standby::open();
    let card = gpu::Gpu::open();
    let mut last = Instant::now();
    let mut tooltip = String::new();

    loop {
        // Waits out the interval in short steps, so the window coming back into view is
        // noticed straight away. A window that another one hides completely counts as hidden.
        let started = Instant::now();
        let (main_shown, mini_shown) = loop {
            let seen = !ctl.hidden.load(Ordering::Relaxed)
                && app.get_webview_window("main").and_then(|w| w.hwnd().ok()).is_some_and(|window| ctl.draw_covered.load(Ordering::Relaxed) || !system::covered(window.0 as _));
            let mini = ctl.mini.load(Ordering::Relaxed);
            let wait = if seen || mini { ctl.interval_ms.load(Ordering::Relaxed) } else { BACKGROUND_MS };
            let left = Duration::from_millis(wait).saturating_sub(started.elapsed());
            if left.is_zero() {
                break (seen, mini);
            }
            std::thread::sleep(left.min(Duration::from_millis(200)));
        };
        if ctl.paused.load(Ordering::Relaxed) {
            continue;
        }
        let mut timings = Vec::new();
        let mut mark = Instant::now();
        let mut lap = |name: &'static str| {
            timings.push((name, mark.elapsed().as_secs_f32() * 1000.0));
            mark = Instant::now();
        };
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let cores: Vec<f32> = sys.cpus().iter().map(|c| c.cpu_usage()).collect();
        lap("cpu+mem");
        let dt = last.elapsed().as_secs_f64().max(0.05);
        last = Instant::now();
        let rows = tracker.refresh(dt, cores.len().max(1) as f32);
        lap("processes");
        let (down, up) = net.since_last();
        lap("net");
        let cached = standby.bytes().min(sys.available_memory());
        lap("standby");
        let (card_sample, card_by_pid) = card.read().unzip();
        let card_by_pid = card_by_pid.unwrap_or_default();
        lap("gpu");

        let per_sec = |bytes: u64| (bytes as f64 / dt) as u64;
        let (net_down, net_up) = (per_sec(down), per_sec(up));
        let cpu = sys.global_cpu_usage();
        let mem_pct = sys.used_memory() as f32 / sys.total_memory().max(1) as f32 * 100.0;
        let gpu_pct = card_sample.as_ref().map(|g| g.usage);
        let gpu_temp = card_sample.as_ref().and_then(|g| g.sensors).map(|s| s.temp);

        *ctl.parents.lock().unwrap() = rows.iter().map(|r| (r.pid, r.parent)).collect();
        if ctl.resend.swap(false, Ordering::Relaxed) {
            tracker.forget_sent();
        }
        // Names only go out with a sample the main window will actually receive.
        let named = if main_shown { tracker.unsent() } else { Vec::new() };

        // Processor share, memory and disk rate of each app, its processes added together.
        let mut by_name: HashMap<&str, (f32, u64, u64)> = HashMap::new();
        for row in &rows {
            let app = by_name.entry(tracker.name(row.pid)).or_default();
            app.0 += row.cpu;
            app.1 += row.mem;
            app.2 += row.read + row.write;
        }
        let (top, top_cpu) = by_name.iter().max_by(|a, b| a.1 .0.total_cmp(&b.1 .0)).map(|(name, app)| (*name, app.0)).unwrap_or_default();
        let (mem_top, mem_top_bytes) = by_name.iter().max_by_key(|(_, app)| app.1).map(|(name, app)| (*name, app.1)).unwrap_or_default();
        let (disk_top, disk_top_rate) = by_name.iter().max_by_key(|(_, app)| app.2).map(|(name, app)| (*name, app.2)).unwrap_or_default();
        app.state::<history::HistoryState>().lock().unwrap().add(history::Point {
            t: now_secs(),
            cpu,
            mem: mem_pct,
            gpu: gpu_pct.unwrap_or(0.0),
            down: net_down,
            up: net_up,
            top: top.to_string(),
            top_cpu,
            mem_top: mem_top.to_string(),
            mem_top_bytes,
            disk_top: disk_top.to_string(),
            disk_top_rate,
        });
        let seen: Vec<auto::Seen> = rows.iter().map(|r| auto::Seen { pid: r.pid, name: tracker.name(r.pid), cpu: r.cpu }).collect();
        app.state::<auto::EngineState>().lock().unwrap().tick(&app, cpu, mem_pct, gpu_temp, &seen);
        drop(seen);
        let tip = format!("Helm Monitor\nProcessor {cpu:.0}%\nMemory {mem_pct:.0}%{}", gpu_pct.map(|g| format!("\nGraphics {g:.0}%")).unwrap_or_default());
        if tip != tooltip {
            if let Some(tray) = app.tray_by_id("main") {
                let _ = tray.set_tooltip(Some(&tip));
            }
            tooltip = tip;
        }
        lap("history+rules+tray");

        if mini_shown {
            let _ = app.emit_to("mini", "vitals", Vitals { cpu, mem: mem_pct, gpu: gpu_pct, gpu_temp, net: net_down + net_up });
        }
        if main_shown {
            let sample = Sample {
                t: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
                cpu,
                cores,
                mem_used: sys.used_memory(),
                mem_total: sys.total_memory(),
                mem_available: sys.available_memory(),
                mem_cached: cached,
                mem_free: sys.available_memory().saturating_sub(cached),
                swap_used: sys.used_swap(),
                swap_total: sys.total_swap(),
                disk_read: rows.iter().map(|r| r.read).sum(),
                disk_write: rows.iter().map(|r| r.write).sum(),
                net_down,
                net_up,
                gpu: card_sample,
                procs: rows
                    .iter()
                    .map(|r| {
                        let (gpu, gpu_mem) = card_by_pid.get(&r.pid).copied().unwrap_or_default();
                        Proc { pid: r.pid, parent: r.parent, cpu: r.cpu, mem: r.mem, read: r.read, write: r.write, gpu, gpu_mem, threads: r.threads }
                    })
                    .collect(),
                named,
            };
            let _ = app.emit_to("main", "sample", &sample);
        }
        lap("emit");
        timings.push(("window in view", if main_shown { 1.0 } else { 0.0 }));
        *ctl.timings.lock().unwrap() = timings;
    }
}

#[tauri::command]
fn set_interval(ctl: State<Arc<Control>>, ms: u64) {
    ctl.interval_ms.store(ms.clamp(250, 10_000), Ordering::Relaxed);
}

#[tauri::command]
fn set_paused(ctl: State<Arc<Control>>, paused: bool) {
    ctl.paused.store(paused, Ordering::Relaxed);
}

#[tauri::command]
fn timings(ctl: State<Arc<Control>>) -> Vec<(&'static str, f32)> {
    ctl.timings.lock().unwrap().clone()
}

#[tauri::command]
fn draw_when_covered(ctl: State<Arc<Control>>, on: bool) {
    ctl.draw_covered.store(on, Ordering::Relaxed);
}

/// Called by the main window when it loads, so the next sample names every process.
#[tauri::command]
fn hello(ctl: State<Arc<Control>>) {
    ctl.resend.store(true, Ordering::Relaxed);
}

#[tauri::command]
fn set_hidden(ctl: State<Arc<Control>>, hidden: bool) {
    ctl.hidden.store(hidden, Ordering::Relaxed);
}

#[tauri::command]
fn set_close_to_tray(app: AppHandle, ctl: State<Arc<Control>>, on: bool) {
    store::save(&app, "tray", &on);
    ctl.close_to_tray.store(on, Ordering::Relaxed);
}

#[derive(Serialize)]
struct Machine {
    host: String,
    os: String,
    cpu: String,
    cores: usize,
    threads: usize,
    boot: u64,
    /// The graphics card's name, empty when there isn't one.
    gpu: String,
    disks: Vec<DiskInfo>,
}

#[derive(Serialize)]
struct DiskInfo {
    mount: String,
    name: String,
    total: u64,
    free: u64,
}

#[tauri::command(async)]
fn disks() -> Vec<DiskInfo> {
    Disks::new_with_refreshed_list()
        .iter()
        .map(|d| DiskInfo {
            mount: d.mount_point().to_string_lossy().into_owned(),
            name: d.name().to_string_lossy().into_owned(),
            total: d.total_space(),
            free: d.available_space(),
        })
        .collect()
}

#[tauri::command(async)]
fn machine() -> Machine {
    let mut sys = System::new();
    sys.refresh_cpu_all();
    Machine {
        host: System::host_name().unwrap_or_default(),
        os: System::long_os_version().unwrap_or_default(),
        cpu: sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default(),
        cores: sys.physical_core_count().unwrap_or(0),
        threads: sys.cpus().len(),
        boot: System::boot_time(),
        gpu: gpu::card().0,
        disks: disks(),
    }
}

fn terminate(pid: u32) -> Result<(), String> {
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, false, pid).map_err(|e| e.message())?;
        let result = TerminateProcess(handle, 1).map_err(|e| e.message());
        let _ = CloseHandle(handle);
        result
    }
}

/// Ends each process. With `tree`, ends everything it started first.
#[tauri::command(async)]
fn end_processes(ctl: State<Arc<Control>>, pids: Vec<u32>, tree: bool) -> Result<u32, String> {
    let mut targets: Vec<u32> = Vec::new();
    if tree {
        let parents = ctl.parents.lock().unwrap().clone();
        let mut stack = pids.clone();
        while let Some(pid) = stack.pop() {
            if targets.contains(&pid) {
                continue;
            }
            targets.push(pid);
            stack.extend(parents.iter().filter(|(_, parent)| **parent == pid).map(|(child, _)| *child));
        }
        targets.reverse();
    } else {
        targets = pids;
    }
    let me = std::process::id();
    let (mut ended, mut first_error) = (0u32, None);
    for pid in targets.into_iter().filter(|p| *p != me && *p > 4) {
        match terminate(pid) {
            Ok(()) => ended += 1,
            Err(e) => first_error = first_error.or(Some(e)),
        }
    }
    match (ended, first_error) {
        (0, Some(e)) => Err(e),
        (0, None) => Err("it is part of Windows".into()),
        _ => Ok(ended),
    }
}

/// Shows the file in Helm when it sits next to this app, otherwise in Explorer.
#[tauri::command]
fn reveal(path: String) -> Result<(), String> {
    let helm = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("helm.exe")));
    if let Some(helm) = helm.filter(|p| p.exists()) {
        return Command::new(helm).arg(&path).spawn().map(|_| ()).map_err(|e| e.to_string());
    }
    Command::new("explorer.exe")
        .arg(format!("/select,{path}"))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn show_properties(path: String) -> Result<(), String> {
    let file = HSTRING::from(path.as_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        lpVerb: w!("properties"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| e.message())
}

/// Builds the main window. In the tray there is none: the interface and the browser
/// engine under it are unloaded, and this builds them again in about a second.
fn create_main(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Helm Monitor")
        .inner_size(1080.0, 760.0)
        .min_inner_size(680.0, 420.0)
        .decorations(false)
        .shadow(true)
        .disable_drag_drop_handler()
        .background_color(tauri::utils::config::Color(0x1B, 0x1E, 0x23, 0xFF))
        .build()
        .map(|_| ())
}

fn show_main(app: &AppHandle) {
    app.state::<Arc<Control>>().hidden.store(false, Ordering::Relaxed);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        return;
    }
    // On its own thread: building a window from inside an event handler deadlocks on Windows.
    let app = app.clone();
    std::thread::spawn(move || create_main(&app));
}

/// Opens the small always-on-top strip of readings, or closes it when it is open.
fn toggle_mini_window(app: &AppHandle) -> Result<bool, String> {
    let ctl = app.state::<Arc<Control>>();
    if let Some(win) = app.get_webview_window("mini") {
        ctl.mini.store(false, Ordering::Relaxed);
        win.close().map_err(|e| e.to_string())?;
        return Ok(false);
    }
    let win = WebviewWindowBuilder::new(app, "mini", WebviewUrl::App("index.html#mini".into()))
        .title("Helm Monitor mini")
        .inner_size(430.0, 46.0)
        .decorations(false)
        .shadow(true)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .build()
        .map_err(|e| e.to_string())?;
    if let (Ok(Some(monitor)), Ok(size)) = (win.primary_monitor(), win.outer_size()) {
        let x = monitor.size().width.saturating_sub(size.width + 24) as i32;
        let _ = win.set_position(PhysicalPosition::new(monitor.position().x + x, monitor.position().y + 24));
    }
    ctl.mini.store(true, Ordering::Relaxed);
    Ok(true)
}

// Async, because building a window from a blocking command deadlocks on Windows.
#[tauri::command]
async fn toggle_mini(app: AppHandle) -> Result<bool, String> {
    toggle_mini_window(&app)
}

#[tauri::command]
fn mini_open(ctl: State<Arc<Control>>) -> bool {
    ctl.mini.load(Ordering::Relaxed)
}

#[tauri::command]
fn open_main(app: AppHandle) {
    show_main(&app);
}

fn tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[&item("open", "Open Monitor")?, &item("mini", "Mini monitor")?, &item("free", "Free memory")?, &item("game", "Game mode on or off")?, &item("quit", "Quit")?],
    )?;
    let mut builder = TrayIconBuilder::with_id("main").tooltip("Helm Monitor").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "mini" => {
                let app = app.clone();
                std::thread::spawn(move || toggle_mini_window(&app));
            }
            // Both work without the window, which isn't loaded while Monitor sits in the tray.
            "free" => {
                let app = app.clone();
                std::thread::spawn(move || {
                    let plan = app.state::<auto::EngineState>().lock().unwrap().plan();
                    let result = clean::run(&plan);
                    if app.get_webview_window("main").is_some() {
                        let _ = app.emit("cleaned", &result);
                    } else {
                        let _ = app.notification().builder().title("Memory freed").body(format!("{} more is available now.", junk::size_text(result.freed))).show();
                    }
                });
            }
            "game" => {
                let app = app.clone();
                std::thread::spawn(move || {
                    let state = auto::toggle_game(&app);
                    if app.get_webview_window("main").is_none() {
                        let _ = app.notification().builder().title(if state.active { "Game mode is on" } else { "Game mode is off" }).show();
                    }
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn main() {
    // An elevated restart begins while the copy it replaces is still closing, and the
    // single-instance check would hand over to that copy and quit.
    if std::env::args().any(|a| a == "--elevated") {
        std::thread::sleep(Duration::from_millis(900));
    }
    let ctl = Arc::new(Control {
        interval_ms: AtomicU64::new(1000),
        paused: AtomicBool::new(false),
        hidden: AtomicBool::new(false),
        mini: AtomicBool::new(false),
        close_to_tray: AtomicBool::new(false),
        parents: Mutex::new(HashMap::new()),
        timings: Mutex::new(Vec::new()),
        resend: AtomicBool::new(false),
        draw_covered: AtomicBool::new(false),
    });
    let for_thread = ctl.clone();
    let auto_clean = clean::AutoState::default();
    let schedule = junk::ScheduleState::default();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| show_main(app)))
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
            let file = app.path().app_data_dir()?.join("history.json");
            app.manage(history::HistoryState::new(history::History::load(file, now_secs())));
            tray(app.handle())?;
            let handle = app.handle().clone();
            // What Monitor does on its own must work before, and without, the window.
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
                create_main(&handle)?;
            }
            std::thread::Builder::new()
                .name("helm-sampler".into())
                .spawn({
                    let handle = handle.clone();
                    move || sampler(handle, for_thread)
                })?;
            std::thread::Builder::new()
                .name("helm-auto-clean".into())
                .spawn({
                    let handle = handle.clone();
                    move || clean::watcher(handle, auto_clean)
                })?;
            std::thread::Builder::new().name("helm-junk".into()).spawn(move || junk::watcher(handle, schedule))?;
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
            set_interval,
            set_paused,
            set_hidden,
            hello,
            draw_when_covered,
            timings,
            set_close_to_tray,
            machine,
            disks,
            end_processes,
            reveal,
            show_properties,
            toggle_mini,
            mini_open,
            open_main,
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
        .expect("failed to start Helm Monitor")
        .run(|app, event| {
            // With the window closed to the tray nothing is open, which normally ends the app.
            if let RunEvent::ExitRequested { api, code, .. } = &event {
                if code.is_none() && app.state::<Arc<Control>>().close_to_tray.load(Ordering::Relaxed) {
                    api.prevent_exit();
                }
            }
            if let RunEvent::Exit = event {
                // Nothing may stay frozen once Monitor is gone.
                app.state::<auto::EngineState>().lock().unwrap().stop_game(None);
                app.state::<history::HistoryState>().lock().unwrap().save();
            }
        });
}
