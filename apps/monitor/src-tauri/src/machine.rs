//! What the machine is: its name, processor, graphics card and drives.

use crate::gpu;
use serde::Serialize;
use sysinfo::{Disks, System};

#[derive(Serialize)]
pub struct Machine {
    host: String,
    os: String,
    cpu: String,
    cores: usize,
    threads: usize,
    boot: u64,
    /// The graphics card's name, empty when there isn't one.
    gpu: String,
    disks: Vec<DiskInfo>,
}

#[derive(Serialize)]
pub struct DiskInfo {
    mount: String,
    name: String,
    total: u64,
    free: u64,
}

#[tauri::command(async)]
pub fn disks() -> Vec<DiskInfo> {
    Disks::new_with_refreshed_list()
        .iter()
        .map(|d| DiskInfo {
            mount: d.mount_point().to_string_lossy().into_owned(),
            name: d.name().to_string_lossy().into_owned(),
            total: d.total_space(),
            free: d.available_space(),
        })
        .collect()
}

#[tauri::command(async)]
pub fn machine() -> Machine {
    let mut sys = System::new();
    sys.refresh_cpu_all();
    Machine {
        host: System::host_name().unwrap_or_default(),
        os: System::long_os_version().unwrap_or_default(),
        cpu: sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default(),
        cores: sys.physical_core_count().unwrap_or(0),
        threads: sys.cpus().len(),
        boot: System::boot_time(),
        gpu: gpu::card().0,
        disks: disks(),
    }
}
