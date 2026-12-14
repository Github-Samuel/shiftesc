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
        let points: Vec<Point> = std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        Self {
            // A damaged file can hold any number as a time: adding to it must not overflow.
            points: points.into_iter().filter(|p| p.t.saturating_add(KEEP_SECS) > now).collect(),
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
        // Every point is checked: one dated ahead (the clock was wrong for a while) would
        // otherwise shield all the points after it from ever being dropped.
        self.points.retain(|p| p.t.saturating_add(KEEP_SECS) > now);
        if now >= self.last_save + 300 {
            self.save();
            self.last_save = now;
        }
    }

    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        let result = serde_json::to_vec(&self.points).map_err(std::io::Error::other).and_then(|json| crate::store::write_atomic(file, &json));
        if let Err(e) = result {
            crate::log::log_warn!("could not save the history: {e}");
        }
    }
}

/// The last `seconds` of history, thinned to at most `MAX_POINTS` by averaging neighbours.
#[tauri::command]
pub fn history(state: State<HistoryState>, seconds: u64) -> Vec<Point> {
    thinned(&state.lock().unwrap().points, seconds)
}

fn thinned(points: &[Point], seconds: u64) -> Vec<Point> {
    let Some(newest) = points.last().map(|p| p.t) else { return Vec::new() };
    let recent: Vec<&Point> = points.iter().filter(|p| p.t.saturating_add(seconds) > newest).collect();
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
    heaviest(&state.lock().unwrap().points, seconds)
}

fn heaviest(points: &[Point], seconds: u64) -> Hogs {
    let newest = points.last().map(|p| p.t).unwrap_or(0);
    let recent: Vec<&Point> = points.iter().filter(|p| p.t.saturating_add(seconds) > newest).collect();
    Hogs {
        cpu: rank(recent.iter().map(|p| (p.top.as_str(), p.top_cpu as f64))),
        mem: rank(recent.iter().map(|p| (p.mem_top.as_str(), p.mem_top_bytes as f64))),
        disk: rank(recent.iter().map(|p| (p.disk_top.as_str(), p.disk_top_rate as f64))),
        covered: recent.len() as u64 * BUCKET_SECS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 3600;

    /// One point every 15 seconds, the last of them at `newest`.
    fn points(count: u64, newest: u64) -> Vec<Point> {
        (0..count).map(|i| Point { t: newest - (count - 1 - i) * BUCKET_SECS, cpu: i as f32, ..Default::default() }).collect()
    }

    /// A folder of one test's own.
    fn folder(test: &str) -> PathBuf {
        std::env::temp_dir().join(format!("helm-history-test-{test}-{}", std::process::id()))
    }

    fn written(file: PathBuf, contents: &str) -> PathBuf {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, contents).unwrap();
        file
    }

    #[test]
    fn a_full_day_is_thinned_to_what_a_graph_can_show() {
        let day = points(DAY / BUCKET_SECS, 1_000_000);
        assert_eq!(day.len(), 5760);
        let shown = thinned(&day, DAY);
        assert_eq!(shown.len(), MAX_POINTS);
        // Twelve neighbours become one point, at the time of the last of them.
        assert_eq!((shown[0].t, shown[0].cpu), (day[11].t, 5.5));
        assert_eq!(shown[MAX_POINTS - 1].t, 1_000_000);
        // One point too many is enough to halve them, and never leaves more than the most.
        assert_eq!(thinned(&points(481, 1_000_000), DAY).len(), 241);
        assert_eq!(thinned(&points(480, 1_000_000), DAY).len(), 480);
        for count in [1, 479, 959, 961, 4801, 5759] {
            let shown = thinned(&points(count, 1_000_000), DAY);
            assert!(!shown.is_empty() && shown.len() <= MAX_POINTS, "{count} points became {}", shown.len());
            assert_eq!(shown.last().unwrap().t, 1_000_000);
        }
    }

    #[test]
    fn only_the_range_asked_for_is_shown() {
        let day = points(5760, 1_000_000);
        let minute = thinned(&day, 60);
        assert_eq!(minute.iter().map(|p| p.t).collect::<Vec<_>>(), [999_955, 999_970, 999_985, 1_000_000]);
        assert_eq!(thinned(&day, 3600).len(), 240);
        assert!(thinned(&day, 0).is_empty());
        // "Everything", asked for as the largest number there is.
        assert_eq!(thinned(&day, u64::MAX).len(), MAX_POINTS);
        assert!(thinned(&[], 3600).is_empty());
    }

    #[test]
    fn thinning_averages_the_readings_and_names_the_busiest_app() {
        let mut all = points(960, 1_000_000);
        for (i, point) in all.iter_mut().enumerate() {
            (point.cpu, point.mem, point.gpu) = if i % 2 == 0 { (0.0, 20.0, 0.0) } else { (100.0, 40.0, 50.0) };
            (point.down, point.up) = (i as u64 % 2 * 1000, 7);
            (point.top, point.top_cpu) = if i % 2 == 0 { ("quiet.exe".into(), 1.0) } else { ("busy.exe".into(), 90.0) };
        }
        let shown = thinned(&all, DAY);
        assert_eq!(shown.len(), 480);
        for point in &shown {
            assert_eq!((point.cpu, point.mem, point.gpu, point.down, point.up), (50.0, 30.0, 25.0, 500, 7));
            assert_eq!((point.top.as_str(), point.top_cpu), ("busy.exe", 90.0));
        }
    }

    #[test]
    fn readings_become_one_averaged_point_every_fifteen_seconds() {
        let mut history = History::default();
        for second in 0..=15u64 {
            history.add(Point {
                t: 1000 + second,
                cpu: if second < 8 { 10.0 } else { 30.0 },
                mem: 50.0,
                down: 160,
                top: format!("app{second}.exe"),
                top_cpu: if second == 4 { 99.0 } else { 5.0 },
                mem_top: "big.exe".into(),
                mem_top_bytes: second,
                ..Default::default()
            });
            assert_eq!(history.points.len(), usize::from(second == 15));
        }
        let point = &history.points[0];
        assert_eq!((point.t, point.cpu, point.mem, point.down), (1015, 20.0, 50.0, 160));
        // The app that peaked highest within the point is the one remembered.
        assert_eq!((point.top.as_str(), point.top_cpu), ("app4.exe", 99.0));
        assert_eq!(point.mem_top_bytes, 15);
        // The next point starts from nothing.
        history.add(Point { t: 1016, cpu: 80.0, ..Default::default() });
        history.add(Point { t: 1031, cpu: 90.0, ..Default::default() });
        assert_eq!((history.points.len(), history.points[1].cpu, history.points[1].top.as_str()), (2, 85.0, ""));
    }

    /// Adds the two readings it takes to make one point at `now`.
    fn add_point(history: &mut History, now: u64) {
        history.add(Point { t: now - BUCKET_SECS, ..Default::default() });
        history.add(Point { t: now, ..Default::default() });
    }

    #[test]
    fn points_older_than_a_day_are_dropped() {
        let now = 2_000_000;
        let mut history = History { points: points(5760, now - BUCKET_SECS), ..Default::default() };
        history.points.insert(0, Point { t: now - 3 * DAY, ..Default::default() });
        add_point(&mut history, now);
        // The newest replaced the oldest of the day, and the one from days ago went with it.
        assert_eq!(history.points.len(), 5760);
        assert_eq!((history.points[0].t, history.points[5759].t), (now - DAY + BUCKET_SECS, now));
        assert!(history.points.iter().all(|p| p.t + KEEP_SECS > now));
    }

    #[test]
    fn a_point_dated_ahead_does_not_keep_old_points_forever() {
        let now = 2_000_000;
        // The clock ran a year ahead for a moment, then was put right.
        let mut history = History {
            points: vec![
                Point { t: now + 365 * DAY, ..Default::default() },
                Point { t: now - 2 * DAY, ..Default::default() },
                Point { t: now - 60, ..Default::default() },
            ],
            ..Default::default()
        };
        add_point(&mut history, now);
        assert!(history.points.iter().all(|p| p.t != now - 2 * DAY), "a two-day-old point is still kept");
        assert_eq!(history.points.last().unwrap().t, now);
    }

    #[test]
    fn a_damaged_history_file_loads_as_no_history() {
        let now = 2_000_000;
        for (name, contents) in [
            ("garbage.json", "\u{0}\u{1}not json at all"),
            ("empty.json", ""),
            ("cut-short.json", r#"[{"t":1999990,"cpu":5.0},{"t":19999"#),
            ("not-a-list.json", r#"{"t":1999990}"#),
            ("wrong-types.json", r#"[{"t":"yesterday","cpu":"high"}]"#),
            ("negative.json", r#"[{"t":-5}]"#),
        ] {
            let history = History::load(written(folder("damaged").join(name), contents), now);
            assert!(history.points.is_empty(), "{name}");
            // Still the file to save to, with the next save five minutes off.
            assert!(history.file.is_some() && history.last_save == now);
        }
        assert!(History::load(folder("damaged").join("never-written.json"), now).points.is_empty());
        let _ = std::fs::remove_dir_all(folder("damaged"));
    }

    #[test]
    fn loading_keeps_the_last_day_and_fills_in_what_a_point_lacks() {
        let now = 2_000_000;
        let saved = format!(
            r#"[{{"t":{},"cpu":1.0}},{{"t":{},"cpu":2.0}},{{"t":{},"cpu":3.5,"top":"game.exe","from_a_newer_version":true}},{{"t":18446744073709551615}}]"#,
            now - DAY,
            now - DAY + 1,
            now - 30
        );
        let history = History::load(written(folder("kept").join("kept.json"), &saved), now);
        // Exactly a day old is too old. A time no clock could show is kept rather than crashing on.
        assert_eq!(history.points.iter().map(|p| p.t).collect::<Vec<_>>(), [now - DAY + 1, now - 30, u64::MAX]);
        assert_eq!((history.points[1].cpu, history.points[1].top.as_str(), history.points[1].mem, history.points[1].down), (3.5, "game.exe", 0.0, 0));
        let _ = std::fs::remove_dir_all(folder("kept"));
    }

    #[test]
    fn history_is_saved_every_five_minutes_and_read_back() {
        let now = 2_000_000;
        // The folder isn't there yet either: saving makes it.
        let path = folder("saved").join(r"data\history.json");
        let _ = std::fs::remove_dir_all(folder("saved"));
        let mut history = History::load(path.clone(), now);
        add_point(&mut history, now + 299);
        assert!(!path.exists(), "saved before five minutes had passed");
        history.add(Point { t: now + 300, cpu: 40.0, top: "game.exe".into(), top_cpu: 40.0, ..Default::default() });
        history.add(Point { t: now + 315, cpu: 60.0, ..Default::default() });
        let back = History::load(path.clone(), now + 400);
        assert_eq!(back.points.len(), 2);
        assert_eq!((back.points[1].t, back.points[1].cpu, back.points[1].top.as_str()), (now + 315, 50.0, "game.exe"));
        // A day later none of it is worth loading.
        assert!(History::load(path.clone(), now + 400 + DAY).points.is_empty());
        // Without a file there is nothing to save to, and that is fine.
        History::default().save();
        let _ = std::fs::remove_dir_all(folder("saved"));
    }

    #[test]
    fn the_heaviest_apps_are_ranked_by_how_long_they_led() {
        let named = |i: u64, top: &str, top_cpu: f32| Point {
            t: 1_000_000 + i * BUCKET_SECS,
            top: top.into(),
            top_cpu,
            mem_top: "chrome.exe".into(),
            mem_top_bytes: 1 << 30,
            ..Default::default()
        };
        let all = vec![
            named(0, "old.exe", 99.0),
            named(1, "game.exe", 50.0),
            named(2, "game.exe", 80.0),
            named(3, "build.exe", 95.0),
            named(4, "", 10.0),
            named(5, "idle.exe", 0.0),
        ];
        // The last five points: old.exe led before that.
        let hogs = heaviest(&all, 5 * BUCKET_SECS);
        assert_eq!(hogs.covered, 75);
        let cpu: Vec<(&str, u64, f64)> = hogs.cpu.iter().map(|hog| (hog.name.as_str(), hog.secs, hog.peak)).collect();
        // No name, or nothing used, is nobody leading.
        assert_eq!(cpu, [("game.exe", 30, 80.0), ("build.exe", 15, 95.0)]);
        assert_eq!((hogs.mem.len(), hogs.mem[0].secs, hogs.disk.len()), (1, 75, 0));
        let nothing = heaviest(&[], 3600);
        assert!(nothing.cpu.is_empty() && nothing.covered == 0);
    }

    #[test]
    fn at_most_six_apps_are_ranked_and_ties_go_to_the_higher_peak() {
        let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let ranked = rank(names.iter().enumerate().map(|(i, name)| (*name, i as f64 + 1.0)));
        assert_eq!(ranked.iter().map(|hog| hog.name.as_str()).collect::<Vec<_>>(), ["h", "g", "f", "e", "d", "c"]);
    }
}
