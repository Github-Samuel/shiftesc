//! Bytes in and out over the network, from the physical adapters only.
//!
//! Windows lists dozens of interfaces: every adapter, plus a copy for each filter driver
//! layered on it and one for each virtual switch. Reading them all costs milliseconds and
//! counts the same traffic several times. So the full list is read now and then to pick out
//! the real adapters, and each second only those are read.

use std::ffi::c_void;
use std::time::{Duration, Instant};

/// MIB_IF_ROW2 is 1352 bytes; these are the fields used, by where they sit in it.
const ROW_BYTES: usize = 1352;
const FLAGS: usize = 1152;
const CONNECTED: usize = 1164;
const BYTES_IN: usize = 1208;
const BYTES_OUT: usize = 1280;
/// How often to look for adapters that were plugged in or removed.
const RELIST: Duration = Duration::from_secs(30);

type Row = [u64; ROW_BYTES / 8];

#[link(name = "iphlpapi")]
extern "system" {
    fn GetIfTable2(table: *mut *mut c_void) -> u32;
    fn GetIfEntry2(row: *mut Row) -> u32;
    fn FreeMibTable(table: *mut c_void);
}

fn field<T: Copy>(row: &Row, offset: usize) -> T {
    unsafe { (row.as_ptr() as *const u8).add(offset).cast::<T>().read_unaligned() }
}

/// A real adapter that is plugged in: hardware, and not a filter driver's copy of one.
fn physical(row: &Row) -> bool {
    let flags: u8 = field(row, FLAGS);
    flags & 1 != 0 && flags & 2 == 0 && field::<u32>(row, CONNECTED) == 1
}

pub struct Net {
    /// One row per adapter, holding the ids Windows needs to read it again.
    adapters: Vec<Row>,
    listed: Option<Instant>,
    last: Option<(u64, u64)>,
}

impl Net {
    pub fn new() -> Self {
        Self { adapters: Vec::new(), listed: None, last: None }
    }

    fn list(&mut self) {
        let mut table: *mut c_void = std::ptr::null_mut();
        if unsafe { GetIfTable2(&mut table) } != 0 || table.is_null() {
            return;
        }
        let count = unsafe { (table as *const u32).read() } as usize;
        // The rows start after the count, aligned to eight bytes.
        let rows = unsafe { std::slice::from_raw_parts((table as *const u8).add(8) as *const Row, count) };
        let found: Vec<Row> = rows.iter().filter(|row| physical(row)).copied().collect();
        unsafe { FreeMibTable(table) };
        let same = found.len() == self.adapters.len() && found.iter().zip(&self.adapters).all(|(a, b)| a[0] == b[0]);
        if !same {
            // Totals of a different set of adapters can't be compared with the last ones.
            self.last = None;
            self.adapters = found;
        }
    }

    /// Bytes received and sent since the last call.
    pub fn since_last(&mut self) -> (u64, u64) {
        if self.listed.is_none_or(|at| at.elapsed() >= RELIST) {
            self.list();
            self.listed = Some(Instant::now());
        }
        let (mut down, mut up) = (0u64, 0u64);
        for adapter in &mut self.adapters {
            if unsafe { GetIfEntry2(adapter) } == 0 {
                down += field::<u64>(adapter, BYTES_IN);
                up += field::<u64>(adapter, BYTES_OUT);
            }
        }
        let before = self.last.replace((down, up));
        match before {
            Some((d, u)) => (down.saturating_sub(d), up.saturating_sub(u)),
            None => (0, 0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_an_adapter_and_counts() {
        let mut net = Net::new();
        assert_eq!(net.since_last(), (0, 0));
        assert!(!net.adapters.is_empty(), "no connected physical adapter found");
        let names: Vec<String> = net
            .adapters
            .iter()
            .map(|row| {
                let text: Vec<u16> = (0..256).map(|i| field::<u16>(row, 542 + i * 2)).take_while(|c| *c != 0).collect();
                String::from_utf16_lossy(&text)
            })
            .collect();
        println!("adapters: {names:?}");
        let totals = net.last.unwrap();
        println!("totals so far: {} MB in, {} MB out", totals.0 >> 20, totals.1 >> 20);
        assert!(totals.0 > 0);
        // What the previous reader would have summed, for comparison.
        let all = sysinfo::Networks::new_with_refreshed_list();
        let summed: u64 = all.values().map(|data| data.total_received()).sum();
        println!("every interface summed: {} MB in over {} interfaces", summed >> 20, all.len());
    }
}
