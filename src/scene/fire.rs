//! 벽난로: 화면 전체가 아래 숯불층에서부터 타오른다.
//!
//! 열이 한 줄씩 위로 번지며 식는 셀 방식(doom fire)에, 자리마다 식는 속도를
//! 다르게 줘서 키 큰 불꽃 혀가 생기고 천천히 옮겨 다니게 했다.
//! 화면에 보이는 불은 시뮬레이션을 천천히 따라가서(지수 이동 평균) 지글거리지 않는다.

use super::Scene;
use crate::canvas::{Canvas, Rgb};
use crate::noise::Noise;

const RAMP: &[char] = &[' ', '.', ',', ':', ';', '-', '~', '=', '+', '*', 'x', 'X', '%', '#', '&', '@'];
const COAL: &[char] = &['%', '#', '&', '@'];
const T: i64 = 512;

// 열(0~1) → 색. 검정 → 짙은 빨강 → 주황 → 노랑 → 흰빛
const PALETTE: &[(f32, Rgb)] = &[
    (0.00, Rgb(0, 0, 0)),
    (0.10, Rgb(50, 4, 2)),
    (0.25, Rgb(140, 18, 4)),
    (0.42, Rgb(215, 55, 6)),
    (0.60, Rgb(255, 120, 14)),
    (0.78, Rgb(255, 185, 45)),
    (0.92, Rgb(255, 230, 120)),
    (1.00, Rgb(255, 250, 220)),
];

fn palette(t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    for w in PALETTE.windows(2) {
        let ((p0, c0), (p1, c1)) = (w[0], w[1]);
        if t <= p1 {
            let k = (t - p0) / (p1 - p0);
            let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k) as u8;
            return Rgb(m(c0.0, c1.0), m(c0.1, c1.1), m(c0.2, c1.2));
        }
    }
    PALETTE[PALETTE.len() - 1].1
}

struct Ember {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
}

pub struct Fire {
    rng: fastrand::Rng,
    tongue: Noise, // 식는 속도의 자리별 차이 (불꽃 혀)
    ripple: Noise, // 숯불 무늬
    slow: Noise,   // 열원 세기의 느린 변화
    fire_lut: Vec<Rgb>,
    coal_lut: Vec<Rgb>,
    t: f32,
    w: usize,
    h: usize,
    fh: usize, // 불꽃 영역 높이 (= h - floor)
    floor: usize,
    heat: Vec<f32>, // (fh + 1) × w, 마지막 줄이 열원
    disp: Vec<f32>, // fh × w, 화면에 보이는 불
    disp_ready: bool,
    dither: Vec<f32>, // 고정 무늬: 글자 고를 때만 더해 줄무늬를 깬다
    ix: Vec<i64>,
    ix_slow: Vec<i64>,
    embers: Vec<Ember>,
    substeps: usize,
    boost: f32, // 작업량에 따른 불꽃 키 (천천히 따라간다)
    boost_target: f32,
    alert: bool, // blocked 가 있으면 숯불이 천천히 맥박친다
}

impl Fire {
    pub fn new() -> Self {
        let mut rng = fastrand::Rng::new();
        let tongue = Noise::new(T as usize, 8, &mut rng);
        let ripple = Noise::new(T as usize, 16, &mut rng);
        let slow = Noise::new(T as usize, 4, &mut rng);
        let fire_lut = (0..256).map(|i| palette(i as f32 / 255.0)).collect();
        let coal_lut = (0..256)
            .map(|i| {
                let k = i as f32 / 255.0;
                let m = |a: f32, b: f32| (a + (b - a) * k) as u8;
                Rgb(m(90.0, 255.0), m(10.0, 120.0), m(2.0, 25.0))
            })
            .collect();
        let t = rng.f32() * 100.0;
        Fire {
            rng,
            tongue,
            ripple,
            slow,
            fire_lut,
            coal_lut,
            t,
            w: 0,
            h: 0,
            fh: 0,
            floor: 0,
            heat: vec![],
            disp: vec![],
            disp_ready: false,
            dither: vec![],
            ix: vec![],
            ix_slow: vec![],
            embers: vec![],
            substeps: 1,
            boost: 1.0,
            boost_target: 1.0,
            alert: false,
        }
    }

    fn spread(&mut self, t: f32) {
        let (w, fh) = (self.w, self.fh);
        let ti = |k: f32| (t * k) as i64;
        // 열원: 자리마다 세기가 천천히 오르내린다
        let src_row = fh * w;
        for x in 0..w {
            let s = self.slow.at(self.ix_slow[x] + ti(3.0), ti(6.0));
            self.heat[src_row + x] = (0.5 + 0.6 * s + self.rng.f32() * 0.06).min(1.25);
        }
        let md = 1.0 / (0.9 * fh as f32 * self.boost); // 평균 식는 양: 불꽃 혀가 화면 위쪽까지 닿을 만큼
        let wind = 0.15 * (t * 0.37).sin();
        // 자리마다 식는 속도가 다르다 → 키 큰 불꽃 혀와 낮은 곳
        let lane: Vec<f32> = (0..w)
            .map(|x| {
                let l = self.tongue.at(self.ix[x] * 8 / 5 + ti(2.0), ti(5.0));
                md * (0.35 + 1.5 * l.powf(1.5))
            })
            .collect();
        for y in (1..=fh).rev() {
            let (below, here) = (y * w, (y - 1) * w);
            for (x, lane_x) in lane.iter().enumerate() {
                let shift = (self.rng.f32() * 3.0 - 1.0 + wind).floor() as i64; // -1, 0, +1
                let dst = (x as i64 + shift).clamp(0, w as i64 - 1) as usize;
                let dec = lane_x * (0.55 + self.rng.f32() * 0.9);
                self.heat[here + dst] = (self.heat[below + x] - dec).max(0.0);
            }
            // 옆 칸과 살짝 섞어서 자글자글한 점 대신 덩어리진 불꽃으로
            let mut prev = self.heat[here];
            for x in 1..w - 1 {
                let cur = self.heat[here + x];
                self.heat[here + x] = cur * 0.7 + (prev + self.heat[here + x + 1]) * 0.15;
                prev = cur;
            }
        }
    }
}

impl Scene for Fire {
    fn base_floor(&self, h: usize) -> usize {
        ((h as f32 / 14.0).round() as usize).max(1)
    }

    fn resize(&mut self, w: usize, h: usize, floor: usize) {
        let (w, h) = (w.max(20), h.max(8));
        let floor = floor.min(h / 3).max(1);
        let fh = h - floor;
        // 크기만 같고 바닥 줄 수만 바뀌면 타던 불을 바닥에 맞춰 옮긴다
        let old = if self.w == w && !self.heat.is_empty() { Some(std::mem::take(&mut self.heat)) } else { None };
        self.w = w;
        self.h = h;
        self.floor = floor;
        self.fh = fh;
        self.heat = vec![0.0; (fh + 1) * w];
        if let Some(old) = &old {
            let keep = old.len().min(self.heat.len());
            let n = self.heat.len();
            self.heat[n - keep..].copy_from_slice(&old[old.len() - keep..]);
        }
        self.disp = vec![0.0; fh * w];
        self.disp_ready = false;
        let mut drng = fastrand::Rng::with_seed(3);
        self.dither = (0..fh * w).map(|_| (drng.f32() - 0.5) * 0.08).collect();
        self.ix = (0..w).map(|x| (x as f32 * 64.0 / 11.0) as i64).collect();
        self.ix_slow = (0..w).map(|x| (x as f32 * 64.0 / 30.0) as i64).collect();
        self.substeps = ((fh as f32 / 22.0).round() as usize).max(1);
        if old.is_none() {
            self.embers.clear();
            for _ in 0..fh * 2 {
                self.spread(0.0); // 처음부터 타오르는 상태로
            }
        }
    }

    fn set_status(&mut self, s: &crate::status::Summary) {
        // 일하는 에이전트가 많을수록 불꽃이 높아진다 (없으면 조금 낮은 잔불)
        self.boost_target = if s.total() == 0 { 1.0 } else { (0.82 + 0.07 * s.working as f32).min(1.2) };
        self.alert = s.blocked > 0;
    }

    fn step(&mut self, dt: f32) {
        self.t += dt;
        let t = self.t;
        self.boost += (self.boost_target - self.boost) * (dt * 0.3).min(1.0);
        for _ in 0..self.substeps {
            self.spread(t);
        }
        // 불씨: 위로 날아오르다 사라진다
        let spawn = self.w as f32 / 200.0;
        let mut n = spawn.floor() as usize + (self.rng.f32() < spawn.fract()) as usize;
        while n > 0 {
            self.embers.push(Ember {
                x: self.rng.f32() * self.w as f32,
                y: self.h as f32 * (0.35 + self.rng.f32() * 0.25),
                vx: self.rng.f32() - 0.5,
                vy: 5.0 + self.rng.f32() * 6.0,
                life: 1.0,
            });
            n -= 1;
        }
        let (w, rng) = (self.w as f32, &mut self.rng);
        self.embers.retain_mut(|e| {
            e.x += (e.vx + (t * 3.0 + e.y).sin() * 0.7) * dt * 3.0;
            e.y -= e.vy * dt;
            e.life -= dt * (0.25 + rng.f32() * 0.3);
            e.life > 0.0 && e.y > 0.0 && e.x >= 0.0 && e.x < w
        });
        if self.embers.len() > 200 {
            let extra = self.embers.len() - 200;
            self.embers.drain(..extra);
        }
    }

    fn render(&mut self, c: &mut Canvas) {
        let (w, fh) = (self.w, self.fh);
        let nr = (RAMP.len() - 1) as f32;
        // 화면에 보이는 불은 시뮬레이션을 천천히 따라간다
        for i in 0..fh * w {
            let target = self.heat[i];
            self.disp[i] = if self.disp_ready { self.disp[i] * 0.72 + target * 0.28 } else { target };
        }
        self.disp_ready = true;
        for y in 0..fh {
            for x in 0..w {
                let i = y * w + x;
                let v = (self.disp[i] * 0.92).clamp(0.0, 1.0);
                if v < 0.07 {
                    c.set(x, y, ' ', Rgb::BLACK);
                    continue;
                }
                let ci = (((v + self.dither[i]) * nr * 1.05) as usize + 1).clamp(1, RAMP.len() - 1);
                c.set(x, y, RAMP[ci], self.fire_lut[(v * 255.0) as usize]);
            }
        }
        // 숯불층: 붉게 숨쉰다
        let ti = (self.t * 3.0) as i64;
        for r in 0..self.floor {
            for x in 0..w {
                let mut v = 0.45 + 0.55 * self.ripple.at(self.ix[x] * 3 + 97, r as i64 * 9 + ti);
                if self.alert {
                    v *= 0.8 + 0.2 * (self.t * 2.0).sin().abs(); // 손이 필요한 작업: 숯불이 맥박친다
                }
                let ch = COAL[((v * 4.0) as usize).min(3)];
                c.set(x, fh + r, ch, self.coal_lut[((v * 255.0) as usize).min(255)]);
            }
        }
        // 불씨 (어두운 칸 위에만)
        for e in &self.embers {
            let (x, y) = (e.x as usize, e.y as usize);
            if y < fh && x < w && matches!(c.get(x, y).ch, ' ' | '.' | ',' | ':') {
                let ch = if e.life > 0.7 {
                    '*'
                } else if e.life > 0.4 {
                    '+'
                } else {
                    '.'
                };
                c.set(x, y, ch, Rgb(255, (110.0 + 110.0 * e.life) as u8, (40.0 * e.life) as u8));
            }
        }
    }
}
