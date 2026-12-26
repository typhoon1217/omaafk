//! 강아지: 밤 들판에서 herdr 상태에 따라 다르게 지낸다.
//!
//!   blocked 가 있으면   화면 가운데로 와서 앉아 짖는다 (손이 필요해요!)
//!   working 이 있으면   공을 쫓아 뛰어다닌다 (일이 많을수록 빨리)
//!   done 만 남았으면    앉아서 꼬리를 흔든다
//!   아무것도 없으면     웅크리고 잔다

use super::Scene;
use crate::canvas::{Canvas, Rgb};
use crate::status::Summary;

const RUN_R: [&[&str]; 2] = [
    &[r"             __  ", r" ~__________/ o\_", r"  (           __>", r"   \__  ____  /  ", r"     /_/    \_\  "],
    &[r"             __  ", r" -__________/ o\_", r"  (           __>", r"   \__  ____  /  ", r"      \_\  /_/   "],
];

const SIT_R: [&[&str]; 2] = [
    &[r"        __  ", r"       / o\_", r"      |   _>", r" ~____/  |  ", r"(______/_|  "],
    &[r"        __  ", r"       / o\_", r"      |   _>", r" -____/  |  ", r"(______/_|  "],
];

const SLEEP: &[&str] = &[r"    ____________   ", r"  _/  -   ___   \_ ", r" (___(___/   \____)"];

const DOG: Rgb = Rgb(225, 185, 135);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Sleep,
    Run,
    Wag,
    Bark,
}

pub struct Pet {
    t: f32,
    w: usize,
    h: usize,
    floor: usize,
    x: f32,
    dir: f32,
    ball: f32,
    ball_v: f32,
    summary: Summary,
    stars: Vec<(usize, usize, f32)>,
    grass: Vec<char>,
}

fn mirror_line(s: &str) -> String {
    s.chars()
        .rev()
        .map(|c| match c {
            '>' => '<',
            '<' => '>',
            '(' => ')',
            ')' => '(',
            '/' => '\\',
            '\\' => '/',
            c => c,
        })
        .collect()
}

impl Pet {
    pub fn new() -> Self {
        Pet {
            t: 0.0,
            w: 0,
            h: 0,
            floor: 2,
            x: 10.0,
            dir: 1.0,
            ball: 30.0,
            ball_v: 14.0,
            summary: Summary::default(),
            stars: vec![],
            grass: vec![],
        }
    }

    fn act(&self) -> Act {
        let s = self.summary;
        if s.blocked > 0 {
            Act::Bark
        } else if s.working > 0 {
            Act::Run
        } else if s.done > 0 {
            Act::Wag
        } else {
            Act::Sleep
        }
    }

    fn ground(&self) -> usize {
        self.h - self.floor
    }
}

impl Scene for Pet {
    fn base_floor(&self, h: usize) -> usize {
        ((h as f32 / 12.0).round() as usize).max(2)
    }

    fn resize(&mut self, w: usize, h: usize, floor: usize) {
        self.w = w.max(30);
        self.h = h.max(12);
        self.floor = floor.clamp(1, self.h / 3);
        let mut rng = fastrand::Rng::with_seed(5);
        self.stars = (0..self.w * self.h / 90)
            .map(|_| {
                (rng.usize(..self.w), rng.usize(..(self.ground() * 2 / 3).max(1)), rng.f32() * std::f32::consts::TAU)
            })
            .collect();
        self.grass =
            (0..self.w * self.floor).map(|_| *rng.choice(&[',', '\'', '"', '.', ' ', ';', '`']).unwrap()).collect();
        self.x = self.x.min(self.w as f32 - 20.0).max(0.0);
    }

    fn set_status(&mut self, s: &Summary) {
        self.summary = *s;
    }

    fn step(&mut self, dt: f32) {
        self.t += dt;
        let w = self.w as f32;
        match self.act() {
            Act::Run => {
                // 공이 굴러가고, 강아지가 쫓아간다
                let speed = 1.0 + 0.25 * (self.summary.working.min(6) as f32);
                self.ball += self.ball_v * speed * dt;
                if self.ball < 2.0 || self.ball > w - 3.0 {
                    self.ball_v = -self.ball_v;
                    self.ball = self.ball.clamp(2.0, w - 3.0);
                }
                let target = self.ball - 8.0;
                let d = target - self.x;
                if d.abs() > 1.0 {
                    self.dir = d.signum();
                    self.x += self.dir * (16.0 * speed).min(d.abs() / dt.max(1e-3)) * dt;
                }
            }
            Act::Bark | Act::Wag => {
                // 가운데로 와서 앉는다
                let target = w / 2.0 - 6.0;
                let d = target - self.x;
                if d.abs() > 0.5 {
                    self.dir = d.signum();
                    self.x += self.dir * 12.0 * dt;
                }
            }
            Act::Sleep => {}
        }
    }

    fn render(&mut self, c: &mut Canvas) {
        let (w, t, ground) = (self.w, self.t, self.ground());
        // 밤하늘
        for y in 0..ground {
            let col = Rgb(6, 8, 22).lerp(Rgb(16, 22, 48), y as f32 / ground as f32);
            for x in 0..w {
                c.set_bg(x, y, col);
            }
        }
        for &(x, y, ph) in &self.stars {
            let b = 0.4 + 0.4 * (t * 0.7 + ph).sin();
            if b > 0.2 {
                let v = (90.0 + 120.0 * b) as u8;
                c.set(x, y, if b > 0.7 { '*' } else { '.' }, Rgb(v, v, v.saturating_add(20)));
            }
        }
        // 달
        let mx = w as i32 - 14;
        c.sprite(mx, 2, &[r"  _..._ ", r".:::::::.", r":::::::::", r"`:::::::'", r"  `':'` "], Rgb(240, 230, 190), ' ');
        // 풀밭
        for r in 0..self.floor {
            for x in 0..w {
                let y = ground + r;
                c.set_bg(x, y, Rgb(18, 40, 18).lerp(Rgb(8, 20, 8), r as f32 / self.floor as f32));
                c.set(x, y, self.grass[r * w + x], Rgb(70, 140, 60));
            }
        }

        let act = self.act();
        let frame = ((t * if act == Act::Run { 8.0 } else { 3.0 }) as usize) % 2;
        let art: &[&str] = match act {
            Act::Run => RUN_R[frame],
            Act::Bark | Act::Wag => SIT_R[frame],
            Act::Sleep => SLEEP,
        };
        let lines: Vec<String> = if self.dir < 0.0 && act != Act::Sleep {
            art.iter().map(|l| mirror_line(l)).collect()
        } else {
            art.iter().map(|l| l.to_string()).collect()
        };
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let top = ground as i32 - refs.len() as i32;
        c.sprite(self.x as i32, top, &refs, DOG, ' ');

        match act {
            Act::Run => {
                // 통통 튀는 공
                let bounce = ((t * 6.0).sin().abs() * 2.0) as i32;
                c.sprite(self.ball as i32, ground as i32 - 1 - bounce, &["o"], Rgb(255, 90, 80), ' ');
            }
            Act::Sleep => {
                // z Z z 가 떠오른다
                for k in 0..3 {
                    let p = (t * 0.5 + k as f32 / 3.0) % 1.0;
                    let zx = self.x as i32 + 15 + (p * 4.0) as i32;
                    let zy = top - 1 - (p * 4.0) as i32;
                    let ch = if k == 1 { 'Z' } else { 'z' };
                    c.sprite(zx, zy, &[&ch.to_string()], Rgb(180, 190, 230).scale(1.0 - p * 0.6), ' ');
                }
            }
            Act::Bark => {
                // 말풍선: 손이 필요한 작업 수
                if (t * 1.2).fract() < 0.6 {
                    let msg = format!(" WOOF! {} blocked ", self.summary.blocked);
                    let bw = msg.chars().count();
                    let bx = self.x as i32 + if self.dir > 0.0 { 8 } else { -(bw as i32) + 4 };
                    let by = top - 3;
                    let border = format!("+{}+", "-".repeat(bw));
                    let body = format!("|{msg}|");
                    c.sprite(bx, by, &[&border, &body, &border], Rgb(255, 120, 100), '\0');
                }
            }
            Act::Wag => {
                c.sprite(self.x as i32 + 13, top - 1, &["♥"], Rgb(255, 120, 150), ' ');
            }
        }
    }
}
