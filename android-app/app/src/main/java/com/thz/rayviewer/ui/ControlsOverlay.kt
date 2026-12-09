package com.thz.rayviewer.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.thz.rayviewer.nativebridge.TelemetrySnapshot

private enum class ActivePanel {
    NONE,
    SETTINGS,
    GALLERY
}

data class GalleryModel(
    val fileName: String,
    val displayName: String,
    val materialTag: String
)

val GALLERY_MODELS = listOf(
    GalleryModel("CarConcept.glb", "Car Concept", "Clearcoat • Vidro • Cromo"),
    GalleryModel("ToyCar.glb", "Toy Car", "Pintura • Madeira • Metal"),
    GalleryModel("CesiumMilkTruck.glb", "Milk Truck", "Sólidos • Sombras RT"),
    GalleryModel("DamagedHelmet.glb", "Damaged Helmet", "Metal • Emissivo HDR"),
    GalleryModel("ChronographWatch.glb", "Chronograph", "Aço • Safira • Micro-BVH"),
    GalleryModel("DragonAttenuation.glb", "Dragon Glass", "Transmissão • Refração IOR"),
    GalleryModel("Lantern.glb", "Lantern", "Metal Forjado • Vidro"),
    GalleryModel("GlamVelvetSofa.glb", "Velvet Sofa", "Veludo • Pés Dourados"),
    GalleryModel("SheenChair.glb", "Sheen Chair", "Tecido • Metal Escovado"),
    GalleryModel("SunglassesKhronos.glb", "Sunglasses", "Lentes • Armação Metálica")
)

@Composable
fun ControlsOverlay(
    telemetry: TelemetrySnapshot,
    renderMode: Int,
    scalePreset: Int,
    rcasSharpness: Float,
    exposure: Float,
    loadingModel: String?,
    onConfigChange: (Int, Int, Float, Float) -> Unit,
    onOpenGlb: () -> Unit,
    onLoadCornellBox: () -> Unit,
    onLoadShowcase: () -> Unit,
    onSelectGalleryModel: (GalleryModel) -> Unit
) {
    var activePanel by remember { mutableStateOf(ActivePanel.NONE) }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(12.dp)
    ) {
        Column(
            modifier = Modifier
                .align(Alignment.TopStart)
                .background(Color(0xAA0D1117), RoundedCornerShape(10.dp))
                .padding(horizontal = 12.dp, vertical = 8.dp)
        ) {
            Text(
                text = "THZ-RayViewer | Moto G86 (Mali-G615 MC2)",
                color = Color(0xFF58A6FF),
                fontSize = 12.sp
            )
            Text(
                text = "FPS: ${"%.1f".format(telemetry.fps)} (${"%.2f".format(telemetry.frameTimeMs)} ms) | SPP: ${telemetry.spp}",
                color = Color.White,
                fontSize = 11.sp
            )
            Text(
                text = "Interno: ${telemetry.internalWidth}x${telemetry.internalHeight} -> 1220x2712 | BVH: ${telemetry.bvhNodes} nos | FP16: ${if (telemetry.f16Enabled) "ON" else "OFF"}",
                color = Color(0xFFB1BAC4),
                fontSize = 11.sp
            )
            if (loadingModel != null) {
                Text(
                    text = "Construindo BVH SAH: $loadingModel...",
                    color = Color(0xFFF0B429),
                    fontSize = 11.sp,
                    fontWeight = FontWeight.SemiBold
                )
            }
        }

        // Painel de Configurações (Render Modes, Escala, RCAS, EV)
        AnimatedVisibility(
            visible = activePanel == ActivePanel.SETTINGS,
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = 72.dp),
            enter = fadeIn() + slideInVertically { it / 2 },
            exit = fadeOut() + slideOutVertically { it / 2 }
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(Color(0xCC0D1117), RoundedCornerShape(14.dp))
                    .padding(12.dp)
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    listOf("RT GPU", "CPU NEON", "Raster", "FSR RT").forEachIndexed { idx, label ->
                        FilterChip(
                            selected = renderMode == idx,
                            onClick = { onConfigChange(idx, scalePreset, rcasSharpness, exposure) },
                            label = { Text(label, fontSize = 10.sp, maxLines = 1) }
                        )
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    listOf("0.33x", "0.50x", "0.67x", "1.0x").forEachIndexed { idx, label ->
                        FilterChip(
                            selected = scalePreset == idx,
                            onClick = { onConfigChange(renderMode, idx, rcasSharpness, exposure) },
                            label = { Text(label, fontSize = 11.sp) }
                        )
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    listOf(4 to "1.25x SS", 5 to "DRS 60").forEach { (presetIdx, label) ->
                        FilterChip(
                            selected = scalePreset == presetIdx,
                            onClick = { onConfigChange(renderMode, presetIdx, rcasSharpness, exposure) },
                            label = { Text(label, fontSize = 11.sp) }
                        )
                    }
                }

                Text("Nitidez RCAS: ${"%.2f".format(rcasSharpness)}", color = Color.White, fontSize = 11.sp)
                Slider(
                    value = rcasSharpness,
                    onValueChange = { onConfigChange(renderMode, scalePreset, it, exposure) },
                    valueRange = 0f..1f
                )

                Text("Exposicao EV: ${"%.2f".format(exposure)}", color = Color.White, fontSize = 11.sp)
                Slider(
                    value = exposure,
                    onValueChange = { onConfigChange(renderMode, scalePreset, rcasSharpness, it) },
                    valueRange = -2f..2f
                )
            }
        }

        // Painel Dedicado da Galeria 3D (10 modelos GLB + Cenas Base + Abrir .GLB)
        AnimatedVisibility(
            visible = activePanel == ActivePanel.GALLERY,
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = 72.dp),
            enter = fadeIn() + slideInVertically { it / 2 },
            exit = fadeOut() + slideOutVertically { it / 2 }
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = 360.dp)
                    .background(Color(0xD90D1117), RoundedCornerShape(14.dp))
                    .padding(12.dp)
            ) {
                Text(
                    text = "Galeria 3D (10 modelos PBR)",
                    color = Color(0xFF58A6FF),
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold
                )
                Spacer(modifier = Modifier.height(8.dp))

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Button(
                        onClick = {
                            onLoadShowcase()
                            activePanel = ActivePanel.NONE
                        },
                        modifier = Modifier.weight(1f)
                    ) {
                        Text("Showcase", fontSize = 12.sp)
                    }
                    Button(
                        onClick = {
                            onLoadCornellBox()
                            activePanel = ActivePanel.NONE
                        },
                        modifier = Modifier.weight(1f)
                    ) {
                        Text("Cornell Box", fontSize = 12.sp)
                    }
                    Button(
                        onClick = {
                            onOpenGlb()
                            activePanel = ActivePanel.NONE
                        },
                        modifier = Modifier.weight(1f)
                    ) {
                        Text("Abrir .GLB", fontSize = 12.sp)
                    }
                }

                Spacer(modifier = Modifier.height(10.dp))

                LazyVerticalGrid(
                    columns = GridCells.Fixed(2),
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    items(GALLERY_MODELS) { model ->
                        Surface(
                            shape = RoundedCornerShape(10.dp),
                            color = Color(0xEE161B22),
                            border = BorderStroke(1.dp, Color(0x4458A6FF)),
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable(enabled = loadingModel == null) {
                                    onSelectGalleryModel(model)
                                    activePanel = ActivePanel.NONE
                                }
                        ) {
                            Column(modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp)) {
                                Text(
                                    text = model.displayName,
                                    color = Color.White,
                                    fontSize = 12.sp,
                                    fontWeight = FontWeight.Medium,
                                    maxLines = 1
                                )
                                Text(
                                    text = model.materialTag,
                                    color = Color(0xFF8B949E),
                                    fontSize = 10.sp,
                                    maxLines = 1
                                )
                            }
                        }
                    }
                }
            }
        }

        // Dois FABs independentes: Galeria e Configurações
        Row(
            modifier = Modifier.align(Alignment.BottomEnd),
            horizontalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            FloatingActionButton(
                onClick = {
                    activePanel = if (activePanel == ActivePanel.GALLERY) ActivePanel.NONE else ActivePanel.GALLERY
                },
                containerColor = Color(0xDD161B22),
                contentColor = Color(0xFF7EE787)
            ) {
                Icon(
                    imageVector = if (activePanel == ActivePanel.GALLERY) Icons.Default.Close else Icons.Default.Menu,
                    contentDescription = if (activePanel == ActivePanel.GALLERY) "Fechar galeria" else "Abrir galeria 3D"
                )
            }

            FloatingActionButton(
                onClick = {
                    activePanel = if (activePanel == ActivePanel.SETTINGS) ActivePanel.NONE else ActivePanel.SETTINGS
                },
                containerColor = Color(0xDD161B22),
                contentColor = Color(0xFF58A6FF)
            ) {
                Icon(
                    imageVector = if (activePanel == ActivePanel.SETTINGS) Icons.Default.Close else Icons.Default.Settings,
                    contentDescription = if (activePanel == ActivePanel.SETTINGS) "Fechar controles" else "Abrir configuracoes"
                )
            }
        }
    }
}
