//! A small log file in the app's log folder.
//!
//! In the tray there is no window to show an error in, so anything that fails on its own
//! (a scheduled clean, saving a setting, a rule) is written here instead of being dropped.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// The log starts over once it passes this size; the previous one is kept beside it.
const MAX_BYTES: u64 = 512 * 1024;
const NAME: &str = "shiftesc.log";
const OLD_NAME: &str = "shiftesc.old.log";

static LOG: OnceLock<Mutex<Option<File>>> = OnceLock::new();

/// Opens the log in `dir`. Until this is called, and if it fails, messages are dropped.
pub fn init(dir: &Path) {
    let file = open(dir);
    let _ = LOG.set(Mutex::new(file));
    std::panic::set_hook(Box::new(|info| {
        write("panic", &info.to_string());
    }));
}

fn open(dir: &Path) -> Option<File> {
    std::fs::create_dir_all(dir).ok()?;
    let path = dir.join(NAME);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, dir.join(OLD_NAME));
    }
    OpenOptions::new().create(true).append(true).open(path).ok()
}

/// Seconds since 1970 as `YYYY-MM-DD HH:MM:SS` in UTC, without pulling in a date library.
fn stamp(secs: u64) -> String {
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Civil-from-days, Howard Hinnant's algorithm.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

pub fn write(level: &str, message: &str) {
    let Some(lock) = LOG.get() else { return };
    // A panic while the lock is held must not stop the panic itself from being logged.
    let mut guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(file) = guard.as_mut() {
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(file, "{} {level:5} {message}", stamp(secs));
    }
}

macro_rules! log_info {
    ($($arg:tt)*) => { $crate::log::write("info", &format!($($arg)*)) };
}
macro_rules! log_warn {
    ($($arg:tt)*) => { $crate::log::write("warn", &format!($($arg)*)) };
}
pub(crate) use {log_info, log_warn};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_are_calendar_dates() {
        assert_eq!(stamp(0), "1970-01-01 00:00:00Z");
        assert_eq!(stamp(951_782_400), "2000-02-29 00:00:00Z");
        assert_eq!(stamp(1_797_267_845), "2026-12-14 17:04:05Z");
    }

    #[test]
    fn a_full_log_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("shiftesc-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(NAME), vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        let file = open(&dir);
        assert!(file.is_some());
        assert_eq!(std::fs::metadata(dir.join(OLD_NAME)).unwrap().len(), MAX_BYTES + 1);
        assert_eq!(std::fs::metadata(dir.join(NAME)).unwrap().len(), 0);
        drop(file);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
