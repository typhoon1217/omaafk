//! Bubbles in the aquarium: those that rise from the filter and the betta's mouth, and the raft
//! of foam that is its nest. Each is a small float: it rises, wobbles, and at the surface makes
//! room among its neighbours. A nest left alone lies still; it stirs when the betta touches it or
//! adds to it, and settles again.

/// The most bubbles in a nest
pub const NEST_MAX: usize = 560;

/// How far the raft reaches to each side, and in depth
const REACH: [f32; 2] = [0.135, 0.17];
/// How high it is heaped over the water in its middle
const HEAP: f32 = 0.024;

/// How long the nest takes to come to rest
const SETTLE: f32 = 1.6;

#[derive(Clone, Copy)]
pub struct Bubble {
    pub at: [f32; 2],
    pub z: f32,
    pub r: f32,
    /// belongs to the nest
    pub nest: bool,
    v: [f32; 2],
    age: f32,
    /// seconds it has yet to live; counts down only at the surface
    left: f32,
    phase: f32,
    /// how high over the water it lies, on others
    lift: f32,
}

pub struct Foam {
    pub bubbles: Vec<Bubble>,
    /// where the nest is: x, depth
    home: [f32; 2],
    /// seconds until the nest lies still again
    awake: f32,
    rng: u32,
}

impl Foam {
    pub fn new(home: [f32; 2], line: f32, count: usize, seed: u32) -> Self {
        let mut f = Foam { bubbles: Vec::new(), home, awake: 0.0, rng: seed | 1 };
        for _ in 0..count {
            let x = home[0] + (f.rand() - 0.5) * 2.0 * REACH[0];
            let y = line - 0.01 * f.rand();
            f.add([x, y], home[1], true);
        }
        for _ in 0..200 {
            f.awake = SETTLE;
            f.step(1.0 / 30.0, None, |_| line);
        }
        f.awake = 0.0;
        f
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / 16777216.0
    }

    fn add(&mut self, at: [f32; 2], z: f32, nest: bool) {
        let k = self.rand();
        // many small ones, few big
        let r = if nest { 0.0015 + 0.0034 * k * k * k } else { 0.0008 + 0.0017 * k * k * k };
        let left = if nest { 500.0 + 1500.0 * self.rand() } else { 0.4 + 2.0 * self.rand() };
        let (phase, side) = (self.rand() * std::f32::consts::TAU, self.rand() - 0.5);
        // a raft is round seen from above, with a ragged rim
        let z = if nest {
            let x = ((at[0] - self.home[0]) / REACH[0]).clamp(-0.95, 0.95);
            z + 2.0 * side * REACH[1] * (1.0 - x * x).sqrt()
        } else {
            z
        };
        let off = (at[0] - self.home[0]) / REACH[0];
        let lift = if nest { HEAP * (1.0 - off * off).max(0.0) * self.rand() } else { 0.0 };
        self.bubbles.push(Bubble { at, z, r, nest, v: [side * 0.06, 0.02], age: 0.0, left, phase, lift });
    }

    pub fn nest(&self) -> usize {
        self.bubbles.iter().filter(|b| b.nest).count()
    }

    /// Out of the betta's mouth, up into the nest
    pub fn blow(&mut self, mouth: [f32; 2], z: f32, n: usize) {
        for _ in 0..n {
            if self.nest() < NEST_MAX {
                let at = [mouth[0] + (self.rand() - 0.5) * 0.02, mouth[1] - 0.012 * self.rand()];
                self.add(at, z, true);
                self.awake = SETTLE;
            }
        }
    }

    /// A loose bubble: from the filter, or what escapes the betta after a gulp
    pub fn free(&mut self, at: [f32; 2], z: f32) {
        self.add(at, z, false);
    }

    /// mouth: where the betta's is, if it is near enough in depth to touch the nest
    pub fn step(&mut self, dt: f32, mouth: Option<[f32; 2]>, line: impl Fn(f32) -> f32) {
        let home = self.home[0];
        if let Some(m) = mouth {
            let touch = |b: &Bubble| b.nest && (b.at[0] - m[0]).hypot(b.at[1] - m[1]) < b.r + 0.006;
            if self.bubbles.iter().any(touch) {
                self.awake = SETTLE;
            }
        }
        self.awake = (self.awake - dt).max(0.0);
        // it comes to rest softly
        let loose = (self.awake / (0.6 * SETTLE)).min(1.0);
        for b in &mut self.bubbles {
            if b.nest && loose == 0.0 {
                b.left -= dt;
                continue;
            }
            let (life, dt) = (dt, if b.nest { dt * loose } else { dt });
            b.age += dt;
            let top = line(b.z) + b.lift - b.r * 0.55;
            // up as fast as its size lets it, on a wobbling path
            let rise = 1.7 * b.r.sqrt() * (b.age * 5.0).min(1.0);
            let near = ((top - b.at[1]) / 0.01).clamp(0.0, 1.0);
            let wobble = (b.age * (9.0 + 900.0 * b.r) + b.phase).sin() * 0.035 * near;
            // it is held together only from its rim
            let out = home - b.at[0];
            let pull = if b.nest { out.signum() * (out.abs() - 0.8 * REACH[0]).max(0.0) * 1.5 } else { 0.0 };
            let k = 1.0 - (-dt * 7.0).exp();
            b.v[0] += (wobble + pull - b.v[0]) * k;
            b.v[1] += (rise * near.max(0.12) - b.v[1]) * k;
            b.at[0] += b.v[0] * dt;
            b.at[1] = (b.at[1] + b.v[1] * dt).min(top);
            if near < 1.0 {
                b.left -= life;
            }
        }
        // they make room for each other, though being round and in depth they overlap a little
        for _ in 0..if loose > 0.0 { 3 } else { 0 } {
            // only those next to each other from left to right can touch
            let mut row: Vec<usize> = (0..self.bubbles.len()).filter(|&i| self.bubbles[i].nest).collect();
            row.sort_by(|&i, &j| self.bubbles[i].at[0].total_cmp(&self.bubbles[j].at[0]));
            for n in 0..row.len() {
                for &j in &row[n + 1..] {
                    let i = row[n];
                    let (a, b) = (self.bubbles[i], self.bubbles[j]);
                    if b.at[0] - a.at[0] > 0.012 {
                        break;
                    }
                    let d = [a.at[0] - b.at[0], a.at[1] - b.at[1]];
                    let want = 0.60 * (a.r + b.r);
                    let far = d[0].hypot(d[1]).hypot((a.z - b.z) * 0.3).max(1e-5);
                    if far < want {
                        let push = 0.4 * loose * (want - far) / far;
                        self.bubbles[i].at = [a.at[0] + d[0] * push, a.at[1] + d[1] * push];
                        self.bubbles[j].at = [b.at[0] - d[0] * push, b.at[1] - d[1] * push];
                    }
                }
            }
        }
        for b in &mut self.bubbles {
            b.at[1] = b.at[1].min(line(b.z) + b.lift - b.r * 0.55);
        }
        self.bubbles.retain(|b| b.left > 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nest_floats_and_holds_together() {
        let mut f = Foam::new([0.9, 0.3], 0.87, 30, 7);
        f.blow([0.9, 0.84], 0.3, 6);
        f.free([0.5, 0.3], 0.6);
        for _ in 0..600 {
            f.step(1.0 / 30.0, None, |_| 0.87);
        }
        let at = |f: &Foam| f.bubbles.iter().map(|b| b.at).collect::<Vec<_>>();
        let still = at(&f);
        f.step(1.0 / 30.0, None, |_| 0.87);
        assert_eq!(still, at(&f), "it never lies still");
        let m = still[0];
        f.step(1.0 / 30.0, Some(m), |_| 0.87);
        assert!(f.awake > 1.0, "it does not feel the betta");
        assert!(f.nest() > 25 && f.bubbles.len() == f.nest(), "{} {}", f.nest(), f.bubbles.len());
        assert!(f.bubbles.iter().all(|b| b.at[1] < 0.87 + HEAP && b.at[1] > 0.78 && (b.at[0] - 0.9).abs() < 0.2));
    }
}
