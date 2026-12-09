#[cfg(unix)]
use std::io::Read;
use glam::{Mat4, Vec3};
use crate::scene::bvh::{GpuMaterial, GpuTriangle};
use crate::scene::SceneData;

fn sample_image_average_raw_rgb(img: &gltf::image::Data) -> [f32; 3] {
    let w = img.width as usize;
    let h = img.height as usize;
    if w == 0 || h == 0 || img.pixels.is_empty() {
        return [1.0, 1.0, 1.0];
    }
    let step_x = (w / 32).max(1);
    let step_y = (h / 32).max(1);
    let mut sum = [0.0_f64; 3];
    let mut count = 0u64;

    let bpp = match img.format {
        gltf::image::Format::R8 => 1,
        gltf::image::Format::R8G8 => 2,
        gltf::image::Format::R8G8B8 => 3,
        gltf::image::Format::R8G8B8A8 => 4,
        _ => return [1.0, 1.0, 1.0],
    };

    for y in (0..h).step_by(step_y) {
        for x in (0..w).step_by(step_x) {
            let idx = (y * w + x) * bpp;
            if idx + bpp > img.pixels.len() {
                continue;
            }
            let (r, g, b) = match bpp {
                1 => {
                    let v = img.pixels[idx] as f64 / 255.0;
                    (v, v, v)
                }
                2 => (
                    img.pixels[idx] as f64 / 255.0,
                    img.pixels[idx + 1] as f64 / 255.0,
                    0.5,
                ),
                _ => (
                    img.pixels[idx] as f64 / 255.0,
                    img.pixels[idx + 1] as f64 / 255.0,
                    img.pixels[idx + 2] as f64 / 255.0,
                ),
            };
            sum[0] += r;
            sum[1] += g;
            sum[2] += b;
            count += 1;
        }
    }

    if count == 0 {
        return [1.0, 1.0, 1.0];
    }
    let inv = 1.0 / (count as f64);
    [
        (sum[0] * inv) as f32,
        (sum[1] * inv) as f32,
        (sum[2] * inv) as f32,
    ]
}

fn sample_image_average_rgb(img: &gltf::image::Data) -> [f32; 3] {
    let raw = sample_image_average_raw_rgb(img);
    [
        raw[0].powf(2.2).clamp(0.02, 1.0),
        raw[1].powf(2.2).clamp(0.02, 1.0),
        raw[2].powf(2.2).clamp(0.02, 1.0),
    ]
}

pub fn load_glb_from_bytes(bytes: &[u8]) -> Result<SceneData, String> {
    let (doc, buffers, images) =
        gltf::import_slice(bytes).map_err(|e| format!("Falha ao importar glTF/GLB: {e}"))?;

    let mut materials: Vec<GpuMaterial> = doc
        .materials()
        .map(|m| {
            let pbr = m.pbr_metallic_roughness();
            let mut base = pbr.base_color_factor();
            if let Some(tex_info) = pbr.base_color_texture() {
                let img_idx = tex_info.texture().source().index();
                if let Some(img) = images.get(img_idx) {
                    let avg = sample_image_average_rgb(img);
                    base[0] *= avg[0];
                    base[1] *= avg[1];
                    base[2] *= avg[2];
                }
            }
            let mut metallic = pbr.metallic_factor();
            let mut roughness = pbr.roughness_factor();
            if let Some(mr_info) = pbr.metallic_roughness_texture() {
                let img_idx = mr_info.texture().source().index();
                if let Some(img) = images.get(img_idx) {
                    let mr = sample_image_average_raw_rgb(img);
                    // glTF 2.0: G = roughness, B = metallic
                    roughness *= mr[1];
                    metallic *= mr[2];
                }
            }

            let mut em = m.emissive_factor();
            let em_strength = m.emissive_strength().unwrap_or(1.0);
            let mut has_emissive = (em[0] + em[1] + em[2]) > 0.01;
            if has_emissive {
                if let Some(em_info) = m.emissive_texture() {
                    let img_idx = em_info.texture().source().index();
                    if let Some(img) = images.get(img_idx) {
                        let avg_em = sample_image_average_rgb(img);
                        em[0] *= avg_em[0];
                        em[1] *= avg_em[1];
                        em[2] *= avg_em[2];
                        let max_ch = em[0].max(em[1]).max(em[2]);
                        if max_ch < 0.15 {
                            has_emissive = false;
                        }
                    }
                }
            }

            let mut transmission = m.transmission().map_or(0.0, |t| t.transmission_factor());
            let mut ior = m.ior().unwrap_or(1.5);
            if m.alpha_mode() == gltf::material::AlphaMode::Blend && base[3] < 0.85 && transmission < 0.5 {
                transmission = (1.0 - base[3]).clamp(0.75, 0.96);
                ior = 1.52;
                roughness = roughness.min(0.06);
            }

            GpuMaterial {
                base_color: base,
                emissive: [
                    em[0],
                    em[1],
                    em[2],
                    if has_emissive { em_strength.max(1.0) } else { 0.0 },
                ],
                metallic: metallic.clamp(0.0, 1.0),
                roughness: roughness.clamp(0.02, 1.0),
                ior,
                transmission,
            }
        })
        .collect();

    if materials.is_empty() {
        materials.push(GpuMaterial {
            base_color: [0.8, 0.8, 0.8, 1.0],
            emissive: [0.0; 4],
            metallic: 0.1,
            roughness: 0.6,
            ior: 1.5,
            transmission: 0.0,
        });
    }

    let mut raw_tris = Vec::new();
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);

    for scene in doc.scenes() {
        for node in scene.nodes() {
            collect_node_triangles(&node, Mat4::IDENTITY, &buffers, &mut raw_tris, &mut bmin, &mut bmax);
        }
    }

    if raw_tris.is_empty() {
        return Err("Arquivo glTF/GLB nao contem triangulos validos".to_string());
    }

    let center = (bmin + bmax) * 0.5;
    let max_extent = (bmax - bmin).max_element().max(1e-5);
    let scale = 2.0 / max_extent;

    let mut norm_min_y = f32::INFINITY;
    for tri in &mut raw_tris {
        let p0 = (tri.p0() - center) * scale;
        let e1 = tri.e1() * scale;
        let e2 = tri.e2() * scale;
        let p1 = p0 + e1;
        let p2 = p0 + e2;
        norm_min_y = norm_min_y.min(p0.y).min(p1.y).min(p2.y);

        tri.v0[0] = p0.x;
        tri.v0[1] = p0.y;
        tri.v0[2] = p0.z;
        tri.e1[0] = e1.x;
        tri.e1[1] = e1.y;
        tri.e1[2] = e1.z;
        tri.e2[0] = e2.x;
        tri.e2[1] = e2.y;
        tri.e2[2] = e2.z;
    }

    // Adiciona piso de estúdio reflexivo abaixo do modelo para sombras e reflexos RT/FSR
    let floor_mat_idx = materials.len() as u32;
    materials.push(GpuMaterial {
        base_color: [0.22, 0.24, 0.28, 1.0],
        emissive: [0.0; 4],
        metallic: 0.22,
        roughness: 0.14,
        ior: 1.5,
        transmission: 0.0,
    });
    let fy = norm_min_y - 0.002;
    let fs = 2.6_f32;
    let fp0 = Vec3::new(-fs, fy, -fs);
    let fp1 = Vec3::new(fs, fy, -fs);
    let fp2 = Vec3::new(fs, fy, fs);
    let fp3 = Vec3::new(-fs, fy, fs);
    raw_tris.push(GpuTriangle::from_vertices(
        fp0, fp1, fp2, Vec3::Y, Vec3::Y, Vec3::Y, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], floor_mat_idx,
    ));
    raw_tris.push(GpuTriangle::from_vertices(
        fp0, fp2, fp3, Vec3::Y, Vec3::Y, Vec3::Y, [0.0, 0.0], [1.0, 1.0], [0.0, 1.0], floor_mat_idx,
    ));

    Ok(SceneData::from_geometry(raw_tris, materials))
}

#[cfg(unix)]
pub fn load_glb_from_raw_fd(fd: i32) -> Result<SceneData, String> {
    use std::fs::File;
    use std::os::unix::io::FromRawFd;

    let mut file = unsafe { File::from_raw_fd(fd) };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|e| format!("Falha ao ler fd={fd}: {e}"))?;
    load_glb_from_bytes(&bytes)
}

#[cfg(not(unix))]
pub fn load_glb_from_raw_fd(_fd: i32) -> Result<SceneData, String> {
    Err("load_glb_from_raw_fd disponivel apenas em alvos Unix/Android".to_string())
}

fn collect_node_triangles(
    node: &gltf::Node,
    parent_transform: Mat4,
    buffers: &[gltf::buffer::Data],
    out_tris: &mut Vec<GpuTriangle>,
    bmin: &mut Vec3,
    bmax: &mut Vec3,
) {
    let local = Mat4::from_cols_array_2d(&node.transform().matrix());
    let world = parent_transform * local;
    let normal_mat = world.inverse().transpose();

    if let Some(mesh) = node.mesh() {
        for prim in mesh.primitives() {
            let reader = prim.reader(|b| Some(&buffers[b.index()]));
            let positions: Vec<Vec3> = match reader.read_positions() {
                Some(iter) => iter.map(Vec3::from_array).collect(),
                None => continue,
            };
            let normals: Vec<Vec3> = reader
                .read_normals()
                .map(|iter| iter.map(Vec3::from_array).collect())
                .unwrap_or_else(|| vec![Vec3::Y; positions.len()]);
            let uvs: Vec<[f32; 2]> = reader
                .read_tex_coords(0)
                .map(|tc| tc.into_f32().collect())
                .unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]);

            let indices: Vec<u32> = reader
                .read_indices()
                .map(|ind| ind.into_u32().collect())
                .unwrap_or_else(|| (0..positions.len() as u32).collect());

            let mat_idx = prim.material().index().unwrap_or(0) as u32;

            for tri_idx in indices.chunks_exact(3) {
                let (i0, i1, i2) = (tri_idx[0] as usize, tri_idx[1] as usize, tri_idx[2] as usize);
                if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
                    continue;
                }
                let p0 = world.transform_point3(positions[i0]);
                let p1 = world.transform_point3(positions[i1]);
                let p2 = world.transform_point3(positions[i2]);

                *bmin = bmin.min(p0).min(p1).min(p2);
                *bmax = bmax.max(p0).max(p1).max(p2);

                let n0 = normal_mat.transform_vector3(normals[i0]).normalize_or_zero();
                let n1 = normal_mat.transform_vector3(normals[i1]).normalize_or_zero();
                let n2 = normal_mat.transform_vector3(normals[i2]).normalize_or_zero();

                out_tris.push(GpuTriangle::from_vertices(
                    p0, p1, p2, n0, n1, n2, uvs[i0], uvs[i1], uvs[i2], mat_idx,
                ));
            }
        }
    }

    for child in node.children() {
        collect_node_triangles(&child, world, buffers, out_tris, bmin, bmax);
    }
}
