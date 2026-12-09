# ADR-0002: Conexao dos 4 Passes GPU, AHardwareBuffer Zero-Copy e Limites Vulkan no Moto G86

- **Data:** 2026-12-08
- **Status:** Aceito
- **Autor:** Lucas Thomaz

## Contexto
A versao inicial do `core-engine` possuía os modulos isolados (`VulkanHybridContext`, `HybridRenderPipelines`, `RenderTargets`, `CpuPathTracer`, `SahBvh`, `OrbitCamera` e `load_glb_from_raw_fd`), mas `lib.rs` apenas retornava telemetria basica e os shaders `gbuffer_pbr.wgsl`, `rt_bvh_compute.wgsl`, `temporal_reproject.wgsl` e `rcas_tonemap.wgsl` ainda nao eram despachados por frame. Adicionalmente, o crate `ndk 0.9` exigia ajuste de features (`nativewindow`, `api-level-29`) e isolamento de plataforma (`target_os = "android"`), e `VulkanHybridContext` solicitava `wgpu::Limits::downlevel_webgl2_defaults()`, que bloqueia compute shaders e storage buffers.

## Decisao
1. **Limites e Formato de Superficie (`vulkan_context.rs`):**
   - Substituido `downlevel_webgl2_defaults()` por `wgpu::Limits::default().using_resolution(adapter.limits())`, habilitando compute pipelines (`rt_bvh_compute.wgsl`, `temporal_reproject.wgsl`) e storage buffers (`GpuBvhNode`, `GpuTriangle`, `GpuMaterial`).
   - Preferencia de formato de swapchain linear (`!f.is_srgb()`) para evitar double-gamma com a conversao `pow(mapped, 1.0 / 2.2)` ja executada no `rcas_tonemap.wgsl`.
   - Exposicao controlada de `with_raw_instance_and_device` para interoperabilidade `ash`.
2. **Ciclo de Vida `ANativeWindow` e Conexao em `lib.rs`:**
   - Encapsulamento de `ndk::native_window::NativeWindow` em `SendNativeWindow` dentro de `EngineRuntimeState`, garantindo ordem estrita de destruicao (`state.gpu = None` antes de `state.native_window = None`) para evitar `use-after-free` na `wgpu::Surface`.
   - `EngineRuntimeState` passa a manter `SceneData` (iniciado com `build_cornell_box_scene()`), `OrbitCamera`, `CpuPathTracer` e `HybridGpuRenderer`.
3. **Execucao Real dos 4 Passes (`pipeline.rs`):**
   - `GpuSceneResources` agrupa triangulos por `material_idx` em batches contiguos para o Pass 1 (`gbuffer_render_pipeline`), mantendo tambem os storage buffers da BVH SAH para o Pass 2 (`rt_compute_pipeline`).
   - Modo `0` (`RT GPU`): executa Pass 1 (G-Buffer) -> Pass 2 (RT BVH) -> Pass 3 (TAAU Temporal Reproject com ping-pong `history_a`/`history_b`) -> Pass 4 (RCAS + ACES ToneMap).
   - Modo `1` (`CPU NEON`): executa `CpuPathTracer::render_progressive_pass` e envia o framebuffer RGBA32F convertido para RGBA16F diretamente para o Pass 4.
   - Modo `2` (`Raster`): executa Pass 1 -> Pass 4.
4. **Ponte `AHardwareBuffer` Zero-Copy (`hal_bridge/ahb_zerocopy.rs`):**
   - Alocacao de `AHardwareBuffer` (`AHARDWAREBUFFER_FORMAT_R16G16B16A16_FLOAT`) com respeito ao `stride` real retornado por `AHardwareBuffer_describe` e conversao IEEE-754 `f32 -> f16`.
   - Importacao Vulkan via `VK_ANDROID_external_memory_android_hardware_buffer` (`ash`) e `wgpu::Device::create_texture_from_hal::<wgpu::hal::api::Vulkan>`, com fallback automatico para `queue.write_texture` caso a extensao nao esteja habilitada no device `wgpu`.

## Consequencias
- `cargo test -p thz-rayviewer` executa integralmente no host Windows (9 testes unitarios cobrindo BVH 64B, Halton, `CpuPathTracer`, conversao `f32->f16` com stride e `EngineRuntimeState`).
- `cargo ndk -t arm64-v8a -P 29` compila `libthz_rayviewer.so` com `max-page-size=16384` e `gradlew assembleDebug` empacota o APK com a biblioteca nativa em `jniLibs/arm64-v8a`.
