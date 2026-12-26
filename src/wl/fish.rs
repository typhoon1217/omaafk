//! The betta's body as a mesh, built once from its picture: a rounded body with a left and a
//! right side, thin fins round it, and two breast fins of their own. fish.wgsl moves it.
//!
//! Lengths are in units of the picture's pixels (2304x1728) times K.

const K: f32 = 0.6394;
const IW: f32 = 2304.0 * K;
const IH: f32 = 1728.0 * K;
const STEP: f32 = 8.0;
const SNOUT_X: f32 = 2042.0 * K;
const TAIL_X: f32 = 860.0 * K;
const AXIS_Y: f32 = 745.0 * K;
/// The body's outline in the picture; what is outside it is fin
const BODY: [[f32; 2]; 40] = [
    [2042.0, 734.0],
    [2030.0, 718.0],
    [2010.0, 703.0],
    [1990.0, 698.0],
    [1960.0, 686.0],
    [1920.0, 669.0],
    [1880.0, 650.0],
    [1840.0, 632.0],
    [1800.0, 616.0],
    [1760.0, 599.0],
    [1720.0, 584.0],
    [1680.0, 571.0],
    [1640.0, 560.0],
    [1600.0, 551.0],
    [1520.0, 536.0],
    [1440.0, 534.0],
    [1340.0, 533.0],
    [1250.0, 535.0],
    [1180.0, 552.0],
    [1110.0, 588.0],
    [1000.0, 640.0],
    [900.0, 690.0],
    [865.0, 722.0],
    [850.0, 768.0],
    [862.0, 820.0],
    [900.0, 848.0],
    [960.0, 864.0],
    [1100.0, 890.0],
    [1250.0, 907.0],
    [1400.0, 932.0],
    [1500.0, 950.0],
    [1600.0, 960.0],
    [1690.0, 952.0],
    [1760.0, 929.0],
    [1800.0, 915.0],
    [1850.0, 899.0],
    [1910.0, 874.0],
    [1970.0, 832.0],
    [2000.0, 804.0],
    [2030.0, 768.0],
];
/// Ahead of this there is no fin along the back
const BROW_X: f32 = 1345.0 * K;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// Body: x, y at rest, how far out in the fins (0..1), half the body's thickness here.
    /// Breast fin: along it from the root, across it, how far out (0..1), 0
    pub at: [f32; 4],
    /// The thickness's slope in x and y; the side, -1 left or 1 right; 0 body, 1 breast fin
    pub more: [f32; 4],
    pub uv: [f32; 2],
    /// Where on the body's outline this bit of fin springs from; the body itself: here
    pub root: [f32; 2],
}

pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// Index ranges: left side with the fins, right side, left breast fin, right breast fin
    pub parts: [std::ops::Range<u32>; 4],
}

/// Builds the mesh; `alpha` tells how solid the picture is at a uv
pub fn mesh(alpha: impl Fn(f32, f32) -> f32) -> Mesh {
    // the outline with its corners rounded off
    let mut body: Vec<[f32; 2]> = BODY.iter().map(|p| [p[0] * K, p[1] * K]).collect();
    for _ in 0..3 {
        body = (0..body.len())
            .flat_map(|i| {
                let (a, b) = (body[i], body[(i + 1) % body.len()]);
                let at = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                [at(0.25), at(0.75)]
            })
            .collect();
    }
    let edges: Vec<([f32; 2], [f32; 2])> = (0..body.len()).map(|i| (body[i], body[(i + 1) % body.len()])).collect();
    let crossings = |x: f32| {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for (a, b) in &edges {
            if (a[0] > x) != (b[0] > x) {
                let y = a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]);
                (lo, hi) = (lo.min(y), hi.max(y));
            }
        }
        (lo, hi)
    };
    // half the thickness: an ellipse between back and belly, thinning toward the tail
    let thick = |x: f32, y: f32| {
        let (lo, hi) = crossings(x);
        if y <= lo || y >= hi {
            return 0.0;
        }
        let half = (hi - lo) / 2.0;
        let v = (y - (hi + lo) / 2.0) / half;
        let u = (SNOUT_X - x) / (SNOUT_X - TAIL_X);
        half * 0.52 * (1.0 - v * v).sqrt() * ((1.02 - u) / 0.45).clamp(0.0, 1.0).powf(0.7)
    };

    let (nx, ny) = ((IW / STEP) as usize, (IH / STEP) as usize);
    let mut vertices = Vec::with_capacity(nx * ny * 2);
    let (mut inside, mut brow) = (vec![false; nx * ny], vec![false; nx * ny]);
    for j in 0..ny {
        for i in 0..nx {
            let (mut x, mut y) = (i as f32 * STEP, j as f32 * STEP);
            let (mut dist, mut near, mut inn) = (f32::MAX, [x, y], false);
            for (a, b) in &edges {
                let e = [b[0] - a[0], b[1] - a[1]];
                let t = (((x - a[0]) * e[0] + (y - a[1]) * e[1]) / (e[0] * e[0] + e[1] * e[1])).clamp(0.0, 1.0);
                let p = [a[0] + t * e[0], a[1] + t * e[1]];
                let d = (x - p[0]).hypot(y - p[1]);
                if d < dist {
                    (dist, near) = (d, p);
                }
                if (a[1] > y) != (b[1] > y) && x < e[0] * (y - a[1]) / e[1] + a[0] {
                    inn = !inn;
                }
            }
            let k = j * nx + i;
            inside[k] = inn;
            // along the back and brow there is no fin: the mesh ends on the outline itself
            brow[k] = x > BROW_X && y < AXIS_Y && !inn;
            let rim = brow[k] && dist < 1.5 * STEP;
            if rim {
                ([x, y], dist) = (near, 0.0);
            }
            let f = if inn { 0.0 } else { (dist / 380.0).min(1.0) };
            let fin = (f * f * (3.0 - 2.0 * f) + f) * 0.5;
            // there, take the colour from just inside
            let tuck = if (inn || rim) && y < AXIS_Y {
                (12.0 - dist).clamp(0.0, 12.0) * ((x - BROW_X) / 25.0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let back = 0.6 * tuck * ((x - 1150.0) / 150.0).clamp(0.0, 1.0);
            let t = if inn { thick(x, y) } else { 0.0 };
            let slope = |dx: f32, dy: f32| {
                if inn { ((thick(x + dx, y + dy) - thick(x - dx, y - dy)) / 6.0).clamp(-3.0, 3.0) } else { 0.0 }
            };
            vertices.push(Vertex {
                at: [x, y, fin, t],
                more: [slope(3.0, 0.0), slope(0.0, 3.0), -1.0, 0.0],
                uv: [(x - back) / IW, (y + tuck) / IH],
                root: if inn || rim { [x, y] } else { near },
            });
        }
    }
    let grid = (nx * ny) as u32;
    let other: Vec<Vertex> = vertices.iter().map(|v| Vertex { more: [v.more[0], v.more[1], 1.0, 0.0], ..*v }).collect();
    vertices.extend(other);

    let (mut left, mut right) = (Vec::new(), Vec::new());
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            let q = [j * nx + i, j * nx + i + 1, (j + 1) * nx + i + 1, (j + 1) * nx + i];
            let any_in = q.iter().any(|&k| inside[k]);
            if !any_in && q.iter().any(|&k| brow[k]) {
                continue;
            }
            let clear = (-1..=5).all(|a| {
                (-1..=5).all(|b| {
                    alpha((i as f32 + a as f32 / 4.0) * STEP / IW, (j as f32 + b as f32 / 4.0) * STEP / IH) < 0.02
                })
            });
            if clear && !any_in {
                continue;
            }
            let q = q.map(|k| k as u32);
            left.extend([q[0], q[1], q[2], q[0], q[2], q[3]]);
            if any_in {
                let q = q.map(|k| k + grid);
                right.extend([q[0], q[2], q[1], q[0], q[3], q[2]]);
            }
        }
    }

    // the breast fins: their picture has the root at (1690, 905), the fan spreading left
    const SIZE: f32 = 245.0 * K / 1130.0;
    let mut fins = [Vec::new(), Vec::new()];
    for (s, part) in fins.iter_mut().enumerate() {
        let first = vertices.len() as u32;
        let (cols, rows) = (30u32, 30u32);
        for j in 0..=rows {
            for i in 0..=cols {
                let (px, py) = (560.0 + 1130.0 * i as f32 / cols as f32, 290.0 + 1160.0 * j as f32 / rows as f32);
                let r = 1690.0 - px;
                vertices.push(Vertex {
                    at: [r * SIZE, (py - 905.0) * SIZE, r / 1130.0, 0.0],
                    more: [0.0, 0.0, s as f32 * 2.0 - 1.0, 1.0],
                    uv: [px / 2304.0, py / 1728.0],
                    root: [0.0; 2],
                });
                if i < cols && j < rows {
                    let k = first + j * (cols + 1) + i;
                    let d = k + cols + 1;
                    part.extend([k, k + 1, d + 1, k, d + 1, d]);
                }
            }
        }
    }
    let [fin_left, fin_right] = fins;
    let mut indices = Vec::new();
    let parts = [left, right, fin_left, fin_right].map(|p| {
        let from = indices.len() as u32;
        indices.extend(p);
        from..indices.len() as u32
    });
    Mesh { vertices, indices, parts }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mesh_is_sound() {
        let m = super::mesh(|_, _| 1.0);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        assert!(m.vertices.iter().all(|v| v.at.iter().chain(&v.more).chain(&v.uv).all(|x| x.is_finite())));
        assert!(m.parts.iter().all(|p| !p.is_empty() && p.len() % 3 == 0));
        // the body is widest somewhere sensible
        let t = m.vertices.iter().map(|v| v.at[3]).fold(0.0, f32::max);
        assert!((50.0..100.0).contains(&t), "{t}");
    }
}
