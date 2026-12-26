//! Built-in widgets beyond the clock: system, worldclock, calendar, media, countdown.
//! Everything is read straight from /proc, /sys, the tz database and D-Bus (via busctl).

use super::{Content, Line, Spec, Tone};
use jiff::{Timestamp, Zoned, civil, tz::TimeZone};
use serde::Deserialize;
use serde_json::Value;
use std::process::Command;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct City {
    pub name: String,
    pub zone: String,
}

fn bar_line(head: &str, frac: f32, text: String, tone: Tone) -> Line {
    Line {
        text,
        tone: Tone::Fg,
        dot: None,
        blink: false,
        head: Some(head.into()),
        bar: Some((frac.clamp(0.0, 1.0), tone)),
        spans: Vec::new(),
    }
}

/// Tone for a load-like fraction: calm, then warning, then alarm
fn level(frac: f32) -> Tone {
    if frac > 0.9 {
        Tone::Red
    } else if frac > 0.7 {
        Tone::Yellow
    } else {
        Tone::Accent
    }
}

// ---- system -----------------------------------------------------------------

/// CPU, memory, temperature, battery and disk. CPU needs two samples, so it keeps state.
#[derive(Default)]
pub struct System {
    prev_cpu: Option<(u64, u64)>,
}

fn cpu_times() -> Option<(u64, u64)> {
    let s = std::fs::read_to_string("/proc/stat").ok()?;
    let v: Vec<u64> = s.lines().next()?.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    let idle = v.get(3)? + v.get(4).unwrap_or(&0);
    Some((v.iter().sum(), idle))
}

fn meminfo() -> Option<(f64, f64)> {
    let s = std::fs::read_to_string("/proc/meminfo").ok()?;
    let get = |k: &str| {
        s.lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|x| x.parse::<f64>().ok())
    };
    let total = get("MemTotal:")?;
    Some((total - get("MemAvailable:")?, total))
}

/// CPU package temperature from hwmon (k10temp, coretemp, zenpower, cpu_thermal)
fn cpu_temp() -> Option<f32> {
    for e in std::fs::read_dir("/sys/class/hwmon").ok()?.flatten() {
        let p = e.path();
        let name = std::fs::read_to_string(p.join("name")).unwrap_or_default();
        if matches!(name.trim(), "k10temp" | "coretemp" | "zenpower" | "cpu_thermal" | "acpitz") {
            let milli: f32 = std::fs::read_to_string(p.join("temp1_input")).ok()?.trim().parse().ok()?;
            return Some(milli / 1000.0);
        }
    }
    None
}

fn battery() -> Option<(f32, String)> {
    for e in std::fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let p = e.path();
        let kind = std::fs::read_to_string(p.join("type")).unwrap_or_default();
        let scope = std::fs::read_to_string(p.join("scope")).unwrap_or_default();
        if kind.trim() == "Battery" && scope.trim() != "Device" {
            let cap: f32 = std::fs::read_to_string(p.join("capacity")).ok()?.trim().parse().ok()?;
            let status = std::fs::read_to_string(p.join("status")).unwrap_or_default().trim().to_owned();
            return Some((cap, status));
        }
    }
    None
}

fn disk_root() -> Option<(f64, f64)> {
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c"/".as_ptr(), &mut st) } != 0 {
        return None;
    }
    let total = st.f_blocks as f64 * st.f_frsize as f64;
    let free = st.f_bavail as f64 * st.f_frsize as f64;
    Some((total - free, total))
}

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

impl System {
    pub fn read(&mut self, spec: &Spec) -> Content {
        let all = ["cpu", "mem", "temp", "battery", "disk"];
        let items: Vec<&str> =
            if spec.items.is_empty() { all.to_vec() } else { spec.items.iter().map(String::as_str).collect() };
        let mut lines = Vec::new();
        for item in items {
            match item {
                "cpu" => {
                    if let Some((total, idle)) = cpu_times() {
                        if let Some((pt, pi)) = self.prev_cpu {
                            let (dt, di) = (total.saturating_sub(pt), idle.saturating_sub(pi));
                            let frac = if dt == 0 { 0.0 } else { 1.0 - di as f32 / dt as f32 };
                            lines.push(bar_line("cpu", frac, format!("{:>3.0}%", frac * 100.0), level(frac)));
                        }
                        self.prev_cpu = Some((total, idle));
                    }
                }
                "mem" => {
                    if let Some((used, total)) = meminfo() {
                        let frac = (used / total) as f32;
                        let text = format!("{:.1}/{:.0}G", used / 1024.0 / 1024.0, total / 1024.0 / 1024.0);
                        lines.push(bar_line("mem", frac, text, level(frac)));
                    }
                }
                "temp" => {
                    if let Some(c) = cpu_temp() {
                        let frac = (c - 30.0) / 65.0;
                        lines.push(bar_line("temp", frac, format!("{c:.0}°C"), level(frac.max(0.0) * 0.95)));
                    }
                }
                "battery" => {
                    if let Some((cap, status)) = battery() {
                        let charging = status == "Charging" || status == "Full";
                        let tone = if charging {
                            Tone::Green
                        } else if cap < 15.0 {
                            Tone::Red
                        } else if cap < 30.0 {
                            Tone::Yellow
                        } else {
                            Tone::Accent
                        };
                        let text = format!("{cap:.0}%{}", if charging { " +" } else { "" });
                        lines.push(bar_line("bat", cap / 100.0, text, tone));
                    }
                }
                "disk" => {
                    if let Some((used, total)) = disk_root() {
                        let frac = (used / total) as f32;
                        lines.push(bar_line(
                            "disk",
                            frac,
                            format!("{:.0}/{:.0}G", used / GIB, total / GIB),
                            level(frac),
                        ));
                    }
                }
                _ => {}
            }
        }
        Content { lines, ..Default::default() }
    }
}

// ---- worldclock -------------------------------------------------------------

/// The cities of Omarchy's own world clock (bar widget "omarchy.elsewhen"), if any
pub fn omarchy_cities() -> Vec<City> {
    let p = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/omarchy/shell.json");
    let Some(v) = std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) else {
        return Vec::new();
    };
    fn find(v: &Value) -> Option<&Value> {
        match v {
            Value::Object(m) => m.get("cities").or_else(|| m.values().find_map(find)),
            Value::Array(a) => a.iter().find_map(find),
            _ => None,
        }
    }
    find(&v).and_then(|c| serde_json::from_value(c.clone()).ok()).unwrap_or_default()
}

pub fn worldclock(spec: &Spec, cities: &[City]) -> Content {
    let now = Timestamp::now();
    let here = now.to_zoned(TimeZone::system()).date();
    let fmt = if spec.format.is_empty() { "%H:%M" } else { &spec.format };
    let lines = cities
        .iter()
        .filter_map(|c| {
            let tz = TimeZone::get(&c.zone).ok()?;
            let z = now.to_zoned(tz);
            let day = match z.date().cmp(&here) {
                std::cmp::Ordering::Greater => " +1",
                std::cmp::Ordering::Less => " -1",
                _ => "",
            };
            let hour = z.hour();
            // a small sun or moon so day and night read at a glance
            let tone = if (7..19).contains(&hour) { Tone::Yellow } else { Tone::Blue };
            Some(Line {
                text: format!("{}{day}", z.strftime(fmt)),
                tone: Tone::Fg,
                dot: Some(tone),
                blink: false,
                head: Some(c.name.clone()),
                bar: None,
                spans: Vec::new(),
            })
        })
        .collect();
    Content { lines, ..Default::default() }
}

// ---- calendar ---------------------------------------------------------------

pub fn calendar(spec: &Spec) -> Content {
    let today = Zoned::now().date();
    let first = today.first_of_month();
    let sunday_first = spec.week_start.eq_ignore_ascii_case("sunday");
    let names = if sunday_first { "Su Mo Tu We Th Fr Sa" } else { "Mo Tu We Th Fr Sa Su" };
    let offset =
        if sunday_first { first.weekday().to_sunday_zero_offset() } else { first.weekday().to_monday_zero_offset() };
    let days = first.days_in_month();
    let mut lines = vec![Line::plain(names, Tone::Dim)];
    let mut spans: Vec<(String, Tone)> = Vec::new();
    for _ in 0..offset {
        spans.push(("   ".into(), Tone::Dim));
    }
    for d in 1..=days {
        let col = (offset + d - 1) % 7;
        let weekend = if sunday_first { col == 0 || col == 6 } else { col >= 5 };
        let tone = if d == today.day() {
            Tone::Highlight
        } else if weekend {
            Tone::Dim
        } else {
            Tone::Fg
        };
        let sep = if col == 6 { "" } else { " " };
        spans.push((format!("{d:>2}"), tone));
        spans.push((sep.into(), Tone::Fg));
        if col == 6 || d == days {
            lines.push(Line { spans: std::mem::take(&mut spans), ..Line::plain("", Tone::Fg) });
        }
    }
    let title = Some(if spec.title.is_empty() { today.strftime("%B %Y").to_string() } else { spec.title.clone() });
    Content { title, lines, ..Default::default() }
}

// ---- media (MPRIS over busctl) ------------------------------------------------

fn busctl(args: &[&str]) -> Option<String> {
    let out = Command::new("busctl").arg("--user").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// What is playing now (empty content = nothing, and the widget hides)
pub fn media(spec: &Spec) -> Content {
    let Some(list) = busctl(&["list", "--no-legend", "--acquired"]) else { return Content::default() };
    let mut players: Vec<&str> = list
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
        .filter(|n| spec.player.is_empty() || n.contains(&spec.player))
        .collect();
    players.sort();
    let mut paused = None;
    for name in players {
        let Some(out) = busctl(&[
            "--json=short",
            "get-property",
            name,
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
            "PlaybackStatus",
            "Metadata",
        ]) else {
            continue;
        };
        let mut it = out.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok());
        let status = it.next().and_then(|v| v["data"].as_str().map(str::to_owned)).unwrap_or_default();
        let meta = it.next().unwrap_or_default();
        let title = meta["data"]["xesam:title"]["data"].as_str().unwrap_or("").to_owned();
        if title.is_empty() {
            continue;
        }
        let artist = meta["data"]["xesam:artist"]["data"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        let playing = status == "Playing";
        let mut lines = vec![Line {
            text: title,
            tone: Tone::Fg,
            dot: Some(if playing { Tone::Green } else { Tone::Dim }),
            blink: false,
            head: None,
            bar: None,
            spans: Vec::new(),
        }];
        if !artist.is_empty() {
            lines.push(Line::plain(artist, Tone::Dim));
        }
        let title = (!spec.title.is_empty()).then(|| spec.title.clone());
        let c = Content { title, lines, ..Default::default() };
        if playing {
            return c;
        }
        paused.get_or_insert(c);
    }
    if spec.show_paused { paused.unwrap_or_default() } else { Content::default() }
}

// ---- countdown ----------------------------------------------------------------

/// "18:00" (the next one) or "2027-01-01 00:00", in local time
fn target_time(s: &str) -> Option<Zoned> {
    let tz = TimeZone::system();
    let now = Zoned::now();
    if let Ok(dt) = civil::DateTime::strptime("%Y-%m-%d %H:%M", s) {
        return dt.to_zoned(tz).ok();
    }
    let t = civil::Time::strptime("%H:%M", s).ok()?;
    let today = now.date().to_datetime(t).to_zoned(tz.clone()).ok()?;
    if today > now { Some(today) } else { now.date().tomorrow().ok()?.to_datetime(t).to_zoned(tz).ok() }
}

pub fn countdown(spec: &Spec) -> Content {
    let title = Some(if spec.title.is_empty() { spec.target.clone() } else { spec.title.clone() });
    let Some(target) = target_time(&spec.target) else {
        return Content {
            title,
            lines: vec![Line::plain("target: \"HH:MM\" or \"YYYY-MM-DD HH:MM\"", Tone::Red)],
            ..Default::default()
        };
    };
    let secs = target.timestamp().as_second() - Timestamp::now().as_second();
    let big = if secs <= 0 {
        "now".to_owned()
    } else {
        let (d, h, m) = (secs / 86400, secs % 86400 / 3600, secs % 3600 / 60);
        if d > 0 {
            format!("{d}d {h}h")
        } else if h > 0 {
            format!("{h}h {m:02}m")
        } else {
            format!("{m}m")
        }
    };
    let when = target.strftime("%a %H:%M").to_string();
    Content { title, big: Some(big), side: vec![Line::plain(when, Tone::Dim)], lines: Vec::new() }
}
