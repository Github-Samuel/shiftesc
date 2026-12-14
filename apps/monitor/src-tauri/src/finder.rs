//! Finding what fills a drive: folder sizes, the largest files, and files stored twice.
//!
//! Nothing is kept between calls. Opening a folder measures that folder again, which is
//! quick the second time because Windows still has the file table in memory.

use crate::ffi::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};

/// Files smaller than this are never listed among the largest.
const LISTED_FROM: u64 = 1 << 20;
const WORKERS: usize = 8;
/// A file that is only a placeholder for something in the cloud. Reading it would download it.
const NOT_ON_DISK: u32 = 0x1000 | 0x40000 | 0x400000;

/// Shared by every search, so starting a new one (or pressing Stop) ends the one running.
#[derive(Default)]
pub struct Finder {
    run: AtomicU64,
    files: AtomicU64,
    bytes: AtomicU64,
}

pub type FinderState = Arc<Finder>;

#[derive(Serialize, Clone)]
struct Progress {
    files: u64,
    bytes: u64,
    /// "measuring", "comparing" or "done".
    step: &'static str,
}

/// Reports progress four times a second until the search that started it is over.
fn report(app: &AppHandle, finder: &FinderState, mine: u64, step: &'static str) -> impl FnOnce() {
    let done = Arc::new(AtomicU64::new(0));
    let (app, finder, flag) = (app.clone(), finder.clone(), done.clone());
    std::thread::spawn(move || {
        while flag.load(Ordering::Relaxed) == 0 && finder.run.load(Ordering::Relaxed) == mine {
            let _ = app.emit("scan-progress", Progress { files: finder.files.load(Ordering::Relaxed), bytes: finder.bytes.load(Ordering::Relaxed), step });
            std::thread::sleep(Duration::from_millis(250));
        }
    });
    move || done.store(1, Ordering::Relaxed)
}

#[derive(Default)]
struct Totals {
    bytes: u64,
    files: u64,
    /// Folders Windows wouldn't let us read.
    denied: u64,
    large: Vec<(u64, PathBuf)>,
    /// Every file at least `collect_from` bytes, for the duplicate search.
    sized: Vec<(u64, PathBuf)>,
}

impl Totals {
    fn add(&mut self, other: Totals) {
        self.bytes += other.bytes;
        self.files += other.files;
        self.denied += other.denied;
        self.large.extend(other.large);
        self.sized.extend(other.sized);
    }
}

struct Walk<'a> {
    finder: &'a Finder,
    mine: u64,
    /// Collect files of at least this size into `sized`. Zero collects nothing.
    collect_from: u64,
}

impl Walk<'_> {
    fn stopped(&self) -> bool {
        self.finder.run.load(Ordering::Relaxed) != self.mine
    }

    fn file(&self, path: PathBuf, meta: &std::fs::Metadata, totals: &mut Totals) {
        let size = meta.len();
        totals.bytes += size;
        totals.files += 1;
        if size >= LISTED_FROM {
            totals.large.push((size, path.clone()));
            if totals.large.len() > 400 {
                totals.large.sort_by(|a, b| b.0.cmp(&a.0));
                totals.large.truncate(100);
            }
        }
        if self.collect_from > 0 && size >= self.collect_from && meta.file_attributes() & NOT_ON_DISK == 0 {
            totals.sized.push((size, path));
        }
    }

    /// Counts the files directly in `dir` and returns the folders inside it.
    fn one(&self, dir: &Path, totals: &mut Totals) -> Vec<PathBuf> {
        if self.stopped() {
            return Vec::new();
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            totals.denied += 1;
            return Vec::new();
        };
        let (before_files, before_bytes) = (totals.files, totals.bytes);
        let mut inner = Vec::new();
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            // Links and junctions point at space that is counted where it really is.
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                inner.push(entry.path());
            } else if let Ok(meta) = entry.metadata() {
                self.file(entry.path(), &meta, totals);
            }
        }
        self.finder.files.fetch_add(totals.files - before_files, Ordering::Relaxed);
        self.finder.bytes.fetch_add(totals.bytes - before_bytes, Ordering::Relaxed);
        inner
    }

    /// Measures each folder in `dirs` separately. Every folder found on the way joins one
    /// shared queue, so all workers stay busy even when a single folder holds nearly everything.
    fn each(&self, dirs: Vec<PathBuf>) -> Vec<(PathBuf, Totals)> {
        let queue: Mutex<Vec<(usize, PathBuf)>> = Mutex::new(dirs.iter().cloned().enumerate().collect());
        let busy = AtomicUsize::new(0);
        let merged: Mutex<Vec<Totals>> = Mutex::new(dirs.iter().map(|_| Totals::default()).collect());
        std::thread::scope(|scope| {
            for _ in 0..WORKERS {
                scope.spawn(|| {
                    // Which of `dirs` each total belongs to.
                    let mut mine: HashMap<usize, Totals> = HashMap::new();
                    loop {
                        let next = {
                            let mut queue = queue.lock().unwrap();
                            let next = queue.pop();
                            match next {
                                Some(_) => drop(busy.fetch_add(1, Ordering::SeqCst)),
                                // Nothing waiting and nobody who could still add to it.
                                None if busy.load(Ordering::SeqCst) == 0 => break,
                                None => {}
                            }
                            next
                        };
                        let Some((top, dir)) = next else {
                            std::thread::sleep(Duration::from_millis(1));
                            continue;
                        };
                        let inner = self.one(&dir, mine.entry(top).or_default());
                        queue.lock().unwrap().extend(inner.into_iter().map(|dir| (top, dir)));
                        busy.fetch_sub(1, Ordering::SeqCst);
                    }
                    let mut merged = merged.lock().unwrap();
                    for (top, totals) in mine {
                        merged[top].add(totals);
                    }
                });
            }
        });
        dirs.into_iter().zip(merged.into_inner().unwrap()).collect()
    }
}

/// The folders and the files directly inside `root`.
fn split(root: &Path) -> (Vec<PathBuf>, Vec<std::fs::DirEntry>) {
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_symlink() => {}
            Ok(kind) if kind.is_dir() => dirs.push(entry.path()),
            Ok(_) => files.push(entry),
            Err(_) => {}
        }
    }
    (dirs, files)
}

#[derive(Serialize)]
pub struct Child {
    name: String,
    path: String,
    bytes: u64,
    files: u64,
    dir: bool,
}

#[derive(Serialize)]
pub struct Measured {
    path: String,
    bytes: u64,
    files: u64,
    denied: u64,
    /// Folders and files directly inside, biggest first.
    children: Vec<Child>,
    /// The largest files anywhere inside, as (path, bytes).
    largest: Vec<(String, u64)>,
}

fn begin(finder: &Finder) -> u64 {
    finder.files.store(0, Ordering::Relaxed);
    finder.bytes.store(0, Ordering::Relaxed);
    finder.run.fetch_add(1, Ordering::Relaxed) + 1
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Sizes of everything directly inside `path`, and the largest files anywhere below it.
#[tauri::command(async)]
pub fn measure_folder(app: AppHandle, finder: State<FinderState>, path: String) -> Result<Measured, String> {
    let root = PathBuf::from(&path);
    if !root.is_dir() {
        return Err(format!("{path} isn't a folder that can be opened"));
    }
    let mine = begin(&finder);
    let finish = report(&app, &finder, mine, "measuring");
    let walk = Walk { finder: &finder, mine, collect_from: 0 };
    let (dirs, files) = split(&root);
    let mut own = Totals::default();
    let mut children: Vec<Child> = Vec::new();
    for entry in files {
        if let Ok(meta) = entry.metadata() {
            children.push(Child { name: entry.file_name().to_string_lossy().into_owned(), path: entry.path().to_string_lossy().into_owned(), bytes: meta.len(), files: 1, dir: false });
            walk.file(entry.path(), &meta, &mut own);
        }
    }
    let mut large = std::mem::take(&mut own.large);
    let (mut bytes, mut count, mut denied) = (own.bytes, own.files, 0);
    for (dir, totals) in walk.each(dirs) {
        bytes += totals.bytes;
        count += totals.files;
        denied += totals.denied;
        large.extend(totals.large);
        children.push(Child { name: name_of(&dir), path: dir.to_string_lossy().into_owned(), bytes: totals.bytes, files: totals.files, dir: true });
    }
    finish();
    if walk.stopped() {
        return Err("stopped".into());
    }
    children.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    large.sort_by(|a, b| b.0.cmp(&a.0));
    large.truncate(60);
    Ok(Measured { path, bytes, files: count, denied, children, largest: large.into_iter().map(|(size, p)| (p.to_string_lossy().into_owned(), size)).collect() })
}

/// Ends whichever search is running.
#[tauri::command]
pub fn stop_search(finder: State<FinderState>) {
    finder.run.fetch_add(1, Ordering::Relaxed);
}

/// Which file on disk a path leads to. Two names for one file (a hard link) share it.
type Identity = (u32, u32, u32);

fn identity(file: &std::fs::File) -> Option<Identity> {
    // BY_HANDLE_FILE_INFORMATION: thirteen 32-bit fields.
    let mut info = [0u32; 13];
    (unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, info.as_mut_ptr() as _) } != 0).then_some((info[7], info[11], info[12]))
}

/// A fingerprint of the file's contents: its first `limit` bytes, or all of it.
fn fingerprint(path: &Path, limit: Option<usize>, finder: &Finder, mine: u64) -> Option<([u8; 32], Option<Identity>)> {
    let mut file = std::fs::File::open(path).ok()?;
    let id = identity(&file);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut left = limit.unwrap_or(usize::MAX);
    while left > 0 {
        if finder.run.load(Ordering::Relaxed) != mine {
            return None;
        }
        let want = left.min(buffer.len());
        let got = file.read(&mut buffer[..want]).ok()?;
        if got == 0 {
            break;
        }
        hasher.update(&buffer[..got]);
        finder.bytes.fetch_add(got as u64, Ordering::Relaxed);
        left -= got;
    }
    Some((hasher.finalize().into(), id))
}

/// Splits files of one size into sets with the same fingerprint, dropping the ones alone in
/// theirs. A second name for a file already in a set is left out: removing it frees nothing.
fn same(files: Vec<PathBuf>, limit: Option<usize>, finder: &Finder, mine: u64) -> Vec<Vec<PathBuf>> {
    let mut sets: HashMap<[u8; 32], Vec<(PathBuf, Option<Identity>)>> = HashMap::new();
    for path in files {
        if let Some((print, id)) = fingerprint(&path, limit, finder, mine) {
            finder.files.fetch_add(1, Ordering::Relaxed);
            let set = sets.entry(print).or_default();
            if id.is_none() || !set.iter().any(|(_, other)| *other == id) {
                set.push((path, id));
            }
        }
    }
    sets.into_values().filter(|set| set.len() > 1).map(|set| set.into_iter().map(|(path, _)| path).collect()).collect()
}

#[derive(Serialize)]
pub struct Copies {
    /// The size of each copy.
    bytes: u64,
    paths: Vec<String>,
}

/// Files of at least `min_bytes` under `path` whose contents are byte-for-byte the same.
#[tauri::command(async)]
pub fn find_duplicates(app: AppHandle, finder: State<FinderState>, path: String, min_bytes: u64) -> Result<Vec<Copies>, String> {
    let root = PathBuf::from(&path);
    if !root.is_dir() {
        return Err(format!("{path} isn't a folder that can be opened"));
    }
    let mine = begin(&finder);
    let finish = report(&app, &finder, mine, "measuring");
    let walk = Walk { finder: &finder, mine, collect_from: min_bytes.max(1) };
    let (dirs, files) = split(&root);
    let mut own = Totals::default();
    for entry in files {
        if let Ok(meta) = entry.metadata() {
            walk.file(entry.path(), &meta, &mut own);
        }
    }
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for (size, file) in own.sized.into_iter().chain(walk.each(dirs).into_iter().flat_map(|(_, totals)| totals.sized)) {
        by_size.entry(size).or_default().push(file);
    }
    finish();
    if walk.stopped() {
        return Err("stopped".into());
    }

    // Only files that share a size can be copies, and most of those differ in the first
    // 64 KB, so whole files are read only for the few that still look alike.
    finder.files.store(0, Ordering::Relaxed);
    finder.bytes.store(0, Ordering::Relaxed);
    let finish = report(&app, &finder, mine, "comparing");
    let queue = Mutex::new(by_size.into_iter().filter(|(_, files)| files.len() > 1));
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(|| loop {
                let Some((size, files)) = queue.lock().unwrap().next() else { break };
                for alike in same(files, Some(64 << 10), &finder, mine) {
                    let sets = if size <= 64 << 10 { vec![alike] } else { same(alike, None, &finder, mine) };
                    for set in sets {
                        found.lock().unwrap().push(Copies { bytes: size, paths: set.into_iter().map(|p| p.to_string_lossy().into_owned()).collect() });
                    }
                }
            });
        }
    });
    finish();
    if walk.stopped() {
        return Err("stopped".into());
    }
    let mut found = found.into_inner().unwrap();
    for copies in &mut found {
        copies.paths.sort();
    }
    // The sets wasting the most space come first.
    found.sort_by(|a, b| (b.bytes * (b.paths.len() as u64 - 1)).cmp(&(a.bytes * (a.paths.len() as u64 - 1))));
    found.truncate(300);
    Ok(found)
}

/// Moves files or folders to the Recycle Bin, where they can still be restored.
#[tauri::command(async)]
pub fn recycle(paths: Vec<String>) -> Result<u32, String> {
    const FO_DELETE: u32 = 3;
    // Allow undo, and no confirmation, progress window or error box of Windows' own.
    const FLAGS: u16 = 0x40 | 0x10 | 0x4 | 0x400;
    let existing: Vec<&String> = paths.iter().filter(|p| Path::new(p).exists()).collect();
    if existing.is_empty() {
        return Ok(0);
    }
    // One string: each path ends in a zero, and the list in one more.
    let mut from: Vec<u16> = Vec::new();
    for path in &existing {
        from.extend(path.encode_utf16());
        from.push(0);
    }
    from.push(0);
    let mut op = SHFILEOPSTRUCTW { hwnd: null_mut(), func: FO_DELETE, from: from.as_ptr(), to: null(), flags: FLAGS, aborted: 0, mappings: null_mut(), title: null() };
    let status = unsafe { SHFileOperationW(&mut op) };
    let gone = existing.iter().filter(|p| !Path::new(p).exists()).count() as u32;
    if gone == 0 && status != 0 {
        return Err(format!("Windows wouldn't move them (code {status}). They are probably in use."));
    }
    Ok(gone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_are_found_and_near_copies_are_not() {
        let root = std::env::temp_dir().join(format!("helm-finder-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::create_dir_all(root.join("b")).unwrap();
        let mut big = vec![7u8; 200_000];
        std::fs::write(root.join(r"a\one.bin"), &big).unwrap();
        std::fs::write(root.join(r"b\two.bin"), &big).unwrap();
        // Same size, same first 64 KB, different near the end: only a full read tells.
        big[199_999] = 8;
        std::fs::write(root.join(r"b\almost.bin"), &big).unwrap();
        std::fs::write(root.join("small.bin"), b"tiny").unwrap();
        // A second name for one.bin is the same file, not a copy that takes space.
        std::fs::hard_link(root.join(r"a\one.bin"), root.join(r"a\linked.bin")).unwrap();

        let finder = Finder::default();
        let mine = begin(&finder);
        let walk = Walk { finder: &finder, mine, collect_from: 1000 };
        let (dirs, _) = split(&root);
        let sized: Vec<(u64, PathBuf)> = walk.each(dirs).into_iter().flat_map(|(_, t)| t.sized).collect();
        assert_eq!(sized.len(), 4);
        let files: Vec<PathBuf> = sized.into_iter().map(|(_, p)| p).collect();
        let alike = same(files, Some(64 << 10), &finder, mine);
        assert_eq!(alike.len(), 1);
        assert_eq!(alike[0].len(), 3);
        let exact = same(alike.into_iter().next().unwrap(), None, &finder, mine);
        assert_eq!(exact.len(), 1);
        let names: Vec<String> = exact[0].iter().map(|p| name_of(p)).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(names.contains(&"two.bin".to_string()) && !names.contains(&"almost.bin".to_string()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn folders_are_sized() {
        let root = std::env::temp_dir().join(format!("helm-size-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(r"deep\er")).unwrap();
        std::fs::write(root.join(r"deep\x"), vec![0u8; 1000]).unwrap();
        std::fs::write(root.join(r"deep\er\y"), vec![0u8; 500]).unwrap();
        let finder = Finder::default();
        let walk = Walk { finder: &finder, mine: begin(&finder), collect_from: 0 };
        let (dirs, _) = split(&root);
        let all = walk.each(dirs);
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].1.bytes, all[0].1.files), (1500, 2));
        let _ = std::fs::remove_dir_all(&root);
    }
}
