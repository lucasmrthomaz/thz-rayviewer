# ADR-0005: TSR Mobile (UE5 TSR / ARM ASR), DRS 60 FPS e Super-Sampling 1.25x

- **Data:** 2026-12-08
- **Status:** Aceito
- **Autor:** Lucas Thomaz

## Contexto
Motores modernos de mobile como o Unreal Engine 5 (Fortnite Mobile) utilizam reconstrução temporal sub-pixel (**UE5 TSR** / **ARM ASR**) em conjunto com **DRS (Dynamic Resolution Scaling)** para manter 60 FPS estáveis e nitidez próxima ou superior à resolução nativa, mesmo sem Tensor Cores dedicados.

## Decisão
1. **TSR Mobile no Pass 3 (`temporal_reproject.wgsl`):**
   - **Dilatação de Motion Vectors por Profundidade (cruz 5-tap em `g_depth`):** seleciona a velocidade do pixel mais próximo da câmera, eliminando *ghosting* em bordas de objetos em movimento.
   - **Peso Sub-pixel pelo Jitter Halton (`cam.jitter_and_frame.xy`):** modula o peso da amostra atual pela distância sub-pixel até o centro do pixel de saída (`w_jitter = exp(-2.2 * dot(d_sub, d_sub))`).
   - **Detecção de Desoclusão + Retificação Suave:** combina `depth_spread` e magnitude de velocidade para estreitar o *gamma* do YCoCg Variance Clipping (`1.35 -> 0.85`) e acelerar a rejeição de histórico obsoleto.
   - **Catmull-Rom 5-Tap + Reactive Mask:** preservados para nitidez sub-pixel em todos os modos GPU (`RT GPU`, `FSR RT` e `Raster`).
2. **Histórico Super-Sampled `1.25x SS` (`scale_preset == 4`):**
   - Renderiza o G-Buffer/RT em `1.0x` (`1220x2712`) e acumula o histórico TSR em `1.25x` (`1525x3390`), com `rcas_tonemap.wgsl` realizando o downscale final nítido para o swapchain.
3. **Controlador `DRS 60` (`scale_preset == 5`, `DrsController`):**
   - Média móvel exponencial (`EMA`, `alpha = 0.12`) do tempo de quadro com histerese (`[13.5 ms, 18.5 ms]`), passo `0.05`, faixa `[0.35, 1.00]` e *cooldown* de 20 quadros para evitar realocações frequentes de `RenderTargets`.
