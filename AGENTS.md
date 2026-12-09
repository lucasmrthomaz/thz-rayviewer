# AGENTS.md — THZ-RayViewer
- Alvo: Motorola Moto G86 (Dimensity 7300, 4x Cortex-A78 @ 2.5 GHz + 4x Cortex-A55 @ 2.0 GHz, Mali-G615 MC2 Valhall TBDR sem RT Cores hardware, tela 1220x2712).
- Stack: Android Jetpack Compose (Kotlin/JVM, AndroidExternalSurface, JNI) + Rust (cdylib libthz_rayviewer.so) com wgpu 24.0 + ash 0.38 via wgpu-hal. Proibido Tauri, WebView, Kotlin/Native, SDKs fechados ou APIs pagas/nuvem.
- Build: target aarch64-linux-android, -C target-cpu=cortex-a78, -C target-feature=+neon,+dotprod,+fp16, -C link-arg=-Wl,-z,max-page-size=16384.
- Modulos ja incluidos neste pacote (versao consolidada):
  - core-engine/src/hal_bridge/vulkan_context.rs (wgpu + ash, async + pollster)
  - core-engine/src/scene/bvh.rs (SAH BVH 64B + testes), camera.rs (Halton 2,3 + motion matrices), cornell_box.rs, gltf_loader.rs
  - core-engine/src/renderer/pipeline.rs (4-pass RenderTargets + HybridRenderPipelines), cpu_pathtracer.rs (rayon 4x A78 + ARM NEON) e os 4 shaders WGSL
  - core-engine/src/lib.rs (JNI corrigido para ndk 0.9)
  - android-app/ completo (Gradle Kotlin DSL + cargo-ndk + NativeEngine.kt + MainActivity.kt + ViewerScreen.kt + ControlsOverlay.kt)
- Proxima entrega no Antigravity:
  1. Conectar VulkanHybridContext + HybridRenderPipelines + RenderTargets + SceneData + CpuPathTracer dentro de lib.rs (execucao real dos 4 passes por frame).
  2. Implementar hal_bridge/ahb_zerocopy.rs (AHardwareBuffer RGBA16Float + ash zero-copy).
  3. Gerar Gradle Wrapper (`gradle wrapper --gradle-version 8.10.2`) e validar `./gradlew assembleDebug`.
