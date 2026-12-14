use crate::Jobs;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};

pub const ATTR_DIR: u32 = 0x10;
pub const ATTR_HIDDEN: u32 = 0x2;
pub const ATTR_REPARSE: u32 = 0x400;

#[derive(Serialize, Clone)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub modified: i64,
    pub created: i64,
    pub attrs: u32,
}

fn ms(t: io::Result<SystemTime>) -> i64 {
    t.ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn entry_from(name: String, md: &fs::Metadata) -> Entry {
    let attrs = md.file_attributes();
    let dir = attrs & ATTR_DIR != 0;
    Entry {
        name,
        dir,
        size: if dir { 0 } else { md.len() },
        modified: ms(md.modified()),
        created: ms(md.created()),
        attrs,
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// One directory read. On Windows the metadata comes with the listing itself,
/// so this makes no extra system call per file.
#[tauri::command(async)]
pub fn list_dir(path: String) -> Result<Vec<Entry>, String> {
    let mut out = Vec::with_capacity(256);
    for item in fs::read_dir(&path).map_err(err)? {
        let Ok(item) = item else { continue };
        let Ok(md) = item.metadata() else { continue };
        out.push(entry_from(item.file_name().to_string_lossy().into_owned(), &md));
    }
    Ok(out)
}

/// 0 = missing, 1 = file, 2 = folder
#[tauri::command(async)]
pub fn path_kind(path: String) -> u8 {
    match fs::metadata(&path) {
        Ok(md) if md.is_dir() => 2,
        Ok(_) => 1,
        Err(_) => 0,
    }
}

#[derive(Serialize)]
pub struct Details {
    entry: Entry,
    accessed: i64,
    children: Option<u64>,
}

#[tauri::command(async)]
pub fn details(path: String) -> Result<Details, String> {
    let p = Path::new(&path);
    let md = fs::metadata(p).map_err(err)?;
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.clone());
    let children = if md.is_dir() {
        fs::read_dir(p).ok().map(|rd| rd.count() as u64)
    } else {
        None
    };
    Ok(Details { entry: entry_from(name, &md), accessed: ms(md.accessed()), children })
}

#[tauri::command(async)]
pub fn create_dir(path: String) -> Result<(), String> {
    fs::create_dir(&path).map_err(err)
}

#[tauri::command(async)]
pub fn create_file(path: String) -> Result<(), String> {
    fs::OpenOptions::new().write(true).create_new(true).open(&path).map(|_| ()).map_err(err)
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

#[tauri::command(async)]
pub fn rename_path(from: String, to: String) -> Result<(), String> {
    let (from, to) = (PathBuf::from(from), PathBuf::from(to));
    if !same_path(&from, &to) && to.exists() {
        return Err("Something with that name is already here.".into());
    }
    fs::rename(&from, &to).map_err(err)
}

#[tauri::command(async)]
pub fn delete_paths(paths: Vec<String>, permanent: bool) -> Result<(), String> {
    if !permanent {
        return trash::delete_all(&paths).map_err(err);
    }
    for p in paths {
        let md = fs::symlink_metadata(&p).map_err(err)?;
        let attrs = md.file_attributes();
        if attrs & ATTR_DIR != 0 && attrs & ATTR_REPARSE == 0 {
            fs::remove_dir_all(&p).map_err(err)?;
        } else if attrs & ATTR_DIR != 0 {
            fs::remove_dir(&p).map_err(err)?;
        } else {
            fs::remove_file(&p).map_err(err)?;
        }
    }
    Ok(())
}

/// How many of `sources` would collide with something already in `dest`.
#[tauri::command(async)]
pub fn count_conflicts(sources: Vec<String>, dest: String) -> u32 {
    let dest = Path::new(&dest);
    sources
        .iter()
        .filter(|s| {
            let src = Path::new(s);
            src.file_name().is_some_and(|n| {
                let target = dest.join(n);
                !same_path(src, &target) && target.exists()
            })
        })
        .count() as u32
}

fn unique_name(dir: &Path, name: &str, copy_suffix: bool) -> PathBuf {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && !dir.join(name).is_dir() => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let base = if copy_suffix { format!("{stem} - Copy") } else { stem.to_string() };
    if copy_suffix {
        let candidate = dir.join(format!("{base}{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    let mut n = 2;
    loop {
        let candidate = dir.join(format!("{base} ({n}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

#[derive(Default)]
struct Plan {
    files: Vec<(PathBuf, PathBuf, u64)>,
    dirs: Vec<PathBuf>,
    cleanup: Vec<PathBuf>,
    total: u64,
}

fn walk(src: &Path, dst: &Path, plan: &mut Plan, cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    let md = fs::symlink_metadata(src)?;
    let attrs = md.file_attributes();
    if attrs & ATTR_DIR != 0 {
        if attrs & ATTR_REPARSE != 0 {
            return Ok(()); // junctions and folder links are not followed
        }
        plan.dirs.push(dst.to_path_buf());
        for item in fs::read_dir(src)? {
            let item = item?;
            walk(&item.path(), &dst.join(item.file_name()), plan, cancel)?;
        }
    } else {
        plan.total += md.len();
        plan.files.push((src.to_path_buf(), dst.to_path_buf(), md.len()));
    }
    Ok(())
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct Progress {
    id: String,
    state: &'static str, // running | done | cancelled | error
    mv: bool,
    dest: String,
    done: u64,
    total: u64,
    files_done: u64,
    files_total: u64,
    current: String,
    error: Option<String>,
    created: Vec<String>,
}

const CHUNK: usize = 1 << 20;

fn copy_file(
    src: &Path,
    dst: &Path,
    size: u64,
    cancel: &AtomicBool,
    mut tick: impl FnMut(u64),
) -> io::Result<()> {
    if size < 8 * CHUNK as u64 {
        fs::copy(src, dst)?;
        tick(size);
        return Ok(());
    }
    let mut input = fs::File::open(src)?;
    let mut output = fs::File::create(dst)?;
    let mut buf = vec![0u8; CHUNK];
    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(output);
            let _ = fs::remove_file(dst);
            return Ok(());
        }
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        output.write_all(&buf[..n])?;
        tick(n as u64);
    }
    if let Ok(t) = input.metadata().and_then(|m| m.modified()) {
        let _ = output.set_modified(t);
    }
    Ok(())
}

fn run_transfer(
    app: &AppHandle,
    cancel: &AtomicBool,
    p: &mut Progress,
    sources: Vec<String>,
    conflict: &str,
) -> Result<(), String> {
    let dest = PathBuf::from(&p.dest);
    let mut plan = Plan::default();

    for s in &sources {
        let src = PathBuf::from(s);
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let mut target = dest.join(&name);
        let src_is_dir = src.is_dir();
        if same_path(&src, &target) {
            if p.mv {
                continue;
            }
            target = unique_name(&dest, &name, true);
        } else if target.exists() {
            match conflict {
                "skip" => continue,
                "rename" => target = unique_name(&dest, &name, false),
                _ => {}
            }
        }
        if src_is_dir {
            let inside = format!("{}\\", src.to_string_lossy().to_lowercase());
            if format!("{}\\", target.to_string_lossy().to_lowercase()).starts_with(&inside) {
                return Err(format!("Can't put \"{name}\" inside itself."));
            }
        }
        let created = target.file_name().unwrap().to_string_lossy().into_owned();
        // Same-drive moves are a rename: instant, no copying.
        if p.mv && (!target.exists() || !src_is_dir) && fs::rename(&src, &target).is_ok() {
            p.created.push(created);
            continue;
        }
        walk(&src, &target, &mut plan, cancel).map_err(|e| format!("{name}: {e}"))?;
        if p.mv {
            plan.cleanup.push(src);
        }
        p.created.push(created);
    }

    p.total = plan.total;
    p.files_total = plan.files.len() as u64;
    for d in &plan.dirs {
        fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }

    let mut last = Instant::now() - Duration::from_secs(1);
    for (src, dst, size) in &plan.files {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        p.current = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut done = p.done;
        let snapshot = p.clone();
        copy_file(src, dst, *size, cancel, |n| {
            done += n;
            if last.elapsed() >= Duration::from_millis(50) {
                last = Instant::now();
                let _ = app.emit("transfer", Progress { done, ..snapshot.clone() });
            }
        })
        .map_err(|e| format!("{}: {e}", src.display()))?;
        p.done = done;
        p.files_done += 1;
    }

    if !cancel.load(Ordering::Relaxed) {
        for src in &plan.cleanup {
            let res = if src.is_dir() { fs::remove_dir_all(src) } else { fs::remove_file(src) };
            res.map_err(|e| format!("Copied, but couldn't remove {}: {e}", src.display()))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn transfer(
    app: AppHandle,
    jobs: State<Jobs>,
    id: String,
    sources: Vec<String>,
    dest: String,
    mv: bool,
    conflict: String,
) {
    let flag = jobs.start(&id);
    std::thread::spawn(move || {
        let mut p = Progress { id: id.clone(), state: "running", mv, dest, ..Default::default() };
        let _ = app.emit("transfer", p.clone());
        let result = run_transfer(&app, &flag, &mut p, sources, &conflict);
        p.state = match &result {
            Err(_) => "error",
            Ok(()) if flag.load(Ordering::Relaxed) => "cancelled",
            Ok(()) => "done",
        };
        p.error = result.err();
        let _ = app.emit("transfer", p);
        app.state::<Jobs>().finish(&id, &flag);
    });
}

#[derive(Serialize)]
pub struct TextPreview {
    text: String,
    truncated: bool,
    binary: bool,
}

#[tauri::command(async)]
pub fn read_text(path: String, max: usize) -> Result<TextPreview, String> {
    let mut file = fs::File::open(&path).map_err(err)?;
    let len = file.metadata().map_err(err)?.len() as usize;
    let mut buf = vec![0u8; len.min(max)];
    file.read_exact(&mut buf).map_err(err)?;
    let binary = buf.iter().take(8192).any(|b| *b == 0);
    Ok(TextPreview {
        text: if binary {
            String::new()
        } else {
            String::from_utf8_lossy(&buf).trim_start_matches('\u{feff}').to_string()
        },
        truncated: len > max,
        binary,
    })
}

#[tauri::command(async)]
pub fn hash_file(path: String) -> Result<String, String> {
    let mut file = fs::File::open(&path).map_err(err)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = file.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn zip_add(
    zip: &mut zip::ZipWriter<fs::File>,
    path: &Path,
    name: &str,
    opts: zip::write::SimpleFileOptions,
) -> Result<(), String> {
    let md = fs::symlink_metadata(path).map_err(err)?;
    let attrs = md.file_attributes();
    if attrs & ATTR_DIR != 0 {
        if attrs & ATTR_REPARSE != 0 {
            return Ok(());
        }
        zip.add_directory(format!("{name}/"), opts).map_err(err)?;
        for item in fs::read_dir(path).map_err(err)? {
            let item = item.map_err(err)?;
            let child = format!("{name}/{}", item.file_name().to_string_lossy());
            zip_add(zip, &item.path(), &child, opts)?;
        }
    } else {
        zip.start_file(name, opts).map_err(err)?;
        io::copy(&mut fs::File::open(path).map_err(err)?, zip).map_err(err)?;
    }
    Ok(())
}

/// Zips `sources` into a new archive next to them. Returns the archive's name.
#[tauri::command(async)]
pub fn zip_create(sources: Vec<String>, dest_dir: String, name: String) -> Result<String, String> {
    let dest_dir = Path::new(&dest_dir);
    let mut target = dest_dir.join(&name);
    if target.exists() {
        target = unique_name(dest_dir, &name, false);
    }
    let mut zip = zip::ZipWriter::new(fs::File::create(&target).map_err(err)?);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    for s in &sources {
        let p = Path::new(s);
        let Some(n) = p.file_name() else { continue };
        if let Err(e) = zip_add(&mut zip, p, &n.to_string_lossy(), opts) {
            drop(zip);
            let _ = fs::remove_file(&target);
            return Err(e);
        }
    }
    zip.finish().map_err(err)?;
    Ok(target.file_name().unwrap().to_string_lossy().into_owned())
}

/// Extracts into a new folder named after the archive. Returns the folder's name.
#[tauri::command(async)]
pub fn zip_extract(archive: String) -> Result<String, String> {
    let path = Path::new(&archive);
    let dir = path.parent().ok_or("No parent folder")?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut target = dir.join(&stem);
    if target.exists() {
        target = unique_name(dir, &stem, false);
    }
    let mut zip = zip::ZipArchive::new(fs::File::open(path).map_err(err)?).map_err(err)?;
    zip.extract(&target).map_err(err)?;
    Ok(target.file_name().unwrap().to_string_lossy().into_owned())
}
