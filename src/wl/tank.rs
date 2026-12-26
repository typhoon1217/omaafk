//! What stands in the aquarium and how far back: every leaf, stalk and stone on its own, at its
//! own depth. The betta (betta.rs) steers by this table, and gpu.rs draws it, back to front,
//! with the betta and the bubbles in their places between.
//!
//! x runs 0..ASPECT and y 0..1 (up) over the backdrop; depth z is 0 at the front glass and 1 at
//! the back one.

use super::betta::{ASPECT, Betta};
use super::pieces::{self as p, Piece};

/// The tank's depth, in backdrop heights at the front glass
pub const DEPTH: f32 = 0.95;

/// How much smaller things are, this far back
pub fn scale(z: f32) -> f32 {
    1.0 / (1.0 + 0.75 * z)
}

/// Where the sand is
pub fn ground(z: f32) -> f32 {
    // steeper near the front, as a floor seen from just above it is
    0.045 + 0.150 * (1.0 - scale(z)) / (1.0 - scale(1.0))
}

/// Where the water ends
pub fn surface(z: f32) -> f32 {
    0.912 - 0.131 * (1.0 - scale(z)) / (1.0 - scale(1.0))
}

/// Where the side glasses are at this depth, 0..1 across the backdrop
pub fn walls(z: f32) -> [f32; 2] {
    let k = (1.0 - scale(z)) / (1.0 - scale(1.0));
    [0.018 + 0.125 * k, 1.050 - 0.120 * k]
}

pub struct Thing {
    pub piece: Piece,
    /// Its foot, 0..1 across the backdrop
    pub x: f32,
    pub z: f32,
    /// Its height at the front glass, in backdrop heights; and how high over the sand it starts
    pub h: f32,
    pub up: f32,
    pub lean: f32,
    pub flip: bool,
    /// How wide it is drawn, 1 as in its picture
    pub wide: f32,
    /// How far the water moves its tip
    pub sway: f32,
}

const fn thing(piece: Piece, x: f32, z: f32, h: f32, lean: f32, sway: f32) -> Thing {
    Thing { piece, x, z, h, up: -0.012, lean, flip: false, wide: 1.0, sway }
}

const fn stalk(piece: Piece, x: f32, z: f32, h: f32, lean: f32) -> Thing {
    Thing { up: -0.03, wide: 0.66, ..thing(piece, x, z, h, lean, 0.0) }
}

const fn bush(piece: Piece, x: f32, z: f32, h: f32) -> Thing {
    Thing { up: -0.17 * h, ..thing(piece, x, z, h, 0.0, 0.35) }
}

/// What does not move
const fn gear(piece: Piece, x: f32, z: f32, h: f32, up: f32) -> Thing {
    Thing { up, ..thing(piece, x, z, h, 0.0, 0.0) }
}

const fn flipped(t: Thing) -> Thing {
    Thing { flip: true, ..t }
}

/// The filter: its depth
const FILTER_Z: f32 = 0.80;

/// Everything in the tank, its roots under the sand. The middle is left open, for the betta to come and go
pub const THINGS: [Thing; 47] = [
    // feathery stems along the back
    thing(p::HORNWORT_1, 0.205, 0.93, 0.78, 0.05, 1.0),
    thing(p::HORNWORT_2, 0.245, 0.88, 0.66, -0.04, 1.0),
    flipped(thing(p::HORNWORT_3, 0.315, 0.95, 0.72, 0.03, 1.0)),
    flipped(thing(p::HORNWORT_1, 0.735, 0.95, 0.62, 0.02, 1.0)),
    thing(p::HORNWORT_4, 0.790, 0.92, 0.82, -0.05, 1.0),
    flipped(thing(p::HORNWORT_2, 0.868, 0.86, 0.70, 0.06, 1.0)),
    // bamboo, from the sand up through the surface
    stalk(p::BAMBOO_1, 0.205, 0.78, 1.50, 0.01),
    stalk(p::BAMBOO_2, 0.395, 0.84, 1.55, -0.012),
    stalk(p::BAMBOO_3, 0.565, 0.66, 1.42, 0.012),
    stalk(p::BAMBOO_4, 0.875, 0.74, 1.48, -0.02),
    stalk(p::BAMBOO_5, 0.140, 0.52, 1.32, 0.035),
    stalk(p::BAMBOO_6, 0.945, 0.40, 1.24, -0.035),
    // the fern, leaf by leaf, fanning out from one foot
    thing(p::LEAF_2, 0.272, 0.72, 0.80, 0.04, 0.8),
    flipped(thing(p::LEAF_7, 0.280, 0.69, 0.74, 0.30, 0.8)),
    thing(p::LEAF_3, 0.262, 0.66, 0.68, -0.24, 0.7),
    flipped(thing(p::LEAF_4, 0.285, 0.62, 0.62, 0.52, 0.8)),
    thing(p::LEAF_5, 0.264, 0.60, 0.57, -0.48, 0.8),
    thing(p::LEAF_7, 0.268, 0.56, 0.66, -0.08, 0.9),
    flipped(thing(p::LEAF_6, 0.280, 0.52, 0.56, 0.20, 0.7)),
    thing(p::LEAF_4, 0.262, 0.48, 0.48, -0.36, 0.8),
    thing(p::LEAF_8, 0.290, 0.45, 0.40, 0.62, 0.7),
    flipped(thing(p::LEAF_1, 0.255, 0.42, 0.36, -0.70, 0.7)),
    // the lantern
    Thing { piece: p::LANTERN, x: 0.735, z: 0.50, h: 0.86, up: -0.035, lean: 0.0, flip: false, wide: 1.0, sway: 0.0 },
    // a few leaves by it
    thing(p::LEAF_7, 0.845, 0.62, 0.52, -0.26, 0.8),
    flipped(thing(p::LEAF_4, 0.858, 0.57, 0.48, 0.30, 0.8)),
    thing(p::LEAF_8, 0.655, 0.60, 0.30, 0.20, 0.7),
    // low bushes, nearer
    bush(p::BUSH_1, 0.395, 0.56, 0.27),
    bush(p::BUSH_2, 0.625, 0.36, 0.25),
    flipped(bush(p::BUSH_3, 0.820, 0.33, 0.30)),
    bush(p::BUSH_4, 0.195, 0.30, 0.29),
    flipped(bush(p::BUSH_1, 0.885, 0.24, 0.32)),
    bush(p::BUSH_2, 0.150, 0.20, 0.28),
    flipped(bush(p::BUSH_4, 0.470, 0.90, 0.26)),
    bush(p::BUSH_3, 0.640, 0.92, 0.28),
    // what keeps the water clean and warm, along the back
    gear(p::FILTER, 0.893, FILTER_Z, 0.68, -0.012),
    // the heater by the lantern, its cable up out of the water
    gear(p::HEATER, 0.838, 0.950, 0.58, 0.06),
    gear(p::CABLE, 0.8265, 0.951, 0.86, 0.60),
    // the thermometer in the corner, just under the surface
    gear(p::THERMOMETER, 0.176, 0.975, 0.32, 0.67),
    // leaves of Indian almond, fallen on the sand, and two that lean on the bamboo
    // and the lantern
    gear(p::FALLEN_1, 0.500, 0.30, 0.070, -0.004),
    flipped(gear(p::FALLEN_2, 0.350, 0.17, 0.066, -0.004)),
    flipped(gear(p::FALLEN_1, 0.560, 0.80, 0.075, -0.004)),
    thing(p::ALMOND_2, 0.535, 0.70, 0.27, 0.42, 0.25),
    thing(p::ALMOND_1, 0.672, 0.43, 0.22, -0.50, 0.25),
    // right at the front glass, in the corners
    thing(p::LEAF_2, 0.080, 0.09, 0.54, 0.05, 0.8),
    flipped(thing(p::LEAF_4, 0.095, 0.13, 0.38, 0.36, 0.8)),
    thing(p::LEAF_7, 0.992, 0.05, 0.54, -0.12, 0.8),
    flipped(thing(p::LEAF_1, 0.980, 0.10, 0.34, -0.45, 0.8)),
];

/// Where the filter lets its air out: x, y, depth
pub fn outlet() -> [f32; 3] {
    let t = THINGS.iter().find(|t| t.z == FILTER_Z).expect("a filter");
    let [x, y, _, h] = t.rect();
    [x, y + h, t.z - 0.005]
}

impl Thing {
    /// Foot x, foot y, width, height on the backdrop
    pub fn rect(&self) -> [f32; 4] {
        let s = scale(self.z);
        [self.x * ASPECT, ground(self.z) + self.up * s, self.h * self.piece.aspect * self.wide * s, self.h * s]
    }

    /// How far across it reaches between these two heights, swaying
    pub fn across(&self, low: f32, high: f32) -> [f32; 2] {
        let [x, y, w, _] = self.rect();
        let [b0, b1, y0, y1] = self.bounds();
        let at = |v: f32| x + (v.clamp(y0, y1) - y) * self.lean.tan();
        let (a, b) = (at(low), at(high));
        let room = 0.40 * w + 0.03 * self.sway;
        [(a.min(b) - room).max(b0), (a.max(b) + room).min(b1)]
    }

    /// The box it keeps to, swaying: x0, x1, y0, y1
    pub fn bounds(&self) -> [f32; 4] {
        let [x, y, w, h] = self.rect();
        let tip = x + self.lean.sin() * h;
        let room = 0.36 * w + 0.02 * self.sway;
        [x.min(tip) - room, x.max(tip) + room, y, y + h * self.lean.cos()]
    }
}

/// One quad for scene.wgsl's vs_piece
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Quad {
    /// foot x, y; width, height
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    /// depth, sway, phase, kind
    pub more: [f32; 4],
    /// lean, where the surface is at its depth, how light it is, where the sand is
    pub extra: [f32; 4],
}

const PIECE: f32 = 0.0;
const SHADOW: f32 = 1.0;
const BUBBLE: f32 = 2.0;
const BETTA: f32 = 3.0;
const MIRRORED: f32 = 4.0;
pub const MAX_QUADS: usize = 400;

/// The tank as it is now, back to front
pub fn quads(b: &Betta) -> Vec<Quad> {
    let mut out = Vec::with_capacity(MAX_QUADS);
    let shadow = |x: f32, z: f32, w: f32, dark: f32| Quad {
        rect: [x, ground(z), w, w * 0.22],
        uv: [0.0; 4],
        more: [z + 0.02, dark, 0.0, SHADOW],
        extra: [0.0; 4],
    };
    for (i, t) in THINGS.iter().enumerate() {
        let r = t.rect();
        let q = &t.piece.uv;
        let uv = if t.flip { [q[2], q[1], q[0], q[3]] } else { *q };
        out.push(Quad {
            rect: r,
            uv,
            more: [t.z, t.sway, i as f32 * 1.7, PIECE],
            // no two alike, and darker in among the others
            extra: [t.lean, surface(t.z), 1.04 - 0.24 * t.z - 0.13 * ((i * 7) % 5) as f32 / 4.0, ground(t.z)],
        });
        if t.up < 0.05 {
            out.push(shadow(r[0], t.z, (r[2] * 1.15).clamp(0.09, 0.40), 0.40));
        }
    }
    let [x, y, size, z] = b.place();
    let high = ((y - ground(z)) / 0.6).clamp(0.0, 1.0);
    out.push(shadow(x, z, size * (0.55 + 0.35 * high), 0.42 * (1.0 - 0.7 * high)));
    // its picture is 1.4 x 1.12 of its size, about its middle
    let at = [x, y - 0.56 * size, 1.4 * size, 1.12 * size];
    out.push(Quad {
        rect: at,
        uv: [0.0, 0.0, 1.0, 1.0],
        more: [z, 0.0, 0.0, BETTA],
        extra: [0.0, surface(z), 0.0, 0.0],
    });
    let over = 2.0 * surface(z) - y;
    if over - 0.56 * size < 0.912 {
        let at = [x, over - 0.56 * size, 1.4 * size, 1.12 * size];
        let more = [z + 0.001, 0.0, 0.0, MIRRORED];
        out.push(Quad { rect: at, uv: [0.0, 1.0, 1.0, 0.0], more, extra: [0.0, surface(z), 0.0, 0.0] });
    }
    for (i, q) in b.foam.bubbles.iter().take(MAX_QUADS - out.len()).enumerate() {
        out.push(Quad {
            rect: [q.at[0], q.at[1] - 1.15 * q.r, 2.3 * q.r, 2.3 * q.r],
            uv: [0.0, 0.0, 1.0, 1.0],
            more: [q.z, q.nest as u8 as f32, i as f32 * 2.4, BUBBLE],
            extra: [0.0, surface(q.z), 0.0, 0.0],
        });
    }
    out.sort_by(|a, b| b.more[0].total_cmp(&a.more[0]));
    out
}

/// Which season it is outside: 0 winter, 1 spring, 2 summer, 3 autumn
pub fn season(name: &str) -> usize {
    match name {
        "winter" => 0,
        "spring" => 1,
        "summer" => 2,
        "autumn" | "fall" => 3,
        _ => {
            let days = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64() / 86400.0);
            // months since 1 January 1970, near enough; December to February is winter
            (((days / 30.436875) as usize + 1) / 3) % 4
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_inside_the_glass() {
        let out: Vec<_> = THINGS
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let ([x0, x1, ..], [left, right]) = (t.bounds(), walls(t.z));
                (x0 < left * ASPECT || x1 > right * ASPECT)
                    .then(|| format!("{i}: {:.3}..{:.3} of {left:.3}..{right:.3}", x0 / ASPECT, x1 / ASPECT))
            })
            .collect();
        assert!(out.is_empty(), "{out:#?}");
    }
}
