pub mod hal_bridge;
pub mod renderer;
pub mod scene;

use std::time::Instant;
use jni::objects::{JByteArray, JClass, JObject};
use jni::sys::{jboolean, jfloat, jfloatArray, jint};
use jni::JNIEnv;
use once_cell::sync::Lazy;
use parking_lot::Mutex;

use renderer::cpu_pathtracer::CpuPathTracer;
use renderer::pipeline::HybridGpuRenderer;
use scene::camera::OrbitCamera;
use scene::SceneData;

#[cfg(target_os = "android")]
#[allow(dead_code)]
struct SendNativeWindow(ndk::native_window::NativeWindow);

#[cfg(target_os = "android")]
unsafe impl Send for SendNativeWindow {}

#[derive(Debug, Clone)]
pub struct DrsController {
    pub ema_frame_ms: f32,
    pub current_scale: f32,
    pub cooldown_frames: u32,
}

impl Default for DrsController {
    fn default() -> Self {
        Self {
            ema_frame_ms: 16.67,
            current_scale: 0.55,
            cooldown_frames: 20,
        }
    }
}

impl DrsController {
    pub fn update(&mut self, frame_ms: f32) -> Option<f32> {
        self.ema_frame_ms = self.ema_frame_ms * 0.88 + frame_ms.clamp(1.0, 120.0) * 0.12;
        if self.cooldown_frames > 0 {
            self.cooldown_frames -= 1;
            return None;
        }
        let next = if self.ema_frame_ms > 18.5 {
            (self.current_scale - 0.05).max(0.35)
        } else if self.ema_frame_ms < 13.5 {
            (self.current_scale + 0.05).min(1.00)
        } else {
            self.current_scale
        };
        if (next - self.current_scale).abs() > 0.001 {
            self.current_scale = next;
            self.cooldown_frames = 20;
            Some(self.current_scale)
        } else {
            None
        }
    }
}

pub struct EngineRuntimeState {
    pub initialized: bool,
    pub surface_width: u32,
    pub surface_height: u32,
    pub scale_preset: i32,
    pub render_mode: i32,
    pub rcas_sharpness: f32,
    pub exposure: f32,
    pub camera: OrbitCamera,
    pub frame_count: u64,
    pub accumulated_spp: u32,
    pub last_frame_instant: Instant,
    pub scene: SceneData,
    pub cpu_pt: CpuPathTracer,
    pub gpu: Option<HybridGpuRenderer>,
    pub drs: DrsController,
    pub scene_dirty: bool,
    pub targets_dirty: bool,
    #[cfg(target_os = "android")]
    native_window: Option<SendNativeWindow>,
}

impl Default for EngineRuntimeState {
    fn default() -> Self {
        let (iw, ih) = internal_dimensions(1220, 2712, 1);
        Self {
            initialized: false,
            surface_width: 1220,
            surface_height: 2712,
            scale_preset: 1,
            render_mode: 3,
            rcas_sharpness: 0.65,
            exposure: 0.0,
            camera: OrbitCamera::default(),
            frame_count: 0,
            accumulated_spp: 1,
            last_frame_instant: Instant::now(),
            scene: scene::showcase::build_showcase_scene(),
            cpu_pt: CpuPathTracer::new(iw, ih).expect("ThreadPool rayon deve inicializar"),
            gpu: None,
            drs: DrsController::default(),
            scene_dirty: false,
            targets_dirty: false,
            #[cfg(target_os = "android")]
            native_window: None,
        }
    }
}

static ENGINE_STATE: Lazy<Mutex<EngineRuntimeState>> =
    Lazy::new(|| Mutex::new(EngineRuntimeState::default()));

fn scale_factor(preset: i32, drs_scale: f32) -> f32 {
    match preset {
        0 => 1.0 / 3.0,
        1 => 0.50,
        2 => 2.0 / 3.0,
        3 | 4 => 1.0,
        5 => drs_scale.clamp(0.35, 1.0),
        _ => 1.0,
    }
}

fn internal_dimensions(w: u32, h: u32, preset: i32) -> (u32, u32) {
    let factor = scale_factor(preset, 0.55);
    (
        ((w as f32) * factor).round().max(1.0) as u32,
        ((h as f32) * factor).round().max(1.0) as u32,
    )
}

fn resolve_dimensions(w: u32, h: u32, preset: i32, drs_scale: f32) -> ((u32, u32), (u32, u32)) {
    let in_factor = scale_factor(preset, drs_scale);
    let hist_factor = if preset == 4 { 1.25 } else { 1.0 };
    let iw = ((w as f32) * in_factor).round().max(1.0) as u32;
    let ih = ((h as f32) * in_factor).round().max(1.0) as u32;
    let hw = ((w as f32) * hist_factor).round().max(1.0) as u32;
    let hh = ((h as f32) * hist_factor).round().max(1.0) as u32;
    ((iw, ih), (hw, hh))
}


// Fronteira JNI: panic em Rust nao pode atravessar para a JVM nem derrubar o
// processo. Com panic=abort isso era impossivel de conter; o perfil release
// volta a unwind e cada entrada JNI roda dentro deste guard, retornando o
// valor padrao do tipo (0/false/null) e registrando o panic no log.
fn jni_guard<T: Default>(name: &str, f: impl FnOnce() -> T) -> T {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => v,
        Err(_) => {
            log::error!("panic contido na fronteira JNI em {name}; retornando valor padrao");
            T::default()
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeInit(
    _env: JNIEnv,
    _class: JClass,
    _asset_manager: JObject,
) {
    jni_guard("nativeInit", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeInit_impl(_env, _class, _asset_manager))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeInit_impl(
    _env: JNIEnv,
    _class: JClass,
    _asset_manager: JObject,
) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("THZRayViewer"),
    );
    let mut state = ENGINE_STATE.lock();
    state.initialized = true;
    state.last_frame_instant = Instant::now();
    log::info!("THZ-RayViewer JNI nativeInit concluido");
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnSurfaceCreated(
    env: JNIEnv,
    _class: JClass,
    surface: JObject,
    width: jint,
    height: jint,
) {
    jni_guard("nativeOnSurfaceCreated", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnSurfaceCreated_impl(env, _class, surface, width, height))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnSurfaceCreated_impl(
    env: JNIEnv,
    _class: JClass,
    surface: JObject,
    width: jint,
    height: jint,
) {
    let mut state = ENGINE_STATE.lock();
    // Dropa wgpu::Surface antes de liberar o ANativeWindow anterior.
    state.gpu = None;
    #[cfg(target_os = "android")]
    {
        state.native_window = None;
    }

    let w = width.max(1) as u32;
    let h = height.max(1) as u32;
    state.surface_width = w;
    state.surface_height = h;
    state.accumulated_spp = 1;
    state.cpu_pt.reset_accumulation();

    #[cfg(target_os = "android")]
    if !surface.is_null() {
        if let Some(native_win) = unsafe {
            ndk::native_window::NativeWindow::from_surface(
                env.get_raw().cast(),
                surface.as_raw(),
            )
        } {
            let ptr: *mut std::ffi::c_void = native_win.ptr().as_ptr().cast();
            let ((iw, ih), (hw, hh)) = resolve_dimensions(w, h, state.scale_preset, state.drs.current_scale);
            log::info!("ANativeWindow adquirido ({w}x{h}, interno {iw}x{ih}, hist {hw}x{hh})");

            match pollster::block_on(unsafe {
                hal_bridge::vulkan_context::VulkanHybridContext::new_from_native_window(ptr, w, h)
            }) {
                Ok(ctx) => {
                    log::info!(
                        "VulkanHybridContext pronto: {} (FP16={})",
                        ctx.info.gpu_name,
                        ctx.info.supports_f16
                    );
                    let renderer = HybridGpuRenderer::new(ctx, &state.scene, iw, ih, hw, hh);
                    state.gpu = Some(renderer);
                    state.native_window = Some(SendNativeWindow(native_win));
                    state.scene_dirty = false;
                    state.targets_dirty = false;
                }
                Err(e) => {
                    log::error!("Falha ao criar VulkanHybridContext: {e}");
                }
            }
        }
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (&env, &surface);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnSurfaceChanged(
    _env: JNIEnv,
    _class: JClass,
    width: jint,
    height: jint,
) {
    jni_guard("nativeOnSurfaceChanged", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnSurfaceChanged_impl(_env, _class, width, height))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnSurfaceChanged_impl(
    _env: JNIEnv,
    _class: JClass,
    width: jint,
    height: jint,
) {
    let mut state = ENGINE_STATE.lock();
    let w = width.max(1) as u32;
    let h = height.max(1) as u32;
    state.surface_width = w;
    state.surface_height = h;
    state.accumulated_spp = 1;
    state.cpu_pt.reset_accumulation();
    state.targets_dirty = true;

    if let Some(ref mut gpu) = state.gpu {
        gpu.resize_surface(w, h);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnSurfaceDestroyed(
    _env: JNIEnv,
    _class: JClass,
) {
    jni_guard("nativeOnSurfaceDestroyed", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnSurfaceDestroyed_impl(_env, _class))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnSurfaceDestroyed_impl(
    _env: JNIEnv,
    _class: JClass,
) {
    let mut state = ENGINE_STATE.lock();
    state.gpu = None;
    #[cfg(target_os = "android")]
    {
        state.native_window = None;
    }
    state.surface_width = 0;
    state.surface_height = 0;
    log::info!("Surface destruida com seguranca");
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeRenderFrame(
    env: JNIEnv,
    _class: JClass,
) -> jfloatArray {
    jni_guard("nativeRenderFrame", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeRenderFrame_impl(env, _class))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeRenderFrame_impl(
    env: JNIEnv,
    _class: JClass,
) -> jfloatArray {
    let (fps, frame_ms, iw, ih, bvh_nodes, spp, f16_enabled) = {
        let mut state = ENGINE_STATE.lock();
        let now = Instant::now();
        let dt = now.duration_since(state.last_frame_instant).as_secs_f32().max(1e-4);
        state.last_frame_instant = now;
        state.frame_count += 1;
        state.accumulated_spp = state.accumulated_spp.saturating_add(1);

        let w = state.surface_width.max(1);
        let h = state.surface_height.max(1);
        let frame_ms = dt * 1000.0;
        let fps = 1.0 / dt;

        if state.scale_preset == 5 && state.render_mode != 1 && state.drs.update(frame_ms).is_some() {
            state.targets_dirty = true;
        }

        let ((iw, ih), (hw, hh)) = resolve_dimensions(w, h, state.scale_preset, state.drs.current_scale);

        if state.scene_dirty {
            let st = &mut *state;
            if let Some(ref mut gpu) = st.gpu {
                gpu.upload_scene(&st.scene);
            }
            st.scene_dirty = false;
        }

        if state.targets_dirty {
            state.cpu_pt.resize(iw, ih);
            if let Some(ref mut gpu) = state.gpu {
                gpu.rebuild_targets(iw, ih, hw, hh);
            }
            state.targets_dirty = false;
        }

        let drs_scale = state.drs.current_scale;
        let EngineRuntimeState {
            render_mode,
            scale_preset,
            rcas_sharpness,
            exposure,
            frame_count,
            ref mut camera,
            ref scene,
            ref mut cpu_pt,
            ref mut gpu,
            ..
        } = *state;

        if let Some(ref mut gpu_renderer) = gpu {
            if let Err(e) = gpu_renderer.render_frame(
                render_mode,
                scene,
                camera,
                cpu_pt,
                rcas_sharpness,
                exposure,
                frame_count,
                scale_factor(scale_preset, drs_scale),
            ) {
                log::error!("Erro em render_frame: {e}");
            }
        }

        let reported_spp = if state.render_mode == 1 {
            state.cpu_pt.sample_count().max(1)
        } else {
            state.accumulated_spp
        };
        let f16_flag = if state
            .gpu
            .as_ref()
            .is_some_and(|g| g.ctx.info.supports_f16)
        {
            1.0
        } else {
            0.0
        };

        (
            fps,
            frame_ms,
            iw as f32,
            ih as f32,
            state.scene.bvh.nodes.len() as f32,
            reported_spp as f32,
            f16_flag,
        )
    };

    let telemetry: [jfloat; 7] = [fps, frame_ms, iw, ih, bvh_nodes, spp, f16_enabled];
    match env.new_float_array(7) {
        Ok(arr) => {
            let _ = env.set_float_array_region(&arr, 0, &telemetry);
            arr.into_raw()
        }
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnTouchOrbit(
    _env: JNIEnv,
    _class: JClass,
    dx: jfloat,
    dy: jfloat,
) {
    jni_guard("nativeOnTouchOrbit", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnTouchOrbit_impl(_env, _class, dx, dy))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnTouchOrbit_impl(
    _env: JNIEnv,
    _class: JClass,
    dx: jfloat,
    dy: jfloat,
) {
    let mut state = ENGINE_STATE.lock();
    state.camera.yaw -= dx * 0.005;
    state.camera.pitch = (state.camera.pitch + dy * 0.005).clamp(-1.45, 1.45);
    state.accumulated_spp = 1;
    state.cpu_pt.reset_accumulation();
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnTouchZoom(
    _env: JNIEnv,
    _class: JClass,
    scale_factor_arg: jfloat,
) {
    jni_guard("nativeOnTouchZoom", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnTouchZoom_impl(_env, _class, scale_factor_arg))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnTouchZoom_impl(
    _env: JNIEnv,
    _class: JClass,
    scale_factor_arg: jfloat,
) {
    if scale_factor_arg > 0.0 {
        let mut state = ENGINE_STATE.lock();
        state.camera.distance = (state.camera.distance / scale_factor_arg).clamp(1.2, 20.0);
        state.accumulated_spp = 1;
        state.cpu_pt.reset_accumulation();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnTouchPan(
    _env: JNIEnv,
    _class: JClass,
    dx: jfloat,
    dy: jfloat,
) {
    jni_guard("nativeOnTouchPan", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnTouchPan_impl(_env, _class, dx, dy))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeOnTouchPan_impl(
    _env: JNIEnv,
    _class: JClass,
    dx: jfloat,
    dy: jfloat,
) {
    let mut state = ENGINE_STATE.lock();
    state.camera.target.x -= dx * 0.002;
    state.camera.target.y += dy * 0.002;
    state.accumulated_spp = 1;
    state.cpu_pt.reset_accumulation();
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeSetRenderConfig(
    _env: JNIEnv,
    _class: JClass,
    render_mode: jint,
    scale_preset: jint,
    rcas_sharpness: jfloat,
    exposure: jfloat,
) {
    jni_guard("nativeSetRenderConfig", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeSetRenderConfig_impl(_env, _class, render_mode, scale_preset, rcas_sharpness, exposure))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeSetRenderConfig_impl(
    _env: JNIEnv,
    _class: JClass,
    render_mode: jint,
    scale_preset: jint,
    rcas_sharpness: jfloat,
    exposure: jfloat,
) {
    let mut state = ENGINE_STATE.lock();
    let clamped_preset = scale_preset.clamp(0, 5);
    let mode_changed = state.render_mode != render_mode;
    let preset_changed = state.scale_preset != clamped_preset;

    state.render_mode = render_mode;
    state.scale_preset = clamped_preset;
    state.rcas_sharpness = rcas_sharpness.clamp(0.0, 1.0);
    state.exposure = exposure.clamp(-4.0, 4.0);

    if preset_changed {
        state.targets_dirty = true;
    }
    if mode_changed || preset_changed {
        state.accumulated_spp = 1;
        state.cpu_pt.reset_accumulation();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadGlbFromFd(
    _env: JNIEnv,
    _class: JClass,
    fd: jint,
) -> jboolean {
    jni_guard("nativeLoadGlbFromFd", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadGlbFromFd_impl(_env, _class, fd))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadGlbFromFd_impl(
    _env: JNIEnv,
    _class: JClass,
    fd: jint,
) -> jboolean {
    if fd < 0 {
        return 0;
    }
    match scene::gltf_loader::load_glb_from_raw_fd(fd) {
        Ok(new_scene) => {
            let mut state = ENGINE_STATE.lock();
            log::info!(
                "GLB carregado via fd={}: {} triangulos, {} nos BVH",
                fd,
                new_scene.bvh.triangles.len(),
                new_scene.bvh.nodes.len()
            );
            state.scene = new_scene;
            state.scene_dirty = true;
            state.accumulated_spp = 1;
            state.cpu_pt.reset_accumulation();
            1
        }
        Err(e) => {
            log::error!("Falha ao carregar GLB via fd={fd}: {e}");
            0
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadGlbFromBytes(
    env: JNIEnv,
    _class: JClass,
    data: JByteArray,
) -> jboolean {
    jni_guard("nativeLoadGlbFromBytes", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadGlbFromBytes_impl(env, _class, data))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadGlbFromBytes_impl(
    env: JNIEnv,
    _class: JClass,
    data: JByteArray,
) -> jboolean {
    let bytes = match env.convert_byte_array(&data) {
        Ok(b) => b,
        Err(e) => {
            log::error!("Falha ao converter JByteArray GLB: {e}");
            return 0;
        }
    };
    match scene::gltf_loader::load_glb_from_bytes(&bytes) {
        Ok(new_scene) => {
            let mut state = ENGINE_STATE.lock();
            log::info!(
                "GLB da galeria carregado: {} triangulos, {} nos BVH, {} materiais",
                new_scene.bvh.triangles.len(),
                new_scene.bvh.nodes.len(),
                new_scene.materials.len()
            );
            state.scene = new_scene;
            state.camera = OrbitCamera::default();
            state.camera.yaw = 0.45;
            state.camera.pitch = 0.22;
            state.camera.distance = 3.6;
            state.camera.target = glam::Vec3::ZERO;
            state.scene_dirty = true;
            state.accumulated_spp = 1;
            state.cpu_pt.reset_accumulation();
            1
        }
        Err(e) => {
            log::error!("Falha ao importar GLB da galeria: {e}");
            0
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadCornellBox(
    _env: JNIEnv,
    _class: JClass,
) {
    jni_guard("nativeLoadCornellBox", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadCornellBox_impl(_env, _class))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadCornellBox_impl(
    _env: JNIEnv,
    _class: JClass,
) {
    let mut state = ENGINE_STATE.lock();
    state.scene = scene::cornell_box::build_cornell_box_scene();
    state.camera = OrbitCamera::default();
    state.camera.yaw = 0.0;
    state.camera.pitch = 0.12;
    state.camera.distance = 3.6;
    state.camera.target = glam::Vec3::ZERO;
    state.scene_dirty = true;
    state.accumulated_spp = 1;
    state.cpu_pt.reset_accumulation();
}

#[no_mangle]
pub extern "system" fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadShowcase(
    _env: JNIEnv,
    _class: JClass,
) {
    jni_guard("nativeLoadShowcase", || Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadShowcase_impl(_env, _class))
}

fn Java_com_thz_rayviewer_nativebridge_NativeEngine_nativeLoadShowcase_impl(
    _env: JNIEnv,
    _class: JClass,
) {
    let mut state = ENGINE_STATE.lock();
    state.scene = scene::showcase::build_showcase_scene();
    state.camera = OrbitCamera::default();
    state.scene_dirty = true;
    state.accumulated_spp = 1;
    state.cpu_pt.reset_accumulation();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_internal_dimensions_moto_g86() {
        assert_eq!(internal_dimensions(1220, 2712, 1), (610, 1356));
        assert_eq!(internal_dimensions(1220, 2712, 3), (1220, 2712));
        assert_eq!(
            resolve_dimensions(1220, 2712, 4, 0.55),
            ((1220, 2712), (1525, 3390))
        );
        assert_eq!(
            resolve_dimensions(1220, 2712, 5, 0.50),
            ((610, 1356), (1220, 2712))
        );
    }

    #[test]
    fn test_drs_controller_hysteresis_and_bounds() {
        let mut drs = DrsController::default();
        drs.cooldown_frames = 0;
        // Deadband ~16.6ms: nao muda
        assert!(drs.update(16.6).is_none());

        // Carga alta (> 18.5ms): reduz escala em 0.05
        drs.ema_frame_ms = 24.0;
        drs.cooldown_frames = 0;
        let down = drs.update(24.0);
        assert_eq!(down, Some(0.50));

        // Carga baixa (< 13.5ms): aumenta escala em 0.05
        drs.ema_frame_ms = 9.0;
        drs.cooldown_frames = 0;
        let up = drs.update(9.0);
        assert_eq!(up, Some(0.55));
    }

    #[test]
    fn test_default_state_uses_showcase_scene() {
        let state = EngineRuntimeState::default();
        assert!(state.scene.bvh.nodes.len() > 50);
        assert!(state.scene.bvh.triangles.len() > 500);
        assert_eq!(state.scene.materials.len(), 15);
        assert_eq!(state.render_mode, 3);
    }

    #[test]
    fn test_all_10_gallery_glb_models_load_and_build_bvh() {
        let models_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../android-app/app/src/main/assets/models");
        let expected = [
            "CarConcept.glb",
            "ToyCar.glb",
            "CesiumMilkTruck.glb",
            "DamagedHelmet.glb",
            "ChronographWatch.glb",
            "DragonAttenuation.glb",
            "Lantern.glb",
            "GlamVelvetSofa.glb",
            "SheenChair.glb",
            "SunglassesKhronos.glb",
        ];
        for name in expected {
            let path = models_dir.join(name);
            let bytes = std::fs::read(&path)
                .unwrap_or_else(|e| panic!("Falha ao ler {}: {e}", path.display()));
            let sc = scene::gltf_loader::load_glb_from_bytes(&bytes)
                .unwrap_or_else(|e| panic!("Falha ao parsear {name}: {e}"));
            assert!(sc.bvh.triangles.len() > 10, "{name} sem triangulos");
            assert!(!sc.bvh.nodes.is_empty(), "{name} sem BVH");
            assert!(!sc.materials.is_empty(), "{name} sem materiais");
        }
    }
}

#[cfg(test)]
mod jni_guard_tests {
    use super::jni_guard;

    #[test]
    fn guard_returns_value_on_success() {
        assert_eq!(jni_guard("ok", || 42), 42);
    }

    #[test]
    fn guard_contains_panic_and_returns_default() {
        let v: i32 = jni_guard("boom", || panic!("falha simulada"));
        assert_eq!(v, 0);
    }
}
