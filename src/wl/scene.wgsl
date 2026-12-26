// omaafk GPU 장면. 낮은 해상도 텍스처에 그린 뒤 blit 으로 부드럽게 확대한다.

struct U {
    time: f32,
    intensity: f32, // 0~1: 일하는 에이전트가 많을수록 세진다
    aspect: f32,    // 가로/세로
    alert: f32,     // 1 이면 손이 필요한 작업(blocked)이 있다
    n: f32,         // agents 에 든 에이전트 수
    res_y: f32,     // 장면 텍스처 높이 (픽셀) — 경계 부드럽게
    _p0: f32,
    _p1: f32,
    agents: array<vec4f, 4>, // 에이전트마다 1 idle, 2 working, 3 done, 4 blocked
    // the aquarium's betta, from betta.rs params: (centre x, y, size, -), (behind the
    // fern, behind the lantern, bubbles in its nest, how far those just blown have risen),
    // (its mouth, the nest), (-, depth, velocity)
    betta: array<vec4f, 4>,
};
@group(0) @binding(0) var<uniform> u: U;
// the aquarium's pictures (scenes/blender/, src/wl/aquarium/CREDITS.md); one blank texel in other scenes
@group(0) @binding(2) var pic_smp: sampler;
@group(0) @binding(3) var plants_tex: texture_2d_array<f32>;
@group(0) @binding(4) var masks_tex: texture_2d<f32>;

struct VOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f, // 왼쪽 아래가 (0, 0)
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
    var p = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    var o: VOut;
    o.pos = vec4f(p[i], 0.0, 1.0);
    o.uv = p[i] * 0.5 + 0.5;
    return o;
}

// Integer hash on the lattice. A float hash (fract(q * 456.21)) breaks on GPUs whose
// compilers reassociate float math (NVIDIA): neighbouring cells then disagree on their
// shared corners and the noise shows square seams. Integers are exact everywhere.
fn hash_i(c: vec2i) -> f32 {
    var h = bitcast<u32>(c.x) * 1597334673u ^ bitcast<u32>(c.y) * 3812015801u;
    h = (h ^ (h >> 16u)) * 2246822519u;
    h = (h ^ (h >> 13u)) * 3266489917u;
    h = h ^ (h >> 16u);
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

fn hash(q: vec2f) -> f32 {
    return hash_i(vec2i(floor(q)));
}

fn noise(p: vec2f) -> f32 {
    let fl = floor(p);
    let i = vec2i(fl);
    let f = p - fl;
    let w = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash_i(i), hash_i(i + vec2i(1, 0)), w.x),
               mix(hash_i(i + vec2i(0, 1)), hash_i(i + vec2i(1, 1)), w.x), w.y);
}

fn fbm(q: vec2f) -> f32 {
    var p = q;
    var v = 0.0;
    var a = 0.5;
    for (var i = 0; i < 5; i++) {
        v += a * noise(p);
        p = p * 2.03 + vec2f(1.7, 9.2);
        a *= 0.5;
    }
    return v;
}

// ---- 벽난로 ----------------------------------------------------------

fn fire_color(t0: f32) -> vec3f {
    let t = clamp(t0, 0.0, 1.0);
    var c = vec3f(0.0);
    c = mix(c, vec3f(0.30, 0.03, 0.01), smoothstep(0.00, 0.25, t));
    c = mix(c, vec3f(0.80, 0.18, 0.02), smoothstep(0.20, 0.50, t));
    c = mix(c, vec3f(1.00, 0.50, 0.08), smoothstep(0.45, 0.78, t));
    c = mix(c, vec3f(1.00, 0.78, 0.35), smoothstep(0.75, 0.95, t));
    c = mix(c, vec3f(1.00, 0.92, 0.70), smoothstep(0.94, 1.00, t));
    return c;
}

@fragment
fn fs_fire(in: VOut) -> @location(0) vec4f {
    let uv = in.uv;
    // Units of the shorter side, so a portrait monitor gets the same flames, not a stretched column
    let k = max(1.0, 1.0 / u.aspect);
    let p = vec2f(uv.x * u.aspect, uv.y) * k;
    let t = u.time;

    // 위로 흘러가며 휘어지는 노이즈 (도메인 왜곡)
    let q = vec2f(fbm(p * 2.0 + vec2f(0.0, -t * 0.4)), fbm(p * 2.0 + vec2f(5.2, -t * 0.5)));
    let n = fbm(p * vec2f(3.0, 2.2) + q * 1.4 + vec2f(0.0, -t * 1.3));

    // 자리마다 불꽃 높이가 천천히 오르내린다. 작업이 많을수록 높게
    let tongues = fbm(vec2f(p.x * 2.6 + q.x, t * 0.25));
    let h = (0.26 + 0.5 * tongues) * (0.75 + 0.45 * u.intensity);

    let r = p.y / h; // 0 = 바닥, 1 = 불꽃 끝
    let f = clamp(1.02 - r + (n - 0.5) * (0.5 + 1.3 * r), 0.0, 1.0);
    var col = fire_color(pow(f, 1.4) * 0.9);

    // 바닥 숯불. blocked 가 있으면 천천히 맥박친다
    let bed = smoothstep(0.08, 0.0, p.y);
    let pulse = mix(1.0, 0.75 + 0.25 * abs(sin(t * 2.0)), u.alert);
    let coal = fbm(vec2f(p.x * 9.0, t * 0.35));
    col = max(col, bed * pulse * mix(vec3f(0.30, 0.03, 0.0), vec3f(0.95, 0.38, 0.06), coal));

    // 방 안에 번지는 불빛, 가장자리는 어둡게
    col += vec3f(0.09, 0.025, 0.0) * smoothstep(0.9, 0.0, uv.y) * (0.6 + 0.4 * u.intensity);
    let v = uv - 0.5;
    col *= 1.0 - dot(v, v) * 0.9;
    return vec4f(col, 1.0);
}

// ---- 오로라 ----------------------------------------------------------

@fragment
fn fs_aurora(in: VOut) -> @location(0) vec4f {
    let uv = in.uv;
    let p = vec2f(uv.x * u.aspect, uv.y) * max(1.0, 1.0 / u.aspect);
    let t = u.time * 0.15 * (0.7 + 0.6 * u.intensity);

    // 밤하늘
    var col = mix(vec3f(0.01, 0.015, 0.04), vec3f(0.02, 0.05, 0.10), uv.y);

    // 별: 격자마다 하나, 천천히 반짝
    let g = floor(p * 90.0);
    let s = hash(g);
    let tw = 0.5 + 0.5 * sin(u.time * (0.5 + s * 2.0) + s * 40.0);
    let d = length(fract(p * 90.0) - 0.5);
    col += vec3f(0.8, 0.85, 1.0) * step(0.985, s) * smoothstep(0.25, 0.0, d) * tw * smoothstep(0.2, 0.6, uv.y);

    // 커튼 세 겹
    for (var k = 0; k < 3; k++) {
        let fk = f32(k);
        let x = p.x * (1.2 + fk * 0.4) + fk * 3.1;
        let wave = fbm(vec2f(x * 1.3, t + fk)) * 0.35;
        let center = 0.55 + fk * 0.08 + wave - 0.15;
        let dy = uv.y - center;
        let band = exp(-dy * dy * 90.0) + 0.6 * exp(-max(dy, 0.0) * 6.0) * smoothstep(-0.02, 0.0, dy) * 0.5;
        let rays = 0.6 + 0.4 * fbm(vec2f(x * 8.0, t * 3.0 + fk));
        let tint = mix(vec3f(0.1, 0.9, 0.5), vec3f(0.5, 0.3, 0.9), clamp(dy * 4.0 + 0.3 + fk * 0.2, 0.0, 1.0));
        let warn = mix(tint, vec3f(0.95, 0.35, 0.35), u.alert * 0.5 * (0.5 + 0.5 * sin(u.time * 2.0)));
        col += warn * band * rays * 0.45;
    }

    // 지평선 산 그림자
    let ridge = 0.12 + 0.05 * fbm(vec2f(p.x * 3.0, 1.0));
    col *= smoothstep(ridge - 0.005, ridge + 0.005, uv.y) * 0.9 + 0.1 * step(uv.y, ridge) * 0.0;
    if (uv.y < ridge) {
        col = vec3f(0.005, 0.008, 0.015);
    }
    return vec4f(col, 1.0);
}


// ---- 공용 -------------------------------------------------------------

fn agent(i: i32) -> f32 {
    return u.agents[i / 4][i % 4];
}

fn h1(i: i32, salt: i32) -> f32 {
    return hash_i(vec2i(i, salt));
}

/// x = distance to the nearest cell point, y = gap to the second (edges), z = cell id hash
fn voronoi(p: vec2f) -> vec3f {
    let ip = floor(p);
    let fp = p - ip;
    var f1 = 8.0;
    var f2 = 8.0;
    var id = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let c = vec2i(ip) + vec2i(i, j);
            let o = vec2f(hash_i(c), hash_i(c + vec2i(57, 113)));
            let d = length(vec2f(f32(i), f32(j)) + o - fp);
            if (d < f1) {
                f2 = f1;
                f1 = d;
                id = hash_i(c + vec2i(19, 7));
            } else if (d < f2) {
                f2 = d;
            }
        }
    }
    return vec3f(f1, f2 - f1, id);
}

fn rot(a: f32) -> mat2x2f {
    let c = cos(a);
    let s = sin(a);
    return mat2x2f(c, s, -s, c);
}

// ---- shared for the photographic scenes --------------------------------------

fn tonemap(c: vec3f) -> vec3f {
    // Narkowicz ACES fit: soft highlights, deep blacks
    return clamp((c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
}

/// Wobbly bright lines of light focused by a rippling surface, 0..~1.
fn caustic(p: vec2f, t: f32) -> f32 {
    let w = vec2f(noise(p * 0.9 + vec2f(t * 0.23, 1.3)), noise(p * 0.9 + vec2f(5.2, t * 0.19))) - 0.5;
    let q = p + w * 1.1;
    let a = voronoi(q + vec2f(t * 0.13, t * 0.05)).y;
    let b = voronoi(q * 1.41 + vec2f(-t * 0.08, t * 0.15) + 4.1).y;
    return pow(1.0 - smoothstep(0.0, 0.16, a), 2.5) * 0.65 + pow(1.0 - smoothstep(0.0, 0.14, b), 2.5) * 0.45;
}

struct Cell {
    d: f32,   // distance to the nearest cell point
    e: f32,   // gap to the second nearest (0 on the border between two cells)
    id: f32,  // hash of the nearest cell
    v: vec2f, // from the cell point to p
};

fn cells(p: vec2f) -> Cell {
    let ip = floor(p);
    let fp = p - ip;
    var c: Cell;
    c.d = 8.0;
    var d2 = 8.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let g = vec2i(ip) + vec2i(i, j);
            let o = vec2f(0.15) + 0.7 * vec2f(hash_i(g), hash_i(g + vec2i(57, 113)));
            let v = fp - (vec2f(f32(i), f32(j)) + o);
            let d = length(v);
            if (d < c.d) {
                d2 = c.d;
                c.d = d;
                c.v = v;
                c.id = hash_i(g + vec2i(19, 7));
            } else if (d < d2) {
                d2 = d;
            }
        }
    }
    c.e = d2 - c.d;
    return c;
}

/// Rounded stones packed in cells: rgb = albedo * light, a = coverage (0 in the gaps).
fn stones(p: vec2f, px: f32, light: vec3f, wet: f32) -> vec4f {
    let c = cells(p);
    let r = 0.30 + 0.16 * c.id;                       // stone radius in cell units
    let e = min(c.e * 0.5, r * 1.25 - c.d); // inside distance: to the rim or to the neighbour
    let cov = smoothstep(-px, px, min(c.e * 0.5 - 0.03, r * 1.25 - c.d));
    let rr = clamp(c.d / (r * 1.25), 0.0, 1.0);
    let h = sqrt(max(1.0 - rr * rr, 0.0));
    let n = normalize(vec3f(c.v / (r * 1.25) * 0.9, h + 0.55));
    var alb = vec3f(0.42, 0.40, 0.37);
    let k = fract(c.id * 7.13);
    if (k < 0.25) { alb = vec3f(0.50, 0.44, 0.34); }
    else if (k < 0.45) { alb = vec3f(0.30, 0.30, 0.31); }
    else if (k < 0.6) { alb = vec3f(0.56, 0.50, 0.42); }
    else if (k < 0.72) { alb = vec3f(0.38, 0.28, 0.22); }
    alb *= (0.8 + 0.35 * noise(p * 9.0 + c.id * 40.0)) * (0.9 + 0.2 * noise(p * 40.0));
    alb *= mix(1.0, 0.55, wet); // wet stones are darker
    let diff = max(dot(n, light), 0.0);
    let spec = pow(max(dot(reflect(-light, n), vec3f(0.0, 0.0, 1.0)), 0.0), 16.0) * (0.03 + 0.12 * wet);
    let ao = smoothstep(0.0, 0.25, e + 0.1) * 0.5 + 0.5;
    return vec4f(alb * (0.25 + 0.95 * diff) * ao + spec, cov);
}

// ---- aquarium ----------------------------------------------------------------
// One betta in a planted tank. The empty tank, each depth of plants are pictures
// (scenes/blender/); the betta is drawn by fish.wgsl. What makes it water is worked out here: every depth sways on its
// own and gives way when the betta swims by, the surface ripples and mirrors what is under it,
// light dances over the leaves, bubbles rise. Pictures hold display values, so everything blends
// in display space, without tonemap().

const TANK_ASPECT: f32 = 16.0 / 9.0;
const SURF_BACK: f32 = 0.80;  // the surface seen from below: where it meets the back glass ..
const SURF_FRONT: f32 = 0.912; // .. and the front one

/// Screen uv to the tank picture's uv (both y up): cover the screen, cropping what's over
fn tank_uv(uv: vec2f) -> vec2f {
    if (u.aspect > TANK_ASPECT) {
        return vec2f(uv.x, 0.5 + (uv.y - 0.5) * TANK_ASPECT / u.aspect);
    }
    return vec2f(0.5 + (uv.x - 0.5) * u.aspect / TANK_ASPECT, uv.y);
}

/// First pass, at low resolution: the light. rgb is added (shafts, specks in the water), a is
/// the dancing light, for the second pass to lay over the plants.
@fragment
fn fs_aquarium(in: VOut) -> @location(0) vec4f {
    let b = tank_uv(in.uv);
    let p = vec2f(b.x * TANK_ASPECT, b.y);
    let t = u.time;
    // squeezed toward the bottom, where it lies on the ground
    let ca = caustic(vec2f(p.x * 6.5, p.y * mix(20.0, 7.0, smoothstep(0.1, 0.4, p.y))), t * 1.1);

    let sx = p.x + (1.0 - p.y) * 0.16;
    var shafts = pow(noise(vec2f(sx * 5.0, t * 0.10)), 2.5) + pow(noise(vec2f(sx * 14.0 + 3.0, t * 0.17)), 3.0) * 0.5;
    shafts *= smoothstep(0.1, 0.7, p.y) * smoothstep(0.84, 0.76, p.y);
    var add = vec3f(0.96, 0.97, 1.0) * shafts * 0.05;

    // specks drifting in two depths
    for (var m = 0; m < 2; m++) {
        let g = p * select(24.0, 46.0, m == 1) + vec2f(t * 0.07 * (1.0 + f32(m)), sin(t * 0.12 + f32(m)) * 1.2 - t * 0.05);
        let id = floor(g);
        let off = vec2f(hash(id + 7.0), hash(id + 13.0)) - 0.5;
        let on = step(0.982, hash(id + f32(m) * 31.0));
        add += vec3f(0.9, 1.0, 0.95) * on * smoothstep(0.10, 0.0, length(fract(g) - 0.5 - off * 0.6)) * 0.20 * step(p.y, SURF_BACK);
    }
    return vec4f(add, ca);
}

/// The betta at p (premultiplied), from the picture fish.wgsl has drawn of it
fn betta_at(p: vec2f) -> vec4f {
    let q = (p - u.betta[0].xy) / u.betta[0].z;
    if (abs(q.x) > 0.698 || abs(q.y) > 0.418) {
        return vec4f(0.0);
    }
    return textureSampleLevel(fish_tex, low_smp, vec2f(q.x / 1.4 + 0.5, 0.5 - q.y / 0.84), 0.0);
}

/// How far the water has carried a leaf at p, standing h above its root: slow swells crossing
/// the tank, each stem a little out of step, and the wash of the betta going by.
fn sway(p: vec2f, h: f32, ph: f32) -> vec2f {
    let t = u.time;
    let k = pow(max(h, 0.0), 1.35);
    let swell = sin(t * 0.60 + p.x * 3.1 + ph) * 0.55 + sin(t * 0.97 + p.x * 8.3 + ph * 2.3) * 0.30;
    let stem = sin(t * 1.55 + p.x * 31.0 + p.y * 5.0 + ph) * 0.13 + sin(t * 2.3 + p.x * 57.0 - p.y * 17.0) * 0.05;
    let d = p - u.betta[0].xy - vec2f(0.0, 0.02);
    let wash = u.betta[3].zw * exp(-dot(d, d) / 0.035);
    let x = (swell + stem) * k * 0.045 + wash.x * min(h * 2.0, 1.0) * 0.16;
    return vec2f(x, -abs(x) * 0.25 + wash.y * min(h * 2.0, 1.0) * 0.08);
}

fn plants(p: vec2f, layer: i32, off: vec2f, lod: f32) -> vec4f {
    let q = p - off;
    return textureSampleLevel(plants_tex, pic_smp, vec2f(q.x / TANK_ASPECT, 1.0 - q.y), layer, lod);
}

@group(1) @binding(0) var low_tex: texture_2d<f32>;
@group(1) @binding(1) var low_smp: sampler;
@group(1) @binding(2) var fish_tex: texture_2d<f32>;

// the pictures' layers
const FERN: i32 = 0;
const LANTERN: i32 = 1;
const BAMBOO: i32 = 2;
const BUSHES: i32 = 3;
const TANK: i32 = 4;

/// c laid over what is there (premultiplied), as much as k says
fn over(col: vec3f, c: vec4f, k: f32) -> vec3f {
    return col * (1.0 - c.a * k) + c.rgb * k;
}

/// A bubble of radius r at c, over col
fn bubble(col: vec3f, p: vec2f, c: vec2f, r: f32, px: f32) -> vec3f {
    let q = (p - c) / max(r, 1e-5);
    let d = length(q);
    if (d > 1.4) {
        return col;
    }
    let ring = smoothstep(0.45, 0.95, d) * smoothstep(1.0 + px / r, 1.0 - px / r, d);
    let glint = smoothstep(0.40, 0.0, length(q - vec2f(-0.3, 0.4))) + 0.4 * smoothstep(0.30, 0.0, length(q - vec2f(0.35, -0.45)));
    return col * (1.0 - ring * 0.40) + vec3f(0.92, 0.95, 1.0) * (ring * 0.36 + glint * 0.8);
}

/// Second pass, at screen resolution: the tank from the back glass to the front
@fragment
fn fs_aquarium_comp(in: VOut) -> @location(0) vec4f {
    let light = textureSample(low_tex, low_smp, vec2f(in.uv.x, 1.0 - in.uv.y));
    let b = tank_uv(in.uv);
    let p = vec2f(b.x * TANK_ASPECT, b.y);
    let px = max(abs(dpdx(p.x)), 1e-6);
    let lod = max(log2(f32(textureDimensions(plants_tex).y) * px), 0.0);
    let t = u.time;
    let ca = light.a;
    // the eye drifts a hair from side to side, and the depths slide over each other
    let eye = vec2f(sin(t * 0.09) * 0.0022 + sin(t * 0.053) * 0.0014, 0.0);
    let mist = vec3f(0.74, 0.78, 0.76);
    let mask = textureSampleLevel(masks_tex, pic_smp, vec2f(b.x, 1.0 - b.y), 0.0);

    // ripples run over the surface, finer and slower toward the back glass; what it mirrors
    // moves with them
    let near = clamp((p.y - SURF_BACK) / (SURF_FRONT - SURF_BACK), 0.0, 1.0);
    let calm = smoothstep(SURF_BACK - 0.01, SURF_BACK + 0.05, p.y) * smoothstep(SURF_FRONT + 0.004, SURF_FRONT - 0.012, p.y);
    var rip = vec2f(0.0);
    if (calm > 0.0) {
        let q = vec2f(p.x * mix(10.0, 5.0, near), 9.0 / (0.16 + near));
        rip = vec2f(noise(q + vec2f(t * 0.35, t * 0.5)), noise(q * 1.9 + vec2f(-t * 0.45, t * 0.7) + 9.0)) - 0.5;
    }
    // the tank itself; the feathery plants at its back stir a little
    let stir = sway(p, p.y - 0.15, 1.7) * 0.45 * mask.b;
    var col = plants(p, TANK, vec2f(rip.x * 0.022, rip.y * 0.016) * calm + stir - eye * 0.4, lod).rgb;
    if (calm > 0.0) {
        // the betta's reflection, when it comes up
        let line = mix(SURF_FRONT, SURF_BACK, 0.35 + 0.6 * u.betta[3].y);
        let f = betta_at(vec2f(p.x + rip.x * 0.05, 2.0 * line - p.y + rip.y * 0.04));
        col = over(col, f, 0.45 * calm);
        col += vec3f(1.0, 1.0, 1.0) * pow(clamp(rip.x + rip.y + 0.20, 0.0, 1.0), 5.0) * 0.55 * calm;
    }
    // light plays over the sand, and the betta's shadow slides across it
    let s = (p - vec2f(u.betta[0].x, 0.17)) / vec2f(0.17, 0.05);
    let low = clamp(1.0 - (u.betta[0].y - 0.25) * 1.6, 0.25, 1.0);
    col *= 1.0 + mask.g * ((ca - 0.25) * 0.20 - 0.36 * low * exp(-dot(s, s)));
    col += light.rgb;

    let fern = plants(p, FERN, sway(p, p.y - 0.16, 4.4) * 0.55 - eye * 0.1, lod);
    let fern_lit = vec4f(fern.rgb * (0.93 + 0.30 * ca), fern.a);
    let lantern = plants(p, LANTERN, vec2f(0.0), lod);
    let lantern_lit = vec4f(lantern.rgb * (0.94 + 0.26 * ca), lantern.a);
    let hid = u.betta[1].xy;
    col = over(col, fern_lit, 1.0);
    col = over(col, lantern_lit, 1.0);

    // a few bubbles let go by the plants
    if (p.y < SURF_FRONT) {
        var leaves = array<vec2f, 3>(vec2f(0.84, 0.72), vec2f(0.98, 0.20), vec2f(1.46, 0.22));
        for (var i = 0; i < 7; i++) {
            let fi = f32(i);
            let root = leaves[i % 3];
            let ph = fract(t * (0.085 + 0.03 * h1(i, 51)) + h1(i, 57));
            let c = vec2f(root.x + (h1(i, 55) - 0.5) * 0.05 + sin(ph * 23.0 + fi * 2.0) * 0.004 * (0.3 + ph), root.y + ph * (0.90 - root.y));
            col = bubble(col, p, c, (0.0012 + 0.0014 * h1(i, 53)) * (0.8 + 0.5 * ph), px);
        }
    }

    let f = betta_at(p);
    if (f.a > 0.0) {
        // light ripples along its back; further off it pales a little
        let up = clamp((p.y - u.betta[0].y) / u.betta[0].z * 3.0 + 0.55, 0.0, 1.0);
        let lit = 0.92 + 0.50 * up * caustic(p * 9.0, t * 1.2);
        col = over(col, vec4f(mix(f.rgb * lit, mist * f.a, u.betta[3].y * 0.09), f.a), 1.0);
        // it may have gone behind these
        col = over(col, fern_lit, hid.x);
        col = over(col, lantern_lit, hid.y);
    }

    // its nest: a raft of bubbles under the surface, and those it has just blown on their way up
    let nest = u.betta[2].zw;
    let mouth = u.betta[2].xy;
    if (abs(p.x - nest.x) < 0.16 && p.y > nest.y - 0.10) {
        let n = u.betta[1].z;
        let ride = 0.0016 * sin(t * 0.9 + p.x * 9.0);
        for (var i = 0; i < 60; i++) {
            let grown = clamp(n - f32(i), 0.0, 1.0);
            if (grown <= 0.0) {
                break;
            }
            // the first in the middle, the rest round and under them
            let far = sqrt((f32(i) + 0.5) / 60.0);
            let side = h1(i, 11) * 2.0 - 1.0;
            let row = floor(h1(i, 13) * 2.6 * (1.0 - far * abs(side)));
            let size = (0.0058 + 0.0056 * h1(i, 17)) * grown;
            let c = vec2f(nest.x + side * far * 0.090, nest.y + 0.009 + ride - size * 0.7 - row * 0.0105);
            col = bubble(col, p, c, size, px);
        }
        let k = u.betta[1].w;
        if (k < 1.0) {
            for (var i = 0; i < 4; i++) {
                let go = clamp(k * 1.6 - f32(i) * 0.18, 0.0, 1.0);
                if (go > 0.0 && go < 1.0) {
                    let c = mix(mouth, nest, go) + vec2f(sin(go * 9.0 + f32(i) * 2.0) * 0.004 + (h1(i, 19) - 0.5) * 0.02 * go, 0.004);
                    col = bubble(col, p, c, 0.0055 + 0.0035 * h1(i, 23), px);
                }
            }
        }
    }

    let stalks = plants(p, BAMBOO, eye * 0.5, lod);
    col = over(col, vec4f(stalks.rgb * (0.97 + 0.12 * ca), stalks.a), 1.0);
    if (p.y < 0.45) {
        let c = plants(p, BUSHES, sway(p, p.y - 0.13, 5.8) * 0.9 + eye * 0.4, lod);
        col = over(col, vec4f(c.rgb * (0.93 + 0.36 * ca), c.a), 1.0);
    }

    let v = in.uv - 0.5;
    col *= 1.0 - dot(v, v) * 0.22;
    // half a step of noise, so the water's gradient shows no bands
    col += (hash(floor(in.pos.xy)) - 0.5) / 255.0;
    return vec4f(col, 1.0);
}

// ---- valley ------------------------------------------------------------------
// A mountain stream seen from above, in the shade of trees. One agent is one leaf:
// working leaves ride the current, done ones are golden and drift slowly, idle ones
// turn in an eddy by the bank, a blocked one is pinned against a rock, trembling.
// The more agents work, the faster the water runs.

fn river_cx(y: f32, W: f32, H: f32) -> f32 {
    return W * 0.5 + H * (0.13 * sin(y / H * 2.3 + 0.6) + 0.04 * sin(y / H * 5.9 + 1.3));
}

fn river_hw(y: f32, W: f32, H: f32) -> f32 {
    return min(H * 0.27, W * 0.36) * (1.0 + 0.12 * sin(y / H * 3.3 + 2.0));
}

/// Rock j in the stream: xy centre, z radius.
fn stream_rock(j: i32, W: f32, H: f32) -> vec3f {
    let y = H * (0.18 + 0.66 * (f32(j) + 0.3 * h1(j, 61)) / 3.0);
    let off = (h1(j, 63) - 0.5) * 1.1;
    let x = river_cx(y, W, H) + off * river_hw(y, W, H);
    return vec3f(x, y, H * (0.035 + 0.03 * h1(j, 67)));
}

fn rock_shape(p: vec2f, r: vec3f, j: i32) -> f32 {
    let q = p - r.xy;
    let ang = atan2(q.y, q.x);
    let wob = 0.18 * (noise(vec2f(ang * 1.3 + f32(j) * 9.0, 0.5)) - 0.5) + 0.06 * sin(ang * 3.0 + f32(j));
    return length(q) - r.z * (1.0 + wob);
}

/// A leaf at c, length L, angle a: rgb colour, a = coverage.
fn leaf(p: vec2f, c: vec2f, L: f32, ang: f32, base: vec3f, px: f32, curl: f32) -> vec4f {
    let q0 = p - c;
    if (dot(q0, q0) > L * L * 0.4) {
        return vec4f(0.0);
    }
    let q = rot(-ang) * q0 / L; // leaf along +x, from -0.5 (stem) to 0.5 (tip)
    let uu = q.x + 0.5;
    let half_w = 0.27 * pow(max(sin(3.14159 * clamp(uu, 0.0, 1.0)), 0.0), 0.8) * (1.0 - 0.25 * uu);
    let d = (abs(q.y) - half_w) * L;
    let stem = max(abs(q.y) - 0.012, max(q.x + 0.62, -q.x - 0.5)) * L;
    let a = max(smoothstep(px, -px, d) * step(0.0, uu) * step(uu, 1.0), smoothstep(px, -px, stem));
    if (a <= 0.0) {
        return vec4f(0.0);
    }
    var lc = base;
    let edge = clamp(abs(q.y) / max(half_w, 0.001), 0.0, 1.0);
    lc *= 0.8 + 0.35 * (1.0 - edge * edge);                 // curls up at the middle
    lc *= 1.0 - 0.25 * smoothstep(0.02, 0.0, abs(q.y)) ;    // midrib groove
    let vein = abs(fract((uu - abs(q.y) * 1.3) * 7.0) - 0.5);
    lc *= 1.0 - 0.12 * smoothstep(0.08, 0.0, vein) * step(0.04, abs(q.y));
    lc *= 0.85 + 0.3 * noise(q * 9.0 + c * 17.0);
    lc += vec3f(0.9, 0.95, 1.0) * curl * pow(1.0 - edge, 6.0) * 0.12; // wet sheen
    return vec4f(lc, a);
}

fn leaf_color(st: f32, h: f32) -> vec3f {
    if (st > 3.5) { return vec3f(0.80, 0.07, 0.04); }
    if (st > 2.5) { return vec3f(0.95, 0.66, 0.10); }
    if (st > 1.5) { return mix(vec3f(0.40, 0.58, 0.10), vec3f(0.60, 0.68, 0.14), h); }
    if (st > 0.5) { return vec3f(0.42, 0.25, 0.10); }
    let k = fract(h * 5.3);
    if (k < 0.33) { return vec3f(0.85, 0.35, 0.06); }
    if (k < 0.66) { return vec3f(0.75, 0.55, 0.12); }
    return vec3f(0.55, 0.30, 0.10);
}

struct LeafPos {
    c: vec2f,
    ang: f32,
    s: f32,
};

fn leaf_pos(i: i32, st: f32, W: f32, H: f32, t: f32, speed: f32) -> LeafPos {
    var o: LeafPos;
    o.s = H * (0.045 + 0.02 * h1(i, 71));
    let lane = (h1(i, 73) - 0.5) * 1.2;
    if (st > 3.5) {
        // pinned against the upstream side of a rock, trembling
        let r = stream_rock(i % 3, W, H);
        let tremble = sin(t * 17.0 + f32(i)) * 0.012 + sin(t * 7.0) * 0.02;
        o.c = r.xy + vec2f((h1(i, 75) - 0.5) * r.z * 0.8, r.z * 1.05 + o.s * 0.25);
        o.ang = 0.15 * (h1(i, 77) - 0.5) + tremble;
        return o;
    }
    if (st > 0.5 && st < 1.5) {
        // resting in an eddy by the bank
        let y = H * (0.15 + 0.7 * h1(i, 79));
        let side = select(-1.0, 1.0, h1(i, 81) > 0.5);
        let cc = vec2f(river_cx(y, W, H) + side * river_hw(y, W, H) * 0.78, y);
        let a = t * 0.15 + h1(i, 83) * 6.28;
        o.c = cc + vec2f(cos(a), sin(a)) * H * 0.012;
        o.ang = a * 1.5;
        return o;
    }
    var v = speed;
    if (st > 2.5) { v = speed * 0.45; }
    let span = H * 1.3;
    let f = fract(t * v * (0.8 + 0.4 * h1(i, 85)) / span + h1(i, 87));
    let y = H * 1.15 - f * span;
    let x = river_cx(y, W, H) + lane * river_hw(y, W, H) * (0.55 + 0.15 * sin(t * 0.3 + f32(i)));
    o.c = vec2f(x, y);
    o.ang = h1(i, 89) * 6.28 + t * (h1(i, 91) - 0.5) * 0.8 + sin(t * 0.7 + f32(i)) * 0.3;
    return o;
}

/// Water surface height for normals: ripples carried by the current (two phases, no stretching).
fn surf(p: vec2f, flow: vec2f, t: f32) -> f32 {
    let T = 2.0;
    let ph = fract(t / T);
    let ph2 = fract(t / T + 0.5);
    let wa = 1.0 - abs(ph * 2.0 - 1.0);
    let a = fbm(vec2f(p.x * 9.0, p.y * 5.0) - flow * ph * T * vec2f(9.0, 5.0));
    let b = fbm(vec2f(p.x * 9.0, p.y * 5.0) - flow * ph2 * T * vec2f(9.0, 5.0) + 3.7);
    return mix(b, a, wa);
}

@fragment
fn fs_valley(in: VOut) -> @location(0) vec4f {
    let uv = in.uv;
    let k = max(1.0, 1.0 / u.aspect);
    let p = vec2f(uv.x * u.aspect, uv.y) * k;
    let W = u.aspect * k;
    let H = k;
    let t = u.time;
    let px = k / u.res_y;
    let L = normalize(vec3f(-0.45, 0.55, 0.7)); // sun from the upper left

    // dappled light through the canopy, the leaves above swaying a little
    let wind = vec2f(sin(t * 0.21) * 0.03, cos(t * 0.17) * 0.02) + vec2f(t * 0.004, 0.0);
    let canopy = fbm(p * 2.2 + wind) * 0.65 + noise(p * 7.0 + wind * 3.0) * 0.35;
    let sun = smoothstep(0.42, 0.62, canopy);
    let lightk = mix(0.42, 1.25, sun);

    let cx = river_cx(p.y, W, H);
    let hw = river_hw(p.y, W, H);
    let dx = p.x - cx;
    let edge = 1.0 + 0.10 * (fbm(p * 5.0) - 0.5) + 0.05 * (noise(p * 18.0) - 0.5);
    let r = abs(dx) / hw / edge;
    let depth = clamp(1.0 - r * r, 0.0, 1.0);
    let speed = 0.08 + 0.18 * u.intensity;                 // screen heights per second
    let flow = vec2f(0.0, -1.0) * speed * (0.35 + 0.65 * sqrt(depth));

    // the surface tilts with the ripples; it bends what is seen below it
    let e = 0.004;
    let s0 = surf(p, flow, t);
    let sxn = surf(p + vec2f(e, 0.0), flow, t) - s0;
    let syn = surf(p + vec2f(0.0, e), flow, t) - s0;
    let n = normalize(vec3f(-sxn / e * 0.012, -syn / e * 0.012, 1.0));
    let in_water = r < 1.0;
    var bp = p;
    if (in_water) {
        bp = p + n.xy * depth * depth * 0.035 * H;
    }

    // ground: pebbles in the bed; soil, scattered stones, moss and fallen leaves on the banks
    let wet = smoothstep(1.25, 0.95, r);
    let bed = stones(bp * 24.0 / H, px * 48.0 / H, L, wet);
    let bank = stones(bp * 9.0 / H + 17.0, px * 18.0 / H, L, wet * 0.5);
    var soil = mix(vec3f(0.17, 0.13, 0.09), vec3f(0.30, 0.23, 0.15), noise(bp * 40.0 / H) * 0.6 + noise(bp * 160.0 / H) * 0.4);
    soil *= mix(1.0, 0.6, wet);
    let bank_k = smoothstep(0.85, 1.25, r);
    var ground = mix(soil, bed.rgb, bed.a * (1.0 - bank_k));
    let bank_mask = smoothstep(0.5, 0.62, noise(bp * 4.0 / H + 2.0)) * bank_k;
    ground = mix(ground, bank.rgb, bank.a * bank_mask);
    // moss: soft patches with fine grain, thicker away from the water
    let moss_n = fbm(bp * 5.0 / H + 4.0);
    let moss = smoothstep(0.45, 0.62, moss_n + 0.25 * smoothstep(1.1, 2.0, r)) * smoothstep(1.0, 1.35, r);
    let grain = noise(bp * 220.0 / H) * 0.5 + noise(bp * 70.0 / H) * 0.5;
    ground = mix(ground, mix(vec3f(0.09, 0.17, 0.04), vec3f(0.24, 0.34, 0.08), grain) * (0.75 + 0.35 * bank.a * bank_mask), moss * 0.9);
    // a few fallen leaves on the banks
    if (r > 1.08) {
        let g = bp * 30.0 / H;
        let cid = floor(g);
        let hh = hash(cid + 3.0);
        if (hh > 0.86) {
            let lc = leaf(g, cid + 0.5 + (vec2f(hash(cid + 5.0), hash(cid + 9.0)) - 0.5) * 0.3, 0.75, hh * 31.0,
                leaf_color(0.0, hash(cid + 11.0)) * 0.65, px * 30.0 / H, 0.0);
            ground = mix(ground, lc.rgb, lc.a * 0.9);
        }
    }
    var col = ground * lightk;

    if (in_water) {
        let dry = col;
        // caustics on the bed, only where the sun reaches
        col += vec3f(0.85, 0.95, 0.8) * caustic(bp * 9.0 / H + vec2f(0.0, t * speed * 5.0), t * 1.4) * depth * sun * 0.45;
        // water absorbs red first: deeper is greener and darker
        let absorb = exp(-depth * vec3f(1.6, 0.75, 0.65));
        col = col * absorb + vec3f(0.03, 0.08, 0.07) * depth * lightk;
        // foam streaks where it runs fast
        let streak = noise(vec2f(dx / hw * 26.0 + s0 * 3.0, p.y * 3.0 / H + t * speed * 3.0 / H));
        let foam = smoothstep(0.72, 0.9, streak) * (0.2 + 0.6 * u.intensity) * smoothstep(0.2, 0.7, depth) * 0.22;
        col = mix(col, vec3f(0.85, 0.9, 0.9) * lightk, foam);
        // sky reflection and sun glints
        let fres = 0.03 + 0.25 * pow(1.0 - n.z, 2.0);
        col = mix(col, vec3f(0.55, 0.68, 0.62) * lightk, fres);
        let hv = normalize(L + vec3f(0.0, 0.0, 1.0));
        col += vec3f(1.0, 0.97, 0.88) * pow(max(dot(n, hv), 0.0), 220.0) * 2.2 * sun;
        // bright, shallow edge where the water meets the stones
        col = mix(col, vec3f(0.8, 0.85, 0.8) * lightk, smoothstep(0.88, 0.97, r) * smoothstep(1.0, 0.97, r) * 0.2 * (0.5 + 0.5 * noise(p * 60.0 + t)));
        col = mix(col, dry, smoothstep(0.93, 1.0, r));
    }

    // rocks standing out of the stream, with foam on their upstream side and a wake below
    for (var j = 0; j < 3; j++) {
        let rk = stream_rock(j, W, H);
        let d = rock_shape(p, rk, j);
        let q = (p - rk.xy) / rk.z;
        if (d < rk.z * 2.5) {
            // wake: V of streaks trailing downstream (lower y)
            let below = (rk.y - p.y) / rk.z;
            if (below > 0.0 && below < 9.0) {
                let lat = abs(p.x - rk.x) / rk.z;
                let vline = abs(lat - (0.9 + below * 0.35));
                let wk = smoothstep(0.5, 0.0, vline) * (1.0 - below / 9.0) * (0.5 + 0.5 * noise(vec2f(lat * 3.0, below * 2.0 + t * speed * 30.0)));
                col = mix(col, vec3f(0.85, 0.9, 0.9) * lightk, wk * 0.35);
            }
            let ring = smoothstep(rk.z * 0.35, 0.0, d) * smoothstep(-rk.z * 0.4, rk.z * 0.6, p.y - rk.y + rk.z * 0.3);
            col = mix(col, vec3f(0.9, 0.94, 0.94) * lightk, ring * (0.45 + 0.35 * noise(q * 6.0 + vec2f(0.0, t * 3.0))));
        }
        if (d < px) {
            let h = sqrt(max(1.0 - dot(q, q) / 1.3, 0.0));
            let gn = vec2f(fbm(p * 60.0 / H + 1.0), fbm(p * 60.0 / H + 6.0)) - 0.5;
            let rn = normalize(vec3f(q * 0.8 + gn * 0.8, h + 0.2));
            var alb = mix(vec3f(0.36, 0.34, 0.31), vec3f(0.46, 0.42, 0.36), h1(j, 69)) * (0.8 + 0.3 * fbm(p * 40.0 / H));
            let mossr = smoothstep(0.1, 0.5, dot(rn.xy, vec2f(-0.4, 0.6)) + h * 0.5 + (fbm(p * 30.0 / H) - 0.5));
            alb = mix(alb, vec3f(0.14, 0.25, 0.06), mossr * 0.8);
            alb *= mix(0.55, 1.0, smoothstep(0.0, 0.35, h)); // wet, dark rim at the waterline
            var rc = alb * (0.25 + 0.95 * max(dot(rn, L), 0.0)) * lightk;
            rc += pow(max(dot(reflect(-L, rn), vec3f(0.0, 0.0, 1.0)), 0.0), 30.0) * 0.25 * (1.0 - smoothstep(0.0, 0.35, h)) * sun;
            col = mix(col, rc, smoothstep(px, -px, d));
        }
    }

    // leaves (agents), each with its shadow on the bed
    let total = clamp(max(u.n, 4.0), 0.0, 16.0);
    for (var i = 0; i < 16; i++) {
        let fi = f32(i);
        if (fi >= total) {
            break;
        }
        let stt = select(0.0, agent(i), fi < u.n);
        let lp = leaf_pos(i, stt, W, H, t, speed * H);
        let base = leaf_color(stt, h1(i, 93));
        let sh_off = vec2f(0.35, -0.45) * H * 0.03 * depth;
        let sh = leaf(p - sh_off, lp.c, lp.s, lp.ang, vec3f(0.0), px * 4.0, 0.0);
        col *= 1.0 - sh.a * 0.35 * select(0.4, 1.0, in_water);
        if (stt > 3.5) {
            // small rings spreading from the trembling leaf
            let dd = length(p - lp.c) / H;
            let ringv = sin(dd * 260.0 - t * 6.0) * 0.5 + 0.5;
            col += vec3f(0.6, 0.15, 0.1) * ringv * smoothstep(0.08, 0.02, dd) * smoothstep(0.015, 0.03, dd) * 0.12;
        }
        let lf = leaf(p, lp.c, lp.s, lp.ang, base, px, 1.0);
        if (lf.a > 0.0) {
            var c2 = lf.rgb * (0.35 + 0.85 * lightk);
            if (stt > 3.5) {
                c2 *= 1.05 + 0.18 * sin(t * 3.0);
            }
            col = mix(col, c2, lf.a);
        }
    }

    let v = uv - 0.5;
    col *= 1.0 - dot(v, v) * 0.7;
    return vec4f(tonemap(col * 1.25), 1.0);
}
