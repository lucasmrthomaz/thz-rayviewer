struct CameraUniforms {
    view_proj_jittered: mat4x4<f32>,
    view_proj_unjittered: mat4x4<f32>,
    prev_view_proj_unjittered: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir_intensity: vec4<f32>,
    jitter_and_frame: vec4<f32>,
};

@group(0) @binding(0) var<uniform> cam: CameraUniforms;

struct MaterialUniforms {
    base_color: vec4<f32>,
    emissive: vec4<f32>,
    params: vec4<f32>,
};
@group(1) @binding(0) var<uniform> mat: MaterialUniforms;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) curr_clip_unjittered: vec4<f32>,
    @location(3) prev_clip_unjittered: vec4<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let wp = vec4<f32>(in.position, 1.0);
    out.clip_pos = cam.view_proj_jittered * wp;
    out.world_pos = in.position;
    out.world_normal = normalize(in.normal);
    out.curr_clip_unjittered = cam.view_proj_unjittered * wp;
    out.prev_clip_unjittered = cam.prev_view_proj_unjittered * wp;
    return out;
}

struct GBufferOutput {
    @location(0) albedo_metallic: vec4<f32>,
    @location(1) normal_roughness: vec4<f32>,
    @location(2) motion_reactive: vec4<f32>,
};

@fragment
fn fs_main(in: VertexOutput) -> GBufferOutput {
    var out: GBufferOutput;
    var n = normalize(in.world_normal);
    if (dot(n, cam.camera_pos.xyz - in.world_pos) < 0.0) {
        n = -n;
    }

    let curr_ndc = in.curr_clip_unjittered.xy / in.curr_clip_unjittered.w;
    let prev_ndc = in.prev_clip_unjittered.xy / in.prev_clip_unjittered.w;
    let curr_uv = vec2<f32>(curr_ndc.x * 0.5 + 0.5, 0.5 - curr_ndc.y * 0.5);
    let prev_uv = vec2<f32>(prev_ndc.x * 0.5 + 0.5, 0.5 - prev_ndc.y * 0.5);
    let motion_vec = prev_uv - curr_uv;

    let specularity = max(mat.params.x * (1.0 - mat.params.y), mat.params.w);
    let reactive = clamp(specularity, 0.0, 1.0);

    if (mat.emissive.w > 0.01) {
        out.albedo_metallic = vec4<f32>(mat.emissive.rgb, 0.0);
        out.normal_roughness = vec4<f32>(n, -mat.emissive.w);
    } else if (mat.params.w > 0.5) {
        out.albedo_metallic = vec4<f32>(mat.base_color.rgb, 0.0);
        out.normal_roughness = vec4<f32>(n, 2.0 + mat.params.z);
    } else {
        out.albedo_metallic = vec4<f32>(mat.base_color.rgb, mat.params.x);
        out.normal_roughness = vec4<f32>(n, clamp(mat.params.y, 0.02, 1.0));
    }
    out.motion_reactive = vec4<f32>(motion_vec, reactive, 1.0);
    return out;
}
