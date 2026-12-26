//! The aquarium's betta: how it swims and what its body does, worked out on the CPU a little at
//! a time. fish.wgsl bends the mesh to `pose()`; scene.wgsl sets it in the tank by `params()`.
//!
//! It moves the way they do: not gliding along a path but in fits and starts, a few quick kicks,
//! a stop, a look round, and off again. The spine follows where the head has been, the long fins
//! trail and swing after it, and eyes, gills and mouth never quite rest. The breast fins work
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

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

/// The backdrop is 16:9. Positions here are in backdrop units: x 0..ASPECT, y 0..1 (up).
pub const ASPECT: f32 = 16.0 / 9.0;

// Places in the tank picture (uv, y up): the surface at the front glass, how high it swims, the
// sand, the leaf it rests against, open water in front, and its nest
const SURFACE: f32 = 0.915;
const CEILING: f32 = 0.84;
const FLOOR: f32 = 0.14;
const LEAF: [f32; 2] = [0.555, 0.50];
const FRONT: [f32; 2] = [0.54, 0.50];
const NEST: [f32; 2] = [0.545, 0.900];
/// It swims between these
const SPAN: [f32; 2] = [0.18, 0.86];
/// What it may pass behind, the fern and the lantern: from, to
const THINGS: [[f32; 2]; 2] = [[0.22, 0.54], [0.60, 0.87]];
/// The most bubbles in a nest (the shader draws as many)
const BUBBLES: f32 = 60.0;
/// How far it tips up to reach the surface with its mouth
const REACH_UP: f32 = 0.55;

/// One body unit, in backdrop heights, when the betta is at the front of the tank. The fish is
/// 0.55 of it from snout to tail root, and 0.94 with its fins.
const SIZE: f32 = 0.60;
/// Snout to tail root, in body units
const LENGTH: f32 = 0.554;
const NODES: usize = 24;
/// Spine nodes: the first ahead of the snout, then this far apart (1 = snout to tail root)
const NODE_FROM: f32 = -0.12;
const NODE_STEP: f32 = 0.08;
/// Seconds for a turn of the head to reach the tail root
const FOLLOW: f32 = 0.34;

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
    past: VecDeque<(f32, f32)>,
    pitch: Spring,
    /// facing right?
    right: bool,
    mode: Mode,
    target: [f32; 2],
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
    /// at the nest: trips yet to make; whether it carries air; seconds at this
    trips: u32,
    carries: bool,
    at_it: f32,
    /// bubbles in the nest; and how far the ones just blown have risen, 0..1
    nest: f32,
    puff: f32,
    /// behind the fern, behind the lantern: decided while clear of it, and how much so now
    behind: [bool; 2],
    undecided: [bool; 2],
    hidden: [f32; 2],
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
            pos: [ASPECT * 0.62, 0.55],
            vel: [0.0; 2],
            z: 0.3,
            speed: 0.0,
            lift: 0.0,
            yaw: Spring::default(),
            past: VecDeque::new(),
            pitch: Spring::default(),
            right: true,
            mode: Mode::Patrol,
            target: [ASPECT * 0.7, 0.55],
            going: false,
            bout: 0.6,
            push: 1.0,
            look: [0.0; 2],
            dwell: 0.0,
            air_in: 0.0,
            nest_in: 14.0,
            forage_in: 32.0,
            lazy: (true, 25.0),
            trips: 0,
            carries: false,
            at_it: 0.0,
            nest: 26.0,
            puff: 1.0,
            behind: [false; 2],
            undecided: [true; 2],
            hidden: [0.0; 2],
            shown: 0.0,
            tail: 0.0,
            reach: 0.0,
            drift: 0.0,
            fold: Spring { x: 0.7, v: 0.0 },
            show_in: 7.0,
            swing: Spring::default(),
            flare: 0.0,
            stroke: [0.0, 1.3],
            oar: [0.2; 2],
            breath: 0.0,
            gulp: 0.0,
            eyes: [Eye::default(); 2],
            look_in: 0.5,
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

    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.rand()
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

    /// Where it may swim: inside the view, above the carpet and under the surface
    fn bounds(&self, view: [f32; 4]) -> [f32; 4] {
        let s = self.size();
        let x0 = view[0] + 0.40 * s;
        let x1 = (view[1] - 0.40 * s).max(x0);
        let y0 = (FLOOR + 0.20 * s).max(view[2] + 0.28 * s);
        let y1 = (CEILING - 0.16 * s).min(view[3] - 0.28 * s).max(y0);
        [x0, x1, y0, y1]
    }

    fn pick_target(&mut self, view: [f32; 4]) {
        let b = self.bounds(view);
        let x = ASPECT * self.between(SPAN[0], SPAN[1]);
        let y = b[2] + (b[3] - b[2]) * self.between(0.05, 1.0);
        self.target = [x.clamp(b[0], b[1]), y];
        self.dwell = 0.0;
    }

    pub fn update(&mut self, dt: f32, mood: Mood, aspect: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let steps = (dt * 90.0).ceil().max(1.0);
        for _ in 0..steps as u32 {
            self.step(dt / steps, mood, aspect);
        }
    }

    fn step(&mut self, dt: f32, mood: Mood, aspect: f32) {
        let ease = |rate: f32| 1.0 - (-dt * rate).exp();
        self.clock += dt;
        let view = Self::view(aspect);
        let busy = mood.working.min(5) as f32 / 5.0;

        // what to do: an errand once begun is finished, unless an agent calls
        self.lazy.1 -= dt;
        if self.lazy.1 < 0.0 {
            self.lazy = if self.lazy.0 { (false, self.between(12.0, 25.0)) } else { (true, self.between(25.0, 60.0)) };
        }
        let sees_surface = view[3] > SURFACE + 0.01;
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
        } else if mood.working > 0 || !self.lazy.0 {
            Mode::Patrol
        } else {
            Mode::Rest
        };
        // where its mouth is when it tips up, from its middle
        let ahead = if self.right { 1.0 } else { -1.0 };
        let mouth = [ahead * LENGTH * 0.5 * self.size() * REACH_UP.cos(), LENGTH * 0.5 * self.size() * REACH_UP.sin()];
        if mode != self.mode {
            self.mode = mode;
            self.dwell = 0.0;
            self.shown = 0.0;
            self.at_it = 0.0;
            match mode {
                Mode::Patrol => self.pick_target(view),
                Mode::Air => self.target = [self.pos[0] + ahead * 0.12, SURFACE - mouth[1]],
                Mode::Nest => {
                    self.trips = 5 + (self.rand() * 4.0) as u32;
                    self.carries = false;
                }
                Mode::Forage => self.target = [ASPECT * self.between(0.50, 0.58), FLOOR + 0.05 + mouth[1]],
                _ => {}
            }
        }
        self.air_in -= dt;
        self.nest_in -= dt;
        self.forage_in -= dt;
        match self.mode {
            Mode::Rest => self.target = [LEAF[0] * ASPECT, LEAF[1]],
            Mode::Alert => self.target = [FRONT[0] * ASPECT, FRONT[1]],
            Mode::Nest => {
                // air is taken a little to the back of the nest, and blown out right under it
                let at = if self.carries { NEST[0] * ASPECT } else { NEST[0] * ASPECT - ahead * 0.07 };
                let deep = if self.carries { 0.022 } else { 0.0 };
                self.target = [at - mouth[0], NEST[1] + 0.006 - deep - mouth[1]];
            }
            _ => {}
        }
        let b = self.bounds(view);
        let top = b[3].max(SURFACE - 0.10 * self.size()).min(view[3] - 0.10 * self.size()).max(b[2]);
        self.target = [self.target[0].clamp(b[0], b[1]), self.target[1].clamp(b[2], top)];
        let to = [self.target[0] - self.pos[0], self.target[1] - self.pos[1]];
        let far = to[0].hypot(to[1]);
        let arrived = far < if self.mode == Mode::Nest { 0.016 } else { 0.05 };
        if arrived {
            self.dwell += dt;
        }
        self.puff = (self.puff + dt * 0.9).min(1.0);
        let mut mouthing = 0.0;
        match self.mode {
            Mode::Patrol if arrived || self.dwell > 0.0 => {
                if self.dwell > 0.25 && !self.going {
                    self.pick_target(view);
                }
            }
            Mode::Air => {
                mouthing = if arrived && self.dwell < 0.45 { 1.0 } else { 0.0 };
                if self.dwell > 0.8 {
                    self.air_in = self.between(35.0, 90.0);
                    self.mode = Mode::Rest; // re-decided next step
                }
            }
            Mode::Forage => {
                // a few nips, and a chew
                mouthing = if arrived && (self.dwell * 1.7).fract() < 0.3 { 0.9 } else { 0.0 };
                if self.dwell > 3.2 {
                    self.forage_in = self.between(40.0, 100.0);
                    self.mode = Mode::Rest;
                }
            }
            Mode::Nest if far < 0.25 => {
                self.at_it += dt;
                if self.trips == 0 {
                    // done: it hangs underneath a while and looks it over
                    if self.at_it > 4.0 {
                        self.nest_in = self.between(50.0, 120.0);
                        self.mode = Mode::Rest;
                    }
                } else if arrived || self.at_it > 5.0 {
                    let busy_for = self.dwell;
                    if self.carries {
                        // out come the bubbles, in little chews
                        mouthing = 0.55 * (busy_for * 16.0).sin().max(0.0);
                        if busy_for < dt * 1.5 {
                            self.puff = 0.0;
                        }
                    } else {
                        mouthing = 1.0;
                    }
                    if busy_for > if self.carries { 0.9 } else { 0.35 } || self.at_it > 5.0 {
                        if self.carries {
                            self.nest = (self.nest + 2.0 + 2.0 * self.rand()).min(BUBBLES);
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
        // untended, bubbles burst one by one
        self.nest = (self.nest - dt * 0.05).max(4.0);

        // which side of the fern and the lantern it goes: settled only while clear of them
        for (i, thing) in THINGS.iter().enumerate() {
            let reach = 0.44 * self.size();
            let clear = self.pos[0] + reach < thing[0] * ASPECT || self.pos[0] - reach > thing[1] * ASPECT;
            if !clear {
                self.undecided[i] = true;
            } else if self.undecided[i] {
                self.undecided[i] = false;
                self.behind[i] = self.rand() < 0.5;
            }
            // to rest on the leaf or face the glass it must come out in front
            if matches!(self.mode, Mode::Alert | Mode::Rest) {
                self.behind[i] = false;
            }
            self.hidden[i] += (if self.behind[i] { 1.0 } else { 0.0 } - self.hidden[i]) * ease(3.5);
        }

        // fits and starts
        self.bout -= dt;
        if self.bout <= 0.0 {
            self.going = !self.going;
            if self.going {
                self.bout = self.between(0.45, 1.25);
                self.push = self.between(0.65, 1.25);
                // it swims a little toward or away from the glass, never flat along it
                self.look = [self.between(-0.30, 0.45), 0.0];
            } else {
                self.bout = match self.mode {
                    Mode::Patrol => self.between(0.2, 1.1 - 0.5 * busy),
                    Mode::Rest => self.between(1.5, 4.0),
                    _ => self.between(0.3, 0.9),
                };
                // stopped, it looks about
                self.look = [self.between(-0.25, 0.75), self.between(-0.22, 0.22)];
            }
        }
        let resting = self.mode == Mode::Rest && arrived;
        let flaring = self.mode == Mode::Alert && arrived;
        let gulping = self.mode == Mode::Air && far < 0.12;
        let nesting = self.mode == Mode::Nest && far < 0.25;

        // which way to head
        if flaring {
            // one side, then square at the glass, then the other
            self.right = (self.shown / 5.0) as i32 % 2 == 0;
        } else if resting {
            self.right = false;
        } else if nesting {
            // it keeps its place under the nest
        } else if to[0].abs() > 0.05 && (self.right != (to[0] > 0.0)) {
            self.right = to[0] > 0.0;
        }
        let mut glance = if self.right { self.look[0] } else { -self.look[0] };
        if flaring {
            let k = (self.shown / 5.0).fract();
            glance = (if self.right { 1.0 } else { -1.0 }) * if k > 0.72 { 1.0 } else { 0.18 };
        } else if resting {
            glance *= 0.3;
        } else if nesting {
            glance *= 0.4;
        }
        let want = (if self.right { 0.0 } else { PI }) + glance;
        // each stroke of the breast fins rocks it a hair
        let rock = 0.05 * (self.oar[0] * self.stroke[0].sin() - self.oar[1] * self.stroke[1].sin());
        // and each beat of the tail waggles it, head one way, tail the other
        let waggle = 0.0085 * (self.reach - 9.0).max(0.0) * self.tail.sin();
        let (was, mut yaw) = (self.yaw.x, self.yaw);
        yaw.step(want + rock + waggle, 5.2, 0.82, dt);
        yaw.v = yaw.v.clamp(-4.6, 4.6);
        yaw.x = was + yaw.v * dt;
        self.yaw = yaw;
        self.past.push_front((self.clock, yaw.x));
        while self.past.back().is_some_and(|p| p.0 < self.clock - 1.2) {
            self.past.pop_back();
        }
        let (sin, cos) = yaw.x.sin_cos();

        // kicks: a few to a bout, each a surge
        let aligned = (1.0 - (want - yaw.x).abs() * 0.7).clamp(0.0, 1.0);
        let pace = match self.mode {
            Mode::Patrol => 0.25 + 0.12 * busy,
            Mode::Rest => 0.13,
            Mode::Alert => 0.32,
            Mode::Air | Mode::Nest | Mode::Forage => 0.20,
        };
        let near = (far / 0.16).clamp(0.0, 1.0);
        let kick = if self.going && !arrived && !nesting { self.push * near * (0.25 + 0.75 * aligned) } else { 0.0 };
        let surge = 0.55 + 0.9 * self.tail.sin().powi(2);
        self.speed += (kick * pace * surge - self.speed) * ease(if kick > 0.0 { 5.0 } else { 1.9 });

        // nose up or down with where it's going, or to look at something
        let climb = (to[1]).atan2(to[0].abs() + 0.06).clamp(-0.55, 0.55);
        let nose = if gulping || nesting {
            REACH_UP
        } else if self.mode == Mode::Forage && far < 0.12 {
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
        self.pitch.step(nose, 5.0, 0.8, dt);

        // the breast fins hold it up and scull it the last bit, and it bobs with their strokes
        let work = (self.oar[0] + self.oar[1]) / 2.0;
        let still = if resting { 0.15 } else { 1.0 };
        let bob = 0.022 * work * self.stroke[0].cos() + 0.006 * still * (self.clock * 1.3).sin();
        let fine = if nesting { 0.075 } else { 0.022 };
        self.lift += ((to[1] * 1.4).clamp(-0.07, 0.07) + bob - self.lift) * ease(3.0);
        let scull = (to[0] * 1.4).clamp(-fine, fine) * (1.0 + 0.5 * work * self.stroke[0].sin());
        let ahead = self.speed * self.pitch.x.cos();
        self.vel = [ahead * cos + scull, self.speed * self.pitch.x.sin() + self.lift];
        self.pos[0] = (self.pos[0] + self.vel[0] * dt).clamp(b[0], b[1]);
        self.pos[1] = (self.pos[1] + self.vel[1] * dt).clamp(b[2], top);
        let depth = match self.mode {
            Mode::Alert => 0.0,
            Mode::Rest => 0.15,
            _ if self.behind[0] || self.behind[1] => 0.65,
            _ => 0.25,
        };
        self.z = (self.z - ahead * sin * dt * 1.4 + (depth - self.z) * 0.12 * dt).clamp(0.0, 0.8);
        if self.mode == Mode::Alert {
            self.z += (depth - self.z) * ease(0.8);
        }

        // the tail beats quicker and wider with effort, and idles otherwise
        let effort = kick.min(1.3);
        self.tail = (self.tail + TAU * dt * (0.6 + 2.6 * effort + 1.2 * self.speed)) % (TAU * 64.0);
        let turning = (yaw.v.abs() / 4.0).min(1.0);
        self.reach += (9.0 + 84.0 * effort + 20.0 * turning - self.reach) * ease(5.0);
        self.drift = (self.drift + TAU * dt * (if resting { 0.14 } else { 0.30 } + 0.5 * self.speed + 0.10 * turning))
            % (TAU * 1000.0);
        self.flare += (if flaring { 1.0 } else { 0.0 } - self.flare) * ease(2.5);
        // the fins trail closed as it swims, loosen when it hangs still or turns, and open wide
        // only to flare, or now and then just to stretch
        self.show_in -= dt;
        if self.show_in < 0.0 && (self.going || self.show_in < -2.2) {
            self.show_in = if self.show_in < -0.6 { self.between(9.0, 22.0) } else { 0.01 };
        }
        let loose = if self.show_in < 0.0 { 0.12 } else { 0.72 };
        let fold = (loose + (self.speed * 1.2).min(0.26) - 0.18 * turning) * (1.0 - self.flare);
        self.fold.step(fold, 3.6, 0.6, dt);
        self.swing.step((-yaw.v * 0.24).clamp(-1.0, 1.0), 6.0, 0.40, dt);

        // the breast fins: along its sides while the tail drives; out to brake when it stops; the
        // outer one pulls it round a turn; easy strokes to hold its place; still when it rests
        let brake = if self.going { 0.0 } else { smoothstep(0.03, 0.12, self.speed) };
        let hold =
            if resting || self.speed > 0.06 { 0.0 } else { 0.22 + 4.0 * (scull.abs() + self.lift.abs()).min(0.10) };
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

    /// The heading `ago` seconds ago
    fn heading(&self, ago: f32) -> f32 {
        let t = self.clock - ago;
        let mut newer = (self.clock, self.yaw.x);
        for &p in &self.past {
            if p.0 <= t {
                let k = (t - p.0) / (newer.0 - p.0).max(1e-5);
                return p.1 + (newer.1 - p.1) * k.clamp(0.0, 1.0);
            }
            newer = p;
        }
        newer.1
    }

    pub fn pose(&self) -> Pose {
        // the spine: each part heads where the head did a moment before
        let mut spine = [[0.0; 4]; NODES];
        let (mut x, mut d) = (0.0, 0.0);
        let step = NODE_STEP * LENGTH;
        let mut last = 0.0;
        for (i, n) in spine.iter_mut().enumerate() {
            let u = NODE_FROM + i as f32 * NODE_STEP;
            let h = self.heading(FOLLOW * (u - 0.18).max(0.0));
            if i > 0 {
                let mid = (h + last) / 2.0;
                x -= mid.cos() * step;
                d += mid.sin() * step;
            }
            last = h;
            *n = [x, d, h.cos(), h.sin()];
        }
        // about the body's middle
        let at = (0.5 - NODE_FROM) / NODE_STEP;
        let (i, k) = (at as usize, at.fract());
        let mid = [0, 1].map(|c| spine[i][c] + (spine[i + 1][c] - spine[i][c]) * k);
        for n in &mut spine {
            n[0] -= mid[0];
            n[1] -= mid[1];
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
            fins: [fin(0), fin(1)],
            eyes: [self.eyes[0].at[0], self.eyes[0].at[1], self.eyes[1].at[0], self.eyes[1].at[1]],
            life: [gill, mouth, self.fold.x, self.flare],
            wave: [self.tail, self.reach, self.drift, self.swing.x],
            body: [self.pitch.x, 0.10 + 0.26 * side * side, 0.75 - 0.2 * self.flare, NODE_FROM],
        }
    }

    /// For the shader: [centre x, centre y, size, 0], [behind the fern, behind the lantern,
    /// bubbles in the nest, how far those just blown have risen], [its mouth x, y, the nest x, y],
    /// [0, depth 0 front..1 back, velocity x, y]
    pub fn params(&self) -> [[f32; 4]; 4] {
        let r = LENGTH * 0.5 * self.size();
        let mouth = [self.pos[0] + r * self.yaw.x.cos() * self.pitch.x.cos(), self.pos[1] + r * self.pitch.x.sin()];
        [
            [self.pos[0], self.pos[1], self.size(), 0.0],
            [self.hidden[0], self.hidden[1], self.nest, self.puff],
            [mouth[0], mouth[1], NEST[0] * ASPECT, NEST[1]],
            [0.0, self.z, self.vel[0], self.vel[1]],
        ]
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
            let view = Betta::view(aspect);
            let (mut moved, mut nested) = (0.0f32, 0.0f32);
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
                assert!(b.yaw.x > -1.6 && b.yaw.x < PI + 1.6, "yaw {}", b.yaw.x);
                if step < 5000 {
                    nested = nested.max(b.nest);
                    moved += b.vel[0].abs() / 30.0;
                }
                if step == 9999 {
                    assert!(b.flare > 0.9);
                }
            }
            assert!(view[3] < SURFACE || nested > 18.0, "no nest: {nested}");
            assert!(aspect < 1.0 || moved > 5.0, "hardly moved: {moved}");
        }
    }
}
