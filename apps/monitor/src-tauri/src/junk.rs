//! Leftover files: measuring them, deleting them, and doing that on a schedule.
//!
//! Nothing here touches a file the user might want. Every kind is a cache or a leftover
//! that its owner rebuilds or never reads again, and anything inside a folder the user
//! has marked "never delete" is skipped, both when measuring and when deleting.

use crate::ffi::*;
use crate::store;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_notification::NotificationExt;

const DAY: Duration = Duration::from_secs(24 * 3600);
const NOW: Duration = Duration::ZERO;

/// A kind of leftover: where it lives and how old a file must be before it may go.
struct Kind {
    id: &'static str,
    /// "windows" or "apps": which list it is shown in.
    group: &'static str,
    min_age: Duration,
    /// Most of it can only be deleted as administrator.
    admin: bool,
    roots: fn() -> Vec<PathBuf>,
    /// When set, only files whose name passes are counted.
    only: Option<fn(&str) -> bool>,
}

fn env_dir(name: &str, rest: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os(name)?).join(rest))
}

/// The folders named `leaves` inside the folder `name`\`rest`, those that exist.
fn leaves(name: &str, rest: &str, leaves: &[&str]) -> Vec<PathBuf> {
    let Some(base) = env_dir(name, rest) else { return Vec::new() };
    leaves.iter().map(|leaf| base.join(leaf)).collect()
}

const WEB_CACHE: [&str; 5] = ["Cache", "Code Cache", "GPUCache", "DawnGraphiteCache", "DawnWebGPUCache"];

const KINDS: [Kind; 15] = [
    Kind { id: "temp", group: "windows", min_age: DAY, admin: false, roots: || vec![std::env::temp_dir()], only: None },
    Kind { id: "wintemp", group: "windows", min_age: DAY, admin: true, roots: || env_dir("SystemRoot", "Temp").into_iter().collect(), only: None },
    Kind {
        id: "thumbs",
        group: "windows",
        min_age: NOW,
        admin: false,
        roots: || env_dir("LOCALAPPDATA", r"Microsoft\Windows\Explorer").into_iter().collect(),
        only: Some(|name| {
            let name = name.to_ascii_lowercase();
            (name.starts_with("thumbcache_") || name.starts_with("iconcache_")) && name.ends_with(".db")
        }),
    },
    Kind {
        id: "crashes",
        group: "windows",
        min_age: NOW,
        admin: false,
        roots: || {
            let mut all = leaves("LOCALAPPDATA", "", &["CrashDumps"]);
            all.extend(leaves("LOCALAPPDATA", r"Microsoft\Windows\WER", &["ReportArchive", "ReportQueue"]));
            all.extend(leaves("ProgramData", r"Microsoft\Windows\WER", &["ReportArchive", "ReportQueue"]));
            all
        },
        only: None,
    },
    Kind {
        id: "shaders",
        group: "windows",
        min_age: NOW,
        admin: false,
        roots: || {
            let mut all = leaves("LOCALAPPDATA", "", &["D3DSCache"]);
            all.extend(leaves("LOCALAPPDATA", "NVIDIA", &["DXCache", "GLCache"]));
            all.extend(leaves("LOCALAPPDATA", "AMD", &["DxCache", "DxcCache", "GLCache", "VkCache"]));
            all
        },
        only: None,
    },
    Kind { id: "logs", group: "windows", min_age: Duration::from_secs(7 * 24 * 3600), admin: true, roots: || env_dir("SystemRoot", "Logs").into_iter().collect(), only: None },
    Kind { id: "updates", group: "windows", min_age: NOW, admin: true, roots: || env_dir("SystemRoot", r"SoftwareDistribution\Download").into_iter().collect(), only: None },
    Kind {
        id: "delivery",
        group: "windows",
        min_age: NOW,
        admin: true,
        roots: || env_dir("SystemRoot", r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache").into_iter().collect(),
        only: None,
    },
    Kind {
        id: "discord",
        group: "apps",
        min_age: NOW,
        admin: false,
        roots: || ["discord", "discordptb", "discordcanary"].iter().flat_map(|app| leaves("APPDATA", app, &WEB_CACHE)).collect(),
        only: None,
    },
    Kind { id: "steam", group: "apps", min_age: NOW, admin: false, roots: || leaves("LOCALAPPDATA", "Steam", &["htmlcache"]), only: None },
    Kind {
        id: "spotify",
        group: "apps",
        min_age: NOW,
        admin: false,
        roots: || {
            let mut all = leaves("LOCALAPPDATA", "Spotify", &["Storage", "Data"]);
            all.extend(leaves("LOCALAPPDATA", r"Packages\SpotifyAB.SpotifyMusic_zpdnekdrzrea0\LocalCache\Spotify", &["Data"]));
            all
        },
        only: None,
    },
    Kind {
        id: "teams",
        group: "apps",
        min_age: NOW,
        admin: false,
        roots: || {
            let mut all = leaves("APPDATA", r"Microsoft\Teams", &WEB_CACHE);
            all.extend(leaves("LOCALAPPDATA", r"Packages\MSTeams_8wekyb3d8bbwe\LocalCache\Microsoft\MSTeams\EBWebView\Default", &WEB_CACHE));
            all
        },
        only: None,
    },
    Kind {
        id: "epic",
        group: "apps",
        min_age: NOW,
        admin: false,
        roots: || {
            // The launcher numbers its cache folder: webcache, webcache_4147 and so on.
            let Some(saved) = env_dir("LOCALAPPDATA", r"EpicGamesLauncher\Saved") else { return Vec::new() };
            std::fs::read_dir(saved)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().to_ascii_lowercase().starts_with("webcache"))
                .map(|e| e.path())
                .collect()
        },
        only: None,
    },
    Kind {
        id: "vscode",
        group: "apps",
        min_age: NOW,
        admin: false,
        roots: || leaves("APPDATA", "Code", &["Cache", "Code Cache", "GPUCache", "CachedData", "CachedExtensionVSIXs", "logs"]),
        only: None,
    },
    Kind { id: "slack", group: "apps", min_age: NOW, admin: false, roots: || leaves("APPDATA", "Slack", &WEB_CACHE), only: None },
];

/// One thing inside a kind, big enough to be worth naming.
#[derive(Serialize, Default, Clone)]
pub struct Item {
    name: String,
    path: String,
    bytes: u64,
}

#[derive(Serialize, Default)]
pub struct Junk {
    id: &'static str,
    group: &'static str,
    admin: bool,
    /// The app or folder this kind belongs to exists on this PC.
    present: bool,
    bytes: u64,
    files: u64,
    /// The largest things inside, biggest first.
    largest: Vec<Item>,
}

/// One pass over a folder, counting what may go and deleting it when asked to.
pub struct Sweep<'a> {
    pub delete: bool,
    pub cutoff: SystemTime,
    /// Lower-case folders to leave alone, without a trailing backslash.
    pub exclude: &'a [String],
    pub only: Option<fn(&str) -> bool>,
    pub bytes: u64,
    pub files: u64,
}

impl Sweep<'_> {
    fn kept(&self, path: &Path) -> bool {
        if self.exclude.is_empty() {
            return false;
        }
        let path = path.to_string_lossy().to_lowercase();
        self.exclude.iter().any(|keep| path == *keep || (path.starts_with(keep.as_str()) && path.as_bytes().get(keep.len()) == Some(&b'\\')))
    }

    /// Handles one file or folder. Links are never followed: what they point at isn't ours.
    pub fn entry(&mut self, entry: &std::fs::DirEntry) {
        let Ok(kind) = entry.file_type() else { return };
        let path = entry.path();
        if kind.is_symlink() || self.kept(&path) {
            return;
        }
        let Ok(meta) = entry.metadata() else { return };
        let old = meta.modified().is_ok_and(|m| m <= self.cutoff);
        if kind.is_dir() {
            for inner in std::fs::read_dir(&path).into_iter().flatten().flatten() {
                self.entry(&inner);
            }
            if self.delete && old {
                // Fails unless the folder is now empty, which is the point.
                let _ = std::fs::remove_dir(&path);
            }
        } else if old && self.only.is_none_or(|passes| passes(&entry.file_name().to_string_lossy())) && (!self.delete || std::fs::remove_file(&path).is_ok()) {
            self.bytes += meta.len();
            self.files += 1;
        }
    }
}

/// Bytes and files under `dir`, deleting them when `delete` is set.
pub fn sweep_dir(dir: &Path, delete: bool) -> (u64, u64) {
    let mut sweep = Sweep { delete, cutoff: SystemTime::now(), exclude: &[], only: None, bytes: 0, files: 0 };
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        sweep.entry(&entry);
    }
    (sweep.bytes, sweep.files)
}

fn sweep_kind(kind: &Kind, delete: bool, exclude: &[String]) -> Junk {
    let roots: Vec<PathBuf> = (kind.roots)().into_iter().filter(|p| p.is_dir()).collect();
    let mut junk = Junk { id: kind.id, group: kind.group, admin: kind.admin, present: !roots.is_empty(), ..Default::default() };
    let Some(cutoff) = SystemTime::now().checked_sub(kind.min_age) else { return junk };
    for root in &roots {
        // Sized one child at a time, so the biggest can be named.
        for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let mut sweep = Sweep { delete, cutoff, exclude, only: kind.only, bytes: 0, files: 0 };
            sweep.entry(&entry);
            junk.bytes += sweep.bytes;
            junk.files += sweep.files;
            if sweep.bytes == 0 {
                continue;
            }
            // With several roots (an app's cache folders), name the folder rather than its contents.
            let shown = if roots.len() > 1 || kind.only.is_some() { root.clone() } else { entry.path() };
            let path = shown.to_string_lossy().into_owned();
            match junk.largest.iter_mut().find(|item| item.path == path) {
                Some(found) => found.bytes += sweep.bytes,
                None => junk.largest.push(Item { name: shown.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path, bytes: sweep.bytes }),
            }
        }
    }
    junk.largest.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    junk.largest.truncate(8);
    junk
}

fn recycle_bin() -> (u64, u64) {
    let mut info = SHQUERYRBINFO { size: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    if unsafe { SHQueryRecycleBinW(null(), &mut info) } != 0 {
        return (0, 0);
    }
    (info.bytes.max(0) as u64, info.items.max(0) as u64)
}

fn normalize(exclude: Vec<String>) -> Vec<String> {
    exclude.into_iter().map(|p| p.trim().trim_end_matches('\\').to_lowercase()).filter(|p| !p.is_empty()).collect()
}

/// Every kind goes through its folders at the same time: they are different places on disk.
fn sweep_all(ids: Option<&[String]>, delete: bool, exclude: &[String]) -> Vec<Junk> {
    let wanted: Vec<&Kind> = KINDS.iter().filter(|kind| ids.is_none_or(|ids| ids.iter().any(|id| id == kind.id))).collect();
    std::thread::scope(|scope| {
        let running: Vec<_> = wanted.iter().map(|kind| scope.spawn(move || sweep_kind(kind, delete, exclude))).collect();
        running.into_iter().filter_map(|thread| thread.join().ok()).collect()
    })
}

fn clean(ids: &[String], exclude: &[String]) -> Vec<Junk> {
    let mut done = sweep_all(Some(ids), true, exclude);
    if ids.iter().any(|id| id == "recycle") {
        let (bytes, files) = recycle_bin();
        // No confirmation, progress window or sound: the app asked already.
        if files > 0 && unsafe { SHEmptyRecycleBinW(null_mut(), null(), 1 | 2 | 4) } == 0 {
            done.push(Junk { id: "recycle", group: "windows", present: true, bytes, files, ..Default::default() });
        }
    }
    done
}

/// How much each kind of leftover holds right now.
#[tauri::command(async)]
pub fn scan_junk(exclude: Vec<String>) -> Vec<Junk> {
    let mut all = sweep_all(None, false, &normalize(exclude));
    let (bytes, files) = recycle_bin();
    all.push(Junk { id: "recycle", group: "windows", present: true, bytes, files, ..Default::default() });
    all
}

/// Deletes the kinds asked for and reports what actually went.
#[tauri::command(async)]
pub fn clean_junk(ids: Vec<String>, exclude: Vec<String>) -> Vec<Junk> {
    clean(&ids, &normalize(exclude))
}

// ---- On a schedule -----------------------------------------------------------------

/// When to clean without being asked, and what.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Schedule {
    /// "off", "weekly", or "low": when the system drive has under `free_gb` left.
    mode: String,
    free_gb: u64,
    ids: Vec<String>,
    exclude: Vec<String>,
}

pub type ScheduleState = Arc<Mutex<Schedule>>;

#[tauri::command]
pub fn set_junk_schedule(app: AppHandle, state: State<ScheduleState>, schedule: Schedule) {
    store::save(&app, "junk-schedule", &schedule);
    *state.lock().unwrap() = schedule;
}

fn system_drive_free() -> Option<u64> {
    let drive = format!("{}\\", std::env::var("SystemDrive").ok()?);
    let mut free = 0u64;
    (unsafe { GetDiskFreeSpaceExW(wide(&drive).as_ptr(), &mut free, null_mut(), null_mut()) } != 0).then_some(free)
}

pub fn size_text(bytes: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    if bytes as f64 >= GB {
        format!("{:.1} GB", bytes as f64 / GB)
    } else {
        format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn watcher(app: AppHandle, state: ScheduleState) {
    // Not straight after sign-in, when the disk is busy enough already.
    std::thread::sleep(Duration::from_secs(180));
    loop {
        let schedule = state.lock().unwrap().clone();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let last: u64 = store::load(&app, "junk-last");
        let due = match schedule.mode.as_str() {
            "weekly" => now >= last + 7 * 24 * 3600,
            // At most daily: a drive that stays full would otherwise be swept all day.
            "low" => now >= last + 24 * 3600 && system_drive_free().is_some_and(|free| free < schedule.free_gb << 30),
            _ => false,
        };
        if due && !schedule.ids.is_empty() {
            store::save(&app, "junk-last", &now);
            let bytes: u64 = clean(&schedule.ids, &normalize(schedule.exclude)).iter().map(|j| j.bytes).sum();
            if bytes > 0 {
                let _ = app.notification().builder().title("Disk cleaned").body(format!("Monitor deleted {} of leftover files.", size_text(bytes))).show();
                let _ = app.emit("junk-cleaned", bytes);
            }
        }
        std::thread::sleep(Duration::from_secs(600));
    }
}
