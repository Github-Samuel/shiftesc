//! What the window asks to be done to a process or its file: ending it, showing where it is.

use crate::sampler::Control;
use crate::system::may_touch;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use tauri::State;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn terminate(pid: u32) -> Result<(), String> {
    if crate::system::critical(pid) {
        return Err("Windows would stop with it".into());
    }
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, false, pid).map_err(|e| e.message())?;
        let result = TerminateProcess(handle, 1).map_err(|e| e.message());
        let _ = CloseHandle(handle);
        result
    }
}

/// Every process to end for `pids`: with `tree`, each one's descendants too, children
/// before their parents so nothing is left to restart what was just ended. `parents` gives
/// each process's parent id and start time. Windows reuses ids, so a process only counts as
/// a child when it started after the one its parent id now names.
fn targets(pids: Vec<u32>, tree: bool, parents: &std::collections::HashMap<u32, (u32, u64)>) -> Vec<u32> {
    if !tree {
        return pids;
    }
    let mut found: Vec<u32> = Vec::new();
    let mut stack = pids;
    while let Some(pid) = stack.pop() {
        if found.contains(&pid) {
            continue;
        }
        found.push(pid);
        let started = parents.get(&pid).map(|(_, created)| *created).unwrap_or(0);
        stack.extend(parents.iter().filter(|(_, (parent, created))| *parent == pid && *created >= started).map(|(child, _)| *child));
    }
    found.reverse();
    found
}

/// Ends each process. With `tree`, ends everything it started first.
#[tauri::command(async)]
pub fn end_processes(ctl: State<Arc<Control>>, pids: Vec<u32>, tree: bool) -> Result<u32, String> {
    let parents = if tree { ctl.parents.lock().unwrap().clone() } else { Default::default() };
    let (mut ended, mut first_error) = (0u32, None);
    for pid in targets(pids, tree, &parents).into_iter().filter(|p| may_touch(*p)) {
        match terminate(pid) {
            Ok(()) => ended += 1,
            Err(e) => first_error = first_error.or(Some(e)),
        }
    }
    match (ended, first_error) {
        (0, Some(e)) => Err(e),
        (0, None) => Err("it is part of Windows".into()),
        _ => Ok(ended),
    }
}

/// A path the window may ask to have shown: a full path to something that exists. The window
/// only ever sends paths this app gave it, so anything else is refused, not passed on.
fn real_path(path: &str) -> Result<&Path, String> {
    let file = Path::new(path);
    if file.is_absolute() && file.exists() {
        Ok(file)
    } else {
        Err("that file is no longer there".into())
    }
}

/// Opens Explorer with the file selected.
#[tauri::command]
pub fn reveal(path: String) -> Result<(), String> {
    let file = real_path(&path)?;
    Command::new("explorer.exe").arg(format!("/select,{}", file.display())).creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn show_properties(path: String) -> Result<(), String> {
    real_path(&path)?;
    let file = HSTRING::from(path.as_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        lpVerb: w!("properties"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| e.message())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn a_tree_ends_children_before_parents() {
        // 10 started 20 and 30; 20 started 40. 99 is unrelated.
        let parents: HashMap<u32, (u32, u64)> = [(10, (1, 100)), (20, (10, 110)), (30, (10, 120)), (40, (20, 130)), (99, (1, 50))].into();
        let order = targets(vec![10], true, &parents);
        assert_eq!(order.len(), 4);
        assert!(!order.contains(&99));
        let at = |pid: u32| order.iter().position(|p| *p == pid).unwrap();
        assert!(at(40) < at(20));
        assert!(at(20) < at(10));
        assert!(at(30) < at(10));
    }

    #[test]
    fn without_tree_only_what_was_asked() {
        let parents: HashMap<u32, (u32, u64)> = [(20, (10, 5))].into();
        assert_eq!(targets(vec![10], false, &parents), vec![10]);
    }

    #[test]
    fn a_loop_in_the_parent_table_ends() {
        // Windows reuses pids, so a stale parent can point back down the tree.
        let parents: HashMap<u32, (u32, u64)> = [(10, (20, 7)), (20, (10, 7))].into();
        let mut order = targets(vec![10], true, &parents);
        order.sort();
        assert_eq!(order, vec![10, 20]);
    }

    #[test]
    fn a_reused_id_does_not_adopt_older_processes() {
        // 50 started long ago under a parent with id 10 that has since ended. A new process
        // was then given id 10. Ending 10's tree must not take 50 with it, but does take 60.
        let parents: HashMap<u32, (u32, u64)> = [(10, (1, 900)), (50, (10, 100)), (60, (10, 950))].into();
        let mut order = targets(vec![10], true, &parents);
        order.sort();
        assert_eq!(order, vec![10, 60]);
    }

    #[test]
    fn only_real_full_paths_are_shown() {
        assert!(real_path("notepad.exe").is_err());
        assert!(real_path(r"C:\no\such\file-shiftesc-test.exe").is_err());
        assert!(real_path("").is_err());
        let me = std::env::current_exe().unwrap();
        assert!(real_path(&me.to_string_lossy()).is_ok());
    }
}
