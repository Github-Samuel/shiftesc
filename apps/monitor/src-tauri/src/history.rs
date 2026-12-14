//! The last 24 hours of readings, one point every 15 seconds, kept across restarts.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::State;

const BUCKET_SECS: u64 = 15;
const KEEP_SECS: u64 = 24 * 3600;
/// The most points a graph is sent, however long the range.
const MAX_POINTS: usize = 480;

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Point {
    /// Seconds since 1970.
    pub t: u64,
    pub cpu: f32,
    pub mem: f32,
    pub gpu: f32,
    pub down: u64,
    pub up: u64,
    /// The app using the most processor, and how much.
    pub top: String,
    pub top_cpu: f32,
    /// The app holding the most memory, in bytes, and the one using the disk most, in bytes a second.
    pub mem_top: String,
    pub mem_top_bytes: u64,
    pub disk_top: String,
    pub disk_top_rate: u64,
}

#[derive(Default)]
pub struct History {
    points: Vec<Point>,
    /// Readings since the last point: their sum and how many.
    sum: Point,
    count: u32,
    file: Option<PathBuf>,
    last_save: u64,
}

pub type HistoryState = Mutex<History>;

impl History {
    pub fn load(file: PathBuf, now: u64) -> Self {
        let points: Vec<Point> = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            points: points.into_iter().filter(|p| p.t + KEEP_SECS > now).collect(),
            file: Some(file),
            last_save: now,
            ..Default::default()
        }
    }

    pub fn add(&mut self, reading: Point) {
        let now = reading.t;
        if self.count == 0 {
            self.sum.t = now;
        }
        self.sum.cpu += reading.cpu;
        self.sum.mem += reading.mem;
        self.sum.gpu += reading.gpu;
        self.sum.down += reading.down;
        self.sum.up += reading.up;
        if reading.top_cpu >= self.sum.top_cpu {
            self.sum.top_cpu = reading.top_cpu;
            self.sum.top = reading.top;
        }
        if reading.mem_top_bytes >= self.sum.mem_top_bytes {
            self.sum.mem_top_bytes = reading.mem_top_bytes;
            self.sum.mem_top = reading.mem_top;
        }
        if reading.disk_top_rate >= self.sum.disk_top_rate {
            self.sum.disk_top_rate = reading.disk_top_rate;
            self.sum.disk_top = reading.disk_top;
        }
        self.count += 1;
        if now < self.sum.t + BUCKET_SECS {
            return;
        }
        let n = self.count as f32;
        self.points.push(Point {
            t: now,
            cpu: self.sum.cpu / n,
            mem: self.sum.mem / n,
            gpu: self.sum.gpu / n,
            down: self.sum.down / self.count as u64,
            up: self.sum.up / self.count as u64,
            top: std::mem::take(&mut self.sum.top),
            top_cpu: self.sum.top_cpu,
            mem_top: std::mem::take(&mut self.sum.mem_top),
            mem_top_bytes: self.sum.mem_top_bytes,
            disk_top: std::mem::take(&mut self.sum.disk_top),
            disk_top_rate: self.sum.disk_top_rate,
        });
        self.sum = Point::default();
        self.count = 0;
        let stale = self.points.iter().take_while(|p| p.t + KEEP_SECS <= now).count();
        self.points.drain(..stale);
        if now >= self.last_save + 300 {
            self.save();
            self.last_save = now;
        }
    }

    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_vec(&self.points) {
            let _ = std::fs::write(file, json);
        }
    }
}

/// The last `seconds` of history, thinned to at most `MAX_POINTS` by averaging neighbours.
#[tauri::command]
pub fn history(state: State<HistoryState>, seconds: u64) -> Vec<Point> {
    let history = state.lock().unwrap();
    let Some(newest) = history.points.last().map(|p| p.t) else { return Vec::new() };
    let recent: Vec<&Point> = history.points.iter().filter(|p| p.t + seconds > newest).collect();
    let step = recent.len().div_ceil(MAX_POINTS).max(1);
    recent
        .chunks(step)
        .map(|chunk| {
            let n = chunk.len() as f32;
            let busiest = chunk.iter().max_by(|a, b| a.top_cpu.total_cmp(&b.top_cpu)).unwrap();
            Point {
                t: chunk[chunk.len() - 1].t,
                cpu: chunk.iter().map(|p| p.cpu).sum::<f32>() / n,
                mem: chunk.iter().map(|p| p.mem).sum::<f32>() / n,
                gpu: chunk.iter().map(|p| p.gpu).sum::<f32>() / n,
                down: chunk.iter().map(|p| p.down).sum::<u64>() / chunk.len() as u64,
                up: chunk.iter().map(|p| p.up).sum::<u64>() / chunk.len() as u64,
                top: busiest.top.clone(),
                top_cpu: busiest.top_cpu,
                ..Default::default()
            }
        })
        .collect()
}

/// One app's standing in the history: how long it was the heaviest, and its highest reading.
#[derive(Serialize)]
pub struct Hog {
    name: String,
    secs: u64,
    peak: f64,
}

#[derive(Serialize)]
pub struct Hogs {
    cpu: Vec<Hog>,
    mem: Vec<Hog>,
    disk: Vec<Hog>,
    /// How many seconds of history this covers.
    covered: u64,
}

fn rank<'a>(points: impl Iterator<Item = (&'a str, f64)>) -> Vec<Hog> {
    let mut by_name: std::collections::HashMap<&str, (u64, f64)> = std::collections::HashMap::new();
    for (name, value) in points.filter(|(name, value)| !name.is_empty() && *value > 0.0) {
        let entry = by_name.entry(name).or_default();
        entry.0 += BUCKET_SECS;
        entry.1 = entry.1.max(value);
    }
    let mut all: Vec<Hog> = by_name.into_iter().map(|(name, (secs, peak))| Hog { name: name.to_string(), secs, peak }).collect();
    all.sort_by(|a, b| b.secs.cmp(&a.secs).then(b.peak.total_cmp(&a.peak)));
    all.truncate(6);
    all
}

/// Which apps were most often the heaviest over the last `seconds`.
#[tauri::command]
pub fn hogs(state: State<HistoryState>, seconds: u64) -> Hogs {
    let history = state.lock().unwrap();
    let newest = history.points.last().map(|p| p.t).unwrap_or(0);
    let recent: Vec<&Point> = history.points.iter().filter(|p| p.t + seconds > newest).collect();
    Hogs {
        cpu: rank(recent.iter().map(|p| (p.top.as_str(), p.top_cpu as f64))),
        mem: rank(recent.iter().map(|p| (p.mem_top.as_str(), p.mem_top_bytes as f64))),
        disk: rank(recent.iter().map(|p| (p.disk_top.as_str(), p.disk_top_rate as f64))),
        covered: recent.len() as u64 * BUCKET_SECS,
    }
}
