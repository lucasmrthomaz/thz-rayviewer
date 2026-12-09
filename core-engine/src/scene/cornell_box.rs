use glam::Vec3;
use crate::scene::bvh::{GpuMaterial, GpuTriangle};
use crate::scene::SceneData;

fn push_quad(
    tris: &mut Vec<GpuTriangle>,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    normal: Vec3,
    mat_idx: u32,
) {
    tris.push(GpuTriangle::from_vertices(
        p0, p1, p2, normal, normal, normal, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], mat_idx,
    ));
    tris.push(GpuTriangle::from_vertices(
        p0, p2, p3, normal, normal, normal, [0.0, 0.0], [1.0, 1.0], [0.0, 1.0], mat_idx,
    ));
}

fn push_uv_sphere(
    tris: &mut Vec<GpuTriangle>,
    center: Vec3,
    radius: f32,
    stacks: u32,
    slices: u32,
    mat_idx: u32,
) {
    for i in 0..stacks {
        let phi0 = std::f32::consts::PI * (i as f32) / (stacks as f32);
        let phi1 = std::f32::consts::PI * ((i + 1) as f32) / (stacks as f32);

        for j in 0..slices {
            let theta0 = 2.0 * std::f32::consts::PI * (j as f32) / (slices as f32);
            let theta1 = 2.0 * std::f32::consts::PI * ((j + 1) as f32) / (slices as f32);

            let pt = |phi: f32, theta: f32| -> (Vec3, Vec3) {
                let n = Vec3::new(phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin());
                (center + n * radius, n)
            };

            let (p00, n00) = pt(phi0, theta0);
            let (p10, n10) = pt(phi1, theta0);
            let (p11, n11) = pt(phi1, theta1);
            let (p01, n01) = pt(phi0, theta1);

            if i > 0 {
                tris.push(GpuTriangle::from_vertices(
                    p00, p10, p11, n00, n10, n11, [0.0, 0.0], [0.0, 1.0], [1.0, 1.0], mat_idx,
                ));
            }
            if i + 1 < stacks {
                tris.push(GpuTriangle::from_vertices(
                    p00, p11, p01, n00, n11, n01, [0.0, 0.0], [1.0, 1.0], [1.0, 0.0], mat_idx,
                ));
            }
        }
    }
}

pub fn build_cornell_box_scene() -> SceneData {
    let materials = vec![
        GpuMaterial { base_color: [0.78, 0.78, 0.78, 1.0], emissive: [0.0; 4], metallic: 0.0, roughness: 0.85, ior: 1.5, transmission: 0.0 },
        GpuMaterial { base_color: [0.75, 0.14, 0.12, 1.0], emissive: [0.0; 4], metallic: 0.0, roughness: 0.85, ior: 1.5, transmission: 0.0 },
        GpuMaterial { base_color: [0.14, 0.65, 0.22, 1.0], emissive: [0.0; 4], metallic: 0.0, roughness: 0.85, ior: 1.5, transmission: 0.0 },
        GpuMaterial { base_color: [1.0, 0.98, 0.92, 1.0], emissive: [1.0, 0.96, 0.88, 6.0], metallic: 0.0, roughness: 0.5, ior: 1.5, transmission: 0.0 },
        GpuMaterial { base_color: [0.95, 0.88, 0.72, 1.0], emissive: [0.0; 4], metallic: 1.0, roughness: 0.04, ior: 1.5, transmission: 0.0 },
        GpuMaterial { base_color: [0.92, 0.97, 1.0, 1.0], emissive: [0.0; 4], metallic: 0.0, roughness: 0.02, ior: 1.52, transmission: 0.95 },
    ];

    let mut tris = Vec::with_capacity(512);
    let s = 1.2_f32;

    push_quad(&mut tris, Vec3::new(-s, -s, -s), Vec3::new( s, -s, -s), Vec3::new( s, -s,  s), Vec3::new(-s, -s,  s), Vec3::Y, 0);
    push_quad(&mut tris, Vec3::new(-s,  s,  s), Vec3::new( s,  s,  s), Vec3::new( s,  s, -s), Vec3::new(-s,  s, -s), Vec3::NEG_Y, 0);
    push_quad(&mut tris, Vec3::new(-s, -s, -s), Vec3::new(-s,  s, -s), Vec3::new( s,  s, -s), Vec3::new( s, -s, -s), Vec3::Z, 0);
    push_quad(&mut tris, Vec3::new(-s, -s,  s), Vec3::new(-s,  s,  s), Vec3::new(-s,  s, -s), Vec3::new(-s, -s, -s), Vec3::X, 1);
    push_quad(&mut tris, Vec3::new( s, -s, -s), Vec3::new( s,  s, -s), Vec3::new( s,  s,  s), Vec3::new( s, -s,  s), Vec3::NEG_X, 2);

    let l = 0.45_f32;
    push_quad(&mut tris, Vec3::new(-l, s - 0.01, l), Vec3::new(l, s - 0.01, l), Vec3::new(l, s - 0.01, -l), Vec3::new(-l, s - 0.01, -l), Vec3::NEG_Y, 3);

    push_uv_sphere(&mut tris, Vec3::new(-0.48, -s + 0.42, -0.25), 0.42, 12, 20, 4);
    push_uv_sphere(&mut tris, Vec3::new( 0.48, -s + 0.36,  0.22), 0.36, 12, 20, 5);

    SceneData::from_geometry(tris, materials)
}
