//! Omarchy theme: widgets take their colors, border, corner radius and type size from
//! the current Omarchy theme, the same tokens the Omarchy shell uses for its popups.
//!
//!   ~/.local/state/omarchy/current/theme/colors.toml   palette (accent, red, ...)
//!   ~/.local/state/omarchy/current/theme/shell.toml    [popups] card, [font] base-size
//!   hyprctl getoption decoration:rounding              corner radius
//!
//! Without Omarchy it falls back to a neutral dark theme. `stamp()` changes whenever
//! Omarchy applies a theme, so a running screensaver can follow theme switches.

use std::path::PathBuf;
use std::process::Command;
use toml::Table;

pub type Rgb = [u8; 3];

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub background: Rgb,
    pub background_alpha: f32,
    pub foreground: Rgb,
    pub dim: Rgb,
    pub accent: Rgb,
    pub red: Rgb,
    pub yellow: Rgb,
    pub green: Rgb,
    pub blue: Rgb,
    /// Border colors (one = solid, more = gradient) with alpha, and the gradient angle in degrees
    pub border: Vec<[u8; 4]>,
    pub border_angle: f32,
    pub border_width: f32,
    pub radius: f32,
    /// Omarchy's type scale root ([font] base-size, 12 by default)
    pub font_base: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            background: [0x12, 0x12, 0x16],
            background_alpha: 0.92,
            foreground: [0xe6, 0xe6, 0xea],
            dim: [0x8a, 0x8a, 0x96],
            accent: [0x7d, 0x82, 0xd9],
            red: [0xf0, 0x60, 0x60],
            yellow: [0xf0, 0xc8, 0x6e],
            green: [0x8c, 0xdc, 0x8c],
            blue: [0x82, 0x9d, 0xd4],
            border: vec![[0x7d, 0x82, 0xd9, 0xee]],
            border_angle: 45.0,
            border_width: 2.0,
            radius: 0.0,
            font_base: 12.0,
        }
    }
}

pub fn theme_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"))
        .join("omarchy/current")
}

/// Changes whenever Omarchy applies a theme (or the theme files change)
pub fn stamp() -> String {
    let d = theme_dir();
    let gen_ = std::fs::read_to_string(d.join("theme.generation")).unwrap_or_default();
    let mtime = |p: PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    format!("{}|{:?}|{:?}", gen_.trim(), mtime(d.join("theme/colors.toml")), mtime(d.join("theme/shell.toml")))
}

fn read_table(p: PathBuf) -> Table {
    std::fs::read_to_string(p).ok().and_then(|s| s.parse::<Table>().ok()).unwrap_or_default()
}

/// "#rrggbb", "#rrggbbaa", "rgb(rrggbb)", "rgba(rrggbbaa)"
pub fn parse_color(s: &str) -> Option<[u8; 4]> {
    let s = s.trim();
    let hex = s
        .strip_prefix('#')
        .or_else(|| s.strip_prefix("rgba(").and_then(|r| r.strip_suffix(')')))
        .or_else(|| s.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')))?;
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    match hex.len() {
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 255]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
        _ => None,
    }
}

/// A solid color or a Hyprland gradient: "rgba(26a269ee) rgba(2ec27eee) 45deg"
fn parse_border(s: &str) -> Option<(Vec<[u8; 4]>, f32)> {
    let mut colors = Vec::new();
    let mut angle = 0.0;
    for tok in s.split_whitespace() {
        if let Some(a) = tok.strip_suffix("deg") {
            angle = a.parse().unwrap_or(0.0);
        } else if let Some(c) = parse_color(tok) {
            colors.push(c);
        }
    }
    (!colors.is_empty()).then_some((colors, angle))
}

fn rounding() -> Option<f32> {
    let out = Command::new("hyprctl").args(["getoption", "decoration:rounding", "-j"]).output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    v.get("int")?.as_f64().map(|r| r as f32)
}

pub fn load() -> Theme {
    let d = theme_dir().join("theme");
    let colors = read_table(d.join("colors.toml"));
    let shell = read_table(d.join("shell.toml"));
    let mut t = Theme::default();
    if colors.is_empty() && shell.is_empty() {
        return t;
    }

    let col = |k: &str| colors.get(k).and_then(|v| v.as_str()).and_then(parse_color).map(|c| [c[0], c[1], c[2]]);
    let set = |dst: &mut Rgb, v: Option<Rgb>| {
        if let Some(v) = v {
            *dst = v;
        }
    };
    set(&mut t.background, col("background"));
    set(&mut t.foreground, col("foreground"));
    set(&mut t.dim, col("dark_foreground").or(col("muted")));
    set(&mut t.accent, col("accent"));
    set(&mut t.red, col("red"));
    set(&mut t.yellow, col("yellow"));
    set(&mut t.green, col("green"));
    set(&mut t.blue, col("blue"));

    // The card follows Omarchy's popups: background, its alpha, the text color and the border
    let section = |name: &str| shell.get(name).and_then(|v| v.as_table()).cloned().unwrap_or_default();
    let popups = section("popups");
    let hypr = section("hyprland");
    let s = |tab: &Table, k: &str| tab.get(k).and_then(|v| v.as_str()).map(str::to_owned);
    let f = |tab: &Table, k: &str| tab.get(k).and_then(|v| v.as_float().or(v.as_integer().map(|i| i as f64)));
    if let Some(c) = s(&popups, "background").as_deref().and_then(parse_color) {
        t.background = [c[0], c[1], c[2]];
    }
    if let Some(a) = f(&popups, "background-alpha") {
        t.background_alpha = a as f32;
    }
    if let Some(c) = s(&popups, "text").as_deref().and_then(parse_color) {
        t.foreground = [c[0], c[1], c[2]];
    }
    let mut border = s(&popups, "border").unwrap_or_else(|| "hyprland.active-border".into());
    if let Some(key) = border.strip_prefix("hyprland.") {
        border = s(&hypr, key).unwrap_or_default();
    }
    let border_alpha = f(&popups, "border-alpha").unwrap_or(1.0) as f32;
    if let Some((mut cs, angle)) = parse_border(&border) {
        for c in &mut cs {
            c[3] = (c[3] as f32 * border_alpha) as u8;
        }
        t.border = cs;
        t.border_angle = angle;
    } else {
        t.border = vec![[t.accent[0], t.accent[1], t.accent[2], 255]];
    }
    if let Some(w) = f(&popups, "border-width") {
        t.border_width = w as f32;
    }
    if let Some(b) = shell.get("font").and_then(|v| v.as_table()).and_then(|tab| f(tab, "base-size")) {
        t.font_base = (b as f32).clamp(8.0, 32.0);
    }
    t.radius = rounding().unwrap_or(0.0).clamp(0.0, 24.0);
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        assert_eq!(parse_color("#82FB9C"), Some([0x82, 0xfb, 0x9c, 255]));
        assert_eq!(parse_color("rgba(26a269ee)"), Some([0x26, 0xa2, 0x69, 0xee]));
        assert_eq!(parse_color("nope"), None);
        let (cs, a) = parse_border("rgba(26a269ee) rgba(2ec27eee) 45deg").unwrap();
        assert_eq!((cs.len(), a), (2, 45.0));
    }
}
