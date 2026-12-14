//! The process list, read with one system call per sample.
//!
//! `NtQuerySystemInformation` hands back every process with its memory, processor time, disk
//! totals and thread count in a single buffer, so nothing is opened per process. Only a
//! process seen for the first time costs more: its name is copied and its file path looked up.

use crate::ffi::*;
use std::collections::HashMap;
use std::ffi::c_void;

const SYSTEM_PROCESS_INFORMATION: i32 = 5;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

// Offsets into SYSTEM_PROCESS_INFORMATION on 64-bit Windows.
const NEXT_ENTRY: usize = 0;
const THREADS: usize = 4;
const CREATE_TIME: usize = 32;
const USER_TIME: usize = 40;
const KERNEL_TIME: usize = 48;
const NAME_LENGTH: usize = 56;
const NAME_BUFFER: usize = 64;
const PID: usize = 80;
const PARENT_PID: usize = 88;
const WORKING_SET: usize = 144;
const READ_BYTES: usize = 232;
const WRITE_BYTES: usize = 240;

/// One process in one sample.
pub struct Row {
    pub pid: u32,
    pub parent: u32,
    /// When it started, as Windows counts time. Tells it apart from an earlier process with the same id.
    pub created: u64,
    /// Share of the whole machine, 0-100.
    pub cpu: f32,
    /// Physical memory the process holds right now (its working set).
    pub mem: u64,
    /// Bytes per second.
    pub read: u64,
    pub write: u64,
    pub threads: u32,
}

struct Known {
    /// Tells a new process apart from an old one whose id Windows reused.
    created: u64,
    name: String,
    exe: String,
    cpu_time: u64,
    read: u64,
    write: u64,
    /// The interface has been told this process's name and path.
    sent: bool,
    seen: u64,
}

#[derive(Default)]
pub struct Tracker {
    buffer: Vec<u64>,
    known: HashMap<u32, Known>,
    tick: u64,
}

unsafe fn read<T: Copy>(entry: *const u8, offset: usize) -> T {
    (entry.add(offset) as *const T).read_unaligned()
}

fn exe_path(pid: u32) -> String {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return String::new();
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return String::new();
        }
        String::from_utf16_lossy(&path[..len as usize])
    }
}

impl Tracker {
    /// Reads every process. `seconds` is the time since the last call and `cores` the number
    /// of logical processors, which turn the running totals into rates.
    pub fn refresh(&mut self, seconds: f64, cores: f32) -> Vec<Row> {
        if self.buffer.is_empty() {
            self.buffer.resize(64 * 1024, 0);
        }
        loop {
            let mut needed = 0u32;
            let size = (self.buffer.len() * 8) as u32;
            let status = unsafe { NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, self.buffer.as_mut_ptr() as *mut c_void, size, &mut needed) };
            if status == STATUS_INFO_LENGTH_MISMATCH {
                // Room to spare, because processes start between the two calls.
                self.buffer.resize((needed as usize + 64 * 1024) / 8, 0);
                continue;
            }
            if status < 0 {
                return Vec::new();
            }
            break;
        }

        self.tick += 1;
        let mut rows = Vec::with_capacity(self.known.len() + 16);
        let mut entry = self.buffer.as_ptr() as *const u8;
        loop {
            let (next, pid): (u32, usize) = unsafe { (read(entry, NEXT_ENTRY), read(entry, PID)) };
            let pid = pid as u32;
            // Pid 0 is the idle "process": its time is the processor doing nothing.
            if pid != 0 {
                let created: u64 = unsafe { read(entry, CREATE_TIME) };
                let cpu_time = unsafe { read::<u64>(entry, USER_TIME) + read::<u64>(entry, KERNEL_TIME) };
                let (read_total, write_total): (u64, u64) = unsafe { (read(entry, READ_BYTES), read(entry, WRITE_BYTES)) };
                let fresh = self.known.get(&pid).is_none_or(|k| k.created != created);
                if fresh {
                    let name = unsafe {
                        let len: u16 = read(entry, NAME_LENGTH);
                        let text: *const u16 = read(entry, NAME_BUFFER);
                        if text.is_null() {
                            String::new()
                        } else {
                            String::from_utf16_lossy(std::slice::from_raw_parts(text, len as usize / 2))
                        }
                    };
                    self.known.insert(pid, Known { created, name, exe: exe_path(pid), cpu_time, read: read_total, write: write_total, sent: false, seen: 0 });
                }
                let known = self.known.get_mut(&pid).unwrap();
                let rate = |now: u64, before: u64| (now.saturating_sub(before) as f64 / seconds) as u64;
                rows.push(Row {
                    pid,
                    created,
                    parent: unsafe { read::<usize>(entry, PARENT_PID) } as u32,
                    // Processor time is counted in 100-nanosecond steps.
                    cpu: (cpu_time.saturating_sub(known.cpu_time) as f64 / (seconds * 1e7) * 100.0 / cores as f64) as f32,
                    mem: unsafe { read::<usize>(entry, WORKING_SET) } as u64,
                    read: rate(read_total, known.read),
                    write: rate(write_total, known.write),
                    threads: unsafe { read(entry, THREADS) },
                });
                known.cpu_time = cpu_time;
                known.read = read_total;
                known.write = write_total;
                known.seen = self.tick;
            }
            if next == 0 {
                break;
            }
            entry = unsafe { entry.add(next as usize) };
        }
        let tick = self.tick;
        self.known.retain(|_, k| k.seen == tick);
        rows
    }

    pub fn name(&self, pid: u32) -> &str {
        self.known.get(&pid).map(|k| k.name.as_str()).unwrap_or_default()
    }

    /// Name and path of every process the interface hasn't been told about yet.
    pub fn unsent(&mut self) -> Vec<(u32, String, String)> {
        let mut out = Vec::new();
        for (pid, known) in self.known.iter_mut().filter(|(_, k)| !k.sent) {
            known.sent = true;
            out.push((*pid, known.name.clone(), known.exe.clone()));
        }
        out
    }

    /// Makes the next `unsent` name everything again, for an interface that just (re)loaded.
    pub fn forget_sent(&mut self) {
        for known in self.known.values_mut() {
            known.sent = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str, sent: bool) -> Known {
        Known { created: 1, name: name.into(), exe: format!(r"C:\Apps\{name}"), cpu_time: 0, read: 0, write: 0, sent, seen: 0 }
    }

    #[test]
    fn each_process_is_named_to_the_interface_once() {
        let mut tracker = Tracker::default();
        tracker.known.insert(10, known("new.exe", false));
        tracker.known.insert(20, known("told.exe", true));
        assert_eq!(tracker.unsent(), [(10, "new.exe".to_string(), r"C:\Apps\new.exe".to_string())]);
        assert!(tracker.unsent().is_empty());
        // An interface that reloaded has forgotten them all.
        tracker.forget_sent();
        let mut again = tracker.unsent();
        again.sort();
        assert_eq!(again.iter().map(|(pid, name, _)| (*pid, name.as_str())).collect::<Vec<_>>(), [(10, "new.exe"), (20, "told.exe")]);
        assert_eq!((tracker.name(20), tracker.name(999)), ("told.exe", ""));
    }

    #[test]
    fn this_process_is_in_the_list_under_its_own_name() {
        // Reading the list changes nothing on the machine.
        let mut tracker = Tracker::default();
        let rows = tracker.refresh(1.0, 8.0);
        let me = rows.iter().find(|row| row.pid == std::process::id()).expect("the test's own process is missing");
        assert!(me.mem > 0 && me.threads >= 1);
        // Seen for the first time there is nothing to compare with, so no rates yet.
        assert_eq!((me.cpu, me.read, me.write), (0.0, 0, 0));
        assert!(rows.iter().all(|row| row.pid != 0), "the idle process is not a process");
        assert!(tracker.name(me.pid).to_lowercase().starts_with("shiftesc"), "{}", tracker.name(me.pid));
        let told = tracker.unsent();
        assert_eq!(told.len(), rows.len());
        let mine = told.iter().find(|(pid, _, _)| *pid == me.pid).unwrap();
        assert!(mine.2.to_lowercase().ends_with(".exe") && std::path::Path::new(&mine.2).is_file(), "{}", mine.2);

        // A second reading names nobody twice and gives rates that make sense.
        let rows = tracker.refresh(1.0, 8.0);
        let me = rows.iter().find(|row| row.pid == std::process::id()).unwrap();
        assert!((0.0..=100.0).contains(&me.cpu), "{}", me.cpu);
        assert!(tracker.unsent().iter().all(|(pid, _, _)| *pid != me.pid));
        assert_eq!(tracker.known.len(), rows.len());
    }
}
