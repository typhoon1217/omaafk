// 낮은 해상도 장면 텍스처를 화면 크기로 부드럽게 확대한다.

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

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_smp: sampler;

@fragment
fn fs_blit(in: VOut) -> @location(0) vec4f {
    return textureSample(src_tex, src_smp, vec2f(in.uv.x, 1.0 - in.uv.y));
}
