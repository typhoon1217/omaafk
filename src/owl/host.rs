//! The android.* sources answered from Linux, in the shapes the launcher gives them (a Rust port of
//! the Quickshell runtime's owl-source): system, network, volume and modes. android.battery and
//! android.device are read in mod.rs.

use serde_json::{Value as J, json};
use std::path::Path;
use std::process::Command;

fn read(p: impl AsRef<Path>) -> String {
    std::fs::read_to_string(p).map(|s| s.trim().to_owned()).unwrap_or_default()
}

fn out(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

fn opt(s: String) -> J {
    if s.is_empty() { J::Null } else { J::String(s) }
}

fn meminfo(key: &str) -> Option<u64> {
    read("/proc/meminfo")
        .lines()
        .find(|l| l.starts_with(key) && l[key.len()..].starts_with(':'))
        .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map(|kb| kb * 1024)
}

fn home() -> std::path::PathBuf {
    super::home()
}

/// One of system, network, volume, modes as JSON text; anything else is null
pub fn answer(what: &str) -> String {
    let v = match what {
        "system" => system(),
        "network" => network(),
        "volume" => volume(),
        "modes" => modes(),
        _ => J::Null,
    };
    v.to_string()
}

fn system() -> J {
    let total = meminfo("MemTotal");
    let avail = meminfo("MemAvailable");
    let used = total.zip(avail).map(|(t, a)| t.saturating_sub(a));
    let (st_total, st_used) = statvfs("/");
    let uptime = read("/proc/uptime").split('.').next().and_then(|s| s.parse::<u64>().ok());
    let cpuinfo = read("/proc/cpuinfo");
    let cores = cpuinfo.lines().filter(|l| l.starts_with("processor")).count();
    let hardware = cpuinfo
        .lines()
        .find(|l| l.starts_with("Hardware") || l.starts_with("model name"))
        .and_then(|l| l.split_once(':'))
        .map(|(_, v)| v.trim().to_owned())
        .unwrap_or_default();
    let mut mhz = 0u64;
    if let Ok(rd) = std::fs::read_dir("/sys/devices/system/cpu") {
        for e in rd.flatten() {
            let f = e.path().join("cpufreq/cpuinfo_max_freq");
            if let Ok(v) = read(f).parse::<u64>() {
                mhz = mhz.max(v / 1000);
            }
        }
    }
    let mut apps = 0;
    for d in [std::path::PathBuf::from("/usr/share/applications"), home().join(".local/share/applications")] {
        apps += std::fs::read_dir(d)
            .map(|rd| rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "desktop")).count())
            .unwrap_or(0);
    }
    let theme = read(home().join(".local/state/omarchy/current/theme.name"));
    let display = display();
    let tz = std::fs::read_link("/etc/localtime")
        .ok()
        .map(|p| p.to_string_lossy().split("zoneinfo/").last().unwrap_or("").to_owned())
        .unwrap_or_default();
    let locale = std::env::var("LC_ALL")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default();
    let locale = locale.split('.').next().unwrap_or("").to_owned();
    json!({
        "memory": {"used": used, "total": total},
        "storage": {"used": st_used, "total": st_total},
        "display": display,
        "kernel": opt(read("/proc/sys/kernel/osrelease")),
        "uptime": uptime,
        "apps": apps,
        "theme": opt(theme),
        "cpu": {"soc": "", "hardware": opt(hardware), "maker": "", "cores": cores,
                "abi": opt(out("uname", &["-m"])), "maxMhz": if mhz > 0 { Some(mhz) } else { None }},
        "launcher": opt(format!("omaafk {}", env!("CARGO_PKG_VERSION"))),
        "codename": null, "build": null, "patch": null,
        "locale": opt(locale),
        "timezone": opt(tz),
        "linux": linux(),
    })
}

fn statvfs(path: &str) -> (Option<u64>, Option<u64>) {
    let Ok(c) = std::ffi::CString::new(path) else { return (None, None) };
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: c is a valid C string and s a properly sized out-parameter
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return (None, None);
    }
    let f = s.f_frsize;
    let total = s.f_blocks * f;
    let used = s.f_blocks.saturating_sub(s.f_bfree) * f;
    (Some(total), Some(used))
}

/// The first monitor as Hyprland drives it
fn display() -> J {
    let mons: J = serde_json::from_str(&out("hyprctl", &["monitors", "-j"])).unwrap_or(J::Null);
    let Some(m) = mons.as_array().and_then(|a| a.first()) else { return J::Null };
    json!({
        "width": m["width"].as_u64(),
        "height": m["height"].as_u64(),
        "hz": m["refreshRate"].as_f64().map(|r| r.round() as u64),
        "dpi": null,
    })
}

/// An installed package's version from pacman's database: "hyprland-0.56.2-4" gives 0.56.2 (full: 0.56.2-4)
fn pkg_version(name: &str, full: bool) -> String {
    let Ok(rd) = std::fs::read_dir("/var/lib/pacman/local") else { return String::new() };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if let Some(v) = n.strip_prefix(name).and_then(|r| r.strip_prefix('-'))
            && v.starts_with(|c: char| c.is_ascii_digit())
            && v.matches('-').count() == 1
        {
            return if full { v.to_owned() } else { v.rsplit_once('-').map(|(a, _)| a).unwrap_or(v).to_owned() };
        }
    }
    String::new()
}

fn os_release(key: &str) -> String {
    read("/etc/os-release")
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}=")).map(|v| v.trim_matches('"').to_owned()))
        .unwrap_or_default()
}

fn linux() -> J {
    let db = Path::new("/var/lib/pacman/local");
    let Ok(rd) = std::fs::read_dir(db) else { return J::Null };
    let dirs: Vec<_> = rd.flatten().filter(|e| e.path().is_dir()).collect();
    let pkgs = dirs.len();
    // a dependency's desc has %REASON% then 1
    let deps = dirs
        .iter()
        .filter(|e| {
            let d = read(e.path().join("desc"));
            let mut it = d.lines();
            while let Some(l) = it.next() {
                if l == "%REASON%" {
                    return it.next() == Some("1");
                }
            }
            false
        })
        .count();
    let upgraded = std::fs::read("/var/log/pacman.log")
        .ok()
        .and_then(|b| {
            let s = String::from_utf8_lossy(&b);
            s.lines()
                .rev()
                .find(|l| l.contains("starting full system upgrade"))
                .map(|l| l.chars().skip(1).take(10).collect())
        })
        .unwrap_or_default();
    let sh = std::env::var("SHELL").unwrap_or_default();
    let sh = sh.rsplit('/').next().unwrap_or("").to_owned();
    let mut release = pkg_version("omarchy", true);
    if release.is_empty() {
        release = os_release("VERSION_ID");
    }
    let wm = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let wm = wm.split(':').next().unwrap_or("").to_owned();
    let wm = match pkg_version(&wm.to_lowercase(), false) {
        v if !v.is_empty() && !wm.is_empty() => format!("{wm} {v}"),
        _ => wm,
    };
    let swap = match (meminfo("SwapTotal"), meminfo("SwapFree")) {
        (Some(t), Some(f)) if t > 0 => json!({"used": t - f, "total": t}),
        _ => J::Null,
    };
    let os = match os_release("PRETTY_NAME") {
        s if s.is_empty() => os_release("NAME"),
        s => s,
    };
    json!({
        "os": opt(os),
        "pkgs": pkgs,
        "explicit": pkgs - deps,
        "shell": opt(sh),
        "upgraded": opt(upgraded),
        "user": opt(std::env::var("USER").unwrap_or_default()),
        "host": opt(read("/proc/sys/kernel/hostname")),
        "version": opt(release),
        "gpu": opt(gpu()),
        "wm": opt(wm),
        "swap": swap,
    })
}

/// The first graphics card by maker and PCI device name (pci.ids' bracketed short form where it has one)
fn gpu() -> String {
    let Ok(rd) = std::fs::read_dir("/sys/class/drm") else { return String::new() };
    let mut cards: Vec<_> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().is_some_and(|n| {
                n.to_string_lossy().strip_prefix("card").is_some_and(|r| r.chars().all(|c| c.is_ascii_digit()))
            })
        })
        .collect();
    cards.sort();
    let ids = read("/usr/share/hwdata/pci.ids");
    for c in cards {
        let vendor = read(c.join("device/vendor")).trim_start_matches("0x").to_lowercase();
        let device = read(c.join("device/device")).trim_start_matches("0x").to_lowercase();
        if vendor.is_empty() {
            continue;
        }
        let maker = match vendor.as_str() {
            "1002" => "AMD",
            "8086" => "Intel",
            "10de" => "NVIDIA",
            _ => "",
        };
        let mut on = false;
        let mut name = String::new();
        for l in ids.lines() {
            if !l.starts_with(['\t', '#']) && !l.is_empty() {
                on = l.starts_with(&vendor);
            } else if on && l.starts_with('\t') && !l.starts_with("\t\t") && l[1..].starts_with(&device) {
                name = l[1 + device.len()..].trim().to_owned();
                break;
            }
        }
        if let (Some(a), Some(b)) = (name.find('['), name.find(']'))
            && a < b
        {
            name = name[a + 1..b].to_owned();
        }
        if name.is_empty() {
            continue;
        }
        if !maker.is_empty() && !name.starts_with(maker) {
            name = format!("{maker} {name}");
        }
        return name;
    }
    String::new()
}

fn network() -> J {
    let (mut rx, mut tx, mut mrx, mut mtx, mut mobile) = (0u64, 0u64, 0u64, 0u64, false);
    for l in read("/proc/net/dev").lines().skip(2) {
        let Some((iface, rest)) = l.split_once(':') else { continue };
        let iface = iface.trim();
        if iface == "lo" {
            continue;
        }
        let f: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if f.len() < 9 {
            continue;
        }
        rx += f[0];
        tx += f[8];
        if ["wwan", "rmnet", "ccmni"].iter().any(|p| iface.starts_with(p)) {
            mrx += f[0];
            mtx += f[8];
            mobile = true;
        }
    }
    let up = read("/proc/uptime").split_whitespace().next().and_then(|s| s.parse::<f64>().ok());
    json!({
        "rx": rx, "tx": tx,
        "mobileRx": if mobile { Some(mrx) } else { None },
        "mobileTx": if mobile { Some(mtx) } else { None },
        "uptime": up,
    })
}

fn volume() -> J {
    let line = out("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]);
    let Some(level) = line.split_whitespace().nth(1).and_then(|v| v.parse::<f64>().ok()) else {
        return json!({"level": null, "muted": null, "max": 100});
    };
    json!({"level": (level * 100.0).round() as i64, "muted": line.contains("MUTED"), "max": 100, "output": null})
}

fn modes() -> J {
    let dnd = out("makoctl", &["mode"]).lines().any(|l| l.trim() == "do-not-disturb");
    let saver = out("powerprofilesctl", &["get"]) == "power-saver";
    let brightness = out("brightnessctl", &["-m"])
        .lines()
        .next()
        .and_then(|l| l.split(',').nth(3).map(|p| p.trim_end_matches('%').to_owned()))
        .and_then(|p| p.parse::<f64>().ok());
    json!({
        "dnd": dnd, "saver": saver, "ringer": "normal", "torch": null, "torchLevel": null,
        "dndAllows": if dnd { "priority" } else { "all" },
        "airplane": false, "wifi": null, "bluetooth": null, "location": null, "rotate": null,
        "dark": true, "brightness": brightness, "autoBrightness": false,
    })
}
