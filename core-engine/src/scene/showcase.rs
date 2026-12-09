use glam::{Mat3, Vec3};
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

fn push_box(tris: &mut Vec<GpuTriangle>, min: Vec3, max: Vec3, mat_idx: u32) {
    let p000 = Vec3::new(min.x, min.y, min.z);
    let p100 = Vec3::new(max.x, min.y, min.z);
    let p110 = Vec3::new(max.x, max.y, min.z);
    let p010 = Vec3::new(min.x, max.y, min.z);
    let p001 = Vec3::new(min.x, min.y, max.z);
    let p101 = Vec3::new(max.x, min.y, max.z);
    let p111 = Vec3::new(max.x, max.y, max.z);
    let p011 = Vec3::new(min.x, max.y, max.z);

    // +Z front, -Z back
    push_quad(tris, p001, p101, p111, p011, Vec3::Z, mat_idx);
    push_quad(tris, p100, p000, p010, p110, Vec3::NEG_Z, mat_idx);
    // +X right, -X left
    push_quad(tris, p101, p100, p110, p111, Vec3::X, mat_idx);
    push_quad(tris, p000, p001, p011, p010, Vec3::NEG_X, mat_idx);
    // +Y top, -Y bottom
    push_quad(tris, p011, p111, p110, p010, Vec3::Y, mat_idx);
    push_quad(tris, p000, p100, p101, p001, Vec3::NEG_Y, mat_idx);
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

fn push_torus(
    tris: &mut Vec<GpuTriangle>,
    center: Vec3,
    major_r: f32,
    minor_r: f32,
    major_segs: u32,
    minor_segs: u32,
    rot: Mat3,
    mat_idx: u32,
) {
    let pt = |u: f32, v: f32| -> (Vec3, Vec3) {
        let cu = u.cos();
        let su = u.sin();
        let cv = v.cos();
        let sv = v.sin();
        let local_p = Vec3::new((major_r + minor_r * cv) * cu, minor_r * sv, (major_r + minor_r * cv) * su);
        let local_n = Vec3::new(cv * cu, sv, cv * su).normalize();
        (center + rot * local_p, (rot * local_n).normalize())
    };

    for i in 0..major_segs {
        let u0 = 2.0 * std::f32::consts::PI * (i as f32) / (major_segs as f32);
        let u1 = 2.0 * std::f32::consts::PI * ((i + 1) as f32) / (major_segs as f32);
        for j in 0..minor_segs {
            let v0 = 2.0 * std::f32::consts::PI * (j as f32) / (minor_segs as f32);
            let v1 = 2.0 * std::f32::consts::PI * ((j + 1) as f32) / (minor_segs as f32);

            let (p00, n00) = pt(u0, v0);
            let (p10, n10) = pt(u1, v0);
            let (p11, n11) = pt(u1, v1);
            let (p01, n01) = pt(u0, v1);

            tris.push(GpuTriangle::from_vertices(
                p00, p10, p11, n00, n10, n11, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], mat_idx,
            ));
            tris.push(GpuTriangle::from_vertices(
                p00, p11, p01, n00, n11, n01, [0.0, 0.0], [1.0, 1.0], [0.0, 1.0], mat_idx,
            ));
        }
    }
}

fn push_octahedron(tris: &mut Vec<GpuTriangle>, center: Vec3, radius: f32, mat_idx: u32) {
    let top = center + Vec3::new(0.0, radius * 1.25, 0.0);
    let bot = center + Vec3::new(0.0, -radius * 1.25, 0.0);
    let px = center + Vec3::new(radius, 0.0, 0.0);
    let nx = center + Vec3::new(-radius, 0.0, 0.0);
    let pz = center + Vec3::new(0.0, 0.0, radius);
    let nz = center + Vec3::new(0.0, 0.0, -radius);

    let faces = [
        (top, pz, px),
        (top, px, nz),
        (top, nz, nx),
        (top, nx, pz),
        (bot, px, pz),
        (bot, nz, px),
        (bot, nx, nz),
        (bot, pz, nx),
    ];

    for (a, b, c) in faces {
        let n = (b - a).cross(c - a).normalize();
        tris.push(GpuTriangle::from_vertices(
            a, b, c, n, n, n, [0.0, 0.0], [1.0, 0.0], [0.5, 1.0], mat_idx,
        ));
    }
}

/// Constrói a cena Showcase completa exercitando RT GPU, CPU NEON, Raster PBR, TAAU, RCAS e ACES HDR.
pub fn build_showcase_scene() -> SceneData {
    let materials = vec![
        // 0: Mármore claro difuso (xadrez)
        GpuMaterial { base_color: [0.85, 0.83, 0.79, 1.0], emissive: [0.0; 4], metallic: 0.0, roughness: 0.78, ior: 1.5, transmission: 0.0 },
        // 1: Ardósia escura reflexiva (xadrez)
        GpuMaterial { base_color: [0.16, 0.18, 0.22, 1.0], emissive: [0.0; 4], metallic: 0.25, roughness: 0.12, ior: 1.5, transmission: 0.0 },
        // 2: Parede vermelha fosca (color bleeding GI)
        GpuMaterial { base_color: [0.76, 0.14, 0.12, 1.0], emissive: [0.0; 4], metallic: 0.0, roughness: 0.85, ior: 1.5, transmission: 0.0 },
        // 3: Parede verde-esmeralda fosca (color bleeding GI)
        GpuMaterial { base_color: [0.14, 0.62, 0.24, 1.0], emissive: [0.0; 4], metallic: 0.0, roughness: 0.85, ior: 1.5, transmission: 0.0 },
        // 4: Concreto arquitetônico (plinto, colunas, pérgola)
        GpuMaterial { base_color: [0.68, 0.68, 0.70, 1.0], emissive: [0.0; 4], metallic: 0.0, roughness: 0.65, ior: 1.5, transmission: 0.0 },
        // 5: Chrome Espelho (esfera + espelho planar)
        GpuMaterial { base_color: [0.96, 0.96, 0.98, 1.0], emissive: [0.0; 4], metallic: 1.0, roughness: 0.02, ior: 1.5, transmission: 0.0 },
        // 6: Vidro Crown (esfera refrativa)
        GpuMaterial { base_color: [0.92, 0.97, 1.0, 1.0], emissive: [0.0; 4], metallic: 0.0, roughness: 0.02, ior: 1.52, transmission: 0.96 },
        // 7: Ouro Escovado (toroide)
        GpuMaterial { base_color: [0.98, 0.78, 0.34, 1.0], emissive: [0.0; 4], metallic: 1.0, roughness: 0.18, ior: 1.5, transmission: 0.0 },
        // 8: Diamante / Cristal (octaedro alto IOR)
        GpuMaterial { base_color: [0.88, 0.95, 1.0, 1.0], emissive: [0.0; 4], metallic: 0.0, roughness: 0.02, ior: 2.42, transmission: 0.95 },
        // 9: Cobre polido (calibração roughness 0.05)
        GpuMaterial { base_color: [0.95, 0.62, 0.45, 1.0], emissive: [0.0; 4], metallic: 1.0, roughness: 0.05, ior: 1.5, transmission: 0.0 },
        // 10: Alumínio acetinado (calibração roughness 0.25)
        GpuMaterial { base_color: [0.85, 0.87, 0.90, 1.0], emissive: [0.0; 4], metallic: 1.0, roughness: 0.25, ior: 1.5, transmission: 0.0 },
        // 11: Bronze fosco (calibração roughness 0.65)
        GpuMaterial { base_color: [0.72, 0.50, 0.30, 1.0], emissive: [0.0; 4], metallic: 1.0, roughness: 0.65, ior: 1.5, transmission: 0.0 },
        // 12: Emissivo HDR Quente (painel superior)
        GpuMaterial { base_color: [1.0, 0.92, 0.78, 1.0], emissive: [1.0, 0.92, 0.78, 8.0], metallic: 0.0, roughness: 0.4, ior: 1.5, transmission: 0.0 },
        // 13: Emissivo HDR Ciano (barra vertical esquerda)
        GpuMaterial { base_color: [0.18, 0.88, 1.0, 1.0], emissive: [0.18, 0.88, 1.0, 10.0], metallic: 0.0, roughness: 0.4, ior: 1.5, transmission: 0.0 },
        // 14: Emissivo HDR Âmbar (barra vertical direita)
        GpuMaterial { base_color: [1.0, 0.55, 0.12, 1.0], emissive: [1.0, 0.55, 0.12, 7.5], metallic: 0.0, roughness: 0.4, ior: 1.5, transmission: 0.0 },
    ];

    let mut tris = Vec::with_capacity(2400);
    let floor_y = -1.2_f32;

    // 1. Piso xadrez 8x8 (-2.4..2.4 em X e Z)
    let grid = 8usize;
    let tile = 4.8_f32 / (grid as f32);
    for gz in 0..grid {
        for gx in 0..grid {
            let x0 = -2.4 + (gx as f32) * tile;
            let x1 = x0 + tile;
            let z0 = -2.4 + (gz as f32) * tile;
            let z1 = z0 + tile;
            let mat = if (gx + gz) % 2 == 0 { 0 } else { 1 };
            push_quad(
                &mut tris,
                Vec3::new(x0, floor_y, z0),
                Vec3::new(x1, floor_y, z0),
                Vec3::new(x1, floor_y, z1),
                Vec3::new(x0, floor_y, z1),
                Vec3::Y,
                mat,
            );
        }
    }

    // 2. Parede esquerda vermelha + parede traseira verde-esmeralda (GI color bleeding)
    push_quad(
        &mut tris,
        Vec3::new(-2.4, floor_y, 2.4),
        Vec3::new(-2.4, 1.8, 2.4),
        Vec3::new(-2.4, 1.8, -2.4),
        Vec3::new(-2.4, floor_y, -2.4),
        Vec3::X,
        2,
    );
    push_quad(
        &mut tris,
        Vec3::new(-2.4, floor_y, -2.4),
        Vec3::new(-2.4, 1.8, -2.4),
        Vec3::new(2.4, 1.8, -2.4),
        Vec3::new(2.4, floor_y, -2.4),
        Vec3::Z,
        3,
    );

    // 3. Pérgola / claraboia superior (ripas deixam luz direcional passar para sombras RT)
    for i in 0..5 {
        let zc = -1.8 + (i as f32) * 0.9;
        push_box(
            &mut tris,
            Vec3::new(-2.4, 1.68, zc - 0.10),
            Vec3::new(2.4, 1.82, zc + 0.10),
            4,
        );
    }

    // 4. Colunata aberta à direita (4 pilares com vãos para iluminação natural)
    for i in 0..4 {
        let zc = -1.8 + (i as f32) * 1.2;
        push_box(
            &mut tris,
            Vec3::new(2.08, floor_y, zc - 0.14),
            Vec3::new(2.36, 1.70, zc + 0.14),
            4,
        );
    }

    // 5. Espelho plano emoldurado na parede traseira
    push_box(
        &mut tris,
        Vec3::new(-1.18, -0.45, -2.39),
        Vec3::new(1.18, 1.32, -2.34),
        1,
    );
    push_quad(
        &mut tris,
        Vec3::new(-1.10, -0.37, -2.33),
        Vec3::new(-1.10, 1.24, -2.33),
        Vec3::new(1.10, 1.24, -2.33),
        Vec3::new(1.10, -0.37, -2.33),
        Vec3::Z,
        5,
    );

    // 6. Plinto escalonado central
    push_box(
        &mut tris,
        Vec3::new(-1.45, floor_y, -0.75),
        Vec3::new(1.45, -0.78, 0.75),
        4,
    );
    push_box(
        &mut tris,
        Vec3::new(-1.15, -0.78, -0.55),
        Vec3::new(1.15, -0.66, 0.55),
        1,
    );

    // 7. Objetos-herói
    // 7a. Esfera Chrome espelhada
    push_uv_sphere(&mut tris, Vec3::new(-0.82, -0.24, 0.12), 0.42, 16, 28, 5);
    // 7b. Esfera de Vidro Crown
    push_uv_sphere(&mut tris, Vec3::new(0.82, -0.24, 0.12), 0.42, 16, 28, 6);
    // 7c. Toroide de Ouro Escovado inclinado
    let rot = Mat3::from_rotation_x(0.55) * Mat3::from_rotation_z(-0.35);
    push_torus(&mut tris, Vec3::new(0.0, -0.24, -0.05), 0.36, 0.13, 24, 16, rot, 7);
    // 7d. Octaedro Diamante/Cristal flutuante
    push_octahedron(&mut tris, Vec3::new(0.0, 0.62, 0.15), 0.34, 8);

    // 7e. Trio de calibração de roughness (cobre 0.05, alumínio 0.25, bronze 0.65)
    push_uv_sphere(&mut tris, Vec3::new(-0.68, floor_y + 0.22, 1.18), 0.22, 12, 20, 9);
    push_uv_sphere(&mut tris, Vec3::new(0.00, floor_y + 0.22, 1.18), 0.22, 12, 20, 10);
    push_uv_sphere(&mut tris, Vec3::new(0.68, floor_y + 0.22, 1.18), 0.22, 12, 20, 11);

    // 8. Emissores HDR (painel superior quente + barra ciano + barra âmbar)
    push_quad(
        &mut tris,
        Vec3::new(-0.75, 1.66, 0.65),
        Vec3::new(0.75, 1.66, 0.65),
        Vec3::new(0.75, 1.66, -0.25),
        Vec3::new(-0.75, 1.66, -0.25),
        Vec3::NEG_Y,
        12,
    );
    push_box(
        &mut tris,
        Vec3::new(-2.36, -0.80, -1.35),
        Vec3::new(-2.26, 1.15, -1.18),
        13,
    );
    push_box(
        &mut tris,
        Vec3::new(1.58, -0.80, -2.05),
        Vec3::new(1.74, 1.15, -1.92),
        14,
    );

    SceneData::from_geometry(tris, materials)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::cpu_pathtracer::CpuPathTracer;
    use crate::scene::camera::OrbitCamera;

    #[test]
    fn test_showcase_scene_has_all_material_archetypes() {
        let scene = build_showcase_scene();
        assert!(scene.bvh.nodes.len() > 50);
        assert!(scene.bvh.triangles.len() > 500);

        let has_diffuse = scene.materials.iter().any(|m| m.metallic < 0.1 && m.transmission < 0.1 && m.emissive[3] <= 0.1);
        let has_mirror = scene.materials.iter().any(|m| m.metallic > 0.9 && m.roughness < 0.05);
        let has_brushed_metal = scene.materials.iter().any(|m| m.metallic > 0.9 && m.roughness >= 0.15);
        let has_glass = scene.materials.iter().any(|m| m.transmission > 0.5 && m.ior >= 1.5);
        let has_hdr_emissive = scene.materials.iter().any(|m| m.emissive[3] > 1.0);

        assert!(has_diffuse, "Falta material difuso");
        assert!(has_mirror, "Falta espelho metalico");
        assert!(has_brushed_metal, "Falta metal escovado");
        assert!(has_glass, "Falta vidro/cristal transmissivo");
        assert!(has_hdr_emissive, "Falta emissivo HDR");
    }

    #[test]
    fn test_showcase_scene_camera_and_cpu_pt() {
        let scene = build_showcase_scene();
        let cam = OrbitCamera::default();
        let ro = cam.position();
        let rd = (cam.target - ro).normalize();

        let hit = scene.bvh.trace_closest(ro, rd, 50.0);
        assert!(hit.is_some(), "Raio central da OrbitCamera::default deve atingir a cena Showcase");

        let mut pt = CpuPathTracer::new(24, 24).expect("ThreadPool deve inicializar");
        let buf = pt.render_progressive_pass(&scene, &cam);
        assert_eq!(buf.len(), 24 * 24);
        assert!(buf.iter().any(|px| px[0] > 0.0 || px[1] > 0.0 || px[2] > 0.0));
    }
}
