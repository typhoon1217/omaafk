//! Lays out an OWL render tree by the launcher's rules (OwlLayout.js: a node wraps its content
//! unless it fills; weights share what is left in a Row or Column) and paints it with tiny-skia,
//! in dp scaled to pixels.

#![allow(clippy::too_many_arguments, clippy::type_complexity)]

use super::eval::{Ctx, Env, Palette, call_fn, color_of, eval};
use super::parse::{Body, Expr, Item};
use super::value::Value;
use super::{CELL_DP, Node, Owl};
use crate::widget::render::Fonts;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LineCap, LinearGradient, Mask, Paint, Path, PathBuilder, Pattern,
    Pixmap, Point, RadialGradient, Rect, Shader, SpreadMode, Stroke, Transform,
};

const LINE: f32 = 1.17; // line height in em, as the launcher spaces lines
const MAX_DRAWS: usize = 2000;

pub struct Painter {
    fonts: Rc<Fonts>,
    glyphs: RefCell<HashMap<(char, u32), (Option<Path>, f32)>>,
    images: RefCell<HashMap<String, Option<Rc<Pixmap>>>>,
}

fn style(name: &str) -> (f32, bool) {
    match name {
        "huge" => (44.0, false),
        "title" => (20.0, false),
        "small" => (11.0, false),
        "muted" => (13.0, true),
        "label" => (11.0, true),
        _ => (13.0, false),
    }
}

fn padding(v: &Value) -> [f32; 4] {
    match v {
        Value::List(l) if l.len() == 2 => {
            let (h, w) = (l[0].num_or(0.0) as f32, l[1].num_or(0.0) as f32);
            [h, w, h, w]
        }
        Value::List(l) if l.len() == 4 => [0, 1, 2, 3].map(|i| l[i].num_or(0.0) as f32),
        v => [v.num_or(0.0) as f32; 4],
    }
}

fn fixed_w(n: &Node) -> Option<f32> {
    n.prop("width").num().or_else(|| n.prop("size").num()).map(|v| v as f32)
}
fn fixed_h(n: &Node) -> Option<f32> {
    n.prop("height").num().or_else(|| n.prop("size").num()).map(|v| v as f32)
}
fn sized(n: &Node) -> bool {
    ["width", "height", "size", "fill", "weight"].iter().any(|k| !n.prop(k).is_null())
}
fn weight(n: &Node) -> f32 {
    n.prop("weight").num_or(0.0).max(0.0) as f32
}
fn fills(n: &Node, w: bool) -> bool {
    match n.prop("fill") {
        Value::Bool(true) => true,
        Value::Str(s) => &**s == if w { "width" } else { "height" },
        _ => false,
    }
}

fn hugs(level: u32) -> bool {
    level >= 10
}

/// Whether a node reaches for all the width (w) or height it is given (OwlLayout.wants).
fn wants(n: &Node, w: bool, hug: bool, level: u32) -> bool {
    if fills(n, w) {
        return true;
    }
    if w && fixed_w(n).is_some() || !w && fixed_h(n).is_some() {
        return false;
    }
    let k = &*n.kind;
    if matches!(k, "Canvas" | "Shader" | "Terminal" | "Browser") {
        return !sized(n);
    }
    if !w {
        if matches!(k, "Column" | "Row" | "Box" | "Flow") {
            return n.c.iter().any(|c| (k == "Column" && weight(c) > 0.0) || wants(c, false, false, level));
        }
        return false;
    }
    if k == "Text" {
        return n.prop("weight").is_null() && !hug;
    }
    if matches!(k, "Progress" | "Sparkline" | "Grid" | "Slider" | "Input") {
        return !sized(n);
    }
    if matches!(k, "Row" | "Column" | "Box" | "Flow") {
        let inner = if matches!(k, "Row" | "Flow") { hugs(level) } else { column_hugs(n, hug, level) };
        return n.c.iter().any(|c| (k == "Row" && weight(c) > 0.0) || wants(c, true, inner, level));
    }
    false
}

fn column_hugs(n: &Node, hug: bool, level: u32) -> bool {
    hug && &*n.kind == "Column" && level >= 11 && !sized(n)
}

fn child_hug(parent: &Node, parent_hug: bool, level: u32) -> bool {
    match &*parent.kind {
        "Row" | "Flow" => hugs(level),
        "Column" => column_hugs(parent, parent_hug, level),
        _ => false,
    }
}

fn gap(n: &Node) -> f32 {
    n.prop("gap").num().map(|g| g as f32).unwrap_or(match &*n.kind {
        "Row" | "Flow" => 8.0,
        "Grid" => 8.0,
        _ => 4.0,
    })
}

struct Lay {
    level: u32,
}

/// Paint state: the pixmap, the dp → px transform below the current node, the clip.
struct Pc<'a> {
    pm: &'a mut Pixmap,
    pal: &'a Palette,
    alpha: f32,
    mask: Option<Mask>,
    draws: usize,
}

impl Painter {
    pub fn new(fonts: Rc<Fonts>) -> Self {
        Painter { fonts, glyphs: RefCell::new(HashMap::new()), images: RefCell::new(HashMap::new()) }
    }

    fn text_width(&self, s: &str, size: f32) -> f32 {
        self.fonts.measure(s, size)
    }

    /// Text wrapped to `w` (none if w is infinite), at most max lines (0: any), the last elided.
    fn wrap(&self, text: &str, size: f32, w: f32, max: usize) -> Vec<String> {
        let mut out = Vec::new();
        for para in text.split('\n') {
            if w.is_infinite() || max == 1 {
                out.push(para.to_owned());
                continue;
            }
            let mut line = String::new();
            for word in para.split(' ') {
                let cand = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
                if self.text_width(&cand, size) <= w || line.is_empty() && self.text_width(word, size) <= w {
                    line = cand;
                    continue;
                }
                if !line.is_empty() {
                    out.push(std::mem::take(&mut line));
                }
                // a word longer than the line breaks anywhere
                let mut piece = String::new();
                for ch in word.chars() {
                    piece.push(ch);
                    if self.text_width(&piece, size) > w && piece.chars().count() > 1 {
                        piece.pop();
                        out.push(std::mem::take(&mut piece));
                        piece.push(ch);
                    }
                }
                line = piece;
            }
            out.push(line);
        }
        if max > 0 && out.len() > max {
            out.truncate(max);
        }
        if max > 0 && w.is_finite() {
            let last = out.len() - 1;
            if self.text_width(&out[last], size) > w {
                let mut s: Vec<char> = out[last].chars().collect();
                while !s.is_empty() && self.text_width(&(s.iter().collect::<String>() + "…"), size) > w {
                    s.pop();
                }
                out[last] = s.into_iter().collect::<String>() + "…";
            }
        }
        out
    }

    fn text_props(&self, n: &Node) -> (String, f32, bool, usize) {
        let st = n.prop("style").show();
        let (sz, muted) = style(&st);
        let size = n.prop("fontSize").num().map(|v| v as f32).unwrap_or(sz).clamp(1.0, 1000.0);
        let max = n
            .prop("maxLines")
            .num()
            .map(|v| v as usize)
            .filter(|m| *m > 0)
            .unwrap_or(if st == "huge" || st == "title" { 1 } else { 0 });
        (n.prop("text").text(), size, muted, max)
    }

    /// Natural size (dp, padding included) in at most avail_w of width.
    fn measure(&self, n: &Node, avail_w: f32, hug: bool, l: &Lay) -> (f32, f32) {
        let pad = padding(n.prop("padding"));
        let (px, py) = (pad[0] + pad[2], pad[1] + pad[3]);
        let fw = fixed_w(n);
        let fh = fixed_h(n);
        let aw = (fw.unwrap_or(avail_w) - px).max(0.0);
        let (iw, ih) = match &*n.kind {
            "Text" => {
                let (t, size, _, max) = self.text_props(n);
                let natural = t.split('\n').map(|s| self.text_width(s, size)).fold(0.0, f32::max);
                let w = if wants(n, true, hug, l.level) { aw } else { natural.min(aw) };
                let lines = self.wrap(&t, size, w.max(1.0), max).len().max(1);
                (w, lines as f32 * size * LINE)
            }
            "Button" => {
                let t = n.prop("text").text();
                (self.text_width(&t, 13.0) + 20.0, 13.0 * LINE + 12.0)
            }
            "Progress" | "Slider" => (if wants(n, true, hug, l.level) { aw } else { 60.0 }, 8.0),
            "Ring" => (64.0, 64.0),
            "Sparkline" => (if wants(n, true, hug, l.level) { aw } else { 80.0 }, 48.0),
            "Image" => {
                let (w, h) = self.image_size(n);
                if w > 0.0 { (w.min(aw), h * w.min(aw) / w) } else { (0.0, 0.0) }
            }
            "Column" => {
                let ch = child_hug(n, hug, l.level);
                let mut w: f32 = 0.0;
                let mut h = 0.0;
                for (i, c) in n.c.iter().enumerate() {
                    let (cw, chh) = self.measure(c, aw, ch, l);
                    w = w.max(if wants(c, true, ch, l.level) { aw } else { cw });
                    h += chh + if i > 0 { gap(n) } else { 0.0 };
                }
                (w, h)
            }
            "Row" => {
                let widths = self.row_widths(n, aw, l);
                let ch = child_hug(n, hug, l.level);
                let mut h: f32 = 0.0;
                for (c, w) in n.c.iter().zip(&widths) {
                    h = h.max(self.measure(c, *w, ch, l).1);
                }
                let total = widths.iter().sum::<f32>() + gap(n) * n.c.len().saturating_sub(1) as f32;
                let w = if n.c.iter().any(|c| weight(c) > 0.0 || wants(c, true, ch, l.level)) { aw } else { total };
                (w, h)
            }
            "Box" => {
                let mut s: (f32, f32) = (0.0, 0.0);
                for c in &n.c {
                    let m = self.measure(c, aw, false, l);
                    s = (s.0.max(m.0), s.1.max(m.1));
                }
                s
            }
            "Grid" => {
                let cols = n.prop("columns").num_or(2.0).round().max(1.0) as usize;
                let g = gap(n);
                let cw = ((aw - g * (cols - 1) as f32) / cols as f32).max(0.0);
                let mut h = 0.0;
                for (r, row) in n.c.chunks(cols).enumerate() {
                    let rh = row.iter().map(|c| self.measure(c, cw, false, l).1).fold(0.0, f32::max);
                    h += rh + if r > 0 { g } else { 0.0 };
                }
                (aw, h)
            }
            "Flow" => {
                let g = gap(n);
                let (mut x, mut y, mut rh, mut w): (f32, f32, f32, f32) = (0.0, 0.0, 0.0, 0.0);
                for c in &n.c {
                    let (cw, chh) = self.measure(c, aw, true, l);
                    if x > 0.0 && x + cw > aw {
                        y += rh + g;
                        x = 0.0;
                        rh = 0.0;
                    }
                    x += cw + g;
                    w = w.max(x - g);
                    rh = rh.max(chh);
                }
                (w, y + rh)
            }
            _ => (0.0, 0.0),
        };
        let w = fw.unwrap_or((iw + px).min(avail_w.max(0.0)));
        let h = fh.unwrap_or(ih + py);
        (w, h)
    }

    /// Widths of a Row's children in aw: unweighted in order, a filling one takes what is left,
    /// then the weighted ones share the rest by weight.
    fn row_widths(&self, n: &Node, aw: f32, l: &Lay) -> Vec<f32> {
        let g = gap(n);
        let ch = hugs(l.level);
        let mut widths = vec![0.0; n.c.len()];
        let mut left = (aw - g * n.c.len().saturating_sub(1) as f32).max(0.0);
        let total_w: f32 = n.c.iter().map(weight).sum();
        for (i, c) in n.c.iter().enumerate() {
            if weight(c) > 0.0 {
                continue;
            }
            let w =
                if fixed_w(c).is_none() && wants(c, true, ch, l.level) { left } else { self.measure(c, left, ch, l).0 };
            widths[i] = w.min(left);
            left -= widths[i];
        }
        if total_w > 0.0 {
            for (i, c) in n.c.iter().enumerate() {
                if weight(c) > 0.0 {
                    widths[i] = left * weight(c) / total_w;
                }
            }
        }
        widths
    }

    fn image_size(&self, n: &Node) -> (f32, f32) {
        match self.image(n.prop("src"), None) {
            Some(p) => (p.width() as f32, p.height() as f32),
            None => (0.0, 0.0),
        }
    }

    fn image(&self, src: &Value, owl: Option<&Owl>) -> Option<Rc<Pixmap>> {
        let key = src.show();
        if key.is_empty() || key == "null" {
            return None;
        }
        if let Some(v) = self.images.borrow().get(&key) {
            return v.clone();
        }
        let bytes = if let Some(a) = owl.and_then(|o| o.asset(&key)) {
            Some(a.to_vec())
        } else if key.starts_with("https://") || key.starts_with("http://") {
            let dir = crate::owl::cache_dir();
            let f = dir.join(format!("{:016x}", fnv(&key)));
            if !f.exists() {
                // fetched once in the background; drawn from the next frame on
                let _ = std::fs::create_dir_all(&dir);
                let url = key.clone();
                std::thread::spawn(move || {
                    let tmp = f.with_extension("part");
                    let ok = std::process::Command::new("curl")
                        .args(["-fsSL", "--max-filesize", "4194304", "--max-time", "20", "-o"])
                        .arg(&tmp)
                        .arg("--")
                        .arg(&url)
                        .stderr(std::process::Stdio::null())
                        .status()
                        .is_ok_and(|s| s.success());
                    if ok {
                        let _ = std::fs::rename(&tmp, &f);
                    }
                });
                return None;
            }
            std::fs::read(f).ok()
        } else {
            let p = key.strip_prefix("~/").map(|r| crate::owl::home().join(r)).unwrap_or_else(|| key.clone().into());
            std::fs::read(p).ok()
        };
        let pm = bytes.and_then(|b| Pixmap::decode_png(&b).ok()).map(Rc::new);
        self.images.borrow_mut().insert(key, pm.clone());
        pm
    }

    fn glyph(&self, ch: char, size: f32) -> (Option<Path>, f32) {
        let key = (ch, (size * 8.0) as u32);
        if let Some(g) = self.glyphs.borrow().get(&key) {
            return g.clone();
        }
        let g = self.fonts.glyph(ch, size);
        let mut cache = self.glyphs.borrow_mut();
        if cache.len() > 4000 {
            cache.clear();
        }
        cache.insert(key, g.clone());
        g
    }

    /// Fills text from its baseline-left (x, y) in dp under `tr`.
    fn fill_text(&self, pc: &mut Pc, s: &str, x: f32, y: f32, size: f32, color: [f32; 4], bold: bool, tr: Transform) {
        let mut pen = x;
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(rgba(color, pc.alpha));
        for ch in s.chars() {
            let (path, adv) = self.glyph(ch, size);
            if let Some(p) = path {
                let t = tr.pre_translate(pen, y);
                pc.pm.fill_path(&p, &paint, FillRule::Winding, t, pc.mask.as_ref());
                if bold {
                    let st = Stroke { width: size * 0.05, ..Default::default() };
                    pc.pm.stroke_path(&p, &paint, &st, t, pc.mask.as_ref());
                }
            }
            pen += adv;
        }
    }

    /// The whole tile: card, then the tree inside the padding. px_per_dp is the drawing scale.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &self,
        owl: &mut Owl,
        pal: &Palette,
        card: &dyn Fn(&mut Pixmap, Transform),
        radius: f32,
        w_dp: f32,
        h_dp: f32,
        px_per_dp: f32,
        time: f64,
    ) -> Pixmap {
        let (wp, hp) = ((w_dp * px_per_dp).ceil().max(1.0) as u32, (h_dp * px_per_dp).ceil().max(1.0) as u32);
        let mut pm = Pixmap::new(wp, hp).unwrap();
        let tr = Transform::from_scale(px_per_dp, px_per_dp);
        // the card: the Omarchy popup look; a widget's own background over it
        card(&mut pm, tr);
        if let Some(c) = color_of(&owl.background, pal) {
            let r = radius.min(w_dp / 2.0).min(h_dp / 2.0);
            let mut fill = Paint { anti_alias: true, ..Default::default() };
            fill.set_color(rgba(c, 1.0));
            pm.fill_path(&rounded(0.0, 0.0, w_dp, h_dp, r), &fill, FillRule::Winding, tr, None);
        }
        let pad = owl.padding;
        let (iw, ih) = ((w_dp - 2.0 * pad).max(0.0), (h_dp - 2.0 * pad).max(0.0));
        owl.build(pal, w_dp, h_dp, time);
        let mut pc = Pc { pm: &mut pm, pal, alpha: 1.0, mask: None, draws: 0 };
        if let Some(err) = owl.error.clone() {
            let msg = format!("{}: {err}", owl.name);
            for (i, line) in self.wrap(&msg, 11.0, iw, 6).iter().enumerate() {
                let red = pal.get("red").copied().unwrap_or([1.0, 0.3, 0.3, 1.0]);
                self.fill_text(&mut pc, line, pad, pad + 11.0 + i as f32 * 13.0, 11.0, red, false, tr);
            }
            return pm;
        }
        let Some(tree) = owl.tree.take() else { return pm };
        let l = Lay { level: owl.level };
        let mut hist = std::mem::take(owl.hist_mut());
        let generation = owl.generation();
        {
            let mut cx = Ctx {
                palette: pal,
                time,
                used_time: false,
                tile: [w_dp as f64, h_dp as f64, owl.size.0 as f64, owl.size.1 as f64],
                hist: &mut hist,
                generation,
                steps: 0,
            };
            // the root fills the tile
            self.node(&mut pc, &mut cx, owl, &tree, pad, pad, iw, ih, tr, &l, false);
            if cx.used_time {
                owl.animates = true;
                owl.fast = true;
            }
        }
        *owl.hist_mut() = hist;
        owl.tree = Some(tree);
        pm
    }

    #[allow(clippy::too_many_arguments)]
    fn node(
        &self,
        pc: &mut Pc,
        cx: &mut Ctx,
        owl: &Owl,
        n: &Node,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tr0: Transform,
        l: &Lay,
        hug: bool,
    ) {
        if w <= 0.0 && h <= 0.0 && n.kind.as_ref() != "Box" {
            return;
        }
        // transforms at draw time: offset, then rotation and scale about the centre
        let mut tr = tr0;
        if let Some(o) = n.prop("offset").as_list()
            && o.len() == 2
        {
            tr = tr.pre_translate(o[0].num_or(0.0) as f32, o[1].num_or(0.0) as f32);
        }
        let (cxp, cyp) = (x + w / 2.0, y + h / 2.0);
        if let Some(r) = n.prop("rotation").num() {
            tr = tr.pre_concat(Transform::from_rotate_at(r as f32, cxp, cyp));
        }
        if let Some(s) = n.prop("scale").num() {
            tr = tr.pre_translate(cxp, cyp).pre_scale(s as f32, s as f32).pre_translate(-cxp, -cyp);
        }
        let saved_alpha = pc.alpha;
        if let Some(o) = n.prop("opacity").num() {
            pc.alpha *= o.clamp(0.0, 1.0) as f32;
        }
        let radius = n.prop("radius").num_or(0.0) as f32;
        let bg = n.prop("background");
        if !bg.is_null() && w > 0.0 && h > 0.0 {
            let path = rounded(x, y, w, h, radius);
            if let Some(paint) = self.paint_of(bg, pc, Some((x, y, w, h))) {
                pc.pm.fill_path(&path, &paint, FillRule::Winding, tr, pc.mask.as_ref());
            }
        }
        if let Some(bw) = n.prop("border").num().filter(|b| *b > 0.0) {
            let bw = bw as f32;
            let c = color_of(n.prop("borderColor"), pc.pal).or(pc.pal.get("border").copied()).unwrap_or([0.5; 4]);
            let mut p = Paint { anti_alias: true, ..Default::default() };
            p.set_color(rgba(c, pc.alpha));
            let path =
                rounded(x + bw / 2.0, y + bw / 2.0, (w - bw).max(0.0), (h - bw).max(0.0), (radius - bw / 2.0).max(0.0));
            pc.pm.stroke_path(&path, &p, &Stroke { width: bw, ..Default::default() }, tr, pc.mask.as_ref());
        }
        let saved_mask =
            if n.prop("clip").truthy() { Some(self.push_clip(pc, rounded(x, y, w, h, radius), tr)) } else { None };
        let pad = padding(n.prop("padding"));
        let (ix, iy, iw, ih) = (x + pad[0], y + pad[1], (w - pad[0] - pad[2]).max(0.0), (h - pad[1] - pad[3]).max(0.0));
        self.content(pc, cx, owl, n, ix, iy, iw, ih, tr, l, hug);
        if let Some(m) = saved_mask {
            pc.mask = m;
        }
        pc.alpha = saved_alpha;
    }

    fn push_clip(&self, pc: &mut Pc, path: Path, tr: Transform) -> Option<Mask> {
        let old = pc.mask.clone();
        let mask = match &old {
            Some(m) => {
                let mut m = m.clone();
                m.intersect_path(&path, FillRule::Winding, true, tr);
                m
            }
            None => {
                let mut m = Mask::new(pc.pm.width(), pc.pm.height()).unwrap();
                m.fill_path(&path, FillRule::Winding, true, tr);
                m
            }
        };
        pc.mask = Some(mask);
        old
    }

    fn ink(&self, v: &Value, pc: &Pc, default: &str) -> [f32; 4] {
        color_of(v, pc.pal).or_else(|| pc.pal.get(default).copied()).unwrap_or([0.8, 0.8, 0.8, 1.0])
    }

    #[allow(clippy::too_many_arguments)]
    fn content(
        &self,
        pc: &mut Pc,
        cx: &mut Ctx,
        owl: &Owl,
        n: &Node,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tr: Transform,
        l: &Lay,
        hug: bool,
    ) {
        match &*n.kind {
            "Text" => {
                let (t, size, muted, max) = self.text_props(n);
                let color = self.ink(n.prop("color"), pc, if muted { "muted" } else { "foreground" });
                let lines = self.wrap(&t, size, w.max(1.0), max);
                let (asc, desc) = self.fonts.vmetrics(size);
                let lh = size * LINE;
                let align = n.prop("align").show();
                for (i, line) in lines.iter().enumerate() {
                    let tw = self.text_width(line, size);
                    let lx = match align.as_str() {
                        "center" => x + (w - tw) / 2.0,
                        "end" => x + w - tw,
                        _ => x,
                    };
                    // glyphs centred in each line box
                    let base = y + i as f32 * lh + lh / 2.0 + (asc + desc) / 2.0;
                    self.fill_text(pc, line, lx, base, size, color, n.prop("bold").truthy(), tr);
                }
            }
            "Button" => {
                let t = n.prop("text").text();
                let color = self.ink(n.prop("color"), pc, "accent");
                let mut p = Paint { anti_alias: true, ..Default::default() };
                p.set_color(rgba(color, pc.alpha));
                let r = n.prop("radius").num_or(0.0) as f32;
                pc.pm.stroke_path(
                    &rounded(x + 0.5, y + 0.5, w - 1.0, h - 1.0, r),
                    &p,
                    &Stroke { width: 1.0, ..Default::default() },
                    tr,
                    pc.mask.as_ref(),
                );
                let tw = self.text_width(&t, 13.0);
                let (asc, desc) = self.fonts.vmetrics(13.0);
                self.fill_text(pc, &t, x + (w - tw) / 2.0, y + h / 2.0 + (asc + desc) / 2.0, 13.0, color, false, tr);
            }
            "Progress" => {
                let max = n.prop("max").num_or(100.0).max(1e-9);
                let v = (n.prop("value").num_or(0.0) / max).clamp(0.0, 1.0) as f32;
                let track = self.ink(n.prop("track"), pc, "surface");
                let color = self.ink(n.prop("color"), pc, "accent");
                fill_rect(pc, x, y, w, h, track, tr);
                fill_rect(pc, x, y, w * v, h, color, tr);
            }
            "Ring" => {
                let t = n.prop("thickness").num_or(6.0) as f32;
                let r = w.min(h) / 2.0 - t / 2.0;
                let (cxr, cyr) = (x + w / 2.0, y + h / 2.0);
                let start = n.prop("start").num_or(0.0) as f32;
                let sweep = n.prop("sweep").num_or(360.0) as f32;
                let max = n.prop("max").num_or(1.0).max(1e-9);
                let v = (n.prop("value").num_or(0.0) / max).clamp(0.0, 1.0) as f32;
                let track = self.ink(n.prop("track"), pc, "surface");
                let color = self.ink(n.prop("color"), pc, "accent");
                let st = Stroke { width: t, line_cap: LineCap::Round, ..Default::default() };
                for (c, sw) in [(track, sweep), (color, sweep * v)] {
                    if sw <= 0.0 {
                        continue;
                    }
                    if let Some(path) = arc_path(cxr, cyr, r, start, sw, false) {
                        let mut p = Paint { anti_alias: true, ..Default::default() };
                        p.set_color(rgba(c, pc.alpha));
                        pc.pm.stroke_path(&path, &p, &st, tr, pc.mask.as_ref());
                    }
                }
            }
            "Sparkline" => {
                let vals: Vec<Option<f64>> =
                    n.prop("values").as_list().map(|l| l.iter().map(Value::num).collect()).unwrap_or_default();
                let lo = n.prop("min").num_or(0.0);
                let mut hi = match n.prop("max").num() {
                    Some(m) => m,
                    None => {
                        let peak = vals.iter().flatten().cloned().fold(f64::NEG_INFINITY, f64::max);
                        (lo + (peak - lo) * 1.15).max(lo + 1.0)
                    }
                };
                if !hi.is_finite() || hi <= lo {
                    hi = lo + 1.0;
                }
                let cnt = vals.len();
                let pts: Vec<(f32, f32)> = vals
                    .iter()
                    .enumerate()
                    .filter_map(|(i, v)| {
                        v.map(|v| {
                            let px = if cnt > 1 { i as f32 / (cnt - 1) as f32 * w } else { w / 2.0 };
                            (x + px, y + h - ((v - lo) / (hi - lo)) as f32 * h)
                        })
                    })
                    .collect();
                if pts.len() < 2 {
                    return;
                }
                let line = self.ink(n.prop("color"), pc, "accent");
                let area = n.prop("area");
                if area.truthy() {
                    let mut pb = PathBuilder::new();
                    pb.move_to(pts[0].0, y + h);
                    for p in &pts {
                        pb.line_to(p.0, p.1);
                    }
                    pb.line_to(pts[pts.len() - 1].0, y + h);
                    pb.close();
                    let mut c = color_of(area, pc.pal).unwrap_or([line[0], line[1], line[2], line[3] * 0.2]);
                    if matches!(area, Value::Bool(_)) {
                        c = [line[0], line[1], line[2], line[3] * 0.2];
                    }
                    if let Some(path) = pb.finish() {
                        let mut p = Paint { anti_alias: true, ..Default::default() };
                        p.set_color(rgba(c, pc.alpha));
                        pc.pm.fill_path(&path, &p, FillRule::Winding, tr, pc.mask.as_ref());
                    }
                }
                let mut pb = PathBuilder::new();
                pb.move_to(pts[0].0, pts[0].1);
                for p in &pts[1..] {
                    pb.line_to(p.0, p.1);
                }
                if let Some(path) = pb.finish() {
                    let mut p = Paint { anti_alias: true, ..Default::default() };
                    p.set_color(rgba(line, pc.alpha));
                    let st = Stroke {
                        width: n.prop("thickness").num_or(2.0) as f32,
                        line_cap: LineCap::Round,
                        line_join: tiny_skia::LineJoin::Round,
                        ..Default::default()
                    };
                    pc.pm.stroke_path(&path, &p, &st, tr, pc.mask.as_ref());
                }
            }
            "Image" => {
                if let Some(img) = self.image(n.prop("src"), Some(owl)) {
                    draw_image(pc, &img, x, y, w, h, &n.prop("fit").show(), tr);
                }
            }
            "Shader" => {
                let c = self.ink(n.prop("fallback"), pc, "surface");
                fill_rect(pc, x, y, w, h, c, tr);
            }
            "Canvas" => {
                if let Some((body, env)) = &n.canvas {
                    let env = env
                        .bind(Rc::from("width"), Value::Num(w as f64))
                        .bind(Rc::from("height"), Value::Num(h as f64));
                    let saved = self.push_clip(pc, rounded(x, y, w, h, 0.0), tr);
                    self.draw_items(pc, cx, owl, body, env, tr.pre_translate(x, y), 0);
                    pc.mask = saved;
                }
            }
            "Column" => self.column(pc, cx, owl, n, x, y, w, h, tr, l, hug),
            "Row" => self.row(pc, cx, owl, n, x, y, w, h, tr, l),
            "Box" => {
                let align = n.prop("align").show();
                for c in &n.c {
                    let (mw, mh) = self.measure(c, w, false, l);
                    let cw = if wants(c, true, false, l.level) && fixed_w(c).is_none() { w } else { mw.min(w) };
                    let chh = if wants(c, false, false, l.level) && fixed_h(c).is_none() { h } else { mh.min(h) };
                    let (fx, fy) = box_align(&align);
                    self.node(pc, cx, owl, c, x + (w - cw) * fx, y + (h - chh) * fy, cw, chh, tr, l, false);
                }
            }
            "Grid" => {
                let cols = n.prop("columns").num_or(2.0).round().max(1.0) as usize;
                let g = gap(n);
                let cw = ((w - g * (cols - 1) as f32) / cols as f32).max(0.0);
                let mut yy = y;
                for row in n.c.chunks(cols) {
                    let rh = row.iter().map(|c| self.measure(c, cw, false, l).1).fold(0.0, f32::max);
                    for (i, c) in row.iter().enumerate() {
                        let chh = if wants(c, false, false, l.level) { rh } else { self.measure(c, cw, false, l).1 };
                        self.node(pc, cx, owl, c, x + i as f32 * (cw + g), yy, cw, chh, tr, l, false);
                    }
                    yy += rh + g;
                }
            }
            "Flow" => {
                let g = gap(n);
                let (mut xx, mut yy, mut rh) = (0.0f32, 0.0f32, 0.0f32);
                for c in &n.c {
                    let (cw, chh) = self.measure(c, w, true, l);
                    if xx > 0.0 && xx + cw > w {
                        yy += rh + g;
                        xx = 0.0;
                        rh = 0.0;
                    }
                    self.node(pc, cx, owl, c, x + xx, y + yy, cw, chh, tr, l, true);
                    xx += cw + g;
                    rh = rh.max(chh);
                }
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn column(
        &self,
        pc: &mut Pc,
        cx: &mut Ctx,
        owl: &Owl,
        n: &Node,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tr: Transform,
        l: &Lay,
        hug: bool,
    ) {
        let ch = child_hug(n, hug, l.level);
        let g = gap(n);
        let k = n.c.len();
        let mut sizes = Vec::with_capacity(k);
        let (mut used, mut flex_total) = (g * k.saturating_sub(1) as f32, 0.0);
        for c in &n.c {
            let (mw, mh) = self.measure(c, w, ch, l);
            let cw = if fixed_w(c).is_none() && wants(c, true, ch, l.level) { w } else { mw.min(w) };
            let flex = if weight(c) > 0.0 {
                weight(c)
            } else if fixed_h(c).is_none() && wants(c, false, false, l.level) {
                1.0
            } else {
                0.0
            };
            if flex == 0.0 {
                used += mh;
            }
            flex_total += flex;
            sizes.push((cw, mh, flex));
        }
        let left = (h - used).max(0.0);
        let align = n.prop("align").show();
        let justify = n.prop("justify").show();
        let free = if flex_total > 0.0 { 0.0 } else { left };
        let (mut yy, between) = justify_offsets(&justify, free, k);
        for (c, (cw, mh, flex)) in n.c.iter().zip(sizes) {
            let chh = if flex > 0.0 { left * flex / flex_total } else { mh };
            let fx = match align.as_str() {
                "center" => 0.5,
                "end" => 1.0,
                _ => 0.0,
            };
            self.node(pc, cx, owl, c, x + (w - cw) * fx, y + yy, cw, chh, tr, l, ch);
            yy += chh + g + between;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        pc: &mut Pc,
        cx: &mut Ctx,
        owl: &Owl,
        n: &Node,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tr: Transform,
        l: &Lay,
    ) {
        let ch = hugs(l.level);
        let g = gap(n);
        let widths = self.row_widths(n, w, l);
        let used: f32 = widths.iter().sum::<f32>() + g * n.c.len().saturating_sub(1) as f32;
        let flex = n.c.iter().any(|c| weight(c) > 0.0 || (fixed_w(c).is_none() && wants(c, true, ch, l.level)));
        let free = if flex { 0.0 } else { (w - used).max(0.0) };
        let (mut xx, between) = justify_offsets(&n.prop("justify").show(), free, n.c.len());
        let align = n.prop("align").show();
        for (c, cw) in n.c.iter().zip(widths) {
            let mh = self.measure(c, cw, ch, l).1;
            let chh = if fixed_h(c).is_none() && wants(c, false, false, l.level) { h } else { mh.min(h) };
            let fy = match align.as_str() {
                "top" | "start" => 0.0,
                "bottom" | "end" => 1.0,
                _ => 0.5,
            };
            self.node(pc, cx, owl, c, x + xx, y + (h - chh) * fy, cw, chh, tr, l, ch);
            xx += cw + g + between;
        }
    }

    fn paint_of(&self, v: &Value, pc: &Pc, frac_box: Option<(f32, f32, f32, f32)>) -> Option<Paint<'static>> {
        let mut p = Paint { anti_alias: true, ..Default::default() };
        match v {
            Value::Grad(g) => {
                let n = g.colors.len();
                let stops: Vec<GradientStop> = g
                    .colors
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        GradientStop::new(if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 }, rgba(*c, pc.alpha))
                    })
                    .collect();
                // a node background's points are fractions of the node; a Canvas's are dp
                let (bx, by, bw, bh) = frac_box.unwrap_or((0.0, 0.0, 1.0, 1.0));
                let c = &g.coords;
                let pt = |i: usize| Point::from_xy(bx + c[i] * bw, by + c[i + 1] * bh);
                let shader = if g.radial {
                    let r = c[2] * if frac_box.is_some() { bw.max(bh) } else { 1.0 };
                    RadialGradient::new(pt(0), pt(0), r.max(0.01), stops, SpreadMode::Pad, Transform::identity())
                } else {
                    LinearGradient::new(pt(0), pt(2), stops, SpreadMode::Pad, Transform::identity())
                };
                p.shader = shader.unwrap_or(Shader::SolidColor(rgba(g.colors[0], pc.alpha)));
            }
            v => p.set_color(rgba(color_of(v, pc.pal)?, pc.alpha)),
        }
        Some(p)
    }

    fn draw_items(&self, pc: &mut Pc, cx: &mut Ctx, owl: &Owl, body: &Body, mut env: Env, tr: Transform, depth: usize) {
        if depth > 32 {
            return;
        }
        for item in &body.items {
            if pc.draws > MAX_DRAWS {
                return;
            }
            match item {
                Item::Let { name, value } => {
                    let v = eval(value, &env, cx).unwrap_or_default();
                    env = env.bind(name.clone(), v);
                }
                Item::If { cond, then, orelse } => {
                    if eval(cond, &env, cx).map(|v| v.truthy()).unwrap_or(false) {
                        self.draw_items(pc, cx, owl, then, env.clone(), tr, depth + 1);
                    } else if let Some(o) = orelse {
                        self.draw_items(pc, cx, owl, o, env.clone(), tr, depth + 1);
                    }
                }
                Item::For { name, index, list, body } => {
                    let l = eval(list, &env, cx).unwrap_or_default();
                    let items: Vec<Value> = match &l {
                        Value::List(l) => l.to_vec(),
                        Value::Num(n) => (0..(*n as usize).min(1000)).map(|i| Value::Num(i as f64)).collect(),
                        _ => vec![],
                    };
                    for (i, v) in items.into_iter().enumerate() {
                        let mut e = env.bind(name.clone(), v);
                        if let Some(ix) = index {
                            e = e.bind(ix.clone(), Value::Num(i as f64));
                        }
                        self.draw_items(pc, cx, owl, body, e, tr, depth + 1);
                    }
                }
                Item::Call { call, body } => {
                    pc.draws += 1;
                    if let Err(e) = self.draw_call(pc, cx, owl, call, body.as_deref(), &env, tr, depth) {
                        super::log_err(&owl.name, &e);
                    }
                }
                Item::Node { .. } => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_call(
        &self,
        pc: &mut Pc,
        cx: &mut Ctx,
        owl: &Owl,
        call: &Expr,
        body: Option<&Body>,
        env: &Env,
        tr: Transform,
        depth: usize,
    ) -> Result<(), String> {
        let Expr::Call { name, args, named } = call else { return Ok(()) };
        // a function held in a let draws nothing, but runs
        if let Some(f @ Value::Func(_)) = env.lookup(name) {
            let mut a = Vec::new();
            for x in args {
                a.push(eval(x, env, cx)?);
            }
            call_fn(&f, &a, cx)?;
            return Ok(());
        }
        let mut a = Vec::with_capacity(args.len());
        for x in args {
            a.push(eval(x, env, cx)?);
        }
        let mut o: HashMap<&str, Value> = HashMap::new();
        for (k, x) in named {
            o.insert(k, eval(x, env, cx)?);
        }
        let n = |i: usize| a.get(i).map(|v| v.num_or(0.0)).unwrap_or(0.0) as f32;
        let nul = Value::Null;
        let opt = |k: &str| o.get(k).unwrap_or(&nul);
        let group = |pc: &mut Pc, cx: &mut Ctx, t: Transform| {
            if let Some(b) = body {
                self.draw_items(pc, cx, owl, b, env.clone(), t, depth + 1);
            }
        };
        match &**name {
            "translate" => group(pc, cx, tr.pre_translate(n(0), n(1))),
            "rotate" => group(pc, cx, tr.pre_concat(Transform::from_rotate_at(n(0), n(1), n(2)))),
            "scale" => {
                let (sx, sy) = (n(0), if a.len() > 1 { n(1) } else { n(0) });
                let (cxs, cys) = (n(2), n(3));
                group(pc, cx, tr.pre_translate(cxs, cys).pre_scale(sx, sy).pre_translate(-cxs, -cys));
            }
            "clip" => {
                let saved = self.push_clip(pc, rounded(n(0), n(1), n(2), n(3), 0.0), tr);
                group(pc, cx, tr);
                pc.mask = saved;
            }
            "layer" => {
                let saved = pc.alpha;
                pc.alpha *= a.first().map(|v| v.num_or(1.0)).unwrap_or(1.0).clamp(0.0, 1.0) as f32;
                group(pc, cx, tr);
                pc.alpha = saved;
            }
            "text" => {
                let s = a.first().map(Value::text).unwrap_or_default();
                let size = opt("size").num_or(12.0) as f32;
                let color = color_of(opt("color"), pc.pal)
                    .or_else(|| color_of(opt("fill"), pc.pal))
                    .or(pc.pal.get("foreground").copied())
                    .unwrap_or([1.0; 4]);
                let tw = self.text_width(&s, size);
                let x = n(1)
                    - match opt("align").show().as_str() {
                        "center" => tw / 2.0,
                        "end" => tw,
                        _ => 0.0,
                    };
                let (asc, desc) = self.fonts.vmetrics(size);
                self.fill_text(pc, &s, x, n(2) + (asc + desc) / 2.0, size, color, opt("bold").truthy(), tr);
            }
            "image" => {
                if let Some(img) = a.first().and_then(|s| self.image(s, Some(owl))) {
                    draw_image(pc, &img, n(1), n(2), n(3), n(4), "fill", tr);
                }
            }
            "rect" | "circle" | "arc" | "line" | "path" => {
                let path = match &**name {
                    "rect" => Some(rounded_any(n(0), n(1), n(2), n(3), opt("radius").num_or(0.0) as f32)),
                    "circle" => PathBuilder::from_circle(n(0), n(1), n(2).max(0.01)),
                    "arc" => {
                        let filled = !opt("fill").is_null() || opt("stroke").is_null();
                        arc_path(n(0), n(1), n(2).max(0.0), n(3), n(4), filled && opt("stroke").is_null())
                    }
                    "line" => {
                        let mut pb = PathBuilder::new();
                        pb.move_to(n(0), n(1));
                        pb.line_to(n(2), n(3));
                        pb.finish()
                    }
                    _ => {
                        let pts: Vec<(f32, f32)> = a
                            .first()
                            .and_then(Value::as_list)
                            .map(|l| {
                                l.iter()
                                    .filter_map(|p| match p {
                                        Value::List(q) if q.len() >= 2 => {
                                            Some((q[0].num_or(0.0) as f32, q[1].num_or(0.0) as f32))
                                        }
                                        Value::Map(_) => {
                                            Some((p.get("x").num_or(0.0) as f32, p.get("y").num_or(0.0) as f32))
                                        }
                                        _ => None,
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if pts.is_empty() {
                            return Ok(());
                        }
                        let mut pb = PathBuilder::new();
                        pb.move_to(pts[0].0, pts[0].1);
                        for p in &pts[1..] {
                            pb.line_to(p.0, p.1);
                        }
                        if opt("closed").truthy() {
                            pb.close();
                        }
                        pb.finish()
                    }
                };
                let Some(path) = path else { return Ok(()) };
                let line = &**name == "line";
                let (mut fill, mut stroke) = (opt("fill").clone(), opt("stroke").clone());
                if line {
                    if stroke.is_null() {
                        stroke = if !opt("color").is_null() { opt("color").clone() } else { fill.clone() };
                    }
                    fill = Value::Null;
                    if stroke.is_null() {
                        stroke = Value::Color(pc.pal.get("foreground").copied().unwrap_or([1.0; 4]));
                    }
                } else if fill.is_null() && stroke.is_null() {
                    fill = if opt("color").is_null() {
                        Value::Color(pc.pal.get("foreground").copied().unwrap_or([1.0; 4]))
                    } else {
                        opt("color").clone()
                    };
                }
                if !fill.is_null()
                    && let Some(p) = self.paint_of(&fill, pc, None)
                {
                    pc.pm.fill_path(&path, &p, FillRule::Winding, tr, pc.mask.as_ref());
                }
                if !stroke.is_null()
                    && let Some(p) = self.paint_of(&stroke, pc, None)
                {
                    let cap = match opt("cap").show().as_str() {
                        "round" => LineCap::Round,
                        "square" => LineCap::Square,
                        _ => LineCap::Butt,
                    };
                    let st = Stroke { width: opt("width").num_or(1.0) as f32, line_cap: cap, ..Default::default() };
                    pc.pm.stroke_path(&path, &p, &st, tr, pc.mask.as_ref());
                }
            }
            _ => {} // scene, sprite and the launcher's own drawing calls
        }
        Ok(())
    }
}

fn justify_offsets(j: &str, free: f32, k: usize) -> (f32, f32) {
    if k == 0 {
        return (0.0, 0.0);
    }
    match j {
        "center" => (free / 2.0, 0.0),
        "end" => (free, 0.0),
        "spaceBetween" if k > 1 => (0.0, free / (k - 1) as f32),
        "spaceAround" => (free / (2 * k) as f32, free / k as f32),
        "spaceEvenly" => (free / (k + 1) as f32, free / (k + 1) as f32),
        _ => (0.0, 0.0),
    }
}

fn box_align(a: &str) -> (f32, f32) {
    match a {
        "center" => (0.5, 0.5),
        "top" => (0.5, 0.0),
        "bottom" => (0.5, 1.0),
        "start" => (0.0, 0.5),
        "end" => (1.0, 0.5),
        "topEnd" => (1.0, 0.0),
        "bottomStart" => (0.0, 1.0),
        "bottomEnd" => (1.0, 1.0),
        _ => (0.0, 0.0),
    }
}

fn rgba(c: [f32; 4], alpha: f32) -> Color {
    Color::from_rgba(c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), (c[3] * alpha).clamp(0.0, 1.0))
        .unwrap_or(Color::TRANSPARENT)
}

fn fill_rect(pc: &mut Pc, x: f32, y: f32, w: f32, h: f32, c: [f32; 4], tr: Transform) {
    if let Some(r) = Rect::from_xywh(x, y, w, h) {
        let mut p = Paint { anti_alias: true, ..Default::default() };
        p.set_color(rgba(c, pc.alpha));
        pc.pm.fill_path(&PathBuilder::from_rect(r), &p, FillRule::Winding, tr, pc.mask.as_ref());
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_image(pc: &mut Pc, img: &Pixmap, x: f32, y: f32, w: f32, h: f32, fit: &str, tr: Transform) {
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    if iw <= 0.0 || ih <= 0.0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let (sx, sy) = match fit {
        "fill" => (w / iw, h / ih),
        "cover" => {
            let s = (w / iw).max(h / ih);
            (s, s)
        }
        _ => {
            let s = (w / iw).min(h / ih);
            (s, s)
        }
    };
    let (dw, dh) = (iw * sx, ih * sy);
    let (ox, oy) = (x + (w - dw) / 2.0, y + (h - dh) / 2.0);
    let pat = Pattern::new(
        img.as_ref(),
        SpreadMode::Pad,
        FilterQuality::Bilinear,
        pc.alpha,
        Transform::from_row(sx, 0.0, 0.0, sy, ox, oy),
    );
    let p = Paint { shader: pat, anti_alias: true, ..Default::default() };
    if let Some(r) = Rect::from_xywh(x.max(ox), y.max(oy), dw.min(w), dh.min(h)) {
        pc.pm.fill_rect(r, &p, tr, pc.mask.as_ref());
    }
}

/// An arc in OWL's angles: degrees from 12 o'clock, clockwise. A filled arc is a pie slice.
fn arc_path(cx: f32, cy: f32, r: f32, start: f32, sweep: f32, pie: bool) -> Option<Path> {
    let steps = ((sweep.abs() / 4.0).ceil() as usize).clamp(2, 180);
    let mut pb = PathBuilder::new();
    if pie {
        pb.move_to(cx, cy);
    }
    for i in 0..=steps {
        let a = (start + sweep * i as f32 / steps as f32 - 90.0).to_radians();
        let (px, py) = (cx + r * a.cos(), cy + r * a.sin());
        if i == 0 && !pie {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    if pie {
        pb.close();
    }
    pb.finish()
}

fn rounded_any(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let (x, w) = if w < 0.0 { (x + w, -w) } else { (x, w) };
    let (y, h) = if h < 0.0 { (y + h, -h) } else { (y, h) };
    rounded(x, y, w, h, r)
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let fin = |v: f32, d: f32| if v.is_finite() { v.clamp(-1e6, 1e6) } else { d };
    let (x, y, w, h, r) = (fin(x, 0.0), fin(y, 0.0), fin(w, 0.01).max(0.01), fin(h, 0.01).max(0.01), fin(r, 0.0));
    let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        return PathBuilder::from_rect(Rect::from_xywh(x, y, w, h).unwrap());
    }
    let k = r * 0.552_284_8;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish().unwrap()
}

fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    h
}

/// A tile's size in dp for `cells` (columns x rows) of the launcher's grid.
pub fn tile_dp(cells: (f32, f32)) -> (f32, f32) {
    (cells.0.max(1.0) * CELL_DP, cells.1.max(1.0) * CELL_DP)
}
