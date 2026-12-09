# ADR-0004: Modo FSR RT (Checkerboard + Catmull-Rom TSR) e Galeria com 10 Modelos GLB

- **Data:** 2026-12-08
- **Status:** Aceito
- **Autor:** Lucas Thomaz

## Contexto
Para aproximar a experiência de PC (DLSS/FSR Ray Reconstruction) em GPUs mobile TBDR sem RT cores dedicados (ARM Mali-G615 MC2), era necessário:
1. Um modo de renderização equilibrado (`FSR RT`) que reduzisse o custo de ray-tracing mantendo qualidade temporal próxima à resolução nativa.
2. Uma galeria embarcada de modelos `.glb` reais com materiais PBR diversos (clearcoat, metais, vidro/IOR, emissivo HDR, tecidos) e suporte offline no APK.

## Decisão
1. **Modo `FSR RT` (Modo 3):**
   - **Half-Rate Checkerboard RT + Reconstrução Bilateral em Shared Memory (`rt_bvh_compute.wgsl`):** Alterna em xadrez os pixels que traçam raios na BVH a cada frame, reconstruindo os vizinhos em `workgroup` (`8x8`) com pesos bilaterais por normal e profundidade.
   - **Temporal Super Resolution estilo FSR 2.2 (`temporal_reproject.wgsl`):** Amostragem bicúbica **Catmull-Rom 5-tap** do histórico, detecção de bordas por profundidade (`g_depth`), clamping por variância 3x3 em `YCoCg` e `alpha` adaptativo à velocidade de movimento e `Reactive Mask`.
   - **DRS 60 FPS (`DrsController`):** Controlador com EMA e histerese ajustando a escala interna entre `0.35x` e `1.00x`.
2. **Loader glTF/GLB Aprimorado (`gltf_loader.rs`):**
   - Habilitadas extensões `KHR_materials_transmission`, `KHR_materials_ior`, `KHR_materials_emissive_strength` e `KHR_texture_transform` no crate `gltf`.
   - Amostragem rápida da cor média linear de `base_color_texture` e adição de piso de estúdio reflexivo abaixo do modelo normalizado para projeção de sombras e reflexos RT/FSR.
3. **Galeria Offline de 10 Modelos `.glb` (`assets/models/` + `ControlsOverlay.kt`):**
   - Embarcados 10 modelos oficiais do `KhronosGroup/glTF-Sample-Assets` (`CarConcept`, `ToyCar`, `CesiumMilkTruck`, `DamagedHelmet`, `ChronographWatch`, `DragonAttenuation`, `Lantern`, `GlamVelvetSofa`, `SheenChair`, `SunglassesKhronos`) com `noCompress += listOf("glb")` e carregamento assíncrono via `nativeLoadGlbFromBytes`.

## Consequencias
- Todos os 10 `.glb` são validados em tempo de build/teste no host (`test_all_10_gallery_glb_models_load_and_build_bvh`), garantindo zero erros de extensão em runtime no Android.
