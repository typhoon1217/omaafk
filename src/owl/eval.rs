//! Evaluates OWL expressions: names, operators, the builtin functions of LANGUAGE.md.

use super::parse::{E, Expr};
use super::value::{Func, Gradient, Value, from_json, num_text, to_json};
use std::collections::HashMap;
use std::rc::Rc;

/// Lexical scope: a linked list of bindings, so a lambda's captured scope never points at itself.
#[derive(Clone, Debug, Default)]
pub struct Env(Option<Rc<Bind>>);

#[derive(Debug)]
struct Bind {
    name: Rc<str>,
    val: Value,
    parent: Env,
}

impl Env {
    pub fn bind(&self, name: Rc<str>, val: Value) -> Env {
        Env(Some(Rc::new(Bind { name, val, parent: self.clone() })))
    }
    pub fn lookup(&self, name: &str) -> Option<Value> {
        let mut e = self;
        while let Some(b) = &e.0 {
            if &*b.name == name {
                return Some(b.val.clone());
            }
            e = &b.parent;
        }
        None
    }
}

#[derive(Default)]
pub struct Hist {
    seen: u64,
    vals: std::collections::VecDeque<Value>,
    prev: Value,
    cur: Value,
}

pub type Palette = HashMap<String, [f32; 4]>;

pub struct Ctx<'a> {
    pub palette: &'a Palette,
    pub time: f64,
    pub used_time: bool,
    /// tileWidth, tileHeight (dp), cols, rows
    pub tile: [f64; 4],
    pub hist: &'a mut HashMap<usize, Hist>,
    /// bumped whenever a source delivers: history() and prev() sample on it
    pub generation: u64,
    pub steps: u64,
}

const MAX_STEPS: u64 = 400_000;
const MAX_LIST: usize = 1000;

pub type R = Result<Value, String>;

fn lst(mut v: Vec<Value>) -> Value {
    v.truncate(MAX_LIST);
    Value::list(v)
}

pub fn color_of(v: &Value, pal: &Palette) -> Option<[f32; 4]> {
    match v {
        Value::Color(c) => Some(*c),
        Value::Str(s) if s.starts_with('#') => super::lex::parse_hex(s),
        Value::Str(s) => pal.get(&**s).copied(),
        _ => None,
    }
}

fn compare(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (a.num(), b.num()) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or_else(|| x.is_nan().cmp(&y.is_nan())),
        _ => a.show().cmp(&b.show()),
    }
}

fn arith(op: &str, a: &Value, b: &Value) -> Value {
    let (Some(x), Some(y)) = (a.num(), b.num()) else { return Value::Null };
    Value::Num(match op {
        "-" => x - y,
        "*" => x * y,
        "/" if y == 0.0 => 0.0,
        "/" => x / y,
        "%" if y == 0.0 => 0.0,
        "%" => ((x % y) + y) % y,
        _ => unreachable!(),
    })
}

pub fn hash_of(vals: &[Value]) -> f64 {
    let mut h: u32 = 0x811c9dc5;
    for (i, v) in vals.iter().enumerate() {
        if i > 0 {
            h = h.wrapping_mul(0x01000193);
        }
        for u in v.show().encode_utf16() {
            h = (h ^ u as u32).wrapping_mul(0x01000193);
        }
    }
    h ^= h >> 16;
    h = h.wrapping_mul(0x85ebca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2ae35);
    h ^= h >> 16;
    h as f64 / 4294967296.0
}

pub fn fixed(x: f64, d: i64) -> String {
    if !x.is_finite() {
        return num_text(x);
    }
    let d = d.clamp(0, 10) as usize;
    // round half up on the decimal digits, as the reference does
    let p = 10f64.powi(d as i32);
    let r = ((x.abs() * p) + 0.5 + 1e-9).floor() / p;
    let s = format!("{:.*}", d, r);
    if x < 0.0 && r != 0.0 { format!("-{s}") } else { s }
}

fn round_to(x: f64, d: i64) -> f64 {
    let p = 10f64.powi(d.clamp(-15, 15) as i32);
    (x * p + 0.5).floor() / p
}

fn js_split(s: &str, sep: &str) -> Vec<Value> {
    if sep.is_empty() {
        s.chars().map(|c| Value::str(&c.to_string())).collect()
    } else {
        s.split(sep).map(Value::str).collect()
    }
}

fn sh_quote(v: &Value) -> String {
    let t = if v.is_null() { String::new() } else { v.text() };
    format!("'{}'", t.replace('\'', "'\\''"))
}

fn enc(v: &Value) -> String {
    let t = if v.is_null() { String::new() } else { v.text() };
    let mut out = String::new();
    for b in t.bytes() {
        if b.is_ascii_alphanumeric() || b".-*_".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn fmt_bytes(mut v: f64) -> String {
    let units = ["B", "K", "M", "G", "T", "P"];
    let mut u = 0;
    while v.abs() >= 1024.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{}B", v.trunc() as i64)
    } else {
        format!("{}{}", fixed(v, if v < 10.0 { 1 } else { 0 }), units[u])
    }
}

fn fmt_duration(s: f64) -> String {
    let s = s.trunc().max(0.0) as i64;
    let (d, h, m) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {}s", s % 60)
    } else {
        format!("{s}s")
    }
}

fn fmt_ago(s: f64) -> String {
    let s = s.max(0.0);
    if s < 60.0 {
        "now".into()
    } else if s < 3600.0 {
        format!("{}m", (s / 60.0) as i64)
    } else if s < 86400.0 {
        format!("{}h", (s / 3600.0) as i64)
    } else {
        format!("{}d", (s / 86400.0) as i64)
    }
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// java.time patterns: yyyy MM MMM d dd EEE EEEE HH hh mm ss a, 'quoted text'
pub fn fmt_time(secs: f64, pattern: &str, zone: Option<&str>) -> Option<String> {
    let ts = jiff::Timestamp::from_millisecond((secs * 1000.0) as i64).ok()?;
    let tz = match zone {
        Some(z) => jiff::tz::TimeZone::get(z).ok()?,
        None => jiff::tz::TimeZone::system(),
    };
    let z = ts.to_zoned(tz);
    let (y, mo, d) = (z.year() as i64, z.month() as usize, z.day() as i64);
    let (h, mi, s) = (z.hour() as i64, z.minute() as i64, z.second() as i64);
    let dow = z.weekday().to_sunday_zero_offset() as usize;
    let pad = |v: i64, n: usize| format!("{v:0n$}");
    let mut out = String::new();
    let cs: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c == '\'' {
            let close = cs[i + 1..].iter().position(|&x| x == '\'')? + i + 1;
            if close == i + 1 {
                out.push('\'');
            } else {
                out.extend(&cs[i + 1..close]);
            }
            i = close + 1;
            continue;
        }
        if !c.is_ascii_alphabetic() {
            out.push(c);
            i += 1;
            continue;
        }
        let mut n = 1;
        while cs.get(i + n) == Some(&c) {
            n += 1;
        }
        i += n;
        match c {
            'y' | 'u' => out.push_str(&if n == 2 { pad(y % 100, 2) } else { pad(y, n) }),
            'M' | 'L' => out.push_str(&match n {
                5 => MONTHS[mo - 1][..1].to_owned(),
                4 => MONTHS[mo - 1].to_owned(),
                3 => MONTHS[mo - 1][..3].to_owned(),
                _ => pad(mo as i64, n),
            }),
            'd' => out.push_str(&pad(d, n)),
            'E' | 'e' | 'c' => out.push_str(&match n {
                5 => DAYS[dow][..1].to_owned(),
                4 => DAYS[dow].to_owned(),
                1 | 2 if c != 'E' => format!("{}", (dow + 6) % 7 + 1),
                _ => DAYS[dow][..3].to_owned(),
            }),
            'H' => out.push_str(&pad(h, n)),
            'k' => out.push_str(&pad(if h == 0 { 24 } else { h }, n)),
            'h' => out.push_str(&pad(if h % 12 == 0 { 12 } else { h % 12 }, n)),
            'K' => out.push_str(&pad(h % 12, n)),
            'm' => out.push_str(&pad(mi, n)),
            's' => out.push_str(&pad(s, n)),
            'S' => out.push_str(&format!("{:03}000000", z.millisecond())[..n.min(9)]),
            'a' => out.push_str(if h < 12 { "AM" } else { "PM" }),
            'D' => out.push_str(&pad(z.day_of_year() as i64, n)),
            'Q' | 'q' => out.push_str(&format!("{}", (mo - 1) / 3 + 1)),
            'Z' | 'x' | 'X' => {
                let off = z.offset().seconds() / 60;
                let sign = if off < 0 { '-' } else { '+' };
                let a = off.abs();
                out.push_str(&format!("{sign}{:02}{}{:02}", a / 60, if n >= 3 && c != 'Z' { ":" } else { "" }, a % 60));
            }
            _ => return None,
        }
    }
    Some(out)
}

fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim();
    if let Ok(ts) = s.parse::<jiff::Timestamp>() {
        return Some(ts.as_millisecond() as f64 / 1000.0);
    }
    if let Ok(dt) = s.parse::<jiff::civil::DateTime>() {
        return dt.to_zoned(jiff::tz::TimeZone::system()).ok().map(|z| z.timestamp().as_millisecond() as f64 / 1000.0);
    }
    if let Ok(d) = s.parse::<jiff::civil::Date>() {
        return d.to_zoned(jiff::tz::TimeZone::system()).ok().map(|z| z.timestamp().as_millisecond() as f64 / 1000.0);
    }
    None
}

fn hsl(h: f64, s: f64, l: f64, a: f64) -> Value {
    let hh = ((h % 360.0) + 360.0) % 360.0 / 60.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (hh % 2.0 - 1.0).abs());
    let t = match hh as i64 {
        0 => [c, x, 0.0],
        1 => [x, c, 0.0],
        2 => [0.0, c, x],
        3 => [0.0, x, c],
        4 => [x, 0.0, c],
        _ => [c, 0.0, x],
    };
    let m = l - c / 2.0;
    let ch = |v: f64| (v.clamp(0.0, 1.0)) as f32;
    Value::Color([ch(t[0] + m), ch(t[1] + m), ch(t[2] + m), ch(a)])
}

pub fn eval(e: &E, env: &Env, cx: &mut Ctx) -> R {
    cx.steps += 1;
    if cx.steps > MAX_STEPS {
        return Err("too much work in one update".into());
    }
    Ok(match &**e {
        Expr::Lit(v) => v.clone(),
        Expr::Interp(parts) => {
            let mut s = String::new();
            for p in parts {
                match eval(p, env, cx)? {
                    Value::Str(t) => s.push_str(&t),
                    v => s.push_str(&v.text()),
                }
            }
            Value::str(&s)
        }
        Expr::Name(n) => name(n, env, cx),
        Expr::List(items) => {
            let mut v = Vec::with_capacity(items.len());
            for i in items {
                v.push(eval(i, env, cx)?);
            }
            lst(v)
        }
        Expr::Map(entries) => {
            let mut m = Vec::with_capacity(entries.len());
            for (k, x) in entries {
                m.push((k.clone(), eval(x, env, cx)?));
            }
            Value::Map(Rc::new(m))
        }
        Expr::Member(x, n) => {
            let v = eval(x, env, cx)?;
            member(&v, n)
        }
        Expr::Index(x, i) => {
            let v = eval(x, env, cx)?;
            let i = eval(i, env, cx)?;
            index(&v, &i)
        }
        Expr::Unary(op, x) => {
            let v = eval(x, env, cx)?;
            if *op == "!" { Value::Bool(!v.truthy()) } else { v.num().map(|n| Value::Num(-n)).unwrap_or_default() }
        }
        Expr::Bin(op, a, b) => {
            match *op {
                "&&" => {
                    let x = eval(a, env, cx)?;
                    return if x.truthy() { eval(b, env, cx) } else { Ok(x) };
                }
                "||" => {
                    let x = eval(a, env, cx)?;
                    return if x.truthy() { Ok(x) } else { eval(b, env, cx) };
                }
                "??" => {
                    let x = eval(a, env, cx)?;
                    return if x.is_null() { eval(b, env, cx) } else { Ok(x) };
                }
                _ => {}
            }
            let x = eval(a, env, cx)?;
            let y = eval(b, env, cx)?;
            binary(op, &x, &y)
        }
        Expr::Cond(c, a, b) => {
            if eval(c, env, cx)?.truthy() {
                eval(a, env, cx)?
            } else {
                eval(b, env, cx)?
            }
        }
        Expr::Lambda(params, body) => {
            Value::Func(Rc::new(Func { params: params.clone(), body: body.clone(), env: env.clone() }))
        }
        Expr::Call { name, args, named: _ } => return call(e, name, args, env, cx),
    })
}

pub fn binary(op: &str, x: &Value, y: &Value) -> Value {
    match op {
        "+" => match (x, y) {
            (Value::Num(a), Value::Num(b)) => Value::Num(a + b),
            (Value::List(a), Value::List(b)) => lst(a.iter().chain(b.iter()).cloned().collect()),
            (Value::Str(_), _) | (_, Value::Str(_)) => {
                let a = if let Value::Str(s) = x { s.to_string() } else { x.text() };
                let b = if let Value::Str(s) = y { s.to_string() } else { y.text() };
                Value::str(&(a + &b))
            }
            _ => match (x.num(), y.num()) {
                (Some(a), Some(b)) => Value::Num(a + b),
                _ => Value::Null,
            },
        },
        "-" | "*" | "/" | "%" => arith(op, x, y),
        "==" => Value::Bool(x.loose_equals(y)),
        "!=" => Value::Bool(!x.loose_equals(y)),
        "<" | "<=" | ">" | ">=" => {
            if x.is_null() || y.is_null() || x.num().is_some_and(f64::is_nan) || y.num().is_some_and(f64::is_nan) {
                return Value::Bool(false);
            }
            let c = compare(x, y);
            Value::Bool(match op {
                "<" => c.is_lt(),
                "<=" => c.is_le(),
                ">" => c.is_gt(),
                _ => c.is_ge(),
            })
        }
        _ => Value::Null,
    }
}

fn name(n: &str, env: &Env, cx: &mut Ctx) -> Value {
    if let Some(v) = env.lookup(n) {
        return v;
    }
    match n {
        "time" => {
            cx.used_time = true;
            Value::Num(cx.time)
        }
        "tileWidth" => Value::Num(cx.tile[0]),
        "tileHeight" => Value::Num(cx.tile[1]),
        "cols" => Value::Num(cx.tile[2]),
        "rows" => Value::Num(cx.tile[3]),
        "screenWidth" => Value::Num(cx.tile[0]),
        "screenHeight" => Value::Num(cx.tile[1]),
        "corners" => Value::Num(0.0),
        "pi" => Value::Num(std::f64::consts::PI),
        // a Linux host: the widget may run commands; no screen of its own to rotate
        "linux" => Value::Bool(true),
        "landscape" => Value::Bool(true),
        "phone" => Value::Bool(false),
        "transparent" => Value::Color([0.0; 4]),
        _ => cx.palette.get(n).map(|c| Value::Color(*c)).unwrap_or_default(),
    }
}

pub fn member(v: &Value, n: &str) -> Value {
    match v {
        Value::Map(_) => v.get(n),
        Value::List(l) => {
            if let Ok(i) = n.parse::<i64>() {
                let i = if i < 0 { l.len() as i64 + i } else { i };
                return l.get(i as usize).cloned().unwrap_or_default();
            }
            if n == "length" { Value::Num(l.len() as f64) } else { Value::Null }
        }
        Value::Str(s) if n == "length" => Value::Num(s.encode_utf16().count() as f64),
        _ => Value::Null,
    }
}

fn index(v: &Value, i: &Value) -> Value {
    match v {
        Value::List(l) => {
            let Some(k) = i.num() else { return Value::Null };
            let k = k.trunc() as i64;
            let k = if k < 0 { l.len() as i64 + k } else { k };
            if k < 0 { Value::Null } else { l.get(k as usize).cloned().unwrap_or_default() }
        }
        Value::Map(_) => v.get(&i.show()),
        Value::Str(s) => {
            let Some(k) = i.num() else { return Value::Null };
            let chars: Vec<char> = s.chars().collect();
            let k = k.trunc() as i64;
            let k = if k < 0 { chars.len() as i64 + k } else { k };
            if k < 0 {
                Value::Null
            } else {
                chars.get(k as usize).map(|c| Value::str(&c.to_string())).unwrap_or_default()
            }
        }
        _ => Value::Null,
    }
}

pub fn call_fn(f: &Value, args: &[Value], cx: &mut Ctx) -> R {
    let Value::Func(f) = f else { return Err("expected a function".into()) };
    let mut env = f.env.clone();
    for (i, p) in f.params.iter().enumerate() {
        env = env.bind(p.clone(), args.get(i).cloned().unwrap_or_default());
    }
    eval(&f.body, &env, cx)
}

fn s(v: &Value) -> String {
    match v {
        Value::Str(s) => s.to_string(),
        Value::Null => String::new(),
        v => v.show(),
    }
}

fn call(e: &E, name: &str, args: &[E], env: &Env, cx: &mut Ctx) -> R {
    // a function held in a variable
    if let Some(f @ Value::Func(_)) = env.lookup(name) {
        let mut a = Vec::with_capacity(args.len());
        for x in args {
            a.push(eval(x, env, cx)?);
        }
        return call_fn(&f, &a, cx);
    }
    let key = Rc::as_ptr(e) as *const () as usize;
    let mut a = Vec::with_capacity(args.len());
    for x in args {
        a.push(eval(x, env, cx)?);
    }
    let n = |i: usize| a.get(i).and_then(Value::num);
    let nd = |i: usize, d: f64| a.get(i).and_then(Value::num).unwrap_or(d);
    let arg = |i: usize| a.get(i).cloned().unwrap_or_default();
    let st = |i: usize| a.get(i).map(s).unwrap_or_default();
    let list = |i: usize| a.get(i).and_then(|v| v.as_list().map(|l| l.to_vec())).unwrap_or_default();
    let math = |f: fn(f64) -> f64| n(0).map(|x| Value::Num(f(x))).unwrap_or_default();
    // obj.f(x) where obj's field f is a function, like str.pts(n)
    if let Some(Value::Map(_)) = a.first()
        && let f @ Value::Func(_) = a[0].get(name)
    {
        return call_fn(&f, &a[1..], cx);
    }
    Ok(match name {
        "min" | "max" => {
            let pick = |x: f64, y: f64| if name == "min" { x.min(y) } else { x.max(y) };
            if a.len() == 1 {
                list(0).iter().filter_map(Value::num).reduce(pick).map(Value::Num).unwrap_or_default()
            } else {
                let miss = if name == "min" { f64::MAX } else { -f64::MAX };
                a.iter().map(|v| v.num().unwrap_or(miss)).reduce(pick).map(Value::Num).unwrap_or_default()
            }
        }
        "clamp" => {
            let (x, lo, mut hi) = (nd(0, 0.0), nd(1, 0.0), nd(2, 0.0));
            if hi < lo {
                hi = lo;
            }
            Value::Num(x.clamp(lo, hi))
        }
        "lerp" => Value::Num(nd(0, 0.0) + (nd(1, 0.0) - nd(0, 0.0)) * nd(2, 0.0)),
        "round" => n(0).map(|x| Value::Num(round_to(x, nd(1, 0.0) as i64))).unwrap_or_default(),
        "floor" => math(f64::floor),
        "ceil" => math(f64::ceil),
        "abs" => math(f64::abs),
        "sqrt" => math(f64::sqrt),
        "sin" => math(f64::sin),
        "cos" => math(f64::cos),
        "tan" => math(f64::tan),
        "asin" => math(f64::asin),
        "acos" => math(f64::acos),
        "exp" => math(f64::exp),
        "log" => math(f64::ln),
        "rad" => math(f64::to_radians),
        "deg" => math(f64::to_degrees),
        "sign" => math(|x| {
            if x > 0.0 {
                1.0
            } else if x < 0.0 {
                -1.0
            } else {
                x
            }
        }),
        "pow" => match (n(0), n(1)) {
            (Some(x), Some(y)) => Value::Num(x.powf(y)),
            _ => Value::Null,
        },
        "atan2" => Value::Num(nd(0, 0.0).atan2(nd(1, 0.0))),
        "hypot" => Value::Num(nd(0, 0.0).hypot(nd(1, 0.0))),
        "num" => n(0).map(Value::Num).unwrap_or_else(|| arg(1)),
        "int" => n(0).map(|x| Value::Num(x.trunc())).unwrap_or_default(),
        "str" => Value::str(&st(0)),
        "len" => Value::Num(match &arg(0) {
            Value::List(l) => l.len(),
            Value::Map(m) => m.len(),
            Value::Str(s) => s.encode_utf16().count(),
            _ => 0,
        } as f64),
        "trim" => Value::str(st(0).trim()),
        "upper" => Value::str(&st(0).to_uppercase()),
        "lower" => Value::str(&st(0).to_lowercase()),
        "capitalize" => {
            let t = st(0);
            let mut c = t.chars();
            Value::str(&c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default())
        }
        "lines" => lst(st(0).lines().filter(|l| !l.trim().is_empty()).map(Value::str).collect()),
        "words" => lst(st(0).split_whitespace().map(Value::str).collect()),
        "split" => lst(js_split(&st(0), &st(1))),
        "join" => {
            let sep = if a.len() > 1 { st(1) } else { String::new() };
            Value::str(&list(0).iter().map(s).collect::<Vec<_>>().join(&sep))
        }
        "replace" => {
            let (t, f, r) = (st(0), st(1), st(2));
            if f.is_empty() {
                Value::str(&js_split(&t, "").iter().map(s).collect::<Vec<_>>().join(&r))
            } else {
                Value::str(&t.replace(&f, &r))
            }
        }
        "sh" => Value::str(&sh_quote(&arg(0))),
        "enc" => Value::str(&enc(&arg(0))),
        "startsWith" => Value::Bool(st(0).starts_with(&st(1))),
        "endsWith" => Value::Bool(st(0).ends_with(&st(1))),
        "contains" => Value::Bool(match &arg(0) {
            Value::List(l) => l.iter().any(|x| x.equals(&arg(1))),
            Value::Map(m) => m.iter().any(|(k, _)| **k == *st(1)),
            _ => st(0).contains(&st(1)),
        }),
        "sub" => {
            let c: Vec<char> = st(0).chars().collect();
            let len = c.len() as i64;
            let f = nd(1, 0.0) as i64;
            let from = (if f < 0 { len + f } else { f }).clamp(0, len);
            let t = nd(2, len as f64) as i64;
            let to = (if t < 0 { len + t } else { t }).clamp(from, len);
            Value::str(&c[from as usize..to as usize].iter().collect::<String>())
        }
        "pad" => {
            let (t, w) = (st(0), nd(1, 0.0) as i64);
            let ch = st(2).chars().next().unwrap_or(' ');
            let n = t.chars().count() as i64;
            if w >= 0 {
                Value::str(&(std::iter::repeat_n(ch, (w - n).max(0) as usize).collect::<String>() + &t))
            } else {
                Value::str(&(t + &std::iter::repeat_n(ch, (-w - n).max(0) as usize).collect::<String>()))
            }
        }
        "fixed" => n(0).map(|x| Value::str(&fixed(x, nd(1, 0.0) as i64))).unwrap_or_default(),
        "fmtBytes" => n(0).map(|x| Value::str(&fmt_bytes(x))).unwrap_or_default(),
        "fmtDuration" => n(0).map(|x| Value::str(&fmt_duration(x))).unwrap_or_default(),
        "fmtAgo" => match (n(0), n(1)) {
            (Some(t), Some(now)) => Value::str(&fmt_ago(now - t)),
            _ => Value::Null,
        },
        "fmtNum" => n(0)
            .map(|x| {
                let o = arg(1);
                let digits = o.num().or_else(|| o.get("digits").num());
                let compact = o.get("compact").truthy();
                if compact && x.abs() >= 1000.0 {
                    let units = ["", "k", "M", "B", "T"];
                    let mut v = x;
                    let mut u = 0;
                    while v.abs() >= 1000.0 && u < units.len() - 1 {
                        v /= 1000.0;
                        u += 1;
                    }
                    Value::str(&format!(
                        "{}{}",
                        fixed(v, digits.unwrap_or(if v.abs() < 10.0 { 1.0 } else { 0.0 }) as i64),
                        units[u]
                    ))
                } else {
                    let t = fixed(x, digits.unwrap_or(0.0) as i64);
                    let (int, frac) = t
                        .split_once('.')
                        .map(|(a, b)| (a.to_owned(), format!(".{b}")))
                        .unwrap_or((t.clone(), String::new()));
                    let neg = int.starts_with('-');
                    let digits: Vec<char> = int.trim_start_matches('-').chars().collect();
                    let mut g = String::new();
                    for (i, c) in digits.iter().enumerate() {
                        if i > 0 && (digits.len() - i).is_multiple_of(3) {
                            g.push(',');
                        }
                        g.push(*c);
                    }
                    Value::str(&format!("{}{g}{frac}", if neg { "-" } else { "" }))
                }
            })
            .unwrap_or_default(),
        "fmtTime" => match n(0) {
            Some(t) if t.is_finite() => {
                let z = if a.len() > 2 && !arg(2).is_null() { Some(st(2)) } else { None };
                fmt_time(t, &st(1), z.as_deref()).map(|x| Value::str(&x)).unwrap_or_default()
            }
            _ => Value::Null,
        },
        "parseTime" => parse_time(&st(0)).map(Value::Num).unwrap_or_default(),
        "match" | "matchAll" => {
            let re = regex_lite::Regex::new(&st(1)).map_err(|e| format!("bad regex: {e}"))?;
            let t = st(0);
            let groups = |c: regex_lite::Captures| -> Value {
                if c.len() > 1 {
                    lst((1..c.len()).map(|i| c.get(i).map(|m| Value::str(m.as_str())).unwrap_or_default()).collect())
                } else {
                    Value::str(c.get(0).map(|m| m.as_str()).unwrap_or(""))
                }
            };
            if name == "match" {
                re.captures(&t).map(groups).unwrap_or_default()
            } else {
                lst(re
                    .captures_iter(&t)
                    .take(MAX_LIST)
                    .map(|c| {
                        if c.len() > 1 {
                            groups(c)
                        } else {
                            lst(vec![Value::str(c.get(0).map(|m| m.as_str()).unwrap_or(""))])
                        }
                    })
                    .collect())
            }
        }
        "parseJson" => from_json(&st(0)).unwrap_or_else(|| arg(0)),
        "toJson" => Value::str(&to_json(&arg(0))),
        "range" => {
            let (from, to) = if a.len() == 1 { (0.0, nd(0, 0.0)) } else { (nd(0, 0.0), nd(1, 0.0)) };
            let mut step = nd(2, 1.0);
            if step == 0.0 {
                step = 1.0;
            }
            let mut out = Vec::new();
            let mut x = from;
            while ((step > 0.0 && x < to) || (step < 0.0 && x > to)) && out.len() < MAX_LIST {
                out.push(Value::Num(x));
                x += step;
            }
            Value::list(out)
        }
        "map" | "filter" | "find" | "any" | "all" | "sortBy" | "groupBy" | "count" | "sum" | "avg" | "reduce"
        | "scan"
            if a.len() > 1 || matches!(name, "count" | "sum" | "avg") =>
        {
            let l = list(0);
            cx.steps += l.len() as u64;
            let f = arg(1);
            let has_f = matches!(f, Value::Func(_));
            match name {
                "map" => {
                    let mut out = Vec::with_capacity(l.len());
                    for (i, v) in l.iter().enumerate() {
                        out.push(call_fn(&f, &[v.clone(), Value::Num(i as f64)], cx)?);
                    }
                    lst(out)
                }
                "filter" => {
                    let mut out = Vec::new();
                    for (i, v) in l.iter().enumerate() {
                        if call_fn(&f, &[v.clone(), Value::Num(i as f64)], cx)?.truthy() {
                            out.push(v.clone());
                        }
                    }
                    lst(out)
                }
                "find" => {
                    for v in &l {
                        if call_fn(&f, std::slice::from_ref(v), cx)?.truthy() {
                            return Ok(v.clone());
                        }
                    }
                    Value::Null
                }
                "any" | "all" => {
                    let want = name == "any";
                    for v in &l {
                        if call_fn(&f, std::slice::from_ref(v), cx)?.truthy() == want {
                            return Ok(Value::Bool(want));
                        }
                    }
                    Value::Bool(!want)
                }
                "count" => {
                    if !has_f {
                        return Ok(Value::Num(l.len() as f64));
                    }
                    let mut c = 0;
                    for v in &l {
                        if call_fn(&f, std::slice::from_ref(v), cx)?.truthy() {
                            c += 1;
                        }
                    }
                    Value::Num(c as f64)
                }
                "sum" | "avg" => {
                    if l.is_empty() && name == "avg" {
                        return Ok(Value::Null);
                    }
                    let mut t = 0.0;
                    for v in &l {
                        let x = if has_f { call_fn(&f, std::slice::from_ref(v), cx)? } else { v.clone() };
                        t += x.num().unwrap_or(0.0);
                    }
                    Value::Num(if name == "avg" { t / l.len() as f64 } else { t })
                }
                "sortBy" => {
                    let mut keyed = Vec::with_capacity(l.len());
                    for v in &l {
                        keyed.push((v.clone(), call_fn(&f, std::slice::from_ref(v), cx)?));
                    }
                    keyed.sort_by(|p, q| compare(&p.1, &q.1));
                    lst(keyed.into_iter().map(|p| p.0).collect())
                }
                "groupBy" => {
                    let mut out: Vec<(Rc<str>, Vec<Value>)> = Vec::new();
                    for v in &l {
                        let k = call_fn(&f, std::slice::from_ref(v), cx)?.show();
                        match out.iter_mut().find(|(x, _)| **x == *k) {
                            Some((_, items)) => items.push(v.clone()),
                            None => out.push((Rc::from(k), vec![v.clone()])),
                        }
                    }
                    Value::Map(Rc::new(out.into_iter().map(|(k, v)| (k, Value::list(v))).collect()))
                }
                _ => {
                    // reduce, scan
                    let mut acc = arg(2);
                    let mut steps = Vec::new();
                    for (i, v) in l.iter().enumerate() {
                        acc = call_fn(&f, &[acc, v.clone(), Value::Num(i as f64)], cx)?;
                        if name == "scan" {
                            steps.push(acc.clone());
                        }
                    }
                    if name == "scan" { lst(steps) } else { acc }
                }
            }
        }
        "sort" => {
            let mut l = list(0);
            l.sort_by(compare);
            lst(l)
        }
        "reverse" => {
            let mut l = list(0);
            l.reverse();
            lst(l)
        }
        "take" | "drop" => {
            let k = nd(1, 0.0).max(0.0) as usize;
            if let Value::Str(t) = arg(0) {
                let c: Vec<char> = t.chars().collect();
                let k = k.min(c.len());
                Value::str(&if name == "take" { c[..k].iter().collect::<String>() } else { c[k..].iter().collect() })
            } else {
                let l = list(0);
                let k = k.min(l.len());
                lst(if name == "take" { l[..k].to_vec() } else { l[k..].to_vec() })
            }
        }
        "first" => list(0).first().cloned().unwrap_or_default(),
        "last" => list(0).last().cloned().unwrap_or_default(),
        "indexOf" => Value::Num(list(0).iter().position(|x| x.equals(&arg(1))).map(|i| i as f64).unwrap_or(-1.0)),
        "unique" => {
            let mut out: Vec<Value> = Vec::new();
            for v in list(0) {
                if !out.iter().any(|x| x.equals(&v)) {
                    out.push(v);
                }
            }
            lst(out)
        }
        "chunk" => {
            let k = nd(1, 1.0).max(1.0) as usize;
            lst(list(0).chunks(k).map(|c| Value::list(c.to_vec())).collect())
        }
        "flatten" => {
            fn flat(l: &[Value], depth: i64, out: &mut Vec<Value>) {
                for v in l {
                    match v {
                        Value::List(x) if depth > 0 => flat(x, depth - 1, out),
                        v => out.push(v.clone()),
                    }
                }
            }
            let mut out = Vec::new();
            flat(&list(0), nd(1, 1.0).min(64.0) as i64, &mut out);
            lst(out)
        }
        "hash" => Value::Num(hash_of(&a)),
        "lang" => Value::str("en"),
        "keys" => match arg(0) {
            Value::Map(m) => lst(m.iter().map(|(k, _)| Value::Str(k.clone())).collect()),
            _ => Value::list(vec![]),
        },
        "values" => match arg(0) {
            Value::Map(m) => lst(m.iter().map(|(_, v)| v.clone()).collect()),
            _ => Value::list(vec![]),
        },
        "entries" => match arg(0) {
            Value::Map(m) => lst(m
                .iter()
                .map(|(k, v)| {
                    Value::Map(Rc::new(vec![(Rc::from("key"), Value::Str(k.clone())), (Rc::from("value"), v.clone())]))
                })
                .collect()),
            _ => Value::list(vec![]),
        },
        "get" => {
            let v = member(&arg(0), &st(1));
            if v.is_null() { arg(2) } else { v }
        }
        "merge" => {
            let mut out: Vec<(Rc<str>, Value)> = Vec::new();
            for m in &a {
                if let Value::Map(m) = m {
                    for (k, v) in m.iter() {
                        match out.iter_mut().find(|(x, _)| x == k) {
                            Some(slot) => slot.1 = v.clone(),
                            None => out.push((k.clone(), v.clone())),
                        }
                    }
                }
            }
            Value::Map(Rc::new(out))
        }
        "set" | "remove" => {
            let (v, k) = (arg(0), arg(1));
            match v {
                Value::List(l) => {
                    let mut l = l.to_vec();
                    if let Some(i) = k.num().map(|i| i as i64) {
                        let i = if i < 0 { l.len() as i64 + i } else { i } as usize;
                        if i < l.len() {
                            if name == "set" {
                                l[i] = arg(2);
                            } else {
                                l.remove(i);
                            }
                        }
                    }
                    lst(l)
                }
                Value::Map(m) => {
                    let key = k.show();
                    let mut m: Vec<_> = m.iter().filter(|(x, _)| **x != *key).cloned().collect();
                    if name == "set" {
                        m.push((Rc::from(key), arg(2)));
                    }
                    Value::Map(Rc::new(m))
                }
                o => o,
            }
        }
        "rgb" => {
            let ch = |v: f64| (v.clamp(0.0, 255.0) / 255.0) as f32;
            Value::Color([ch(nd(0, 0.0)), ch(nd(1, 0.0)), ch(nd(2, 0.0)), nd(3, 1.0).clamp(0.0, 1.0) as f32])
        }
        "hsl" => hsl(nd(0, 0.0), nd(1, 0.0), nd(2, 0.0), nd(3, 1.0)),
        "alpha" => match color_of(&arg(0), cx.palette) {
            Some(mut c) => {
                c[3] *= nd(1, 1.0).clamp(0.0, 1.0) as f32;
                Value::Color(c)
            }
            None => return Err("alpha() needs a color".into()),
        },
        "mix" => match (color_of(&arg(0), cx.palette), color_of(&arg(1), cx.palette)) {
            (Some(x), Some(y)) => {
                let t = nd(2, 0.5).clamp(0.0, 1.0) as f32;
                Value::Color([0, 1, 2, 3].map(|i| x[i] * (1.0 - t) + y[i] * t))
            }
            _ => return Err("mix() needs colors".into()),
        },
        "linear" | "radial" => {
            let k = if name == "linear" { 4 } else { 3 };
            let colors: Vec<[f32; 4]> = list(k).iter().filter_map(|v| color_of(v, cx.palette)).collect();
            if colors.len() < 2 {
                return Err("a gradient needs at least two colors".into());
            }
            Value::Grad(Rc::new(Gradient {
                radial: name == "radial",
                coords: (0..k).map(|i| nd(i, 0.0) as f32).collect(),
                colors,
            }))
        }
        "spring" | "tween" => Value::Null,
        "history" => {
            let v = arg(0);
            let cap = nd(1, 60.0).clamp(1.0, MAX_LIST as f64) as usize;
            let h = cx.hist.entry(key).or_default();
            if h.seen != cx.generation {
                h.seen = cx.generation;
                if !v.is_null() {
                    h.vals.push_back(v);
                }
                while h.vals.len() > cap {
                    h.vals.pop_front();
                }
            }
            Value::list(h.vals.iter().cloned().collect())
        }
        "prev" => {
            let v = arg(0);
            let h = cx.hist.entry(key).or_default();
            if h.seen != cx.generation {
                h.seen = cx.generation;
                h.prev = std::mem::replace(&mut h.cur, v);
            }
            h.prev.clone()
        }
        "weatherIcon" => Value::str(weather_icon(nd(0, 0.0) as i64, arg(1).truthy())),
        "toBase64" | "fromBase64" => Value::Null,
        "random" | "shuffle" => Value::Null,
        _ => return Err(format!("{name}() is not available here")),
    })
}

fn weather_icon(code: i64, night: bool) -> &'static str {
    match code {
        0 | 1 => {
            if night {
                "🌙"
            } else {
                "☀️"
            }
        }
        2 => "⛅",
        3 => "☁️",
        45 | 48 => "🌫️",
        51..=67 | 80..=82 => "🌧️",
        71..=77 | 85 | 86 => "❄️",
        95..=99 => "⛈️",
        _ => "🌡️",
    }
}
