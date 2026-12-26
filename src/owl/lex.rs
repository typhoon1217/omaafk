//! OWL tokens, as the reference lexer (Owl.js `lex`) reads them.

use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Ident(Rc<str>),
    Num(f64),
    /// `3x2`: a pair, the size of a tile in cells
    Pair(f64, f64),
    /// `#rrggbb`
    Color([f32; 4]),
    Str(Vec<Part>),
    Punct(&'static str),
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Lit(String),
    /// byte range of the code inside `${ }`
    Code(usize, usize),
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub pos: usize,
    /// a newline came before it
    pub nl: bool,
}

const TWO: [&str; 8] = ["==", "!=", "<=", ">=", "&&", "||", "??", "=>"];
const ONE: [&str; 20] =
    ["{", "}", "(", ")", "[", "]", ",", ";", ":", ".", "?", "=", "<", ">", "+", "-", "*", "/", "%", "!"];

pub fn err(msg: impl Into<String>, pos: usize) -> String {
    format!("{} (at {})", msg.into(), pos)
}

fn is_letter(c: char) -> bool {
    c.is_ascii_alphabetic() || (c as u32 > 127 && c.is_alphabetic())
}

pub fn parse_hex(s: &str) -> Option<[f32; 4]> {
    let h = s.strip_prefix('#').unwrap_or(s);
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let full = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect::<String>() + "ff",
        6 => format!("{h}ff"),
        8 => h.to_owned(),
        _ => return None,
    };
    let n = u32::from_str_radix(&full, 16).ok()?;
    let b = |s: u32| ((n >> s) & 0xff) as f32 / 255.0;
    Some([b(24), b(16), b(8), b(0)])
}

fn trim_indent(s: &str) -> String {
    let mut lines: Vec<&str> = s.split('\n').collect();
    if lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    if lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let indent =
        lines.iter().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
    lines
        .iter()
        .map(|l| if l.trim().is_empty() { "" } else { &l[indent.min(l.len())..] })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn lex(src: &str, start: usize, stop: usize) -> Result<Vec<Token>, String> {
    let b = src.as_bytes();
    let mut i = start;
    let mut out = Vec::new();
    let mut nl = false;
    let at = |i: usize| -> u8 { if i < stop { b[i] } else { 0 } };
    loop {
        // spaces and comments
        loop {
            if i >= stop {
                break;
            }
            let c = b[i];
            if c == b'\n' {
                nl = true;
                i += 1;
            } else if c == b' ' || (9..=13).contains(&c) {
                i += 1;
            } else if src[i..].starts_with("\u{a0}") {
                i += 2;
            } else if c == b'/' && at(i + 1) == b'/' {
                i = src[i..stop].find('\n').map(|n| i + n).unwrap_or(stop);
            } else if c == b'/' && at(i + 1) == b'*' {
                let close = src[i + 2..stop].find("*/").ok_or_else(|| err("unterminated comment", i))? + i + 2;
                if src[i..close].contains('\n') {
                    nl = true;
                }
                i = close + 2;
            } else {
                break;
            }
        }
        let s = i;
        if i >= stop {
            out.push(Token { tok: Tok::Eof, pos: stop, nl: true });
            return Ok(out);
        }
        let c = src[i..].chars().next().unwrap();
        let tok = if is_letter(c) || c == '_' {
            while i < stop {
                let ch = src[i..].chars().next().unwrap();
                if ch.is_ascii_alphanumeric() || ch == '_' || (ch as u32 > 127 && is_letter(ch)) {
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            Tok::Ident(Rc::from(&src[s..i]))
        } else if c.is_ascii_digit() {
            if src[i..].starts_with("0x") {
                i += 2;
                let hs = i;
                while i < stop && (b[i] as char).is_ascii_alphanumeric() {
                    i += 1;
                }
                Tok::Num(u64::from_str_radix(&src[hs..i], 16).map_err(|_| err("bad hex number", s))? as f64)
            } else {
                let digits = |i: &mut usize| -> f64 {
                    let st = *i;
                    while *i < stop && (b[*i].is_ascii_digit() || b[*i] == b'_') {
                        *i += 1;
                    }
                    if *i < stop && b[*i] == b'.' && at(*i + 1).is_ascii_digit() {
                        *i += 1;
                        while *i < stop && b[*i].is_ascii_digit() {
                            *i += 1;
                        }
                    }
                    src[st..*i].replace('_', "").parse().unwrap_or(0.0)
                };
                let v = digits(&mut i);
                if at(i) == b'x' && at(i + 1).is_ascii_digit() {
                    i += 1;
                    let w = digits(&mut i);
                    Tok::Pair(v, w)
                } else {
                    let us = i;
                    while i < stop && (b[i] as char).is_ascii_alphabetic() {
                        i += 1;
                    }
                    let v = match &src[us..i] {
                        "h" => v * 3600.0,
                        "m" | "min" => v * 60.0,
                        "ms" => v / 1000.0,
                        "" | "s" | "dp" | "px" | "deg" => v,
                        u => return Err(err(format!("unknown unit '{u}'"), us)),
                    };
                    Tok::Num(v)
                }
            }
        } else if c == '#' {
            i += 1;
            while i < stop && (b[i] as char).is_ascii_alphanumeric() {
                i += 1;
            }
            Tok::Color(parse_hex(&src[s..i]).ok_or_else(|| err(format!("bad color '{}'", &src[s..i]), s))?)
        } else if src[i..].starts_with("\"\"\"") {
            let close = src[i + 3..stop].find("\"\"\"").ok_or_else(|| err("unterminated \"\"\" string", s))? + i + 3;
            let mut body = trim_indent(&src[i + 3..close]);
            if body.starts_with('\n') {
                body.remove(0);
            }
            i = close + 3;
            Tok::Str(vec![Part::Lit(body)])
        } else if c == '"' {
            i += 1;
            let mut parts = Vec::new();
            let mut buf = String::new();
            loop {
                if i >= stop || b[i] == b'\n' {
                    return Err(err("unterminated string", s));
                }
                let ch = src[i..].chars().next().unwrap();
                if ch == '"' {
                    i += 1;
                    if !buf.is_empty() || parts.is_empty() {
                        parts.push(Part::Lit(std::mem::take(&mut buf)));
                    }
                    break;
                }
                if ch == '\\' {
                    let e = src[i + 1..].chars().next().ok_or_else(|| err("unterminated string", i))?;
                    buf.push(match e {
                        '0' => '\0',
                        'e' => '\u{1b}',
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        o => o,
                    });
                    i += 1 + e.len_utf8();
                    continue;
                }
                if ch == '$' && at(i + 1) == b'{' {
                    if !buf.is_empty() {
                        parts.push(Part::Lit(std::mem::take(&mut buf)));
                    }
                    let code = i + 2;
                    let end = match_brace(src, code, stop)?;
                    parts.push(Part::Code(code, end));
                    i = end + 1;
                    continue;
                }
                buf.push(ch);
                i += ch.len_utf8();
            }
            Tok::Str(parts)
        } else if c == '\'' {
            i += 1;
            let mut buf = String::new();
            loop {
                if i >= stop {
                    return Err(err("unterminated string", s));
                }
                let ch = src[i..].chars().next().unwrap();
                if ch == '\'' {
                    i += 1;
                    break;
                }
                if ch == '\\' && (at(i + 1) == b'\'' || at(i + 1) == b'\\') {
                    buf.push(b[i + 1] as char);
                    i += 2;
                    continue;
                }
                buf.push(ch);
                i += ch.len_utf8();
            }
            Tok::Str(vec![Part::Lit(buf)])
        } else {
            let two = src.get(i..i + 2).unwrap_or("");
            if let Some(p) = TWO.iter().find(|p| **p == two) {
                i += 2;
                Tok::Punct(p)
            } else if let Some(p) = ONE.iter().find(|p| p.as_bytes()[0] == b[i]) {
                i += 1;
                Tok::Punct(p)
            } else {
                return Err(err(format!("unexpected character '{c}'"), i));
            }
        };
        out.push(Token { tok, pos: s, nl });
        nl = false;
    }
}

fn match_brace(src: &str, from: usize, stop: usize) -> Result<usize, String> {
    let b = src.as_bytes();
    let mut depth = 0;
    let mut j = from;
    while j < stop {
        let c = b[j];
        if c == b'\n' {
            break;
        }
        if c == b'"' || c == b'\'' {
            let q = c;
            j += 1;
            while j < stop && b[j] != q {
                if b[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
        } else if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            if depth == 0 {
                return Ok(j);
            }
            depth -= 1;
        }
        j += 1;
    }
    Err(err("unterminated ${", from.saturating_sub(2)))
}
