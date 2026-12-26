// The betta, drawn from its mesh (fish.rs) in the pose worked out by betta.rs. It goes into a
// picture of its own, which scene.wgsl then sets in the tank and mirrors in the surface.

const K: f32 = 0.6394;
const SNOUT_X: f32 = 1305.7;
const TAIL_X: f32 = 549.9;
const AXIS_Y: f32 = 476.4;
const SLIM: f32 = 0.86;
const UNIT: f32 = 1400.0; // mesh lengths to one of betta.rs's body units
const NODES: i32 = 24;

struct Pose {
    // the spine from snout to fin tips, evenly spaced: x right, depth away, cos and sin of the
    // heading there (0 right, a quarter turn toward the viewer)
    spine: array<vec4f, 24>,
    // and its height there, cos and sin of how far it points up, and how far it leans over
    rise: array<vec4f, 24>,
    // left and right breast fin: how far out (radians), feathering, ripple phase, spread
    fins: array<vec4f, 2>,
    // gaze: left eye x (toward the snout), y (down); right eye
    eyes: vec4f,
    // gill 0..1, mouth 0..1, fins folded back, fins trembling
    life: vec4f,
    // tail beat phase and reach, slow drift phase, fins swung sideways
    wave: vec4f,
    // spare, how far the view looks down on it, drift reach, first spine node's u
    body: vec4f,
};
@group(0) @binding(0) var<uniform> pose: Pose;
@group(0) @binding(1) var skin_tex: texture_2d<f32>;
@group(0) @binding(2) var fin_tex: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;

struct V {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) normal: vec3f,
    @location(2) @interpolate(flat) kind: vec2f, // side, 0 body or 1 breast fin
    @location(3) out: f32,
};

/// Fish coordinates (forward, up, to its right; body units from its middle) to the view's
fn place(a: f32, h: f32, z: f32) -> vec3f {
    let half = (SNOUT_X - TAIL_X) * 0.5 / UNIT;
    let uu = (half - a) / (2.0 * half);
    let f = clamp((uu - pose.body.w) / 0.08, 0.0, f32(NODES) - 1.001);
    let i = i32(f);
    // round the bend, not from corner to corner
    let n = mix(pose.spine[i], pose.spine[i + 1], f - f32(i));
    let r = mix(pose.rise[i], pose.rise[i + 1], f - f32(i));
    // its up and its side there, x, up, away
    let up0 = vec3f(-n.z * r.z, r.y, n.w * r.z);
    let side0 = vec3f(n.w, 0.0, n.z);
    let cl = cos(r.w);
    let sl = sin(r.w);
    let p = vec3f(n.x, r.x, n.y) + h * (up0 * cl + side0 * sl) + z * (side0 * cl - up0 * sl);
    // seen a little from above
    let ce = cos(pose.body.y);
    let se = sin(pose.body.y);
    return vec3f(p.x, p.y * ce + p.z * se, p.z * ce - p.y * se);
}

fn bump(p: vec2f, c: vec2f, r: vec2f) -> f32 {
    let q = (p - c * K) / (r * K);
    return exp(-dot(q, q));
}

fn body_at(x0: f32, y0: f32, fin: f32, thick: f32, side: f32, root: vec2f) -> vec3f {
    var x = x0;
    var y = y0;
    let u = (SNOUT_X - x) / (SNOUT_X - TAIL_X);
    let angle = atan2(y - AXIS_Y, x - TAIL_X - 245.0);
    let gill = pose.life.x;
    let mouth = pose.life.y;
    let fold = clamp(pose.life.z, 0.0, 1.0);
    let ph = pose.wave.z;
    let drift = pose.body.z;

    // the jaw drops, the lips push out a little
    let q = vec2f(x0, y0) / K;
    let jaw = smoothstep(1945.0, 2020.0, q.x) * smoothstep(724.0, 750.0, q.y);
    let lip = smoothstep(1970.0, 2030.0, q.x);
    y += mouth * (jaw * 11.0 - lip * (1.0 - jaw) * 3.0);
    x += mouth * lip * 4.0;
    // the gill covers lift, the throat swells
    let cover = bump(vec2f(x0, y0), vec2f(1706.0, 765.0), vec2f(85.0, 120.0));
    let throat = bump(vec2f(x0, y0), vec2f(1790.0, 895.0), vec2f(110.0, 50.0));
    x -= gill * cover * 3.5;
    y += gill * throat * 7.0;

    // the fins close like fans: each ray swings back about its root until they trail together.
    // The body is drawn a little slimmer than its picture
    if (fin > 0.0) {
        let d = vec2f(x, y) - root;
        let ray = atan2(d.y, -d.x) * (1.0 - fold * (0.76 + 0.05 * fin));
        x = root.x - length(d) * cos(ray);
        y = AXIS_Y + (root.y - AXIS_Y) * SLIM + length(d) * sin(ray);
    } else {
        y = AXIS_Y + (y - AXIS_Y) * SLIM;
    }
    // slow waves run out through them, in their plane ...
    x += drift * 15.0 * pow(fin, 1.2) * cos(ph - 4.6 * fin - 2.0 * u);
    y += drift * 21.0 * pow(fin, 1.2) * sin(ph - 4.0 * fin - 2.6 * u);
    y += drift * 9.0 * pow(fin, 1.3) * sin(ph * 1.73 + 7.0 * angle - 3.0 * fin);
    y += (pose.life.w * 6.0 + drift * 2.0) * fin * fin * sin(pose.wave.x * 0.5 + ph * 2.0 + 16.0 * angle);

    // ... and sideways, with the body's own beat, which starts small behind the gills and grows;
    // the head swings a little the other way
    let reach = pose.wave.y;
    var z = reach * (pow(max(u - 0.12, 0.0), 1.6) * sin(pose.wave.x - 3.6 * u) - 0.09 * (1.0 - smoothstep(0.0, 0.5, u)) * sin(pose.wave.x - 0.6));
    z += drift * 46.0 * pow(fin, 1.3) * sin(ph - 4.4 * fin - 2.2 * u);
    z += drift * 20.0 * pow(fin, 1.5) * sin(ph * 1.41 + 5.0 * angle - 2.0 * fin);
    z += (9.0 + 13.0 * fold) * fin * sin(26.0 * angle + 0.8 * sin(ph));
    z += pose.wave.w * 150.0 * pow(fin, 1.2) * (0.75 + 0.35 * sin(angle));
    z += side * (thick * (1.0 + 0.05 * gill * throat) + gill * (1.0 + 1.3 * smoothstep(0.5, 1.0, gill)) * cover * 13.0);

    let middle = (SNOUT_X + TAIL_X) * 0.5;
    return place((x - middle) / UNIT, (AXIS_Y - y) / UNIT, z / UNIT);
}

fn fin_at(r: f32, w0: f32, far: f32, side: f32) -> vec3f {
    let f = pose.fins[select(0, 1, side > 0.0)];
    // the tip lags the root
    let open = f.x - 0.22 * far * far * cos(f.z);
    let w = w0 * f.w * (1.0 - 0.18 * (1.0 - far));
    let twist = f.y * far;
    let ripple = 6.0 * pow(far, 1.5) * sin(0.085 * w0 + f.z - 1.2);
    let x = 1650.0 * K - r * cos(open) * 0.978 - w * 0.125;
    let y = 805.0 * K + w * cos(twist) + r * 0.208;
    // folding in, it lies along the flank instead of going through it
    let off = r * sin(open) + w * sin(twist) * 0.8 + ripple;
    let z = side * (52.0 + max(off, 30.0 * smoothstep(0.0, 0.3, far)));
    let middle = (SNOUT_X + TAIL_X) * 0.5;
    return place((x - middle) / UNIT, (AXIS_Y - y) / UNIT, z / UNIT);
}

@vertex
fn vs(@location(0) at: vec4f, @location(1) more: vec4f, @location(2) uv: vec2f, @location(3) root: vec2f) -> V {
    var p: vec3f;
    var a: vec3f;
    var b: vec3f;
    let e = 3.0;
    if (more.w > 0.5) {
        p = fin_at(at.x, at.y, at.z, more.z);
        a = fin_at(at.x + e, at.y, at.z, more.z);
        b = fin_at(at.x, at.y + e, at.z, more.z);
    } else {
        p = body_at(at.x, at.y, at.z, at.w, more.z, root);
        a = body_at(at.x + e, at.y, at.z, at.w + more.x * e, more.z, root + vec2f(e, 0.0) * select(0.0, 1.0, at.z == 0.0));
        b = body_at(at.x, at.y + e, at.z, at.w + more.y * e, more.z, root + vec2f(0.0, e) * select(0.0, 1.0, at.z == 0.0));
    }
    var o: V;
    let near = 3.0 / (3.0 + p.z);
    o.pos = vec4f(p.x * near / 0.70, p.y * near / 0.56, 0.5 + 0.6 * p.z, 1.0);
    o.uv = uv;
    o.normal = cross(a - p, b - p) * 1.0e4;
    o.kind = more.zw;
    o.out = at.z;
    return o;
}

fn shade(in: V) -> vec4f {
    var c: vec4f;
    var uv = in.uv;
    let px = uv * vec2f(2304.0, 1728.0);
    var glint = 0.0;
    var dark = 1.0;
    if (in.kind.y > 0.5) {
        // clear, with dark rays: hardly more than a shimmer
        c = textureSample(fin_tex, smp, uv);
        let rays = dot(c.rgb, vec3f(0.33)) / max(c.a, 0.05);
        c = vec4f(vec3f(0.11, 0.11, 0.125) * (0.35 + 1.1 * rays), 1.0) * c.a * (0.12 + 0.42 * smoothstep(0.75, 0.35, rays));
    } else {
        // the eyeball turns in its socket: the iris slides, the rim stays
        let d = px - vec2f(1889.0, 745.0);
        let r = length(d);
        let gaze = select(pose.eyes.zw, pose.eyes.xy, in.kind.x < 0.0);
        uv -= gaze * 17.0 * smoothstep(50.0, 36.0, r) / vec2f(2304.0, 1728.0);
        c = textureSample(skin_tex, smp, uv);
        // a black eye: the iris barely shows round the pupil, and the light on it tells where it looks
        let ir = length(d - gaze * 17.0);
        let ball = smoothstep(54.0, 46.0, r);
        let iris = smoothstep(21.0, 27.0, ir) * smoothstep(44.0, 36.0, ir);
        let grey = dot(c.rgb, vec3f(0.3, 0.6, 0.1));
        c = vec4f(mix(c.rgb, vec3f(0.55, 0.60, 0.68) * grey * (0.10 + 0.14 * iris), ball), c.a);
        let g = d - vec2f(9.0, -17.0) - gaze * 7.0;
        glint = 0.85 * smoothstep(7.5, 3.0, length(g));
        // a dark gap opens behind the gill cover, and between the lips
        let w = (px - vec2f(1790.0, 765.0)) / vec2f(118.0, 118.0);
        let behind = smoothstep(0.10, 0.0, abs(length(w) - 1.0)) * smoothstep(0.1, -0.4, w.x);
        let m0 = vec2f(1985.0, 785.0);
        let m1 = vec2f(2030.0, 726.0);
        let t = clamp(dot(px - m0, m1 - m0) / dot(m1 - m0, m1 - m0), 0.0, 1.0);
        let lips = smoothstep(11.0, 3.0, length(px - mix(m0, m1, t)));
        dark = (1.0 - 0.65 * behind * pose.life.x) * (1.0 - 0.8 * lips * pose.life.y);
    }
    var n = normalize(in.normal);
    if (n.z > 0.0) {
        n = -n;
    }
    // the picture brings its own light, for the most part; the lamp overhead does the rest
    let lamp = normalize(vec3f(0.15, 0.85, -0.55));
    let lum = dot(c.rgb, vec3f(0.3, 0.6, 0.1));
    let body = 1.0 - smoothstep(0.0, 0.12, in.out);
    let facing = clamp(-n.z, 0.0, 1.0);
    var rgb = c.rgb * dark * (0.74 + 0.42 * max(dot(n, lamp), 0.0) + 0.10 * facing);
    let half_v = normalize(lamp + vec3f(0.0, 0.0, -1.0));
    let gloss = pow(max(dot(n, half_v), 0.0), 22.0);
    // scales flash where the light grazes them, steel blue to gold with the angle
    let sheen = mix(vec3f(0.55, 0.72, 0.95), vec3f(1.0, 0.82, 0.45), smoothstep(0.2, 0.9, facing));
    if (in.kind.y < 0.5) {
        rgb += sheen * gloss * body * c.a * (0.03 + 1.1 * lum) * 0.22;
        rgb += vec3f(0.95, 1.0, 0.98) * glint * c.a;
    }
    return vec4f(min(rgb, vec3f(1.0)), c.a);
}

// what is solid first, keeping its depth; then what light comes through, over it
@fragment
fn fs_solid(in: V) -> @location(0) vec4f {
    let c = shade(in);
    if (c.a < 0.93) {
        discard;
    }
    return c;
}

@fragment
fn fs_clear(in: V) -> @location(0) vec4f {
    let c = shade(in);
    if (c.a >= 0.93 || c.a < 0.01) {
        discard;
    }
    return c;
}
