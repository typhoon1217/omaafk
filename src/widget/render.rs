//! Draws a widget's content as an Omarchy popup card (CPU, tiny-skia + ab_glyph):
//! the theme's popup background and opacity, its border (solid or the Hyprland
//! gradient), Hyprland's corner rounding, the monospace font and Omarchy's type scale.

use super::{Content, Line, Spec};
use crate::theme::Theme;
use ab_glyph::{Font, FontVec, PxScale, ScaleFont, VariableFont};
use std::process::Command;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect, SpreadMode, Stroke,
    Transform,
};

const MARQUEE_SPEED: f32 = 40.0; // logical px per second
const MIN_W: f32 = 140.0;
const MAX_W: f32 = 640.0;

/// Draws each character with the first font that has it (monospace, then Korean)
pub struct Fonts {
    list: Vec<FontVec>,
}

fn fc_match(pattern: &str) -> Option<(String, u32)> {
    let out = Command::new("fc-match").args(["-f", "%{file}\t%{index}", pattern]).output().ok()?;
    let s = String::from_utf8(out.stdout).ok()?;
    let (file, idx) = s.split_once('\t')?;
    // Variable fonts report (named instance << 16) | face index: only the face index loads
    let idx: u32 = idx.trim().parse().unwrap_or(0);
    Some((file.to_owned(), idx & 0xffff))
}

impl Fonts {
    pub fn load() -> Self {
        let mut list = Vec::new();
        let mut seen = Vec::new();
        for pat in ["monospace", "Noto Sans CJK KR", ":lang=ko", "sans-serif"] {
            if let Some((file, idx)) = fc_match(pat) {
                if seen.contains(&(file.clone(), idx)) {
                    continue;
                }
                if let Ok(bytes) = std::fs::read(&file)
                    && let Ok(mut f) = FontVec::try_from_vec_and_index(bytes, idx)
                {
                    // a variable font starts at its default instance, often the thinnest: use regular
                    f.set_variation(b"wght", 400.0);
                    list.push(f);
                    seen.push((file, idx));
                }
            }
        }
        Fonts { list }
    }

    fn pick(&self, ch: char) -> Option<&FontVec> {
        self.list.iter().find(|f| f.glyph_id(ch).0 != 0).or(self.list.first())
    }

    pub fn measure(&self, text: &str, size: f32) -> f32 {
        text.chars()
            .map(|ch| {
                self.pick(ch).map(|f| f.as_scaled(PxScale::from(size)).h_advance(f.glyph_id(ch))).unwrap_or(size * 0.6)
            })
            .sum()
    }

    /// One character as a path from its baseline origin (y down), and its advance.
    pub fn glyph(&self, ch: char, size: f32) -> (Option<tiny_skia::Path>, f32) {
        let Some(font) = self.pick(ch) else { return (None, size * 0.6) };
        let sf = font.as_scaled(PxScale::from(size));
        let id = font.glyph_id(ch);
        let adv = sf.h_advance(id);
        let Some(outline) = font.outline(id) else { return (None, adv) };
        let (hs, vs) = (sf.h_scale_factor(), sf.v_scale_factor());
        let m = |p: ab_glyph::Point| (p.x * hs, -p.y * vs);
        let mut pb = PathBuilder::new();
        let mut last: Option<ab_glyph::Point> = None;
        for c in &outline.curves {
            use ab_glyph::OutlineCurve::*;
            let (start, end) = match c {
                Line(a, b) => (*a, *b),
                Quad(a, _, b) => (*a, *b),
                Cubic(a, _, _, b) => (*a, *b),
            };
            if last != Some(start) {
                if last.is_some() {
                    pb.close();
                }
                let (x, y) = m(start);
                pb.move_to(x, y);
            }
            match c {
                Line(_, b) => {
                    let (x, y) = m(*b);
                    pb.line_to(x, y);
                }
                Quad(_, c1, b) => {
                    let ((cx, cy), (x, y)) = (m(*c1), m(*b));
                    pb.quad_to(cx, cy, x, y);
                }
                Cubic(_, c1, c2, b) => {
                    let ((ax, ay), (bx, by), (x, y)) = (m(*c1), m(*c2), m(*b));
                    pb.cubic_to(ax, ay, bx, by, x, y);
                }
            }
            last = Some(end);
        }
        pb.close();
        (pb.finish(), adv)
    }

    /// Ascent and descent (negative) of the main font at size
    pub fn vmetrics(&self, size: f32) -> (f32, f32) {
        match self.list.first() {
            Some(f) => {
                let sf = f.as_scaled(PxScale::from(size));
                (sf.ascent(), sf.descent())
            }
            None => (size * 0.8, -size * 0.2),
        }
    }

    /// Draws from the baseline (x, y), skipping anything outside clip. Returns the width drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        pm: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        rgba: [u8; 4],
        clip: (f32, f32),
        scale: f32,
    ) -> f32 {
        let mut pen = x;
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        for ch in text.chars() {
            let Some(font) = self.pick(ch) else { continue };
            let sf = font.as_scaled(PxScale::from(size * scale));
            let id = font.glyph_id(ch);
            let adv = sf.h_advance(id) / scale;
            if pen + adv < clip.0 || pen > clip.1 {
                pen += adv;
                continue;
            }
            let glyph = id.with_scale_and_position(size * scale, ab_glyph::point(pen * scale, y * scale));
            if let Some(og) = font.outline_glyph(glyph) {
                let b = og.px_bounds();
                let (cx0, cx1) = ((clip.0 * scale) as i32, (clip.1 * scale) as i32);
                let data = pm.data_mut();
                og.draw(|gx, gy, cov| {
                    let px = b.min.x as i32 + gx as i32;
                    let py = b.min.y as i32 + gy as i32;
                    if px < 0 || py < 0 || px >= w || py >= h || px < cx0 || px >= cx1 {
                        return;
                    }
                    let a = cov.min(1.0) * rgba[3] as f32 / 255.0;
                    let i = ((py * w + px) * 4) as usize;
                    // premultiplied source-over
                    for k in 0..3 {
                        let src = rgba[k] as f32 * a;
                        data[i + k] = (src + data[i + k] as f32 * (1.0 - a)).min(255.0) as u8;
                    }
                    data[i + 3] = (a * 255.0 + data[i + 3] as f32 * (1.0 - a)).min(255.0) as u8;
                });
            }
            pen += adv;
        }
        pen - x
    }
}

/// Sizes derived from the theme's base size (Omarchy's rem root) and the widget's `size`
struct Metrics {
    pad: f32,
    title: f32,
    body: f32,
    big: f32,
    row: f32,
    gap: f32,
}

impl Metrics {
    fn of(theme: &Theme, spec: &Spec) -> Self {
        let b = theme.font_base * spec.size.clamp(0.4, 6.0);
        Metrics {
            pad: (b * 1.5).round(),
            title: b,
            body: (b * 1.17).round(),
            big: (b * 3.8).round(),
            row: (b * 2.2).round(),
            gap: (b * 0.9).round(),
        }
    }
}

pub struct Renderer {
    pub fonts: std::rc::Rc<Fonts>,
}

/// Where everything goes, in logical px
struct Layout {
    w: f32,
    h: f32,
    title_y: f32,
    big_y: f32,
    side_x: f32,
    side_ys: Vec<f32>,
    rule_y: Option<f32>,
    lines_y: f32,
    head_w: f32,
    dot_w: f32,
    /// Width of the right-aligned text after bars
    tail_w: f32,
}

impl Renderer {
    pub fn new() -> Self {
        Renderer { fonts: std::rc::Rc::new(Fonts::load()) }
    }

    fn layout(&self, c: &Content, th: &Theme, spec: &Spec) -> Layout {
        let m = Metrics::of(th, spec);
        let f = &self.fonts;
        let mut y = m.pad;
        let mut inner: f32 = 0.0;

        let title_y = y + m.title;
        if let Some(t) = &c.title {
            inner = inner.max(f.measure(t, m.title));
            y += (m.title * 1.9).round();
        }

        let mut big_y = y;
        let mut side_x = m.pad;
        let mut side_ys = Vec::new();
        if let Some(b) = &c.big {
            let bw = f.measure(b, m.big);
            big_y = y + m.big * 0.78;
            side_x = m.pad + bw + m.gap * 1.4;
            let side_w = c.side.iter().map(|l| f.measure(&l.text, m.body)).fold(0.0, f32::max);
            inner = inner.max(bw + if c.side.is_empty() { 0.0 } else { m.gap * 1.4 + side_w });
            // side lines centred on the digits
            let n = c.side.len() as f32;
            let top = big_y - m.big * 0.36 - (n - 1.0) * m.body * 0.75;
            side_ys = (0..c.side.len()).map(|i| top + m.body * 0.36 + i as f32 * m.body * 1.5).collect();
            y += (m.big * 1.0).round();
        }

        let mut rule_y = None;
        if c.big.is_some() && !c.lines.is_empty() {
            rule_y = Some(y + m.gap * 0.6);
            y += m.gap * 1.4;
        }

        let dot_w = if c.lines.iter().any(|l| l.dot.is_some()) { m.body * 1.2 } else { 0.0 };
        let head_w = c
            .lines
            .iter()
            .filter_map(|l| l.head.as_ref())
            .map(|h| f.measure(h, m.body) + m.gap * 1.2)
            .fold(0.0, f32::max);
        let lines_y = y;
        let tail_w = c.lines.iter().filter(|l| l.bar.is_some()).map(|l| f.measure(&l.text, m.body)).fold(0.0, f32::max);
        for l in &c.lines {
            let body = if l.bar.is_some() {
                m.body * 8.0 + m.gap + tail_w
            } else if !l.spans.is_empty() {
                l.spans.iter().map(|(t, _)| f.measure(t, m.body)).sum()
            } else {
                f.measure(&l.text, m.body)
            };
            inner = inner.max(dot_w + head_w + body);
        }
        if !c.lines.is_empty() {
            y += c.lines.len() as f32 * m.row - (m.row - m.body * 1.4);
        }

        let w = if spec.width > 0 { spec.width as f32 } else { (inner + m.pad * 2.0).clamp(MIN_W, MAX_W) };
        Layout {
            w: w.ceil(),
            h: (y + m.pad).ceil(),
            title_y,
            big_y,
            side_x,
            side_ys,
            rule_y,
            lines_y,
            head_w,
            dot_w,
            tail_w,
        }
    }

    pub fn size(&self, c: &Content, th: &Theme, spec: &Spec) -> (u32, u32) {
        let l = self.layout(c, th, spec);
        (l.w as u32, l.h as u32)
    }

    /// True while something moves (a scrolling row or a blinking dot): then it is redrawn every frame
    pub fn animating(&self, c: &Content, th: &Theme, spec: &Spec) -> bool {
        let l = self.layout(c, th, spec);
        let m = Metrics::of(th, spec);
        let avail = l.w - m.pad * 2.0 - l.dot_w - l.head_w;
        c.lines.iter().any(|ln| {
            ln.blink || (ln.bar.is_none() && ln.spans.is_empty() && self.fonts.measure(&ln.text, m.body) > avail)
        })
    }

    pub fn paint(&self, c: &Content, th: &Theme, spec: &Spec, t: f32, scale: f32) -> Pixmap {
        let l = self.layout(c, th, spec);
        let m = Metrics::of(th, spec);
        let mut pm = Pixmap::new((l.w * scale).ceil() as u32, (l.h * scale).ceil() as u32).unwrap();
        let tr = Transform::from_scale(scale, scale);
        let card = spec.style != "bare";
        if card {
            self.card(&mut pm, th, spec, l.w, l.h, tr);
        }
        let f = &self.fonts;
        let full = (0.0, l.w);
        let rgba = |c: [u8; 3], a: u8| [c[0], c[1], c[2], a];
        // Without a card the text needs a shadow to read over the scene
        let text = |pm: &mut Pixmap, s: &str, x: f32, y: f32, size: f32, col: [u8; 4], clip: (f32, f32)| {
            if !card {
                f.draw(pm, s, x + 1.0, y + 1.5, size, [0, 0, 0, 170], clip, scale);
            }
            f.draw(pm, s, x, y, size, col, clip, scale)
        };

        if let Some(title) = &c.title {
            text(&mut pm, title, m.pad, l.title_y, m.title, rgba(th.accent, 255), full);
        }
        if let Some(big) = &c.big {
            text(&mut pm, big, m.pad, l.big_y, m.big, rgba(th.foreground, 255), full);
            for (ln, y) in c.side.iter().zip(&l.side_ys) {
                text(&mut pm, &ln.text, l.side_x, *y, m.body, rgba(ln.tone.rgb(th), 255), full);
            }
        }
        if let Some(y) = l.rule_y
            && let Some(r) = Rect::from_xywh(m.pad, y, l.w - m.pad * 2.0, 1.0)
        {
            let mut p = Paint::default();
            p.set_color(Color::from_rgba8(th.dim[0], th.dim[1], th.dim[2], 90));
            pm.fill_rect(r, &p, tr, None);
        }

        let x0 = m.pad;
        let x1 = l.w - m.pad;
        for (i, ln) in c.lines.iter().enumerate() {
            let y = l.lines_y + i as f32 * m.row + m.body;
            self.line(&mut pm, ln, th, &m, (x0, x1), y, &l, t, scale, card);
        }
        pm
    }

    #[allow(clippy::too_many_arguments)]
    fn line(
        &self,
        pm: &mut Pixmap,
        ln: &Line,
        th: &Theme,
        m: &Metrics,
        (x0, x1): (f32, f32),
        y: f32,
        l: &Layout,
        t: f32,
        scale: f32,
        card: bool,
    ) {
        let f = &self.fonts;
        let tr = Transform::from_scale(scale, scale);
        if let Some(dot) = ln.dot {
            let c = dot.rgb(th);
            let dim = ln.blink && (t * 1.6).fract() > 0.5;
            let mut p = Paint { anti_alias: true, ..Default::default() };
            p.set_color(Color::from_rgba8(c[0], c[1], c[2], if dim { 90 } else { 255 }));
            let r = m.body * 0.3;
            if let Some(circle) = PathBuilder::from_circle(x0 + r, y - m.body * 0.36, r) {
                pm.fill_path(&circle, &p, FillRule::Winding, tr, None);
            }
        }
        let shadow = |pm: &mut Pixmap, s: &str, x: f32, clip: (f32, f32)| {
            if !card {
                f.draw(pm, s, x + 1.0, y + 1.5, m.body, [0, 0, 0, 170], clip, scale);
            }
        };
        let mut x = x0 + l.dot_w;
        if let Some(head) = &ln.head {
            let c = ln.dot.unwrap_or(ln.tone).rgb(th);
            shadow(pm, head, x, (0.0, l.w));
            f.draw(pm, head, x, y, m.body, [c[0], c[1], c[2], 255], (0.0, l.w), scale);
        }
        x += l.head_w;
        if let Some((frac, tone)) = ln.bar {
            // track and fill, then the value right-aligned
            let bh = (m.body * 0.42).round().max(3.0);
            let by = y - m.body * 0.36 - bh / 2.0;
            let bx1 = x1 - l.tail_w - m.gap;
            let tc = th.dim;
            let fc = tone.rgb(th);
            let mut p = Paint { anti_alias: true, ..Default::default() };
            if let Some(r) = Rect::from_xywh(x, by, (bx1 - x).max(1.0), bh) {
                p.set_color(Color::from_rgba8(tc[0], tc[1], tc[2], 70));
                pm.fill_rect(r, &p, tr, None);
            }
            if let Some(r) = Rect::from_xywh(x, by, ((bx1 - x) * frac.clamp(0.0, 1.0)).max(1.0), bh) {
                p.set_color(Color::from_rgba8(fc[0], fc[1], fc[2], 255));
                pm.fill_rect(r, &p, tr, None);
            }
            let c = ln.tone.rgb(th);
            let tx = x1 - f.measure(&ln.text, m.body);
            shadow(pm, &ln.text, tx, (0.0, l.w));
            f.draw(pm, &ln.text, tx, y, m.body, [c[0], c[1], c[2], 255], (0.0, l.w), scale);
            return;
        }
        if !ln.spans.is_empty() {
            for (text, tone) in &ln.spans {
                if *tone == super::Tone::Highlight {
                    let w = f.measure(text, m.body);
                    let pad = m.body * 0.25;
                    let mut p = Paint { anti_alias: true, ..Default::default() };
                    p.set_color(Color::from_rgba8(th.accent[0], th.accent[1], th.accent[2], 255));
                    let r = (m.body * 0.3).min(th.radius.max(2.0));
                    let pill = rounded_rect(x - pad, y - m.body * 0.95, w + pad * 2.0, m.body * 1.25, r);
                    pm.fill_path(&pill, &p, FillRule::Winding, tr, None);
                }
                let c = tone.rgb(th);
                shadow(pm, text, x, (x, x1));
                x += f.draw(pm, text, x, y, m.body, [c[0], c[1], c[2], 255], (x, x1), scale);
            }
            return;
        }
        let c = ln.tone.rgb(th);
        let col = [c[0], c[1], c[2], if ln.head.is_some() { 220 } else { 255 }];
        let tw = f.measure(&ln.text, m.body);
        let clip = (x, x1);
        if tw <= x1 - x {
            shadow(pm, &ln.text, x, clip);
            f.draw(pm, &ln.text, x, y, m.body, col, clip, scale);
        } else {
            // too long: scroll slowly, wrapping round
            let gap = m.body * 3.0;
            let off = (t * MARQUEE_SPEED) % (tw + gap);
            for start in [x - off, x - off + tw + gap] {
                shadow(pm, &ln.text, start, clip);
                f.draw(pm, &ln.text, start, y, m.body, col, clip, scale);
            }
        }
    }

    /// Omarchy popup card: background at the theme's opacity, rounded like Hyprland windows,
    /// with the popup border (solid or the active-border gradient)
    pub fn card(&self, pm: &mut Pixmap, th: &Theme, spec: &Spec, w: f32, h: f32, tr: Transform) {
        let bw = th.border_width.max(0.0);
        let r = th.radius.min(h / 2.0).min(w / 2.0);
        let alpha = spec.opacity.unwrap_or(th.background_alpha).clamp(0.0, 1.0);
        let bg = th.background;
        let mut fill = Paint { anti_alias: true, ..Default::default() };
        fill.set_color(Color::from_rgba8(bg[0], bg[1], bg[2], (alpha * 255.0) as u8));
        let body = rounded_rect(0.0, 0.0, w, h, r);
        pm.fill_path(&body, &fill, FillRule::Winding, tr, None);
        if bw <= 0.0 || th.border.is_empty() {
            return;
        }
        let edge = rounded_rect(bw / 2.0, bw / 2.0, w - bw, h - bw, (r - bw / 2.0).max(0.0));
        let color = |c: [u8; 4]| Color::from_rgba8(c[0], c[1], c[2], c[3]);
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        if th.border.len() == 1 {
            paint.set_color(color(th.border[0]));
        } else {
            // Hyprland gradient: angle in degrees, 0 = left to right, counter-clockwise
            let a = th.border_angle.to_radians();
            let (dx, dy) = (a.cos(), -a.sin());
            let half = (w.abs() * dx.abs() + h.abs() * dy.abs()) / 2.0;
            let (cx, cy) = (w / 2.0, h / 2.0);
            let n = th.border.len() as f32 - 1.0;
            let stops = th.border.iter().enumerate().map(|(i, c)| GradientStop::new(i as f32 / n, color(*c))).collect();
            match LinearGradient::new(
                Point::from_xy(cx - dx * half, cy - dy * half),
                Point::from_xy(cx + dx * half, cy + dy * half),
                stops,
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                Some(shader) => paint.shader = shader,
                None => paint.set_color(color(th.border[0])),
            }
        }
        pm.stroke_path(&edge, &paint, &Stroke { width: bw, ..Default::default() }, tr, None);
    }
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> tiny_skia::Path {
    if r <= 0.0 {
        return PathBuilder::from_rect(Rect::from_xywh(x, y, w.max(1.0), h.max(1.0)).unwrap());
    }
    // circular corners (cubic approximation)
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
