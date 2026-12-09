# ADR-0004: Modo FSR RT (Checkerboard 50% RT + Reconstrucao Bilateral Shared Memory + Catmull-Rom TAAU)

- **Data:** 2026-12-08
- **Status:** Aceito
- **Autor:** Lucas Thomaz

## Contexto
Para atingir um modo equilibrado próximo ao DLSS/FSR em GPUs móveis TBDR (ARM Mali-G615 MC2) sem RT Cores dedicados, o custo de traçar raios BVH por pixel em 100% da resolução interna pode limitar a taxa de quadros, enquanto a filtragem bilinear simples no TAAU suaviza detalhes finos em escalas `0.33x`–`0.67x`.

## Decisão
1. **Modo `3` (`FSR RT`):**
   - `camera_pos.w = 2.0` ativa o modo Checkerboard alternado temporalmente (`(x + y + frame) & 1 == 0`) em `rt_bvh_compute.wgsl`, reduzindo em 50% o número de raios BVH (sombra, reflexão e refração) por quadro.
   - Os 50% de pixels restantes reconstroem visibilidade e reflexão/refração diretamente em `var<workgroup>` (*on-chip shared memory* da Mali-G615, sem tráfego extra de DRAM) usando pesos bilaterais baseados em diferença de profundidade (`exp(-|Δz| * 45.0)`) e alinhamento de normal (`max(dot(n, n_nb), 0)^8`).
   - Todas as chamadas a `workgroupBarrier()` permanecem em fluxo de controle estritamente uniforme para compatibilidade com WGSL/`naga`.
2. **Amostragem Bicúbica Catmull-Rom 5-Tap (`temporal_reproject.wgsl`):**
   - Substituída a amostragem bilinear do buffer histórico `history_in` por `sample_history_catmull_rom` (5 taps bilineares aproximando filtro bicúbico Catmull-Rom com clamping contra *ringing*), preservando nitidez sub-pixel em todos os modos GPU (`RT GPU`, `Raster` e `FSR RT`).
