//! 유리 패널 위젯: 시계와 herdr 상태를 반투명 카드에 그린다 (CPU, tiny-skia + ab_glyph).
//!
//! 카드 자체는 옅게만 칠하고, 뒤를 흐리게 하는 건 Hyprland 레이어 blur 에 맡긴다
//! (Omarchy 의 Glassy 바와 같은 방식). 그래서 영상 위에서도, GPU 장면 위에서도 똑같다.

use crate::status::{Groups, State};
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use std::process::Command;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect, SpreadMode, Stroke,
    Transform,
};

pub const WIDTH: f32 = 440.0; // 논리 픽셀
const PAD: f32 = 22.0;
const ROW_H: f32 = 28.0;
const HEADER_H: f32 = 58.0;
const MARQUEE_SPEED: f32 = 40.0; // 넘치는 줄이 흘러가는 속도 (논리 px/초)

/// 글자마다 그 글자를 가진 첫 글꼴로 그린다 (영문 → 한글 순).
pub struct Fonts {
    list: Vec<FontVec>,
}

fn fc_match(pattern: &str) -> Option<(String, u32)> {
    let out = Command::new("fc-match").args(["-f", "%{file}\t%{index}", pattern]).output().ok()?;
    let s = String::from_utf8(out.stdout).ok()?;
    let (file, idx) = s.split_once('\t')?;
    Some((file.to_owned(), idx.trim().parse().unwrap_or(0)))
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
                    && let Ok(f) = FontVec::try_from_vec_and_index(bytes, idx)
                {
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

    /// 기준선 (x, y) 부터 글자를 그린다. clip 밖은 그리지 않는다. 그린 폭을 돌려준다.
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
                    let a = cov * rgba[3] as f32 / 255.0;
                    let i = ((py * w + px) * 4) as usize;
                    // 미리 곱한 알파로 덮어 그리기 (source-over)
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

pub struct Painter {
    fonts: Fonts,
    pub started: std::time::Instant,
}

/// 지금 시각 (시, 분, 요일, 월, 일) — libc localtime
fn local_now() -> (i32, i32, i32, i32, i32) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_hour, tm.tm_min, tm.tm_wday, tm.tm_mon + 1, tm.tm_mday)
    }
}

const WEEKDAYS_KO: [&str; 7] = ["일", "월", "화", "수", "목", "금", "토"];
const WEEKDAYS_EN: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS_EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// 날짜 줄: 한국어 로캘이면 "12월 26일 토요일", 아니면 "Sat, Dec 26"
fn date_line(mo: i32, dd: i32, wd: i32) -> String {
    let lang = ["LC_ALL", "LC_TIME", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
    let wd = wd as usize % 7;
    if lang.is_some_and(|l| l.starts_with("ko")) {
        format!("{mo}월 {dd}일 {}요일", WEEKDAYS_KO[wd])
    } else {
        format!("{}, {} {dd}", WEEKDAYS_EN[wd], MONTHS_EN[(mo as usize + 11) % 12])
    }
}

fn rgba(c: crate::canvas::Rgb, a: u8) -> [u8; 4] {
    [c.0, c.1, c.2, a]
}

impl Painter {
    pub fn new() -> Self {
        Painter { fonts: Fonts::load(), started: std::time::Instant::now() }
    }

    /// 패널 크기 (논리 px). status 가 None 이면 시계만.
    pub fn size(&self, groups: Option<&Groups>) -> (u32, u32) {
        let rows = match groups {
            Some(g) if g.is_empty() => 1,
            Some(g) => g.len(),
            None => 0,
        };
        let body = if rows > 0 { 14.0 + rows as f32 * ROW_H } else { 0.0 };
        (WIDTH as u32, (PAD * 2.0 + HEADER_H + body) as u32)
    }

    /// 넘치는 줄이 있으면 true (그때만 매 프레임 다시 그린다)
    pub fn animating(&self, groups: Option<&Groups>) -> bool {
        let Some(g) = groups else { return false };
        let avail = self.label_area().1 - self.label_area().0;
        g.iter().any(|(_, labels)| self.fonts.measure(&labels.join("   ·   "), 14.0) > avail)
    }

    fn label_area(&self) -> (f32, f32) {
        (PAD + 128.0, WIDTH - PAD)
    }

    pub fn paint(&self, groups: Option<&Groups>, scale: f32) -> Pixmap {
        let (lw, lh) = self.size(groups);
        let mut pm = Pixmap::new((lw as f32 * scale) as u32, (lh as f32 * scale) as u32).unwrap();
        let tr = Transform::from_scale(scale, scale);
        let (w, h) = (lw as f32, lh as f32);

        // 카드: 옅은 어둠 + 위쪽 빛 + 얇은 테두리
        let card = rounded_rect(0.5, 0.5, w - 1.0, h - 1.0, 22.0);
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(Color::from_rgba8(14, 14, 20, 110));
        pm.fill_path(&card, &paint, FillRule::Winding, tr, None);
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(0.0, 0.0),
            Point::from_xy(0.0, h * 0.6),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, 30)),
                GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 0)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let p = Paint { shader, anti_alias: true, ..Default::default() };
            pm.fill_path(&card, &p, FillRule::Winding, tr, None);
        }
        let mut edge = Paint { anti_alias: true, ..Default::default() };
        edge.set_color(Color::from_rgba8(255, 255, 255, 46));
        pm.stroke_path(&card, &edge, &Stroke { width: 1.0, ..Default::default() }, tr, None);

        // 머리: 큰 시계, 옆에 날짜와 자리 비운 시간
        let (hh, mm, wd, mo, dd) = local_now();
        let f = &self.fonts;
        let white = [245, 245, 250, 255];
        let dim = [235, 235, 245, 150];
        let full = (0.0, w);
        let clock = format!("{hh:02}:{mm:02}");
        let cw = f.draw(&mut pm, &clock, PAD, PAD + 42.0, 46.0, white, full, scale);
        let away = self.started.elapsed().as_secs() / 60;
        let away = if away >= 60 { format!("AFK {}h {:02}m", away / 60, away % 60) } else { format!("AFK {away}m") };
        f.draw(&mut pm, &date_line(mo, dd, wd), PAD + cw + 16.0, PAD + 20.0, 14.0, dim, full, scale);
        f.draw(&mut pm, &away, PAD + cw + 16.0, PAD + 40.0, 14.0, dim, full, scale);

        let Some(groups) = groups else { return pm };
        // 구분선
        let line = Rect::from_xywh(PAD, PAD + HEADER_H + 4.0, w - PAD * 2.0, 1.0).unwrap();
        let mut lp = Paint::default();
        lp.set_color(Color::from_rgba8(255, 255, 255, 34));
        pm.fill_rect(line, &lp, tr, None);

        let top = PAD + HEADER_H + 14.0;
        if groups.is_empty() {
            f.draw(&mut pm, "herdr  ·  no agents", PAD, top + 19.0, 14.0, dim, full, scale);
            return pm;
        }
        let t = self.started.elapsed().as_secs_f32();
        let (ax0, ax1) = self.label_area();
        for (i, (st, labels)) in groups.iter().enumerate() {
            let y = top + i as f32 * ROW_H + 19.0;
            let (_, col) = st.style();
            // 상태 점 (blocked 는 깜빡인다)
            let blink = *st == State::Blocked && (t * 2.0).fract() > 0.5;
            let mut dot = Paint { anti_alias: true, ..Default::default() };
            dot.set_color(Color::from_rgba8(col.0, col.1, col.2, if blink { 110 } else { 255 }));
            if let Some(c) = PathBuilder::from_circle(PAD + 5.0, y - 5.0, 5.0) {
                pm.fill_path(&c, &dot, FillRule::Winding, tr, None);
            }
            f.draw(
                &mut pm,
                &format!("{} {}", st.name(), labels.len()),
                PAD + 18.0,
                y,
                15.0,
                rgba(col, 235),
                full,
                scale,
            );

            // 이름들: 넘치면 천천히 흘러간다
            let text = labels.join("   ·   ");
            let tw = f.measure(&text, 14.0);
            let label_col = [235, 235, 245, 215];
            if tw <= ax1 - ax0 {
                f.draw(&mut pm, &text, ax0, y, 14.0, label_col, (ax0, ax1), scale);
            } else {
                let gap = 48.0;
                let off = (t * MARQUEE_SPEED) % (tw + gap);
                f.draw(&mut pm, &text, ax0 - off, y, 14.0, label_col, (ax0, ax1), scale);
                f.draw(&mut pm, &text, ax0 - off + tw + gap, y, 14.0, label_col, (ax0, ax1), scale);
            }
        }
        pm
    }
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> tiny_skia::Path {
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish().unwrap()
}
