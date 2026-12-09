# ADR-0003: Cena Showcase Completa e Pipeline PBR Unificado (RT GPU vs Raster vs CPU NEON)

- **Data:** 2026-12-08
- **Status:** Aceito
- **Autor:** Lucas Thomaz

## Contexto
A cena de prova inicial (`cornell_box.rs`) era um cubo fechado sem claraboia, com poucos materiais e sem variação geométrica suficiente para comparar lado a lado os 3 modos (`RT GPU`, `CPU NEON`, `Raster`) e os estágios de pós-processamento (`TAAU`, `RCAS`, `ACES ToneMap`). Além disso, o modo `Raster` apenas enviava `g_albedo_metallic` diretamente ao `RCAS`, sem shading PBR nem emissivos HDR.

## Decisão
1. **Cena Showcase (`scene/showcase.rs`):**
   - Átrio arquitetônico aberto com pérgola de ripas no teto e colunata à direita para projeção de sombras direcionais ray-traced; paredes vermelha e verde-esmeralda para *color bleeding* GI no `CPU NEON`.
   - Piso xadrez 8x8 alternando mármore difuso e ardósia reflexiva, espelho plano emoldurado, plinto escalonado, esfera chrome, esfera de vidro crown (`IOR 1.52`), toroide de ouro escovado (`roughness 0.18`), octaedro cristal/diamante (`IOR 2.42`), trio de calibração de roughness (`0.05`, `0.25`, `0.65`) e três emissores HDR (painel quente `8.0`, barra ciano `10.0`, barra âmbar `7.5`).
2. **Codificação Compacta no G-Buffer (`gbuffer_pbr.wgsl` + `rt_bvh_compute.wgsl`):**
   - Sem adicionar nenhum render target extra (preservando banda na Mali-G615): `normal_roughness.a < 0.0` codifica emissivo HDR com intensidade `-a`, e `normal_roughness.a > 1.5` codifica dielétrico transmissivo com `ior = a - 2.0`.
3. **Modo Raster PBR Unificado (`pipeline.rs` + `camera.rs`):**
   - `camera_pos.w` sinaliza `rt_enabled` (`1.0` no Modo `0`, `0.0` no Modo `2`), permitindo que `Raster` execute G-Buffer → Shading PBR GGX (sem traçar raios na BVH) → TAAU → RCAS/ACES, tornando a comparação visual e de FPS entre `RT GPU` e `Raster` direta e justa.
