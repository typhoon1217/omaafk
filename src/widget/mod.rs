//! Widgets: small cards over the scene, one per file in ~/.config/omaafk/widgets/*.toml.
//!
//! Drop a file in to add a widget, delete it (or set `enabled = false`) to remove one.
//! Each file picks a `type` and a place on screen:
//!
//!   clock     big time, with the date and how long you have been away
//!   agents    herdr agent status, one row per state
//!   text      fixed text
//!   command   any program you like: its output becomes the widget (plain lines or JSON)
//!
//! Every widget is drawn in the current Omarchy theme (see `theme.rs`).

pub mod render;

use crate::status::{Groups, State};
use serde::Deserialize;
use serde_json::Value;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct Spec {
    /// File name without .toml (set when loading)
    #[serde(skip)]
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub enabled: bool,
    /// top-left, top, top-right, left, center, right, bottom-left, bottom, bottom-right
    pub anchor: String,
    /// Distance from the anchored edges, [x, y] in logical pixels
    pub margin: [i32; 2],
    /// "*" = every monitor, or a monitor name such as "DP-2"
    pub output: String,
    /// Card width in logical pixels, 0 = fit the content
    pub width: u32,
    /// Type size multiplier on top of the theme's base size
    pub size: f32,
    /// "card" = Omarchy popup card, "bare" = text only
    pub style: String,
    /// Card opacity 0..1 (default: the theme's popup opacity)
    pub opacity: Option<f32>,
    pub title: String,
    // clock
    pub format: String,
    pub date: bool,
    pub date_format: String,
    pub afk: bool,
    // command
    pub command: String,
    pub interval: f32,
    // text
    pub text: String,
}

impl Default for Spec {
    fn default() -> Self {
        Spec {
            name: String::new(),
            kind: "text".into(),
            enabled: true,
            anchor: "bottom-right".into(),
            margin: [48, 48],
            output: "*".into(),
            width: 0,
            size: 1.0,
            style: "card".into(),
            opacity: None,
            title: String::new(),
            format: "%H:%M".into(),
            date: true,
            date_format: String::new(),
            afk: true,
            command: String::new(),
            interval: 5.0,
            text: String::new(),
        }
    }
}

impl Spec {
    pub fn on_output(&self, name: Option<&str>) -> bool {
        self.output.is_empty() || self.output == "*" || name.is_some_and(|n| n == self.output)
    }
}

/// The widgets written by `omaafk widgets init` (and used when the folder does not exist)
pub const DEFAULTS: &[(&str, &str)] = &[
    (
        "clock.toml",
        r#"# Clock: big time, the date and how long you have been away.
type = "clock"
anchor = "bottom-left"     # top-left, top, top-right, left, center, right, bottom-left, bottom, bottom-right
margin = [48, 48]          # [x, y] from the anchored edges, logical px
format = "%H:%M"           # strftime
size = 1.25                # type size multiplier on the theme's base size
date = true
# date_format = "%A %d %B" # strftime; empty = short localized date
afk = true
# style = "card"           # "card" (Omarchy popup card) | "bare" (text only)
# opacity = 0.9            # card opacity, default from the theme
# output = "*"             # "*" or a monitor name such as "DP-2"
"#,
    ),
    (
        "agents.toml",
        r#"# herdr agents: one row per state, rows scroll when they are too long.
type = "agents"
anchor = "bottom-right"
margin = [48, 48]
width = 480                # fixed width: long rows scroll instead of growing the card
size = 1.15
title = "agents"
"#,
    ),
    (
        "example-command.toml",
        r#"# A widget from any program. Every `interval` seconds omaafk runs `command` with sh
# and shows what it prints:
#   plain text   one row per line
#   JSON         {"title": "...", "big": "...", "lines": ["text", {"text": "...",
#                 "tone": "accent|red|yellow|green|blue|dim|#rrggbb", "dot": "green", "head": "cpu"}]}
# Copy this file, change it, and set enabled = true.
type = "command"
enabled = false
anchor = "top-right"
margin = [48, 48]
title = "system"
command = "uptime -p; df -h --output=avail / | tail -1 | xargs printf '%s free on /\n'"
interval = 30
"#,
    ),
];

pub fn dir() -> PathBuf {
    crate::config::path().parent().unwrap().join("widgets")
}

/// Every enabled widget, in file-name order. Without the folder: the built-in defaults.
pub fn load() -> Vec<Spec> {
    let d = dir();
    let mut files: Vec<(String, String)> = match std::fs::read_dir(&d) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .filter_map(|p| Some((p.file_stem()?.to_string_lossy().into_owned(), std::fs::read_to_string(&p).ok()?)))
            .collect(),
        Err(_) => DEFAULTS.iter().map(|(n, s)| (n.trim_end_matches(".toml").to_owned(), s.to_string())).collect(),
    };
    files.sort();
    files
        .into_iter()
        .filter_map(|(name, src)| match toml::from_str::<Spec>(&src) {
            Ok(mut s) => {
                s.name = name;
                s.enabled.then_some(s)
            }
            Err(e) => {
                eprintln!("omaafk: widget {name}: {e}");
                None
            }
        })
        .collect()
}

/// Writes the default widget files that are missing
pub fn init() -> std::io::Result<PathBuf> {
    let d = dir();
    std::fs::create_dir_all(&d)?;
    for (name, src) in DEFAULTS {
        let p = d.join(name);
        if !p.exists() {
            std::fs::write(&p, src)?;
            println!("widget:   {}", p.display());
        }
    }
    Ok(d)
}

/// `omaafk widgets [init]`
pub fn cli(args: &crate::args::Args) -> std::io::Result<()> {
    if args.positional.first().map(String::as_str) == Some("init") {
        let d = init()?;
        println!("widgets in {}", d.display());
        return Ok(());
    }
    let d = dir();
    println!(
        "# {}{}",
        d.display(),
        if d.exists() { "" } else { " (missing: built-in defaults, `omaafk widgets init` writes them)" }
    );
    for s in load() {
        println!("{:<20} {:<8} {:<13} margin {:?}  output {}", s.name, s.kind, s.anchor, s.margin, s.output);
    }
    Ok(())
}

// ---- content -------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Fg,
    Dim,
    Accent,
    Red,
    Yellow,
    Green,
    Blue,
    Rgb([u8; 3]),
}

impl Tone {
    pub fn parse(s: &str) -> Tone {
        match s {
            "dim" | "muted" => Tone::Dim,
            "accent" => Tone::Accent,
            "red" | "error" | "blocked" => Tone::Red,
            "yellow" | "warning" | "working" => Tone::Yellow,
            "green" | "ok" | "done" => Tone::Green,
            "blue" | "info" => Tone::Blue,
            _ => crate::theme::parse_color(s).map(|c| Tone::Rgb([c[0], c[1], c[2]])).unwrap_or(Tone::Fg),
        }
    }

    pub fn rgb(self, t: &crate::theme::Theme) -> [u8; 3] {
        match self {
            Tone::Fg => t.foreground,
            Tone::Dim => t.dim,
            Tone::Accent => t.accent,
            Tone::Red => t.red,
            Tone::Yellow => t.yellow,
            Tone::Green => t.green,
            Tone::Blue => t.blue,
            Tone::Rgb(c) => c,
        }
    }

    fn of_state(st: State) -> Tone {
        match st {
            State::Blocked => Tone::Red,
            State::Working => Tone::Yellow,
            State::Done => Tone::Green,
            State::Idle | State::Unknown => Tone::Dim,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub tone: Tone,
    pub dot: Option<Tone>,
    pub blink: bool,
    pub head: Option<String>,
}

impl Line {
    pub fn plain(text: impl Into<String>, tone: Tone) -> Line {
        Line { text: text.into(), tone, dot: None, blink: false, head: None }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Content {
    pub title: Option<String>,
    pub big: Option<String>,
    /// Small lines beside the big text
    pub side: Vec<Line>,
    pub lines: Vec<Line>,
}

pub struct Ctx<'a> {
    pub groups: Option<&'a Groups>,
    pub afk: Duration,
}

enum Source {
    Clock,
    Agents,
    Text,
    Command(Arc<Mutex<Option<Content>>>),
}

pub struct Widget {
    pub spec: Spec,
    source: Source,
}

impl Widget {
    pub fn new(spec: Spec) -> Widget {
        let source = match spec.kind.as_str() {
            "clock" => Source::Clock,
            "agents" | "herdr" => Source::Agents,
            "command" => {
                let shared = Arc::new(Mutex::new(None));
                spawn_command(spec.command.clone(), spec.interval, shared.clone());
                Source::Command(shared)
            }
            "text" => Source::Text,
            other => {
                eprintln!("omaafk: widget {}: unknown type '{other}', showing it as text", spec.name);
                Source::Text
            }
        };
        Widget { spec, source }
    }

    pub fn content(&self, cx: &Ctx) -> Content {
        let title = (!self.spec.title.is_empty()).then(|| self.spec.title.clone());
        match &self.source {
            Source::Clock => {
                let mut side = Vec::new();
                if self.spec.date {
                    let d =
                        if self.spec.date_format.is_empty() { date_line() } else { strftime(&self.spec.date_format) };
                    side.push(Line::plain(d, Tone::Dim));
                }
                if self.spec.afk {
                    let m = cx.afk.as_secs() / 60;
                    let away = if m >= 60 { format!("AFK {}h {:02}m", m / 60, m % 60) } else { format!("AFK {m}m") };
                    side.push(Line::plain(away, Tone::Dim));
                }
                Content { title, big: Some(strftime(&self.spec.format)), side, lines: Vec::new() }
            }
            Source::Agents => {
                let lines = match cx.groups {
                    None => vec![Line::plain("status off", Tone::Dim)],
                    Some(g) if g.is_empty() => vec![Line::plain("no agents", Tone::Dim)],
                    Some(g) => g
                        .iter()
                        .map(|(st, labels)| Line {
                            text: labels.join("  ·  "),
                            tone: Tone::Fg,
                            dot: Some(Tone::of_state(*st)),
                            blink: *st == State::Blocked,
                            head: Some(format!("{} {}", st.name(), labels.len())),
                        })
                        .collect(),
                };
                Content { title, lines, ..Default::default() }
            }
            Source::Text => Content {
                title,
                lines: self.spec.text.lines().map(|l| Line::plain(l, Tone::Fg)).collect(),
                ..Default::default()
            },
            Source::Command(shared) => {
                let mut c = shared.lock().unwrap().clone().unwrap_or_default();
                if c.title.is_none() {
                    c.title = title;
                }
                c
            }
        }
    }
}

/// Runs the command now and every `interval` seconds, keeping its last output.
fn spawn_command(cmd: String, interval: f32, shared: Arc<Mutex<Option<Content>>>) {
    if cmd.trim().is_empty() {
        return;
    }
    let every = Duration::from_secs_f32(interval.max(1.0));
    std::thread::spawn(move || {
        loop {
            let mut c = Command::new("sh");
            c.args(["-c", &cmd]);
            // the command goes when omaafk goes
            unsafe {
                c.pre_exec(|| {
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                    Ok(())
                });
            }
            let content = match c.output() {
                Ok(o) => parse_output(&String::from_utf8_lossy(&o.stdout)),
                Err(e) => Content { lines: vec![Line::plain(format!("error: {e}"), Tone::Red)], ..Default::default() },
            };
            *shared.lock().unwrap() = Some(content);
            std::thread::sleep(every);
        }
    });
}

/// Plain lines, or a JSON object: {"title", "big", "lines": [string | {text, tone, dot, head, blink}]}
pub fn parse_output(out: &str) -> Content {
    const MAX_LINES: usize = 16;
    let trimmed = out.trim();
    if trimmed.starts_with('{')
        && let Ok(v) = serde_json::from_str::<Value>(trimmed)
    {
        let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let lines = v
            .get("lines")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .take(MAX_LINES)
                    .map(|l| match l.as_str() {
                        Some(text) => Line::plain(text, Tone::Fg),
                        None => Line {
                            text: s(l, "text").unwrap_or_default(),
                            tone: s(l, "tone").map(|t| Tone::parse(&t)).unwrap_or(Tone::Fg),
                            dot: s(l, "dot").map(|t| Tone::parse(&t)),
                            blink: l.get("blink").and_then(Value::as_bool).unwrap_or(false),
                            head: s(l, "head"),
                        },
                    })
                    .collect()
            })
            .unwrap_or_default();
        return Content { title: s(&v, "title"), big: s(&v, "big"), side: Vec::new(), lines };
    }
    Content {
        lines: trimmed
            .lines()
            .filter(|l| !l.trim().is_empty())
            .take(MAX_LINES)
            .map(|l| Line::plain(l, Tone::Fg))
            .collect(),
        ..Default::default()
    }
}

fn local_tm() -> libc::tm {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    }
}

fn strftime(fmt: &str) -> String {
    let Ok(f) = std::ffi::CString::new(fmt) else { return String::new() };
    let tm = local_tm();
    let mut buf = [0u8; 256];
    let n = unsafe { libc::strftime(buf.as_mut_ptr().cast(), buf.len(), f.as_ptr(), &tm) };
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

const WEEKDAYS_KO: [&str; 7] = ["일", "월", "화", "수", "목", "금", "토"];
const WEEKDAYS_EN: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS_EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Korean locale: "12월 26일 토요일", otherwise "Sat, Dec 26"
fn date_line() -> String {
    let tm = local_tm();
    let lang = ["LC_ALL", "LC_TIME", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
    let (mo, dd, wd) = (tm.tm_mon as usize % 12, tm.tm_mday, tm.tm_wday as usize % 7);
    if lang.is_some_and(|l| l.starts_with("ko")) {
        format!("{}월 {dd}일 {}요일", mo + 1, WEEKDAYS_KO[wd])
    } else {
        format!("{}, {} {dd}", WEEKDAYS_EN[wd], MONTHS_EN[mo])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_parse() {
        for (name, src) in DEFAULTS {
            toml::from_str::<Spec>(src).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    #[test]
    fn command_output() {
        let c = parse_output("a\n\nb\n");
        assert_eq!(c.lines.len(), 2);
        let c = parse_output(r#"{"title":"t","lines":["x",{"text":"y","tone":"red","dot":"green"}]}"#);
        assert_eq!(c.title.as_deref(), Some("t"));
        assert_eq!(c.lines[1].tone, Tone::Red);
        assert_eq!(c.lines[1].dot, Some(Tone::Green));
    }
}
