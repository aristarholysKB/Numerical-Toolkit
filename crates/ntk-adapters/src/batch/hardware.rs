//! Best-effort inventory. Absence of a counter means unknown, not zero capacity.
use serde_json::{json, Value};
use std::thread;

pub fn worker_limit() -> usize {
    let count = thread::available_parallelism().map_or(1, usize::from);
    #[cfg(target_os = "linux")]
    if let Some(quota) = linux::quota() {
        return count.min(quota);
    }
    count
}

fn simd() -> Vec<&'static str> {
    let mut features = Vec::new();
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    for (name, available) in [
        ("sse2", std::is_x86_feature_detected!("sse2")),
        ("avx", std::is_x86_feature_detected!("avx")),
        ("avx2", std::is_x86_feature_detected!("avx2")),
        ("avx512f", std::is_x86_feature_detected!("avx512f")),
        ("fma", std::is_x86_feature_detected!("fma")),
    ] {
        if available {
            features.push(name);
        }
    }
    #[cfg(target_arch = "aarch64")]
    if std::arch::is_aarch64_feature_detected!("neon") {
        features.push("neon");
    }
    features
}

pub fn inventory() -> Value {
    let mut result = json!({
        "os":std::env::consts::OS, "arch":std::env::consts::ARCH, "simd":simd(),
        "available_threads":worker_limit(), "compute_backends":["portable_f64","rayon_f64"],
        "gpu_compute":false, "ntk":env!("CARGO_PKG_VERSION")
    });
    #[cfg(target_os = "linux")]
    linux::discover(&mut result);
    #[cfg(windows)]
    windows::discover(&mut result);
    result
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::{collections::BTreeSet, fs, path::Path};

    pub(super) fn quota() -> Option<usize> {
        let limits = fs::read_to_string("/sys/fs/cgroup/cpu.max").ok()?;
        let mut fields = limits.split_whitespace();
        let quota = fields.next()?.parse::<usize>().ok()?;
        let period = fields.next()?.parse::<usize>().ok()?;
        Some(quota.checked_div(period)?.max(1))
    }

    fn file(path: impl AsRef<Path>) -> Option<String> {
        fs::read_to_string(path).ok().map(|s| s.trim().to_owned())
    }
    fn kib(key: &str) -> Option<u64> {
        let info = file("/proc/meminfo")?;
        info.lines()
            .find_map(|s| s.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()?
            .checked_mul(1024)
    }

    pub(super) fn discover(out: &mut Value) {
        let mut cores = BTreeSet::new();
        let mut packages = BTreeSet::new();
        let mut processors = vec![];
        for entry in fs::read_dir("/sys/devices/system/cpu")
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            let Some(id) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.strip_prefix("cpu")?.parse::<u32>().ok())
            else {
                continue;
            };
            if file(path.join("online")).as_deref() == Some("0") {
                continue;
            }
            let package = file(path.join("topology/physical_package_id"));
            let core = file(path.join("topology/core_id"));
            if let (Some(p), Some(c)) = (&package, &core) {
                packages.insert(p.clone());
                cores.insert((p.clone(), c.clone()));
            }
            processors.push(json!({"logical":id,"socket":package,"core":core}));
        }
        processors.sort_by_key(|row| row["logical"].as_u64());
        let affinity = file("/proc/self/status").and_then(|s| {
            s.lines().find_map(|line| {
                line.strip_prefix("Cpus_allowed_list:")
                    .map(|v| v.trim().to_owned())
            })
        });
        let brand = file("/proc/cpuinfo").and_then(|s| {
            s.lines().find_map(|l| {
                let (k, v) = l.split_once(':')?;
                (k.trim() == "model name").then(|| v.trim().to_owned())
            })
        });
        let mut domains = vec![];
        for node in fs::read_dir("/sys/devices/system/node")
            .into_iter()
            .flatten()
            .flatten()
        {
            if let Some(ids) = file(node.path().join("cpulist")) {
                domains.push((node.file_name().to_string_lossy().to_string(), ids));
            }
        }
        domains.sort();
        out["cpu"] = json!({"model":brand,"logical":processors.len(),"physical_cores":(!cores.is_empty()).then_some(cores.len()),
            "sockets":packages.len(),"topology":processors,"numa":domains,"affinity":affinity,"quota_threads":quota()});
        let limit = file("/sys/fs/cgroup/memory.max").and_then(|s| s.parse::<u64>().ok());
        let used = file("/sys/fs/cgroup/memory.current").and_then(|s| s.parse::<u64>().ok());
        let free = kib("MemAvailable:");
        let remaining = limit.zip(used).map(|(max, used)| max.saturating_sub(used));
        out["memory"] = json!({"physical_bytes":kib("MemTotal:"),"host_available_bytes":free,
            "limit_bytes":limit,"available_bytes":free.into_iter().chain(remaining).min()});
        let mut devices = vec![];
        for card in fs::read_dir("/sys/class/drm")
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = card.file_name().to_string_lossy().into_owned();
            if name
                .strip_prefix("card")
                .and_then(|id| id.parse::<usize>().ok())
                .is_none()
            {
                continue;
            }
            let path = card.path().join("device");
            let vram = file(path.join("mem_info_vram_total")).and_then(|s| s.parse::<u64>().ok());
            devices.push(json!({"card":name,"vendor":file(path.join("vendor")),"device":file(path.join("device")),
                "vram_bytes":vram,"device_present":Path::new("/dev/dri").join(&name).exists()}));
        }
        out["gpus"] = json!(devices);
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{path::PathBuf, process::Command};

    pub(super) fn discover(out: &mut Value) {
        let Some(root) = std::env::var_os("SystemRoot") else {
            return;
        };
        let ps = PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        // Use the OS inventory service with a fixed script, independent of the job/profile.
        let script = r#"
          $ErrorActionPreference = 'Stop'
          [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
          $chips = @(Get-CimInstance Win32_Processor)
          $os = Get-CimInstance Win32_OperatingSystem
          $video = @(Get-CimInstance Win32_VideoController | Select-Object Name, AdapterRAM)
          $numa = @(Get-CimInstance Win32_PerfFormattedData_Counters_NUMANodeMemory -ErrorAction SilentlyContinue | Where-Object Name -ne '_Total' | Select-Object -ExpandProperty Name)
          $groups = $null
          try {
            Add-Type -Namespace Ntk -Name Topology -MemberDefinition '[System.Runtime.InteropServices.DllImport("kernel32.dll")] public static extern ushort GetActiveProcessorGroupCount();'
            $groups = [Ntk.Topology]::GetActiveProcessorGroupCount()
          } catch {}
          $mask = $null
          try { $mask = [Diagnostics.Process]::GetProcessById([int]$env:NTK_INVENTORY_PID).ProcessorAffinity.ToInt64().ToString('X') } catch {}
          @{
            cpu = @{ model = $chips[0].Name; sockets = $chips.Count; topology = @($chips | Select-Object DeviceID, NumberOfCores, NumberOfLogicalProcessors)
              logical = ($chips | Measure-Object NumberOfLogicalProcessors -Sum).Sum
              physical_cores = ($chips | Measure-Object NumberOfCores -Sum).Sum
              processor_groups = $groups; numa = $numa; affinity_mask_hex = $mask }
            memory = @{ physical_bytes = 1024 * [long]$os.TotalVisibleMemorySize; host_available_bytes = 1024 * [long]$os.FreePhysicalMemory }
            gpus = $video
          } | ConvertTo-Json -Depth 5 -Compress
        "#;
        if let Ok(result) = Command::new(ps)
            .env("NTK_INVENTORY_PID", std::process::id().to_string())
            .args(["-NonInteractive", "-NoProfile", "-Command", script])
            .output()
        {
            if let Ok(Value::Object(fields)) = serde_json::from_slice(&result.stdout) {
                if let Some(map) = out.as_object_mut() {
                    map.extend(fields);
                }
            }
        }
    }
}
