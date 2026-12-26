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
};
@group(0) @binding(0) var<uniform> u: U;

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

// ---- 어항 ----------------------------------------------------------------
// 에이전트 하나가 물고기 한 마리. working 은 빠른 금붕어, idle 은 바닥 근처를 느리게,
// done 은 초록빛, blocked 는 수면 가까이 멈춰서 빨갛게 맥박친다. 없으면 구경용 물고기 다섯.

fn floor_y(x: f32, H: f32) -> f32 {
    return (0.13 + 0.025 * sin(x * 1.7 + 0.5) + 0.03 * (fbm(vec2f(x * 1.5, 0.3)) - 0.5)) * H;
}

fn fish_color(st: f32, h: f32) -> vec3f {
    if (st > 3.5) { return vec3f(0.95, 0.14, 0.10); }
    if (st > 2.5) { return vec3f(0.30, 0.85, 0.50); }
    if (st > 1.5) { return mix(vec3f(1.0, 0.42, 0.06), vec3f(1.0, 0.66, 0.16), h); }
    if (st > 0.5) { return vec3f(0.58, 0.64, 0.74); }
    return mix(vec3f(0.95, 0.55, 0.20), vec3f(0.30, 0.60, 0.90), h);
}

/// One fish facing +x, centre c, length s. dir in [-1, 1]: sign = heading, size = turning squash.
fn draw_fish(p: vec2f, c: vec2f, s: f32, dir: f32, wig: f32, base: vec3f, px: f32) -> vec4f {
    var q = (p - c) / s;
    if (abs(q.x) > 0.9 || abs(q.y) > 0.5) {
        return vec4f(0.0);
    }
    q.x = q.x / dir;
    q.y += sin(wig - q.x * 5.0) * 0.035 * (0.5 - q.x);
    let pu = px / s;
    let db = (length(q / vec2f(0.5, 0.19)) - 1.0) * 0.19;
    let tx = -q.x - 0.40;
    let dt = max(max(abs(q.y) - (0.025 + tx * 0.9), -tx), tx - 0.26);
    let fx = q.x + 0.02;
    let df = max(max(0.10 - q.y, q.y - (0.29 - abs(fx) * 1.0)), abs(fx) - 0.17);
    let d = min(min(db, dt), df);
    let a = smoothstep(pu, -pu, d);
    if (a <= 0.0) {
        return vec4f(0.0);
    }
    var col = base * (0.62 + 0.5 * smoothstep(-0.19, 0.19, q.y));
    col = mix(col, min(base * 1.3 + 0.15, vec3f(1.0)), smoothstep(-0.02, -0.16, q.y) * 0.35);
    let fin = smoothstep(-pu, pu, db);
    col = mix(col, base * 0.75, fin * 0.5);
    let sc = abs(fract(q * vec2f(28.0, 34.0) + vec2f(0.0, floor(q.x * 28.0) * 0.5)) - 0.5);
    col *= 1.0 - 0.06 * smoothstep(0.3, 0.5, max(sc.x, sc.y)) * (1.0 - fin) * step(-0.25, q.x);
    let de = length(q - vec2f(0.31, 0.04));
    col = mix(col, vec3f(0.02), smoothstep(0.045 + pu, 0.045 - pu, de));
    col = mix(col, vec3f(1.0), smoothstep(0.014 + pu, 0.014 - pu, length(q - vec2f(0.32, 0.052))));
    return vec4f(col, a * (1.0 - fin * 0.3));
}

@fragment
fn fs_aquarium(in: VOut) -> @location(0) vec4f {
    let uv = in.uv;
    let k = max(1.0, 1.0 / u.aspect);
    let p = vec2f(uv.x * u.aspect, uv.y) * k;
    let W = u.aspect * k;
    let H = k;
    let t = u.time;
    let px = k / u.res_y;

    // 물: 위는 밝은 청록, 아래로 깊어진다
    let depth = p.y / H;
    var col = mix(vec3f(0.005, 0.04, 0.09), vec3f(0.04, 0.30, 0.38), pow(depth, 1.4));
    // 비스듬한 빛줄기
    let sx = p.x + (H - p.y) * 0.35;
    let rays = pow(noise(vec2f(sx * 3.5, t * 0.12)), 3.0) * 0.8 + pow(noise(vec2f(sx * 9.0 + 3.0, t * 0.2)), 4.0) * 0.4;
    col += vec3f(0.25, 0.45, 0.42) * rays * smoothstep(0.15, 1.0, depth) * 0.55;
    // 떠다니는 작은 입자
    let g = p * 40.0 + vec2f(t * 0.3, sin(t * 0.2) * 2.0);
    let sp = hash(floor(g));
    col += vec3f(0.5, 0.7, 0.7) * step(0.985, sp) * smoothstep(0.3, 0.0, length(fract(g) - 0.5)) * 0.35;

    // 수면 (아래에서 올려다본 반짝임)
    let ys = H * (0.955 + 0.006 * sin(p.x * 9.0 + t * 1.4) + 0.004 * sin(p.x * 23.0 - t * 2.3));
    if (p.y > ys) {
        let rip = noise(vec2f(p.x * 14.0 + t, p.y * 30.0 - t * 0.5));
        col = mix(vec3f(0.10, 0.45, 0.50), vec3f(0.55, 0.85, 0.85), rip * 0.7);
    }

    // 바닥 모래 + 일렁이는 빛 무늬
    let fy = floor_y(p.x, H);
    let caust = pow(1.0 - abs(noise(p * 7.0 + vec2f(t * 0.35, t * 0.22)) - noise(p * 7.7 + vec2f(-t * 0.3, t * 0.31) + 3.1)), 10.0);
    if (p.y < fy) {
        let grain = 0.85 + 0.15 * hash(floor(p * 260.0));
        var sand = vec3f(0.58, 0.50, 0.36) * grain * (0.55 + 0.45 * smoothstep(fy - 0.12 * H, fy, p.y));
        sand += vec3f(0.55, 0.65, 0.55) * caust * 0.55;
        col = mix(col, sand, smoothstep(fy + px, fy - px, p.y));
    }

    // 돌
    for (var r = 0; r < 4; r++) {
        let rx = W * (0.1 + 0.8 * h1(r, 41));
        let rr = (0.035 + 0.045 * h1(r, 43)) * H;
        let c = vec2f(rx, floor_y(rx, H) - rr * 0.25);
        let q = (p - c) / vec2f(rr * 1.5, rr);
        let d = (length(q) - 1.0) * rr;
        if (d < px && p.y > c.y - rr * 0.6) {
            var rc = mix(vec3f(0.22, 0.22, 0.24), vec3f(0.36, 0.33, 0.30), h1(r, 47));
            rc *= (0.45 + 0.7 * smoothstep(-0.8, 0.9, q.y + 0.25 * q.x)) * (0.8 + 0.3 * fbm(p * 30.0 + f32(r) * 7.0));
            rc += vec3f(0.4, 0.5, 0.45) * caust * 0.3 * smoothstep(0.0, 0.8, q.y);
            col = mix(col, rc, smoothstep(px, -px, d));
        }
    }

    // 수초
    for (var w = 0; w < 9; w++) {
        let hk = h1(w, 3);
        let bx = W * (0.03 + 0.94 * hk);
        let base_y = floor_y(bx, H) - 0.01 * H;
        let top = base_y + (0.18 + 0.36 * h1(w, 5)) * H;
        if (p.y > top || p.y < base_y) {
            continue;
        }
        let yy = (p.y - base_y) / (top - base_y);
        let sway = (sin(t * 0.7 + yy * 3.0 + hk * 6.0) * 0.05 * yy * yy + sin(t * 1.3 + yy * 7.0 + hk) * 0.008 * yy) * H;
        let dx = abs(p.x - bx - sway);
        let wd = (0.016 - 0.010 * yy) * H;
        let a = smoothstep(wd + px, wd - px, dx) * smoothstep(1.0, 0.9, yy);
        let edge = dx / max(wd, 0.0001);
        var wc = mix(vec3f(0.04, 0.22, 0.09), vec3f(0.22, 0.56, 0.22), yy) * (0.65 + 0.35 * (1.0 - edge));
        wc = mix(wc, col, 0.25 * (1.0 - h1(w, 9)));
        col = mix(col, wc, a);
    }

    // 물고기 (에이전트)
    let total = clamp(max(u.n, 5.0), 0.0, 16.0);
    for (var i = 0; i < 16; i++) {
        let fi = f32(i);
        if (fi >= total) {
            break;
        }
        let st = select(0.0, agent(i), fi < u.n);
        let ha = h1(i, 11);
        let s = (0.075 + 0.07 * ha) * H;
        var speed = 0.06;
        var yb = 0.32 + 0.5 * h1(i, 13);
        if (st > 3.5) { speed = 0.0; yb = 0.80 + 0.08 * h1(i, 13); }
        else if (st > 2.5) { speed = 0.07; }
        else if (st > 1.5) { speed = 0.17 * (0.8 + 0.4 * h1(i, 17)); }
        else if (st > 0.5) { speed = 0.025; yb = 0.22 + 0.12 * h1(i, 13); }
        let span = max(W - 2.0 * s, 0.1);
        let f = fract(t * speed / span * 0.5 + h1(i, 19));
        let tri = abs(f * 2.0 - 1.0);
        var x = s + tri * span;
        let turn = smoothstep(0.0, 0.035, min(min(f, abs(f - 0.5)), 1.0 - f));
        var dir = select(-1.0, 1.0, f > 0.5) * max(turn, 0.15);
        if (st > 3.5) {
            x += sin(t * 5.0 + fi) * 0.004 * H;
            dir = select(-1.0, 1.0, h1(i, 23) > 0.5);
        }
        let y = (yb + sin(t * (0.35 + speed * 3.0) + h1(i, 29) * 6.28) * 0.03) * H;
        let wig = t * (3.5 + speed * 45.0 + select(0.0, 9.0, st > 3.5)) + h1(i, 31) * 6.28;
        var base = fish_color(st, h1(i, 37));
        let c = vec2f(x, y);
        let dist = length(p - c) / s;
        if (st > 3.5) {
            let pulse = 0.55 + 0.45 * sin(t * 3.0);
            col += vec3f(0.9, 0.1, 0.05) * 0.35 * pulse * exp(-dist * 2.2);
            base *= 0.75 + 0.45 * pulse;
        } else if (st > 2.5) {
            col += vec3f(0.2, 0.9, 0.5) * 0.12 * exp(-dist * 2.5);
        }
        // 멀리 있는(작은) 물고기는 물빛에 묻힌다
        base = mix(base, col, (1.0 - ha) * 0.35);
        let fsh = draw_fish(p, c, s, dir, wig, base, px);
        col = mix(col, fsh.rgb, fsh.a);
    }

    // 기포
    let ax = W * 0.86;
    let ay = floor_y(ax, H);
    for (var b = 0; b < 10; b++) {
        let fb = f32(b);
        let ph = fract(t * (0.10 + 0.03 * h1(b, 51)) + fb / 10.0);
        let by = ay + ph * (H * 0.95 - ay);
        let bx2 = ax + sin(ph * 18.0 + fb) * 0.012 * H;
        let br = (0.005 + 0.006 * h1(b, 53)) * H * (0.7 + 0.5 * ph);
        let d = length(p - vec2f(bx2, by));
        let ring = smoothstep(br + px, br, d) * (0.35 + 0.65 * smoothstep(br * 0.55, br, d));
        let glint = smoothstep(br * 0.35, 0.0, length(p - vec2f(bx2, by) - vec2f(-0.35, 0.35) * br));
        col = mix(col, vec3f(0.75, 0.92, 0.95), ring * 0.55 + glint * 0.6);
    }

    let v = uv - 0.5;
    col *= 1.0 - dot(v, v) * 0.8;
    return vec4f(col, 1.0);
}

// ---- 계곡 ----------------------------------------------------------------
// 원근으로 본 산골짜기 개울. 물은 화면 쪽으로 흘러오고, 에이전트 하나가 나뭇잎 하나다:
// working 은 떠내려오고, idle 은 물가에 머물고, done 은 금빛으로 천천히, blocked 는 바위에 걸려
// 빨갛게 떨며 물결을 일으킨다. 일하는 에이전트가 많을수록 물살이 빠르다.

const YH: f32 = 0.56;    // 지평선 높이
const CAM: f32 = 0.42;   // 카메라 높이

fn v_center(z: f32) -> f32 {
    return 0.9 * sin(z * 0.11 + 0.6) - 0.9 * sin(0.6) + 0.35 * sin(z * 0.29);
}

fn v_width(z: f32) -> f32 {
    return 1.25 + 0.35 * sin(z * 0.17 + 2.0);
}

fn boulder(j: i32) -> vec3f {
    let z = 3.2 + f32(j) * 4.1 + 1.5 * h1(j, 61);
    let x = v_center(z) + (h1(j, 63) - 0.5) * v_width(z) * 1.1;
    return vec3f(x, z, 0.28 + 0.28 * h1(j, 67));
}

@fragment
fn fs_valley(in: VOut) -> @location(0) vec4f {
    let uv = in.uv;
    let A = u.aspect;
    let x = (uv.x - 0.5) * A;
    let t = u.time;
    let px = 1.0 / u.res_y;
    let mist = vec3f(0.80, 0.83, 0.81);

    // 하늘과 해
    let sky_t = clamp((uv.y - YH) / (1.0 - YH), 0.0, 1.0);
    var col = mix(vec3f(0.80, 0.82, 0.78), vec3f(0.36, 0.54, 0.70), sky_t);
    col += vec3f(1.0, 0.86, 0.62) * 0.35 * exp(-length(vec2f(x - 0.3, uv.y - 0.86)) * 4.0);

    if (uv.y >= YH) {
        // 먼 산 세 겹 (멀수록 푸르고 흐리다)
        for (var L = 0; L < 3; L++) {
            let fl = f32(L);
            let hgt = YH + 0.03 + (0.24 - fl * 0.06) * fbm(vec2f(x * (0.8 + fl * 0.7) + fl * 13.1, fl * 3.7));
            let shade = mix(vec3f(0.56, 0.64, 0.70), vec3f(0.25, 0.36, 0.33), fl / 2.0);
            let tex = 0.9 + 0.12 * fbm(vec2f(x * 9.0, uv.y * 9.0) + fl * 5.0);
            col = mix(col, shade * tex, smoothstep(hgt + px, hgt - px, uv.y));
        }
        // 골짜기 양쪽 숲 (가장자리로 갈수록 높아진다)
        let ax = abs(x) / (0.5 * max(A, 1.0));
        let wall = YH - 0.01 + pow(ax, 1.7) * 0.5;
        let tx = x * 30.0;
        let tri = 1.0 - abs(fract(tx) * 2.0 - 1.0);
        let edge = wall + tri * (0.015 + 0.035 * hash(vec2f(floor(tx), 7.0))) * (0.4 + ax);
        let forest = mix(vec3f(0.07, 0.15, 0.10), vec3f(0.17, 0.29, 0.17), noise(vec2f(x * 14.0, uv.y * 9.0)));
        let fade = smoothstep(YH + 0.25, YH, uv.y) * 0.35;
        col = mix(col, mix(forest, mist, fade), smoothstep(edge + px, edge - px, uv.y));
        // 지평선 안개
        col = mix(col, mist, (1.0 - smoothstep(YH, YH + 0.10, uv.y)) * 0.92);
    } else {
        let dy = YH - uv.y;
        let z = CAM / dy;
        let X = x * z;
        let cx = v_center(z);
        let w = v_width(z);
        let d = abs(X - cx) - w;
        let detail = smoothstep(30.0, 6.0, z);
        let fog = 1.0 - exp(-z * 0.035);

        // 골짜기 바닥 밖은 숲 비탈
        let floor_w = w + 1.1 + 0.06 * z + (noise(vec2f(z * 0.7, sign(X - cx) * 5.0)) - 0.5) * 1.5;
        let in_floor = smoothstep(0.15 * z, -0.15 * z, abs(X - cx) - floor_w);

        // 물가: 둥근 자갈 사이로 흙과 풀
        let vo = voronoi(vec2f(X, z) * 3.2);
        let pebble = smoothstep(0.48, 0.30, vo.x);
        var stone = mix(vec3f(0.42, 0.40, 0.36), vec3f(0.62, 0.59, 0.53), vo.z);
        stone *= 0.75 + 0.35 * smoothstep(0.45, 0.0, vo.x);
        let soil = vec3f(0.26, 0.22, 0.17);
        var bank = mix(soil, stone, mix(0.6, pebble, detail));
        let grass = mix(vec3f(0.19, 0.31, 0.13), vec3f(0.30, 0.42, 0.18), noise(vec2f(X, z) * 2.0));
        bank = mix(bank, grass, smoothstep(0.6, 1.8, d + (noise(vec2f(X, z) * 1.1) - 0.5) * 1.0));
        bank *= 1.0 - 0.45 * smoothstep(0.35, 0.0, d);
        let slope = mix(vec3f(0.07, 0.14, 0.09), vec3f(0.15, 0.25, 0.14), noise(vec2f(X * 0.8, z * 0.8)));
        bank = mix(slope, bank, in_floor);

        // 물
        let flow = t * (0.7 + 1.3 * u.intensity);
        let f = vec2f((X - cx) * 1.3, z * 1.1 + flow * 1.6);
        let n1 = fbm(f * vec2f(1.6, 0.9));
        let n2 = fbm(f * vec2f(3.6, 2.0) + 4.0);
        let deep = smoothstep(0.0, -w, d);
        var water = mix(vec3f(0.30, 0.36, 0.27), vec3f(0.05, 0.19, 0.18), deep);
        let bed = voronoi(vec2f(X + (n1 - 0.5) * 0.25, z) * 4.0);
        water *= mix(1.0, 0.8 + 0.3 * smoothstep(0.5, 0.2, bed.x), (1.0 - deep) * 0.8 * detail);
        let refl = clamp(0.22 + 0.6 * smoothstep(0.22, 0.0, dy), 0.0, 0.9);
        water = mix(water, vec3f(0.74, 0.79, 0.78), refl * (0.5 + 0.5 * n1));
        water += vec3f(0.9) * pow(n2, 5.0) * 0.9 * detail;
        var foam = smoothstep(-0.3, 0.0, d) * smoothstep(0.45, 0.72, n2 + 0.15);
        for (var j = 0; j < 5; j++) {
            let b = boulder(j);
            let q = vec2f(X - b.x, (z - b.y) * 0.9);
            let dr = length(q) - b.z;
            foam += smoothstep(0.35, 0.0, dr) * (0.45 + 0.55 * n2);
            foam += exp(-abs(X - b.x) * 3.0 / b.z) * smoothstep(0.0, -2.0, z - b.y) * smoothstep(-6.0, -2.0, z - b.y) * smoothstep(0.5, 0.8, n2 + 0.1);
        }
        water = mix(water, vec3f(0.92, 0.95, 0.93), clamp(foam, 0.0, 1.0) * (0.4 + 0.5 * detail));
        let wm = smoothstep(0.02 * z, -0.02 * z, d);
        col = mix(bank, water, wm);
        col = mix(col, mist, fog);

        // 바위: 물 위로 솟은 둥근 돌 (화면 공간에서 그린다, 먼 것부터)
        for (var jj = 4; jj >= 0; jj--) {
            let b = boulder(jj);
            let by = YH - CAM / b.y;
            let bxs = b.x / b.y;
            let rx = b.z / b.y;
            let ry = rx * 0.75;
            let q = vec2f(x - bxs, uv.y - by);
            if (q.y < -ry * 0.25 || abs(q.x) > rx * 1.1 || q.y > ry * 1.1) {
                continue;
            }
            let e = q / vec2f(rx, ry);
            let dd = (length(e) - 1.0) * ry;
            let a = smoothstep(px, -px, dd) * smoothstep(-ry * 0.25, -ry * 0.12, q.y);
            let lit = smoothstep(-0.6, 0.9, e.y - e.x * 0.4);
            var rc = mix(vec3f(0.18, 0.19, 0.18), vec3f(0.48, 0.48, 0.44), lit) * (0.8 + 0.35 * fbm(e * 4.0 + f32(jj) * 3.0));
            rc = mix(rc, vec3f(0.26, 0.36, 0.18), smoothstep(0.35, 0.8, e.y) * 0.6);
            rc = mix(rc, mist, 1.0 - exp(-b.y * 0.035));
            col = mix(col, rc, a);
        }

        // 나뭇잎 (에이전트)
        let total = select(u.n, 3.0, u.n < 0.5);
        for (var i = 0; i < 16; i++) {
            let fi = f32(i);
            if (fi >= total) {
                break;
            }
            let st = select(0.0, agent(i), u.n > 0.5);
            let lane = (h1(i, 71) - 0.5) * 1.3;
            var lz = 28.0 - fract(t * (0.03 + 0.02 * h1(i, 73)) * (0.7 + u.intensity) + h1(i, 75)) * 25.5;
            var lx = v_center(lz) + lane * v_width(lz) + sin(lz * 0.8 + fi) * 0.12;
            var spin = t * 0.5 + h1(i, 77) * 6.28;
            var lc = vec3f(0.82, 0.36, 0.10);
            if (st > 3.5) {
                let b = boulder(i % 2);
                lz = b.y - b.z * 0.9;
                lx = b.x + (h1(i, 79) - 0.5) * b.z;
                spin = h1(i, 77) * 6.28 + sin(t * 9.0) * 0.25;
                lc = vec3f(1.0, 0.16, 0.10) * (0.75 + 0.35 * sin(t * 3.0));
            } else if (st > 2.5) {
                lz = 20.0 - fract(t * 0.01 + h1(i, 75)) * 17.5;
                lx = v_center(lz) + lane * v_width(lz);
                spin = t * 0.15 + h1(i, 77) * 6.28;
                lc = vec3f(0.98, 0.78, 0.22);
            } else if (st > 0.5 && st < 1.5) {
                lz = 2.5 + h1(i, 75) * 9.0;
                let side = select(-1.0, 1.0, h1(i, 81) > 0.5);
                lx = v_center(lz) + side * (v_width(lz) - 0.25) + sin(t * 0.3 + fi) * 0.05;
                spin = h1(i, 77) * 6.28 + sin(t * 0.4 + fi) * 0.3;
                lc = vec3f(0.50, 0.34, 0.17);
            } else if (st < 0.5) {
                lc = vec3f(0.62, 0.40, 0.16);
            }
            let sy = YH - CAM / lz;
            let sxp = lx / lz;
            let sz = 0.34 / lz;
            var q = vec2f(x - sxp, (uv.y - sy) / 0.45);
            let dist = length(q) / sz;
            if (st > 3.5) {
                let ring = sin(dist * 5.0 - t * 5.0) * smoothstep(5.0, 1.0, dist) * smoothstep(0.6, 1.0, dist);
                col += vec3f(0.6, 0.12, 0.08) * max(ring, 0.0) * 0.25;
            } else if (st > 2.5) {
                col += vec3f(0.9, 0.75, 0.3) * 0.10 * exp(-dist * 1.2);
            }
            if (dist > 1.0) {
                continue;
            }
            let l = (rot(spin) * q) / sz;
            let dl = max(abs(l.y) - 0.26 * max(1.0 - 4.0 * l.x * l.x, 0.0), abs(l.x) - 0.5) * sz;
            // 카메라 앞까지 오면 발밑으로 사라진다
            let a = smoothstep(px, -px, dl) * smoothstep(2.5, 4.0, lz);
            var leaf = lc * (0.82 + 0.18 * smoothstep(0.0, 0.05, abs(l.y))) * (0.85 + 0.25 * l.x);
            leaf = mix(leaf, mist, 1.0 - exp(-lz * 0.035));
            // 잎 그림자
            let ls = (rot(spin) * (q - vec2f(-0.15, -0.25) * sz)) / sz;
            let dsh = max(abs(ls.y) - 0.26 * max(1.0 - 4.0 * ls.x * ls.x, 0.0), abs(ls.x) - 0.5) * sz;
            col *= 1.0 - 0.25 * smoothstep(px * 3.0, -px * 3.0, dsh) * (1.0 - a) * smoothstep(2.5, 4.0, lz);
            col = mix(col, leaf, a);
        }
    }

    let v = uv - 0.5;
    col *= 1.0 - dot(v, v) * 0.55;
    return vec4f(col, 1.0);
}
