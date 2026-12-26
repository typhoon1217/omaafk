//! OWL widgets (the widget language of Omalauncher and its store) run by omaafk itself, in Rust:
//! the same `.owl` files, their sources, lets and nodes, drawn in the Omarchy theme.
//!
//! Covered: the language of LANGUAGE.md — sources (cmd, http, stream, clock, file, android.battery /
//! device), state, let, history/prev, components, if/for, the layout nodes, Text, Progress, Ring,
//! Sparkline, Image (PNG), Button, Spacer and Canvas. Not covered: taps and handlers (a screensaver
//! takes no input), AGSL shaders (drawn as their fallback), 3D scenes and launcher-only nodes.

mod draw;
mod eval;
mod host;
mod lex;
mod parse;
pub mod store;
mod value;

pub use draw::{Painter, tile_dp};
pub use eval::Palette;

use eval::{Ctx, Env, Hist, eval};
use parse::{Body, Decl, E, Expr, Item, Stmt};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use value::Value;

const MAX_NODES: usize = 500;
/// The launcher's grid cell, in dp
pub const CELL_DP: f32 = 69.0;

/// A node of the render tree: evaluated properties and children.
#[derive(Debug, Default)]
pub struct Node {
    pub kind: Rc<str>,
    pub p: HashMap<Rc<str>, Value>,
    pub c: Vec<Node>,
    /// a Canvas draws its body when painted, knowing its size
    pub canvas: Option<(Rc<Body>, Env)>,
}

impl Node {
    pub fn prop(&self, k: &str) -> &Value {
        struct Null(Value);
        // SAFETY: Value::Null holds no Rc, so sharing it between threads is sound
        unsafe impl Sync for Null {}
        static NULL: Null = Null(Value::Null);
        self.p.get(k).unwrap_or(&NULL.0)
    }
}

enum Kind {
    Cmd,
    Http,
    Stream,
    Clock,
    File,
    Battery,
    Device,
    /// android.system, network, volume, modes: owl::host, on a thread
    Host(&'static str),
    Unknown,
}

struct Source {
    name: Rc<str>,
    call: E,
    every: Option<E>,
    json: bool,
    timeout: Option<E>,
    kind: Kind,
    value: Value,
    due: Instant,
    running: bool,
    last: String,
    stream: Option<Child>,
}

struct Component {
    params: Vec<(Rc<str>, Option<E>)>,
    body: Rc<Body>,
}

pub struct Owl {
    #[allow(dead_code)]
    pub path: PathBuf,
    pub name: String,
    /// cells, as `size: 3x2`
    pub size: (f32, f32),
    pub padding: f32,
    pub level: u32,
    pub error: Option<String>,
    widget: Option<parse::Widget>,
    triggers: Vec<Trigger>,
    sources: Vec<Source>,
    states: Vec<(Rc<str>, Value)>,
    components: HashMap<Rc<str>, Rc<Component>>,
    assets: HashMap<Rc<str>, Rc<Vec<u8>>>,
    hist: HashMap<usize, Hist>,
    generation: u64,
    tx: Sender<(usize, String, Result<String, String>)>,
    rx: Receiver<(usize, String, Result<String, String>)>,
    pub tree: Option<Node>,
    pub background: Value,
    /// the last tree read `time`: it animates
    pub animates: bool,
    /// str.x: the strings { } set of the user's language over English
    strings: Value,
    /// a Canvas draws from `time`: it moves every frame, not once a second
    pub fast: bool,
    dirty: bool,
}

impl Drop for Owl {
    fn drop(&mut self) {
        for s in &mut self.sources {
            if let Some(mut c) = s.stream.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}

fn now_secs() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn command(cmd: &str) -> Command {
    let mut c = Command::new("bash");
    c.args(["-c", cmd]).stdin(Stdio::null()).stderr(Stdio::null());
    unsafe {
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    c
}

/// Runs to completion with a time limit; stdout capped at 1 MB.
fn run_capture(mut c: Command, timeout: f64) -> Result<String, String> {
    let mut child = c.stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let mut out = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut out).take(1 << 20).read_to_end(&mut buf);
        buf
    });
    let end = Instant::now() + Duration::from_secs_f64(timeout.clamp(1.0, 120.0));
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err("timed out".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let buf = reader.join().unwrap_or_default();
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn battery() -> Value {
    let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") else { return Value::Null };
    for e in dir.flatten() {
        let p = e.path();
        let read = |f: &str| std::fs::read_to_string(p.join(f)).map(|s| s.trim().to_owned()).unwrap_or_default();
        if read("type") != "Battery" || read("scope") == "Device" {
            continue;
        }
        let status = read("status");
        let level = read("capacity").parse::<f64>().unwrap_or(0.0);
        return Value::Map(Rc::new(vec![
            (Rc::from("level"), Value::Num(level)),
            (Rc::from("charging"), Value::Bool(status == "Charging" || status == "Full")),
            (Rc::from("status"), Value::str(&status.to_lowercase())),
        ]));
    }
    Value::Null
}

fn device() -> Value {
    let read = |f: &str| std::fs::read_to_string(f).map(|s| s.trim().to_owned()).unwrap_or_default();
    Value::Map(Rc::new(vec![
        (Rc::from("model"), Value::str(&read("/sys/class/dmi/id/product_name"))),
        (Rc::from("maker"), Value::str(&read("/sys/class/dmi/id/sys_vendor"))),
        (Rc::from("android"), Value::Null),
        (Rc::from("sdk"), Value::Null),
        (Rc::from("soc"), Value::str("")),
    ]))
}

/// OWL's theme names from an Omarchy colors.toml (Owl.js themeFromToml).
pub fn palette() -> Palette {
    let path = crate::theme::theme_dir().join("theme/colors.toml");
    let raw = std::fs::read_to_string(path).unwrap_or_default();
    let mut named: HashMap<String, [f32; 4]> = HashMap::new();
    for line in raw.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().trim_matches(['"', '\'']);
        if let Some(c) = lex::parse_hex(v.split_whitespace().next().unwrap_or("")) {
            named.insert(k.trim().to_owned(), c);
        }
    }
    let pick = |names: &[&str]| names.iter().find_map(|n| named.get(*n).copied());
    let mix = |x: [f32; 4], y: [f32; 4], t: f32| [0, 1, 2, 3].map(|i| x[i] * (1.0 - t) + y[i] * t);
    let mut t = Palette::new();
    let bg = pick(&["background", "color0"]).unwrap_or(lex::parse_hex("#101315").unwrap());
    let fg = pick(&["foreground", "color7"]).unwrap_or(lex::parse_hex("#cacccc").unwrap());
    t.insert("background".into(), bg);
    t.insert("foreground".into(), fg);
    t.insert("accent".into(), pick(&["accent", "blue", "color4"]).unwrap_or(fg));
    t.insert("muted".into(), pick(&["muted", "color8", "dark_foreground"]).unwrap_or(fg));
    let hues = ["red", "green", "yellow", "blue", "magenta", "cyan"];
    for (i, h) in hues.iter().enumerate() {
        let base = pick(&[h, &format!("color{}", i + 1)]).unwrap_or(fg);
        let bright = pick(&[&format!("bright_{h}"), &format!("color{}", i + 9)]).unwrap_or(base);
        t.insert((*h).into(), base);
        t.insert(format!("bright_{h}"), bright);
    }
    let orange = pick(&["orange"]).unwrap_or(mix(t["red"], t["yellow"], 0.5));
    t.insert("orange".into(), orange);
    t.insert("brown".into(), pick(&["brown"]).unwrap_or(mix(orange, bg, 0.5)));
    t.insert("purple".into(), pick(&["purple", "magenta"]).unwrap_or(t["magenta"]));
    let bright_fg = pick(&["bright_foreground", "color15", "light_foreground", "foreground"]).unwrap_or(fg);
    t.insert("bright_foreground".into(), bright_fg);
    t.insert("dark_foreground".into(), pick(&["dark_foreground"]).unwrap_or(mix(fg, bg, 0.4)));
    let lighter = pick(&["lighter_background"]).unwrap_or(mix(bg, fg, 0.08));
    t.insert("lighter_background".into(), lighter);
    t.insert("surface".into(), lighter);
    t.insert("dark_background".into(), pick(&["dark_background"]).unwrap_or(mix(bg, [0.0, 0.0, 0.0, 1.0], 0.25)));
    let accent = t["accent"];
    t.insert("selection".into(), pick(&["selection", "selection_background"]).unwrap_or(mix(bg, accent, 0.3)));
    t.insert("cursor".into(), pick(&["cursor"]).unwrap_or(bright_fg));
    t.insert("border".into(), pick(&["border"]).unwrap_or(mix(bg, fg, 0.2)));
    t.insert("white".into(), pick(&["white"]).unwrap_or(bright_fg));
    t.insert("black".into(), pick(&["black"]).unwrap_or(t["dark_background"]));
    let terminal = [
        "background",
        "red",
        "green",
        "yellow",
        "blue",
        "magenta",
        "cyan",
        "foreground",
        "muted",
        "bright_red",
        "bright_green",
        "bright_yellow",
        "bright_blue",
        "bright_magenta",
        "bright_cyan",
        "bright_foreground",
    ];
    for (c, name) in terminal.iter().enumerate() {
        let v = named.get(&format!("color{c}")).copied().unwrap_or(t[*name]);
        t.insert(format!("color{c}"), v);
    }
    t
}

fn decode_base64(s: &str) -> Vec<u8> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let Some(v) = val(c) else { continue };
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

impl Owl {
    pub fn load(path: &Path) -> Owl {
        let (tx, rx) = channel();
        let mut o = Owl {
            path: path.to_owned(),
            name: path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            size: (3.0, 2.0),
            padding: 12.0,
            level: 1,
            error: None,
            widget: None,
            triggers: Vec::new(),
            sources: Vec::new(),
            states: Vec::new(),
            components: HashMap::new(),
            assets: HashMap::new(),
            hist: HashMap::new(),
            generation: 0,
            tx,
            rx,
            tree: None,
            background: Value::Null,
            animates: false,
            strings: Value::Null,
            fast: false,
            dirty: true,
        };
        let src = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                o.error = Some(e.to_string());
                return o;
            }
        };
        match parse::parse(&src) {
            Ok(w) => o.compile(w),
            Err(e) => o.error = Some(e),
        }
        o
    }

    fn compile(&mut self, w: parse::Widget) {
        if !w.name.is_empty() {
            self.name = w.name.clone();
        }
        let pal = Palette::new();
        let mut hist = HashMap::new();
        let mut cx = Ctx {
            palette: &pal,
            time: 0.0,
            used_time: false,
            tile: [0.0; 4],
            hist: &mut hist,
            generation: 0,
            steps: 0,
        };
        let now = Instant::now();
        for d in &w.body.decls {
            match d {
                Decl::Source { name, expr, every, json, timeout } => {
                    let kind = match &**expr {
                        Expr::Call { name, .. } => match &**name {
                            "cmd" => Kind::Cmd,
                            "http" => Kind::Http,
                            "stream" => Kind::Stream,
                            "file" => Kind::File,
                            _ => Kind::Unknown,
                        },
                        Expr::Name(n) if &**n == "clock" => Kind::Clock,
                        Expr::Member(a, f) if matches!(&**a, Expr::Name(n) if &**n == "android") => match &**f {
                            "battery" => Kind::Battery,
                            "device" => Kind::Device,
                            "system" => Kind::Host("system"),
                            "network" => Kind::Host("network"),
                            "volume" => Kind::Host("volume"),
                            "modes" => Kind::Host("modes"),
                            _ => Kind::Unknown,
                        },
                        _ => Kind::Unknown,
                    };
                    self.sources.push(Source {
                        name: name.clone(),
                        call: expr.clone(),
                        every: every.clone(),
                        json: *json || matches!(kind, Kind::Host(_)),
                        timeout: timeout.clone(),
                        kind,
                        value: Value::Null,
                        due: now,
                        running: false,
                        last: String::new(),
                        stream: None,
                    });
                }
                Decl::State { name, init } => {
                    let v = eval(init, &Env::default(), &mut cx).unwrap_or_default();
                    self.states.push((name.clone(), v));
                }
                Decl::Component { name, params, body } => {
                    self.components
                        .insert(name.clone(), Rc::new(Component { params: params.clone(), body: body.clone() }));
                }
                Decl::Asset { name, base64 } => {
                    self.assets.insert(name.clone(), Rc::new(decode_base64(base64)));
                }
                Decl::Trigger { kind, arg, body } => self.triggers.push(Trigger {
                    kind: kind.clone(),
                    arg: arg.clone(),
                    body: body.clone(),
                    was: false,
                    seen: None,
                    due: None,
                }),
                Decl::Strings(sets) => {
                    // the user's language where the widget has it, English for the rest
                    let lang = language();
                    let mut out: Vec<(Rc<str>, Value)> = Vec::new();
                    for want in ["en", lang.as_str()] {
                        for (l, fields) in sets.iter().filter(|(l, _)| &**l == want) {
                            let _ = l;
                            for (k, e) in fields {
                                let v = eval(e, &Env::default(), &mut cx).unwrap_or_default();
                                match out.iter_mut().find(|(n, _)| n == k) {
                                    Some(slot) => slot.1 = v,
                                    None => out.push((k.clone(), v)),
                                }
                            }
                        }
                    }
                    self.strings = Value::Map(Rc::new(out));
                }
                Decl::Block { kind, fields } if &**kind == "meta" => {
                    for (k, v) in fields {
                        if &**k == "owl" {
                            self.level =
                                eval(v, &Env::default(), &mut cx).ok().and_then(|v| v.num()).unwrap_or(1.0) as u32;
                        }
                    }
                }
                _ => {}
            }
        }
        for (k, v) in &w.body.props {
            let val = eval(v, &Env::default(), &mut cx).unwrap_or_default();
            match &**k {
                "size" => {
                    if let Some(l) = val.as_list() {
                        self.size = (l[0].num_or(3.0) as f32, l.get(1).map(|x| x.num_or(2.0)).unwrap_or(2.0) as f32);
                    }
                }
                "padding" => self.padding = val.num_or(12.0) as f32,
                _ => {}
            }
        }
        self.widget = Some(w);
    }

    /// The environment of the widget's top: state, sources, then its lets in order.
    fn top_env(&self, cx: &mut Ctx, lets: Option<&parse::Widget>) -> Env {
        let mut env = Env::default().bind(Rc::from("str"), self.strings.clone());
        for (k, v) in &self.states {
            env = env.bind(k.clone(), v.clone());
        }
        for s in &self.sources {
            env = env.bind(s.name.clone(), s.value.clone());
        }
        if let Some(w) = lets {
            for d in &w.body.decls {
                if let Decl::Let { name, value } = d {
                    let v = match eval(value, &env, cx) {
                        Ok(v) => v,
                        Err(e) => {
                            cx.steps = 0;
                            log_err(&self.name, &e);
                            Value::Null
                        }
                    };
                    env = env.bind(name.clone(), v);
                }
            }
        }
        env
    }

    /// Takes in what sources delivered and starts the ones that are due. True when the tree changed.
    pub fn poll(&mut self, palette: &Palette) -> bool {
        if self.widget.is_none() {
            return false;
        }
        while let Ok((i, key, r)) = self.rx.try_recv() {
            let Some(s) = self.sources.get_mut(i) else { continue };
            if !matches!(s.kind, Kind::Stream) {
                s.running = false;
            }
            if key != s.last {
                continue; // an answer to a command that has since changed
            }
            match r {
                Ok(out) => {
                    let t = out.trim_end_matches(['\n', '\r']);
                    s.value =
                        if s.json { value::from_json(t.trim()).unwrap_or(Value::Null) } else { Value::str(t.trim()) };
                }
                Err(e) => log_err(&self.name, &format!("{}: {e}", s.name)),
            }
            self.generation += 1;
            self.dirty = true;
        }
        let now = Instant::now();
        let mut hist = std::mem::take(&mut self.hist);
        let mut cx = Ctx {
            palette,
            time: 0.0,
            used_time: false,
            tile: [0.0; 4],
            hist: &mut hist,
            generation: self.generation,
            steps: 0,
        };
        let env = self.top_env(&mut cx, None);
        for i in 0..self.sources.len() {
            let s = &self.sources[i];
            let every = s.every.as_ref().and_then(|e| eval(e, &env, &mut cx).ok()).and_then(|v| v.num());
            let timeout =
                s.timeout.as_ref().and_then(|e| eval(e, &env, &mut cx).ok()).and_then(|v| v.num()).unwrap_or(10.0);
            let (key, url_or_cmd, headers) = match (&s.kind, &*s.call) {
                (Kind::Cmd | Kind::Stream | Kind::File | Kind::Http, Expr::Call { args, .. }) => {
                    let first = args.first().map(|a| eval(a, &env, &mut cx).unwrap_or_default()).unwrap_or_default();
                    let hdr = args.get(1).map(|a| eval(a, &env, &mut cx).unwrap_or_default()).unwrap_or_default();
                    let k = first.show() + &hdr.show();
                    (k, first, hdr)
                }
                _ => (String::new(), Value::Null, Value::Null),
            };
            let changed = key != s.last;
            if s.running && !changed {
                continue;
            }
            if !changed && now < s.due {
                continue;
            }
            let period = every.unwrap_or(match s.kind {
                Kind::Clock => 60.0,
                Kind::Battery => 30.0,
                _ => 60.0,
            });
            let tx = self.tx.clone();
            let s = &mut self.sources[i];
            s.due = now + Duration::from_secs_f64(period.max(0.25));
            s.last = key.clone();
            match s.kind {
                Kind::Clock => {
                    let t = now_secs();
                    s.value = Value::Num(if period >= 1.0 { t.floor() } else { t });
                    self.generation += 1;
                    self.dirty = true;
                }
                Kind::Battery => {
                    s.value = battery();
                    self.generation += 1;
                    self.dirty = true;
                }
                Kind::Device => {
                    s.value = device();
                    s.due = now + Duration::from_secs(3600);
                    self.generation += 1;
                    self.dirty = true;
                }
                Kind::Unknown => {
                    s.due = now + Duration::from_secs(3600);
                }
                Kind::Host(what) => {
                    s.running = true;
                    std::thread::spawn(move || {
                        let _ = tx.send((i, key, Ok(host::answer(what))));
                    });
                }
                Kind::File => {
                    let p = url_or_cmd.text();
                    let p = p.strip_prefix("~/").map(|r| home().join(r)).unwrap_or_else(|| PathBuf::from(&p));
                    let r = std::fs::File::open(p).and_then(|f| {
                        let mut buf = String::new();
                        f.take(1 << 20).read_to_string(&mut buf).map(|_| buf)
                    });
                    let _ = tx.send((i, key, r.map_err(|e| e.to_string())));
                }
                Kind::Cmd => {
                    s.running = true;
                    let cmd = url_or_cmd.text();
                    std::thread::spawn(move || {
                        let _ = tx.send((i, key, run_capture(command(&cmd), timeout)));
                    });
                }
                Kind::Http => {
                    if url_or_cmd.is_null() {
                        continue;
                    }
                    s.running = true;
                    let url = url_or_cmd.text();
                    let mut c = Command::new("curl");
                    c.args([
                        "-fsSL",
                        "--max-filesize",
                        "1048576",
                        "--max-time",
                        &format!("{}", timeout.clamp(1.0, 120.0) as u64),
                    ]);
                    c.args(["-A", "omaafk"]);
                    if let Value::Map(h) = &headers {
                        for (k, v) in h.iter() {
                            c.args(["-H", &format!("{k}: {}", v.text())]);
                        }
                    }
                    c.arg("--").arg(&url).stdin(Stdio::null()).stderr(Stdio::null());
                    std::thread::spawn(move || {
                        let _ = tx.send((i, key, run_capture(c, timeout + 2.0)));
                    });
                }
                Kind::Stream => {
                    if let Some(mut old) = s.stream.take() {
                        let _ = old.kill();
                        let _ = old.wait();
                    }
                    s.running = true;
                    s.due = now + Duration::from_secs(86400 * 365);
                    let cmd = url_or_cmd.text();
                    if let Ok(mut child) = command(&cmd).stdout(Stdio::piped()).spawn() {
                        let out = child.stdout.take().unwrap();
                        s.stream = Some(child);
                        std::thread::spawn(move || {
                            for line in BufReader::new(out).lines() {
                                let Ok(line) = line else { break };
                                if tx.send((i, key.clone(), Ok(line))).is_err() {
                                    break;
                                }
                            }
                        });
                    }
                }
            }
        }
        self.hist = hist;
        self.run_triggers(palette);
        std::mem::replace(&mut self.dirty, false)
    }

    /// Runs the `when`, `on` and `every` handlers that are due, until state settles
    fn run_triggers(&mut self, palette: &Palette) {
        if self.triggers.is_empty() {
            return;
        }
        let Some(widget) = self.widget.take() else { return };
        let mut hist = std::mem::take(&mut self.hist);
        let now = Instant::now();
        for _round in 0..4 {
            let mut cx = Ctx {
                palette,
                time: 0.0,
                used_time: false,
                tile: [0.0; 4],
                hist: &mut hist,
                generation: self.generation,
                steps: 0,
            };
            let env = self.top_env(&mut cx, Some(&widget));
            let mut sets: Vec<(Rc<str>, Value)> = Vec::new();
            for t in &mut self.triggers {
                let fire = match &*t.kind {
                    "when" => {
                        let c = eval(&t.arg, &env, &mut cx).map(|v| v.truthy()).unwrap_or(false);
                        let edge = c && !t.was;
                        t.was = c;
                        edge
                    }
                    "on" => {
                        let v = eval(&t.arg, &env, &mut cx).unwrap_or_default();
                        let changed = t.seen.as_ref().is_some_and(|old| !old.equals(&v));
                        t.seen = Some(v);
                        changed
                    }
                    "every" => {
                        let period = eval(&t.arg, &env, &mut cx).ok().and_then(|v| v.num()).unwrap_or(60.0).max(0.25);
                        match t.due {
                            None => {
                                t.due = Some(now + Duration::from_secs_f64(period));
                                false
                            }
                            Some(d) if now >= d => {
                                t.due = Some(now + Duration::from_secs_f64(period));
                                true
                            }
                            _ => false,
                        }
                    }
                    _ => false,
                };
                if fire {
                    exec(&t.body, env.clone(), &mut cx, &mut sets, 0);
                }
            }
            let mut changed = false;
            for (k, v) in sets {
                if let Some(slot) = self.states.iter_mut().find(|(n, _)| *n == k)
                    && !slot.1.equals(&v)
                {
                    slot.1 = v;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
            self.generation += 1;
            self.dirty = true;
        }
        self.hist = hist;
        self.widget = Some(widget);
    }

    /// Builds the render tree for a tile of w x h dp at `time`.
    pub fn build(&mut self, palette: &Palette, w: f32, h: f32, time: f64) {
        let Some(widget) = self.widget.take() else { return };
        let mut hist = std::mem::take(&mut self.hist);
        let tile = [w as f64, h as f64, self.size.0 as f64, self.size.1 as f64];
        let mut cx =
            Ctx { palette, time, used_time: false, tile, hist: &mut hist, generation: self.generation, steps: 0 };
        let env = self.top_env(&mut cx, Some(&widget));
        self.background = widget
            .body
            .props
            .iter()
            .find(|(k, _)| &**k == "background")
            .and_then(|(_, e)| eval(e, &env, &mut cx).ok())
            .unwrap_or_default();
        let mut roots = Vec::new();
        let mut count = 0;
        let mut b = Builder { owl: self, count: &mut count };
        b.items(&widget.body, env.clone(), &mut cx, &mut roots, 0);
        let tree = if roots.len() == 1 {
            roots.pop().unwrap()
        } else {
            Node { kind: Rc::from("Column"), c: roots, ..Default::default() }
        };
        self.fast = tree_has_time_canvas(&tree);
        self.animates = cx.used_time || self.fast;
        self.tree = Some(tree);
        self.hist = hist;
        self.widget = Some(widget);
    }

    pub fn asset(&self, name: &str) -> Option<Rc<Vec<u8>>> {
        self.assets.get(name).cloned()
    }

    fn hist_mut(&mut self) -> &mut HashMap<usize, Hist> {
        &mut self.hist
    }

    fn generation(&self) -> u64 {
        self.generation
    }
}

fn tree_has_time_canvas(n: &Node) -> bool {
    if let Some((body, _)) = &n.canvas
        && body_reads_time(body)
    {
        return true;
    }
    n.c.iter().any(tree_has_time_canvas)
}

fn expr_reads_time(e: &Expr) -> bool {
    match e {
        Expr::Name(n) => &**n == "time",
        Expr::Interp(v) | Expr::List(v) => v.iter().any(|x| expr_reads_time(x)),
        Expr::Map(m) => m.iter().any(|(_, x)| expr_reads_time(x)),
        Expr::Call { args, named, .. } => {
            args.iter().any(|x| expr_reads_time(x)) || named.iter().any(|(_, x)| expr_reads_time(x))
        }
        Expr::Member(a, _) | Expr::Unary(_, a) | Expr::Lambda(_, a) => expr_reads_time(a),
        Expr::Index(a, b) | Expr::Bin(_, a, b) => expr_reads_time(a) || expr_reads_time(b),
        Expr::Cond(a, b, c) => expr_reads_time(a) || expr_reads_time(b) || expr_reads_time(c),
        Expr::Lit(_) => false,
    }
}

pub(crate) fn body_reads_time(b: &Body) -> bool {
    b.props.iter().any(|(_, e)| expr_reads_time(e))
        || b.items.iter().any(|i| match i {
            Item::Node { body, .. } => body_reads_time(body),
            Item::Call { call, body } => expr_reads_time(call) || body.as_ref().is_some_and(|b| body_reads_time(b)),
            Item::If { cond, then, orelse } => {
                expr_reads_time(cond) || body_reads_time(then) || orelse.as_ref().is_some_and(|b| body_reads_time(b))
            }
            Item::For { list, body, .. } => expr_reads_time(list) || body_reads_time(body),
            Item::Let { value, .. } => expr_reads_time(value),
        })
}

struct Trigger {
    kind: Rc<str>,
    arg: E,
    body: Rc<Vec<Stmt>>,
    /// when: the condition last time; on: the value last time; every: next run
    was: bool,
    seen: Option<Value>,
    due: Option<Instant>,
}

/// A handler's statements: assignments are collected for the states; anything else is evaluated and let go
fn exec(stmts: &[Stmt], mut env: Env, cx: &mut Ctx, sets: &mut Vec<(Rc<str>, Value)>, depth: usize) -> Env {
    if depth > 16 {
        return env;
    }
    for s in stmts {
        match s {
            Stmt::Assign(k, e) | Stmt::Let(k, e) => {
                let v = eval(e, &env, cx).unwrap_or_default();
                cx.steps = 0;
                env = env.bind(k.clone(), v.clone());
                if matches!(s, Stmt::Assign(..)) {
                    sets.push((k.clone(), v));
                }
            }
            Stmt::If(c, then, orelse) => {
                let b = eval(c, &env, cx).map(|v| v.truthy()).unwrap_or(false);
                env = exec(if b { then } else { orelse }, env, cx, sets, depth + 1);
            }
            Stmt::Expr(e) => {
                let _ = eval(e, &env, cx);
                cx.steps = 0;
            }
        }
    }
    env
}

pub(crate) fn log_err(name: &str, e: &str) {
    if std::env::var_os("OMAAFK_DEBUG_OWL").is_some() {
        eprintln!("owl {name}: {e}");
    }
}

const COMMON: [&str; 17] = [
    "width",
    "height",
    "size",
    "fill",
    "weight",
    "padding",
    "background",
    "border",
    "borderColor",
    "radius",
    "clip",
    "opacity",
    "rotation",
    "scale",
    "offset",
    "visible",
    "align",
];

struct Builder<'a> {
    owl: &'a Owl,
    count: &'a mut usize,
}

impl Builder<'_> {
    fn items(&mut self, body: &Body, env: Env, cx: &mut Ctx, out: &mut Vec<Node>, depth: usize) {
        self.items_from(body, env, cx, out, depth, false)
    }

    fn items_from(
        &mut self,
        body: &Body,
        mut env: Env,
        cx: &mut Ctx,
        out: &mut Vec<Node>,
        depth: usize,
        skip_lets: bool,
    ) {
        if depth > 40 {
            return;
        }
        for item in &body.items {
            if *self.count >= MAX_NODES {
                return;
            }
            match item {
                Item::Let { .. } if skip_lets => {}
                Item::Let { name, value } => {
                    let v = eval(value, &env, cx).unwrap_or_else(|e| {
                        log_err(&self.owl.name, &e);
                        Value::Null
                    });
                    env = env.bind(name.clone(), v);
                }
                Item::If { cond, then, orelse } => {
                    let c = eval(cond, &env, cx).map(|v| v.truthy()).unwrap_or(false);
                    if c {
                        self.items(then, env.clone(), cx, out, depth + 1);
                    } else if let Some(o) = orelse {
                        self.items(o, env.clone(), cx, out, depth + 1);
                    }
                }
                Item::For { name, index, list, body } => {
                    let l = eval(list, &env, cx).unwrap_or_default();
                    let items: Vec<Value> = match &l {
                        Value::List(l) => l.to_vec(),
                        Value::Map(m) => m.iter().map(|(_, v)| v.clone()).collect(),
                        Value::Num(n) => (0..(*n as usize).min(1000)).map(|i| Value::Num(i as f64)).collect(),
                        _ => vec![],
                    };
                    for (i, v) in items.into_iter().enumerate() {
                        let mut e = env.bind(name.clone(), v);
                        if let Some(ix) = index {
                            e = e.bind(ix.clone(), Value::Num(i as f64));
                        }
                        self.items(body, e, cx, out, depth + 1);
                        if *self.count >= MAX_NODES {
                            break;
                        }
                    }
                }
                Item::Node { kind, body } => {
                    if let Some(n) = self.node(kind, body, &env, cx, depth) {
                        out.push(n);
                    }
                }
                Item::Call { .. } => {}
            }
        }
    }

    fn props(&mut self, body: &Body, env: &Env, cx: &mut Ctx) -> (HashMap<Rc<str>, Value>, Env) {
        // a node's own lets come first: its properties may read them
        let mut env = env.clone();
        for item in &body.items {
            if let Item::Let { name, value } = item {
                let v = eval(value, &env, cx).unwrap_or_default();
                env = env.bind(name.clone(), v);
            }
        }
        let mut p = HashMap::new();
        for (k, e) in &body.props {
            match eval(e, &env, cx) {
                Ok(v) => {
                    p.insert(k.clone(), v);
                }
                Err(err) => {
                    cx.steps = cx.steps.min(1);
                    log_err(&self.owl.name, &format!("{k}: {err}"));
                }
            }
        }
        (p, env)
    }

    fn node(&mut self, kind: &Rc<str>, body: &Rc<Body>, env: &Env, cx: &mut Ctx, depth: usize) -> Option<Node> {
        *self.count += 1;
        if let Some(comp) = self.owl.components.get(kind).cloned() {
            let (p, _) = self.props(body, env, cx);
            // parameters from the use site, defaults in the component's own scope
            let mut cenv = Env::default();
            for (k, v) in &self.owl.states {
                cenv = cenv.bind(k.clone(), v.clone());
            }
            for s in &self.owl.sources {
                cenv = cenv.bind(s.name.clone(), s.value.clone());
            }
            for (name, def) in &comp.params {
                let v = match p.get(name) {
                    Some(v) => v.clone(),
                    None => def.as_ref().and_then(|d| eval(d, &cenv, cx).ok()).unwrap_or_default(),
                };
                cenv = cenv.bind(name.clone(), v);
            }
            let mut inner = Vec::new();
            self.items(&comp.body, cenv, cx, &mut inner, depth + 1);
            let wrap: HashMap<Rc<str>, Value> = p
                .into_iter()
                .filter(|(k, _)| COMMON.contains(&&**k) && !comp.params.iter().any(|(n, _)| n == k))
                .collect();
            if inner.len() == 1 && wrap.is_empty() {
                return inner.pop();
            }
            return Some(Node {
                kind: Rc::from(if inner.len() == 1 { "Box" } else { "Column" }),
                p: wrap,
                c: inner,
                canvas: None,
            });
        }
        let (p, nenv) = self.props(body, env, cx);
        if p.get("visible").is_some_and(|v| !v.truthy()) {
            return None;
        }
        let mut n = Node { kind: kind.clone(), p, c: Vec::new(), canvas: None };
        if &**kind == "Canvas" {
            n.canvas = Some((body.clone(), nenv));
            return Some(n);
        }
        let mut kids = Vec::new();
        // lets were applied for the props; the children see them too
        self.items_from(body, nenv, cx, &mut kids, depth + 1, true);
        n.c = kids;
        Some(n)
    }
}

/// Every .owl file in the Omalauncher folder, for `omaafk widgets` and the store.
pub fn dir() -> PathBuf {
    config_home().join("omarchy-widgets")
}

/// The language strings { } sets are picked by: en, ko, zh, or zht for Traditional Chinese
fn language() -> String {
    let l = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())
        .unwrap_or_default()
        .to_lowercase();
    if l.starts_with("zh_tw") || l.starts_with("zh_hk") {
        return "zht".into();
    }
    l.chars().take_while(|c| c.is_ascii_alphabetic()).collect()
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

pub fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config"))
}

pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".cache")).join("omaafk/owl")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_builds_a_widget() {
        let src = r#"widget "memory" {
          meta { description: "Memory"; version: "1.0"; license: "MIT"; owl: 11 }
          size: 3x2
          state n = 4
          let used = 3
          let total = 8
          let pct = total ? used / total * 100 : null
          component Stat(label, value, tint = accent) {
            Column { gap: 0
              Text { text: label; style: label }
              Text { text: value; style: title; color: tint }
            }
          }
          Column {
            Text { text: "${round(pct)}%"; style: title; color: pct > 85 ? red : foreground }
            Progress { value: pct }
            for x, i in range(n) { Text { text: "row ${i}: ${x * 2}" } }
            Row { Stat { label: "cpu"; value: "12%"; weight: 1 } }
            Canvas { circle(width / 2, height / 2, 10, fill: accent) }
          }
        }"#;
        let p = std::env::temp_dir().join("omaafk-test.owl");
        std::fs::write(&p, src).unwrap();
        let mut o = Owl::load(&p);
        assert!(o.error.is_none(), "{:?}", o.error);
        assert_eq!(o.size, (3.0, 2.0));
        let mut pal = Palette::new();
        pal.insert("accent".into(), [1.0, 0.0, 0.0, 1.0]);
        pal.insert("foreground".into(), [1.0; 4]);
        o.build(&pal, 200.0, 120.0, 0.0);
        let t = o.tree.as_ref().unwrap();
        assert_eq!(&*t.kind, "Column");
        assert_eq!(t.c[0].prop("text").show(), "38%");
        assert_eq!(t.c.len(), 1 + 1 + 4 + 1 + 1);
        assert_eq!(t.c[5].prop("text").show(), "row 3: 6");
    }

    /// OWL_CORPUS=dir: every widget.owl under it must load, build and paint without panicking
    #[test]
    fn store_corpus() {
        let Some(dir) = std::env::var_os("OWL_CORPUS") else { return };
        fn walk(d: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "owl") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(Path::new(&dir), &mut files);
        files.sort();
        let pal = palette();
        let painter = Painter::new(Rc::new(crate::widget::render::Fonts::load()));
        let (mut ok, mut failed) = (0, Vec::new());
        for f in &files {
            let mut o = Owl::load(f);
            match &o.error {
                None => {
                    ok += 1;
                    let (w, h) = draw::tile_dp(o.size);
                    let _ = painter.paint(&mut o, &pal, &|_, _| {}, 0.0, w, h, 1.0, 1.0);
                }
                Some(e) => failed.push(format!("{}: {e}", f.display())),
            }
        }
        for f in failed.iter().take(40) {
            eprintln!("{f}");
        }
        eprintln!("parsed {ok}/{}", files.len());
        assert!(ok * 100 >= files.len() * 90, "too many widgets fail to parse");
    }

    #[test]
    fn expressions() {
        let w = parse::parse(r#"widget "x" { let a = [3, 1, 2].sortBy(v => -v).take(2); let b = "81%" > 80; let c = fmtBytes(1536); let d = {x: {y: [5]}}.x.y.0 }"#).unwrap();
        let pal = Palette::new();
        let mut hist = HashMap::new();
        let mut cx = Ctx {
            palette: &pal,
            time: 0.0,
            used_time: false,
            tile: [0.0; 4],
            hist: &mut hist,
            generation: 0,
            steps: 0,
        };
        let vals: Vec<String> = w
            .body
            .decls
            .iter()
            .filter_map(|d| {
                if let Decl::Let { value, .. } = d {
                    Some(eval(value, &Env::default(), &mut cx).unwrap().show())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(vals, ["[3, 2]", "true", "1.5K", "5"]);
    }
}
