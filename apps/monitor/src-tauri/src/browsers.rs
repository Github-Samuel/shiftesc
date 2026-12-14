//! Cleaning what browsers keep: cache, cookies, history and the list of downloads.
//!
//! Cache is plain files. The rest lives in each profile's SQLite databases, which are
//! edited in place so bookmarks, passwords and everything else in them stay untouched.
//! A running browser holds those databases locked, and then the item is reported as
//! "close the browser first" instead of being forced.

use crate::junk::sweep_dir;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Browser {
    id: &'static str,
    name: &'static str,
    /// Its process name, so the window can tell whether it is running.
    exe: &'static str,
    firefox: bool,
    /// Where profiles live, and where their caches live when that is somewhere else.
    data: PathBuf,
    cache: PathBuf,
}

fn installed() -> Vec<Browser> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    let chromium = |id, name, exe, dir: &str| Browser { id, name, exe, firefox: false, data: local.join(dir), cache: local.join(dir) };
    // Opera keeps profiles in Roaming and their caches in Local, under the same name.
    let opera = |id, name, dir: &str| Browser { id, name, exe: "opera.exe", firefox: false, data: roaming.join(dir), cache: local.join(dir) };
    vec![
        chromium("chrome", "Chrome", "chrome.exe", r"Google\Chrome\User Data"),
        chromium("edge", "Edge", "msedge.exe", r"Microsoft\Edge\User Data"),
        chromium("brave", "Brave", "brave.exe", r"BraveSoftware\Brave-Browser\User Data"),
        chromium("vivaldi", "Vivaldi", "vivaldi.exe", r"Vivaldi\User Data"),
        opera("opera", "Opera", r"Opera Software\Opera Stable"),
        opera("operagx", "Opera GX", r"Opera Software\Opera GX Stable"),
        Browser {
            id: "firefox",
            name: "Firefox",
            exe: "firefox.exe",
            firefox: true,
            data: roaming.join(r"Mozilla\Firefox\Profiles"),
            cache: local.join(r"Mozilla\Firefox\Profiles"),
        },
    ]
    .into_iter()
    // Not a folder that the environment or a link points somewhere it has no business.
    .filter(|b| crate::places::cleanable(&b.data))
    .collect()
}

impl Browser {
    /// Each profile's folder, paired with the folder its cache is in.
    fn profiles(&self) -> Vec<(PathBuf, PathBuf)> {
        let mut all = Vec::new();
        let is_profile = |dir: &Path| {
            if self.firefox {
                dir.join("prefs.js").is_file() || dir.join("cookies.sqlite").is_file()
            } else {
                dir.join("Preferences").is_file() || dir.join("History").is_file()
            }
        };
        // Opera's data folder can be the profile itself.
        if !self.firefox && is_profile(&self.data) {
            all.push((self.data.clone(), self.cache.clone()));
        }
        for entry in std::fs::read_dir(&self.data).into_iter().flatten().flatten() {
            let dir = entry.path();
            if dir.is_dir() && is_profile(&dir) {
                all.push((dir, self.cache.join(entry.file_name())));
            }
        }
        all
    }

    fn cache_dirs(&self) -> Vec<PathBuf> {
        let leaves: &[&str] = if self.firefox {
            &["cache2", "startupCache", "jumpListCache"]
        } else {
            &["Cache", "Code Cache", "GPUCache", "DawnGraphiteCache", "DawnWebGPUCache", r"Service Worker\CacheStorage", r"Service Worker\ScriptCache"]
        };
        let mut dirs = Vec::new();
        for (profile, cache) in self.profiles() {
            for base in [profile, cache] {
                for leaf in leaves {
                    let dir = base.join(leaf);
                    if dir.is_dir() && !dirs.contains(&dir) {
                        dirs.push(dir);
                    }
                }
            }
        }
        dirs
    }

    fn cookie_dbs(&self) -> Vec<PathBuf> {
        self.profiles()
            .into_iter()
            .flat_map(
                |(profile, _)| {
                    if self.firefox {
                        vec![profile.join("cookies.sqlite")]
                    } else {
                        vec![profile.join(r"Network\Cookies"), profile.join("Cookies")]
                    }
                },
            )
            .filter(|db| db.is_file())
            .collect()
    }

    /// Chromium only: Firefox keeps history in the same tables as bookmarks, which is not
    /// something to edit from outside.
    fn history_dbs(&self) -> Vec<PathBuf> {
        if self.firefox {
            return Vec::new();
        }
        self.profiles().into_iter().map(|(profile, _)| profile.join("History")).filter(|db| db.is_file()).collect()
    }
}

/// A `file:` address SQLite accepts for a Windows path.
fn uri(db: &Path) -> String {
    let mut out = String::from("file:///");
    for c in db.to_string_lossy().chars() {
        match c {
            '\\' => out.push('/'),
            '%' | '?' | '#' | ' ' => out.push_str(&format!("%{:02X}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Rows in `table`, read without taking a lock so it works while the browser is open.
fn count(db: &Path, table: &str) -> Option<u64> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
    let conn = Connection::open_with_flags(format!("{}?mode=ro&immutable=1", uri(db)), flags).ok()?;
    conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get::<_, i64>(0)).ok().map(|n| n.max(0) as u64)
}

/// Runs each statement in one transaction and returns how many rows the first one removed.
/// Tables a browser version doesn't have are skipped.
fn edit(db: &Path, statements: &[String]) -> Result<u64, String> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(Duration::from_millis(400));
    conn.execute_batch("BEGIN IMMEDIATE").map_err(|e| e.to_string())?;
    let mut first = None;
    for sql in statements {
        match conn.execute(sql, []) {
            Ok(rows) => first = first.or(Some(rows as u64)),
            Err(e) if e.to_string().contains("no such table") => first = first.or(Some(0)),
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(e.to_string());
            }
        }
    }
    conn.execute_batch("COMMIT").map_err(|e| e.to_string())?;
    Ok(first.unwrap_or(0))
}

/// Only letters, digits, dots and dashes survive, so a site name can sit inside a statement.
fn site(raw: &str) -> String {
    let host = raw.trim().to_lowercase();
    let host = host.trim_start_matches("https://").trim_start_matches("http://");
    // Up to the port or path. The dot of ".site.com" and the star of "*.site.com" go too:
    // the name is matched with its subdomains either way.
    let host: String = host.split(['/', ':', '?', '#']).next().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-').collect();
    host.trim_matches('.').trim_start_matches("www.").to_string()
}

/// The statement that deletes every cookie except those of the sites to stay signed in to.
fn cookie_sql(firefox: bool, keep: &[String]) -> String {
    let (table, column) = if firefox { ("moz_cookies", "host") } else { ("cookies", "host_key") };
    let kept: Vec<String> =
        keep.iter().map(|raw| site(raw)).filter(|s| s.contains('.')).map(|s| format!("{column} = '{s}' OR {column} LIKE '%.{s}'")).collect();
    if kept.is_empty() {
        format!("DELETE FROM {table}")
    } else {
        format!("DELETE FROM {table} WHERE NOT ({})", kept.join(" OR "))
    }
}

const HISTORY_TABLES: [&str; 9] =
    ["urls", "visits", "visit_source", "keyword_search_terms", "segments", "segment_usage", "visited_links", "content_annotations", "context_annotations"];
const DOWNLOAD_TABLES: [&str; 4] = ["downloads", "downloads_url_chains", "downloads_slices", "downloads_reroute_info"];
/// Files beside the history database that repeat parts of it.
const HISTORY_FILES: [&str; 4] = ["Top Sites", "Visited Links", "Shortcuts", "Network Action Predictor"];

fn deletes(tables: &[&str]) -> Vec<String> {
    tables.iter().map(|t| format!("DELETE FROM {t}")).collect()
}

#[derive(Serialize)]
pub struct Found {
    id: &'static str,
    name: &'static str,
    exe: &'static str,
    /// Where the browser is installed, for its icon. Empty when it can't be found.
    path: String,
    cache_bytes: u64,
    /// Nothing when the database couldn't be read.
    cookies: Option<u64>,
    history: Option<u64>,
    downloads: Option<u64>,
    /// History and the download list can be cleaned for this browser.
    has_history: bool,
}

fn total(dbs: &[PathBuf], table: &str) -> Option<u64> {
    let counts: Vec<u64> = dbs.iter().filter_map(|db| count(db, table)).collect();
    (!counts.is_empty()).then(|| counts.iter().sum())
}

fn exe_path(browser: &Browser) -> String {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    // Both Operas are opera.exe, so they are told apart by their folder.
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs");
    let own = match browser.id {
        "opera" => Some(local.join(r"Opera\opera.exe")),
        "operagx" => Some(local.join(r"Opera GX\opera.exe")),
        _ => None,
    };
    if let Some(path) = own {
        return if path.exists() { path.to_string_lossy().into_owned() } else { String::new() };
    }
    let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}", browser.exe);
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .iter()
        .find_map(|root| winreg::RegKey::predef(*root).open_subkey(&key).ok()?.get_value::<String, _>("").ok())
        .map(|path| path.trim_matches('"').to_string())
        .unwrap_or_default()
}

fn look(browser: &Browser) -> Found {
    let history = browser.history_dbs();
    Found {
        id: browser.id,
        name: browser.name,
        exe: browser.exe,
        path: exe_path(browser),
        cache_bytes: browser.cache_dirs().iter().map(|dir| sweep_dir(dir, false).0).sum(),
        cookies: total(&browser.cookie_dbs(), if browser.firefox { "moz_cookies" } else { "cookies" }),
        history: total(&history, "urls"),
        downloads: total(&history, "downloads"),
        has_history: !browser.firefox,
    }
}

/// The browsers on this PC and how much each one is holding.
#[tauri::command(async)]
pub fn browsers() -> Vec<Found> {
    let all = installed();
    std::thread::scope(|scope| {
        let running: Vec<_> = all.iter().map(|browser| scope.spawn(move || look(browser))).collect();
        running.into_iter().filter_map(|thread| thread.join().ok()).collect()
    })
}

/// What to clean in one browser.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Pick {
    id: String,
    cache: bool,
    cookies: bool,
    history: bool,
    downloads: bool,
}

#[derive(Serialize, Default)]
pub struct Done {
    id: String,
    name: String,
    cache_bytes: u64,
    cookies: u64,
    history: u64,
    downloads: u64,
    /// Set when something was skipped, in words for the user.
    problem: Option<String>,
}

fn clean_one(browser: &Browser, pick: &Pick, keep: &[String]) -> Done {
    let mut done = Done { id: browser.id.into(), name: browser.name.into(), ..Default::default() };
    let note = |result: Result<u64, String>, into: &mut u64, problem: &mut Option<String>| match result {
        Ok(rows) => *into += rows,
        Err(e) if e.contains("locked") || e.contains("busy") => *problem = Some(format!("Close {} to clean its cookies and history.", browser.name)),
        Err(e) => *problem = problem.take().or(Some(format!("{} couldn't be cleaned fully: {e}.", browser.name))),
    };
    if pick.cache {
        done.cache_bytes = browser.cache_dirs().iter().map(|dir| sweep_dir(dir, true).0).sum();
    }
    if pick.cookies {
        let sql = [cookie_sql(browser.firefox, keep)];
        for db in browser.cookie_dbs() {
            note(edit(&db, &sql), &mut done.cookies, &mut done.problem);
        }
    }
    for db in browser.history_dbs() {
        if pick.history {
            let result = edit(&db, &deletes(&HISTORY_TABLES));
            if result.is_ok() {
                for file in HISTORY_FILES {
                    let path = db.with_file_name(file);
                    let _ = std::fs::remove_file(&path);
                    let _ = std::fs::remove_file(path.with_file_name(format!("{file}-journal")));
                }
            }
            note(result, &mut done.history, &mut done.problem);
        }
        if pick.downloads {
            note(edit(&db, &deletes(&DOWNLOAD_TABLES)), &mut done.downloads, &mut done.problem);
        }
    }
    done
}

/// Cleans what was picked in each browser. `keep` lists sites whose cookies stay.
#[tauri::command(async)]
pub fn clean_browsers(picks: Vec<Pick>, keep: Vec<String>) -> Vec<Done> {
    let all = installed();
    picks.iter().filter_map(|pick| all.iter().find(|b| b.id == pick.id).map(|browser| clean_one(browser, pick, &keep))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up Chromium profile with the tables the cleaner edits.
    fn profile(name: &str) -> Browser {
        let root = std::env::temp_dir().join(format!("helm-browser-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let default = root.join("Default");
        std::fs::create_dir_all(default.join("Network")).unwrap();
        std::fs::create_dir_all(default.join("Cache")).unwrap();
        std::fs::write(default.join("Preferences"), "{}").unwrap();
        std::fs::write(default.join(r"Cache\data_1"), vec![0u8; 4096]).unwrap();
        std::fs::write(default.join("Top Sites"), "x").unwrap();
        let cookies = Connection::open(default.join(r"Network\Cookies")).unwrap();
        cookies
            .execute_batch(
                "CREATE TABLE cookies (host_key TEXT, name TEXT);
                 INSERT INTO cookies VALUES ('.github.com', 'a'), ('github.com', 'b'), ('gist.github.com', 'c'),
                   ('notgithub.com', 'd'), ('.example.org', 'e'), ('tracker.net', 'f');",
            )
            .unwrap();
        let history = Connection::open(default.join("History")).unwrap();
        history
            .execute_batch(
                "CREATE TABLE urls (url TEXT); CREATE TABLE visits (url INTEGER);
                 CREATE TABLE downloads (target TEXT); CREATE TABLE downloads_url_chains (url TEXT);
                 CREATE TABLE bookmarks_stay (x TEXT);
                 INSERT INTO urls VALUES ('a'), ('b'), ('c'); INSERT INTO visits VALUES (1), (2);
                 INSERT INTO downloads VALUES ('x.zip'), ('y.zip'); INSERT INTO downloads_url_chains VALUES ('u');
                 INSERT INTO bookmarks_stay VALUES ('keep me');",
            )
            .unwrap();
        Browser { id: "test", name: "Test", exe: "test.exe", firefox: false, data: root.clone(), cache: root }
    }

    #[test]
    fn counts_what_is_there() {
        let browser = profile("count");
        let found = look(&browser);
        assert_eq!((found.cookies, found.history, found.downloads), (Some(6), Some(3), Some(2)));
        assert_eq!(found.cache_bytes, 4096);
        let _ = std::fs::remove_dir_all(&browser.data);
    }

    #[test]
    fn cookies_of_kept_sites_stay() {
        let browser = profile("keep");
        let pick = Pick { id: "test".into(), cookies: true, ..Default::default() };
        let done = clean_one(&browser, &pick, &["https://www.GitHub.com/login".into()]);
        assert_eq!(done.cookies, 3, "{:?}", done.problem);
        let db = browser.data.join(r"Default\Network\Cookies");
        // The three GitHub ones stay; a site that merely ends in the same letters does not.
        assert_eq!(count(&db, "cookies"), Some(3));
        let left: i64 = Connection::open(&db).unwrap().query_row("SELECT count(*) FROM cookies WHERE host_key = 'notgithub.com'", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
        // History was not picked, so it is untouched.
        assert_eq!(count(&browser.data.join(r"Default\History"), "urls"), Some(3));
        let _ = std::fs::remove_dir_all(&browser.data);
    }

    #[test]
    fn history_and_downloads_are_separate() {
        let browser = profile("history");
        let db = browser.data.join(r"Default\History");
        let done = clean_one(&browser, &Pick { id: "test".into(), downloads: true, ..Default::default() }, &[]);
        assert_eq!((done.downloads, done.history), (2, 0));
        assert_eq!((count(&db, "downloads"), count(&db, "urls")), (Some(0), Some(3)));
        let done = clean_one(&browser, &Pick { id: "test".into(), history: true, cache: true, ..Default::default() }, &[]);
        assert_eq!((done.history, done.cache_bytes), (3, 4096));
        assert_eq!((count(&db, "urls"), count(&db, "visits"), count(&db, "bookmarks_stay")), (Some(0), Some(0), Some(1)));
        assert!(!browser.data.join(r"Default\Top Sites").exists());
        let _ = std::fs::remove_dir_all(&browser.data);
    }

    #[test]
    fn an_open_browser_is_reported_not_forced() {
        let browser = profile("locked");
        let db = browser.data.join(r"Default\Network\Cookies");
        let holder = Connection::open(&db).unwrap();
        holder.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let done = clean_one(&browser, &Pick { id: "test".into(), cookies: true, ..Default::default() }, &[]);
        assert_eq!(done.cookies, 0);
        assert!(done.problem.as_deref().is_some_and(|p| p.starts_with("Close Test")), "{:?}", done.problem);
        holder.execute_batch("ROLLBACK").unwrap();
        assert_eq!(count(&db, "cookies"), Some(6));
        // Closed first, or Windows won't let the folder go.
        drop(holder);
        let _ = std::fs::remove_dir_all(&browser.data);
    }

    #[test]
    fn site_names_are_cleaned_up() {
        assert_eq!(site(" https://www.Example.com/path?x=1 "), "example.com");
        assert_eq!(site("a'; DROP TABLE cookies;--.com"), "adroptablecookies--.com");
        assert_eq!(cookie_sql(false, &[]), "DELETE FROM cookies");
        assert_eq!(cookie_sql(true, &["mozilla.org".into()]), "DELETE FROM moz_cookies WHERE NOT (host = 'mozilla.org' OR host LIKE '%.mozilla.org')");
    }

    fn cookie_db(db: &Path, table: &str, column: &str, hosts: &[&str]) {
        std::fs::create_dir_all(db.parent().unwrap()).unwrap();
        let conn = Connection::open(db).unwrap();
        // One transaction, so the rows reach the disk in one write.
        conn.execute_batch(&format!("BEGIN; CREATE TABLE IF NOT EXISTS {table} ({column} TEXT, name TEXT); DELETE FROM {table};")).unwrap();
        for host in hosts {
            conn.execute(&format!("INSERT INTO {table} VALUES (?1, 'x')"), [host]).unwrap();
        }
        conn.execute_batch("COMMIT").unwrap();
    }

    fn hosts(db: &Path, table: &str, column: &str) -> Vec<String> {
        let conn = Connection::open(db).unwrap();
        let mut rows = conn.prepare(&format!("SELECT {column} FROM {table} ORDER BY {column}")).unwrap();
        let all = rows.query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect();
        all
    }

    /// Cleans the cookies of a made-up profile holding `stored`, and returns the hosts left.
    fn left_after_keeping(name: &str, stored: &[&str], keep: &[&str]) -> Vec<String> {
        let browser = profile(name);
        let db = browser.data.join(r"Default\Network\Cookies");
        cookie_db(&db, "cookies", "host_key", stored);
        let keep: Vec<String> = keep.iter().map(|site| site.to_string()).collect();
        let done = clean_one(&browser, &Pick { id: "test".into(), cookies: true, ..Default::default() }, &keep);
        assert!(done.problem.is_none(), "{:?}", done.problem);
        let left = hosts(&db, "cookies", "host_key");
        assert_eq!(done.cookies as usize, stored.len() - left.len());
        let _ = std::fs::remove_dir_all(&browser.data);
        left
    }

    #[test]
    fn a_kept_site_keeps_its_subdomains_and_nothing_that_only_looks_like_it() {
        let stored = [
            "ample.com",
            ".ample.com",
            "www.ample.com",
            "a.b.ample.com",
            "example.com",
            ".example.com",
            "www.example.com",
            "ample.com.evil.net",
            "ample.co",
            "xample.com",
            "ample-com.net",
            "amplexcom",
        ];
        assert_eq!(left_after_keeping("suffix", &stored, &["ample.com"]), [".ample.com", "a.b.ample.com", "ample.com", "www.ample.com"]);
        // And the other way round: keeping the longer name doesn't keep the shorter one.
        assert_eq!(left_after_keeping("suffix-longer", &stored, &["example.com"]), [".example.com", "example.com", "www.example.com"]);
    }

    #[test]
    fn a_kept_site_typed_with_a_dot_star_port_or_path_is_still_kept() {
        for typed in [
            ".github.com",
            "*.github.com",
            "github.com.",
            "https://github.com:443/login",
            "github.com/?next=#top",
            "github.com?x",
            "HTTP://WWW.GITHUB.COM",
            "  www.github.com  ",
        ] {
            assert_eq!(site(typed), "github.com", "{typed}");
        }
        let stored = [".github.com", "github.com", "gist.github.com", "notgithub.com", "github.com.evil.net"];
        for typed in [".github.com", "*.github.com", "github.com:443"] {
            assert_eq!(left_after_keeping("dotted", &stored, &[typed]), [".github.com", "gist.github.com", "github.com"], "kept as {typed}");
        }
    }

    #[test]
    fn several_kept_sites_each_stay() {
        let stored = [".github.com", "gist.github.com", ".example.org", "shop.example.org", "tracker.net", "example.org.tracker.net"];
        let left = left_after_keeping("several", &stored, &["github.com", "https://example.org/"]);
        assert_eq!(left, [".example.org", ".github.com", "gist.github.com", "shop.example.org"]);
    }

    #[test]
    fn something_that_is_not_a_site_keeps_nothing() {
        // None of these may turn into a pattern that matches every cookie.
        let typed: Vec<String> = ["", "  ", ".", "..", "%", "_", "*", "com", "localhost", "' OR 1=1 --"].iter().map(|s| s.to_string()).collect();
        assert_eq!(cookie_sql(false, &typed), "DELETE FROM cookies");
        assert_eq!(site("%._"), "");
        assert_eq!(site("exam_ple.c%om"), "example.com");
    }

    #[test]
    fn bookmarks_and_passwords_are_never_touched() {
        let browser = profile("precious");
        let default = browser.data.join("Default");
        let precious = [
            "Bookmarks",
            "Bookmarks.bak",
            "Login Data",
            "Login Data-journal",
            "Login Data For Account",
            "Web Data",
            "Favicons",
            "Preferences",
            "Secure Preferences",
            r"Extensions\abc\1.0\manifest.json",
            r"Local Storage\leveldb\000003.log",
            r"Sessions\Session_1",
            r"..\Local State",
        ];
        let contents = |name: &str| format!("{name}: what the user saved, byte for byte").into_bytes();
        for name in precious {
            std::fs::create_dir_all(default.join(name).parent().unwrap()).unwrap();
            std::fs::write(default.join(name), contents(name)).unwrap();
        }
        let everything = Pick { id: "test".into(), cache: true, cookies: true, history: true, downloads: true };
        // Twice: a second clean finds nothing left and must be just as careful.
        for (cookies, history, downloads, cache) in [(6, 3, 2, 4096), (0, 0, 0, 0)] {
            let done = clean_one(&browser, &everything, &[]);
            assert!(done.problem.is_none(), "{:?}", done.problem);
            assert_eq!((done.cookies, done.history, done.downloads, done.cache_bytes), (cookies, history, downloads, cache));
            for name in precious {
                assert_eq!(std::fs::read(default.join(name)).ok(), Some(contents(name)), "{name} was changed");
            }
        }
        // The databases are emptied where they are, not deleted.
        assert_eq!(count(&default.join("History"), "bookmarks_stay"), Some(1));
        assert_eq!(count(&default.join(r"Network\Cookies"), "cookies"), Some(0));
        assert!(default.join("Cache").is_dir());
        let _ = std::fs::remove_dir_all(&browser.data);
    }

    #[test]
    fn only_what_was_picked_is_cleaned() {
        let browser = profile("nothing");
        let default = browser.data.join("Default");
        let done = clean_one(&browser, &Pick { id: "test".into(), ..Default::default() }, &[]);
        assert_eq!((done.cookies, done.history, done.downloads, done.cache_bytes), (0, 0, 0, 0));
        let done = clean_one(&browser, &Pick { id: "test".into(), cache: true, ..Default::default() }, &[]);
        assert_eq!((done.cookies, done.history, done.downloads, done.cache_bytes), (0, 0, 0, 4096));
        assert_eq!(count(&default.join(r"Network\Cookies"), "cookies"), Some(6));
        assert_eq!((count(&default.join("History"), "urls"), count(&default.join("History"), "downloads")), (Some(3), Some(2)));
        // The list of most visited sites goes with the history, not with the cache.
        assert!(default.join("Top Sites").exists());
        let _ = std::fs::remove_dir_all(&browser.data);
    }

    #[test]
    fn folders_that_are_not_profiles_are_left_alone() {
        let browser = profile("others");
        // A folder named Cache is only a browser cache inside a profile.
        let others = [r"Crashpad\Cache\report.dmp", r"Cache\not-a-profile.bin", r"Default\Extensions\abc\Cache\data.bin", r"Default\Cache.old\data_1"];
        for name in others {
            std::fs::create_dir_all(browser.data.join(name).parent().unwrap()).unwrap();
            std::fs::write(browser.data.join(name), b"keep").unwrap();
        }
        cookie_db(&browser.data.join(r"Crashpad\Network\Cookies"), "cookies", "host_key", &["a.com"]);
        let done = clean_one(&browser, &Pick { id: "test".into(), cache: true, cookies: true, ..Default::default() }, &[]);
        assert_eq!((done.cache_bytes, done.cookies), (4096, 6));
        for name in others {
            assert!(browser.data.join(name).exists(), "{name}");
        }
        assert_eq!(count(&browser.data.join(r"Crashpad\Network\Cookies"), "cookies"), Some(1));
        let _ = std::fs::remove_dir_all(&browser.data);
    }

    #[test]
    fn cookies_in_the_older_place_are_cleaned_too() {
        let browser = profile("legacy");
        let default = browser.data.join("Default");
        cookie_db(&default.join("Cookies"), "cookies", "host_key", &["old.github.com", "old.tracker.net"]);
        let done = clean_one(&browser, &Pick { id: "test".into(), cookies: true, ..Default::default() }, &["github.com".into()]);
        assert_eq!(done.cookies, 4, "{:?}", done.problem);
        assert_eq!(hosts(&default.join("Cookies"), "cookies", "host_key"), ["old.github.com"]);
        assert_eq!(count(&default.join(r"Network\Cookies"), "cookies"), Some(3));
        let _ = std::fs::remove_dir_all(&browser.data);
    }

    #[test]
    fn a_profile_that_is_the_data_folder_itself_is_cleaned_with_its_cache_elsewhere() {
        // Opera's layout: no "Default" folder, and the cache under another root.
        let root = std::env::temp_dir().join(format!("helm-browser-test-opera-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (data, cache) = (root.join(r"Roaming\Opera Stable"), root.join(r"Local\Opera Stable"));
        std::fs::create_dir_all(cache.join("Cache")).unwrap();
        std::fs::write(cache.join(r"Cache\data_1"), vec![0u8; 300]).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Preferences"), "{}").unwrap();
        std::fs::write(data.join("Bookmarks"), "saved").unwrap();
        cookie_db(&data.join(r"Network\Cookies"), "cookies", "host_key", &["a.com", "b.com"]);
        let browser = Browser { id: "test", name: "Test", exe: "test.exe", firefox: false, data: data.clone(), cache };
        let done = clean_one(&browser, &Pick { id: "test".into(), cache: true, cookies: true, history: true, downloads: true }, &[]);
        assert_eq!((done.cache_bytes, done.cookies), (300, 2), "{:?}", done.problem);
        assert_eq!(std::fs::read(data.join("Bookmarks")).unwrap(), b"saved");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn firefox_loses_cache_and_cookies_but_never_its_places_or_logins() {
        let root = std::env::temp_dir().join(format!("helm-browser-test-firefox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (profile, cache) = (root.join(r"Roaming\abc.default-release"), root.join(r"Local\abc.default-release"));
        std::fs::create_dir_all(cache.join(r"cache2\entries")).unwrap();
        std::fs::write(cache.join(r"cache2\entries\AB12"), vec![0u8; 700]).unwrap();
        std::fs::create_dir_all(&profile).unwrap();
        // Bookmarks and history share places.sqlite, so history is not Firefox's to clean here.
        let precious =
            ["prefs.js", "places.sqlite", "favicons.sqlite", "logins.json", "key4.db", "cert9.db", "formhistory.sqlite", r"bookmarkbackups\today.jsonlz4"];
        for name in precious {
            std::fs::create_dir_all(profile.join(name).parent().unwrap()).unwrap();
            std::fs::write(profile.join(name), format!("{name} as the user left it")).unwrap();
        }
        cookie_db(&profile.join("cookies.sqlite"), "moz_cookies", "host", &[".mozilla.org", "addons.mozilla.org", "notmozilla.org", "tracker.net"]);
        let browser = Browser { id: "test", name: "Test", exe: "test.exe", firefox: true, data: root.join("Roaming"), cache: root.join("Local") };
        let found = look(&browser);
        assert_eq!((found.cache_bytes, found.cookies, found.history, found.has_history), (700, Some(4), None, false));
        let done = clean_one(&browser, &Pick { id: "test".into(), cache: true, cookies: true, history: true, downloads: true }, &["mozilla.org".into()]);
        assert_eq!((done.cache_bytes, done.cookies, done.history, done.downloads), (700, 2, 0, 0), "{:?}", done.problem);
        assert_eq!(hosts(&profile.join("cookies.sqlite"), "moz_cookies", "host"), [".mozilla.org", "addons.mozilla.org"]);
        for name in precious {
            assert_eq!(std::fs::read(profile.join(name)).unwrap(), format!("{name} as the user left it").into_bytes(), "{name} was changed");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_edit_that_fails_halfway_changes_nothing() {
        let browser = profile("rollback");
        let db = browser.data.join(r"Default\History");
        let result = edit(&db, &["DELETE FROM urls".into(), "DELETE FROM visits WHERE no_such_column = 1".into()]);
        assert!(result.is_err());
        assert_eq!((count(&db, "urls"), count(&db, "visits")), (Some(3), Some(2)));
        // A table this browser version doesn't have is skipped, and the rest still goes.
        assert_eq!(edit(&db, &["DELETE FROM urls".into(), "DELETE FROM not_in_this_version".into(), "DELETE FROM visits".into()]), Ok(3));
        assert_eq!((count(&db, "urls"), count(&db, "visits")), (Some(0), Some(0)));
        // A database that isn't there is an error, never a new empty file.
        let missing = browser.data.join(r"Default\Nope");
        assert!(edit(&missing, &["DELETE FROM urls".into()]).is_err());
        assert!(!missing.exists());
        let _ = std::fs::remove_dir_all(&browser.data);
    }

    #[test]
    fn a_profile_in_an_awkwardly_named_folder_can_still_be_counted() {
        // Characters that mean something in the address SQLite is given.
        let browser = profile("odd #1 100% name");
        let found = look(&browser);
        assert_eq!((found.cookies, found.history, found.downloads), (Some(6), Some(3), Some(2)));
        assert_eq!(uri(Path::new(r"C:\a b\100%#1?\x")), "file:///C:/a%20b/100%25%231%3F/x");
        let _ = std::fs::remove_dir_all(&browser.data);
    }
}
