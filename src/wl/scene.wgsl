// omaafk GPU 장면. 낮은 해상도 텍스처에 그린 뒤 blit 으로 부드럽게 확대한다.

struct U {
    time: f32,
    intensity: f32, // 0~1: 일하는 에이전트가 많을수록 세진다
    aspect: f32,    // 가로/세로
    alert: f32,     // 1 이면 손이 필요한 작업(blocked)이 있다
    n: f32,         // agents 에 든 에이전트 수
    res_y: f32,     // 장면 텍스처 높이 (픽셀) — 경계 부드럽게
    season: f32,    // outside the aquarium's window: 0 winter .. 3 autumn
    _p1: f32,
    agents: array<vec4f, 4>, // 에이전트마다 1 idle, 2 working, 3 done, 4 blocked
    // the aquarium's betta, from betta.rs params: (x, y, size, depth), (velocity, its nest)
    betta: array<vec4f, 2>,
};
@group(0) @binding(0) var<uniform> u: U;
// the aquarium's pictures (scenes/blender/, src/wl/aquarium/CREDITS.md); one blank texel in other scenes
@group(0) @binding(2) var pic_smp: sampler;
@group(0) @binding(3) var room_tex: texture_2d_array<f32>; // the room and tank
@group(0) @binding(4) var things_tex: texture_2d<f32>; // the things in it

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

// The camera looks level to the north from a shore at 65 degrees; distances over the ground are
// in units of 100 km, which is how high the lower edge of an aurora is.
const LENS: f32 = 0.9;          // its focal length, in heights of the screen
const LAND_ASPECT: f32 = 16.0 / 9.0;
const LAND_SHORE: f32 = 0.2435; // how high the far shore is, on a 16:9 screen
const LAND_TOP: f32 = 0.666;    // and the upper edge of the picture of the land

/// How large the land is drawn: across the screen; on a tall one more sky and less of the land's width
fn land_scale() -> f32 {
    let a = u.aspect / LAND_ASPECT;
    return select(pow(a, 0.6), a, a > 1.0);
}

fn land_y(y: f32) -> f32 {
    let k = land_scale();
    return (y + max(k - 1.0, 0.0) * 0.20) / k;
}

fn shore_y() -> f32 {
    let k = land_scale();
    return LAND_SHORE * k - max(k - 1.0, 0.0) * 0.20;
}

/// The map 100 km up (x east, y north) that the curtains hang from: they follow lines of equal x of
/// this; y is how far along them a place is
fn folds(q: vec2f, t: f32) -> vec2f {
    let n1 = noise(q * 0.21 + vec2f(t * 0.010, 3.0));
    let n2 = noise(q * 0.55 + vec2f(7.0, t * 0.022));
    let n3 = noise(q * 1.45 + vec2f(t * 0.050, -t * 0.030));
    return vec2f(
        q.y + (n1 - 0.5) * 3.0 + (n2 - 0.5) * 1.5 + (n3 - 0.5) * 0.36,
        q.x + (n2 - 0.5) * 2.4 + (n3 - 0.5) * 0.9);
}

/// How bright the curtains are on the way from one place on that map to the next (the mean over
/// the way, so that no curtain falls between two steps), which curtain it is, and how far along the
/// way, 0 to 1, it is met
fn curtains(a: vec2f, b: vec2f, t: f32) -> vec3f {
    let way = abs(b.x - a.x);
    var sum = 0.0;
    var which = 0.0;
    var met = 0.0;
    for (var k = 0; k < 3; k++) {
        let fk = f32(k);
        let at = array<f32, 3>(1.45, 2.75, 5.4)[k];
        let w = array<f32, 3>(0.085, 0.12, 0.22)[k];
        let d = 0.5 * (a.x + b.x) - at;
        // sharp in front, a soft veil behind
        var c = exp(-d * d / (w * w));
        var m = 0.5;
        if (way > 0.1 * w) {
            c = 0.886 * w * abs(tanh(1.128 * (b.x - at) / w) - tanh(1.128 * (a.x - at) / w)) / way;
            // the middle of the light met on the way
            let da = (a.x - at) / w;
            let db = (b.x - at) / w;
            let mid = at + 0.5 * w * w * (exp(-da * da) - exp(-db * db)) / max(c * way, 1e-6) * sign(b.x - a.x);
            m = clamp((mid - a.x) / (b.x - a.x), 0.0, 1.0);
        }
        c += 0.10 * exp(-max(d, 0.0) * 2.2) * smoothstep(-0.10 - 0.5 * way, 0.05 + 0.5 * way, d);
        if (c > 0.004) {
            let along = mix(a.y, b.y, m);
            // bright stretches come and go along each
            c *= smoothstep(0.12, 0.62, noise(vec2f(along * 0.32 + fk * 19.0, t * 0.035 + fk * 5.0)));
            sum += c;
            which += c * fk;
            met += c * m;
        }
    }
    return vec3f(sum, which / max(sum, 1e-4), met / max(sum, 1e-4));
}

/// The night sky without stars or aurora, and in w how much of the Milky Way is here. p: from
/// the middle of the shore, in heights of the screen
fn night(p: vec2f) -> vec4f {
    let up = clamp(p.y / 0.76, 0.0, 1.0);
    var col = mix(vec3f(0.045, 0.098, 0.135), vec3f(0.014, 0.030, 0.078), pow(up, 0.65));
    col += vec3f(0.030, 0.034, 0.022) * exp(-up * 9.0);
    // the Milky Way, faint, from the lower right to the upper left
    let along = dot(p, vec2f(-0.62, 0.78));
    let off = dot(p - vec2f(0.60, 0.30), vec2f(0.78, 0.62)) + (noise(vec2f(along * 3.0, 4.0)) - 0.5) * 0.12;
    let band = exp(-off * off * 46.0);
    let dust = fbm(p * 6.5 + 20.0);
    let river = band * smoothstep(0.25, 0.75, dust);
    col += mix(vec3f(0.050, 0.060, 0.090), vec3f(0.085, 0.070, 0.072), noise(p * 9.0)) * river * 1.0;
    return vec4f(col, river);
}

/// First pass, at low resolution: the night sky toward the north and the aurora in it; in alpha
/// the Milky Way
@fragment
fn fs_aurora(in: VOut) -> @location(0) vec4f {
    let shore = shore_y();
    let dir = vec3f((in.uv.x - 0.5) * u.aspect, in.uv.y - shore, LENS);
    // the picture's lower part mirrors the upper one in the second pass; nothing to do here
    if (dir.y < 0.012) {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    let t = u.time * 0.65;
    let flat = vec2f(dir.x, dir.z) / dir.y;
    var col = vec3f(0.0);
    let steps = 46.0;
    var h0 = 1.0;
    var f0 = folds(flat, t);
    for (var i = 1.0; i < steps + 1.0; i += 1.0) {
        let h1 = 1.0 + 1.75 * pow(min(i / steps, 1.0), 1.22);
        let dh = h1 - h0;
        let q = flat * h1;
        if (q.y > 15.0) {
            break;
        }
        let f1 = folds(q, t);
        let c = curtains(f0, f1, t);
        let h = mix(h0, h1, c.z);
        let along = mix(f0.y, f1.y, c.z);
        // a thin curtain is met at one place, however long the step
        let long = abs(f1.y - f0.y) * clamp(0.12 / max(abs(f1.x - f0.x), 1e-4), 0.45, 1.0);
        h0 = h1;
        f0 = f1;
        if (c.x < 0.004) {
            continue;
        }
        // rays: the same all the way up, as the field lines they follow; finer ones than a step
        // is long would only make patterns
        let see1 = exp(-long * long * 9.0);
        let see2 = exp(-long * long * 90.0);
        let see3 = exp(-long * long * 650.0);
        let r1 = mix(0.5, noise(vec2f(along * 5.5 + t * 0.10, c.y * 13.0 + t * 0.07)), see1);
        let r2 = mix(0.5, noise(vec2f(along * 17.0 - t * 0.16, c.y * 29.0 + t * 0.13)), see2);
        let r3 = mix(0.5, noise(vec2f(along * 46.0 + t * 0.21, c.y * 41.0 - t * 0.19)), see3);
        let ray = 0.16 + 1.25 * r1 * r1 + 0.85 * r1 * r2 + 0.75 * r2 * r2 * r3;
        // where it starts, and how far up it goes, differs from ray to ray
        let e = h - 1.0 - 0.05 * r1;
        let green = smoothstep(0.0, 0.045, e) * exp(-e * mix(6.2, 2.8, r1));
        let high = smoothstep(0.16, 0.62, e) * exp(-max(e - 0.55, 0.0) * 1.9) * (0.35 + r1);
        let edge = smoothstep(-0.012, 0.012, e) * smoothstep(0.065, 0.020, e) * smoothstep(0.45, 0.8, r1);
        let light = vec3f(0.10, 1.00, 0.42) * green
            + mix(vec3f(0.05, 0.42, 0.46), vec3f(0.46, 0.13, 0.62), smoothstep(0.25, 0.85, e)) * high * 0.34
            + vec3f(0.95, 0.22, 0.62) * edge * 0.75;
        // through more air toward the horizon
        col += light * c.x * ray * dh * flat.y * exp(-q.y * 0.10);
    }
    // more agents at work, a stronger one; when one waits for an answer it turns red from the top
    col *= 6.0 * (0.75 + 0.55 * u.intensity);
    let sum = dot(col, vec3f(0.3, 0.6, 0.1));
    let red = u.alert * (0.74 + 0.16 * sin(t * 1.6));
    col = mix(col, vec3f(1.25, 0.20, 0.30) * sum, red);
    let sky = night(dir.xy);
    col += sky.rgb;
    // it goes through eight bits: the square root keeps the dark end
    col = sqrt(col / (1.0 + col));
    return vec4f(col + (hash(floor(in.pos.xy)) - 0.5) / 255.0, sky.w);
}

fn aurora_at(uv: vec2f) -> vec4f {
    let c = textureSampleLevel(low_tex, low_smp, vec2f(uv.x, 1.0 - uv.y), 0.0);
    let v = min(c.rgb * c.rgb, vec3f(0.97));
    return vec4f(v / (1.0 - v), c.a);
}

/// One layer of stars: each has its own place for good, and only its light trembles a little
fn stars(p: vec2f, cells: f32, share: f32, px: f32, bright: f32) -> vec3f {
    let g = p * cells;
    let id = floor(g);
    let k = hash(id + cells);
    if (k > share) {
        return vec3f(0.0);
    }
    let at = (id + 0.2 + 0.6 * vec2f(hash(id + cells + 71.0), hash(id + cells + 137.0))) / cells;
    // few bright ones, many faint ones
    let m = hash(id + cells + 211.0);
    let b = bright * (0.10 + 0.90 * pow(m, 7.0));
    let r = max(px * 0.80, 0.00072) * (1.0 + 0.55 * pow(m, 9.0));
    let d = (p - at) / r;
    let warm = hash(id + cells + 307.0);
    let ink = mix(vec3f(0.72, 0.83, 1.0), vec3f(1.0, 0.86, 0.70), smoothstep(0.62, 1.0, warm));
    return ink * b * exp(-dot(d, d)) * (1.0 + 0.10 * sin(u.time * (0.7 + 1.9 * warm) + m * 80.0));
}

/// The Plough and the stars around it, where they stand over the northern horizon at 65 degrees
/// when they are lowest: x, y over the shore (in heights of the screen), magnitude, warmth
const NORTHERN: array<vec4f, 13> = array<vec4f, 13>(
    vec4f(0.131, 0.690, 1.8, 0.9), vec4f(0.149, 0.568, 2.4, 0.0), vec4f(0.016, 0.493, 2.4, 0.0),
    vec4f(-0.039, 0.564, 3.3, 0.0), vec4f(-0.139, 0.556, 1.8, 0.0), vec4f(-0.223, 0.557, 2.1, 0.0),
    vec4f(-0.313, 0.469, 1.9, 0.0), vec4f(0.576, 0.576, 3.1, 0.0), vec4f(0.326, 0.706, 3.8, 0.0),
    vec4f(0.427, 0.577, 3.2, 0.4), vec4f(0.310, 0.313, 3.0, 1.0), vec4f(0.323, 0.344, 3.4, 0.0),
    vec4f(0.151, 0.331, 3.0, 0.8));

/// The stars. p: from the middle of the shore, in heights of the screen; river: how much of the
/// Milky Way is here
fn starlight(p: vec2f, px: f32, river: f32, fine: bool) -> vec3f {
    var col = vec3f(0.0);
    // fewer are seen through the thick air low down
    let clear = smoothstep(0.02, 0.42, p.y);
    var s = stars(p, 34.0, 0.34, px, 1.05) + stars(p + 5.0, 78.0, 0.42, px, 0.55);
    if (fine) {
        s += stars(p + 9.0, 150.0, 0.30 + 0.45 * river, px, 0.26 + 0.12 * river);
        for (var i = 0; i < 13; i++) {
            let n = NORTHERN[i];
            let d = (p - n.xy) / (max(px, 0.00092) * (1.75 - 0.22 * n.z));
            let q = dot(d, d);
            if (q < 60.0) {
                let b = pow(2.512, 2.2 - n.z);
                let tremble = 1.0 + 0.08 * sin(u.time * (1.1 + n.w) + n.x * 90.0);
                col += mix(vec3f(0.80, 0.89, 1.0), vec3f(1.0, 0.85, 0.66), n.w) * (min(b, 1.3) * exp(-q) + 0.045 * b * exp(-q * 0.10)) * tremble;
            }
        }
    }
    return col + s * clear;
}

/// A shooting star every minute or two, gone in a second
fn meteor(p: vec2f) -> f32 {
    let slot = floor(u.time / 23.0);
    if (hash(vec2f(slot, 5.0)) > 0.28) {
        return 0.0;
    }
    let t = (u.time - slot * 23.0 - 4.0 - 12.0 * hash(vec2f(slot, 9.0))) / 0.9;
    if (t < 0.0 || t > 1.0) {
        return 0.0;
    }
    let from0 = vec2f((hash(vec2f(slot, 13.0)) - 0.5) * u.aspect * 0.8, 0.52 + 0.20 * hash(vec2f(slot, 17.0)));
    let a = -0.35 - 0.5 * hash(vec2f(slot, 21.0));
    let way = vec2f(cos(a) * sign(hash(vec2f(slot, 25.0)) - 0.5), sin(a));
    let q = p - from0;
    let l = dot(q, way);
    let head = t * 0.34;
    let side = abs(dot(q, vec2f(-way.y, way.x)));
    let tail = smoothstep(head - 0.16, head, l) * step(l, head);
    return tail * tail * exp(-side * side / 0.0000016) * sin(t * 3.1416);
}

fn sky_at(uv: vec2f, shore: f32, px: f32, fine: bool) -> vec3f {
    let p = vec2f((uv.x - 0.5) * u.aspect, uv.y - shore);
    let glow = aurora_at(uv);
    var col = glow.rgb + starlight(p, px, glow.a, fine);
    if (fine) {
        col += vec3f(0.85, 0.95, 1.0) * meteor(p);
    }
    return col;
}

/// Bright light goes over into white, as on film
fn film(c: vec3f) -> vec3f {
    let m = max(c.r, max(c.g, c.b));
    let white = mix(c, vec3f(m), smoothstep(0.55, 2.2, m) * 0.45);
    return 1.0 - exp(-white * 1.25);
}

/// Second pass, at screen resolution: stars, the land in the aurora's light, and the sky in the water
@fragment
fn fs_aurora_comp(in: VOut) -> @location(0) vec4f {
    let shore = shore_y();
    let k = land_scale();
    let px = abs(dpdy(in.uv.y));
    let lx = 0.5 + (in.uv.x - 0.5) * u.aspect / LAND_ASPECT / k;
    let ly = land_y(in.uv.y);
    let water = in.uv.y < shore;
    var land = vec4f(0.0);
    if (ly < LAND_TOP) {
        let lod = max(log2(f32(textureDimensions(room_tex).x) * abs(dpdx(lx))), 0.0);
        land = textureSampleLevel(room_tex, pic_smp, vec2f(lx, (LAND_TOP - ly) / LAND_TOP), 0, lod);
        if (water) {
            // water takes the sky's sheen even where it mirrors the hills
            let open = smoothstep(0.18, 0.30, lx) * smoothstep(0.80, 0.70, lx) * smoothstep(0.0, 0.03, shore - in.uv.y);
            land.a *= 1.0 - 0.22 * open;
        }
    }
    var col = vec3f(0.0);
    if (land.a > 0.995) {
        // no sky is seen here
    } else if (water) {
        // it lies almost still: the nearer, the longer the ripples
        let deep = (shore - in.uv.y) / max(shore, 0.01);
        let w = vec2f(in.uv.x * u.aspect * mix(26.0, 7.0, deep), 5.0 / (0.05 + deep));
        let n = noise(w + vec2f(u.time * 0.12, u.time * 0.45)) + 0.5 * noise(w * vec2f(2.3, 1.9) + vec2f(-u.time * 0.17, u.time * 0.7)) - 0.75;
        // the water is nearer the sky's foot than its mirror image is tall
        var up = shore + (shore - in.uv.y) * mix(1.6, 2.6, deep);
        up += n * (0.012 + 0.055 * deep);
        let m = vec2f(in.uv.x + n * 0.004, min(up, 0.995));
        var soft = vec3f(0.0);
        for (var i = 0; i < 4; i++) {
            soft += sky_at(m + vec2f(0.0, (f32(i) - 1.5) * 0.014 * (0.4 + deep)), shore, px * 2.5, false) * 0.25;
        }
        col = soft * vec3f(0.60, 0.68, 0.72) * mix(0.95, 0.70, deep);
    } else {
        col = sky_at(in.uv, shore, px, true);
    }
    if (land.a > 0.0) {
        // the light all this lies in, from a few places in the sky
        var light = vec3f(0.0);
        for (var i = 0; i < 5; i++) {
            light += aurora_at(vec2f(mix(in.uv.x, 0.1 + 0.2 * f32(i), 0.6), mix(shore, 1.0, array<f32, 5>(0.35, 0.6, 0.8, 0.5, 0.42)[i]))).rgb * 0.2;
        }
        let lum = dot(land.rgb, vec3f(0.3, 0.6, 0.1));
        // starlight, and the aurora on the snow
        let lit = land.rgb * vec3f(0.20, 0.26, 0.36) + (0.25 * land.rgb + 0.75 * lum) * light * 0.95;
        col = mix(col, lit, land.a);
    }
    col = film(col);
    col *= vignette(in.uv);
    col += (hash(floor(in.pos.xy)) - 0.5) / 255.0;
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
// One betta in a tank by a window. The room, empty tank and view are one picture a season; every
// leaf, stalk and stone is a picture of its own, drawn as a quad at its own depth (tank.rs), with
// the betta (fish.wgsl) and the bubbles (foam.rs) between them. Pictures hold display values, so
// everything blends in display space, without tonemap().

const TANK_ASPECT: f32 = 16.0 / 9.0;
const SURF_BACK: f32 = 0.775;  // the surface seen from below: where it meets the back glass ..
const SURF_FRONT: f32 = 0.830; // .. and the front one

/// Screen uv to the tank picture's uv (both y up): cover the screen, cropping what's over
fn tank_uv(uv: vec2f) -> vec2f {
    if (u.aspect > TANK_ASPECT) {
        return vec2f(uv.x, 0.5 + (uv.y - 0.5) * TANK_ASPECT / u.aspect);
    }
    return vec2f(0.5 + (uv.x - 0.5) * u.aspect / TANK_ASPECT, uv.y);
}

fn tank_uv_back(b: vec2f) -> vec2f {
    if (u.aspect > TANK_ASPECT) {
        return vec2f(b.x, 0.5 + (b.y - 0.5) * u.aspect / TANK_ASPECT);
    }
    return vec2f(0.5 + (b.x - 0.5) * TANK_ASPECT / u.aspect, b.y);
}

/// First pass, at low resolution: the light. rgb is added (shafts, specks in the water), a is
/// the dancing light, for the later passes to lay over things.
@fragment
fn fs_aquarium(in: VOut) -> @location(0) vec4f {
    let b = tank_uv(in.uv);
    let p = vec2f(b.x * TANK_ASPECT, b.y);
    let t = u.time;
    // squeezed toward the bottom, where it lies on the ground
    let ca = caustic(vec2f(p.x * 5.0, p.y * mix(17.0, 6.0, smoothstep(0.1, 0.4, p.y))), t * 0.9);
    let sx = p.x + (1.0 - p.y) * 0.16;
    var shafts = pow(noise(vec2f(sx * 5.0, t * 0.10)), 2.5) + pow(noise(vec2f(sx * 14.0 + 3.0, t * 0.17)), 3.0) * 0.5;
    shafts *= smoothstep(0.1, 0.7, p.y) * smoothstep(0.815, 0.75, p.y) * in_tank(p);
    return vec4f(vec3f(1.0, 0.98, 0.94) * shafts * 0.035, ca);
}

/// 1 between the tank's side walls, seen at the front glass
fn in_tank(p: vec2f) -> f32 {
    let x = p.x / TANK_ASPECT;
    return smoothstep(0.012, 0.032, x) * smoothstep(0.989, 0.969, x);
}

@group(1) @binding(0) var low_tex: texture_2d<f32>;
@group(1) @binding(1) var low_smp: sampler;
@group(1) @binding(2) var fish_tex: texture_2d<f32>;

fn room(p: vec2f, lod: f32) -> vec4f {
    return textureSampleLevel(room_tex, pic_smp, vec2f(p.x / TANK_ASPECT, 1.0 - p.y), 0, lod);
}

/// c laid over what is there (premultiplied), as much as k says
fn over(col: vec3f, c: vec4f, k: f32) -> vec3f {
    return col * (1.0 - c.a * k) + c.rgb * k;
}

/// What falls outside the window: snow, petals, a little pollen in the sun, or leaves
fn falling(p: vec2f) -> vec4f {
    let t = u.time;
    let kind = i32(u.season + 0.5);
    var c = vec4f(0.0);
    for (var i = 0; i < 5; i++) {
        let fi = f32(i);
        // the nearer, the bigger, faster and more out of focus
        let near = fi / 4.0;
        if (kind != 0 && i % 2 == 1) {
            continue;
        }
        let cells = mix(46.0, 11.0, near) * select(0.62, 1.0, kind == 0);
        let fall = mix(0.035, 0.115, near) * array<f32, 4>(1.0, 0.65, -0.15, 0.8)[kind];
        let wind = sin(t * 0.13 + fi) * 0.05 + t * 0.012 * (1.0 + near);
        var g = (p + vec2f(wind, t * fall)) * cells;
        g.x += sin(t * (0.5 + 0.2 * fi) + floor(g.y) * 1.7) * 0.22;
        let id = floor(g);
        let k = hash(id + fi * 37.0);
        let share = array<f32, 4>(0.42, 0.13, 0.10, 0.12)[kind];
        if (k > share) {
            continue;
        }
        let o = vec2f(hash(id + fi * 37.0 + 11.0), hash(id + fi * 37.0 + 23.0)) - 0.5;
        var d = fract(g) - 0.5 - o * 0.55;
        // petals and leaves turn as they come down
        let a = t * (0.8 + 1.6 * o.x) + k * 60.0;
        if (kind == 1 || kind == 3) {
            d = vec2f(d.x * cos(a) - d.y * sin(a), (d.x * sin(a) + d.y * cos(a)) * (1.5 + 0.9 * sin(a * 1.3)));
        }
        let r = mix(0.10, 0.17, hash(id + 5.0)) * select(0.8, 1.0, kind == 0);
        let m = smoothstep(r, r * mix(0.45, 0.10, near), length(d)) * mix(0.95, 0.60, near);
        let tone = hash(id + 61.0);
        var ink = vec3f(1.0, 1.0, 1.0);
        if (kind == 1) { ink = mix(vec3f(1.0, 0.86, 0.90), vec3f(0.98, 0.76, 0.83), tone); }
        if (kind == 2) { ink = vec3f(1.0, 0.97, 0.80); }
        if (kind == 3) { ink = mix(vec3f(0.80, 0.30, 0.10), vec3f(0.92, 0.66, 0.16), tone); }
        c = vec4f(c.rgb * (1.0 - m) + ink * m, c.a + m * (1.0 - c.a));
    }
    return c;
}

fn vignette(uv: vec2f) -> f32 {
    let v = uv - 0.5;
    return 1.0 - dot(v, v) * 0.22;
}

/// Second pass, at screen resolution: the room, the view and the empty tank
@fragment
fn fs_aquarium_comp(in: VOut) -> @location(0) vec4f {
    let light = textureSample(low_tex, low_smp, vec2f(in.uv.x, 1.0 - in.uv.y));
    let b = tank_uv(in.uv);
    let p = vec2f(b.x * TANK_ASPECT, b.y);
    let t = u.time;
    let px = max(abs(dpdx(p.x)), 1e-6);
    let lod = max(log2(f32(textureDimensions(room_tex).y) * px), 0.0);

    // ripples run over the surface, finer and slower toward the back glass; what it mirrors
    // moves with them
    let near = clamp((p.y - SURF_BACK) / (SURF_FRONT - SURF_BACK), 0.0, 1.0);
    let calm = smoothstep(SURF_BACK - 0.004, SURF_BACK + 0.03, p.y) * smoothstep(SURF_FRONT + 0.003, SURF_FRONT - 0.010, p.y) * in_tank(p);
    var rip = vec2f(0.0);
    if (calm > 0.0) {
        rip = ripple(p, near);
    }
    let q = p + vec2f(rip.x * 0.030, rip.y * 0.020) * calm;
    let pic = room(q, lod);
    var col = pic.rgb;
    // the picture's alpha tells what is window (above) and what is sand (below)
    if (p.y > 0.28) {
        if (pic.a > 0.01) {
            let f = falling(q);
            col = over(col, f, pic.a * mix(1.0, 0.55, calm));
        }
    } else {
        col *= 1.0 + pic.a * (smoothstep(0.0, 1.0, light.a) - 0.2) * 0.10;
    }
    col += vec3f(1.0) * pow(clamp(rip.x + rip.y + 0.20, 0.0, 1.0), 5.0) * 0.35 * calm;
    col += light.rgb;
    col *= vignette(in.uv);
    // half a step of noise, so gradients show no bands
    col += (hash(floor(in.pos.xy)) - 0.5) / 255.0;
    return vec4f(col, 1.0);
}

fn ripple(p: vec2f, near: f32) -> vec2f {
    let q = vec2f(p.x * mix(10.0, 5.0, near), 9.0 / (0.16 + near));
    let t = u.time;
    return vec2f(noise(q + vec2f(t * 0.35, t * 0.5)), noise(q * 1.9 + vec2f(-t * 0.45, t * 0.7) + 9.0)) - 0.5;
}

struct Piece {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,   // where on the backdrop
    @location(1) at: vec2f,  // where in its box: 0..1 across, 0..1 up
    @location(2) @interpolate(flat) uv: vec4f,
    @location(3) @interpolate(flat) more: vec4f, // depth, sway, phase, kind
    @location(4) @interpolate(flat) surf: f32,
    @location(5) @interpolate(flat) tall: f32,
    @location(6) @interpolate(flat) lit: f32,
    @location(7) @interpolate(flat) sand: f32,
};

const STRIPS: u32 = 12u;

@vertex
fn vs_piece(
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4f,
    @location(1) uv: vec4f,
    @location(2) more: vec4f,
    @location(3) extra: vec4f,
) -> Piece {
    var corner = array<vec2f, 6>(vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(0.0, 1.0), vec2f(0.0, 1.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0));
    let c = corner[vi % 6u];
    var at = vec2f(c.x, (f32(vi / 6u) + c.y) / f32(STRIPS));
    // what stands in the tank is mirrored in the surface above it: room for that too
    let solid = more.w < 0.5;
    if (solid) {
        let mirror = (2.0 * extra.y - SURF_FRONT - rect.y) / rect.w;
        if (mirror < 1.0) {
            at.y *= max((SURF_FRONT + 0.01 - rect.y) / rect.w, 1.0);
        }
    }
    let t = u.time;
    var q = vec2f((at.x - 0.5) * rect.z, at.y * rect.w);
    q = vec2f(q.x * cos(extra.x) + q.y * sin(extra.x), q.y * cos(extra.x) - q.x * sin(extra.x));
    if (more.y > 0.0 && solid) {
        // slow swells cross the tank, each leaf a little out of step and bending more toward its
        // tip; and the betta's wash carries those it passes close by
        let h = min(at.y, 1.0);
        let swell = sin(t * 0.55 + rect.x * 3.1 + more.x * 2.0) * 0.55
            + sin(t * 0.90 + more.z) * 0.32
            + sin(t * 1.55 + more.z * 2.3 - h * 2.2) * 0.17;
        let d = rect.xy + q - u.betta[0].xy;
        let dz = (more.x - u.betta[0].w) / 0.22;
        let wash = u.betta[1].xy * exp(-dot(d, d) / 0.035 - dz * dz);
        let push = swell * pow(h, 1.6) * 0.075 * rect.w * more.y + wash.x * h * 0.22 * more.y;
        q += vec2f(push, -abs(push) * 0.22 + wash.y * h * 0.08 * more.y);
    }
    // the eye drifts a hair from side to side, and near things slide over far ones
    let eye = (sin(t * 0.09) * 0.006 + sin(t * 0.053) * 0.004) * (0.6 - more.x);
    let p = rect.xy + q + vec2f(eye, 0.0);
    let screen = tank_uv_back(vec2f(p.x / TANK_ASPECT, p.y));
    var o: Piece;
    o.pos = vec4f(screen * 2.0 - 1.0, 0.0, 1.0);
    o.p = p;
    o.at = at;
    o.uv = uv;
    o.more = more;
    o.surf = extra.y;
    o.tall = rect.w;
    o.lit = extra.z;
    o.sand = extra.w;
    return o;
}

/// Third pass: everything in the tank, back to front, each over what is behind it
@fragment
fn fs_piece(in: Piece) -> @location(0) vec4f {
    let grad = vec2f(length(vec2f(dpdx(in.at.x), dpdy(in.at.x))), length(vec2f(dpdx(in.at.y), dpdy(in.at.y))));
    let screen = tank_uv_back(vec2f(in.p.x / TANK_ASPECT, in.p.y));
    let light = textureSampleLevel(low_tex, low_smp, vec2f(screen.x, 1.0 - screen.y), 0.0);
    let vig = vignette(screen);
    let z = in.more.x;
    let kind = i32(in.more.w + 0.5);
    let mist = vec3f(0.80, 0.80, 0.78);

    if (kind == 0) {
        var at = in.at;
        var k = 1.0;
        var blur = abs(z - 0.32) * 1.1;
        if (in.p.y > in.surf) {
            if (in.p.y < SURF_FRONT) {
                // from below, the surface is a mirror
                let near = clamp((in.p.y - SURF_BACK) / (SURF_FRONT - SURF_BACK), 0.0, 1.0);
                let rip = ripple(in.p, near);
                at.y -= 2.0 * (in.p.y - in.surf) / in.tall + rip.y * 0.05 / in.tall;
                at.x += rip.x * 0.35;
                k = 0.50 * smoothstep(SURF_FRONT, SURF_FRONT - 0.008, in.p.y);
                blur += 1.5;
            } else {
                // and over it, things stand a little aside
                at.x += 0.10;
                k = smoothstep(SURF_FRONT + 0.001, SURF_FRONT + 0.005, in.p.y);
            }
        }
        let size = vec2f(textureDimensions(things_tex)) * abs(in.uv.zw - in.uv.xy);
        let lod = max(log2(max(length(grad * size) * 0.7071, 1e-4)), 0.0) + blur;
        if (at.y > 1.0 || at.y < 0.0 || at.x < 0.0 || at.x > 1.0) {
            return vec4f(0.0);
        }
        let c = textureSampleLevel(things_tex, pic_smp, mix(in.uv.xy, in.uv.zw, vec2f(at.x, 1.0 - at.y)), lod);
        // lit from above, darker down among the others, and paler with the water between
        let high = smoothstep(0.02, 0.62, in.p.y);
        var rgb = mix(vec3f(dot(c.rgb, vec3f(0.3, 0.6, 0.1))), c.rgb, 0.86) * in.lit * (0.62 + 0.40 * high + 0.14 * light.a * high);
        rgb = mix(rgb, mist * c.a, 0.03 + 0.17 * z);
        // the foot goes into the sand
        return vec4f(rgb * vig, c.a) * k * smoothstep(-0.004, 0.006, in.p.y - in.sand - 0.010 * noise(in.p * 60.0));
    }
    if (kind == 1) {
        let q = vec2f(in.at.x, in.at.y) * 2.0 - 1.0;
        return vec4f(vec3f(0.10, 0.08, 0.06), 1.0) * in.more.y * pow(max(1.0 - dot(q, q), 0.0), 1.5);
    }
    if (kind == 2) {
        return bubble(in, grad.x, vig);
    }
    // the betta, from the picture fish.wgsl has drawn of it
    var at = in.at;
    var k = 1.0;
    if (kind == 4) {
        if (in.p.y < in.surf || in.p.y > SURF_FRONT) {
            return vec4f(0.0);
        }
        let near = clamp((in.p.y - SURF_BACK) / (SURF_FRONT - SURF_BACK), 0.0, 1.0);
        at += ripple(in.p, near) * vec2f(0.05, 0.06);
        k = 0.42;
    }
    let f = textureSampleLevel(fish_tex, low_smp, mix(in.uv.xy, in.uv.zw, vec2f(at.x, 1.0 - at.y)), 0.0);
    // light ripples along its back; further off it pales a little
    let up = clamp((in.at.y - 0.5) * 2.5 + 0.55, 0.0, 1.0);
    let lit = 0.94 + 0.45 * up * light.a;
    return vec4f(mix(f.rgb * lit, mist * f.a, 0.10 * z) * vig, f.a) * k;
}

/// A bubble is a lens the wrong way round: in its middle one sees everything behind it, small;
/// toward the rim it mirrors what is around, the window bright above and the dark below
fn bubble(in: Piece, px: f32, vig: f32) -> vec4f {
    let q = (in.at * 2.0 - 1.0) * 1.15;
    let d = length(q);
    let soft = max(px * 2.0, 0.02);
    let cover = smoothstep(1.0 + soft, 1.0 - soft, d);
    if (cover <= 0.0) {
        return vec4f(0.0);
    }
    let bend = d * d * d;
    let through = room(in.p + q * (0.05 + 0.22 * bend), 3.0).rgb;
    let round = room(vec2f(0.95, 0.50) + vec2f(q.x * 0.55, q.y * 0.38) * bend, 5.0).rgb;
    let rim = smoothstep(0.62, 0.98, d);
    var c = mix(through * 1.04, round * mix(0.55, 1.25, smoothstep(-0.9, 0.9, q.y)), rim);
    // a thin dark line where it turns the light away altogether
    c *= 1.0 - 0.45 * smoothstep(0.80, 0.93, d) * smoothstep(1.02, 0.95, d) * smoothstep(0.7, -0.3, q.y);
    // the window, small and curved, up on the left; its echo down on the right
    let w = (q - vec2f(-0.36, 0.44)) / vec2f(0.20, 0.17);
    let pane = smoothstep(1.0, 0.55, max(abs(w.x + w.y * 0.25), abs(w.y - w.x * 0.2)));
    let echo = smoothstep(0.16, 0.0, abs(d - 0.76)) * smoothstep(0.75, 1.0, dot(normalize(q + vec2f(1e-4)), vec2f(0.62, -0.78)));
    c += vec3f(1.0, 0.99, 0.96) * (0.85 * pane + 0.40 * echo);
    // clear in the middle, so what is behind it shows
    var a = cover * mix(0.30, 0.92, max(rim, max(pane, echo * 0.7)));
    // the nest's are coated in slime: many together make a pale foam
    if (in.more.y > 0.0) {
        c = mix(c, vec3f(0.94, 0.95, 0.95) * mix(0.80, 1.05, smoothstep(-1.0, 1.0, q.y)), 0.52 * (1.0 - pane));
        a = max(a, cover * 0.62);
    }
    return vec4f(min(c, vec3f(1.0)) * vig * a, a);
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
