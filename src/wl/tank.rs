//! What stands in the aquarium and how far back: every leaf, stalk and stone on its own, at its
//! own depth. The betta (betta.rs) steers by this table, and gpu.rs draws it, back to front,
//! with the betta and the bubbles in their places between.
//!
//! x runs 0..ASPECT and y 0..1 (up) over the backdrop; depth z is 0 at the front glass and 1 at
//! the back one.

use super::betta::{ASPECT, Betta};
use super::pieces::{self as p, Piece};

/// The tank's depth, in backdrop heights at the front glass
pub const DEPTH: f32 = 0.58;

/// How much smaller things are, this far back
pub fn scale(z: f32) -> f32 {
    1.0 / (1.0 + 0.30 * z)
}

/// Where the sand is
pub fn ground(z: f32) -> f32 {
    // steeper near the front, as a floor seen from just above it is
    0.042 + 0.145 * (1.0 - scale(z)) / (1.0 - scale(1.0))
}

/// Where the water ends
pub fn surface(z: f32) -> f32 {
    0.830 - 0.055 * (1.0 - scale(z)) / (1.0 - scale(1.0))
}

/// Where the side glasses are at this depth, 0..1 across the backdrop
pub fn walls(z: f32) -> [f32; 2] {
    let k = (1.0 - scale(z)) / (1.0 - scale(1.0));
    [0.012 + 0.052 * k, 0.989 - 0.050 * k]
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
    /// Whether it stands on the ground; if not, `up` is where on the backdrop it starts
    pub foot: bool,
}

const fn thing(piece: Piece, x: f32, z: f32, h: f32, lean: f32, sway: f32) -> Thing {
    Thing { piece, x, z, h, up: -0.012, lean, flip: false, wide: 1.0, sway, foot: true }
}

const fn stalk(piece: Piece, x: f32, z: f32, h: f32, lean: f32, wide: f32) -> Thing {
    Thing { up: -0.03, wide, ..thing(piece, x, z, h, lean, 0.0) }
}

/// Leaves on a stalk of bamboo, from this far up the backdrop
const fn shoot(piece: Piece, x: f32, z: f32, y: f32, h: f32) -> Thing {
    Thing { up: y, foot: false, ..thing(piece, x, z, h, 0.0, 0.35) }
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
pub const TURF: f32 = 0.079;

/// Everything in the tank, its roots under the sand. The middle is left open, for the betta to come and go
pub const THINGS: [Thing; 94] = [
    // bushy stems along the back
    thing(p::LIMNOPHILA, 0.238, 0.80, 0.500, 0.02, 0.8),
    flipped(thing(p::ROTALA, 0.272, 0.74, 0.360, -0.05, 0.8)),
    thing(p::HYGROPHILA, 0.420, 0.76, 0.420, 0.03, 0.8),
    thing(p::ROTALA, 0.466, 0.82, 0.330, 0.02, 0.8),
    flipped(thing(p::ROTALA, 0.640, 0.80, 0.420, 0.03, 0.8)),
    thing(p::LUDWIGIA, 0.672, 0.74, 0.500, -0.02, 0.8),
    flipped(thing(p::HYGROPHILA, 0.768, 0.78, 0.560, 0.03, 0.8)),
    flipped(thing(p::LUDWIGIA, 0.800, 0.66, 0.300, 0.03, 0.8)),
    // lucky bamboo all over the tank, some of it cut short; and the shoots at its joints
    stalk(p::BAMBOO_2, 0.128, 0.66, 1.125, -0.02, 0.52),
    shoot(p::SHOOT_2, 0.145, 0.668, 0.860, 0.200),
    shoot(p::SHOOT_1, 0.110, 0.668, 0.885, 0.170),
    stalk(p::BAMBOO_4, 0.268, 0.78, 1.139, 0.015, 0.52),
    shoot(p::SHOOT_1, 0.264, 0.788, 0.850, 0.200),
    shoot(p::SHOOT_4, 0.302, 0.788, 0.890, 0.180),
    stalk(p::BAMBOO_3, 0.408, 0.7, 0.936, -0.03, 0.5),
    shoot(p::SHOOT_3, 0.405, 0.692, 0.885, 0.180),
    stalk(p::BAMBOO_2, 0.590, 0.8, 1.142, 0.02, 0.52),
    shoot(p::SHOOT_4, 0.628, 0.808, 0.850, 0.200),
    stalk(p::BAMBOO_4, 0.662, 0.7, 1.130, -0.015, 0.5),
    shoot(p::SHOOT_2, 0.680, 0.708, 0.870, 0.190),
    shoot(p::SHOOT_1, 0.646, 0.708, 0.845, 0.170),
    stalk(p::BAMBOO_3, 0.838, 0.76, 1.137, 0.025, 0.52),
    shoot(p::SHOOT_1, 0.838, 0.768, 0.855, 0.190),
    stalk(p::BAMBOO_3, 0.330, 0.48, 1.104, 0.03, 0.55),
    shoot(p::SHOOT_2, 0.369, 0.488, 0.865, 0.200),
    flipped(shoot(p::SHOOT_4, 0.326, 0.488, 0.850, 0.180)),
    stalk(p::BAMBOO_2, 0.466, 0.56, 0.915, 0.02, 0.52),
    shoot(p::SHOOT_3, 0.485, 0.552, 0.875, 0.190),
    stalk(p::BAMBOO_4, 0.552, 0.44, 1.099, -0.025, 0.55),
    shoot(p::SHOOT_1, 0.530, 0.448, 0.860, 0.200),
    shoot(p::SHOOT_2, 0.565, 0.448, 0.890, 0.180),
    stalk(p::BAMBOO_2, 0.948, 0.42, 0.928, -0.01, 0.5),
    shoot(p::SHOOT_1, 0.933, 0.428, 0.870, 0.170),
    stalk(p::BAMBOO_4, 0.226, 0.17, 0.905, -0.025, 0.6),
    shoot(p::SHOOT_3, 0.225, 0.162, 0.890, 0.190),
    stalk(p::BAMBOO_2, 0.384, 0.13, 1.063, 0.022, 0.62),
    shoot(p::SHOOT_4, 0.431, 0.138, 0.850, 0.210),
    shoot(p::SHOOT_1, 0.383, 0.138, 0.880, 0.190),
    stalk(p::BAMBOO_3, 0.622, 0.12, 0.917, 0.015, 0.6),
    flipped(shoot(p::SHOOT_3, 0.635, 0.112, 0.905, 0.180)),
    stalk(p::BAMBOO_3, 0.842, 0.15, 1.066, -0.03, 0.62),
    shoot(p::SHOOT_1, 0.816, 0.158, 0.860, 0.210),
    shoot(p::SHOOT_4, 0.863, 0.158, 0.880, 0.200),
    // sword plants, leaf by leaf: a big one, one by the lantern, and one in the corner
    thing(p::LEAF_5, 0.176, 0.56, 0.570, 0.02, 0.9),
    thing(p::LEAF_3, 0.183, 0.53, 0.540, 0.10, 0.9),
    thing(p::LEAF_7, 0.170, 0.50, 0.515, -0.08, 0.9),
    thing(p::LEAF_4, 0.189, 0.47, 0.455, 0.30, 0.9),
    thing(p::LEAF_2, 0.170, 0.45, 0.440, -0.26, 0.9),
    thing(p::LEAF_8, 0.183, 0.43, 0.425, 0.12, 0.9),
    thing(p::LEAF_6, 0.168, 0.40, 0.380, -0.42, 0.9),
    flipped(thing(p::LEAF_1, 0.195, 0.37, 0.350, 0.44, 0.9)),
    flipped(thing(p::LEAF_8, 0.181, 0.34, 0.290, -0.10, 0.9)),
    thing(p::LEAF_1, 0.800, 0.34, 0.300, -0.10, 0.9),
    thing(p::LEAF_3, 0.805, 0.31, 0.310, 0.12, 0.9),
    thing(p::LEAF_8, 0.798, 0.28, 0.260, 0.02, 0.9),
    thing(p::LEAF_4, 0.802, 0.25, 0.235, 0.36, 0.9),
    thing(p::LEAF_2, 0.067, 0.21, 0.340, -0.04, 0.9),
    flipped(thing(p::LEAF_7, 0.076, 0.18, 0.390, 0.08, 0.9)),
    thing(p::LEAF_4, 0.082, 0.14, 0.290, 0.26, 0.9),
    // the lantern
    Thing {
        piece: p::LANTERN,
        x: 0.710,
        z: 0.46,
        h: 0.680,
        up: -0.035,
        lean: 0.0,
        flip: false,
        wide: 1.0,
        sway: 0.0,
        foot: true,
    },
    // low bushes in the lawn, from the back glass to the front one
    flipped(bush(p::MOSS, 0.480, 0.66, 0.137)),
    bush(p::CRYPT, 0.262, 0.45, 0.200),
    bush(p::STAUROGYNE, 0.340, 0.30, 0.180),
    bush(p::ANUBIAS, 0.628, 0.27, 0.190),
    bush(p::MOSS, 0.752, 0.30, 0.150),
    flipped(bush(p::CRYPT, 0.880, 0.32, 0.200)),
    bush(p::STAUROGYNE, 0.916, 0.16, 0.200),
    bush(p::CRYPT, 0.122, 0.20, 0.170),
    flipped(bush(p::ANUBIAS, 0.250, 0.10, 0.140)),
    flipped(bush(p::CRYPT, 0.690, 0.10, 0.130)),
    flipped(bush(p::STAUROGYNE, 0.392, 0.08, 0.110)),
    bush(p::MOSS, 0.835, 0.07, 0.100),
    bush(p::MOSS, 0.165, 0.06, 0.095),
    // the lawn
    flipped(turf(p::TURF_4, 0.212, 0.15)),
    turf(p::TURF_4, 0.511, 0.163),
    flipped(turf(p::TURF_4, 0.789, 0.176)),
    turf(p::TURF_1, 0.234, 0.27),
    flipped(turf(p::TURF_1, 0.491, 0.283)),
    turf(p::TURF_1, 0.768, 0.296),
    flipped(turf(p::TURF_2, 0.227, 0.4)),
    turf(p::TURF_2, 0.511, 0.413),
    flipped(turf(p::TURF_2, 0.774, 0.426)),
    turf(p::TURF_3, 0.260, 0.54),
    flipped(turf(p::TURF_3, 0.491, 0.553)),
    turf(p::TURF_3, 0.742, 0.566),
    flipped(turf(p::TURF_4, 0.219, 0.69)),
    turf(p::TURF_4, 0.511, 0.703),
    flipped(turf(p::TURF_4, 0.783, 0.716)),
    turf(p::TURF_1, 0.238, 0.84),
    flipped(turf(p::TURF_1, 0.491, 0.853)),
    turf(p::TURF_1, 0.765, 0.866),
    // leaves of Indian almond, fallen on it
    gear(p::FALLEN_1, 0.437, 0.255, 0.052, 0.004),
    flipped(gear(p::FALLEN_2, 0.337, 0.16, 0.047, -0.002)),
    flipped(gear(p::FALLEN_1, 0.523, 0.525, 0.049, 0.006)),
];

/// Where the filter in the backdrop lets its air out: x, y, depth
pub const OUTLET: [f32; 3] = [0.1091 * ASPECT, 0.412, 0.93];

impl Thing {
    /// Foot x, foot y, width, height on the backdrop
    pub fn rect(&self) -> [f32; 4] {
        let s = scale(self.z);
        let y = if self.foot { ground(self.z) + self.up * s } else { self.up };
        [self.x * ASPECT, y, self.h * self.piece.aspect * self.wide * s, self.h * s]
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
        if t.h > TURF && t.foot {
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
    if over - 0.56 * size < surface(0.0) {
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
