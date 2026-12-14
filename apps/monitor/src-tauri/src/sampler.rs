//! The sampling thread: reads the machine once per interval and sends the window what it shows.

use crate::{auto, clean, gpu, history, net, procs, store, system};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sysinfo::System;
use tauri::{AppHandle, Emitter, Manager, State};

/// How often to sample while nothing is on screen. History, alerts and rules still need readings.
const BACKGROUND_MS: u64 = 5000;

/// What the window and the tray tell the sampling thread, and what it tells them back.
pub struct Control {
    pub interval_ms: AtomicU64,
    pub paused: AtomicBool,
    /// The main window is minimized or in the tray.
    pub hidden: AtomicBool,
    /// The mini monitor is open, so readings are on screen even when the main window isn't.
    pub mini: AtomicBool,
    pub close_to_tray: AtomicBool,
    /// pid -> (parent pid, when it started) from the latest sample, for ending whole trees.
    pub parents: Mutex<HashMap<u32, (u32, u64)>>,
    /// Keep sending readings to the window even when another window covers it. For testing.
    pub draw_covered: AtomicBool,
    /// The interface just loaded and needs every process's name again.
    pub resend: AtomicBool,
    /// Milliseconds the last sample spent in each step, for tuning.
    pub timings: Mutex<Vec<(&'static str, f32)>>,
}

impl Default for Control {
    fn default() -> Self {
        Self {
            interval_ms: AtomicU64::new(1000),
            paused: AtomicBool::new(false),
            hidden: AtomicBool::new(false),
            mini: AtomicBool::new(false),
            close_to_tray: AtomicBool::new(false),
            parents: Mutex::new(HashMap::new()),
            draw_covered: AtomicBool::new(false),
            resend: AtomicBool::new(false),
            timings: Mutex::new(Vec::new()),
        }
    }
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

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn run(app: AppHandle, ctl: Arc<Control>) {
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
                && app
                    .get_webview_window("main")
                    .and_then(|w| w.hwnd().ok())
                    .is_some_and(|window| ctl.draw_covered.load(Ordering::Relaxed) || !system::covered(window.0 as _));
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

        *ctl.parents.lock().unwrap() = rows.iter().map(|r| (r.pid, (r.parent, r.created))).collect();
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
        let tip = format!("ShiftEsc\nProcessor {cpu:.0}%\nMemory {mem_pct:.0}%{}", gpu_pct.map(|g| format!("\nGraphics {g:.0}%")).unwrap_or_default());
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
pub fn set_interval(ctl: State<Arc<Control>>, ms: u64) {
    ctl.interval_ms.store(ms.clamp(250, 10_000), Ordering::Relaxed);
}

#[tauri::command]
pub fn set_paused(ctl: State<Arc<Control>>, paused: bool) {
    ctl.paused.store(paused, Ordering::Relaxed);
}

#[tauri::command]
pub fn timings(ctl: State<Arc<Control>>) -> Vec<(&'static str, f32)> {
    ctl.timings.lock().unwrap().clone()
}

#[tauri::command]
pub fn draw_when_covered(ctl: State<Arc<Control>>, on: bool) {
    ctl.draw_covered.store(on, Ordering::Relaxed);
}

/// Called by the main window when it loads, so the next sample names every process.
#[tauri::command]
pub fn hello(ctl: State<Arc<Control>>) {
    ctl.resend.store(true, Ordering::Relaxed);
}

#[tauri::command]
pub fn set_hidden(ctl: State<Arc<Control>>, hidden: bool) {
    ctl.hidden.store(hidden, Ordering::Relaxed);
}

#[tauri::command]
pub fn set_close_to_tray(app: AppHandle, ctl: State<Arc<Control>>, on: bool) {
    store::save(&app, "tray", &on);
    ctl.close_to_tray.store(on, Ordering::Relaxed);
}
