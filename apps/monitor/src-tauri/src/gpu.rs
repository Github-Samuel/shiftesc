//! Graphics card readings: how busy it is and how much of its memory is used, overall and
//! per process, from the same performance counters Task Manager reads. Temperature, fan and
//! power come from NVIDIA's driver library when one is installed.

use crate::ffi::*;
use serde::Serialize;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

/// Each process's share of the card: percent busy and bytes of its memory, by pid.
pub type PerProcess = HashMap<u32, (f32, u64)>;
/// The two shapes of NVML call used here: a reading from one of a device's sensors, and a
/// single value of the device.
type ReadSensor = unsafe extern "C" fn(HANDLE, u32, *mut u32) -> u32;
type ReadValue = unsafe extern "C" fn(HANDLE, *mut u32) -> u32;

const PDH_FMT_DOUBLE: u32 = 0x200;
const PDH_FMT_LARGE: u32 = 0x400;
const PDH_MORE_DATA: u32 = 0x8000_07D2;
const DISPLAY_CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

#[derive(Serialize, Clone, Copy, Default)]
pub struct Sensors {
    /// Degrees Celsius.
    pub temp: f32,
    /// Percent of full speed.
    pub fan: f32,
    /// Watts.
    pub power: f32,
}

#[derive(Serialize, Clone, Default)]
pub struct GpuSample {
    /// Busiest engine, 0-100.
    pub usage: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub sensors: Option<Sensors>,
}

/// The card's name and memory, read once from the driver's registry entry.
pub fn card() -> (String, u64) {
    let mut best = (String::new(), 0u64);
    let Ok(class) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(DISPLAY_CLASS) else { return best };
    for key in class.enum_keys().flatten().filter_map(|name| class.open_subkey(name).ok()) {
        let name: String = key.get_value("DriverDesc").unwrap_or_default();
        let mem: u64 = key.get_value("HardwareInformation.qwMemorySize").unwrap_or(0);
        if !name.is_empty() && (mem > best.1 || best.0.is_empty()) {
            best = (name, mem);
        }
    }
    best
}

pub struct Gpu {
    query: HANDLE,
    engines: HANDLE,
    process_mem: HANDLE,
    adapter_mem: HANDLE,
    mem_total: u64,
    nvml: Option<Nvml>,
}

fn counter(query: HANDLE, path: &str) -> HANDLE {
    let mut handle = null_mut();
    unsafe { PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, &mut handle) };
    handle
}

/// Every instance of a wildcard counter with its value, as raw bits.
fn instances(counter: HANDLE, format: u32) -> Vec<(String, i64)> {
    if counter.is_null() {
        return Vec::new();
    }
    let (mut size, mut count) = (0u32, 0u32);
    if unsafe { PdhGetFormattedCounterArrayW(counter, format, &mut size, &mut count, null_mut()) } != PDH_MORE_DATA {
        return Vec::new();
    }
    // u64s keep the buffer aligned for the items; the names follow them in the same block.
    let mut buffer = vec![0u64; size as usize / 8 + 1];
    let items = buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    if unsafe { PdhGetFormattedCounterArrayW(counter, format, &mut size, &mut count, items) } != 0 {
        return Vec::new();
    }
    (0..count as usize)
        .map(|i| unsafe {
            let item = &*items.add(i);
            (from_wide(item.name), item.value.large)
        })
        .collect()
}

fn pid_of(instance: &str) -> Option<u32> {
    instance.strip_prefix("pid_")?.split('_').next()?.parse().ok()
}

impl Gpu {
    pub fn open() -> Self {
        let mut query = null_mut();
        unsafe { PdhOpenQueryW(null(), 0, &mut query) };
        Self {
            query,
            engines: counter(query, r"\GPU Engine(*)\Utilization Percentage"),
            process_mem: counter(query, r"\GPU Process Memory(*)\Dedicated Usage"),
            adapter_mem: counter(query, r"\GPU Adapter Memory(*)\Dedicated Usage"),
            mem_total: card().1,
            nvml: Nvml::open(),
        }
    }

    /// The card as a whole, and each process's share as (percent busy, bytes of its memory).
    pub fn read(&self) -> Option<(GpuSample, PerProcess)> {
        if self.engines.is_null() || unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        // A process can use several engines (3D, video decode, copy). Like Task Manager,
        // count the busiest kind rather than adding kinds together.
        let mut by_kind: HashMap<String, f64> = HashMap::new();
        let mut by_pid_kind: HashMap<(u32, String), f64> = HashMap::new();
        for (name, bits) in instances(self.engines, PDH_FMT_DOUBLE) {
            let value = f64::from_bits(bits as u64);
            let kind = name.rsplit("engtype_").next().unwrap_or_default().to_string();
            *by_kind.entry(kind.clone()).or_default() += value;
            if let Some(pid) = pid_of(&name) {
                *by_pid_kind.entry((pid, kind)).or_default() += value;
            }
        }
        let mut per_pid: HashMap<u32, (f32, u64)> = HashMap::new();
        for ((pid, _), value) in by_pid_kind {
            let entry = per_pid.entry(pid).or_default();
            entry.0 = entry.0.max(value.min(100.0) as f32);
        }
        for (name, bytes) in instances(self.process_mem, PDH_FMT_LARGE) {
            if let Some(pid) = pid_of(&name) {
                per_pid.entry(pid).or_default().1 += bytes.max(0) as u64;
            }
        }
        let mem_used = instances(self.adapter_mem, PDH_FMT_LARGE).iter().map(|(_, b)| (*b).max(0) as u64).max().unwrap_or(0);
        let sample = GpuSample {
            usage: by_kind.values().fold(0.0f64, |m, v| m.max(*v)).min(100.0) as f32,
            mem_used,
            mem_total: self.mem_total,
            sensors: self.nvml.as_ref().and_then(Nvml::read),
        };
        Some((sample, per_pid))
    }
}

/// NVIDIA's management library, loaded from the driver when there is one. Reading sensors
/// through it costs microseconds, where running `nvidia-smi` starts a whole process.
struct Nvml {
    device: HANDLE,
    temperature: ReadSensor,
    fan: ReadValue,
    power: ReadValue,
}

impl Nvml {
    fn open() -> Option<Self> {
        unsafe {
            // From System32 only, where the driver installs it. By bare name Windows would also
            // look through PATH, which holds folders any program can write to.
            const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
            let library = LoadLibraryExW(wide("nvml.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return None;
            }
            let find = |name: &[u8]| {
                let address = GetProcAddress(library, name.as_ptr());
                (!address.is_null()).then_some(address)
            };
            let init: unsafe extern "C" fn() -> u32 = std::mem::transmute(find(b"nvmlInit_v2\0")?);
            let by_index: unsafe extern "C" fn(u32, *mut HANDLE) -> u32 = std::mem::transmute(find(b"nvmlDeviceGetHandleByIndex_v2\0")?);
            let mut device = null_mut();
            if init() != 0 || by_index(0, &mut device) != 0 {
                return None;
            }
            Some(Self {
                device,
                temperature: std::mem::transmute::<*const std::ffi::c_void, ReadSensor>(find(b"nvmlDeviceGetTemperature\0")?),
                fan: std::mem::transmute::<*const std::ffi::c_void, ReadValue>(find(b"nvmlDeviceGetFanSpeed\0")?),
                power: std::mem::transmute::<*const std::ffi::c_void, ReadValue>(find(b"nvmlDeviceGetPowerUsage\0")?),
            })
        }
    }

    fn read(&self) -> Option<Sensors> {
        let (mut temp, mut fan, mut milliwatts) = (0u32, 0u32, 0u32);
        unsafe {
            // Sensor 0 is the graphics chip itself.
            if (self.temperature)(self.device, 0, &mut temp) != 0 {
                return None;
            }
            // Some cards report no fan or power reading; those stay at zero.
            (self.fan)(self.device, &mut fan);
            (self.power)(self.device, &mut milliwatts);
        }
        Some(Sensors { temp: temp as f32, fan: fan as f32, power: milliwatts as f32 / 1000.0 })
    }
}
