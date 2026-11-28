//! Live Machine Pulse: lightweight, stdlib-only local CPU, memory, disk,
//! battery, uptime and `zenithd` footprint readings with zero external daemons
//! and zero unsafe code.

use crate::json::{self, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const DISK_CACHE_TTL: Duration = Duration::from_secs(15);

#[derive(Clone, Debug)]
struct DiskEntry {
    mount: String,
    device: String,
    total_bytes: u64,
    used_bytes: u64,
    avail_bytes: u64,
    used_pct: u32,
}

/// Stateful sampler that tracks CPU tick deltas and caches disk readings.
#[derive(Debug)]
pub struct SysSampler {
    prev_cpu: Option<(u64, u64)>,
    last_cpu_pct: Option<f64>,
    disks: Vec<DiskEntry>,
    disks_at: Option<Instant>,
}

impl Default for SysSampler {
    fn default() -> SysSampler {
        SysSampler::new()
    }
}

impl SysSampler {
    /// Creates a sampler and captures an initial CPU tick baseline.
    pub fn new() -> SysSampler {
        SysSampler {
            prev_cpu: read_cpu_ticks(),
            last_cpu_pct: None,
            disks: Vec::new(),
            disks_at: None,
        }
    }

    /// Reads current local machine stats as JSON.
    pub fn snapshot(&mut self, safe_mode: bool) -> Value {
        let cpu_pct = self.sample_cpu_pct();
        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(1);
        let load = read_loadavg();
        let mem = read_meminfo();
        let uptime_secs = read_uptime_secs();
        let battery = read_battery();
        let rss_kib = read_self_rss_kib();
        let disks = self.cached_disks();

        let disk_vals: Vec<Value> = disks
            .iter()
            .map(|d| {
                json::obj([
                    ("mount", Value::from(d.mount.as_str())),
                    ("device", Value::from(d.device.as_str())),
                    ("totalBytes", Value::from(d.total_bytes)),
                    ("usedBytes", Value::from(d.used_bytes)),
                    ("availBytes", Value::from(d.avail_bytes)),
                    ("usedPct", Value::from(u64::from(d.used_pct))),
                ])
            })
            .collect();

        let battery_val = match battery {
            Some((pct, status)) => json::obj([
                ("percent", Value::from(u64::from(pct))),
                ("status", Value::from(status.as_str())),
            ]),
            None => Value::Null,
        };

        let mem_val = match mem {
            Some(m) => json::obj([
                ("totalKib", Value::from(m.total_kib)),
                ("usedKib", Value::from(m.used_kib)),
                ("availKib", Value::from(m.avail_kib)),
                ("usedPct", Value::Num(m.used_pct)),
                ("swapTotalKib", Value::from(m.swap_total_kib)),
                ("swapUsedKib", Value::from(m.swap_used_kib)),
            ]),
            None => Value::Null,
        };

        let load_val = match load {
            Some((l1, l5, l15)) => json::obj([
                ("one", Value::Num(round1(l1))),
                ("five", Value::Num(round1(l5))),
                ("fifteen", Value::Num(round1(l15))),
            ]),
            None => Value::Null,
        };

        json::obj([
            (
                "cpu",
                json::obj([
                    ("percent", cpu_pct.map(Value::Num).unwrap_or(Value::Null)),
                    ("cores", Value::from(u64::from(cores))),
                    ("load", load_val),
                ]),
            ),
            ("memory", mem_val),
            ("disks", Value::Arr(disk_vals)),
            ("battery", battery_val),
            (
                "uptimeSecs",
                uptime_secs.map(Value::from).unwrap_or(Value::Null),
            ),
            (
                "zenith",
                json::obj([
                    ("version", Value::from(VERSION)),
                    ("pid", Value::from(u64::from(std::process::id()))),
                    ("rssKib", rss_kib.map(Value::from).unwrap_or(Value::Null)),
                    ("safeMode", Value::Bool(safe_mode)),
                ]),
            ),
        ])
    }

    fn sample_cpu_pct(&mut self) -> Option<f64> {
        let now = read_cpu_ticks()?;
        if let Some(prev) = self.prev_cpu {
            let d_idle = now.0.saturating_sub(prev.0);
            let d_total = now.1.saturating_sub(prev.1);
            if d_total > 0 {
                let busy = d_total.saturating_sub(d_idle) as f64;
                let pct = round1((busy / d_total as f64 * 100.0).clamp(0.0, 100.0));
                self.prev_cpu = Some(now);
                self.last_cpu_pct = Some(pct);
                return Some(pct);
            }
        } else {
            self.prev_cpu = Some(now);
        }
        self.last_cpu_pct
    }

    fn cached_disks(&mut self) -> Vec<DiskEntry> {
        let fresh = self.disks_at.is_some_and(|t| t.elapsed() < DISK_CACHE_TTL);
        if !fresh {
            self.disks = read_disks();
            self.disks_at = Some(Instant::now());
        }
        self.disks.clone()
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn read_cpu_ticks() -> Option<(u64, u64)> {
    let text = fs::read_to_string("/proc/stat").ok()?;
    parse_cpu_stat(&text)
}

fn parse_cpu_stat(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let nums: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let idle = nums[3].saturating_add(*nums.get(4).unwrap_or(&0));
    let total: u64 = nums.iter().copied().sum();
    Some((idle, total))
}

fn read_loadavg() -> Option<(f64, f64, f64)> {
    let text = fs::read_to_string("/proc/loadavg").ok()?;
    let mut parts = text.split_whitespace();
    let a = parts.next()?.parse::<f64>().ok()?;
    let b = parts.next()?.parse::<f64>().ok()?;
    let c = parts.next()?.parse::<f64>().ok()?;
    Some((a, b, c))
}

#[derive(Clone, Debug, PartialEq)]
struct MemInfo {
    total_kib: u64,
    used_kib: u64,
    avail_kib: u64,
    used_pct: f64,
    swap_total_kib: u64,
    swap_used_kib: u64,
}

fn read_meminfo() -> Option<MemInfo> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    parse_meminfo(&text)
}

fn parse_meminfo(text: &str) -> Option<MemInfo> {
    let mut total = None;
    let mut avail = None;
    let mut free = None;
    let mut swap_total = 0u64;
    let mut swap_free = 0u64;
    for line in text.lines() {
        let Some((k, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(val) = rest
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<u64>().ok())
        else {
            continue;
        };
        match k {
            "MemTotal" => total = Some(val),
            "MemAvailable" => avail = Some(val),
            "MemFree" => free = Some(val),
            "SwapTotal" => swap_total = val,
            "SwapFree" => swap_free = val,
            _ => {}
        }
    }
    let total_kib = total?;
    if total_kib == 0 {
        return None;
    }
    let avail_kib = avail.or(free).unwrap_or(0).min(total_kib);
    let used_kib = total_kib.saturating_sub(avail_kib);
    let used_pct = round1((used_kib as f64 / total_kib as f64 * 100.0).clamp(0.0, 100.0));
    let swap_used_kib = swap_total.saturating_sub(swap_free);
    Some(MemInfo {
        total_kib,
        used_kib,
        avail_kib,
        used_pct,
        swap_total_kib: swap_total,
        swap_used_kib,
    })
}

fn read_uptime_secs() -> Option<u64> {
    let text = fs::read_to_string("/proc/uptime").ok()?;
    parse_uptime(&text)
}

fn parse_uptime(text: &str) -> Option<u64> {
    let first = text.split_whitespace().next()?;
    let secs = first.parse::<f64>().ok()?;
    if secs.is_finite() && secs >= 0.0 {
        Some(secs as u64)
    } else {
        None
    }
}

fn read_self_rss_kib() -> Option<u64> {
    let text = fs::read_to_string("/proc/self/status").ok()?;
    parse_rss_kib(&text)
}

fn parse_rss_kib(text: &str) -> Option<u64> {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            return rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<u64>().ok());
        }
    }
    None
}

fn read_battery() -> Option<(u32, String)> {
    let dir = Path::new("/sys/class/power_supply");
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("BAT") {
            continue;
        }
        let p = entry.path();
        let Some(cap) = fs::read_to_string(p.join("capacity"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
        else {
            continue;
        };
        let status = fs::read_to_string(p.join("status"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown".to_string());
        return Some((cap.min(100), status));
    }
    None
}

fn read_disks() -> Vec<DiskEntry> {
    if cfg!(windows) {
        return Vec::new();
    }
    let out = match Command::new("df").args(["-k", "-P", "-l"]).output() {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).to_string(),
        _ => return Vec::new(),
    };
    parse_df_output(&out)
}

fn parse_df_output(text: &str) -> Vec<DiskEntry> {
    let mut seen_devs = HashSet::new();
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 6 {
            continue;
        }
        let dev = parts[0];
        let mount = parts[5..].join(" ");
        // Only real block devices (skip tmpfs, devtmpfs, overlay, squashfs, /boot/efi noise).
        if !dev.starts_with("/dev/") || dev.contains("/loop") {
            continue;
        }
        if mount.starts_with("/boot")
            || mount == "/efi"
            || mount.starts_with("/efi/")
            || mount.starts_with("/snap")
        {
            continue;
        }
        if !seen_devs.insert(dev.to_string()) {
            continue;
        }
        let (Ok(total_k), Ok(used_k), Ok(avail_k)) = (
            parts[1].parse::<u64>(),
            parts[2].parse::<u64>(),
            parts[3].parse::<u64>(),
        ) else {
            continue;
        };
        if total_k == 0 {
            continue;
        }
        let pct = parts[4]
            .trim_end_matches('%')
            .parse::<u32>()
            .unwrap_or(((used_k.saturating_mul(100)) / total_k) as u32)
            .min(100);
        out.push(DiskEntry {
            mount,
            device: dev.to_string(),
            total_bytes: total_k.saturating_mul(1024),
            used_bytes: used_k.saturating_mul(1024),
            avail_bytes: avail_k.saturating_mul(1024),
            used_pct: pct,
        });
        if out.len() >= 6 {
            break;
        }
    }
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn parses_proc_and_df_outputs() {
        let stat = "cpu  100 10 40 800 50 0 0 0 0 0\ncpu0 50 5 20 400 25 0 0 0 0 0\n";
        assert_eq!(parse_cpu_stat(stat), Some((850, 1000)));

        let mem = "MemTotal:       16000000 kB\nMemFree:         2000000 kB\nMemAvailable:    8000000 kB\nSwapTotal:       4000000 kB\nSwapFree:        3000000 kB\n";
        let m = parse_meminfo(mem).unwrap();
        assert_eq!(m.total_kib, 16_000_000);
        assert_eq!(m.used_kib, 8_000_000);
        assert_eq!(m.used_pct, 50.0);
        assert_eq!(m.swap_used_kib, 1_000_000);

        assert_eq!(parse_uptime("12345.67 23456.78\n"), Some(12345));
        assert_eq!(
            parse_rss_kib("Name:\tzenithd\nVmRSS:\t    3456 kB\n"),
            Some(3456)
        );

        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n\
                  tmpfs 8192000 1200 8190800 1% /run\n\
                  /dev/nvme0n1p2 500000000 200000000 300000000 40% /\n\
                  /dev/nvme0n1p1 512000 64000 448000 13% /boot/efi\n\
                  /dev/sda1 1000000000 250000000 750000000 25% /mnt/archive\n";
        let disks = parse_df_output(df);
        assert_eq!(disks.len(), 2);
        assert_eq!(disks[0].mount, "/");
        assert_eq!(disks[0].used_pct, 40);
        assert_eq!(disks[1].mount, "/mnt/archive");
        assert_eq!(disks[1].used_pct, 25);
    }
}
