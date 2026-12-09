struct CameraUniforms {
    view_proj_jittered: mat4x4<f32>,
    view_proj_unjittered: mat4x4<f32>,
    prev_view_proj_unjittered: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir_intensity: vec4<f32>,
    jitter_and_frame: vec4<f32>,
};

@group(0) @binding(0) var rt_color_low: texture_2d<f32>;
@group(0) @binding(1) var g_motion_reactive: texture_2d<f32>;
@group(0) @binding(2) var history_in: texture_2d<f32>;
@group(0) @binding(3) var linear_sampler: sampler;
@group(0) @binding(4) var history_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var g_depth: texture_depth_2d;
@group(0) @binding(6) var<uniform> cam: CameraUniforms;

fn rgb_to_ycocg(c: vec3<f32>) -> vec3<f32> {
    let y = dot(c, vec3<f32>(0.25, 0.5, 0.25));
    let co = dot(c, vec3<f32>(0.5, 0.0, -0.5));
    let cg = dot(c, vec3<f32>(-0.25, 0.5, -0.25));
    return vec3<f32>(y, co, cg);
}

fn ycocg_to_rgb(c: vec3<f32>) -> vec3<f32> {
    let tmp = c.x - c.z;
    return vec3<f32>(tmp + c.y, c.x + c.z, tmp - c.y);
}

// Amostragem bicúbica Catmull-Rom 5-tap (padrão FSR 2.2 / TSR) para reconstrução nítida sem ringing.
fn sample_history_catmull_rom(uv: vec2<f32>, tex_dims: vec2<f32>) -> vec3<f32> {
    let sample_pos = uv * tex_dims;
    let tex_pos1 = floor(sample_pos - 0.5) + 0.5;
    let f = sample_pos - tex_pos1;

    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);

    let w12 = w1 + w2;
    let offset12 = w2 / max(w12, vec2<f32>(1e-5));

    let tex_pos0 = tex_pos1 - 1.0;
    let tex_pos3 = tex_pos1 + 2.0;
    let tex_pos12 = tex_pos1 + offset12;

    let inv_size = 1.0 / tex_dims;
    let uv0 = clamp(tex_pos0 * inv_size, vec2<f32>(0.0), vec2<f32>(1.0));
    let uv3 = clamp(tex_pos3 * inv_size, vec2<f32>(0.0), vec2<f32>(1.0));
    let uv12 = clamp(tex_pos12 * inv_size, vec2<f32>(0.0), vec2<f32>(1.0));

    var result = vec3<f32>(0.0);
    result += textureSampleLevel(history_in, linear_sampler, vec2<f32>(uv12.x, uv0.y), 0.0).rgb * (w12.x * w0.y);
    result += textureSampleLevel(history_in, linear_sampler, vec2<f32>(uv0.x, uv12.y), 0.0).rgb * (w0.x * w12.y);
    result += textureSampleLevel(history_in, linear_sampler, vec2<f32>(uv12.x, uv12.y), 0.0).rgb * (w12.x * w12.y);
    result += textureSampleLevel(history_in, linear_sampler, vec2<f32>(uv3.x, uv12.y), 0.0).rgb * (w3.x * w12.y);
    result += textureSampleLevel(history_in, linear_sampler, vec2<f32>(uv12.x, uv3.y), 0.0).rgb * (w12.x * w3.y);

    let total_w = (w12.x * w0.y) + (w0.x * w12.y) + (w12.x * w12.y) + (w3.x * w12.y) + (w12.x * w3.y);
    return max(result / max(total_w, 1e-4), vec3<f32>(0.0));
}

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let out_dims = textureDimensions(history_out);
    if (gid.x >= out_dims.x || gid.y >= out_dims.y) { return; }

    let out_dims_f = vec2<f32>(out_dims);
    let uv = (vec2<f32>(gid.xy) + 0.5) / out_dims_f;
    let mr = textureSampleLevel(g_motion_reactive, linear_sampler, uv, 0.0);
    let motion = mr.xy;
    let reactive = mr.z;

    let unjitter_uv = clamp(uv - cam.jitter_and_frame.xy * 0.5, vec2<f32>(0.0), vec2<f32>(1.0));
    let current_rgb = textureSampleLevel(rt_color_low, linear_sampler, unjitter_uv, 0.0).rgb;
    let history_uv = uv + motion;

    if (any(history_uv < vec2<f32>(0.0)) || any(history_uv > vec2<f32>(1.0))) {
        textureStore(history_out, vec2<i32>(gid.xy), vec4<f32>(current_rgb, 1.0));
        return;
    }

    let low_dims = vec2<f32>(textureDimensions(rt_color_low));
    let low_dims_i = vec2<i32>(low_dims);
    let depth_coord = clamp(vec2<i32>(uv * low_dims), vec2<i32>(0), low_dims_i - vec2<i32>(1));
    let center_depth = textureLoad(g_depth, depth_coord, 0);
    let right_depth = textureLoad(g_depth, clamp(depth_coord + vec2<i32>(1, 0), vec2<i32>(0), low_dims_i - 1), 0);
    let down_depth = textureLoad(g_depth, clamp(depth_coord + vec2<i32>(0, 1), vec2<i32>(0), low_dims_i - 1), 0);
    let depth_edge = clamp((abs(center_depth - right_depth) + abs(center_depth - down_depth)) * 25.0, 0.0, 1.0);

    let texel = 1.0 / low_dims;
    var m1 = vec3<f32>(0.0);
    var m2 = vec3<f32>(0.0);

    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let s_uv = clamp(unjitter_uv + vec2<f32>(f32(x), f32(y)) * texel, vec2<f32>(0.0), vec2<f32>(1.0));
            let s_ycocg = rgb_to_ycocg(textureSampleLevel(rt_color_low, linear_sampler, s_uv, 0.0).rgb);
            m1 += s_ycocg;
            m2 += s_ycocg * s_ycocg;
        }
    }

    let mean = m1 / 9.0;
    let stddev = sqrt(max(m2 / 9.0 - mean * mean, vec3<f32>(0.0)));
    let gamma = mix(1.25, 0.75, depth_edge);
    let aabb_min = mean - gamma * stddev;
    let aabb_max = mean + gamma * stddev;

    let hist_rgb = sample_history_catmull_rom(history_uv, out_dims_f);
    let clamped_hist_ycocg = clamp(rgb_to_ycocg(hist_rgb), aabb_min, aabb_max);
    let clamped_hist_rgb = max(ycocg_to_rgb(clamped_hist_ycocg), vec3<f32>(0.0));

    let motion_pixels = length(motion * out_dims_f);
    let velocity_factor = clamp(motion_pixels / 12.0, 0.0, 1.0);
    let base_alpha = mix(0.07, 0.45, max(velocity_factor, depth_edge * 0.5));
    let alpha = mix(base_alpha, 0.68, reactive);
    let accumulated = mix(clamped_hist_rgb, current_rgb, alpha);

    textureStore(history_out, vec2<i32>(gid.xy), vec4<f32>(accumulated, 1.0));
}
