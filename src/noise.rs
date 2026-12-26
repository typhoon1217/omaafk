//! 주기적으로 이어지는 부드러운 값 노이즈 텍스처 (0~1).

pub struct Noise {
    pub size: usize,
    data: Vec<f32>,
}

impl Noise {
    /// `base`: 가장 굵은 겹의 격자 수. 그 2·4·8배 겹을 더한다.
    pub fn new(size: usize, base: usize, rng: &mut fastrand::Rng) -> Self {
        let mut data = vec![0.0f32; size * size];
        let mut total = 0.0;
        for (cells, amp) in [(base, 1.0f32), (base * 2, 0.55), (base * 4, 0.3), (base * 8, 0.15)] {
            let grid: Vec<f32> = (0..cells * cells).map(|_| rng.f32()).collect();
            let g = |x: usize, y: usize| grid[(y % cells) * cells + (x % cells)];
            for y in 0..size {
                let v = y as f32 * cells as f32 / size as f32;
                let (y0, fy) = (v as usize, smooth(v.fract()));
                for x in 0..size {
                    let u = x as f32 * cells as f32 / size as f32;
                    let (x0, fx) = (u as usize, smooth(u.fract()));
                    let top = lerp(g(x0, y0), g(x0 + 1, y0), fx);
                    let bot = lerp(g(x0, y0 + 1), g(x0 + 1, y0 + 1), fx);
                    data[y * size + x] += amp * lerp(top, bot, fy);
                }
            }
            total += amp;
        }
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for v in &mut data {
            *v /= total;
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        for v in &mut data {
            *v = (*v - lo) / (hi - lo);
        }
        Noise { size, data }
    }

    /// 정수 좌표로 읽는다. 범위를 넘으면 감싼다.
    #[inline]
    pub fn at(&self, x: i64, y: i64) -> f32 {
        let s = self.size as i64;
        self.data[(y.rem_euclid(s) * s + x.rem_euclid(s)) as usize]
    }
}

#[inline]
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
