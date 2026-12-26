//! The aquarium's betta: where it swims and which frames of its Blender-rendered clips to show.
//! Worked out on the CPU once a frame; scene.wgsl draws it from `Uniforms::betta`.
//!
//! It keeps to what the agents are doing: while any work it patrols the tank, faster the more
//! work; when all are idle or done it rests by the driftwood; when one
//! needs a hand it comes to the front of the glass and flares. Now and then it goes up for air.

/// The backdrop is 16:9. Positions here are in backdrop units: x 0..ASPECT, y 0..1 (up).
pub const ASPECT: f32 = 16.0 / 9.0;

// Places in the tank picture (uv, y up): the surface at the front glass and where it meets the
// back one, the carpet, a spot by the driftwood where it rests, and open water in front
const SURFACE: f32 = 0.945;
const CEILING: f32 = 0.86;
const FLOOR: f32 = 0.16;
const NOOK: [f32; 2] = [0.66, 0.46];
const FRONT: [f32; 2] = [0.73, 0.57];
/// It swims between the first two; now and then up to the third, slipping behind the driftwood
const SPAN: [f32; 3] = [0.44, 0.84, 0.26];

// From scenes/blender/betta.py: the clips' first layer and length in the atlas, and how far
// right of a frame's centre the body's middle sits, in frame widths (heading right)
const SWIM: (f32, f32) = (0.0, 16.0);
const HOVER: (f32, f32) = (16.0, 16.0);
const TURN: (f32, f32) = (32.0, 24.0);
const FLARE: (f32, f32) = (56.0, 12.0);
const BODY_OFFSET: f32 = 0.1377;

/// A frame's width, in backdrop heights, when the betta is at the front of the tank
const SIZE: f32 = 0.60;
const TURN_SECS: f32 = 1.25;
const FADE_SECS: f32 = 0.22;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Clip {
    Swim,
    Hover,
    Turn,
    Flare,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Patrol,
    Rest,
    Alert,
    Air,
}

/// What the agents are up to, as the betta sees it
#[derive(Clone, Copy, Default)]
pub struct Mood {
    pub working: u32,
    pub blocked: u32,
}

/// One clip's frame to draw: (first layer, second layer, mix between them, mirrored)
#[derive(Clone, Copy)]
struct Frame {
    a: f32,
    b: f32,
    f: f32,
    mirror: bool,
}

pub struct Betta {
    pos: [f32; 2],
    vel: [f32; 2],
    z: f32,
    z_to: f32,
    /// +1 heading right, -1 left
    facing: f32,
    /// 0..1 while turning round
    turn: Option<f32>,
    clip: Clip,
    /// frames into the clip, fractional
    phase: f32,
    /// the clip being faded out, and how much of it is still showing
    prev: Option<(Frame, f32)>,
    mode: Mode,
    target: [f32; 2],
    /// seconds at the current target
    dwell: f32,
    /// seconds to stay put once there (patrol pauses)
    linger: f32,
    air_in: f32,
    /// seconds since it arrived in front of the glass (alert), for turning to show both sides
    shown: f32,
    tilt: f32,
    rng: u32,
}

impl Betta {
    pub fn new(seed: u32) -> Self {
        let mut b = Betta {
            pos: [ASPECT * 0.45, 0.55],
            vel: [0.0; 2],
            z: 0.3,
            z_to: 0.3,
            facing: 1.0,
            turn: None,
            clip: Clip::Hover,
            phase: 0.0,
            prev: None,
            mode: Mode::Patrol,
            target: [ASPECT * 0.5, 0.55],
            dwell: 0.0,
            linger: 0.0,
            air_in: 0.0,
            shown: 0.0,
            tilt: 0.0,
            rng: seed | 1,
        };
        b.air_in = 40.0 + 60.0 * b.rand();
        b
    }

    fn rand(&mut self) -> f32 {
        // xorshift32
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / 16777216.0
    }

    fn size(&self) -> f32 {
        SIZE * (1.0 - 0.30 * self.z)
    }

    /// The part of the backdrop a screen of this aspect shows (cover fit): x0, x1, y0, y1
    pub fn view(aspect: f32) -> [f32; 4] {
        if aspect > ASPECT {
            let h = ASPECT / aspect;
            [0.0, ASPECT, 0.5 - h / 2.0, 0.5 + h / 2.0]
        } else {
            let w = aspect.max(0.1);
            [(ASPECT - w) / 2.0, (ASPECT + w) / 2.0, 0.0, 1.0]
        }
    }

    /// Where it may swim: inside the view, above the substrate and under the surface
    fn bounds(&self, view: [f32; 4]) -> [f32; 4] {
        let s = self.size();
        let x0 = view[0] + 0.45 * s;
        let x1 = (view[1] - 0.45 * s).max(x0);
        let y0 = (FLOOR + 0.30 * s).max(view[2] + 0.36 * s);
        let y1 = (CEILING - 0.26 * s).min(view[3] - 0.28 * s).max(y0);
        [x0, x1, y0, y1]
    }

    fn pick_target(&mut self, view: [f32; 4]) {
        let peek = self.rand() < 0.12;
        let x = ASPECT * if peek { SPAN[2] } else { SPAN[0] + (SPAN[1] - SPAN[0]) * self.rand() };
        let b = self.bounds(view);
        let low = if peek { 0.7 } else { 0.0 };
        let y = b[2] + (b[3] - b[2]) * (low + (0.95 - low) * self.rand());
        self.target = [x.clamp(b[0], b[1]), y];
        self.z_to = 0.7 * self.rand();
        self.dwell = 0.0;
        self.linger = if self.rand() < 0.35 { 1.5 + 3.0 * self.rand() } else { 0.0 };
    }

    pub fn update(&mut self, dt: f32, mood: Mood, aspect: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let view = Self::view(aspect);

        // what to do
        let mode = if mood.blocked > 0 {
            Mode::Alert
        } else if self.mode == Mode::Air || self.air_in <= 0.0 {
            Mode::Air
        } else if mood.working > 0 {
            Mode::Patrol
        } else {
            Mode::Rest
        };
        if mode != self.mode {
            self.mode = mode;
            self.dwell = 0.0;
            self.shown = 0.0;
            if mode == Mode::Patrol {
                self.pick_target(view);
            }
            if mode == Mode::Air {
                let b = self.bounds(view);
                self.target = [
                    (self.pos[0] + 0.1 * self.facing).clamp(b[0], b[1]),
                    (SURFACE - 0.13 * self.size()).min(view[3] - 0.13 * self.size()),
                ];
            }
        }
        self.air_in -= dt;
        let speed = match self.mode {
            Mode::Patrol => 0.08 + 0.025 * mood.working.min(4) as f32,
            Mode::Rest => 0.06,
            Mode::Alert => 0.15,
            Mode::Air => 0.09,
        };
        match self.mode {
            Mode::Rest => {
                self.target = [NOOK[0] * ASPECT, NOOK[1]];
                self.z_to = 0.2;
            }
            Mode::Alert => {
                self.target = [FRONT[0] * ASPECT, FRONT[1]];
                self.z_to = 0.0;
            }
            Mode::Patrol => {
                let d = dist(self.pos, self.target);
                if d < 0.04 {
                    self.dwell += dt;
                }
                if (d < 0.04 && self.dwell >= self.linger) || self.dwell > 12.0 {
                    self.pick_target(view);
                }
            }
            Mode::Air => {
                if dist(self.pos, self.target) < 0.03 {
                    self.dwell += dt;
                    if self.dwell > 1.2 {
                        self.air_in = 50.0 + 70.0 * self.rand();
                        self.mode = Mode::Rest; // re-decided next frame
                    }
                }
            }
        }
        // keep the target inside the view (the screen's aspect may have changed)
        let b = self.bounds(view);
        let top = b[3].max(SURFACE - 0.13 * self.size()).min(view[3]);
        self.target = [self.target[0].clamp(b[0], b[1]), self.target[1].clamp(b[2], top)];

        // turning round to face where it's going
        let to = [self.target[0] - self.pos[0], self.target[1] - self.pos[1]];
        let d = (to[0] * to[0] + to[1] * to[1]).sqrt();
        let arrived = d < 0.04;
        if self.mode == Mode::Alert && arrived {
            self.shown += dt;
        }
        let mut want = if to[0].abs() > 0.03 { to[0].signum() } else { self.facing };
        if self.mode == Mode::Rest && arrived {
            want = 1.0;
        }
        if self.mode == Mode::Alert && arrived {
            // flare to one side for a while, then the other
            want = if (self.shown / 6.0) as i32 % 2 == 0 { 1.0 } else { -1.0 };
        }
        if let Some(p) = self.turn {
            let p = p + dt / TURN_SECS;
            if p >= 1.0 {
                self.turn = None;
                self.facing = -self.facing;
            } else {
                self.turn = Some(p);
            }
        } else if want != self.facing && self.vel[0].abs() < 0.06 {
            self.turn = Some(0.0);
        }

        // swim: steer toward the target, slowing in to it; no swimming backwards
        let mut desired = if d > 1e-4 {
            let k = speed * smoothstep(0.0, 0.12, d) / d;
            [to[0] * k, to[1] * k]
        } else {
            [0.0, 0.0]
        };
        if self.turn.is_some() {
            desired = [desired[0] * 0.1, desired[1] * 0.3];
        } else if desired[0] * self.facing < 0.0 {
            desired[0] = 0.0;
        }
        let a = 1.0 - (-dt * 1.8).exp();
        for ((pos, vel), want) in self.pos.iter_mut().zip(&mut self.vel).zip(desired) {
            *vel += (want - *vel) * a;
            *pos += *vel * dt;
        }
        let b = self.bounds(view);
        self.pos[0] = self.pos[0].clamp(b[0], b[1]);
        self.pos[1] = self.pos[1].clamp(b[2], top);
        self.z += (self.z_to - self.z).clamp(-0.06 * dt, 0.06 * dt);

        // nose up or down with the way it's going, the opposite way on screen when it heads left
        let sp = (self.vel[0] * self.vel[0] + self.vel[1] * self.vel[1]).sqrt();
        let pitch = if self.turn.is_none() && sp > 0.02 {
            (self.vel[1].atan2(self.vel[0].abs() + 0.03) * 0.8).clamp(-0.45, 0.45)
        } else if self.mode == Mode::Air && arrived {
            0.35
        } else {
            0.0
        };
        self.tilt += (pitch * self.facing - self.tilt) * (1.0 - (-dt * 3.0).exp());

        // which clip, and how far into it
        let clip = if self.turn.is_some() {
            Clip::Turn
        } else if sp > 0.035 {
            Clip::Swim
        } else if self.mode == Mode::Alert && arrived {
            Clip::Flare
        } else {
            Clip::Hover
        };
        if clip != self.clip {
            self.prev = Some((self.frame(), 1.0));
            self.clip = clip;
            self.phase = 0.0;
        }
        let rate = match clip {
            // tail beats per second times frames per beat
            Clip::Swim => (1.0 + 14.0 * sp) * SWIM.1,
            Clip::Hover => 0.3 * HOVER.1,
            Clip::Flare => 0.8 * FLARE.1,
            Clip::Turn => 0.0,
        };
        self.phase += rate * dt;
        if let Some((f, w)) = self.prev {
            let w = w - dt / FADE_SECS;
            self.prev = (w > 0.0).then_some((f, w));
        }
    }

    /// The turn's progress 0..1 from heading right to heading left
    fn turn_k(&self) -> f32 {
        let p = self.turn.unwrap_or(0.0);
        if self.facing > 0.0 { p } else { 1.0 - p }
    }

    fn frame(&self) -> Frame {
        let (first, n) = match self.clip {
            Clip::Swim => SWIM,
            Clip::Hover => HOVER,
            Clip::Flare => FLARE,
            Clip::Turn => TURN,
        };
        if self.clip == Clip::Turn {
            let x = self.turn_k() * (n - 1.0);
            let i = x.floor().min(n - 2.0);
            return Frame { a: first + i, b: first + i + 1.0, f: x - i, mirror: false };
        }
        let x = self.phase.rem_euclid(n);
        let i = x.floor();
        Frame { a: first + i, b: first + (i + 1.0) % n, f: x - i, mirror: self.facing < 0.0 }
    }

    /// For the shader: [centre x, centre y, size, tilt], [layer a, layer b, mix, mirror],
    /// the same for the clip fading out, [its weight, depth 0 front..1 back, velocity x, y]
    pub fn params(&self) -> [[f32; 4]; 4] {
        let s = self.size();
        // the frame's centre, from the body's: the body sits right of centre when heading right
        let dir = if self.clip == Clip::Turn {
            let k = self.turn_k();
            (std::f32::consts::PI * smoothstep(0.0, 1.0, k)).cos()
        } else {
            self.facing
        };
        let cx = self.pos[0] - dir * BODY_OFFSET * s;
        let cur = self.frame();
        let (old, w) = self.prev.unwrap_or((cur, 0.0));
        let m = |f: &Frame| if f.mirror { 1.0 } else { 0.0 };
        [
            [cx, self.pos[1], s, self.tilt],
            [cur.a, cur.b, cur.f, m(&cur)],
            [old.a, old.b, old.f, m(&old)],
            [w, self.z, self.vel[0], self.vel[1]],
        ]
    }
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_in_view_and_settles() {
        for aspect in [16.0 / 9.0, 21.0 / 9.0, 9.0 / 16.0, 4.0 / 3.0] {
            let mut b = Betta::new(12345);
            let view = Betta::view(aspect);
            for step in 0..20000 {
                let mood = match step / 5000 {
                    0 => Mood { working: 2, blocked: 0 },
                    1 => Mood { working: 0, blocked: 1 },
                    _ => Mood::default(),
                };
                b.update(1.0 / 30.0, mood, aspect);
                let p = b.params();
                assert!(p.iter().flatten().all(|v| v.is_finite()));
                assert!(b.pos[0] >= view[0] && b.pos[0] <= view[1], "x {} out of {:?}", b.pos[0], view);
                assert!(b.pos[1] >= view[2] && b.pos[1] <= view[3], "y {} out of {:?}", b.pos[1], view);
                assert!((0.0..68.0).contains(&p[1][0]) && (0.0..68.0).contains(&p[1][1]));
            }
        }
    }
}
