struct PostUniforms {
    sharpness: f32,
    exposure: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(0) @binding(0) var history_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> post: PostUniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0)
    );
    var out: VsOut;
    out.pos = vec4<f32>(pos[vid], 0.0, 1.0);
    out.uv = vec2<f32>(pos[vid].x * 0.5 + 0.5, 0.5 - pos[vid].y * 0.5);
    return out;
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn tonemap_hdr(hdr: vec3<f32>, exposure: f32) -> vec3<f32> {
    return aces_filmic(max(hdr, vec3<f32>(0.0)) * exp2(exposure));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(history_tex));
    let coord = clamp(vec2<i32>(in.uv * vec2<f32>(dims)), vec2<i32>(0), dims - vec2<i32>(1));

    // Aplica Exposure + ACES Filmic antes do RCAS para manter valores estritamente em [0, 1]
    // e evitar divisao por zero / NaN em emissores HDR, metais e vidros.
    let c = tonemap_hdr(textureLoad(history_tex, coord, 0).rgb, post.exposure);
    let n = tonemap_hdr(textureLoad(history_tex, clamp(coord + vec2<i32>( 0, -1), vec2<i32>(0), dims - 1), 0).rgb, post.exposure);
    let s = tonemap_hdr(textureLoad(history_tex, clamp(coord + vec2<i32>( 0,  1), vec2<i32>(0), dims - 1), 0).rgb, post.exposure);
    let e = tonemap_hdr(textureLoad(history_tex, clamp(coord + vec2<i32>( 1,  0), vec2<i32>(0), dims - 1), 0).rgb, post.exposure);
    let w = tonemap_hdr(textureLoad(history_tex, clamp(coord + vec2<i32>(-1,  0), vec2<i32>(0), dims - 1), 0).rgb, post.exposure);

    let min_rgb = min(min(n, s), min(e, min(w, c)));
    let max_rgb = max(max(n, s), max(e, max(w, c)));

    let hit_min = min_rgb / (4.0 * max_rgb + 1e-4);
    let hit_max = (1.0 - max_rgb) / (4.0 * min_rgb - 4.0 - 1e-4);
    let lobe = max(-hit_min, hit_max);
    let weight = clamp(lobe, vec3<f32>(-0.1875), vec3<f32>(0.0)) * post.sharpness;

    let sharpened = clamp((c + (n + s + e + w) * weight) / (1.0 + 4.0 * weight), vec3<f32>(0.0), vec3<f32>(1.0));
    let srgb = pow(sharpened, vec3<f32>(1.0 / 2.2));

    return vec4<f32>(srgb, 1.0);
}
