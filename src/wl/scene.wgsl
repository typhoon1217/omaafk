// omaafk GPU 장면. 낮은 해상도 텍스처에 그린 뒤 blit 으로 부드럽게 확대한다.

struct U {
    time: f32,
    intensity: f32, // 0~1: 일하는 에이전트가 많을수록 세진다
    aspect: f32,    // 가로/세로
    alert: f32,     // 1 이면 손이 필요한 작업(blocked)이 있다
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

