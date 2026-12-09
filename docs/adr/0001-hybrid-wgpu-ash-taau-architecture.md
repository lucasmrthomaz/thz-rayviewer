# ADR-0001: Arquitetura Hibrida wgpu + ash e Temporal Upscaling (TAAU + RCAS) no Moto G86

- **Data:** 2026-12-08
- **Status:** Aceito
- **Autor:** Lucas Thomaz

## Contexto
O alvo e o Motorola Moto G86 (MediaTek Dimensity 7300, 4x Cortex-A78 @ 2.5 GHz + 4x Cortex-A55 @ 2.0 GHz, GPU ARM Mali-G615 MC2 Valhall Gen 4 TBDR, tela 1220x2712). A Mali-G615 MC2 nao possui Ray Tracing Units dedicadas em hardware e possui largura de banda limitada para ray-tracing 1:1 em 1.5K continuo.

## Decisao
1. Usar **Android Jetpack Compose** (Kotlin/JVM) com `AndroidExternalSurface` e ponte JNI para **Rust (`cdylib`)**, sem Tauri, WebView ou Kotlin/Native.
2. Combinar **`wgpu` (24.0)** (surface/swapchain, pipelines PBR, compute shaders WGSL) com **`ash` (0.38)** via `wgpu-hal` (`as_hal`, `AHardwareBuffer` zero-copy, barreiras explicitas e `SHADER_F16`).
3. Renderizar ray-tracing/G-buffer em escala reduzida (padrao `0.50x` = `610x1356`) com jitter de Halton(2, 3) e reconstruir para `1220x2712` via reprojecao temporal com clamping em `YCoCg`, `Reactive Mask` e nitidez `RCAS` + `ACES`.
4. Disponibilizar um **CPU Progressive Path Tracer** em Rust (`rayon` fixado nos 4 nucleos Cortex-A78 + intrinsecos ARM NEON para intersecao raio-AABB).
