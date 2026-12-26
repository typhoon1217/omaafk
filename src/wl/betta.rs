//! The aquarium's betta: how it swims and what its body does, worked out on the CPU a little at
//! a time. fish.wgsl bends the mesh to `pose()`; scene.wgsl sets it in the tank by `params()`.
//!
//! It is in no hurry, as they are: it drifts along with an easy beat, hangs still, looks round,
//! turns in its own time and drifts on. Once in a while it shoots off like an arrow, or spreads
//! everything it has and flares at its reflection. The spine follows where the head has been, the
//! long fins trail and swing after it, and eyes, gills and mouth never quite rest. It swims in
//! depth as much as across and at every slant between, by choice in among the plants. Every leaf
//! and stone has its own depth (tank.rs), and while the betta is seen across one it keeps to the
//! side of it that it is on, so
//! nothing ever jumps from behind to in front. The breast fins work
//! only when there is something for them to do: to brake, to turn, to hold it in place; they lie
//! along its sides when the tail drives it, and are still when it rests.
//!
//! What it does follows the ethograms of Clark-Shen et al. 2024 (PMC11704571) and Oldfield &
//! Murphy 2024 (PMC10936361): it swims by varied routes, hovers, rests with its body against
//! something and its fins still, gulps air at the surface, nips at the ground, and builds a
//! nest: it takes air at the surface, blows it out as bubbles beside something that breaks the
//! surface, and hangs underneath to mend it.
//!
//! It keeps to what the agents are doing: while any work it patrols the tank, busier the more
//! work; when all are idle or done it mostly rests against a leaf; when one needs a hand it
//! comes to the front of the glass and flares.

use super::foam::Foam;
use super::tank::{DEPTH, OUTLET, THINGS, TURF, Thing, ground, scale, surface, walls};
use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

/// The backdrop is 16:9. Positions here are in backdrop units: x 0..ASPECT, y 0..1 (up).
pub const ASPECT: f32 = 16.0 / 9.0;

// Places in the tank (x 0..1 across, y up, depth): the leaves it rests against, open water in
// front, and its nest, by a stalk that breaks the surface
const LEAVES: [[f32; 3]; 4] = [[0.319, 0.369, 0.40], [0.596, 0.332, 0.44], [0.269, 0.486, 0.38], [0.457, 0.269, 0.30]];
const FRONT: [f32; 3] = [0.495, 0.430, 0.040];
const NEST: [f32; 2] = [0.479, 0.420];
/// The eye looks straight at this point: what goes away shrinks toward it
const EYE: [f32; 2] = [0.495 * ASPECT, 0.628];
/// How far round it stands, to the viewer, when it is busy at the surface
const SLANT: f32 = 0.50;
/// How far it tips up to reach the surface with its mouth
const REACH_UP: f32 = 0.55;

/// One body unit, in backdrop heights, when the betta is at the front of the tank. The fish is
/// 0.55 of it from snout to tail root, and 0.94 with its fins.
const SIZE: f32 = 0.24;
/// Snout to tail root, in body units
const LENGTH: f32 = 0.554;
const NODES: usize = 24;
/// Spine nodes: the first ahead of the snout, then this far apart (1 = snout to tail root)
const NODE_FROM: f32 = -0.12;
const NODE_STEP: f32 = 0.08;
/// Seconds for a turn of the head to reach the tail root
const FOLLOW: f32 = 0.80;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Patrol,
    Rest,
    Alert,
    /// up for a gulp of air
    Air,
    /// blowing bubbles
    Nest,
    /// nipping at the sand
    Forage,
}

/// What the agents are up to, as the betta sees it
#[derive(Clone, Copy, Default)]
pub struct Mood {
    pub working: u32,
    pub blocked: u32,
}

/// The mesh's pose for fish.wgsl, field for field
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Pose {
    pub spine: [[f32; 4]; NODES],
    pub rise: [[f32; 4]; NODES],
    pub fins: [[f32; 4]; 2],
    pub eyes: [f32; 4],
    pub life: [f32; 4],
    pub wave: [f32; 4],
    pub body: [f32; 4],
}

/// A value on a spring: it lags, overshoots and settles
#[derive(Clone, Copy, Default)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    fn step(&mut self, to: f32, stiff: f32, damp: f32, dt: f32) {
        self.v += ((to - self.x) * stiff * stiff - 2.0 * damp * stiff * self.v) * dt;
        self.x += self.v * dt;
    }
}

#[derive(Clone, Copy, Default)]
struct Eye {
    at: [f32; 2],
    to: [f32; 2],
}

pub struct Betta {
    clock: f32,
    pos: [f32; 2],
    /// velocity on screen, for the plants' wash
    vel: [f32; 2],
    /// 0 at the front glass .. 1 at the back
    z: f32,
    /// speed ahead, and the drift the breast fins give, up and down
    speed: f32,
    lift: f32,
    /// heading: 0 right, PI left, between them toward the viewer
    yaw: Spring,
    /// how it was a moment ago: when, and its heading, pitch, curl and lean
    past: VecDeque<(f32, [f32; 4])>,
    /// how far the body curls round into a turn, over what following the head gives it
    curl: Spring,
    /// and leans over into it
    lean: Spring,
    pitch: Spring,
    /// facing right?
    right: bool,
    mode: Mode,
    target: [f32; 3],
    /// where it goes from there: in among the plants, by way of open water at the same depth
    then: Option<[f32; 3]>,
    /// seconds since it set out for it
    since: f32,
    /// a bout of kicks (true) or a stop, and how long it still lasts
    going: bool,
    bout: f32,
    /// how hard this bout is swum
    push: f32,
    /// a glance: off its heading, and up or down
    look: [f32; 2],
    dwell: f32,
    air_in: f32,
    nest_in: f32,
    forage_in: f32,
    /// with nothing to do: whether it is resting or having a swim, and for how long yet
    lazy: (bool, f32),
    leaf: [f32; 3],
    /// seconds to its next dart, and what is left of one
    dart_in: f32,
    dart: f32,
    /// seconds to the next time it flares for the sake of it; below 0, how long it has been at it
    proud_in: f32,
    /// how long it stays where it has got to
    linger: f32,
    /// at the nest: trips yet to make; whether it carries air; seconds at this
    trips: u32,
    carries: bool,
    at_it: f32,
    /// its nest, and every other bubble; seconds to the next one out of the filter
    pub foam: Foam,
    air: f32,
    /// for each thing in the tank it is seen across: whether it is behind it
    side: [Option<bool>; THINGS.len()],
    shown: f32,
    // body
    tail: f32,
    reach: f32,
    drift: f32,
    /// How far the fins are closed: 0 spread .. 1 trailing
    fold: Spring,
    /// Seconds to the next time it shows its fins, then (below 0) how long it has been at it
    show_in: f32,
    swing: Spring,
    flare: f32,
    stir: f32,
    /// where it was last headed
    course: f32,
    /// breast fins, left and right: stroke phase; and their common set
    stroke: [f32; 2],
    /// and how hard each works, 0 lying along its side .. 1
    oar: [f32; 2],
    breath: f32,
    gulp: f32,
    eyes: [Eye; 2],
    look_in: f32,
    rng: u32,
}

impl Betta {
    pub fn new(seed: u32) -> Self {
        let mut b = Betta {
            clock: 0.0,
            pos: [ASPECT * 0.52, 0.54],
            vel: [0.0; 2],
            z: 0.3,
            speed: 0.0,
            lift: 0.0,
            yaw: Spring::default(),
            past: VecDeque::new(),
            curl: Spring::default(),
            lean: Spring::default(),
            pitch: Spring::default(),
            right: true,
            mode: Mode::Patrol,
            target: [ASPECT * 0.6, 0.55, 0.3],
            then: None,
            since: 0.0,
            going: false,
            bout: 0.6,
            push: 1.0,
            look: [0.0; 2],
            dwell: 0.0,
            air_in: 0.0,
            nest_in: 0.0,
            forage_in: 0.0,
            lazy: (false, 30.0),
            leaf: LEAVES[0],
            dart_in: 0.0,
            dart: 0.0,
            proud_in: 0.0,
            linger: 2.0,
            trips: 0,
            carries: false,
            at_it: 0.0,
            foam: Foam::new([NEST[0] * ASPECT, NEST[1]], surface(NEST[1]), 420, seed),
            air: 1.0,
            side: [None; THINGS.len()],
            shown: 0.0,
            tail: 0.0,
            reach: 0.0,
            drift: 0.0,
            fold: Spring { x: 0.7, v: 0.0 },
            show_in: 30.0,
            swing: Spring::default(),
            flare: 0.0,
            stir: 0.0,
            course: 0.0,
            stroke: [0.0, 1.3],
            oar: [0.2; 2],
            breath: 0.0,
            gulp: 0.0,
            eyes: [Eye::default(); 2],
            look_in: 0.5,
            rng: seed | 1,
        };
        // the rare things stay rare: minutes apart, some tens of them
        b.air_in = b.between(90.0, 240.0);
        b.nest_in = b.between(400.0, 1200.0);
        b.forage_in = b.between(120.0, 300.0);
        b.dart_in = b.between(40.0, 120.0);
        b.proud_in = b.between(240.0, 700.0);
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

    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.rand()
    }

    fn size(&self) -> f32 {
        SIZE * scale(self.z)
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

    /// Where it may swim at this depth: inside the view and the glass, over the sand and under
    /// the surface
    fn bounds(&self, view: [f32; 4], z: f32) -> [f32; 4] {
        let s = SIZE * scale(z);
        let x0 = (view[0] + 0.30 * s).max(walls(z)[0] * ASPECT + 0.40 * s);
        let x1 = (view[1] - 0.30 * s).min(walls(z)[1] * ASPECT - 0.40 * s).max(x0);
        // clear over the lawn and what lies on it, so that it is never behind any of that; only to
        // nip at the ground can it come lower, right at the front
        let low = 0.24 * s + (0.08 * s + TURF * scale(z)) * smoothstep(0.06, 0.13, z);
        let y0 = (ground(z) + low).max(view[2] + 0.28 * s);
        let y1 = (surface(z) - 0.24 * s).min(view[3] - 0.28 * s).max(y0);
        [x0, x1, y0, y1]
    }

    fn pick_target(&mut self, view: [f32; 4]) {
        // of a few places it takes the one that asks for the least turning: it goes on more often
        // than back
        let mut best = f32::MAX;
        for _ in 0..5 {
            let mut detour = 0.0;
            let to = if self.rand() < 0.80 {
                // in among the plants: beside one, just behind it or just before it
                let tall = |t: &&Thing| t.h > 0.15;
                let k = self.rand() * THINGS.iter().filter(tall).count() as f32;
                let t = THINGS.iter().filter(tall).nth(k as usize).unwrap_or(&THINGS[0]);
                let behind = self.rand() < 0.75;
                let z = (t.z + if behind { 0.03 } else { -0.03 }).clamp(0.02, 0.90);
                // what it would have to go round first
                detour = if (self.z > t.z) == behind { 0.0 } else { 0.7 };
                if t.sway == 0.0 {
                    detour += 0.4;
                }
                let [x0, x1, y0, y1] = t.bounds();
                [self.between(x0, x1), y0 + (y1 - y0) * self.between(0.15, 0.80), z]
            } else {
                // or anywhere, now and then right up at the glass
                let z = if self.rand() < 0.2 { 0.02 } else { self.between(0.05, 0.90) };
                let b = self.bounds(view, z);
                [self.between(b[0], b[1]), self.between(b[2], b[3]), z]
            };
            let b = self.bounds(view, to[2]);
            let to = [to[0].clamp(b[0], b[1]), to[1].clamp(b[2], b[3]), to[2]];
            let (dx, dz) = ((to[0] - self.pos[0]) / scale(to[2]), (to[2] - self.z) * DEPTH);
            let turn = ((-dz).atan2(dx) - self.yaw.x + PI).rem_euclid(TAU) - PI;
            // it may go behind the lantern, but does not stay where nobody sees it
            let hidden = THINGS.iter().any(|t| {
                let [x0, x1, y0, y1] = t.bounds();
                t.h * t.piece.aspect > 0.4
                    && t.sway == 0.0
                    && t.h > TURF
                    && to[2] > t.z
                    && to[0] > x0
                    && to[0] < x1
                    && to[1] > y0
                    && to[1] < y1
            });
            let cost = if hidden { 5.0 } else { detour }
                + turn.abs()
                + if dx.hypot(dz) < 0.25 { 1.5 } else { 0.0 }
                + 1.2 * self.rand();
            if cost < best {
                best = cost;
                self.target = to;
                self.then = (detour > 0.6).then_some(to);
            }
        }
        if let Some(to) = self.then {
            let b = self.bounds(view, to[2]);
            let x = (ASPECT * self.between(0.45, 0.53)).clamp(b[0], b[1]);
            self.target = [x, (0.5 * (self.pos[1] + to[1])).max(0.42).clamp(b[2], b[3]), to[2]];
        }
        self.linger = self.between(4.0, 16.0);
        self.dwell = 0.0;
        self.since = 0.0;
    }

    /// The depths it can go to from here without passing through what it is seen across
    fn clear(&mut self) -> [f32; 2] {
        let s = self.size();
        let (hx, hy) = ((0.50 * self.yaw.x.cos().abs() + 0.17) * s, 0.31 * s);
        let (mut lo, mut hi) = (0.0f32, 0.92f32);
        for (t, side) in THINGS.iter().zip(&mut self.side) {
            let [.., y0, y1] = t.bounds();
            let [x0, x1] = t.across(self.pos[1] - hy, self.pos[1] + hy);
            let over = self.pos[0] + hx > x0 && self.pos[0] - hx < x1 && self.pos[1] + hy > y0 && self.pos[1] - hy < y1;
            if !over {
                *side = None;
                continue;
            }
            if *side.get_or_insert(self.z > t.z) {
                lo = lo.max(t.z + 0.004);
            } else {
                hi = hi.min(t.z - 0.004);
            }
        }
        [lo, hi]
    }

    pub fn update(&mut self, dt: f32, mood: Mood, aspect: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let steps = (dt * 90.0).ceil().max(1.0);
        for _ in 0..steps as u32 {
            self.step(dt / steps, mood, aspect);
        }
        // the filter's air, a thin thread of fine bubbles
        self.air -= dt;
        if self.air < 0.0 {
            self.air = self.between(0.02, 0.11);
            let [x, y, z] = OUTLET;
            let x = x + self.between(-0.009, 0.009);
            self.foam.free([x, y], z);
        }
        let mouth = ((self.z - NEST[1]).abs() < 0.08).then(|| self.mouth());
        self.foam.step(dt, mouth, surface);
    }

    fn step(&mut self, dt: f32, mood: Mood, aspect: f32) {
        let ease = |rate: f32| 1.0 - (-dt * rate).exp();
        self.clock += dt;
        let view = Self::view(aspect);
        let busy = mood.working.min(5) as f32 / 5.0;

        // what to do: an errand once begun is finished, unless an agent calls
        self.lazy.1 -= dt;
        if self.lazy.1 < 0.0 {
            // a swim, then a rest; the more work, the shorter the rest
            self.lazy = if self.lazy.0 {
                (false, self.between(25.0, 50.0))
            } else {
                (true, self.between(40.0, 110.0) * (1.0 - 0.6 * busy))
            };
            self.leaf = LEAVES[(self.rand() * LEAVES.len() as f32) as usize % LEAVES.len()];
        }
        let sees_surface = view[3] > surface(NEST[1]) + 0.01;
        let mode = if mood.blocked > 0 {
            Mode::Alert
        } else if matches!(self.mode, Mode::Air | Mode::Nest | Mode::Forage) {
            self.mode
        } else if self.air_in <= 0.0 {
            Mode::Air
        } else if self.nest_in <= 0.0 && sees_surface {
            Mode::Nest
        } else if self.forage_in <= 0.0 {
            Mode::Forage
        } else if !self.lazy.0 {
            Mode::Patrol
        } else {
            Mode::Rest
        };
        // where its mouth is when it tips up, from its middle
        let ahead = if self.right { 1.0 } else { -1.0 };
        let half = |z: f32| LENGTH * 0.5 * SIZE * scale(z);
        let mouth = |z: f32| [ahead * half(z) * REACH_UP.cos() * SLANT.cos(), half(z) * REACH_UP.sin()];
        if mode != self.mode {
            self.mode = mode;
            self.dwell = 0.0;
            self.shown = 0.0;
            self.at_it = 0.0;
            self.since = 0.0;
            self.then = None;
            match mode {
                Mode::Patrol => self.pick_target(view),
                Mode::Air => self.target = [self.pos[0] + ahead * 0.12, surface(self.z) - mouth(self.z)[1], self.z],
                Mode::Nest => {
                    self.trips = 3 + (self.rand() * 3.0) as u32;
                    self.carries = false;
                }
                Mode::Forage => {
                    let z = self.between(0.02, 0.055);
                    self.target = [ASPECT * self.between(0.45, 0.60), ground(z) + 0.02 + mouth(z)[1], z];
                }
                _ => {}
            }
        }
        self.air_in -= dt;
        self.nest_in -= dt;
        self.forage_in -= dt;
        match self.mode {
            Mode::Rest => self.target = [self.leaf[0] * ASPECT, self.leaf[1], self.leaf[2]],
            Mode::Alert => self.target = [FRONT[0] * ASPECT, FRONT[1], FRONT[2]],
            Mode::Nest => {
                // air is taken a little to the back of the nest, and blown out right under it
                let at = if self.carries { NEST[0] * ASPECT } else { NEST[0] * ASPECT - ahead * 0.05 };
                let deep = if self.carries { 0.026 } else { 0.004 };
                let m = mouth(NEST[1]);
                self.target = [at - m[0], surface(NEST[1]) - deep - m[1], NEST[1]];
            }
            _ => {}
        }
        // it sets out only for depths it can reach from here; the rest when the way is clear
        let [lo, hi] = self.clear();
        let deep = self.target[2].max(lo).min(hi.max(lo));
        let b = self.bounds(view, self.z);
        let top = b[3].max(surface(self.z) - 0.10 * self.size()).min(view[3] - 0.10 * self.size()).max(b[2]);
        let goal = [self.target[0].clamp(b[0], b[1]), self.target[1].clamp(b[2], top)];
        let s = scale(self.z);
        // across, up, and away from the viewer, as the tank measures it
        let to = [(goal[0] - self.pos[0]) / s, (goal[1] - self.pos[1]) / s, (deep - self.z) * DEPTH];
        let level = to[0].hypot(to[2]);
        let far = level.hypot(to[1]);
        self.since += dt;
        let arrived = far < if self.mode == Mode::Nest { 0.018 } else { 0.045 };
        if arrived {
            self.dwell += dt;
        }
        let through = self.mode == Mode::Patrol && far < 0.12;
        if let Some(to) = self.then.take_if(|_| through) {
            self.target = to;
            (self.since, self.dwell) = (0.0, 0.0);
        }
        let mut mouthing = 0.0;
        match self.mode {
            Mode::Patrol if arrived || self.dwell > 0.0 || self.since > 40.0 => {
                if (self.dwell > self.linger * (1.0 - 0.4 * busy) || self.since > 40.0) && !self.going {
                    self.pick_target(view);
                }
            }
            Mode::Air => {
                mouthing = if arrived && self.dwell < 0.45 { 1.0 } else { 0.0 };
                if self.dwell > 0.8 || self.since > 25.0 {
                    self.air_in = self.between(150.0, 360.0);
                    self.mode = Mode::Rest; // re-decided next step
                    // a little of it gets away through the gills
                    for _ in 0..3 {
                        let m = self.mouth();
                        self.foam.free([m[0], m[1] - 0.02], self.z);
                    }
                }
            }
            Mode::Forage => {
                // a few nips, and a chew
                mouthing = if arrived && (self.dwell * 1.7).fract() < 0.3 { 0.9 } else { 0.0 };
                if self.dwell > 3.2 || self.since > 25.0 {
                    self.forage_in = self.between(200.0, 500.0);
                    self.mode = Mode::Rest;
                }
            }
            Mode::Nest if far < 0.16 => {
                self.at_it += dt;
                if self.trips == 0 {
                    // done: it hangs underneath a while and looks it over
                    if self.at_it > 4.0 {
                        self.nest_in = self.between(1200.0, 3000.0);
                        self.mode = Mode::Rest;
                    }
                } else if arrived || self.at_it > 5.0 {
                    let busy_for = self.dwell;
                    if self.carries {
                        // out come the bubbles, in little chews
                        mouthing = 0.55 * (busy_for * 16.0).sin().max(0.0);
                        if (busy_for * 7.0).fract() < dt * 7.0 {
                            self.foam.blow(self.mouth(), NEST[1], 5);
                        }
                    } else {
                        mouthing = 1.0;
                    }
                    if busy_for > if self.carries { 0.9 } else { 0.35 } || self.at_it > 5.0 {
                        if self.carries {
                            self.trips -= 1;
                        }
                        self.carries = !self.carries && self.trips > 0;
                        self.dwell = 0.0;
                        self.at_it = 0.0;
                    }
                }
            }
            Mode::Alert if arrived => self.shown += dt,
            _ => {}
        }
        // a flare for its own reflection, a few seconds long, when nothing else is on
        let free = matches!(self.mode, Mode::Patrol | Mode::Rest);
        self.proud_in -= dt;
        if !free {
            self.proud_in = self.proud_in.max(8.0);
        } else if self.proud_in < -5.5 {
            self.proud_in = self.between(600.0, 1500.0);
        }
        let proud = self.proud_in < 0.0;
        // a dart: straight ahead, as far as there is room
        self.dart_in -= dt;
        self.dart -= dt;
        if self.dart_in < 0.0 && self.mode == Mode::Patrol && !proud {
            let ahead = [self.yaw.x.cos(), -self.yaw.x.sin()];
            let room = if ahead[0] > 0.0 { b[1] - self.pos[0] } else { self.pos[0] - b[0] };
            if ahead[0].abs() > 0.6 && room > 0.32 {
                self.dart_in = self.between(70.0, 200.0);
                self.dart = self.between(0.35, 0.65);
                let go = (room - 0.05).min(0.8);
                self.target[0] = self.pos[0] + go * ahead[0].signum();
                self.target[2] = (self.z + go * ahead[1] / DEPTH).clamp(0.02, 0.9);
                self.target[1] = self.pos[1] + self.between(-0.12, 0.12);
                (self.since, self.dwell, self.then) = (0.0, 0.0, None);
                (self.going, self.bout, self.push) = (true, self.dart, 5.0);
                self.look = [0.0; 2];
            }
        }
        let darting = self.dart > 0.0;

        // it drifts, and it stops
        self.bout -= dt;
        if self.bout <= 0.0 {
            self.going = !self.going && !proud;
            if self.going {
                self.bout = self.between(1.8, 4.0);
                self.push = self.between(0.6, 0.95);
                self.look = [self.between(-0.15, 0.15), 0.0];
            } else {
                self.bout = match self.mode {
                    Mode::Patrol => self.between(1.5, 5.5 - 1.5 * busy),
                    Mode::Rest => self.between(5.0, 14.0),
                    _ => self.between(0.5, 1.4),
                };
                // stopped, it looks about, mostly with its eyes
                let look = if self.rand() < 0.15 { self.between(0.5, 0.9) } else { self.between(-0.10, 0.25) };
                self.look = [look, self.between(-0.16, 0.16)];
            }
        }
        if proud && !darting {
            self.going = false;
        }
        let resting = self.mode == Mode::Rest && arrived;
        let alarmed = self.mode == Mode::Alert && arrived;
        let flaring = alarmed || proud;
        let gulping = self.mode == Mode::Air && far < 0.12;
        let nesting = self.mode == Mode::Nest && far < 0.16;
        // the last bit it does with its breast fins
        let fine_work = nesting || gulping || (self.mode == Mode::Forage && far < 0.08);

        // which way to head: round to where it's going, over whichever shoulder is nearer
        let mut want = if alarmed {
            // one side, half round to the glass, the other side, and half round again
            let k = self.shown / 5.5;
            [0.50, 1.20, PI - 0.50, PI - 1.20][k as usize % 4]
        } else if resting {
            PI - 0.45
        } else if gulping || nesting {
            if self.right { SLANT } else { PI - SLANT }
        } else if proud {
            // broadside on, or nearly: that is what it is for
            if self.right { 0.45 } else { PI - 0.45 }
        } else if level > 0.07 {
            (-to[2]).atan2(to[0])
        } else {
            self.course
        };
        want += ((self.yaw.x - want) / TAU).round() * TAU;
        self.course = want;
        // a glance is off its heading; stopped, mostly round toward the viewer
        let out = (PI / 2.0 - want + PI).rem_euclid(TAU) - PI;
        want += if self.going || flaring {
            self.look[0]
        } else if resting || nesting || gulping {
            0.25 * self.look[0]
        } else {
            self.look[0] * out.clamp(-1.0, 1.0)
        };
        self.right =
            if (gulping || nesting) || self.yaw.x.cos().abs() < 0.2 { self.right } else { self.yaw.x.cos() > 0.0 };
        // each stroke of the breast fins rocks it a hair
        let rock = 0.05 * (self.oar[0] * self.stroke[0].sin() - self.oar[1] * self.stroke[1].sin());
        // and each beat of the tail waggles it, head one way, tail the other
        let waggle = 0.0070 * (self.reach - 14.0).max(0.0) * self.tail.sin();
        let (was, mut yaw) = (self.yaw.x, self.yaw);
        // it comes about at its ease; only a dart or an alarm makes it quick
        let (stiff, most) = if darting || (self.mode == Mode::Alert && !arrived) { (3.6, 2.6) } else { (1.4, 0.60) };
        yaw.step(want + rock + waggle, stiff, 0.95, dt);
        yaw.v = yaw.v.clamp(-most, most);
        yaw.x = was + yaw.v * dt;
        self.yaw = yaw;
        // the body curls into a turn before it has come round, and swings back past straight after
        // it; hanging still it is never quite straight either
        let c = self.clock;
        let idle = if self.going { 0.0 } else { 0.20 * (c * 0.52).sin() + 0.13 * (c * 0.83 + 1.0).sin() };
        let bend = (0.55 * (want - was)).clamp(-0.70, 0.70) + 0.65 * yaw.v + if resting { 0.18 } else { idle };
        self.curl.step(bend.clamp(-1.15, 1.15), 3.2, 0.42, dt);
        self.lean.step((-0.38 * yaw.v).clamp(-0.38, 0.38), 3.0, 0.6, dt);
        self.past.push_front((self.clock, [yaw.x, self.pitch.x, self.curl.x, self.lean.x]));
        while self.past.back().is_some_and(|p| p.0 < self.clock - 1.9) {
            self.past.pop_back();
        }
        let (sin, cos) = yaw.x.sin_cos();

        // kicks: a few to a bout, each a surge
        let aligned = (1.0 - (want - yaw.x).abs() * 0.7).clamp(0.0, 1.0);
        let pace = match self.mode {
            Mode::Patrol => 0.080 + 0.015 * busy,
            Mode::Rest => 0.062,
            Mode::Alert => 0.24,
            Mode::Air | Mode::Nest | Mode::Forage => 0.13,
        };
        let near = (far / 0.16).clamp(0.0, 1.0);
        let kick = if self.going && !arrived && !fine_work { self.push * near * (0.25 + 0.75 * aligned) } else { 0.0 };
        let surge = 0.55 + 0.9 * self.tail.sin().powi(2);
        self.speed += (kick * pace * surge - self.speed)
            * ease(if darting {
                9.0
            } else if kick > 0.0 {
                2.6
            } else {
                1.3
            });

        // nose up or down with where it's going, or to look at something
        // seen end on, a steep slant looks like standing on its tail
        let steep = 0.35 + 0.45 * cos.abs();
        let climb = to[1].atan2(level + 0.04).clamp(-steep, steep);
        let nose = if gulping || nesting {
            REACH_UP
        } else if self.mode == Mode::Forage && far < 0.08 {
            -REACH_UP - 0.10 * mouthing
        } else if resting {
            0.10
        } else if self.going {
            climb * near
        } else if flaring {
            0.05
        } else {
            self.look[1]
        };
        self.pitch.step(nose, if self.mode == Mode::Forage { 4.5 } else { 2.4 }, 0.9, dt);

        // the breast fins hold it up and scull it the last bit, and it bobs with their strokes
        let work = (self.oar[0] + self.oar[1]) / 2.0;
        let still = if resting { 0.15 } else { 1.0 };
        let bob = 0.012 * work * self.stroke[0].cos() + 0.004 * still * (self.clock * 1.3).sin();
        let fine = if fine_work { 0.060 } else { 0.016 };
        self.lift += ((to[1] * 1.4).clamp(-0.045, 0.045) + bob - self.lift) * ease(3.0);
        let beat = 1.0 + 0.5 * work * self.stroke[0].sin();
        let scull = (to[0] * 1.4).clamp(-fine, fine) * beat;
        let back = (to[2] * 1.4).clamp(-fine, fine) * beat;
        let ahead = self.speed * self.pitch.x.cos();
        // things pass more slowly, and draw together, the further off they are
        let was = self.z;
        self.z = (self.z + (back - ahead * sin) / DEPTH * dt).clamp(lo, hi.max(lo));
        let shrink = scale(self.z) / scale(was) - 1.0;
        self.vel = [(ahead * cos + scull) * s, (self.speed * self.pitch.x.sin() + self.lift) * s];
        self.pos[0] = (self.pos[0] + self.vel[0] * dt + (self.pos[0] - EYE[0]) * shrink).clamp(b[0], b[1]);
        self.pos[1] = (self.pos[1] + self.vel[1] * dt + (self.pos[1] - EYE[1]) * shrink).clamp(b[2], top);

        // the tail beats quicker and wider with effort, and idles otherwise
        let effort = kick.min(2.0);
        self.tail = (self.tail + TAU * dt * (0.6 + 1.9 * effort + 1.2 * self.speed)) % (TAU * 64.0);
        let turning = (yaw.v.abs() / 1.1).min(1.0);
        self.reach += (14.0 + 100.0 * effort.min(1.3) + 16.0 * turning - self.reach) * ease(5.0);
        self.drift = (self.drift
            + TAU * dt * (if resting { 0.14 } else { 0.30 } + 0.5 * self.speed + 0.30 * turning + 0.35 * self.flare))
            % (TAU * 1000.0);
        // turns and flares send bigger waves through them
        self.stir += (turning.max(self.flare) - self.stir) * ease(3.0);
        self.flare += (if flaring { 1.0 } else { 0.0 } - self.flare) * ease(2.5);
        // the fins trail closed as it swims, loosen when it hangs still or turns, and open wide
        // only to flare, or now and then just to stretch
        self.show_in -= dt;
        if self.show_in < 0.0 && (self.going || self.show_in < -2.2) {
            self.show_in = if self.show_in < -0.6 { self.between(60.0, 150.0) } else { 0.01 };
        }
        let loose = if self.show_in < 0.0 { 0.12 } else { 0.72 };
        let fold = (loose + (self.speed * 2.2).min(0.26) - 0.55 * turning).max(0.0) * (1.0 - self.flare);
        self.fold.step(fold, 3.6, 0.6, dt);
        self.swing.step((-yaw.v * 0.62).clamp(-1.0, 1.0), 4.6, 0.32, dt);

        // the breast fins: along its sides while the tail drives; out to brake when it stops; the
        // outer one pulls it round a turn; easy strokes to hold its place; still when it rests
        let brake = if self.going { 0.0 } else { smoothstep(0.05, 0.18, self.speed) };
        let hold =
            if resting || self.speed > 0.05 { 0.0 } else { 0.22 + 4.0 * (scull.abs() + self.lift.abs()).min(0.10) };
        for i in 0..2 {
            let outer = if (yaw.v > 0.0) == (i == 0) { 0.75 } else { 0.10 };
            let to = (1.0 - kick.min(1.0)) * hold.max(0.8 * brake).max(outer * smoothstep(0.25, 0.8, turning));
            self.oar[i] += (to.min(1.0) - self.oar[i]) * ease(4.0);
            self.stroke[i] = (self.stroke[i] + TAU * dt * (0.9 + 1.5 * self.oar[i])) % TAU;
        }

        // breath: the mouth takes a little water, the gills let it out
        self.breath = (self.breath + TAU * dt * (1.05 + 0.7 * effort + 0.5 * self.flare)) % TAU;
        let gulp: f32 = mouthing;
        self.gulp += (gulp - self.gulp) * ease(12.0);

        // eyes: they jump, hold still, and jump again, often each on its own
        self.look_in -= dt;
        if self.look_in <= 0.0 {
            self.look_in = self.between(0.25, if resting { 2.6 } else { 1.3 });
            let to = [self.between(-0.9, 1.0), self.between(-0.7, 0.7)];
            let both = self.rand();
            if both < 0.45 {
                self.eyes[0].to = to;
                self.eyes[1].to = [to[0] * 0.8, to[1]];
            } else {
                self.eyes[(both * 97.0) as usize % 2].to = to;
            }
        }
        for (i, e) in self.eyes.iter_mut().enumerate() {
            // they stay on what they look at while the head comes round
            let hold = (yaw.v * if i == 0 { -0.22 } else { 0.22 }).clamp(-0.7, 0.7);
            for (k, add) in [hold, self.pitch.x * 0.5].into_iter().enumerate() {
                e.at[k] += ((e.to[k] + add).clamp(-1.0, 1.0) - e.at[k]) * ease(26.0);
            }
        }
    }

    /// Heading, pitch, curl and lean `ago` seconds ago
    fn before(&self, ago: f32) -> [f32; 4] {
        let t = self.clock - ago;
        let mut newer = (self.clock, [self.yaw.x, self.pitch.x, self.curl.x, self.lean.x]);
        for &p in &self.past {
            if p.0 <= t {
                let k = ((t - p.0) / (newer.0 - p.0).max(1e-5)).clamp(0.0, 1.0);
                return std::array::from_fn(|i| p.1[i] + (newer.1[i] - p.1[i]) * k);
            }
            newer = p;
        }
        newer.1
    }

    pub fn pose(&self) -> Pose {
        // the spine: each part heads where the head did a moment before, and curls round further
        // the nearer the tail; up and down too, where the tail hangs back toward the level
        let (mut spine, mut rise) = ([[0.0; 4]; NODES], [[0.0; 4]; NODES]);
        let mut at = [0.0; 3];
        let step = NODE_STEP * LENGTH;
        let mut last = [0.0; 2];
        for i in 0..NODES {
            let u = NODE_FROM + i as f32 * NODE_STEP;
            let back = (u - 0.18).max(0.0);
            let [yaw, pitch, ..] = self.before(FOLLOW * back);
            let [.., curl, lean] = self.before(0.42 * back);
            let supple = smoothstep(0.10, 1.15, u) * (1.0 + 0.35 * (u - 1.0).max(0.0));
            let most = 2.0;
            let off = most * ((yaw - self.yaw.x - curl * supple) / most).tanh();
            let h = self.yaw.x + off;
            let sag = 0.05 * (self.clock * 0.9 - 2.0 * u).sin() * supple;
            let p = pitch * (1.0 - 0.45 * supple) + 0.35 * (pitch - self.pitch.x) * supple + sag;
            if i > 0 {
                let (h, p) = ((h + last[0]) / 2.0, (p + last[1]) / 2.0);
                at[0] -= h.cos() * p.cos() * step;
                at[1] += h.sin() * p.cos() * step;
                at[2] -= p.sin() * step;
            }
            last = [h, p];
            spine[i] = [at[0], at[1], h.cos(), h.sin()];
            rise[i] = [at[2], p.cos(), p.sin(), lean];
        }
        // about the body's middle
        let at = (0.5 - NODE_FROM) / NODE_STEP;
        let (i, k) = (at as usize, at.fract());
        let mid = [0, 1].map(|c| spine[i][c] + (spine[i + 1][c] - spine[i][c]) * k);
        let high = rise[i][0] + (rise[i + 1][0] - rise[i][0]) * k;
        for (n, r) in spine.iter_mut().zip(&mut rise) {
            n[0] -= mid[0];
            n[1] -= mid[1];
            r[0] -= high;
        }
        let fin = |i: usize| {
            let s = self.stroke[i];
            let oar = self.oar[i];
            let open = 0.12 + 0.80 * oar + 0.30 * self.flare + (0.02 + 0.50 * oar) * s.sin();
            [open, 0.60 * oar * s.cos(), s, 0.62 + 0.32 * oar.sqrt() + 0.08 * oar * s.cos()]
        };
        let b = self.breath.sin();
        let gill = (0.30 - 0.30 * b).max(0.95 * self.flare + 0.05 * b);
        let mouth = (0.26 * b.max(0.0).powi(2)).max(self.gulp);
        let side = self.yaw.x.sin();
        Pose {
            spine,
            rise,
            fins: [fin(0), fin(1)],
            eyes: [self.eyes[0].at[0], self.eyes[0].at[1], self.eyes[1].at[0], self.eyes[1].at[1]],
            life: [gill, mouth, self.fold.x, self.flare],
            wave: [self.tail, self.reach, self.drift, self.swing.x],
            body: [0.0, 0.08 + 0.10 * side * side, 0.75 + 0.45 * self.stir, NODE_FROM],
        }
    }

    fn mouth(&self) -> [f32; 2] {
        let r = LENGTH * 0.5 * self.size();
        [self.pos[0] + r * self.yaw.x.cos() * self.pitch.x.cos(), self.pos[1] + r * self.pitch.x.sin()]
    }

    /// Where it is: x, y, size, depth
    pub fn place(&self) -> [f32; 4] {
        [self.pos[0], self.pos[1], self.size(), self.z]
    }

    /// For the shader: [x, y, size, depth], [velocity x, y, the nest x, y]
    pub fn params(&self) -> [[f32; 4]; 2] {
        [self.place(), [self.vel[0], self.vel[1], NEST[0] * ASPECT, surface(NEST[1])]]
    }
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
            // it does not do all of it in so short a while of itself
            (b.nest_in, b.dart_in, b.proud_in, b.forage_in) = (48.0, 13.0, 24.0, 85.0);
            let view = Betta::view(aspect);
            let (mut moved, mut nested) = (0.0f32, 0.0f32);
            let mut bent = [0.0f32; 2];
            let (mut turned, mut quick, mut fast, mut among, mut slanted) = (0.0f32, 0u32, 0.0f32, 0u32, 0u32);
            let (mut sides, mut slants, mut depths) = ([None; THINGS.len()], [0u32; 2], [1.0f32, 0.0]);
            for step in 0..20000 {
                let mood = match step / 5000 {
                    0 => Mood { working: 2, blocked: 0 },
                    1 => Mood { working: 0, blocked: 1 },
                    _ => Mood::default(),
                };
                b.update(1.0 / 30.0, mood, aspect);
                let floats: Vec<f32> = bytemuck::cast_slice(&[b.pose()]).to_vec();
                assert!(floats.iter().chain(b.params().iter().flatten()).all(|v| v.is_finite()));
                assert!(b.pos[0] >= view[0] && b.pos[0] <= view[1], "x {} out of {:?}", b.pos[0], view);
                assert!(b.pos[1] >= view[2] && b.pos[1] <= view[3], "y {} out of {:?}", b.pos[1], view);
                // never behind what lies on the ground
                assert!(b.side.iter().zip(&THINGS).all(|(s, t)| t.h > TURF || *s != Some(true)), "under a leaf");
                // whatever it is seen across, it stays on the side of it that it was on
                for (i, t) in THINGS.iter().enumerate() {
                    if let (Some(was), Some(_)) = (sides[i], b.side[i]) {
                        assert_eq!(was, b.z > t.z, "through thing {i} at {}", b.z);
                    }
                    sides[i] = b.side[i];
                }
                // it bends well round, and nowhere with a kink
                let spine = b.pose().spine;
                let turn = |a: [f32; 4], b: [f32; 4]| (a[2] * b[2] + a[3] * b[3]).clamp(-1.0, 1.0).acos();
                bent[0] = bent[0].max(turn(spine[3], spine[14]));
                for n in spine.windows(2) {
                    bent[1] = bent[1].max(turn(n[0], n[1]));
                }
                let (toward, away) = (b.yaw.x.sin() > 0.5, b.yaw.x.sin() < -0.5);
                slants[0] += toward as u32;
                slants[1] += away as u32;
                depths = [b.z.min(depths[0]), b.z.max(depths[1])];
                if step < 5000 {
                    turned += b.yaw.v.abs() / 30.0;
                    quick += (b.speed > 0.25) as u32;
                    fast = fast.max(b.speed);
                    among += b.side.contains(&Some(true)) as u32;
                    slanted += (b.speed > 0.05 && b.pitch.x.abs() > 0.25) as u32;
                    nested = nested.max(b.foam.nest() as f32);
                    moved += b.vel[0].abs() / 30.0;
                }
                if step == 9999 {
                    assert!(b.flare > 0.9);
                }
            }
            println!(
                "{aspect:.2}: turned {turned:.0}, quick {quick}, top {fast:.2}, among {among}, slanted {slanted}, moved {moved:.1}, {slants:?}, nest {nested}, bent {bent:.2?}"
            );
            // how much of each is for the hour in is_calm to say
            assert!(slants.iter().all(|&n| n > 200), "always from the side: {slants:?}");
            // mostly at its ease, with a dart now and then
            assert!(bent[0] > 1.0 && bent[1] < 0.40, "stiff, or kinked: {bent:?}");
            assert!(turned / 166.0 < 0.25, "restless: {turned}");
            assert!(aspect < 1.0 || (quick > 5 && quick < 500 && fast > 1.2 * SIZE), "darts: {quick}, {fast}");
            assert!(depths[1] - depths[0] > 0.3, "one depth: {depths:?}");
            assert!(view[3] < surface(NEST[1]) || nested > 421.0, "no nest: {nested}");
            assert!(aspect < 1.0 || moved > 1.2, "hardly moved: {moved}");
        }
    }

    /// What an hour of it is like, with agents at work
    #[test]
    fn is_calm() {
        let mut b = Betta::new(7);
        let mut among = 0;
        let mut deep = [1.0f32, 0.0];
        let mut faces = [0.0f32; 2];
        let mut top = 0.0f32;
        let mut slanted = 0;
        let (mut still, mut flares, mut darts, mut nests, mut was) = (0, 0, 0, 0, (false, false, false));
        for _ in 0..3600 * 20 {
            b.update(0.05, Mood { working: 3, blocked: 0 }, ASPECT);
            deep = [b.z.min(deep[0]), b.z.max(deep[1])];
            top = top.max(b.speed);
            faces[0] += (b.yaw.x.sin() > 0.5) as u32 as f32 / 72000.0;
            faces[1] += (b.yaw.x.sin() < -0.5) as u32 as f32 / 72000.0;
            slanted += (b.speed > 0.05 && b.pitch.x.abs() > 0.25) as u32;
            still += (b.speed < 0.02) as u32;
            among += b.side.contains(&Some(true)) as u32;
            let now = (b.flare > 0.5, b.dart > 0.0, b.mode == Mode::Nest);
            flares += (now.0 && !was.0) as u32;
            darts += (now.1 && !was.1) as u32;
            nests += (now.2 && !was.2) as u32;
            was = now;
        }
        let (still, among) = (still as f32 / 72000.0, among as f32 / 72000.0);
        assert!(deep[0] < 0.1 && deep[1] > 0.65, "not all of the tank: {deep:?}");
        assert!(among > 0.30, "never in among the plants: {among}");
        println!(
            "an hour: still {still:.2}, among the plants {among:.2}, {flares} flares, {darts} darts, {nests} at the nest, toward and away {faces:.3?}, slanted for {} s",
            slanted / 20
        );
        assert!(top > 1.4 * SIZE, "no real dart: {top}");
        assert!(faces.iter().all(|&f| f > 0.03), "always from the side: {faces:?}");
        assert!((0.5..0.9).contains(&still), "still {still}");
        assert!((1..=6).contains(&flares) && (10..=45).contains(&darts) && (1..=3).contains(&nests));
    }
}
