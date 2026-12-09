use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct CameraUniforms {
    pub view_proj_jittered: [[f32; 4]; 4],
    pub view_proj_unjittered: [[f32; 4]; 4],
    pub prev_view_proj_unjittered: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub camera_pos: [f32; 4],
    pub light_dir_intensity: [f32; 4],
    pub jitter_and_frame: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct OrbitCamera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
    pub fov_y_radians: f32,
    pub near: f32,
    pub far: f32,
    prev_view_proj_unjittered: Mat4,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        let mut cam = Self {
            yaw: 0.18,
            pitch: 0.22,
            distance: 5.4,
            target: Vec3::new(0.0, -0.1, 0.0),
            fov_y_radians: 50.0_f32.to_radians(),
            near: 0.05,
            far: 100.0,
            prev_view_proj_unjittered: Mat4::IDENTITY,
        };
        cam.prev_view_proj_unjittered = cam.view_proj_unjittered(1220.0 / 2712.0);
        cam
    }
}

pub fn halton(mut index: u32, base: u32) -> f32 {
    let mut f = 1.0_f32;
    let mut r = 0.0_f32;
    let b = base as f32;
    while index > 0 {
        f /= b;
        r += f * (index % base) as f32;
        index /= base;
    }
    r
}

impl OrbitCamera {
    pub fn position(&self) -> Vec3 {
        let cp = self.pitch.cos();
        let offset = Vec3::new(
            self.distance * cp * self.yaw.sin(),
            self.distance * self.pitch.sin(),
            self.distance * cp * self.yaw.cos(),
        );
        self.target + offset
    }

    pub fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.position(), self.target, Vec3::Y)
    }

    pub fn projection_matrix(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh(self.fov_y_radians, aspect.max(0.1), self.near, self.far)
    }

    pub fn view_proj_unjittered(&self, aspect: f32) -> Mat4 {
        self.projection_matrix(aspect) * self.view_matrix()
    }

    pub fn build_uniforms(
        &mut self,
        internal_w: u32,
        internal_h: u32,
        frame_index: u64,
        scale_factor: f32,
        gpu_rt_mode: u32,
    ) -> CameraUniforms {
        let aspect = (internal_w.max(1) as f32) / (internal_h.max(1) as f32);
        let view = self.view_matrix();
        let mut proj_jittered = self.projection_matrix(aspect);
        let proj_unjittered = proj_jittered;

        let sample_idx = ((frame_index % 16) + 1) as u32;
        let jx = (halton(sample_idx, 2) - 0.5) * 2.0 / (internal_w.max(1) as f32);
        let jy = (halton(sample_idx, 3) - 0.5) * 2.0 / (internal_h.max(1) as f32);

        proj_jittered.z_axis.x += jx;
        proj_jittered.z_axis.y += jy;

        let curr_unjittered = proj_unjittered * view;
        let curr_jittered = proj_jittered * view;
        let inv_vp = curr_jittered.inverse();
        let pos = self.position();

        let uniforms = CameraUniforms {
            view_proj_jittered: curr_jittered.to_cols_array_2d(),
            view_proj_unjittered: curr_unjittered.to_cols_array_2d(),
            prev_view_proj_unjittered: self.prev_view_proj_unjittered.to_cols_array_2d(),
            inv_view_proj: inv_vp.to_cols_array_2d(),
            camera_pos: [pos.x, pos.y, pos.z, gpu_rt_mode as f32],
            light_dir_intensity: [0.35, 0.85, 0.40, 3.2],
            jitter_and_frame: [jx * 0.5, jy * 0.5, frame_index as f32, scale_factor],
        };

        self.prev_view_proj_unjittered = curr_unjittered;
        uniforms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_halton_sequence_bounds() {
        for i in 1..=16 {
            let h2 = halton(i, 2);
            let h3 = halton(i, 3);
            assert!((0.0..1.0).contains(&h2));
            assert!((0.0..1.0).contains(&h3));
        }
        assert!((halton(1, 2) - 0.5).abs() < 1e-6);
        assert!((halton(2, 2) - 0.25).abs() < 1e-6);
    }
}
