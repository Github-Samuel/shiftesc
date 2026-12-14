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
    Kind {
        id: "logs",
        group: "windows",
        min_age: Duration::from_secs(7 * 24 * 3600),
        admin: true,
        roots: || env_dir("SystemRoot", "Logs").into_iter().collect(),
        only: None,
    },
    Kind {
        id: "updates",
        group: "windows",
        min_age: NOW,
        admin: true,
        roots: || env_dir("SystemRoot", r"SoftwareDistribution\Download").into_iter().collect(),
        only: None,
    },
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
        self.exclude.iter().any(|keep| crate::places::within(path, Path::new(keep)))
    }

    /// Handles one file or folder. Links are never followed: what they point at isn't ours.
    pub fn entry(&mut self, entry: &std::fs::DirEntry) {
        let Ok(kind) = entry.file_type() else { return };
        let path = entry.path();
        if kind.is_symlink() || self.kept(&path) {
            return;
        }
        let Ok(meta) = entry.metadata() else { return };
        // Old means not written and not put here since the cutoff. An installer unpacking
        // right now gives its files their original dates, years back, but they arrived today.
        let old = meta.modified().is_ok_and(|m| m <= self.cutoff) && meta.created().is_ok_and(|c| c <= self.cutoff);
        if kind.is_dir() {
            for inner in std::fs::read_dir(&path).into_iter().flatten().flatten() {
                self.entry(&inner);
            }
            // A kind that only takes certain files leaves the folders they sit in.
            if self.delete && old && self.only.is_none() {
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
    // A cache folder swapped for a link to somewhere else is not a cache folder.
    if !crate::places::plain_dir(dir) {
        return (0, 0);
    }
    let mut sweep = Sweep { delete, cutoff: SystemTime::now(), exclude: &[], only: None, bytes: 0, files: 0 };
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        sweep.entry(&entry);
    }
    (sweep.bytes, sweep.files)
}

fn sweep_kind(kind: &Kind, delete: bool, exclude: &[String]) -> Junk {
    // Resolved to their real spelling, so every path below compares with the never-delete
    // list however `%TEMP%` happens to be written (short names, another case).
    let roots: Vec<PathBuf> = (kind.roots)().into_iter().filter(|p| crate::places::cleanable(p)).filter_map(|p| crate::places::real(&p)).collect();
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
                None => {
                    junk.largest.push(Item { name: shown.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path, bytes: sweep.bytes })
                }
            }
        }
    }
    junk.largest.sort_by_key(|file| std::cmp::Reverse(file.bytes));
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
    // A folder typed with forward slashes is the same folder: paths are compared with backslashes.
    exclude
        .into_iter()
        .map(|p| p.trim().trim_matches('"').replace('/', "\\").trim_end_matches('\\').to_string())
        .filter(|p| !p.is_empty())
        // The real spelling when the folder exists, so it matches what the sweep sees.
        .map(|p| crate::places::real(Path::new(&p)).map(|real| real.to_string_lossy().into_owned()).unwrap_or(p).to_lowercase())
        .collect()
}

/// The kinds asked for by id, or all of them. An id that names no kind picks nothing.
fn wanted(ids: Option<&[String]>) -> Vec<&'static Kind> {
    KINDS.iter().filter(|kind| ids.is_none_or(|ids| ids.iter().any(|id| id == kind.id))).collect()
}

/// Every kind goes through its folders at the same time: they are different places on disk.
fn sweep_all(ids: Option<&[String]>, delete: bool, exclude: &[String]) -> Vec<Junk> {
    let wanted = wanted(ids);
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

/// Whether a scheduled clean should run now. `last` is when the previous one ran, and `free`
/// (bytes left on the system drive) is only asked for once enough time has passed.
fn due(schedule: &Schedule, now: u64, last: u64, free: impl FnOnce() -> Option<u64>) -> bool {
    match schedule.mode.as_str() {
        "weekly" => now >= last + 7 * 24 * 3600,
        // At most daily: a drive that stays full would otherwise be swept all day.
        "low" => now >= last + 24 * 3600 && free().is_some_and(|free| free < schedule.free_gb << 30),
        _ => false,
    }
}

pub fn watcher(app: AppHandle, state: ScheduleState) {
    // Not straight after sign-in, when the disk is busy enough already.
    std::thread::sleep(Duration::from_secs(180));
    loop {
        let schedule = state.lock().unwrap().clone();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let last: u64 = store::load(&app, "junk-last");
        if due(&schedule, now, last, system_drive_free) && !schedule.ids.is_empty() {
            store::save(&app, "junk-last", &now);
            let bytes: u64 = clean(&schedule.ids, &normalize(schedule.exclude)).iter().map(|j| j.bytes).sum();
            if bytes > 0 {
                let _ = app.notification().builder().title("Disk cleaned").body(format!("ShiftEsc deleted {} of leftover files.", size_text(bytes))).show();
                let _ = app.emit("junk-cleaned", bytes);
            }
        }
        std::thread::sleep(Duration::from_secs(600));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;

    /// A folder of one test's own. It sits in the real temp folder, which is never swept itself.
    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("helm-junk-test-{name}-{}", std::process::id()))
    }

    fn fresh(name: &str) -> PathBuf {
        let root = scratch(name);
        unlink(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    /// Removes a test folder. Links go first and on their own, so nothing is deleted through one.
    fn unlink(root: &Path) {
        for entry in fs::read_dir(root).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
                let _ = fs::remove_dir(entry.path()).or_else(|_| fs::remove_file(entry.path()));
            } else if entry.path().is_dir() {
                unlink(&entry.path());
            }
        }
        let _ = fs::remove_dir_all(root);
    }

    /// Sets when a file or folder was last changed to `age` ago.
    fn set_age(path: &Path, age: Duration) {
        // The flag lets a folder be opened the way a file is.
        let file = fs::OpenOptions::new().write(true).custom_flags(0x0200_0000).open(path).unwrap();
        use std::os::windows::fs::FileTimesExt;
        let then = SystemTime::now() - age;
        file.set_times(fs::FileTimes::new().set_modified(then).set_created(then)).unwrap();
    }

    fn put(path: &Path, bytes: usize, age: Duration) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![1u8; bytes]).unwrap();
        set_age(path, age);
    }

    fn kind(roots: fn() -> Vec<PathBuf>, min_age: Duration, only: Option<fn(&str) -> bool>) -> Kind {
        Kind { id: "test", group: "windows", min_age, admin: false, roots, only }
    }

    fn junction(link: &Path, target: &Path) -> bool {
        std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(link).arg(target).output().is_ok_and(|out| out.status.success()) && link.exists()
    }

    fn keep(folders: &[String]) -> Vec<String> {
        normalize(folders.to_vec())
    }

    #[test]
    fn files_younger_than_the_minimum_age_stay_and_older_ones_go() {
        let root = fresh("age");
        put(&root.join("old.tmp"), 100, 2 * DAY);
        put(&root.join("just-old.tmp"), 20, DAY + Duration::from_secs(60));
        put(&root.join("almost-old.tmp"), 3, DAY - Duration::from_secs(60));
        put(&root.join("new.tmp"), 50, Duration::from_secs(3600));
        put(&root.join(r"sub\old.log"), 30, 3 * DAY);
        put(&root.join(r"sub\new.log"), 7, NOW);
        let junk = sweep_kind(&kind(|| vec![scratch("age")], DAY, None), true, &[]);
        assert_eq!((junk.bytes, junk.files), (150, 3));
        assert!(junk.present);
        for gone in ["old.tmp", "just-old.tmp", r"sub\old.log"] {
            assert!(!root.join(gone).exists(), "{gone} should be deleted");
        }
        for stays in ["almost-old.tmp", "new.tmp", r"sub\new.log"] {
            assert!(root.join(stays).exists(), "{stays} is too new to delete");
        }
        unlink(&root);
    }

    #[test]
    fn a_folder_goes_only_when_it_is_old_and_was_emptied() {
        let root = fresh("folders");
        put(&root.join(r"emptied\deep\old.tmp"), 10, 2 * DAY);
        put(&root.join(r"half\old.tmp"), 10, 2 * DAY);
        put(&root.join(r"half\new.tmp"), 10, NOW);
        put(&root.join(r"young\old.tmp"), 10, 2 * DAY);
        fs::create_dir_all(root.join("empty-old")).unwrap();
        fs::create_dir_all(root.join("empty-young")).unwrap();
        // Writing a file changes its folder's time, so the folders are aged last.
        for old in [r"emptied\deep", "emptied", "half", "empty-old"] {
            set_age(&root.join(old), 2 * DAY);
        }
        let junk = sweep_kind(&kind(|| vec![scratch("folders")], DAY, None), true, &[]);
        assert_eq!((junk.bytes, junk.files), (30, 3));
        assert!(!root.join("emptied").exists());
        assert!(!root.join("empty-old").exists());
        // Something is still in it.
        assert!(root.join(r"half\new.tmp").exists());
        // Made within the last day: whoever made it may be about to fill it.
        assert!(root.join("young").is_dir() && !root.join(r"young\old.tmp").exists());
        assert!(root.join("empty-young").is_dir());
        // The folder being cleaned is never removed itself.
        assert!(root.is_dir());
        unlink(&root);
    }

    #[test]
    fn measuring_deletes_nothing_and_counts_what_would_go() {
        let root = fresh("measure");
        put(&root.join("old.tmp"), 1000, 2 * DAY);
        put(&root.join("new.tmp"), 500, NOW);
        put(&root.join(r"sub\deep\old.bin"), 250, 9 * DAY);
        fs::create_dir_all(root.join("empty")).unwrap();
        for old in [r"sub\deep", "sub", "empty"] {
            set_age(&root.join(old), 2 * DAY);
        }
        let test = kind(|| vec![scratch("measure")], DAY, None);
        let measured = sweep_kind(&test, false, &[]);
        assert_eq!((measured.bytes, measured.files), (1250, 2));
        for stays in ["old.tmp", "new.tmp", r"sub\deep\old.bin", "empty"] {
            assert!(root.join(stays).exists(), "measuring removed {stays}");
        }
        assert_eq!(fs::read(root.join("old.tmp")).unwrap(), vec![1u8; 1000]);
        // Deleting then removes exactly what was measured.
        let cleaned = sweep_kind(&test, true, &[]);
        assert_eq!((cleaned.bytes, cleaned.files), (1250, 2));
        let after = sweep_kind(&test, false, &[]);
        assert_eq!((after.bytes, after.files), (0, 0));
        unlink(&root);
    }

    #[test]
    fn never_delete_folders_survive_with_everything_under_them() {
        let typed = scratch("keep").join("Keep").to_string_lossy().into_owned();
        // As people type them: another case, a backslash or two at the end, spaces around.
        let spellings = [typed.clone(), format!("{}\\", typed.to_uppercase()), format!("  {}\\\\  ", typed.to_lowercase())];
        for spelling in spellings {
            let root = fresh("keep");
            put(&root.join(r"Keep\a.txt"), 10, 2 * DAY);
            put(&root.join(r"Keep\deep\deeper\b.txt"), 10, 2 * DAY);
            fs::create_dir_all(root.join(r"Keep\empty")).unwrap();
            // Only the start of its name is the same.
            put(&root.join(r"Keeper\c.txt"), 7, 2 * DAY);
            put(&root.join("gone.txt"), 5, 2 * DAY);
            let exclude = keep(std::slice::from_ref(&spelling));
            for delete in [false, true] {
                let junk = sweep_kind(&kind(|| vec![scratch("keep")], NOW, None), delete, &exclude);
                assert_eq!((junk.bytes, junk.files), (12, 2), "typed as {spelling:?}, delete {delete}");
                for stays in [r"Keep\a.txt", r"Keep\deep\deeper\b.txt", r"Keep\empty"] {
                    assert!(root.join(stays).exists(), "{stays} was deleted, kept as {spelling:?}");
                }
            }
            assert!(!root.join("Keeper").exists() && !root.join("gone.txt").exists());
            unlink(&root);
        }
    }

    #[test]
    fn a_never_delete_folder_typed_with_forward_slashes_survives() {
        let root = fresh("slashes");
        put(&root.join(r"Keep\deep\a.txt"), 10, 2 * DAY);
        put(&root.join("gone.txt"), 5, 2 * DAY);
        let typed = format!("{}/", root.join(r"Keep\deep").to_string_lossy().replace('\\', "/"));
        let junk = sweep_kind(&kind(|| vec![scratch("slashes")], NOW, None), true, &keep(&[typed]));
        assert_eq!((junk.bytes, junk.files), (5, 1));
        assert!(root.join(r"Keep\deep\a.txt").exists());
        unlink(&root);
    }

    #[test]
    fn a_never_delete_folder_deep_inside_keeps_the_folders_above_it() {
        let root = fresh("nested");
        put(&root.join(r"a\b\keep\precious.txt"), 10, 2 * DAY);
        put(&root.join(r"a\b\junk.txt"), 4, 2 * DAY);
        put(&root.join(r"a\junk.txt"), 4, 2 * DAY);
        let exclude = keep(&[root.join(r"a\b\keep").to_string_lossy().into_owned()]);
        let junk = sweep_kind(&kind(|| vec![scratch("nested")], NOW, None), true, &exclude);
        assert_eq!((junk.bytes, junk.files), (8, 2));
        assert!(root.join(r"a\b\keep\precious.txt").exists());
        unlink(&root);
    }

    #[test]
    fn keeping_the_cleaned_folder_or_one_above_it_keeps_all_of_it() {
        let root = fresh("above");
        put(&root.join(r"cache\a.txt"), 10, 2 * DAY);
        put(&root.join(r"cache\sub\b.txt"), 10, 2 * DAY);
        let test = kind(|| vec![scratch("above").join("cache")], NOW, None);
        for folder in [root.join("cache"), root.clone()] {
            let junk = sweep_kind(&test, true, &keep(&[folder.to_string_lossy().into_owned()]));
            assert_eq!((junk.bytes, junk.files), (0, 0));
            assert!(root.join(r"cache\a.txt").exists() && root.join(r"cache\sub\b.txt").exists());
        }
        unlink(&root);
    }

    #[test]
    fn a_single_file_can_be_kept() {
        let root = fresh("onefile");
        put(&root.join("keep.txt"), 10, 2 * DAY);
        put(&root.join("keep.txt.bak"), 3, 2 * DAY);
        let exclude = keep(&[root.join("KEEP.TXT").to_string_lossy().into_owned()]);
        let junk = sweep_kind(&kind(|| vec![scratch("onefile")], NOW, None), true, &exclude);
        assert_eq!((junk.bytes, junk.files), (3, 1));
        assert!(root.join("keep.txt").exists());
        unlink(&root);
    }

    /// The 8.3 spelling Windows also knows a path by, when the drive keeps those.
    fn short_path(path: &Path) -> Option<PathBuf> {
        extern "system" {
            fn GetShortPathNameW(long: *const u16, short: *mut u16, len: u32) -> u32;
        }
        let mut short = [0u16; 1024];
        let len = unsafe { GetShortPathNameW(wide(&path.to_string_lossy()).as_ptr(), short.as_mut_ptr(), short.len() as u32) } as usize;
        let short = PathBuf::from(String::from_utf16_lossy(short.get(..len)?));
        (len > 0 && short != path).then_some(short)
    }

    #[test]
    fn a_never_delete_folder_survives_when_temp_is_spelled_with_short_names() {
        let root = fresh("shortnames");
        put(&root.join(r"Keep this folder\precious.txt"), 10, 2 * DAY);
        // Not every drive keeps short names. Without them there is nothing to tell apart.
        if short_path(&root).is_some() {
            let exclude = keep(&[root.join("Keep this folder").to_string_lossy().into_owned()]);
            let test = kind(|| short_path(&scratch("shortnames")).into_iter().collect(), NOW, None);
            let junk = sweep_kind(&test, true, &exclude);
            let survived = root.join(r"Keep this folder\precious.txt").exists();
            unlink(&root);
            assert!(survived, "deleted {} bytes from a folder marked never delete", junk.bytes);
        }
        unlink(&root);
    }

    #[test]
    fn links_are_never_followed_or_deleted_through() {
        let root = fresh("links");
        let outside = fresh("links-outside");
        put(&outside.join("precious.txt"), 10, 5 * DAY);
        put(&outside.join(r"deep\precious.txt"), 10, 5 * DAY);
        put(&root.join("junk.tmp"), 5, 5 * DAY);
        fs::create_dir_all(root.join("sub")).unwrap();
        // Making links can be refused (no rights, no developer mode). What can't be made isn't checked.
        let mut links = Vec::new();
        for link in [root.join("junction"), root.join(r"sub\junction")] {
            if junction(&link, &outside) {
                links.push(link);
            }
        }
        if std::os::windows::fs::symlink_dir(&outside, root.join("dirlink")).is_ok() {
            links.push(root.join("dirlink"));
        }
        if std::os::windows::fs::symlink_file(outside.join("precious.txt"), root.join("filelink.txt")).is_ok() {
            links.push(root.join("filelink.txt"));
        }
        for delete in [false, true] {
            let junk = sweep_kind(&kind(|| vec![scratch("links")], NOW, None), delete, &[]);
            // Only the real file counts: nothing behind a link is measured either.
            assert_eq!((junk.bytes, junk.files), (5, 1), "delete {delete}, links {links:?}");
            assert_eq!(fs::read(outside.join("precious.txt")).unwrap(), vec![1u8; 10]);
            assert!(outside.join(r"deep\precious.txt").exists());
        }
        assert!(!root.join("junk.tmp").exists());
        for link in &links {
            assert!(fs::symlink_metadata(link).is_ok(), "{link:?} was removed");
        }
        unlink(&root);
        assert!(outside.join("precious.txt").exists());
        unlink(&outside);
    }

    #[test]
    fn sweeping_a_folder_leaves_links_alone_too() {
        let root = fresh("sweepdir");
        let outside = fresh("sweepdir-outside");
        put(&outside.join("precious.txt"), 10, DAY);
        put(&root.join("a.bin"), 100, DAY);
        put(&root.join(r"sub\b.bin"), 50, NOW);
        let linked = junction(&root.join("junction"), &outside);
        assert_eq!(sweep_dir(&root, false), (150, 2));
        assert!(root.join("a.bin").exists());
        assert_eq!(sweep_dir(&root, true), (150, 2));
        assert!(!root.join("a.bin").exists() && !root.join("sub").exists() && root.is_dir());
        assert!(outside.join("precious.txt").exists());
        assert!(!linked || fs::symlink_metadata(root.join("junction")).is_ok());
        // A folder that isn't there is nothing to sweep, not an error.
        assert_eq!(sweep_dir(&root.join("missing"), true), (0, 0));
        unlink(&root);
        unlink(&outside);
    }

    fn thumbs() -> fn(&str) -> bool {
        KINDS.iter().find(|kind| kind.id == "thumbs").unwrap().only.unwrap()
    }

    #[test]
    fn a_name_filter_deletes_only_matching_files() {
        let root = fresh("only");
        let matching = ["thumbcache_256.db", "IconCache_48.DB", r"sub\thumbcache_idx.db"];
        let others = ["thumbcache_256.db.bak", "settings.dat", "thumbcache.txt", "my_thumbcache_1.db", r"sub\notes.db", r"other\keep.ini"];
        for name in matching {
            put(&root.join(name), 100, DAY);
        }
        for name in others {
            put(&root.join(name), 9, DAY);
        }
        let test = kind(|| vec![scratch("only")], NOW, Some(thumbs()));
        let measured = sweep_kind(&test, false, &[]);
        assert_eq!((measured.bytes, measured.files), (300, 3));
        let junk = sweep_kind(&test, true, &[]);
        assert_eq!((junk.bytes, junk.files), (300, 3));
        for name in matching {
            assert!(!root.join(name).exists(), "{name} should be deleted");
        }
        for name in others {
            assert!(root.join(name).exists(), "{name} doesn't match and must stay");
        }
        unlink(&root);
    }

    #[test]
    fn a_name_filter_leaves_empty_folders_alone() {
        let root = fresh("only-folders");
        fs::create_dir_all(root.join("NotOurs")).unwrap();
        put(&root.join("thumbcache_1.db"), 10, DAY);
        sweep_kind(&kind(|| vec![scratch("only-folders")], NOW, Some(thumbs())), true, &[]);
        let survived = root.join("NotOurs").is_dir();
        unlink(&root);
        assert!(survived, "an empty folder that matches no filter was removed");
    }

    #[test]
    fn a_file_in_use_is_left_and_not_counted() {
        let root = fresh("inuse");
        put(&root.join(r"app\open.log"), 40, DAY);
        put(&root.join(r"app\closed.log"), 2, DAY);
        // Opened the way a running program holds its log: nobody else may delete it.
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(root.join(r"app\open.log")).unwrap();
        let junk = sweep_kind(&kind(|| vec![scratch("inuse")], NOW, None), true, &[]);
        assert_eq!((junk.bytes, junk.files), (2, 1));
        assert!(root.join(r"app\open.log").exists());
        drop(held);
        unlink(&root);
    }

    #[test]
    fn the_largest_things_are_named_biggest_first() {
        let root = fresh("largest");
        put(&root.join("small.tmp"), 10, DAY);
        put(&root.join(r"big\a.bin"), 600, DAY);
        put(&root.join(r"big\b.bin"), 400, DAY);
        put(&root.join("middle.tmp"), 500, DAY);
        fs::create_dir_all(root.join("nothing")).unwrap();
        let junk = sweep_kind(&kind(|| vec![scratch("largest")], NOW, None), false, &[]);
        let named: Vec<(&str, u64)> = junk.largest.iter().map(|item| (item.name.as_str(), item.bytes)).collect();
        assert_eq!(named, [("big", 1000), ("middle.tmp", 500), ("small.tmp", 10)]);
        // Shown by its real name, however the temp folder is spelled (short names on some PCs).
        assert_eq!(junk.largest[0].path, crate::places::real(&root.join("big")).unwrap().to_string_lossy());
        unlink(&root);
    }

    #[test]
    fn several_folders_of_one_kind_are_added_up_and_missing_ones_skipped() {
        let root = fresh("several");
        put(&root.join(r"Cache\a"), 100, DAY);
        put(&root.join(r"Cache\b"), 100, DAY);
        put(&root.join(r"GPUCache\c"), 30, DAY);
        put(&root.join(r"Settings\precious.json"), 5, DAY);
        let test = kind(|| ["Cache", "GPUCache", "Code Cache"].iter().map(|leaf| scratch("several").join(leaf)).collect(), NOW, None);
        let junk = sweep_kind(&test, true, &[]);
        assert_eq!((junk.bytes, junk.files, junk.present), (230, 3, true));
        // An app's cache folders are named as wholes, not file by file.
        let named: Vec<(&str, u64)> = junk.largest.iter().map(|item| (item.name.as_str(), item.bytes)).collect();
        assert_eq!(named, [("Cache", 200), ("GPUCache", 30)]);
        // What sits beside the cache folders is not the kind's to touch.
        assert!(root.join(r"Settings\precious.json").exists());
        assert!(root.join("Cache").is_dir() && !root.join("Code Cache").exists());
        unlink(&root);
    }

    #[test]
    fn an_app_that_is_not_installed_has_nothing_to_clean() {
        let junk = sweep_kind(&kind(|| vec![scratch("never-made")], NOW, None), true, &[]);
        assert_eq!((junk.bytes, junk.files, junk.present), (0, 0, false));
        assert!(!scratch("never-made").exists());
    }

    #[test]
    fn unknown_kind_ids_are_ignored() {
        let ids = |ids: &[&str]| -> Vec<String> { ids.iter().map(|id| id.to_string()).collect() };
        let picked = |list: &[&str]| -> Vec<&str> { wanted(Some(&ids(list))).iter().map(|kind| kind.id).collect() };
        assert_eq!(picked(&["nope", "temp", "", "../temp", "recycle"]), ["temp"]);
        // An id is matched whole and as written, so a near miss cleans nothing.
        assert!(picked(&["Temp", " temp", "temp ", "tem", "*", "all"]).is_empty());
        assert!(picked(&[]).is_empty());
        assert_eq!(picked(&["slack", "slack", "logs"]), ["logs", "slack"]);
        assert_eq!(wanted(None).len(), KINDS.len());
        // Nothing to sweep means nothing swept, whether measuring or deleting.
        assert!(sweep_all(Some(&ids(&["nope", ""])), true, &[]).is_empty());
        assert!(clean(&ids(&["nope"]), &[]).is_empty());
        assert!(clean(&[], &[]).is_empty());
    }

    #[test]
    fn every_kind_cleans_a_folder_well_inside_windows_or_an_app() {
        let bases: Vec<PathBuf> = ["SystemRoot", "LOCALAPPDATA", "APPDATA", "ProgramData"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
        let mut ids: Vec<&str> = KINDS.iter().map(|kind| kind.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), KINDS.len(), "two kinds share an id");
        for kind in &KINDS {
            assert!(kind.group == "windows" || kind.group == "apps");
            // The Recycle Bin is emptied by Windows, never swept as files.
            assert_ne!(kind.id, "recycle");
            // The temp folder is wherever Windows says it is.
            if kind.id == "temp" {
                continue;
            }
            // Only the paths are worked out here: nothing is measured or deleted.
            for root in (kind.roots)() {
                assert!(root.is_absolute(), "{}: {root:?}", kind.id);
                let inside = bases.iter().any(|base| root.starts_with(base) && root.components().count() > base.components().count());
                assert!(inside, "{} would clean {root:?}", kind.id);
            }
        }
    }

    #[test]
    fn only_thumbnail_and_icon_caches_pass_the_thumbnail_filter() {
        let passes = thumbs();
        for name in ["thumbcache_32.db", "thumbcache_idx.db", "iconcache_256.db", "ThumbCache_1280.DB", "IconCache_idx.db"] {
            assert!(passes(name), "{name}");
        }
        for name in ["thumbcache_32.db.bak", "thumbcache.db", "iconcache.db", "xthumbcache_32.db", "thumbcache_32.dbx", "ExplorerStartupLog.etl", ".db", ""] {
            assert!(!passes(name), "{name}");
        }
    }

    #[test]
    fn never_delete_folders_are_compared_in_one_spelling() {
        let typed = vec![r"  C:\Users\Me\Keep\  ".to_string(), "D:/Games/Cache//".into(), r"E:\".into(), "   ".into(), String::new(), r"\".into()];
        assert_eq!(normalize(typed), [r"c:\users\me\keep", r"d:\games\cache", "e:"]);
        let exclude = normalize(vec![r"C:\Keep".into(), r"E:\".into()]);
        let sweep = Sweep { delete: false, cutoff: SystemTime::now(), exclude: &exclude, only: None, bytes: 0, files: 0 };
        for kept in [r"C:\Keep", r"c:\keep\a.txt", r"C:\KEEP\a\b\c", r"E:\anything\at\all"] {
            assert!(sweep.kept(Path::new(kept)), "{kept}");
        }
        for free in [r"C:\Keeper", r"C:\Keep.txt", r"C:\Kee", r"C:\Other\Keep", r"D:\Keep", r"C:\"] {
            assert!(!sweep.kept(Path::new(free)), "{free}");
        }
        let nothing = Sweep { delete: false, cutoff: SystemTime::now(), exclude: &[], only: None, bytes: 0, files: 0 };
        assert!(!nothing.kept(Path::new(r"C:\Keep")));
    }

    #[test]
    fn sizes_are_written_in_megabytes_then_gigabytes() {
        assert_eq!(size_text(0), "0 MB");
        assert_eq!(size_text(300 << 20), "300 MB");
        assert_eq!(size_text((1 << 30) - 1), "1024 MB");
        assert_eq!(size_text(1 << 30), "1.0 GB");
        assert_eq!(size_text(5 * (1 << 30) / 2), "2.5 GB");
    }

    fn schedule(mode: &str, free_gb: u64) -> Schedule {
        Schedule { mode: mode.into(), free_gb, ids: vec!["temp".into()], exclude: Vec::new() }
    }

    #[test]
    fn a_weekly_clean_is_due_seven_days_after_the_last() {
        const WEEK: u64 = 7 * 24 * 3600;
        let never = || -> Option<u64> { panic!("free space doesn't matter to a weekly clean") };
        assert!(!due(&schedule("weekly", 0), 1_000_000 + WEEK - 1, 1_000_000, never));
        assert!(due(&schedule("weekly", 0), 1_000_000 + WEEK, 1_000_000, never));
        // Never cleaned before.
        assert!(due(&schedule("weekly", 0), 1_000_000, 0, never));
    }

    #[test]
    fn a_low_space_clean_needs_a_full_drive_and_a_day_since_the_last() {
        const DAY_SECS: u64 = 24 * 3600;
        let low = schedule("low", 20);
        assert!(due(&low, DAY_SECS, 0, || Some((20 << 30) - 1)));
        assert!(!due(&low, DAY_SECS, 0, || Some(20 << 30)));
        assert!(!due(&low, DAY_SECS, 0, || Some(500 << 30)));
        // Windows wouldn't say how much is free: not knowing is no reason to delete.
        assert!(!due(&low, DAY_SECS, 0, || None));
        assert!(!due(&low, DAY_SECS - 1, 0, || -> Option<u64> { panic!("asked for free space before a day had passed") }));
        assert!(!due(&schedule("low", 0), DAY_SECS, 0, || Some(0)));
    }

    #[test]
    fn nothing_is_cleaned_on_a_schedule_unless_it_is_switched_on() {
        for mode in ["off", "", "Weekly", "daily", "low "] {
            assert!(!due(&schedule(mode, 1000), u64::MAX / 2, 0, || Some(0)), "{mode:?}");
        }
        // Saved settings missing or half there read as "off".
        let empty: Schedule = serde_json::from_str("{}").unwrap();
        assert!(!due(&empty, u64::MAX / 2, 0, || Some(0)) && empty.ids.is_empty());
        let saved: Schedule = serde_json::from_str(r#"{"mode":"low","freeGb":20,"ids":["temp","logs"],"exclude":["C:\\Keep"]}"#).unwrap();
        assert_eq!((saved.mode.as_str(), saved.free_gb, saved.ids.len(), saved.exclude.len()), ("low", 20, 2, 1));
    }
}
