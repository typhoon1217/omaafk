//! Places widgets on one monitor so they never overlap or leave the screen, whatever its
//! shape (a wide monitor, a portrait one, a small laptop panel):
//!
//!   1. Each widget starts where its anchor and margin put it. On a portrait monitor
//!      `portrait_anchor` / `portrait_margin` take over, and `show_on` can skip it.
//!   2. A card wider than the monitor is narrowed (its long rows scroll instead).
//!   3. A widget that would overlap one already placed slides away from its edge
//!      (down from the top, up from the bottom) until it is clear. Widgets sharing a
//!      corner therefore stack instead of piling up.
//!   4. If something still does not fit, everything is laid out again smaller
//!      (down to 60%). Whatever does not fit even then is hidden on that monitor only.

use super::Spec;

pub const GAP: i32 = 14;
const FITS: [f32; 4] = [1.0, 0.85, 0.72, 0.6];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    fn hits(&self, o: &Rect) -> bool {
        self.x < o.x + o.w + GAP
            && o.x < self.x + self.w + GAP
            && self.y < o.y + o.h + GAP
            && o.y < self.y + self.h + GAP
    }
}

/// The spec as it applies to a monitor of this shape (None = not shown there)
pub fn for_shape(base: &Spec, portrait: bool) -> Option<Spec> {
    match base.show_on.as_str() {
        "portrait" if !portrait => return None,
        "landscape" if portrait => return None,
        _ => {}
    }
    let mut s = base.clone();
    if portrait {
        if !s.portrait_anchor.is_empty() {
            s.anchor = s.portrait_anchor.clone();
        }
        if let Some(m) = s.portrait_margin {
            s.margin = m;
        }
    }
    Some(s)
}

/// Lays out `specs` on a `w`×`h` monitor. `measure(i, spec)` gives widget i's card size.
/// Returns, per widget, the spec to draw it with (size and width adjusted) and its place.
pub fn plan(
    w: i32,
    h: i32,
    specs: &[Option<Spec>],
    measure: impl Fn(usize, &Spec) -> (u32, u32),
) -> Vec<Option<(Spec, Rect)>> {
    let mut last = Vec::new();
    for (round, fit) in FITS.iter().enumerate() {
        let final_round = round == FITS.len() - 1;
        let mut placed: Vec<Rect> = Vec::new();
        let mut out = Vec::new();
        let mut ok = true;
        for (i, spec) in specs.iter().enumerate() {
            let Some(base) = spec else {
                out.push(None);
                continue;
            };
            let mut s = base.clone();
            s.size *= fit;
            let [mx, my] = s.margin;
            let (mut cw, mut ch) = measure(i, &s);
            let max_w = (w - 2 * mx.max(0)).max(80);
            if cw as i32 > max_w {
                s.width = max_w as u32;
                (cw, ch) = measure(i, &s);
            }
            let (cw, ch) = (cw as i32, ch as i32);
            let a = s.anchor.as_str();
            let x = if a.contains("left") {
                mx
            } else if a.contains("right") {
                w - mx - cw
            } else {
                (w - cw) / 2
            };
            let (mut y, down) = if a.contains("top") {
                (my, true)
            } else if a.contains("bottom") {
                (h - my - ch, false)
            } else {
                ((h - ch) / 2, true)
            };
            let mut r = Rect { x: x.clamp(0, (w - cw).max(0)), y, w: cw, h: ch };
            // slide away from the edge until clear of everything placed so far
            while let Some(o) = placed.iter().find(|o| o.hits(&r)) {
                y = if down { o.y + o.h + GAP } else { o.y - GAP - ch };
                r.y = y;
            }
            if r.y < 0 || r.y + r.h > h {
                if final_round {
                    out.push(None); // hidden on this monitor
                    continue;
                }
                ok = false;
                break;
            }
            placed.push(r);
            out.push(Some((s, r)));
        }
        if ok || final_round {
            return out;
        }
        last = out;
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(anchor: &str) -> Option<Spec> {
        Some(Spec { anchor: anchor.into(), margin: [40, 40], ..Default::default() })
    }

    fn no_overlap(rs: &[Rect]) -> bool {
        rs.iter().enumerate().all(|(i, a)| rs[i + 1..].iter().all(|b| !a.hits(b)))
    }

    #[test]
    fn same_corner_stacks() {
        let specs = vec![spec("bottom-right"), spec("bottom-right")];
        let p = plan(1920, 1080, &specs, |_, _| (400, 200));
        let rs: Vec<Rect> = p.iter().flatten().map(|(_, r)| *r).collect();
        assert_eq!(rs.len(), 2);
        assert!(no_overlap(&rs));
        assert!(rs[1].y < rs[0].y); // the second one went up
    }

    #[test]
    fn row_on_portrait_does_not_overlap() {
        // three cards across the top fit a landscape monitor but not a portrait one
        let specs = vec![spec("top-left"), spec("top"), spec("top-right")];
        let p = plan(1080, 1920, &specs, |_, s| ((480.0 * s.size) as u32, (160.0 * s.size) as u32));
        let rs: Vec<Rect> = p.iter().flatten().map(|(_, r)| *r).collect();
        assert_eq!(rs.len(), 3);
        assert!(no_overlap(&rs));
        assert!(rs.iter().all(|r| r.x >= 0 && r.x + r.w <= 1080 && r.y >= 0 && r.y + r.h <= 1920));
    }

    #[test]
    fn too_wide_is_narrowed() {
        let p = plan(600, 800, &[spec("top-left")], |_, s| (if s.width > 0 { s.width } else { 900 }, 100));
        let (s, r) = p[0].as_ref().unwrap();
        assert_eq!(s.width, 520);
        assert!(r.x + r.w <= 600);
    }

    #[test]
    fn shrinks_then_hides() {
        let specs: Vec<_> = (0..6).map(|_| spec("top-left")).collect();
        let p = plan(800, 600, &specs, |_, s| ((300.0 * s.size) as u32, (200.0 * s.size) as u32));
        let shown: Vec<_> = p.iter().flatten().collect();
        assert!(!shown.is_empty() && shown.len() < 6);
        assert!(shown[0].0.size < 1.0); // it tried smaller first
        let rs: Vec<Rect> = shown.iter().map(|(_, r)| *r).collect();
        assert!(no_overlap(&rs));
    }

    #[test]
    fn shape_rules() {
        let mut s = Spec { show_on: "landscape".into(), ..Default::default() };
        assert!(for_shape(&s, true).is_none());
        s.show_on = "any".into();
        s.portrait_anchor = "top".into();
        assert_eq!(for_shape(&s, true).unwrap().anchor, "top");
        assert_eq!(for_shape(&s, false).unwrap().anchor, "bottom-right");
    }
}

#[cfg(test)]
mod portrait_case {
    use super::*;

    #[test]
    fn stress_portrait_fits_full_size() {
        let mk = |a: &str| Some(Spec { anchor: a.into(), margin: [48, 48], ..Default::default() });
        let specs =
            vec![mk("bottom-left"), mk("bottom-right"), mk("bottom-right"), mk("top"), mk("top-left"), mk("top-right")];
        let sizes = [(360, 120), (480, 200), (420, 90), (460, 90), (460, 90), (460, 90)];
        let p =
            plan(1080, 1920, &specs, |i, s| ((sizes[i].0 as f32 * s.size) as u32, (sizes[i].1 as f32 * s.size) as u32));
        for (i, x) in p.iter().enumerate() {
            eprintln!("{i}: {:?}", x.as_ref().map(|(s, r)| (s.size, *r)));
        }
        assert!(p.iter().all(|x| x.as_ref().is_some_and(|(s, _)| s.size == 1.0)));
    }
}
