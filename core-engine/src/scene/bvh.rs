use bytemuck::{Pod, Zeroable};
use glam::Vec3;

#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuBvhNode {
    pub aabb_min: [f32; 3],
    pub left_or_first: u32,
    pub aabb_max: [f32; 3],
    pub tri_count: u32,
    pub _pad: [u32; 8],
}

impl Default for GpuBvhNode {
    fn default() -> Self {
        Self {
            aabb_min: [0.0; 3],
            left_or_first: 0,
            aabb_max: [0.0; 3],
            tri_count: 0,
            _pad: [0; 8],
        }
    }
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuTriangle {
    pub v0: [f32; 4],
    pub e1: [f32; 4],
    pub e2: [f32; 4],
    pub n0: [f32; 4],
    pub n1: [f32; 4],
    pub n2: [f32; 4],
    pub material_idx: u32,
    pub _pad: [u32; 3],
}

impl GpuTriangle {
    pub fn from_vertices(
        p0: Vec3,
        p1: Vec3,
        p2: Vec3,
        n0: Vec3,
        n1: Vec3,
        n2: Vec3,
        uv0: [f32; 2],
        uv1: [f32; 2],
        uv2: [f32; 2],
        material_idx: u32,
    ) -> Self {
        let e1 = p1 - p0;
        let e2 = p2 - p0;
        Self {
            v0: [p0.x, p0.y, p0.z, uv0[0]],
            e1: [e1.x, e1.y, e1.z, uv0[1]],
            e2: [e2.x, e2.y, e2.z, uv1[0]],
            n0: [n0.x, n0.y, n0.z, uv1[1]],
            n1: [n1.x, n1.y, n1.z, uv2[0]],
            n2: [n2.x, n2.y, n2.z, uv2[1]],
            material_idx,
            _pad: [0; 3],
        }
    }

    pub fn p0(&self) -> Vec3 {
        Vec3::new(self.v0[0], self.v0[1], self.v0[2])
    }

    pub fn e1(&self) -> Vec3 {
        Vec3::new(self.e1[0], self.e1[1], self.e1[2])
    }

    pub fn e2(&self) -> Vec3 {
        Vec3::new(self.e2[0], self.e2[1], self.e2[2])
    }

    pub fn centroid(&self) -> Vec3 {
        let p0 = self.p0();
        let p1 = p0 + self.e1();
        let p2 = p0 + self.e2();
        (p0 + p1 + p2) / 3.0
    }

    pub fn bounds(&self) -> (Vec3, Vec3) {
        let p0 = self.p0();
        let p1 = p0 + self.e1();
        let p2 = p0 + self.e2();
        let min = p0.min(p1).min(p2);
        let max = p0.max(p1).max(p2);
        (min, max)
    }
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuMaterial {
    pub base_color: [f32; 4],
    pub emissive: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub ior: f32,
    pub transmission: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    pub t: f32,
    pub u: f32,
    pub v: f32,
    pub tri_idx: usize,
}

#[derive(Debug, Clone, Default)]
pub struct SahBvh {
    pub nodes: Vec<GpuBvhNode>,
    pub triangles: Vec<GpuTriangle>,
}

const SAH_BINS: usize = 16;
const LEAF_MAX_TRIS: usize = 4;

fn aabb_surface_area(min: Vec3, max: Vec3) -> f32 {
    let d = (max - min).max(Vec3::ZERO);
    2.0 * (d.x * d.y + d.y * d.z + d.z * d.x)
}

pub fn intersect_aabb(ro: Vec3, inv_rd: Vec3, bmin: Vec3, bmax: Vec3, t_min_limit: f32, t_max_limit: f32) -> Option<f32> {
    let t0 = (bmin - ro) * inv_rd;
    let t1 = (bmax - ro) * inv_rd;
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

pub fn intersect_triangle_mt(ro: Vec3, rd: Vec3, tri: &GpuTriangle, t_min_limit: f32, t_max_limit: f32) -> Option<(f32, f32, f32)> {
    let pvec = rd.cross(tri.e2());
    let det = tri.e1().dot(pvec);
    if det.abs() < 1e-6 {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = ro - tri.p0();
    let u = tvec.dot(pvec) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let qvec = tvec.cross(tri.e1());
    let v = rd.dot(qvec) * inv_det;
    if v < 0.0 || (u + v) > 1.0 {
        return None;
    }
    let t = tri.e2().dot(qvec) * inv_det;
    if t >= t_min_limit && t <= t_max_limit {
        Some((t, u, v))
    } else {
        None
    }
}

impl SahBvh {
    pub fn build(raw_tris: Vec<GpuTriangle>) -> Self {
        if raw_tris.is_empty() {
            return Self {
                nodes: Vec::new(),
                triangles: Vec::new(),
            };
        }

        let mut ordered_tris = Vec::with_capacity(raw_tris.len());
        let mut nodes = Vec::with_capacity(raw_tris.len() * 2);
        nodes.push(GpuBvhNode::default());

        let indices: Vec<usize> = (0..raw_tris.len()).collect();
        Self::build_recursive(0, &raw_tris, &indices, &mut ordered_tris, &mut nodes);

        Self {
            nodes,
            triangles: ordered_tris,
        }
    }

    fn compute_bounds(tris: &[GpuTriangle], indices: &[usize]) -> (Vec3, Vec3, Vec3, Vec3) {
        let mut bmin = Vec3::splat(f32::INFINITY);
        let mut bmax = Vec3::splat(f32::NEG_INFINITY);
        let mut cmin = Vec3::splat(f32::INFINITY);
        let mut cmax = Vec3::splat(f32::NEG_INFINITY);

        for &idx in indices {
            let (tmin, tmax) = tris[idx].bounds();
            bmin = bmin.min(tmin);
            bmax = bmax.max(tmax);
            let c = tris[idx].centroid();
            cmin = cmin.min(c);
            cmax = cmax.max(c);
        }
        (bmin, bmax, cmin, cmax)
    }

    fn build_recursive(
        node_idx: usize,
        raw_tris: &[GpuTriangle],
        indices: &[usize],
        ordered_tris: &mut Vec<GpuTriangle>,
        nodes: &mut Vec<GpuBvhNode>,
    ) {
        let (bmin, bmax, cmin, cmax) = Self::compute_bounds(raw_tris, indices);
        let parent_area = aabb_surface_area(bmin, bmax).max(1e-6);

        if indices.len() <= LEAF_MAX_TRIS {
            let first = ordered_tris.len() as u32;
            let count = indices.len() as u32;
            for &i in indices {
                ordered_tris.push(raw_tris[i]);
            }
            nodes[node_idx] = GpuBvhNode {
                aabb_min: bmin.to_array(),
                left_or_first: first,
                aabb_max: bmax.to_array(),
                tri_count: count,
                _pad: [0; 8],
            };
            return;
        }

        let mut best_cost = f32::INFINITY;
        let mut best_axis = 0usize;
        let mut best_split_pos = 0.0f32;

        for axis in 0..3 {
            let extent = cmax[axis] - cmin[axis];
            if extent < 1e-6 {
                continue;
            }
            let mut bin_counts = [0u32; SAH_BINS];
            let mut bin_min = [Vec3::splat(f32::INFINITY); SAH_BINS];
            let mut bin_max = [Vec3::splat(f32::NEG_INFINITY); SAH_BINS];

            let scale = (SAH_BINS as f32 - 1e-4) / extent;
            for &tri_i in indices {
                let c = raw_tris[tri_i].centroid()[axis];
                let bin_idx = (((c - cmin[axis]) * scale) as usize).min(SAH_BINS - 1);
                bin_counts[bin_idx] += 1;
                let (tmin, tmax) = raw_tris[tri_i].bounds();
                bin_min[bin_idx] = bin_min[bin_idx].min(tmin);
                bin_max[bin_idx] = bin_max[bin_idx].max(tmax);
            }

            for split in 1..SAH_BINS {
                let mut left_min = Vec3::splat(f32::INFINITY);
                let mut left_max = Vec3::splat(f32::NEG_INFINITY);
                let mut left_count = 0u32;
                for b in 0..split {
                    if bin_counts[b] > 0 {
                        left_min = left_min.min(bin_min[b]);
                        left_max = left_max.max(bin_max[b]);
                        left_count += bin_counts[b];
                    }
                }

                let mut right_min = Vec3::splat(f32::INFINITY);
                let mut right_max = Vec3::splat(f32::NEG_INFINITY);
                let mut right_count = 0u32;
                for b in split..SAH_BINS {
                    if bin_counts[b] > 0 {
                        right_min = right_min.min(bin_min[b]);
                        right_max = right_max.max(bin_max[b]);
                        right_count += bin_counts[b];
                    }
                }

                if left_count == 0 || right_count == 0 {
                    continue;
                }

                let cost = (left_count as f32) * aabb_surface_area(left_min, left_max)
                    + (right_count as f32) * aabb_surface_area(right_min, right_max);
                let sah_cost = 0.125 + cost / parent_area;
                if sah_cost < best_cost {
                    best_cost = sah_cost;
                    best_axis = axis;
                    best_split_pos = cmin[axis] + extent * (split as f32 / SAH_BINS as f32);
                }
            }
        }

        let mut left_indices = Vec::new();
        let mut right_indices = Vec::new();

        if best_cost.is_finite() {
            for &tri_i in indices {
                if raw_tris[tri_i].centroid()[best_axis] < best_split_pos {
                    left_indices.push(tri_i);
                } else {
                    right_indices.push(tri_i);
                }
            }
        }

        if left_indices.is_empty() || right_indices.is_empty() {
            let mid = indices.len() / 2;
            left_indices = indices[..mid].to_vec();
            right_indices = indices[mid..].to_vec();
        }

        let left_child_idx = nodes.len();
        let right_child_idx = left_child_idx + 1;
        nodes.push(GpuBvhNode::default());
        nodes.push(GpuBvhNode::default());

        nodes[node_idx] = GpuBvhNode {
            aabb_min: bmin.to_array(),
            left_or_first: left_child_idx as u32,
            aabb_max: bmax.to_array(),
            tri_count: 0,
            _pad: [0; 8],
        };

        Self::build_recursive(left_child_idx, raw_tris, &left_indices, ordered_tris, nodes);
        Self::build_recursive(right_child_idx, raw_tris, &right_indices, ordered_tris, nodes);
    }

    pub fn trace_closest(&self, ro: Vec3, rd: Vec3, max_dist: f32) -> Option<RayHit> {
        if self.nodes.is_empty() || self.triangles.is_empty() {
            return None;
        }

        let inv_rd = Vec3::new(
            if rd.x.abs() > 1e-8 { 1.0 / rd.x } else { f32::MAX.copysign(rd.x) },
            if rd.y.abs() > 1e-8 { 1.0 / rd.y } else { f32::MAX.copysign(rd.y) },
            if rd.z.abs() > 1e-8 { 1.0 / rd.z } else { f32::MAX.copysign(rd.z) },
        );

        let mut best_t = max_dist;
        let mut best_hit: Option<RayHit> = None;
        let mut stack = [0usize; 64];
        let mut sp = 1usize;
        stack[0] = 0;

        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp]];
            let bmin = Vec3::from_array(node.aabb_min);
            let bmax = Vec3::from_array(node.aabb_max);

            if intersect_aabb(ro, inv_rd, bmin, bmax, 0.0005, best_t).is_none() {
                continue;
            }

            if node.tri_count > 0 {
                let start = node.left_or_first as usize;
                let end = start + node.tri_count as usize;
                for tri_idx in start..end {
                    if let Some((t, u, v)) = intersect_triangle_mt(ro, rd, &self.triangles[tri_idx], 0.0005, best_t) {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gpu_bvh_node_64_byte_alignment() {
        assert_eq!(std::mem::size_of::<GpuBvhNode>(), 64);
        assert_eq!(std::mem::align_of::<GpuBvhNode>(), 64);
        assert_eq!(std::mem::size_of::<GpuMaterial>(), 48);
        assert_eq!(std::mem::align_of::<GpuMaterial>(), 16);
    }

    #[test]
    fn test_sah_bvh_hit_and_miss() {
        let tris = vec![
            GpuTriangle::from_vertices(
                Vec3::new(-1.0, -1.0, -3.0),
                Vec3::new( 1.0, -1.0, -3.0),
                Vec3::new( 0.0,  1.0, -3.0),
                Vec3::Z,
                Vec3::Z,
                Vec3::Z,
                [0.0, 0.0],
                [1.0, 0.0],
                [0.5, 1.0],
                0,
            ),
            GpuTriangle::from_vertices(
                Vec3::new( 3.0, -1.0, -5.0),
                Vec3::new( 5.0, -1.0, -5.0),
                Vec3::new( 4.0,  1.0, -5.0),
                Vec3::Z,
                Vec3::Z,
                Vec3::Z,
                [0.0, 0.0],
                [1.0, 0.0],
                [0.5, 1.0],
                1,
            ),
        ];

        let bvh = SahBvh::build(tris);
        assert!(!bvh.nodes.is_empty());
        assert_eq!(bvh.triangles.len(), 2);

        let hit = bvh.trace_closest(Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0), 50.0);
        assert!(hit.is_some());
        let h = hit.unwrap();
        assert!((h.t - 3.0).abs() < 1e-4);
        assert_eq!(bvh.triangles[h.tri_idx].material_idx, 0);

        let miss = bvh.trace_closest(Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0), 50.0);
        assert!(miss.is_none());
    }
}
