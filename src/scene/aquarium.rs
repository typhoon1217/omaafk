//! 어항: 물빛 배경, 흔들리는 수초, 올라가는 기포, 헤엄치는 물고기.
//!
//! herdr 에이전트가 있으면 에이전트 하나가 물고기 한 마리가 된다.
//! working 은 빠르게, idle 은 느긋하게 헤엄치고, done 은 금빛,
//! blocked 는 수면으로 올라와 뻐끔거린다 (손이 필요하다는 뜻).

use super::Scene;
use crate::canvas::{Canvas, Rgb};
use crate::status::Summary;

// 오른쪽을 보는 물고기. 왼쪽 그림은 거울처럼 뒤집어 만든다.
const FISH: &[&str] = &["><>", "><(((°>", "><((('>", ">=)°>", "><)))°>", "}<(°>"];

const COLORS: &[Rgb] = &[
    Rgb(255, 140, 60),
    Rgb(120, 200, 255),
    Rgb(255, 210, 90),
    Rgb(200, 130, 255),
    Rgb(120, 255, 180),
    Rgb(255, 120, 150),
];

#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Calm,
    Busy,
    Done,
    Blocked,
}

struct Fish {
    x: f32,
    y: f32,
    vx: f32,
    phase: f32,
    kind: usize,
    color: Rgb,
    mood: Mood,
    home_y: f32,
}

struct Bubble {
    x: f32,
    y: f32,
    phase: f32,
}

struct Weed {
    x: usize,
    height: usize,
    phase: f32,
    color: Rgb,
}

pub struct Aquarium {
    rng: fastrand::Rng,
    t: f32,
    w: usize,
    h: usize,
    floor: usize,
    fish: Vec<Fish>,
    bubbles: Vec<Bubble>,
    weeds: Vec<Weed>,
    summary: Summary,
    sand: Vec<char>,
}

fn mirror(s: &str) -> String {
    s.chars()
        .rev()
        .map(|c| match c {
            '>' => '<',
            '<' => '>',
            '(' => ')',
            ')' => '(',
            '{' => '}',
            '}' => '{',
            '/' => '\\',
            '\\' => '/',
            c => c,
        })
        .collect()
}

impl Aquarium {
    pub fn new() -> Self {
        Aquarium {
            rng: fastrand::Rng::new(),
            t: 0.0,
            w: 0,
            h: 0,
            floor: 1,
            fish: vec![],
            bubbles: vec![],
            weeds: vec![],
            summary: Summary::default(),
            sand: vec![],
        }
    }

    fn water_rows(&self) -> usize {
        self.h - self.floor
    }

    fn new_fish(&mut self, mood: Mood) -> Fish {
        let wr = self.water_rows() as f32;
        let kind = self.rng.usize(..FISH.len());
        let dir = if self.rng.bool() { 1.0 } else { -1.0 };
        let y = 2.0 + self.rng.f32() * (wr - 4.0).max(1.0);
        Fish {
            x: self.rng.f32() * self.w as f32,
            y,
            vx: dir * (2.0 + self.rng.f32() * 4.0),
            phase: self.rng.f32() * std::f32::consts::TAU,
            kind,
            color: COLORS[self.rng.usize(..COLORS.len())],
            mood,
            home_y: y,
        }
    }

    /// herdr 상태에 맞춰 물고기 무리를 맞춘다. 에이전트가 없으면 기본 여섯 마리.
    fn sync_fish(&mut self) {
        let s = self.summary;
        let mut want: Vec<Mood> = Vec::new();
        want.extend(std::iter::repeat_n(Mood::Blocked, s.blocked));
        want.extend(std::iter::repeat_n(Mood::Busy, s.working));
        want.extend(std::iter::repeat_n(Mood::Done, s.done));
        want.extend(std::iter::repeat_n(Mood::Calm, s.idle));
        if want.is_empty() {
            want = vec![Mood::Calm; 6];
        }
        want.truncate(40);
        while self.fish.len() < want.len() {
            let f = self.new_fish(Mood::Calm);
            self.fish.push(f);
        }
        self.fish.truncate(want.len());
        for (f, m) in self.fish.iter_mut().zip(want) {
            f.mood = m;
        }
    }
}

impl Scene for Aquarium {
    fn base_floor(&self, h: usize) -> usize {
        ((h as f32 / 12.0).round() as usize).max(2)
    }

    fn resize(&mut self, w: usize, h: usize, floor: usize) {
        let first = self.w == 0;
        self.w = w.max(20);
        self.h = h.max(10);
        self.floor = floor.clamp(1, self.h / 3);
        let wr = self.water_rows();
        // 수초: 바닥에서 자란다
        let mut rng = fastrand::Rng::with_seed(11);
        self.weeds = (0..(self.w / 9).max(3))
            .map(|_| Weed {
                x: rng.usize(..self.w),
                height: rng.usize(wr / 5..(wr / 2).max(wr / 5 + 1)),
                phase: rng.f32() * std::f32::consts::TAU,
                color: Rgb(40 + rng.u8(..40), 150 + rng.u8(..80), 70 + rng.u8(..40)),
            })
            .collect();
        self.sand =
            (0..self.w * self.floor).map(|_| *rng.choice(&['.', ',', ':', '.', ' ', '\'', '.']).unwrap()).collect();
        if first {
            self.sync_fish();
        }
        for f in &mut self.fish {
            f.x = f.x.min(self.w as f32 - 1.0);
            f.home_y = f.home_y.min(wr as f32 - 2.0).max(1.0);
        }
    }

    fn set_status(&mut self, s: &Summary) {
        if *s != self.summary || self.fish.is_empty() {
            self.summary = *s;
            self.sync_fish();
        }
    }

    fn step(&mut self, dt: f32) {
        self.t += dt;
        let (w, wr, t) = (self.w as f32, self.water_rows() as f32, self.t);
        for f in &mut self.fish {
            let speed = match f.mood {
                Mood::Busy => 2.2,
                Mood::Blocked => 0.4,
                _ => 1.0,
            };
            f.x += f.vx * speed * dt;
            let len = FISH[f.kind].chars().count() as f32;
            if f.x < -len {
                f.vx = f.vx.abs();
            } else if f.x > w {
                f.vx = -f.vx.abs();
            }
            // blocked 는 수면으로, 나머지는 자기 깊이에서 살랑살랑
            let target = if f.mood == Mood::Blocked { 1.0 } else { f.home_y + (t * 0.6 + f.phase).sin() * 1.5 };
            f.y += (target - f.y) * (dt * 1.5).min(1.0);
            f.y = f.y.clamp(0.0, wr - 1.0);
        }
        // 기포
        if self.rng.f32() < dt * (self.w as f32 / 25.0) {
            self.bubbles.push(Bubble {
                x: self.rng.f32() * w,
                y: wr - 1.0,
                phase: self.rng.f32() * std::f32::consts::TAU,
            });
        }
        for f in &self.fish {
            // 수면의 blocked 물고기는 뻐끔뻐끔 기포를 낸다
            if f.mood == Mood::Blocked && self.rng.f32() < dt * 1.5 {
                let mouth = if f.vx > 0.0 { f.x + FISH[f.kind].chars().count() as f32 } else { f.x - 1.0 };
                self.bubbles.push(Bubble { x: mouth, y: f.y, phase: 0.0 });
            }
        }
        for b in &mut self.bubbles {
            b.y -= dt * 3.5;
            b.x += (t * 2.0 + b.phase).sin() * dt * 0.8;
        }
        self.bubbles.retain(|b| b.y > 0.0);
        if self.bubbles.len() > 150 {
            self.bubbles.remove(0);
        }
    }

    fn render(&mut self, c: &mut Canvas) {
        let (w, h, wr, t) = (self.w, self.h, self.water_rows(), self.t);
        // 물: 위는 밝고 아래로 깊어진다. 천천히 움직이는 빛줄기
        for y in 0..wr {
            let depth = y as f32 / wr as f32;
            let base = Rgb(12, 52, 88).lerp(Rgb(2, 12, 30), depth);
            for x in 0..w {
                let ray = ((x as f32 * 0.07 - y as f32 * 0.04 + t * 0.15).sin() * 0.5 + 0.5).powi(6);
                let col = base.lerp(Rgb(40, 110, 150), ray * 0.35 * (1.0 - depth));
                c.set_bg(x, y, col);
            }
        }
        // 수면 물결
        for x in 0..w {
            let ch = if ((x as f32 * 0.5 + t * 1.5).sin()) > 0.3 { '~' } else { '-' };
            c.set(x, 0, ch, Rgb(110, 190, 230));
        }
        // 모래 바닥
        for r in 0..self.floor {
            for x in 0..w {
                let y = wr + r;
                c.set_bg(x, y, Rgb(70, 58, 36).lerp(Rgb(40, 32, 20), r as f32 / self.floor as f32));
                c.set(x, y, self.sand[r * w + x], Rgb(150, 130, 90));
            }
        }
        // 수초
        for weed in &self.weeds {
            for k in 0..weed.height {
                let y = wr as i32 - 1 - k as i32;
                if y < 1 {
                    break;
                }
                let sway = ((t * 0.9 + weed.phase + k as f32 * 0.35).sin() * (k as f32 * 0.12)).round() as i32;
                let ch = if (k + (t * 1.2) as usize).is_multiple_of(2) { '(' } else { ')' };
                let x = weed.x as i32 + sway;
                if x >= 0 {
                    c.set(x as usize, y as usize, ch, weed.color.scale(0.75 + 0.25 * (k as f32 / weed.height as f32)));
                }
            }
        }
        // 기포
        for b in &self.bubbles {
            let (x, y) = (b.x as i32, b.y as i32);
            if x >= 0 && y >= 1 && (y as usize) < wr {
                let ch = if b.y < wr as f32 * 0.3 {
                    'O'
                } else if b.y < wr as f32 * 0.7 {
                    'o'
                } else {
                    '.'
                };
                c.set(x as usize, y as usize, ch, Rgb(170, 220, 255));
            }
        }
        // 물고기
        for f in &self.fish {
            let art = if f.vx > 0.0 { FISH[f.kind].to_owned() } else { mirror(FISH[f.kind]) };
            let color = match f.mood {
                Mood::Done => Rgb(255, 215, 80),
                Mood::Blocked => {
                    if (t * 3.0).sin() > 0.0 {
                        Rgb(255, 90, 80)
                    } else {
                        Rgb(255, 170, 160)
                    }
                }
                _ => f.color,
            };
            c.sprite(f.x as i32, f.y as i32, &[art.as_str()], color, ' ');
        }
        let _ = h;
    }
}
