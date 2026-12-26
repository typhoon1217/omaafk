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
    Thing { up: -0.05 * h, ..thing(piece, x, z, h, 0.0, 0.35) }
}

/// What does not move
const fn gear(piece: Piece, x: f32, z: f32, h: f32, up: f32) -> Thing {
    Thing { up, ..thing(piece, x, z, h, 0.0, 0.0) }
}

const fn flipped(t: Thing) -> Thing {
    Thing { flip: true, ..t }
}

/// A strip of the lawn. It is low: the betta swims over it
const fn turf(piece: Piece, x: f32, z: f32) -> Thing {
    Thing { up: -0.018, ..thing(piece, x, z, TURF, 0.0, 0.0) }
}
/// How high the lawn stands
pub const TURF: f32 = 0.080;

/// Everything in the tank, its roots under the sand. The middle is left open, for the betta to come and go
pub const THINGS: [Thing; 58] = [
    // bushy stems along the back
    thing(p::LIMNOPHILA, 0.300, 0.93, 0.74, 0.02, 0.8),
    thing(p::HYGROPHILA, 0.365, 0.89, 0.72, -0.03, 0.8),
    thing(p::ROTALA, 0.415, 0.94, 0.62, 0.02, 0.8),
    flipped(thing(p::ROTALA, 0.335, 0.81, 0.50, -0.05, 0.8)),
    flipped(thing(p::LIMNOPHILA, 0.465, 0.955, 0.40, 0.03, 0.8)),
    flipped(thing(p::ROTALA, 0.655, 0.95, 0.60, 0.03, 0.8)),
    thing(p::LUDWIGIA, 0.690, 0.90, 0.72, -0.02, 0.8),
    flipped(thing(p::HYGROPHILA, 0.762, 0.93, 0.80, 0.03, 0.8)),
    flipped(thing(p::LUDWIGIA, 0.790, 0.86, 0.42, 0.03, 0.8)),
    // bamboo, from the ground up through the surface
    stalk(p::BAMBOO_2, 0.385, 0.85, 1.55, -0.012),
    stalk(p::BAMBOO_3, 0.572, 0.66, 1.42, 0.012),
    stalk(p::BAMBOO_4, 0.612, 0.77, 1.48, -0.02),
    // sword plants, leaf by leaf: a big one, one by the lantern, and one in the corner
    thing(p::LEAF_5, 0.278, 0.72, 0.74, 0.02, 0.9),
    thing(p::LEAF_3, 0.284, 0.68, 0.70, 0.10, 0.9),
    thing(p::LEAF_7, 0.270, 0.65, 0.66, -0.08, 0.9),
    thing(p::LEAF_4, 0.287, 0.61, 0.58, 0.30, 0.9),
    thing(p::LEAF_2, 0.268, 0.58, 0.56, -0.26, 0.9),
    thing(p::LEAF_8, 0.280, 0.56, 0.54, 0.12, 0.9),
    thing(p::LEAF_6, 0.264, 0.52, 0.48, -0.42, 0.9),
    flipped(thing(p::LEAF_1, 0.288, 0.49, 0.44, 0.44, 0.9)),
    flipped(thing(p::LEAF_8, 0.274, 0.46, 0.36, -0.10, 0.9)),
    thing(p::LEAF_1, 0.822, 0.60, 0.40, -0.10, 0.9),
    thing(p::LEAF_3, 0.828, 0.57, 0.40, 0.12, 0.9),
    thing(p::LEAF_8, 0.825, 0.50, 0.33, 0.02, 0.9),
    thing(p::LEAF_4, 0.830, 0.47, 0.30, 0.36, 0.9),
    thing(p::LEAF_2, 0.105, 0.21, 0.40, -0.04, 0.9),
    flipped(thing(p::LEAF_7, 0.112, 0.18, 0.46, 0.08, 0.9)),
    thing(p::LEAF_4, 0.116, 0.14, 0.34, 0.26, 0.9),
    // the lantern
    Thing { piece: p::LANTERN, x: 0.725, z: 0.51, h: 0.84, up: -0.035, lean: 0.0, flip: false, wide: 1.0, sway: 0.0 },
    // low bushes in the lawn
    bush(p::CRYPT, 0.345, 0.60, 0.25),
    bush(p::STAUROGYNE, 0.415, 0.62, 0.24),
    bush(p::ANUBIAS, 0.655, 0.43, 0.23),
    bush(p::MOSS, 0.790, 0.42, 0.20),
    flipped(bush(p::CRYPT, 0.875, 0.30, 0.22)),
    bush(p::STAUROGYNE, 0.930, 0.23, 0.24),
    bush(p::CRYPT, 0.158, 0.25, 0.20),
    flipped(bush(p::MOSS, 0.525, 0.72, 0.17)),
    // the lawn
    flipped(turf(p::TURF_4, 0.225, 0.150)),
    turf(p::TURF_4, 0.530, 0.163),
    flipped(turf(p::TURF_4, 0.835, 0.176)),
    turf(p::TURF_1, 0.240, 0.270),
    flipped(turf(p::TURF_1, 0.500, 0.283)),
    turf(p::TURF_1, 0.800, 0.296),
    flipped(turf(p::TURF_2, 0.250, 0.400)),
    turf(p::TURF_2, 0.550, 0.413),
    flipped(turf(p::TURF_2, 0.810, 0.426)),
    turf(p::TURF_3, 0.280, 0.540),
    flipped(turf(p::TURF_3, 0.530, 0.553)),
    turf(p::TURF_3, 0.790, 0.566),
    flipped(turf(p::TURF_4, 0.300, 0.690)),
    turf(p::TURF_4, 0.510, 0.703),
    flipped(turf(p::TURF_4, 0.770, 0.716)),
    turf(p::TURF_1, 0.325, 0.840),
    flipped(turf(p::TURF_1, 0.550, 0.853)),
    turf(p::TURF_1, 0.775, 0.866),
    // leaves of Indian almond, fallen on it
    gear(p::FALLEN_1, 0.480, 0.255, 0.058, 0.004),
    flipped(gear(p::FALLEN_2, 0.385, 0.160, 0.052, -0.002)),
    flipped(gear(p::FALLEN_1, 0.560, 0.525, 0.058, 0.006)),
];

/// Where the filter in the backdrop lets its air out: x, y, depth
pub const OUTLET: [f32; 3] = [0.1937 * ASPECT, 0.424, 0.93];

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
            extra: [
                t.lean,
                surface(t.z),
                if t.h == TURF { 1.75 } else { 1.10 } - 0.24 * t.z - 0.13 * ((i * 7) % 5) as f32 / 4.0,
                ground(t.z),
            ],
        });
        if t.h > TURF {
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
