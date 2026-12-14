//! Things Monitor does on its own: alerts, priority rules and game mode.

use crate::clean::{self, Plan};
use crate::ffi::GUID;
use crate::store;
use crate::system::{raise_power_plan, restore_power_plan, set_efficiency_of, set_priority_of, suspend_pid};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

/// The same alert stays quiet this long after it fires.
const ALERT_QUIET: Duration = Duration::from_secs(300);

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Limit {
    on: bool,
    /// Percent, or degrees for temperature.
    over: f32,
    /// How long it has to stay over before the alert fires.
    secs: u64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    cpu: Limit,
    mem: Limit,
    /// Any single app's share of the processor.
    app: Limit,
    gpu_temp: Limit,
    /// Process name (lower case) to the priority it should always run at.
    priorities: HashMap<String, String>,
    /// Apps to suspend during game mode, lower case.
    suspend: Vec<String>,
    /// Games that start game mode by running, lower case.
    games: Vec<String>,
    auto_game: bool,
    clean_on_game: bool,
    /// Switch Windows to its High performance power plan while game mode is on.
    power_on_game: bool,
    /// Apps kept in efficiency mode whenever they run, lower case.
    efficient: Vec<String>,
    plan: Plan,
}

#[derive(Serialize, Clone, Default)]
pub struct GameState {
    pub active: bool,
    /// The game that started it, when it started by itself.
    game: String,
    suspended: usize,
}

/// One process as the rules see it.
pub struct Seen<'a> {
    pub pid: u32,
    pub name: &'a str,
    pub cpu: f32,
}

#[derive(Default)]
pub struct Engine {
    config: Config,
    /// When each alert's reading first went over its limit.
    over_since: HashMap<String, Instant>,
    last_alert: HashMap<String, Instant>,
    /// Processes a priority rule has already been applied to.
    prioritized: HashSet<u32>,
    game_on: bool,
    game_auto: bool,
    game_name: String,
    suspended: Vec<u32>,
    /// Processes an efficiency rule has been applied to.
    throttled: HashSet<u32>,
    /// The power plan to go back to when game mode ends.
    power_before: Option<GUID>,
}

pub type EngineState = Mutex<Engine>;

impl Engine {
    pub fn load(app: &AppHandle) -> Self {
        Self { config: store::load(app, "automation"), ..Default::default() }
    }

    /// The memory clean the user has ticked.
    pub fn plan(&self) -> Plan {
        self.config.plan.clone()
    }

    fn game_state(&self) -> GameState {
        GameState { active: self.game_on, game: self.game_name.clone(), suspended: self.suspended.len() }
    }

    fn start_game(&mut self, app: &AppHandle, procs: &[Seen], game: Option<&str>) {
        if self.game_on {
            return;
        }
        let me = std::process::id();
        self.suspended = procs
            .iter()
            .filter(|p| p.pid != me && self.config.suspend.iter().any(|n| n.eq_ignore_ascii_case(p.name)))
            .filter(|p| suspend_pid(p.pid, true))
            .map(|p| p.pid)
            .collect();
        self.game_on = true;
        self.game_auto = game.is_some();
        self.game_name = game.unwrap_or_default().to_string();
        if self.config.power_on_game {
            self.power_before = raise_power_plan();
        }
        if self.config.clean_on_game {
            let plan = self.config.plan.clone();
            std::thread::spawn(move || clean::run(&plan));
        }
        let _ = app.emit("game-mode", self.game_state());
    }

    pub fn stop_game(&mut self, app: Option<&AppHandle>) {
        for pid in self.suspended.drain(..) {
            suspend_pid(pid, false);
        }
        if let Some(plan) = self.power_before.take() {
            restore_power_plan(&plan);
        }
        if !self.game_on {
            return;
        }
        self.game_on = false;
        self.game_name.clear();
        if let Some(app) = app {
            let _ = app.emit("game-mode", self.game_state());
        }
    }

    fn check(&mut self, app: &AppHandle, key: &str, limit: &Limit, value: f32, title: &str, body: String) {
        if !limit.on || value < limit.over {
            self.over_since.remove(key);
            return;
        }
        let since = *self.over_since.entry(key.to_string()).or_insert_with(Instant::now);
        let quiet = self.last_alert.get(key).is_some_and(|t| t.elapsed() < ALERT_QUIET);
        if since.elapsed() < Duration::from_secs(limit.secs) || quiet {
            return;
        }
        self.last_alert.insert(key.to_string(), Instant::now());
        let _ = app.notification().builder().title(title).body(&body).show();
        let _ = app.emit("alert", format!("{title}. {body}"));
    }

    /// Runs every rule against one sample.
    pub fn tick(&mut self, app: &AppHandle, cpu: f32, mem: f32, gpu_temp: Option<f32>, procs: &[Seen]) {
        let config = self.config.clone();
        self.check(app, "cpu", &config.cpu, cpu, "Processor is running high", format!("It has been over {:.0}% for {} seconds.", config.cpu.over, config.cpu.secs));
        self.check(app, "mem", &config.mem, mem, "Memory is running high", format!("{mem:.0}% is in use."));
        if let Some(temp) = gpu_temp {
            self.check(app, "gpu", &config.gpu_temp, temp, "Graphics card is hot", format!("It is at {temp:.0} °C."));
        }
        if config.app.on {
            let mut by_name: HashMap<&str, f32> = HashMap::new();
            for p in procs {
                *by_name.entry(p.name).or_default() += p.cpu;
            }
            let keys: Vec<String> = self.over_since.keys().filter(|k| k.starts_with("app:")).cloned().collect();
            for key in keys {
                if by_name.get(&key[4..]).is_none_or(|cpu| *cpu < config.app.over) {
                    self.over_since.remove(&key);
                }
            }
            for (name, used) in by_name.into_iter().filter(|(_, used)| *used >= config.app.over) {
                let shown = name.strip_suffix(".exe").unwrap_or(name);
                self.check(app, &format!("app:{name}"), &config.app, used, &format!("{shown} is using a lot of processor"), format!("{used:.0}% for over {} seconds.", config.app.secs));
            }
        }

        if !config.priorities.is_empty() {
            for p in procs {
                if let Some(level) = config.priorities.get(&p.name.to_lowercase()) {
                    if self.prioritized.insert(p.pid) {
                        let _ = set_priority_of(p.pid, level);
                    }
                }
            }
            self.prioritized.retain(|pid| procs.iter().any(|p| p.pid == *pid));
        }

        if !config.efficient.is_empty() {
            for p in procs {
                if config.efficient.iter().any(|n| n.eq_ignore_ascii_case(p.name)) && self.throttled.insert(p.pid) {
                    let _ = set_efficiency_of(p.pid, true);
                }
            }
            self.throttled.retain(|pid| procs.iter().any(|p| p.pid == *pid));
        }

        if config.auto_game {
            let running = procs.iter().find(|p| config.games.iter().any(|g| g.eq_ignore_ascii_case(p.name))).map(|p| p.name);
            match running {
                Some(game) if !self.game_on => self.start_game(app, procs, Some(game)),
                None if self.game_on && self.game_auto => self.stop_game(Some(app)),
                _ => {}
            }
        }
    }
}

#[tauri::command]
pub fn set_automation(app: AppHandle, state: State<EngineState>, config: Config) {
    store::save(&app, "automation", &config);
    let mut engine = state.lock().unwrap();
    // Apps taken off the efficiency list go back to full speed; the rest are picked up again.
    if engine.config.efficient != config.efficient {
        for pid in std::mem::take(&mut engine.throttled) {
            let _ = set_efficiency_of(pid, false);
        }
    }
    // A changed rule should apply to processes that are already running.
    if engine.config.priorities != config.priorities {
        engine.prioritized.clear();
    }
    engine.config = config;
}

#[tauri::command]
pub fn game_state(state: State<EngineState>) -> GameState {
    state.lock().unwrap().game_state()
}

/// Turns game mode on or off by hand and returns how it stands.
pub fn switch_game(app: &AppHandle, on: bool) -> GameState {
    let state = app.state::<EngineState>();
    let mut engine = state.lock().unwrap();
    if on {
        let mut sys = sysinfo::System::new();
        sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, sysinfo::ProcessRefreshKind::nothing());
        let names: Vec<(u32, String)> = sys.processes().iter().map(|(pid, p)| (pid.as_u32(), p.name().to_string_lossy().into_owned())).collect();
        let procs: Vec<Seen> = names.iter().map(|(pid, name)| Seen { pid: *pid, name, cpu: 0.0 }).collect();
        engine.start_game(app, &procs, None);
    } else {
        engine.stop_game(Some(app));
    }
    engine.game_state()
}

/// For the tray menu, which only has one entry for both directions.
pub fn toggle_game(app: &AppHandle) -> GameState {
    let on = app.state::<EngineState>().lock().unwrap().game_on;
    switch_game(app, !on)
}

#[tauri::command(async)]
pub fn set_game_mode(app: AppHandle, on: bool) -> GameState {
    switch_game(&app, on)
}
