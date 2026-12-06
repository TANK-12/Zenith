//! Native Rust Power & Processes app (`power`): pure-stdlib inspection of
//! laptop battery health, wattage draw, CPU thermals/frequency, power profile,
//! busiest user programs (`/proc`), and login autostart entries (`~/.config/autostart`).

use crate::json::{self, Value};
use crate::util::{json_err, json_ok, read_json_file, write_atomic};
use crate::AppContext;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_STATE_BYTES: u64 = 512 * 1024;

#[derive(Clone, Debug, Default)]
struct SavedPowerPrefs {
    target_charge_pct: u64,
    notes: String,
    undo: Option<(u64, String, String)>,
}

fn state_path(home: &Path) -> PathBuf {
    home.join("apps").join("power").join("state.json")
}

fn load_prefs(home: &Path) -> Result<SavedPowerPrefs, String> {
    let Some(v) = read_json_file(&state_path(home), MAX_STATE_BYTES)? else {
        return Ok(SavedPowerPrefs {
            target_charge_pct: 80,
            notes: String::new(),
            undo: None,
        });
    };
    let undo = v.get("undo").and_then(|u| {
        Some((
            u.u64_of("targetChargePct")?,
            u.str_of("notes").unwrap_or("").to_string(),
            u.str_of("what")?.to_string(),
        ))
    });
    Ok(SavedPowerPrefs {
        target_charge_pct: v.u64_of("targetChargePct").unwrap_or(80).clamp(50, 100),
        notes: v.str_of("notes").unwrap_or("").chars().take(600).collect(),
        undo,
    })
}

fn save_prefs(home: &Path, prefs: &SavedPowerPrefs) -> Result<(), String> {
    let undo_val = match &prefs.undo {
        Some((pct, notes, what)) => json::obj([
            ("targetChargePct", Value::from(*pct)),
            ("notes", Value::from(notes.as_str())),
            ("what", Value::from(what.as_str())),
        ]),
        None => Value::Null,
    };
    let val = json::obj([
        ("targetChargePct", Value::from(prefs.target_charge_pct)),
        ("notes", Value::from(prefs.notes.as_str())),
        ("undo", undo_val),
    ]);
    write_atomic(&state_path(home), val.to_json().as_bytes())
}

fn read_trimmed(p: &Path) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

fn read_u64_file(p: &Path) -> Option<u64> {
    read_trimmed(p)?.parse::<u64>().ok()
}

/// Reads battery and AC supply telemetry from a `sysfs` root (`/sys`).
pub fn inspect_power_supply(sys_root: &Path) -> Value {
    let ps_dir = sys_root.join("class/power_supply");
    let mut ac_online: Option<bool> = None;
    let mut batteries: Vec<Value> = Vec::new();

    if let Ok(entries) = fs::read_dir(&ps_dir) {
        let mut names: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        names.sort();
        for supply in names {
            let kind = read_trimmed(&supply.join("type")).unwrap_or_default();
            let name = supply
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if kind.eq_ignore_ascii_case("Mains")
                || name.starts_with("AC")
                || name.starts_with("ADP")
            {
                if let Some(v) = read_u64_file(&supply.join("online")) {
                    ac_online = Some(ac_online.unwrap_or(false) || v > 0);
                }
            } else if kind.eq_ignore_ascii_case("Battery") || name.starts_with("BAT") {
                let status =
                    read_trimmed(&supply.join("status")).unwrap_or_else(|| "Unknown".into());
                let capacity = read_u64_file(&supply.join("capacity"))
                    .unwrap_or(0)
                    .min(100);
                let cycles = read_u64_file(&supply.join("cycle_count"));

                let voltage_uv = read_u64_file(&supply.join("voltage_now"))
                    .or_else(|| read_u64_file(&supply.join("voltage_min_design")))
                    .unwrap_or(11_400_000);
                let energy_now_uw = read_u64_file(&supply.join("energy_now")).or_else(|| {
                    read_u64_file(&supply.join("charge_now"))
                        .map(|ua| (ua as u128 * voltage_uv as u128 / 1_000_000) as u64)
                });
                let energy_full_uw = read_u64_file(&supply.join("energy_full")).or_else(|| {
                    read_u64_file(&supply.join("charge_full"))
                        .map(|ua| (ua as u128 * voltage_uv as u128 / 1_000_000) as u64)
                });
                let energy_design_uw =
                    read_u64_file(&supply.join("energy_full_design")).or_else(|| {
                        read_u64_file(&supply.join("charge_full_design"))
                            .map(|ua| (ua as u128 * voltage_uv as u128 / 1_000_000) as u64)
                    });

                let power_uw = read_u64_file(&supply.join("power_now")).or_else(|| {
                    read_u64_file(&supply.join("current_now"))
                        .map(|ua| (ua as u128 * voltage_uv as u128 / 1_000_000) as u64)
                });

                let watts = power_uw
                    .map(|uw| ((uw as f64 / 1_000_000.0) * 10.0).round() / 10.0)
                    .unwrap_or(0.0);
                let health_pct = match (energy_full_uw, energy_design_uw) {
                    (Some(full), Some(des)) if des > 0 => {
                        Some(((full as f64 / des as f64) * 1000.0).round() / 10.0)
                    }
                    _ => None,
                };
                let hours_est = match (status.as_str(), energy_now_uw, energy_full_uw, power_uw) {
                    ("Discharging", Some(now), _, Some(p)) if p > 500_000 => {
                        Some(((now as f64 / p as f64) * 10.0).round() / 10.0)
                    }
                    ("Charging", Some(now), Some(full), Some(p)) if p > 500_000 && full > now => {
                        Some((((full - now) as f64 / p as f64) * 10.0).round() / 10.0)
                    }
                    _ => None,
                };

                batteries.push(json::obj([
                    ("name", Value::from(name.as_str())),
                    ("status", Value::from(status.as_str())),
                    ("capacityPct", Value::from(capacity)),
                    ("watts", Value::Num(watts)),
                    (
                        "healthPct",
                        health_pct.map(Value::Num).unwrap_or(Value::Null),
                    ),
                    ("cycles", cycles.map(Value::from).unwrap_or(Value::Null)),
                    (
                        "hoursRemaining",
                        hours_est.map(Value::Num).unwrap_or(Value::Null),
                    ),
                ]));
            }
        }
    }

    let profile = read_trimmed(&sys_root.join("firmware/acpi/platform_profile"))
        .unwrap_or_else(|| "balanced".into());
    let choices: Vec<Value> =
        read_trimmed(&sys_root.join("firmware/acpi/platform_profile_choices"))
            .map(|s| s.split_whitespace().map(Value::from).collect())
            .unwrap_or_else(|| {
                vec![
                    Value::from("low-power"),
                    Value::from("balanced"),
                    Value::from("performance"),
                ]
            });
    let governor = read_trimmed(&sys_root.join("devices/system/cpu/cpu0/cpufreq/scaling_governor"))
        .unwrap_or_else(|| "auto".into());

    // CPU frequencies across online cores.
    let mut freqs_mhz: Vec<u64> = Vec::new();
    if let Ok(cpus) = fs::read_dir(sys_root.join("devices/system/cpu")) {
        for entry in cpus.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if fname.starts_with("cpu")
                && fname[3..].chars().all(|c| c.is_ascii_digit())
                && fname.len() > 3
            {
                if let Some(khz) = read_u64_file(&entry.path().join("cpufreq/scaling_cur_freq")) {
                    freqs_mhz.push(khz / 1000);
                }
            }
        }
    }
    let avg_mhz = if freqs_mhz.is_empty() {
        None
    } else {
        Some(freqs_mhz.iter().sum::<u64>() / freqs_mhz.len() as u64)
    };

    // Highest thermal zone reading (millidegrees C -> C).
    let mut max_temp_c: Option<f64> = None;
    if let Ok(zones) = fs::read_dir(sys_root.join("class/thermal")) {
        for z in zones.flatten() {
            let zname = z.file_name().to_string_lossy().into_owned();
            if !zname.starts_with("thermal_zone") {
                continue;
            }
            if let Some(mc) = read_u64_file(&z.path().join("temp")) {
                let c = (mc as f64) / 1000.0;
                if (5.0..=130.0).contains(&c) {
                    max_temp_c = Some(max_temp_c.map_or(c, |prev| prev.max(c)));
                }
            }
        }
    }

    json::obj([
        (
            "acOnline",
            ac_online.map(Value::Bool).unwrap_or(Value::Null),
        ),
        ("profile", Value::from(profile.as_str())),
        ("profileChoices", Value::Arr(choices)),
        ("governor", Value::from(governor.as_str())),
        ("avgCpuMhz", avg_mhz.map(Value::from).unwrap_or(Value::Null)),
        (
            "tempC",
            max_temp_c
                .map(|c| Value::Num((c * 10.0).round() / 10.0))
                .unwrap_or(Value::Null),
        ),
        ("batteries", Value::Arr(batteries)),
    ])
}

/// Parses one `/proc/<pid>/stat` line safely even when `comm` contains spaces or `)`.
pub fn parse_proc_stat(stat_line: &str) -> Option<(String, char, u64)> {
    let open = stat_line.find('(')?;
    let close = stat_line.rfind(')')?;
    if close <= open {
        return None;
    }
    let comm = stat_line[open + 1..close].to_string();
    let rest: Vec<&str> = stat_line[close + 1..].split_whitespace().collect();
    // rest[0] = state (field 3), rest[11] = utime (field 14), rest[12] = stime (field 15)
    let state = rest.first()?.chars().next()?;
    let utime: u64 = rest.get(11)?.parse().ok()?;
    let stime: u64 = rest.get(12)?.parse().ok()?;
    Some((comm, state, utime.saturating_add(stime)))
}

/// Scans `/proc` for the busiest processes by memory and CPU ticks (never reads environ/cmdline).
pub fn inspect_processes(proc_root: &Path) -> Vec<Value> {
    #[derive(Clone)]
    struct ProcRow {
        pid: u64,
        name: String,
        state: char,
        rss_kib: u64,
        cpu_ticks: u64,
    }

    let Ok(entries) = fs::read_dir(proc_root) else {
        return Vec::new();
    };
    let mut rows: Vec<ProcRow> = Vec::new();
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(s) = fname.to_str() else {
            continue;
        };
        let Ok(pid) = s.parse::<u64>() else {
            continue;
        };
        let pdir = entry.path();
        let Some(stat_text) = read_trimmed(&pdir.join("stat")) else {
            continue;
        };
        let Some((name, state, cpu_ticks)) = parse_proc_stat(&stat_text) else {
            continue;
        };
        let mut rss_kib = 0u64;
        if let Ok(status_text) = fs::read_to_string(pdir.join("status")) {
            for line in status_text.lines() {
                if let Some(rest) = line.strip_prefix("VmRSS:") {
                    rss_kib = rest
                        .split_whitespace()
                        .next()
                        .and_then(|n| n.parse::<u64>().ok())
                        .unwrap_or(0);
                    break;
                }
            }
        }
        if rss_kib == 0 && cpu_ticks == 0 {
            continue;
        }
        rows.push(ProcRow {
            pid,
            name,
            state,
            rss_kib,
            cpu_ticks,
        });
    }

    rows.sort_by(|a, b| {
        b.rss_kib
            .cmp(&a.rss_kib)
            .then_with(|| b.cpu_ticks.cmp(&a.cpu_ticks))
    });
    rows.into_iter()
        .take(24)
        .map(|r| {
            let cpu_sec = ((r.cpu_ticks as f64 / 100.0) * 10.0).round() / 10.0;
            json::obj([
                ("pid", Value::from(r.pid)),
                ("name", Value::from(r.name.as_str())),
                ("state", Value::from(r.state.to_string().as_str())),
                ("rssBytes", Value::from(r.rss_kib.saturating_mul(1024))),
                ("cpuSeconds", Value::Num(cpu_sec)),
            ])
        })
        .collect()
}

/// Lists login autostart `.desktop` entries in `~/.config/autostart` (read-only).
pub fn inspect_autostart(user_home: &Path) -> Vec<Value> {
    let dir = user_home.join(".config/autostart");
    if fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink() || !m.is_dir()) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut items: Vec<Value> = Vec::new();
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();

    for path in paths.into_iter().take(60) {
        if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
            continue;
        }
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink() || !m.is_file()) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let mut name = String::new();
        let mut comment = String::new();
        let mut exec_bin = String::new();
        let mut enabled = true;

        for line in text.lines() {
            let t = line.trim();
            if let Some(v) = t.strip_prefix("Name=") {
                if name.is_empty() {
                    name = v.trim().chars().take(80).collect();
                }
            } else if let Some(v) = t.strip_prefix("Comment=") {
                if comment.is_empty() {
                    comment = v.trim().chars().take(140).collect();
                }
            } else if let Some(v) = t.strip_prefix("Exec=") {
                // Record executable basename only, skipping env and KEY=VALUE prefixes.
                let first = v
                    .split_whitespace()
                    .map(|w| w.trim_matches(|c| c == '"' || c == '\''))
                    .find(|w| !w.is_empty() && *w != "env" && !w.contains('='))
                    .unwrap_or("");
                exec_bin = Path::new(first)
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_else(|| first.to_string());
            } else if let Some(v) = t.strip_prefix("Hidden=") {
                if v.trim().eq_ignore_ascii_case("true") {
                    enabled = false;
                }
            } else if let Some(v) = t.strip_prefix("X-GNOME-Autostart-enabled=") {
                if v.trim().eq_ignore_ascii_case("false") {
                    enabled = false;
                }
            }
        }
        let file_id = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.is_empty() {
            name = file_id.trim_end_matches(".desktop").to_string();
        }
        items.push(json::obj([
            ("id", Value::from(file_id.as_str())),
            ("name", Value::from(name.as_str())),
            ("comment", Value::from(comment.as_str())),
            ("program", Value::from(exec_bin.as_str())),
            ("enabled", Value::Bool(enabled)),
        ]));
    }
    items
}

fn build_overview(ctx: &AppContext<'_>, prefs: &SavedPowerPrefs, what: Option<&str>) -> Value {
    let sys_root = Path::new("/sys");
    let proc_root = Path::new("/proc");
    let supply = inspect_power_supply(sys_root);
    let processes = inspect_processes(proc_root);
    let autostart = inspect_autostart(ctx.user_home);

    let mut out = json::obj([
        ("supply", supply),
        ("processes", Value::Arr(processes)),
        ("autostart", Value::Arr(autostart)),
        ("targetChargePct", Value::from(prefs.target_charge_pct)),
        ("notes", Value::from(prefs.notes.as_str())),
        ("canUndo", Value::Bool(prefs.undo.is_some())),
        (
            "undoWhat",
            match &prefs.undo {
                Some((_, _, w)) => Value::from(w.as_str()),
                None => Value::Null,
            },
        ),
    ]);
    if let Some(w) = what {
        out.set("what", Value::from(w));
    }
    out
}

/// HTTP entry point for `/api/app/power` and `/api/app/power/<subpath>`.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    _query: &str,
    body: &str,
) -> (u16, String) {
    if ctx.remote {
        return json_err(403, "Power & Processes runs only on the main machine");
    }
    let mut prefs = match load_prefs(ctx.home) {
        Ok(p) => p,
        Err(e) => return json_err(500, format!("Power preferences could not open: {e}")),
    };

    match (method, subpath) {
        ("GET", "") => json_ok(&build_overview(ctx, &prefs, None)),
        ("POST", "prefs") => {
            let Ok(v) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let next_pct = v
                .u64_of("targetChargePct")
                .unwrap_or(prefs.target_charge_pct)
                .clamp(50, 100);
            let next_notes: String = v
                .str_of("notes")
                .unwrap_or(&prefs.notes)
                .trim()
                .chars()
                .take(600)
                .collect();
            prefs.undo = Some((
                prefs.target_charge_pct,
                prefs.notes.clone(),
                format!("power target {}%", next_pct),
            ));
            prefs.target_charge_pct = next_pct;
            prefs.notes = next_notes;
            if let Err(e) = save_prefs(ctx.home, &prefs) {
                return json_err(500, e);
            }
            json_ok(&build_overview(
                ctx,
                &prefs,
                Some("Saved battery target and power note"),
            ))
        }
        ("POST", "undo") => {
            let Some((pct, notes, what)) = prefs.undo.take() else {
                return json_err(400, "nothing to undo");
            };
            prefs.target_charge_pct = pct;
            prefs.notes = notes;
            if let Err(e) = save_prefs(ctx.home, &prefs) {
                return json_err(500, e);
            }
            let msg = format!("Undone: {what}");
            json_ok(&build_overview(ctx, &prefs, Some(&msg)))
        }
        _ => json_err(404, "unknown Power route"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::now_ms;

    #[test]
    fn parses_sysfs_battery_parenthesised_proc_names_and_autostart() {
        let root = std::env::temp_dir().join(format!(
            "zenith-power-test-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&root);

        // Synthetic /sys
        let bat = root.join("sys/class/power_supply/BAT0");
        let ac = root.join("sys/class/power_supply/AC");
        let acpi = root.join("sys/firmware/acpi");
        let therm = root.join("sys/class/thermal/thermal_zone0");
        fs::create_dir_all(&bat).unwrap();
        fs::create_dir_all(&ac).unwrap();
        fs::create_dir_all(&acpi).unwrap();
        fs::create_dir_all(&therm).unwrap();

        fs::write(ac.join("type"), "Mains\n").unwrap();
        fs::write(ac.join("online"), "0\n").unwrap();
        fs::write(bat.join("type"), "Battery\n").unwrap();
        fs::write(bat.join("status"), "Discharging\n").unwrap();
        fs::write(bat.join("capacity"), "75\n").unwrap();
        fs::write(bat.join("energy_now"), "45000000\n").unwrap();
        fs::write(bat.join("energy_full"), "54000000\n").unwrap();
        fs::write(bat.join("energy_full_design"), "60000000\n").unwrap();
        fs::write(bat.join("power_now"), "15000000\n").unwrap();
        fs::write(bat.join("cycle_count"), "142\n").unwrap();
        fs::write(acpi.join("platform_profile"), "balanced\n").unwrap();
        fs::write(therm.join("temp"), "48500\n").unwrap();

        let sup = inspect_power_supply(&root.join("sys"));
        assert_eq!(sup.bool_of("acOnline"), Some(false));
        assert_eq!(sup.f64_of("tempC"), Some(48.5));
        let b0 = &sup.get("batteries").unwrap().as_array().unwrap()[0];
        assert_eq!(b0.u64_of("capacityPct"), Some(75));
        assert_eq!(b0.f64_of("watts"), Some(15.0));
        assert_eq!(b0.f64_of("healthPct"), Some(90.0));
        assert_eq!(b0.f64_of("hoursRemaining"), Some(3.0));

        // Synthetic /proc with spaces and parentheses in comm
        let p1 = root.join("proc/4242");
        fs::create_dir_all(&p1).unwrap();
        fs::write(
            p1.join("stat"),
            "4242 (Web Content (2)) S 1 4242 4242 0 -1 4194304 0 0 0 0 250 50 0 0 20 0 4 0 100 0 0\n",
        )
        .unwrap();
        fs::write(p1.join("status"), "Name:\tWeb Content\nVmRSS:\t204800 kB\n").unwrap();
        let procs = inspect_processes(&root.join("proc"));
        assert_eq!(procs.len(), 1);
        assert_eq!(procs[0].str_of("name"), Some("Web Content (2)"));
        assert_eq!(procs[0].f64_of("cpuSeconds"), Some(3.0));

        // Synthetic autostart stripping secret args from Exec=
        let auto = root.join("home/.config/autostart");
        fs::create_dir_all(&auto).unwrap();
        fs::write(
            auto.join("zenith.desktop"),
            "[Desktop Entry]\nName=Zenith Host\nExec=env API_KEY=secret /usr/local/bin/zenith --secret-arg=123\n",
        )
        .unwrap();
        let items = inspect_autostart(&root.join("home"));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].str_of("program"), Some("zenith"));

        let _ = fs::remove_dir_all(&root);
    }
}
