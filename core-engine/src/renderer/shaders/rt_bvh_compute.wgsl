struct CameraUniforms {
    view_proj_jittered: mat4x4<f32>,
    view_proj_unjittered: mat4x4<f32>,
    prev_view_proj_unjittered: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir_intensity: vec4<f32>,
    jitter_and_frame: vec4<f32>,
};

struct BvhNode {
    aabb_min: vec3<f32>,
    left_or_first: u32,
    aabb_max: vec3<f32>,
    tri_count: u32,
    pad0: vec4<u32>,
    pad1: vec4<u32>,
};

struct Triangle {
    v0: vec4<f32>,
    e1: vec4<f32>,
    e2: vec4<f32>,
    n0: vec4<f32>,
    n1: vec4<f32>,
    n2: vec4<f32>,
    material_idx: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
};

struct Material {
    base_color: vec4<f32>,
    emissive: vec4<f32>,
    metallic: f32,
    roughness: f32,
    ior: f32,
    transmission: f32,
};

struct HitInfo {
    t: f32,
    u: f32,
    v: f32,
    tri_idx: i32,
};

@group(0) @binding(0) var<uniform> cam: CameraUniforms;
@group(0) @binding(1) var<storage, read> nodes: array<BvhNode>;
@group(0) @binding(2) var<storage, read> tris: array<Triangle>;
@group(0) @binding(3) var<storage, read> materials: array<Material>;
@group(0) @binding(4) var g_albedo_metallic: texture_2d<f32>;
@group(0) @binding(5) var g_normal_roughness: texture_2d<f32>;
@group(0) @binding(6) var g_depth: texture_depth_2d;
@group(0) @binding(7) var out_rt_color: texture_storage_2d<rgba16float, write>;

fn intersect_aabb(ro: vec3<f32>, inv_rd: vec3<f32>, bmin: vec3<f32>, bmax: vec3<f32>, max_t: f32) -> f32 {
    let t0 = (bmin - ro) * inv_rd;
    let t1 = (bmax - ro) * inv_rd;
    let tsmaller = min(t0, t1);
    let tbigger = max(t0, t1);
    let tmin = max(max(tsmaller.x, tsmaller.y), max(tsmaller.z, 0.0005));
    let tmax = min(min(tbigger.x, tbigger.y), min(tbigger.z, max_t));
    return select(1e30, tmin, tmax >= tmin);
}

fn intersect_tri(ro: vec3<f32>, rd: vec3<f32>, tri: Triangle, max_t: f32) -> vec3<f32> {
    let pvec = cross(rd, tri.e2.xyz);
    let det = dot(tri.e1.xyz, pvec);
    if (abs(det) < 1e-6) { return vec3<f32>(-1.0); }
    let inv_det = 1.0 / det;
    let tvec = ro - tri.v0.xyz;
    let u = dot(tvec, pvec) * inv_det;
    if (u < 0.0 || u > 1.0) { return vec3<f32>(-1.0); }
    let qvec = cross(tvec, tri.e1.xyz);
    let v = dot(rd, qvec) * inv_det;
    if (v < 0.0 || (u + v) > 1.0) { return vec3<f32>(-1.0); }
    let t = dot(tri.e2.xyz, qvec) * inv_det;
    if (t > 0.0005 && t < max_t) { return vec3<f32>(t, u, v); }
    return vec3<f32>(-1.0);
}

fn trace_ray(ro: vec3<f32>, rd: vec3<f32>, max_dist: f32, any_hit: bool) -> HitInfo {
    var hit = HitInfo(max_dist, 0.0, 0.0, -1);
    let num_nodes = arrayLength(&nodes);
    if (num_nodes == 0u) { return hit; }

    let inv_rd = 1.0 / rd;
    var stack: array<u32, 32>;
    var sp = 0u;
    stack[0] = 0u;
    sp = 1u;

    while (sp > 0u) {
        sp -= 1u;
        let idx = stack[sp];
        let node = nodes[idx];
        if (intersect_aabb(ro, inv_rd, node.aabb_min, node.aabb_max, hit.t) >= hit.t) {
            continue;
        }
        if (node.tri_count > 0u) {
            for (var i = 0u; i < node.tri_count; i++) {
                let t_idx = node.left_or_first + i;
                let res = intersect_tri(ro, rd, tris[t_idx], hit.t);
                if (res.x > 0.0) {
                    hit.t = res.x;
                    hit.u = res.y;
                    hit.v = res.z;
                    hit.tri_idx = i32(t_idx);
                    if (any_hit) { return hit; }
                }
            }
        } else if (sp + 2u < 32u) {
            let left = node.left_or_first;
            let right = left + 1u;
            stack[sp] = right;
            stack[sp + 1u] = left;
            sp += 2u;
        }
    }
    return hit;
}

fn ign(pixel: vec2<f32>, frame: f32) -> f32 {
    let p = pixel + vec2<f32>(5.588238 * frame, 5.588238 * frame);
    return fract(52.9829189 * fract(0.06711056 * p.x + 0.00583715 * p.y));
}

fn shade_hit(hit: HitInfo, rd: vec3<f32>) -> vec3<f32> {
    if (hit.tri_idx < 0) {
        return mix(vec3<f32>(0.08, 0.11, 0.16), vec3<f32>(0.45, 0.65, 0.95), clamp(rd.y * 0.5 + 0.5, 0.0, 1.0));
    }
    let tri = tris[u32(hit.tri_idx)];
    let mat = materials[tri.material_idx];
    if (mat.emissive.w > 0.01) {
        return mat.emissive.rgb * mat.emissive.w;
    }
    let w = 1.0 - hit.u - hit.v;
    let n = normalize(tri.n0.xyz * w + tri.n1.xyz * hit.u + tri.n2.xyz * hit.v);
    let l = normalize(cam.light_dir_intensity.xyz);
    let ndotl = max(dot(n, l), 0.0);
    return mat.base_color.rgb * (ndotl * cam.light_dir_intensity.w + 0.16);
}

var<workgroup> sh_normal_depth: array<vec4<f32>, 64>;
var<workgroup> sh_vis: array<f32, 64>;
var<workgroup> sh_refl: array<vec4<f32>, 64>;

fn trace_glass(wp: vec3<f32>, n: vec3<f32>, view_dir: vec3<f32>, albedo: vec3<f32>, ior: f32, rt_enabled: bool) -> vec3<f32> {
    let ndotv = max(dot(n, -view_dir), 0.0);
    let r0 = pow((1.0 - ior) / (1.0 + ior), 2.0);
    let fresnel = r0 + (1.0 - r0) * pow(1.0 - ndotv, 5.0);
    let refl_dir = reflect(view_dir, n);
    let h_vec = normalize(normalize(cam.light_dir_intensity.xyz) - view_dir);
    let spec_hi = pow(max(dot(n, h_vec), 0.0), 96.0) * cam.light_dir_intensity.w * 0.45;

    if (rt_enabled) {
        let refl_hit = trace_ray(wp + n * 0.002, refl_dir, 100.0, false);
        let refl_col = shade_hit(refl_hit, refl_dir);
        let refr_dir = refract(view_dir, n, 1.0 / ior);
        var refr_col = refl_col;
        if (dot(refr_dir, refr_dir) > 0.001) {
            let refr_dir_n = normalize(refr_dir);
            let refr_hit = trace_ray(wp - n * 0.002, refr_dir_n, 100.0, false);
            if (refr_hit.tri_idx >= 0) {
                let hit_tri = tris[u32(refr_hit.tri_idx)];
                let hit_mat = materials[hit_tri.material_idx];
                if (hit_mat.transmission > 0.5) {
                    let p_exit = wp + refr_dir_n * refr_hit.t;
                    let w_bary = 1.0 - refr_hit.u - refr_hit.v;
                    var n_exit = normalize(hit_tri.n0.xyz * w_bary + hit_tri.n1.xyz * refr_hit.u + hit_tri.n2.xyz * refr_hit.v);
                    if (dot(n_exit, refr_dir_n) > 0.0) {
                        n_exit = -n_exit;
                    }
                    let exit_refr = refract(refr_dir_n, n_exit, ior);
                    let exit_dir = select(refr_dir_n, normalize(exit_refr), dot(exit_refr, exit_refr) > 0.001);
                    let exit_hit = trace_ray(p_exit + exit_dir * 0.004, exit_dir, 100.0, false);
                    refr_col = shade_hit(exit_hit, exit_dir);
                } else {
                    refr_col = shade_hit(refr_hit, refr_dir_n);
                }
            } else {
                refr_col = shade_hit(refr_hit, refr_dir_n);
            }
        }
        return mix(refr_col * albedo, refl_col, fresnel) + vec3<f32>(spec_hi);
    } else {
        let sky_refl = shade_hit(HitInfo(1e30, 0.0, 0.0, -1), refl_dir);
        return mix(albedo * 0.25, sky_refl, fresnel) + vec3<f32>(spec_hi);
    }
}

@compute @workgroup_size(8, 8, 1)
fn cs_main(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let dims = textureDimensions(out_rt_color);
    let in_bounds = gid.x < dims.x && gid.y < dims.y;
    let coord = vec2<i32>(gid.xy);
    let lidx = lid.y * 8u + lid.x;
    let rt_mode = u32(round(cam.camera_pos.w));

    var depth = 1.0;
    var wp = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var view_dir = vec3<f32>(0.0, 0.0, -1.0);
    var albedo = vec3<f32>(0.0);
    var metallic = 0.0;
    var n = vec3<f32>(0.0, 1.0, 0.0);
    var raw_rough = 1.0;
    var is_sky = true;
    var is_emissive = false;
    var is_glass = false;
    var out_col = vec3<f32>(0.0);

    if (in_bounds) {
        depth = textureLoad(g_depth, coord, 0);
        let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);
        let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
        wp = cam.inv_view_proj * ndc;
        wp /= wp.w;
        view_dir = normalize(wp.xyz - cam.camera_pos.xyz);
        is_sky = depth >= 0.9999;

        if (!is_sky) {
            let alb_met = textureLoad(g_albedo_metallic, coord, 0);
            let norm_rough = textureLoad(g_normal_roughness, coord, 0);
            albedo = alb_met.rgb;
            metallic = alb_met.a;
            n = normalize(norm_rough.xyz);
            raw_rough = norm_rough.a;
            is_emissive = raw_rough < 0.0;
            is_glass = raw_rough > 1.5;
        }
    }

    var visibility = 1.0;
    var refl_col = vec3<f32>(0.0);
    var glass_col = vec3<f32>(0.0);

    if (rt_mode == 2u) {
        // Modo FSR RT: Checkerboard 50% RT + Reconstrucao Bilateral em Shared Memory
        sh_normal_depth[lidx] = vec4<f32>(0.0, 0.0, 1.0, 1.0);
        sh_vis[lidx] = 1.0;
        sh_refl[lidx] = vec4<f32>(0.0);

        let is_checker = ((gid.x + gid.y + u32(cam.jitter_and_frame.z)) & 1u) == 0u;
        if (in_bounds && !is_sky && !is_emissive) {
            sh_normal_depth[lidx] = vec4<f32>(n, depth);
            if (is_checker) {
                if (is_glass) {
                    let ior = max(raw_rough - 2.0, 1.01);
                    glass_col = trace_glass(wp.xyz, n, view_dir, albedo, ior, true);
                    sh_refl[lidx] = vec4<f32>(glass_col, 1.0);
                } else {
                    let roughness = clamp(raw_rough, 0.02, 1.0);
                    let light_dir = normalize(cam.light_dir_intensity.xyz);
                    let noise = ign(vec2<f32>(gid.xy), cam.jitter_and_frame.z);
                    let tangent = normalize(cross(n, select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.9)));
                    let bitangent = cross(n, tangent);
                    let angle = noise * 6.2831853;
                    let jitter_l = normalize(light_dir + (tangent * cos(angle) + bitangent * sin(angle)) * 0.035);

                    let shadow_hit = trace_ray(wp.xyz + n * 0.002, jitter_l, 100.0, true);
                    visibility = select(1.0, 0.12, shadow_hit.tri_idx >= 0);
                    sh_vis[lidx] = visibility;

                    if (roughness < 0.45 || metallic > 0.5) {
                        let refl_dir = reflect(view_dir, n);
                        let refl_hit = trace_ray(wp.xyz + n * 0.002, refl_dir, 100.0, false);
                        let f0 = mix(vec3<f32>(0.04), albedo, metallic);
                        let fresnel = f0 + (1.0 - f0) * pow(1.0 - max(dot(n, -view_dir), 0.0), 5.0);
                        let refl_factor = select(1.0 - roughness, 1.0 - roughness * 0.72, metallic > 0.5);
                        refl_col = shade_hit(refl_hit, refl_dir) * fresnel * refl_factor;
                        sh_refl[lidx] = vec4<f32>(refl_col, 1.0);
                    }
                }
            }
        }

        workgroupBarrier();

        if (in_bounds && !is_sky && !is_emissive && !is_checker) {
            var w_sum = 0.0;
            var vis_sum = 0.0;
            var refl_w_sum = 0.0;
            var refl_sum = vec3<f32>(0.0);
            var offsets = array<vec2<i32>, 4>(
                vec2<i32>(-1, 0),
                vec2<i32>(1, 0),
                vec2<i32>(0, -1),
                vec2<i32>(0, 1),
            );
            for (var k = 0u; k < 4u; k++) {
                let nx = i32(lid.x) + offsets[k].x;
                let ny = i32(lid.y) + offsets[k].y;
                if (nx >= 0 && nx < 8 && ny >= 0 && ny < 8) {
                    let nidx = u32(ny) * 8u + u32(nx);
                    let n_nd = sh_normal_depth[nidx];
                    if (n_nd.w < 0.9999) {
                        let w_depth = exp(-abs(depth - n_nd.w) * 45.0);
                        let w_norm = pow(max(dot(n, n_nd.xyz), 0.0), 8.0);
                        let w = w_depth * w_norm;
                        w_sum += w;
                        vis_sum += w * sh_vis[nidx];
                        if (sh_refl[nidx].w > 0.5) {
                            refl_w_sum += w;
                            refl_sum += w * sh_refl[nidx].rgb;
                        }
                    }
                }
            }
            if (w_sum > 1e-4) {
                visibility = vis_sum / w_sum;
            }
            if (refl_w_sum > 1e-4) {
                refl_col = refl_sum / refl_w_sum;
                glass_col = refl_col;
            } else if (is_glass) {
                let ior = max(raw_rough - 2.0, 1.01);
                glass_col = trace_glass(wp.xyz, n, view_dir, albedo, ior, false);
            } else if (raw_rough < 0.45 || metallic > 0.5) {
                let roughness = clamp(raw_rough, 0.02, 1.0);
                let refl_dir = reflect(view_dir, n);
                let f0 = mix(vec3<f32>(0.04), albedo, metallic);
                let fresnel = f0 + (1.0 - f0) * pow(1.0 - max(dot(n, -view_dir), 0.0), 5.0);
                let sky_refl = shade_hit(HitInfo(1e30, 0.0, 0.0, -1), refl_dir);
                let refl_factor = select(1.0 - roughness, 1.0 - roughness * 0.72, metallic > 0.5);
                refl_col = sky_refl * fresnel * refl_factor;
            }
        }
    }

    if (!in_bounds) {
        return;
    }

    if (is_sky) {
        out_col = shade_hit(HitInfo(1e30, 0.0, 0.0, -1), view_dir);
    } else if (is_emissive) {
        out_col = albedo * (-raw_rough);
    } else if (is_glass) {
        if (rt_mode == 2u) {
            out_col = glass_col;
        } else {
            let ior = max(raw_rough - 2.0, 1.01);
            out_col = trace_glass(wp.xyz, n, view_dir, albedo, ior, rt_mode == 1u);
        }
    } else {
        let roughness = clamp(raw_rough, 0.02, 1.0);
        let light_dir = normalize(cam.light_dir_intensity.xyz);
        let f0 = mix(vec3<f32>(0.04), albedo, metallic);

        if (rt_mode == 1u) {
            let noise = ign(vec2<f32>(gid.xy), cam.jitter_and_frame.z);
            let tangent = normalize(cross(n, select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.9)));
            let bitangent = cross(n, tangent);
            let angle = noise * 6.2831853;
            let jitter_l = normalize(light_dir + (tangent * cos(angle) + bitangent * sin(angle)) * 0.035);
            let shadow_hit = trace_ray(wp.xyz + n * 0.002, jitter_l, 100.0, true);
            visibility = select(1.0, 0.12, shadow_hit.tri_idx >= 0);

            if (roughness < 0.45 || metallic > 0.5) {
                let refl_dir = reflect(view_dir, n);
                let refl_hit = trace_ray(wp.xyz + n * 0.002, refl_dir, 100.0, false);
                let fresnel = f0 + (1.0 - f0) * pow(1.0 - max(dot(n, -view_dir), 0.0), 5.0);
                let refl_factor = select(1.0 - roughness, 1.0 - roughness * 0.72, metallic > 0.5);
                refl_col = shade_hit(refl_hit, refl_dir) * fresnel * refl_factor;
            }
        } else if (rt_mode == 0u) {
            if (roughness < 0.45 || metallic > 0.5) {
                let refl_dir = reflect(view_dir, n);
                let fresnel = f0 + (1.0 - f0) * pow(1.0 - max(dot(n, -view_dir), 0.0), 5.0);
                let sky_refl = shade_hit(HitInfo(1e30, 0.0, 0.0, -1), refl_dir);
                let refl_factor = select(1.0 - roughness, 1.0 - roughness * 0.72, metallic > 0.5);
                refl_col = sky_refl * fresnel * refl_factor * 0.70;
            }
        }

        let ndotl = max(dot(n, light_dir), 0.0);
        let h = normalize(light_dir - view_dir);
        let ndoth = max(dot(n, h), 0.0);
        let a2 = roughness * roughness * roughness * roughness;
        let d_denom = (ndoth * ndoth * (a2 - 1.0) + 1.0);
        let spec = (a2 / (3.14159265 * d_denom * d_denom + 1e-5)) * 0.25;
        let direct = (albedo * (1.0 - metallic) / 3.14159265 + f0 * spec) * ndotl * cam.light_dir_intensity.w * visibility;
        let ambient = albedo * 0.08 * (1.0 - metallic);
        out_col = direct + refl_col + ambient;
    }

    textureStore(out_rt_color, coord, vec4<f32>(out_col, 1.0));
}
