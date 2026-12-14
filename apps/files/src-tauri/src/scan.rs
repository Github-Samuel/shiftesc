//! Parallel directory walks: recursive search and folder sizes.

use crate::fsops::{entry_from, Entry, ATTR_DIR, ATTR_HIDDEN, ATTR_REPARSE};
use crate::Jobs;
use rayon::prelude::*;
use serde::Serialize;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

/// Walks get their own pool, sized to leave cores free for the UI.
fn pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| {
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        rayon::ThreadPoolBuilder::new()
            .num_threads((n / 2).clamp(2, 8))
            .thread_name(|i| format!("helm-walk-{i}"))
            .build()
            .unwrap()
    })
}

enum Matcher {
    Terms(Vec<String>),
    Wildcard(Vec<char>),
}

impl Matcher {
    fn new(query: &str) -> Self {
        let q = query.trim().to_lowercase();
        if q.contains('*') || q.contains('?') {
            Matcher::Wildcard(q.chars().collect())
        } else {
            Matcher::Terms(q.split_whitespace().map(String::from).collect())
        }
    }

    fn matches(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        match self {
            Matcher::Terms(terms) => terms.iter().all(|t| name.contains(t.as_str())),
            Matcher::Wildcard(pat) => wildcard(pat, &name.chars().collect::<Vec<_>>()),
        }
    }
}

fn wildcard(pat: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while t < text.len() {
        if p < pat.len() && (pat[p] == '?' || pat[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pat.len() && pat[p] == '*' {
            star = Some(p);
            mark = t;
            p += 1;
        } else if let Some(s) = star {
            p = s + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }
    pat[p..].iter().all(|c| *c == '*')
}

#[derive(Serialize, Clone)]
struct Hit {
    dir_path: String,
    #[serde(flatten)]
    entry: Entry,
}

#[derive(Serialize, Clone)]
struct HitBatch<'a> {
    id: &'a str,
    hits: Vec<Hit>,
    done: bool,
}

fn search_dir(dir: &Path, m: &Matcher, hidden: bool, cancel: &AtomicBool, tx: &Sender<Hit>) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut subdirs: Vec<PathBuf> = Vec::new();
    for item in rd.flatten() {
        let Ok(md) = item.metadata() else { continue };
        let attrs = md.file_attributes();
        if !hidden && attrs & ATTR_HIDDEN != 0 {
            continue;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        if attrs & ATTR_DIR != 0 && attrs & ATTR_REPARSE == 0 {
            subdirs.push(item.path());
        }
        if m.matches(&name) {
            let hit = Hit { dir_path: dir.to_string_lossy().into_owned(), entry: entry_from(name, &md) };
            if tx.send(hit).is_err() {
                return;
            }
        }
    }
    subdirs
        .par_iter()
        .for_each_with(tx.clone(), |tx, sub| search_dir(sub, m, hidden, cancel, tx));
}

const MAX_HITS: usize = 20_000;

#[tauri::command]
pub fn search(app: AppHandle, jobs: State<Jobs>, id: String, root: String, query: String, hidden: bool) {
    let flag = jobs.start(&id);
    std::thread::spawn(move || {
        let (tx, rx) = mpsc::channel::<Hit>();
        let walker_flag = flag.clone();
        std::thread::spawn(move || {
            let matcher = Matcher::new(&query);
            pool().install(|| search_dir(Path::new(&root), &matcher, hidden, &walker_flag, &tx));
        });

        let mut batch: Vec<Hit> = Vec::new();
        let mut sent = 0usize;
        let mut last = Instant::now();
        loop {
            let msg = rx.recv_timeout(Duration::from_millis(40));
            let finished = matches!(msg, Err(RecvTimeoutError::Disconnected));
            if let Ok(hit) = msg {
                batch.push(hit);
            }
            if finished || (!batch.is_empty() && last.elapsed() >= Duration::from_millis(60)) {
                if flag.load(Ordering::Relaxed) && !finished {
                    break;
                }
                sent += batch.len();
                last = Instant::now();
                let hits = std::mem::take(&mut batch);
                if !flag.load(Ordering::Relaxed) || sent >= MAX_HITS {
                    let _ = app.emit("search-hits", HitBatch { id: &id, hits, done: finished || sent >= MAX_HITS });
                }
                if sent >= MAX_HITS {
                    flag.store(true, Ordering::Relaxed);
                    break;
                }
            }
            if finished {
                break;
            }
        }
        app.state::<Jobs>().finish(&id, &flag);
    });
}

fn dir_size(dir: &Path, cancel: &AtomicBool) -> (u64, u64) {
    if cancel.load(Ordering::Relaxed) {
        return (0, 0);
    }
    let Ok(rd) = fs::read_dir(dir) else { return (0, 0) };
    let (mut size, mut count) = (0u64, 0u64);
    let mut subdirs: Vec<PathBuf> = Vec::new();
    for item in rd.flatten() {
        let Ok(md) = item.metadata() else { continue };
        let attrs = md.file_attributes();
        if attrs & ATTR_DIR != 0 {
            if attrs & ATTR_REPARSE == 0 {
                subdirs.push(item.path());
            }
        } else {
            size += md.len();
            count += 1;
        }
    }
    let (s, c) = subdirs
        .par_iter()
        .map(|sub| dir_size(sub, cancel))
        .reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    (size + s, count + c)
}

#[derive(Serialize, Clone)]
struct FolderSize<'a> {
    id: &'a str,
    path: &'a str,
    size: u64,
    files: u64,
}

#[tauri::command]
pub fn folder_sizes(app: AppHandle, jobs: State<Jobs>, id: String, paths: Vec<String>) {
    let flag = jobs.start(&id);
    std::thread::spawn(move || {
        pool().install(|| {
            paths.par_iter().for_each(|path| {
                let (size, files) = dir_size(Path::new(path), &flag);
                if !flag.load(Ordering::Relaxed) {
                    let _ = app.emit("folder-size", FolderSize { id: &id, path, size, files });
                }
            });
        });
        app.state::<Jobs>().finish(&id, &flag);
    });
}
