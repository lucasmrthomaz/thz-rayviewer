use glam::Vec3;
use rayon::prelude::*;
use rayon::{ThreadPool, ThreadPoolBuilder};

use crate::scene::bvh::{intersect_triangle_mt, GpuMaterial, RayHit, SahBvh};
use crate::scene::camera::OrbitCamera;
use crate::scene::SceneData;

const MAX_BOUNCES: u32 = 4;
const CORTEX_A78_THREADS: usize = 4;

#[derive(Clone, Copy)]
struct PcgRng {
    state: u64,
}

impl PcgRng {
    #[inline]
    fn new(seed: u64) -> Self {
        let mut rng = Self { state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15) };
        let _ = rng.next_u32();
        rng
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    #[inline]
    fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }
}

#[cfg(target_arch = "aarch64")]
#[inline]
pub fn intersect_aabb_simd(
    ro: Vec3,
    inv_rd: Vec3,
    bmin: [f32; 3],
    bmax: [f32; 3],
    t_min_limit: f32,
    t_max_limit: f32,
) -> Option<f32> {
    use std::arch::aarch64::*;

    let ro_arr = [ro.x, ro.y, ro.z, 0.0];
    let inv_arr = [inv_rd.x, inv_rd.y, inv_rd.z, 0.0];
    let min_arr = [bmin[0], bmin[1], bmin[2], 0.0];
    let max_arr = [bmax[0], bmax[1], bmax[2], 0.0];

    unsafe {
        let v_ro = vld1q_f32(ro_arr.as_ptr());
        let v_inv = vld1q_f32(inv_arr.as_ptr());
        let v_min = vld1q_f32(min_arr.as_ptr());
        let v_max = vld1q_f32(max_arr.as_ptr());

        let t0 = vmulq_f32(vsubq_f32(v_min, v_ro), v_inv);
        let t1 = vmulq_f32(vsubq_f32(v_max, v_ro), v_inv);

        let tsmaller = vsetq_lane_f32(t_min_limit, vminq_f32(t0, t1), 3);
        let tbigger = vsetq_lane_f32(t_max_limit, vmaxq_f32(t0, t1), 3);

        let tmin = vmaxvq_f32(tsmaller);
        let tmax = vminvq_f32(tbigger);

        if tmax >= tmin {
            Some(tmin)
        } else {
            None
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline]
pub fn intersect_aabb_simd(
    ro: Vec3,
    inv_rd: Vec3,
    bmin: [f32; 3],
    bmax: [f32; 3],
    t_min_limit: f32,
    t_max_limit: f32,
) -> Option<f32> {
    let bmin_v = Vec3::from_array(bmin);
    let bmax_v = Vec3::from_array(bmax);
    let t0 = (bmin_v - ro) * inv_rd;
    let t1 = (bmax_v - ro) * inv_rd;
    let tsmaller = t0.min(t1);
    let tbigger = t0.max(t1);
    let tmin = tsmaller.x.max(tsmaller.y).max(tsmaller.z).max(t_min_limit);
    let tmax = tbigger.x.min(tbigger.y).min(tbigger.z).min(t_max_limit);
    if tmax >= tmin {
        Some(tmin)
    } else {
        None
    }
}

#[inline]
fn trace_bvh_simd(bvh: &SahBvh, ro: Vec3, rd: Vec3, max_dist: f32) -> Option<RayHit> {
    if bvh.nodes.is_empty() || bvh.triangles.is_empty() {
        return None;
    }

    let inv_rd = Vec3::new(
        if rd.x.abs() > 1e-8 { 1.0 / rd.x } else { 1e30_f32.copysign(rd.x) },
        if rd.y.abs() > 1e-8 { 1.0 / rd.y } else { 1e30_f32.copysign(rd.y) },
        if rd.z.abs() > 1e-8 { 1.0 / rd.z } else { 1e30_f32.copysign(rd.z) },
    );

    let mut best_t = max_dist;
    let mut best_hit: Option<RayHit> = None;
    let mut stack = [0usize; 64];
    let mut sp = 1usize;
    stack[0] = 0;

    while sp > 0 {
        sp -= 1;
        let node = &bvh.nodes[stack[sp]];

        if intersect_aabb_simd(ro, inv_rd, node.aabb_min, node.aabb_max, 0.0005, best_t).is_none() {
            continue;
        }

        if node.tri_count > 0 {
            let start = node.left_or_first as usize;
            let end = start + node.tri_count as usize;
            for tri_idx in start..end {
                if let Some((t, u, v)) =
                    intersect_triangle_mt(ro, rd, &bvh.triangles[tri_idx], 0.0005, best_t)
                {
                    best_t = t;
                    best_hit = Some(RayHit { t, u, v, tri_idx });
                }
            }
        } else if sp + 2 <= stack.len() {
            let left = node.left_or_first as usize;
            let right = left + 1;
            stack[sp] = right;
            stack[sp + 1] = left;
            sp += 2;
        }
    }

    best_hit
}

#[inline]
fn sample_cosine_hemisphere(n: Vec3, rng: &mut PcgRng) -> Vec3 {
    let r1 = rng.next_f32();
    let r2 = rng.next_f32();
    let phi = 2.0 * std::f32::consts::PI * r1;
    let sin_theta = r2.sqrt();
    let cos_theta = (1.0 - r2).sqrt();

    let up = if n.y.abs() < 0.99 { Vec3::Y } else { Vec3::X };
    let tangent = up.cross(n).normalize();
    let bitangent = n.cross(tangent);

    (tangent * (phi.cos() * sin_theta) + bitangent * (phi.sin() * sin_theta) + n * cos_theta)
        .normalize()
}

#[inline]
fn schlick_fresnel(cosine: f32, ref_idx: f32) -> f32 {
    let r0 = ((1.0 - ref_idx) / (1.0 + ref_idx)).powi(2);
    r0 + (1.0 - r0) * (1.0 - cosine).clamp(0.0, 1.0).powi(5)
}

#[inline]
fn refract_vec(uv: Vec3, n: Vec3, etai_over_etat: f32) -> Vec3 {
    let cos_theta = (-uv).dot(n).min(1.0);
    let r_out_perp = etai_over_etat * (uv + cos_theta * n);
    let r_out_parallel = -(1.0 - r_out_perp.length_squared()).abs().sqrt() * n;
    (r_out_perp + r_out_parallel).normalize()
}

pub struct CpuPathTracer {
    pool: ThreadPool,
    width: u32,
    height: u32,
    accum_buffer: Vec<[f32; 4]>,
    sample_count: u32,
}

impl CpuPathTracer {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        let pool = ThreadPoolBuilder::new()
            .num_threads(CORTEX_A78_THREADS)
            .thread_name(|i| format!("thz-pt-a78-{i}"))
            .build()
            .map_err(|e| format!("Falha ao criar ThreadPool rayon: {e}"))?;

        let w = width.max(1);
        let h = height.max(1);
        Ok(Self {
            pool,
            width: w,
            height: h,
            accum_buffer: vec![[0.0; 4]; (w * h) as usize],
            sample_count: 0,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.width != w || self.height != h {
            self.width = w;
            self.height = h;
            self.accum_buffer.resize((w * h) as usize, [0.0; 4]);
            self.reset_accumulation();
        }
    }

    pub fn reset_accumulation(&mut self) {
        self.sample_count = 0;
        for px in &mut self.accum_buffer {
            *px = [0.0; 4];
        }
    }

    pub fn sample_count(&self) -> u32 {
        self.sample_count
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn render_progressive_pass(
        &mut self,
        scene: &SceneData,
        camera: &OrbitCamera,
    ) -> &[[f32; 4]] {
        let w = self.width as usize;
        let h = self.height as usize;
        let aspect = (w as f32) / (h as f32);
        let inv_vp = camera.view_proj_unjittered(aspect).inverse();
        let cam_pos = camera.position();

        self.sample_count = self.sample_count.saturating_add(1);
        let spp = self.sample_count;
        let inv_spp = 1.0 / (spp as f32);
        let blend = (spp - 1) as f32 * inv_spp;

        self.pool.install(|| {
            self.accum_buffer
                .par_chunks_mut(w)
                .enumerate()
                .for_each(|(y, row)| {
                    for (x, pixel) in row.iter_mut().enumerate() {
                        let seed = ((y as u64) * 1973 + (x as u64) * 9277 + (spp as u64) * 26699)
                            | 1;
                        let mut rng = PcgRng::new(seed);

                        let u = ((x as f32) + rng.next_f32()) / (w as f32);
                        let v = ((y as f32) + rng.next_f32()) / (h as f32);
                        let ndc_x = u * 2.0 - 1.0;
                        let ndc_y = 1.0 - v * 2.0;

                        let far_pt = inv_vp * glam::Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
                        let world_target = far_pt.truncate() / far_pt.w;
                        let rd = (world_target - cam_pos).normalize();

                        let radiance = trace_path(scene, cam_pos, rd, &mut rng);

                        pixel[0] = pixel[0] * blend + radiance.x * inv_spp;
                        pixel[1] = pixel[1] * blend + radiance.y * inv_spp;
                        pixel[2] = pixel[2] * blend + radiance.z * inv_spp;
                        pixel[3] = 1.0;
                    }
                });
        });

        &self.accum_buffer
    }
}

fn trace_path(scene: &SceneData, mut ro: Vec3, mut rd: Vec3, rng: &mut PcgRng) -> Vec3 {
    let mut throughput = Vec3::ONE;
    let mut radiance = Vec3::ZERO;

    for _bounce in 0..MAX_BOUNCES {
        let Some(hit) = trace_bvh_simd(&scene.bvh, ro, rd, 100.0) else {
            let t = (rd.y * 0.5 + 0.5).clamp(0.0, 1.0);
            let sky = Vec3::new(0.06, 0.08, 0.12).lerp(Vec3::new(0.42, 0.62, 0.92), t);
            radiance += throughput * sky;
            break;
        };

        let tri = &scene.bvh.triangles[hit.tri_idx];
        let mat: &GpuMaterial = scene
            .materials
            .get(tri.material_idx as usize)
            .unwrap_or(&scene.materials[0]);

        let w = 1.0 - hit.u - hit.v;
        let mut n = (Vec3::new(tri.n0[0], tri.n0[1], tri.n0[2]) * w
            + Vec3::new(tri.n1[0], tri.n1[1], tri.n1[2]) * hit.u
            + Vec3::new(tri.n2[0], tri.n2[1], tri.n2[2]) * hit.v)
            .normalize_or_zero();

        let front_face = rd.dot(n) < 0.0;
        if !front_face {
            n = -n;
        }

        let hit_pos = ro + rd * hit.t;
        let emissive = Vec3::new(mat.emissive[0], mat.emissive[1], mat.emissive[2]) * mat.emissive[3];
        radiance += throughput * emissive;

        let albedo = Vec3::new(mat.base_color[0], mat.base_color[1], mat.base_color[2]);

        if mat.transmission > 0.5 {
            let ratio = if front_face { 1.0 / mat.ior.max(1.01) } else { mat.ior.max(1.01) };
            let cos_theta = (-rd).dot(n).min(1.0);
            let sin_theta = (1.0 - cos_theta * cos_theta).max(0.0).sqrt();
            let cannot_refract = ratio * sin_theta > 1.0;

            let next_dir = if cannot_refract || schlick_fresnel(cos_theta, ratio) > rng.next_f32() {
                rd.reflect(n)
            } else {
                refract_vec(rd, n, ratio)
            };

            ro = hit_pos + next_dir * 0.0015;
            rd = next_dir;
            throughput *= albedo;
        } else if mat.metallic > 0.5 {
            let refl = rd.reflect(n);
            let fuzz = sample_cosine_hemisphere(n, rng) * (mat.roughness * mat.roughness);
            let next_dir = (refl + fuzz).normalize();
            if next_dir.dot(n) <= 0.0 {
                break;
            }
            ro = hit_pos + n * 0.0015;
            rd = next_dir;
            throughput *= albedo;
        } else {
            let next_dir = sample_cosine_hemisphere(n, rng);
            ro = hit_pos + n * 0.0015;
            rd = next_dir;
            throughput *= albedo;
        }
    }

    radiance
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::cornell_box::build_cornell_box_scene;

    #[test]
    fn test_intersect_aabb_simd_hit_and_miss() {
        let ro = Vec3::new(0.0, 0.0, 5.0);
        let _rd = Vec3::new(0.0, 0.0, -1.0);
        let inv_rd = Vec3::new(1e30, 1e30, -1.0);

        let hit = intersect_aabb_simd(ro, inv_rd, [-1.0, -1.0, -1.0], [1.0, 1.0, 1.0], 0.001, 100.0);
        assert!(hit.is_some());
        assert!((hit.unwrap() - 4.0).abs() < 1e-4);

        let miss = intersect_aabb_simd(ro, inv_rd, [2.0, 2.0, -1.0], [3.0, 3.0, 1.0], 0.001, 100.0);
        assert!(miss.is_none());
    }

    #[test]
    fn test_cpu_pathtracer_progressive_cornell_box() {
        let scene = build_cornell_box_scene();
        let cam = OrbitCamera::default();
        let mut pt = CpuPathTracer::new(32, 32).expect("ThreadPool deve inicializar");

        let buf1 = pt.render_progressive_pass(&scene, &cam);
        assert_eq!(buf1.len(), 32 * 32);
        assert!(buf1.iter().any(|px| px[0] > 0.0 || px[1] > 0.0 || px[2] > 0.0));
        assert_eq!(pt.sample_count(), 1);

        let _buf2 = pt.render_progressive_pass(&scene, &cam);
        assert_eq!(pt.sample_count(), 2);
    }
}
