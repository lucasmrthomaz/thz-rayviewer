use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::hal_bridge::ahb_zerocopy::{pack_rgba32f_to_rgba16f, AhbZeroCopyBuffer};
use crate::hal_bridge::vulkan_context::VulkanHybridContext;
use crate::renderer::cpu_pathtracer::CpuPathTracer;
use crate::scene::bvh::{GpuBvhNode, GpuMaterial, GpuTriangle};
use crate::scene::camera::{CameraUniforms, OrbitCamera};
use crate::scene::SceneData;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PostUniforms {
    pub sharpness: f32,
    pub exposure: f32,
    pub _pad0: f32,
    pub _pad1: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct RasterVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct MaterialDrawBatch {
    pub material_idx: u32,
    pub first_vertex: u32,
    pub vertex_count: u32,
}

pub struct GpuSceneResources {
    pub vertex_buffer: wgpu::Buffer,
    pub draw_batches: Vec<MaterialDrawBatch>,
    pub bvh_nodes_buffer: wgpu::Buffer,
    pub triangles_buffer: wgpu::Buffer,
    pub materials_buffer: wgpu::Buffer,
    pub material_uniform_bind_groups: Vec<wgpu::BindGroup>,
}

impl GpuSceneResources {
    pub fn from_scene(
        device: &wgpu::Device,
        gbuffer_material_bgl: &wgpu::BindGroupLayout,
        scene: &SceneData,
    ) -> Self {
        let mats: Vec<GpuMaterial> = if scene.materials.is_empty() {
            vec![GpuMaterial {
                base_color: [0.8, 0.8, 0.8, 1.0],
                emissive: [0.0; 4],
                metallic: 0.0,
                roughness: 0.8,
                ior: 1.5,
                transmission: 0.0,
            }]
        } else {
            scene.materials.clone()
        };

        let mat_count = mats.len();
        let mut buckets: Vec<Vec<RasterVertex>> = vec![Vec::new(); mat_count];

        for tri in &scene.bvh.triangles {
            let m_idx = (tri.material_idx as usize).min(mat_count - 1);
            let p0 = [tri.v0[0], tri.v0[1], tri.v0[2]];
            let p1 = [
                tri.v0[0] + tri.e1[0],
                tri.v0[1] + tri.e1[1],
                tri.v0[2] + tri.e1[2],
            ];
            let p2 = [
                tri.v0[0] + tri.e2[0],
                tri.v0[1] + tri.e2[1],
                tri.v0[2] + tri.e2[2],
            ];
            let n0 = [tri.n0[0], tri.n0[1], tri.n0[2]];
            let n1 = [tri.n1[0], tri.n1[1], tri.n1[2]];
            let n2 = [tri.n2[0], tri.n2[1], tri.n2[2]];
            let uv0 = [tri.v0[3], tri.e1[3]];
            let uv1 = [tri.e2[3], tri.n0[3]];
            let uv2 = [tri.n1[3], tri.n2[3]];

            buckets[m_idx].push(RasterVertex { position: p0, normal: n0, uv: uv0 });
            buckets[m_idx].push(RasterVertex { position: p1, normal: n1, uv: uv1 });
            buckets[m_idx].push(RasterVertex { position: p2, normal: n2, uv: uv2 });
        }

        let mut all_vertices = Vec::new();
        let mut draw_batches = Vec::new();
        for (m_idx, verts) in buckets.into_iter().enumerate() {
            if verts.is_empty() {
                continue;
            }
            let first_vertex = all_vertices.len() as u32;
            let vertex_count = verts.len() as u32;
            all_vertices.extend(verts);
            draw_batches.push(MaterialDrawBatch {
                material_idx: m_idx as u32,
                first_vertex,
                vertex_count,
            });
        }

        if all_vertices.is_empty() {
            all_vertices.push(RasterVertex {
                position: [0.0; 3],
                normal: [0.0, 1.0, 0.0],
                uv: [0.0; 2],
            });
        }

        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Scene Raster Vertex Buffer"),
            contents: bytemuck::cast_slice(&all_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let nodes_slice: Vec<GpuBvhNode> = if scene.bvh.nodes.is_empty() {
            vec![GpuBvhNode::default()]
        } else {
            scene.bvh.nodes.clone()
        };
        let bvh_nodes_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("BVH Nodes Storage Buffer"),
            contents: bytemuck::cast_slice(&nodes_slice),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let tris_slice: Vec<GpuTriangle> = if scene.bvh.triangles.is_empty() {
            vec![GpuTriangle::from_vertices(
                glam::Vec3::ZERO,
                glam::Vec3::ZERO,
                glam::Vec3::ZERO,
                glam::Vec3::Y,
                glam::Vec3::Y,
                glam::Vec3::Y,
                [0.0; 2],
                [0.0; 2],
                [0.0; 2],
                0,
            )]
        } else {
            scene.bvh.triangles.clone()
        };
        let triangles_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("BVH Triangles Storage Buffer"),
            contents: bytemuck::cast_slice(&tris_slice),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let materials_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Materials Storage Buffer"),
            contents: bytemuck::cast_slice(&mats),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let mut material_uniform_bind_groups = Vec::with_capacity(mats.len());
        for (idx, mat) in mats.iter().enumerate() {
            let ubuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&format!("Material Uniform {idx}")),
                contents: bytemuck::bytes_of(mat),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&format!("Material BindGroup {idx}")),
                layout: gbuffer_material_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ubuf.as_entire_binding(),
                }],
            });
            material_uniform_bind_groups.push(bg);
        }

        Self {
            vertex_buffer,
            draw_batches,
            bvh_nodes_buffer,
            triangles_buffer,
            materials_buffer,
            material_uniform_bind_groups,
        }
    }
}

pub struct RenderTargets {
    pub internal_w: u32,
    pub internal_h: u32,
    pub history_w: u32,
    pub history_h: u32,
    pub g_albedo_metallic: wgpu::Texture,
    pub g_normal_roughness: wgpu::Texture,
    pub g_motion_reactive: wgpu::Texture,
    pub g_depth: wgpu::Texture,
    pub rt_color_low: wgpu::Texture,
    pub history_a: wgpu::Texture,
    pub history_b: wgpu::Texture,
    pub history_flip: bool,
}

impl RenderTargets {
    pub fn new(device: &wgpu::Device, internal_w: u32, internal_h: u32, history_w: u32, history_h: u32) -> Self {
        let low_size = wgpu::Extent3d {
            width: internal_w.max(1),
            height: internal_h.max(1),
            depth_or_array_layers: 1,
        };
        let history_size = wgpu::Extent3d {
            width: history_w.max(1),
            height: history_h.max(1),
            depth_or_array_layers: 1,
        };

        let make_tex = |label: &str, size: wgpu::Extent3d, format: wgpu::TextureFormat, usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };

        let g_usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let rt_usage = wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST;
        let storage_usage = wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING;

        Self {
            internal_w: low_size.width,
            internal_h: low_size.height,
            history_w: history_size.width,
            history_h: history_size.height,
            g_albedo_metallic: make_tex("g_albedo_metallic", low_size, wgpu::TextureFormat::Rgba8Unorm, g_usage),
            g_normal_roughness: make_tex("g_normal_roughness", low_size, wgpu::TextureFormat::Rgba16Float, g_usage),
            g_motion_reactive: make_tex("g_motion_reactive", low_size, wgpu::TextureFormat::Rgba16Float, g_usage),
            g_depth: make_tex("g_depth", low_size, wgpu::TextureFormat::Depth32Float, g_usage),
            rt_color_low: make_tex("rt_color_low", low_size, wgpu::TextureFormat::Rgba16Float, rt_usage),
            history_a: make_tex("history_a", history_size, wgpu::TextureFormat::Rgba16Float, storage_usage),
            history_b: make_tex("history_b", history_size, wgpu::TextureFormat::Rgba16Float, storage_usage),
            history_flip: false,
        }
    }

    pub fn history_read_write(&self) -> (&wgpu::Texture, &wgpu::Texture) {
        if self.history_flip {
            (&self.history_b, &self.history_a)
        } else {
            (&self.history_a, &self.history_b)
        }
    }

    pub fn swap_history(&mut self) {
        self.history_flip = !self.history_flip;
    }
}

pub struct HybridRenderPipelines {
    pub gbuffer_render_pipeline: wgpu::RenderPipeline,
    pub rt_compute_pipeline: wgpu::ComputePipeline,
    pub temporal_compute_pipeline: wgpu::ComputePipeline,
    pub rcas_render_pipeline: wgpu::RenderPipeline,
    pub linear_sampler: wgpu::Sampler,
}

impl HybridRenderPipelines {
    pub fn new(device: &wgpu::Device, swapchain_format: wgpu::TextureFormat) -> Self {
        let gbuffer_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gbuffer_pbr.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/gbuffer_pbr.wgsl").into()),
        });
        let rt_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rt_bvh_compute.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/rt_bvh_compute.wgsl").into()),
        });
        let temporal_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("temporal_reproject.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/temporal_reproject.wgsl").into()),
        });
        let rcas_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rcas_tonemap.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/rcas_tonemap.wgsl").into()),
        });

        let gbuffer_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<RasterVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x2,
                },
            ],
        };

        let gbuffer_render_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("G-Buffer PBR Pipeline"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &gbuffer_shader,
                entry_point: Some("vs_main"),
                buffers: &[gbuffer_vertex_layout],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &gbuffer_shader,
                entry_point: Some("fs_main"),
                targets: &[
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                ],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let rt_compute_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("RT BVH Compute Pipeline"),
            layout: None,
            module: &rt_shader,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let temporal_compute_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Temporal Upscaler Pipeline"),
            layout: None,
            module: &temporal_shader,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let rcas_render_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("RCAS + ACES ToneMap Pipeline"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &rcas_shader,
                entry_point: Some("vs_fullscreen"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &rcas_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: swapchain_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Linear Clamp Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Self {
            gbuffer_render_pipeline,
            rt_compute_pipeline,
            temporal_compute_pipeline,
            rcas_render_pipeline,
            linear_sampler,
        }
    }
}

pub struct HybridGpuRenderer {
    pub ctx: VulkanHybridContext,
    pub pipelines: HybridRenderPipelines,
    pub targets: RenderTargets,
    pub scene_res: GpuSceneResources,
    pub camera_buffer: wgpu::Buffer,
    pub post_buffer: wgpu::Buffer,
    pub ahb_bridge: Option<AhbZeroCopyBuffer>,
    pub ahb_texture: Option<wgpu::Texture>,
    pub cpu_rgba16f_staging: Vec<u16>,
}

impl HybridGpuRenderer {
    pub fn new(
        ctx: VulkanHybridContext,
        scene: &SceneData,
        internal_w: u32,
        internal_h: u32,
        history_w: u32,
        history_h: u32,
    ) -> Self {
        let pipelines = HybridRenderPipelines::new(&ctx.device, ctx.surface_config.format);
        let targets = RenderTargets::new(&ctx.device, internal_w, internal_h, history_w, history_h);
        let mat_bgl = pipelines.gbuffer_render_pipeline.get_bind_group_layout(1);
        let scene_res = GpuSceneResources::from_scene(&ctx.device, &mat_bgl, scene);

        let camera_buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("CameraUniforms Buffer"),
            size: std::mem::size_of::<CameraUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let post_buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("PostUniforms Buffer"),
            size: std::mem::size_of::<PostUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let (ahb_bridge, ahb_texture) = Self::init_ahb(&ctx, internal_w, internal_h);
        let cpu_rgba16f_staging = vec![0u16; (internal_w.max(1) * internal_h.max(1) * 4) as usize];

        Self {
            ctx,
            pipelines,
            targets,
            scene_res,
            camera_buffer,
            post_buffer,
            ahb_bridge,
            ahb_texture,
            cpu_rgba16f_staging,
        }
    }

    fn init_ahb(
        ctx: &VulkanHybridContext,
        internal_w: u32,
        internal_h: u32,
    ) -> (Option<AhbZeroCopyBuffer>, Option<wgpu::Texture>) {
        match AhbZeroCopyBuffer::new(internal_w, internal_h) {
            Ok(mut ahb) => match unsafe { ahb.try_import_vulkan_texture(ctx) } {
                Ok(tex) => {
                    log::info!("AHardwareBuffer zero-copy ativo ({}x{}, stride={})", ahb.width(), ahb.height(), ahb.stride_pixels());
                    (Some(ahb), Some(tex))
                }
                Err(e) => {
                    log::info!("AHB zero-copy indisponivel ({e}); usando fallback queue.write_texture");
                    (None, None)
                }
            },
            Err(e) => {
                log::warn!("Falha ao alocar AHardwareBuffer ({e}); usando fallback queue.write_texture");
                (None, None)
            }
        }
    }

    pub fn resize_surface(&mut self, width: u32, height: u32) {
        self.ctx.resize(width, height);
    }

    pub fn rebuild_targets(&mut self, internal_w: u32, internal_h: u32, history_w: u32, history_h: u32) {
        self.targets = RenderTargets::new(&self.ctx.device, internal_w, internal_h, history_w, history_h);
        let (ahb_bridge, ahb_texture) = Self::init_ahb(&self.ctx, internal_w, internal_h);
        self.ahb_bridge = ahb_bridge;
        self.ahb_texture = ahb_texture;
        self.cpu_rgba16f_staging
            .resize((internal_w.max(1) * internal_h.max(1) * 4) as usize, 0);
    }

    pub fn upload_scene(&mut self, scene: &SceneData) {
        let mat_bgl = self.pipelines.gbuffer_render_pipeline.get_bind_group_layout(1);
        self.scene_res = GpuSceneResources::from_scene(&self.ctx.device, &mat_bgl, scene);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_frame(
        &mut self,
        render_mode: i32,
        scene: &SceneData,
        camera: &mut OrbitCamera,
        cpu_pt: &mut CpuPathTracer,
        rcas_sharpness: f32,
        exposure: f32,
        frame_index: u64,
        scale_factor: f32,
    ) -> Result<(), String> {
        let iw = self.targets.internal_w;
        let ih = self.targets.internal_h;
        let hw = self.targets.history_w;
        let hh = self.targets.history_h;

        let gpu_rt_mode = match render_mode {
            2 => 0u32, // Raster PBR
            3 => 2u32, // FSR RT (Checkerboard 50% + Bilateral Shared + Catmull-Rom)
            _ => 1u32, // RT GPU completo
        };
        let cam_uniforms = camera.build_uniforms(iw, ih, frame_index, scale_factor, gpu_rt_mode);
        self.ctx
            .queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&cam_uniforms));

        let post_uniforms = PostUniforms {
            sharpness: rcas_sharpness,
            exposure,
            _pad0: 0.0,
            _pad1: 0.0,
        };
        self.ctx
            .queue
            .write_buffer(&self.post_buffer, 0, bytemuck::bytes_of(&post_uniforms));

        let surface_tex = match self.ctx.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.ctx.surface.configure(&self.ctx.device, &self.ctx.surface_config);
                return Ok(());
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(()),
            Err(e) => return Err(format!("SurfaceError: {e}")),
        };

        let swap_view = surface_tex
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let g_albedo_view = self
            .targets
            .g_albedo_metallic
            .create_view(&wgpu::TextureViewDescriptor::default());
        let g_normal_view = self
            .targets
            .g_normal_roughness
            .create_view(&wgpu::TextureViewDescriptor::default());
        let g_motion_view = self
            .targets
            .g_motion_reactive
            .create_view(&wgpu::TextureViewDescriptor::default());
        let g_depth_view = self
            .targets
            .g_depth
            .create_view(&wgpu::TextureViewDescriptor::default());
        let rt_color_view = self
            .targets
            .rt_color_low
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("THZ Hybrid Frame Encoder"),
            });

        let rcas_input_view: wgpu::TextureView = match render_mode {
            1 => {
                // Modo 1: CPU Progressive Path Tracer (ARM NEON + rayon)
                cpu_pt.resize(iw, ih);
                let pixels = cpu_pt.render_progressive_pass(scene, camera);

                if let (Some(ahb), Some(ahb_tex)) = (&mut self.ahb_bridge, &self.ahb_texture) {
                    if let Err(e) = ahb.upload_rgba32f(pixels) {
                        log::warn!("AHB upload falhou ({e}); fallback write_texture");
                        self.upload_cpu_fallback(pixels, iw, ih);
                        rt_color_view
                    } else {
                        ahb_tex.create_view(&wgpu::TextureViewDescriptor::default())
                    }
                } else {
                    self.upload_cpu_fallback(pixels, iw, ih);
                    rt_color_view
                }
            }
            _ => {
                // Modo 0 (RT GPU, gpu_rt_mode=1), Modo 2 (Raster PBR, gpu_rt_mode=0)
                // e Modo 3 (FSR RT Checkerboard, gpu_rt_mode=2):
                // Pass 1 (G-Buffer) -> Pass 2 (Shading/RT Compute) -> Pass 3 (Catmull-Rom TAAU) -> Pass 4 (RCAS)
                self.encode_gbuffer_pass(
                    &mut encoder,
                    &g_albedo_view,
                    &g_normal_view,
                    &g_motion_view,
                    &g_depth_view,
                );

                // Pass 2: RT BVH / PBR Shading Compute
                let rt_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("RT BVH BindGroup"),
                    layout: &self.pipelines.rt_compute_pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.camera_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: self.scene_res.bvh_nodes_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: self.scene_res.triangles_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: self.scene_res.materials_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&g_albedo_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&g_normal_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(&g_depth_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::TextureView(&rt_color_view),
                        },
                    ],
                });
                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Pass 2: RT BVH Compute"),
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&self.pipelines.rt_compute_pipeline);
                    cpass.set_bind_group(0, &rt_bg, &[]);
                    cpass.dispatch_workgroups((iw + 7) / 8, (ih + 7) / 8, 1);
                }

                // Pass 3: TAAU Temporal Reproject
                let (hist_in, hist_out) = self.targets.history_read_write();
                let hist_in_view = hist_in.create_view(&wgpu::TextureViewDescriptor::default());
                let hist_out_view = hist_out.create_view(&wgpu::TextureViewDescriptor::default());

                let taau_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("TAAU BindGroup"),
                    layout: &self.pipelines.temporal_compute_pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&rt_color_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&g_motion_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&hist_in_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&hist_out_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&g_depth_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: self.camera_buffer.as_entire_binding(),
                        },
                    ],
                });
                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Pass 3: TSR Mobile Reproject"),
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&self.pipelines.temporal_compute_pipeline);
                    cpass.set_bind_group(0, &taau_bg, &[]);
                    cpass.dispatch_workgroups((hw + 7) / 8, (hh + 7) / 8, 1);
                }

                hist_out_view
            }
        };

        // Pass 4: RCAS + ACES ToneMap para Swapchain
        let rcas_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("RCAS BindGroup"),
            layout: &self.pipelines.rcas_render_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&rcas_input_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.post_buffer.as_entire_binding(),
                },
            ],
        });
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Pass 4: RCAS + ACES ToneMap"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &swap_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rpass.set_pipeline(&self.pipelines.rcas_render_pipeline);
            rpass.set_bind_group(0, &rcas_bg, &[]);
            rpass.draw(0..3, 0..1);
        }

        self.ctx.queue.submit(Some(encoder.finish()));
        surface_tex.present();

        if render_mode != 1 {
            self.targets.swap_history();
        }
        Ok(())
    }

    fn upload_cpu_fallback(&mut self, pixels: &[[f32; 4]], iw: u32, ih: u32) {
        let needed = (iw as usize) * (ih as usize) * 4;
        if self.cpu_rgba16f_staging.len() != needed {
            self.cpu_rgba16f_staging.resize(needed, 0);
        }
        pack_rgba32f_to_rgba16f(pixels, iw, ih, iw, &mut self.cpu_rgba16f_staging);
        self.ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.targets.rt_color_low,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&self.cpu_rgba16f_staging),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(iw * 8),
                rows_per_image: Some(ih),
            },
            wgpu::Extent3d {
                width: iw,
                height: ih,
                depth_or_array_layers: 1,
            },
        );
    }

    fn encode_gbuffer_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        g_albedo_view: &wgpu::TextureView,
        g_normal_view: &wgpu::TextureView,
        g_motion_view: &wgpu::TextureView,
        g_depth_view: &wgpu::TextureView,
    ) {
        let cam_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("G-Buffer Camera BindGroup"),
            layout: &self.pipelines.gbuffer_render_pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: self.camera_buffer.as_entire_binding(),
            }],
        });

        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Pass 1: G-Buffer PBR"),
            color_attachments: &[
                Some(wgpu::RenderPassColorAttachment {
                    view: g_albedo_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                }),
                Some(wgpu::RenderPassColorAttachment {
                    view: g_normal_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                }),
                Some(wgpu::RenderPassColorAttachment {
                    view: g_motion_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                }),
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: g_depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        rpass.set_pipeline(&self.pipelines.gbuffer_render_pipeline);
        rpass.set_bind_group(0, &cam_bg, &[]);
        rpass.set_vertex_buffer(0, self.scene_res.vertex_buffer.slice(..));

        for batch in &self.scene_res.draw_batches {
            if let Some(mat_bg) = self
                .scene_res
                .material_uniform_bind_groups
                .get(batch.material_idx as usize)
            {
                rpass.set_bind_group(1, mat_bg, &[]);
                rpass.draw(batch.first_vertex..(batch.first_vertex + batch.vertex_count), 0..1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::showcase::build_showcase_scene;

    #[test]
    fn test_all_wgsl_shaders_and_pipelines_validate() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .expect("Adaptador GPU/Vulkan/DX12 disponivel no host para validar shaders");

        let (device, _queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("Shader Validation Device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .expect("Device deve inicializar para validar pipelines");

        let pipelines = HybridRenderPipelines::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        let targets = RenderTargets::new(&device, 64, 64, 128, 128);
        let scene = build_showcase_scene();
        let mat_bgl = pipelines.gbuffer_render_pipeline.get_bind_group_layout(1);
        let scene_res = GpuSceneResources::from_scene(&device, &mat_bgl, &scene);

        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Test Camera Buffer"),
            size: std::mem::size_of::<CameraUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let post_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Test Post Buffer"),
            size: std::mem::size_of::<PostUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let g_albedo_view = targets.g_albedo_metallic.create_view(&Default::default());
        let g_normal_view = targets.g_normal_roughness.create_view(&Default::default());
        let g_motion_view = targets.g_motion_reactive.create_view(&Default::default());
        let g_depth_view = targets.g_depth.create_view(&Default::default());
        let rt_color_view = targets.rt_color_low.create_view(&Default::default());
        let (hist_in, hist_out) = targets.history_read_write();
        let hist_in_view = hist_in.create_view(&Default::default());
        let hist_out_view = hist_out.create_view(&Default::default());

        // Pass 1 BindGroup
        let _cam_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Test GBuffer Cam BG"),
            layout: &pipelines.gbuffer_render_pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        // Pass 2 BindGroup
        let _rt_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Test RT BG"),
            layout: &pipelines.rt_compute_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: camera_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: scene_res.bvh_nodes_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: scene_res.triangles_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: scene_res.materials_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&g_albedo_view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&g_normal_view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&g_depth_view) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&rt_color_view) },
            ],
        });

        // Pass 3 BindGroup
        let _tsr_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Test TSR BG"),
            layout: &pipelines.temporal_compute_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&rt_color_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&g_motion_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&hist_in_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&pipelines.linear_sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&hist_out_view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&g_depth_view) },
                wgpu::BindGroupEntry { binding: 6, resource: camera_buffer.as_entire_binding() },
            ],
        });

        // Pass 4 BindGroup
        let _rcas_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Test RCAS BG"),
            layout: &pipelines.rcas_render_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&hist_out_view) },
                wgpu::BindGroupEntry { binding: 1, resource: post_buffer.as_entire_binding() },
            ],
        });
    }
}
