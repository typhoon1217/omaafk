//! Bubbles in the aquarium: those that rise from the plants and the betta's mouth, and the raft
//! of foam that is its nest. Each is a small float: it rises, wobbles, and at the surface jostles
//! its neighbours for room until it bursts.

/// The most bubbles in a nest
pub const NEST_MAX: usize = 130;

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
}

pub struct Foam {
    pub bubbles: Vec<Bubble>,
    /// where the nest is: x, depth
    home: [f32; 2],
    rng: u32,
}

impl Foam {
    pub fn new(home: [f32; 2], line: f32, count: usize, seed: u32) -> Self {
        let mut f = Foam { bubbles: Vec::new(), home, rng: seed | 1 };
        for _ in 0..count {
            let x = home[0] + (f.rand() - 0.5) * 0.12;
            let y = line - 0.02 * f.rand();
            f.add([x, y], home[1], true);
        }
        for _ in 0..200 {
            f.step(1.0 / 30.0, |_| line);
        }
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
        let r = if nest { 0.0038 + 0.0092 * k * k } else { 0.0014 + 0.0032 * k * k };
        let left = if nest { 120.0 + 400.0 * self.rand() } else { 0.4 + 2.0 * self.rand() };
        let (phase, side) = (self.rand() * std::f32::consts::TAU, self.rand() - 0.5);
        let z = z + if nest { side * 0.03 } else { 0.0 };
        self.bubbles.push(Bubble { at, z, r, nest, v: [side * 0.06, 0.02], age: 0.0, left, phase });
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
            }
        }
    }

    /// A loose bubble: from a leaf, or what escapes the betta after a gulp
    pub fn free(&mut self, at: [f32; 2], z: f32) {
        self.add(at, z, false);
    }

    pub fn step(&mut self, dt: f32, line: impl Fn(f32) -> f32) {
        let home = self.home[0];
        for b in &mut self.bubbles {
            b.age += dt;
            let top = line(b.z) - b.r * 0.55;
            // up as fast as its size lets it, on a wobbling path
            let rise = 1.7 * b.r.sqrt() * (b.age * 5.0).min(1.0);
            let near = ((top - b.at[1]) / 0.01).clamp(0.0, 1.0);
            let wobble = (b.age * (9.0 + 900.0 * b.r) + b.phase).sin() * 0.035 * near;
            let pull = if b.nest { (home - b.at[0]) * 0.55 } else { 0.0 };
            let k = 1.0 - (-dt * 7.0).exp();
            b.v[0] += (wobble + pull - b.v[0]) * k;
            b.v[1] += (rise * near.max(0.12) - b.v[1]) * k;
            b.at[0] += b.v[0] * dt;
            b.at[1] = (b.at[1] + b.v[1] * dt).min(top);
            if near < 1.0 {
                b.left -= dt;
            }
        }
        // they make room for each other, though being round and in depth they overlap a little
        for _ in 0..3 {
            for i in 0..self.bubbles.len() {
                for j in 0..i {
                    let (a, b) = (self.bubbles[i], self.bubbles[j]);
                    if !(a.nest && b.nest) {
                        continue;
                    }
                    let d = [a.at[0] - b.at[0], a.at[1] - b.at[1]];
                    let want = 0.60 * (a.r + b.r);
                    let far = d[0].hypot(d[1]).max(1e-5);
                    if far < want {
                        let push = 0.4 * (want - far) / far;
                        self.bubbles[i].at = [a.at[0] + d[0] * push, a.at[1] + d[1] * push];
                        self.bubbles[j].at = [b.at[0] - d[0] * push, b.at[1] - d[1] * push];
                    }
                }
            }
        }
        for b in &mut self.bubbles {
            b.at[1] = b.at[1].min(line(b.z) - b.r * 0.55);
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
            f.step(1.0 / 30.0, |_| 0.87);
        }
        assert!(f.nest() > 25 && f.bubbles.len() == f.nest(), "{} {}", f.nest(), f.bubbles.len());
        assert!(f.bubbles.iter().all(|b| b.at[1] < 0.87 && b.at[1] > 0.78 && (b.at[0] - 0.9).abs() < 0.2));
    }
}
