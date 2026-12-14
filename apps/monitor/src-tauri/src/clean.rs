//! Freeing memory and disk space, on demand or when memory runs high.

use crate::ffi::*;
use crate::system::{elevated, enable_privilege};
use serde::{Deserialize, Serialize};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
use tauri::{AppHandle, Emitter, State};

const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const PROCESS_SET_QUOTA: u32 = 0x0100;
const SYSTEM_MEMORY_LIST_INFORMATION: i32 = 80;
const FLUSH_MODIFIED_LIST: i32 = 3;
const PURGE_STANDBY_LIST: i32 = 4;
const PURGE_LOW_PRIORITY_STANDBY_LIST: i32 = 5;

/// What one clean should free.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Plan {
    /// Trim memory apps are holding but not using.
    apps: bool,
    /// Trim only these processes. Otherwise every process not in `exclude`.
    pids: Option<Vec<u32>>,
    /// Process names to leave alone, such as a game.
    exclude: Vec<String>,
    file_cache: bool,
    modified: bool,
    standby: bool,
    standby_low: bool,
}

#[derive(Serialize, Clone)]
pub struct Step {
    id: &'static str,
    ok: bool,
    note: String,
}

#[derive(Serialize, Clone)]
pub struct Cleaned {
    /// How much more memory is available afterwards, in bytes.
    pub freed: u64,
    trimmed: u32,
    steps: Vec<Step>,
}

fn available_memory() -> u64 {
    let mut sys = System::new();
    sys.refresh_memory();
    sys.available_memory()
}

/// Whether a process is one the user said to leave alone.
fn spared(exclude: &[String], name: &str) -> bool {
    exclude.iter().any(|x| x.eq_ignore_ascii_case(name))
}

fn trim(plan: &Plan) -> u32 {
    let pids: Vec<u32> = match &plan.pids {
        Some(pids) => pids.clone(),
        None => {
            let mut sys = System::new();
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
            sys.processes().iter().filter(|(_, p)| !spared(&plan.exclude, &p.name().to_string_lossy())).map(|(pid, _)| pid.as_u32()).collect()
        }
    };
    let mut trimmed = 0;
    for pid in pids.into_iter().filter(|p| *p > 4) {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, 0, pid);
            if handle.is_null() {
                continue;
            }
            if K32EmptyWorkingSet(handle) != 0 {
                trimmed += 1;
            }
            CloseHandle(handle);
        }
    }
    trimmed
}

fn memory_list(mut command: i32) -> Result<(), String> {
    enable_privilege("SeProfileSingleProcessPrivilege");
    let status = unsafe { NtSetSystemInformation(SYSTEM_MEMORY_LIST_INFORMATION, &mut command as *mut i32 as _, 4) };
    if status >= 0 {
        Ok(())
    } else {
        Err(format!("Windows refused (0x{:08X})", status as u32))
    }
}

fn file_cache() -> Result<(), String> {
    enable_privilege("SeIncreaseQuotaPrivilege");
    if unsafe { SetSystemFileCacheSize(usize::MAX, usize::MAX, 0) } != 0 {
        Ok(())
    } else {
        Err(last_error())
    }
}

/// Reads how much memory sits on the standby list, from Windows' performance counters.
pub struct Standby {
    query: HANDLE,
    counters: Vec<HANDLE>,
}

impl Standby {
    pub fn open() -> Self {
        let mut query = null_mut();
        let mut counters = Vec::new();
        if unsafe { PdhOpenQueryW(null(), 0, &mut query) } == 0 {
            for part in ["Reserve", "Normal Priority", "Core"] {
                let path = wide(&format!(r"\Memory\Standby Cache {part} Bytes"));
                let mut counter = null_mut();
                if unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) } == 0 {
                    counters.push(counter);
                }
            }
        }
        Self { query, counters }
    }

    /// Zero when Windows won't give the counters.
    pub fn bytes(&self) -> u64 {
        const PDH_FMT_LARGE: u32 = 0x400;
        if self.counters.is_empty() || unsafe { PdhCollectQueryData(self.query) } != 0 {
            return 0;
        }
        let mut total = 0u64;
        for counter in &self.counters {
            let mut value = PDH_FMT_COUNTERVALUE::default();
            if unsafe { PdhGetFormattedCounterValue(*counter, PDH_FMT_LARGE, null_mut(), &mut value) } == 0 {
                total += value.large.max(0) as u64;
            }
        }
        total
    }
}

pub fn run(plan: &Plan) -> Cleaned {
    let before = available_memory();
    let admin = elevated();
    if admin {
        enable_privilege("SeDebugPrivilege");
    }
    let mut steps = Vec::new();
    let mut trimmed = 0;
    if plan.apps {
        trimmed = trim(plan);
        steps.push(Step { id: "apps", ok: trimmed > 0, note: format!("{trimmed} processes trimmed") });
    }
    // Standby goes last so pages the earlier steps pushed there are freed too.
    type SystemStep<'a> = (&'static str, bool, &'a dyn Fn() -> Result<(), String>);
    let system_steps: [SystemStep; 4] = [
        ("fileCache", plan.file_cache, &file_cache),
        ("modified", plan.modified, &|| memory_list(FLUSH_MODIFIED_LIST)),
        ("standbyLow", plan.standby_low && !plan.standby, &|| memory_list(PURGE_LOW_PRIORITY_STANDBY_LIST)),
        ("standby", plan.standby, &|| memory_list(PURGE_STANDBY_LIST)),
    ];
    for (id, wanted, step) in system_steps {
        if !wanted {
            continue;
        }
        let result = if admin { step() } else { Err("needs administrator rights".into()) };
        steps.push(Step { id, ok: result.is_ok(), note: result.err().unwrap_or_default() });
    }
    // Trimmed pages take a moment to show up as available.
    std::thread::sleep(Duration::from_millis(350));
    Cleaned { freed: available_memory().saturating_sub(before), trimmed, steps }
}

#[tauri::command(async)]
pub fn free_memory(plan: Plan) -> Cleaned {
    run(&plan)
}

// ---- Automatic cleaning ------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Auto {
    enabled: bool,
    /// Clean once memory in use reaches this percentage.
    threshold: f64,
    /// Wait at least this long between cleans.
    cooldown_minutes: u64,
    plan: Plan,
}

pub type AutoState = Arc<Mutex<Auto>>;

#[tauri::command]
pub fn set_auto_clean(app: AppHandle, state: State<AutoState>, auto: Auto) {
    crate::store::save(&app, "auto-clean", &auto);
    *state.lock().unwrap() = auto;
}

pub fn watcher(app: AppHandle, state: AutoState) {
    let mut sys = System::new();
    let mut last: Option<Instant> = None;
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let auto = state.lock().unwrap().clone();
        if !auto.enabled {
            continue;
        }
        sys.refresh_memory();
        let used = sys.used_memory() as f64 / sys.total_memory().max(1) as f64 * 100.0;
        let cooldown = Duration::from_secs(auto.cooldown_minutes.max(1) * 60);
        if used < auto.threshold || last.is_some_and(|t| t.elapsed() < cooldown) {
            continue;
        }
        let result = run(&auto.plan);
        last = Some(Instant::now());
        let _ = app.emit("autoclean", &result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processes_to_leave_alone_are_matched_by_whole_name_in_any_case() {
        let exclude = vec!["GTA5.exe".to_string(), "obs64.exe".to_string()];
        assert!(spared(&exclude, "gta5.exe") && spared(&exclude, "GTA5.EXE") && spared(&exclude, "obs64.exe"));
        for other in ["gta5", "gta5.exe.bak", "notgta5.exe", "obs32.exe", ""] {
            assert!(!spared(&exclude, other), "{other}");
        }
        assert!(!spared(&[], "gta5.exe"));
    }

    #[test]
    fn a_plan_with_nothing_set_frees_nothing() {
        let plan: Plan = serde_json::from_str("{}").unwrap();
        assert!(!plan.apps && !plan.file_cache && !plan.modified && !plan.standby && !plan.standby_low);
        assert!(plan.pids.is_none() && plan.exclude.is_empty());
        // Settings that were never saved leave automatic cleaning off.
        let auto: Auto = serde_json::from_str("{}").unwrap();
        assert!(!auto.enabled && !auto.plan.apps && !auto.plan.standby);
    }

    #[test]
    fn a_plan_is_read_in_the_names_the_interface_sends() {
        let auto: Auto = serde_json::from_str(
            r#"{"enabled":true,"threshold":85.5,"cooldownMinutes":10,
                "plan":{"apps":true,"pids":[1234],"exclude":["game.exe"],"fileCache":true,"modified":true,"standby":false,"standbyLow":true}}"#,
        )
        .unwrap();
        assert!(auto.enabled && auto.threshold == 85.5 && auto.cooldown_minutes == 10);
        let plan = auto.plan;
        assert!(plan.apps && plan.file_cache && plan.modified && plan.standby_low && !plan.standby);
        assert_eq!((plan.pids, plan.exclude), (Some(vec![1234]), vec!["game.exe".to_string()]));
        // The list of processes to spare survives being saved and loaded.
        let saved = serde_json::to_string(&Plan { exclude: vec!["game.exe".into()], standby_low: true, ..Default::default() }).unwrap();
        assert!(saved.contains(r#""standbyLow":true"#) && saved.contains(r#""exclude":["game.exe"]"#), "{saved}");
    }
}
