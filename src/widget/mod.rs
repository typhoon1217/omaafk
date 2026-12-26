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

pub mod layout;
pub mod render;
pub mod sources;

use crate::status::{Groups, State};
use serde::Deserialize;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
    /// "any" | "landscape" | "portrait": which monitor shapes show it
    pub show_on: String,
    /// On portrait monitors, use this anchor / margin instead (empty = same as landscape)
    pub portrait_anchor: String,
    pub portrait_margin: Option<[i32; 2]>,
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
    // system: any of "cpu", "mem", "temp", "battery", "disk" (empty = all available)
    pub items: Vec<String>,
    // worldclock (empty = the cities of Omarchy's world clock)
    pub cities: Vec<sources::City>,
    // calendar: "monday" | "sunday"
    pub week_start: String,
    // media: only players whose bus name contains this; also show a paused track
    pub player: String,
    pub show_paused: bool,
    // countdown: "HH:MM" or "YYYY-MM-DD HH:MM"
    pub target: String,
    // owl: an Omalauncher widget file, by path or by name in ~/.config/omarchy-widgets
    pub file: String,
    /// owl: tile size in launcher cells [columns, rows]; default from the widget
    pub cells: Option<[f32; 2]>,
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
            show_on: "any".into(),
            portrait_anchor: String::new(),
            portrait_margin: None,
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
            items: Vec::new(),
            cities: Vec::new(),
            week_start: "monday".into(),
            player: String::new(),
            show_paused: false,
            target: String::new(),
            file: String::new(),
            cells: None,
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
        "system.toml",
        r#"# CPU, memory, temperature, battery and disk as bars, from /proc and /sys.
type = "system"
enabled = false
anchor = "top-right"
margin = [48, 48]
title = "system"
items = ["cpu", "mem", "temp", "battery", "disk"]   # any subset, in this order
interval = 2
"#,
    ),
    (
        "worldclock.toml",
        r#"# World clock. Without `cities` it uses the cities of Omarchy's own world clock.
type = "worldclock"
enabled = false
anchor = "top-left"
margin = [48, 48]
title = "elsewhere"
# cities = [{ name = "Seoul", zone = "Asia/Seoul" }, { name = "London", zone = "Europe/London" }]
"#,
    ),
    (
        "calendar.toml",
        r#"# This month, today highlighted in the theme's accent.
type = "calendar"
enabled = false
anchor = "top-left"
margin = [48, 48]
week_start = "monday"      # monday | sunday
"#,
    ),
    (
        "media.toml",
        r#"# What is playing (any MPRIS player: Spotify, browsers, mpv...). Hidden when nothing plays.
type = "media"
enabled = false
anchor = "bottom"
margin = [0, 48]
# player = "spotify"       # only players whose bus name contains this
# show_paused = true
"#,
    ),
    (
        "countdown.toml",
        r#"# Time left until something: "HH:MM" (the next one) or "YYYY-MM-DD HH:MM".
type = "countdown"
enabled = false
anchor = "top"
margin = [0, 48]
title = "standup"
target = "10:00"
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
    match args.positional.first().map(String::as_str) {
        Some("store") => return crate::owl::store::list(args.positional.get(1).map(String::as_str)),
        Some("add") => {
            let Some(id) = args.positional.get(1) else {
                eprintln!("usage: omaafk widgets add AUTHOR/NAME");
                return Ok(());
            };
            return crate::owl::store::add(id);
        }
        _ => {}
    }
    // `omaafk widgets preview FILE.owl [OUT.png]`: one OWL widget, painted once its sources answered
    if args.positional.first().map(String::as_str) == Some("preview") {
        let Some(file) = args.positional.get(1) else {
            eprintln!("usage: omaafk widgets preview FILE.owl [OUT.png]");
            return Ok(());
        };
        let out = args.positional.get(2).cloned().unwrap_or_else(|| "owl-preview.png".into());
        let spec = Spec { kind: "owl".into(), file: file.clone(), ..Default::default() };
        let w = Widget::new(spec.clone());
        let r = render::Renderer::new();
        let painter = crate::owl::Painter::new(r.fonts.clone());
        let th = crate::theme::load();
        let cx = Ctx { groups: None, afk: Duration::ZERO };
        let mut c = w.content(&cx);
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(100));
            c = w.content(&cx);
        }
        let pm = w.paint(&r, &painter, &c, &th, &spec, 1.0, 2.0);
        if let Source::Owl(t) = &w.source
            && let Some(e) = &t.owl.borrow().error
        {
            eprintln!("{e}");
        }
        pm.save_png(&out).map_err(std::io::Error::other)?;
        println!("{out}");
        return Ok(());
    }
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
    /// Foreground text on an accent pill (today in the calendar)
    Highlight,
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
            Tone::Highlight => t.background,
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
    /// A bar (0..1, color) between the head and the text, which then sits at the right
    pub bar: Option<(f32, Tone)>,
    /// Colored pieces drawn one after another instead of `text` (when not empty)
    pub spans: Vec<(String, Tone)>,
}

impl Line {
    pub fn plain(text: impl Into<String>, tone: Tone) -> Line {
        Line { text: text.into(), tone, dot: None, blink: false, head: None, bar: None, spans: Vec::new() }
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

impl Content {
    /// Nothing to show: the widget is hidden (a media widget when nothing plays)
    pub fn is_empty(&self) -> bool {
        self.title.is_none() && self.big.is_none() && self.lines.is_empty()
    }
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
    /// Read in the background every `interval` (system, media)
    Polled(Arc<Mutex<Content>>),
    World(Vec<sources::City>),
    Calendar,
    Countdown,
    Owl(Box<OwlTile>),
}

/// An Omalauncher (OWL) widget: interpreted in-process, painted by owl::Painter
pub struct OwlTile {
    owl: RefCell<crate::owl::Owl>,
    pal: RefCell<crate::owl::Palette>,
    stamp: Cell<u64>,
    painted: Cell<Option<Instant>>,
    /// `time` in a Canvas is seconds since the widget started
    born: Instant,
}

impl OwlTile {
    fn open(spec: &Spec) -> OwlTile {
        let f = spec.file.trim();
        let path = if let Some(r) = f.strip_prefix("~/") {
            crate::owl::home().join(r)
        } else if f.contains('/') {
            PathBuf::from(f)
        } else {
            let name = if f.ends_with(".owl") { f.to_owned() } else { format!("{f}.owl") };
            crate::owl::dir().join(name)
        };
        OwlTile {
            owl: RefCell::new(crate::owl::Owl::load(&path)),
            pal: RefCell::new(crate::owl::palette()),
            stamp: Cell::new(0),
            painted: Cell::new(None),
            born: Instant::now(),
        }
    }

    /// The tile in dp: the launcher's cells, unless the spec gives its own
    fn dp(&self, spec: &Spec) -> (f32, f32) {
        let o = self.owl.borrow();
        let cells = spec.cells.map(|c| (c[0], c[1])).unwrap_or(o.size);
        crate::owl::tile_dp(cells)
    }

    /// Logical px per dp: the size multiplier, shrunk when the layout narrows the widget
    fn zoom(&self, spec: &Spec) -> f32 {
        let (w, _) = self.dp(spec);
        let z = spec.size.max(0.1);
        if spec.width > 0 { (spec.width as f32 / w).min(z) } else { z }
    }

    fn size(&self, spec: &Spec) -> (u32, u32) {
        let (w, h) = self.dp(spec);
        let z = self.zoom(spec);
        ((w * z).ceil() as u32, (h * z).ceil() as u32)
    }

    fn content(&self) -> Content {
        let mut o = self.owl.borrow_mut();
        let mut bump = o.poll(&self.pal.borrow());
        // moving widgets: a time-driven Canvas at 12 fps, text that reads the time once a second
        let every = if o.fast { 1.0 / 12.0 } else { 1.0 };
        if o.animates && self.painted.get().is_none_or(|t| t.elapsed().as_secs_f32() >= every) {
            bump = true;
        }
        if bump {
            self.stamp.set(self.stamp.get() + 1);
        }
        Content { title: Some(o.name.clone()), big: Some(self.stamp.get().to_string()), ..Default::default() }
    }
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
            "system" => {
                let mut sys = sources::System::default();
                let s = spec.clone();
                Source::Polled(spawn_poll(spec.interval.max(1.0), move || sys.read(&s)))
            }
            "media" | "nowplaying" => {
                let s = spec.clone();
                Source::Polled(spawn_poll(spec.interval.clamp(1.0, 5.0), move || sources::media(&s)))
            }
            "worldclock" => {
                Source::World(if spec.cities.is_empty() { sources::omarchy_cities() } else { spec.cities.clone() })
            }
            "calendar" => Source::Calendar,
            "countdown" => Source::Countdown,
            "owl" => Source::Owl(Box::new(OwlTile::open(&spec))),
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
                            dot: Some(Tone::of_state(*st)),
                            blink: *st == State::Blocked,
                            head: Some(format!(
                                "{} {}",
                                st.name(),
                                labels.iter().map(|l| crate::status::label_count(l)).sum::<usize>()
                            )),
                            ..Line::plain(labels.join("  ·  "), Tone::Fg)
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
            Source::Polled(shared) => {
                let mut c = shared.lock().unwrap().clone();
                if c.title.is_none() && !c.is_empty() {
                    c.title = title;
                }
                c
            }
            Source::World(cities) => Content { title, ..sources::worldclock(&self.spec, cities) },
            Source::Calendar => sources::calendar(&self.spec),
            Source::Countdown => sources::countdown(&self.spec),
            Source::Command(shared) => {
                let mut c = shared.lock().unwrap().clone().unwrap_or_default();
                if c.title.is_none() {
                    c.title = title;
                }
                c
            }
            Source::Owl(t) => t.content(),
        }
    }

    pub fn size(&self, r: &render::Renderer, c: &Content, th: &crate::theme::Theme, spec: &Spec) -> (u32, u32) {
        match &self.source {
            Source::Owl(t) => t.size(spec),
            _ => r.size(c, th, spec),
        }
    }

    pub fn animating(&self, r: &render::Renderer, c: &Content, th: &crate::theme::Theme, spec: &Spec) -> bool {
        match &self.source {
            Source::Owl(_) => false, // content() bumps its stamp when it moves
            _ => r.animating(c, th, spec),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &self,
        r: &render::Renderer,
        owl: &crate::owl::Painter,
        c: &Content,
        th: &crate::theme::Theme,
        spec: &Spec,
        t: f32,
        scale: f32,
    ) -> tiny_skia::Pixmap {
        let Source::Owl(tile) = &self.source else { return r.paint(c, th, spec, t, scale) };
        let (w, h) = tile.dp(spec);
        let px = tile.zoom(spec) * scale;
        let card = |pm: &mut tiny_skia::Pixmap, tr: tiny_skia::Transform| {
            if spec.style != "bare" {
                r.card(pm, th, spec, w, h, tr)
            }
        };
        let radius = if spec.style == "bare" { 0.0 } else { th.radius };
        let pm = owl.paint(
            &mut tile.owl.borrow_mut(),
            &tile.pal.borrow(),
            &card,
            radius,
            w,
            h,
            px,
            tile.born.elapsed().as_secs_f64(),
        );
        tile.painted.set(Some(Instant::now()));
        pm
    }

    /// The Omarchy theme changed: OWL palettes follow it
    pub fn retheme(&self) {
        if let Source::Owl(t) = &self.source {
            *t.pal.borrow_mut() = crate::owl::palette();
            t.stamp.set(t.stamp.get() + 1);
        }
    }
}

/// Runs `read` now and every `every` seconds on its own thread, keeping the last result
fn spawn_poll(every: f32, mut read: impl FnMut() -> Content + Send + 'static) -> Arc<Mutex<Content>> {
    let shared = Arc::new(Mutex::new(Content::default()));
    let out = shared.clone();
    let every = Duration::from_secs_f32(every);
    std::thread::spawn(move || {
        loop {
            let c = read();
            *out.lock().unwrap() = c;
            std::thread::sleep(every);
        }
    });
    shared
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
        let lines =
            v.get("lines")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .take(MAX_LINES)
                        .map(|l| match l.as_str() {
                            Some(text) => Line::plain(text, Tone::Fg),
                            None => Line {
                                dot: s(l, "dot").map(|t| Tone::parse(&t)),
                                blink: l.get("blink").and_then(Value::as_bool).unwrap_or(false),
                                head: s(l, "head"),
                                bar: l.get("bar").and_then(Value::as_f64).map(|b| {
                                    (b as f32, s(l, "bar_tone").map(|t| Tone::parse(&t)).unwrap_or(Tone::Accent))
                                }),
                                ..Line::plain(
                                    s(l, "text").unwrap_or_default(),
                                    s(l, "tone").map(|t| Tone::parse(&t)).unwrap_or(Tone::Fg),
                                )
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
