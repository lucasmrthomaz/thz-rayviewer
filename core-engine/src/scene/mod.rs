pub mod bvh;
pub mod camera;
pub mod cornell_box;
pub mod gltf_loader;
pub mod showcase;

use bvh::{GpuMaterial, GpuTriangle, SahBvh};

#[derive(Debug, Clone)]
pub struct SceneData {
    pub bvh: SahBvh,
    pub materials: Vec<GpuMaterial>,
}

impl SceneData {
    pub fn from_geometry(triangles: Vec<GpuTriangle>, materials: Vec<GpuMaterial>) -> Self {
        Self {
            bvh: SahBvh::build(triangles),
            materials,
        }
    }
}
