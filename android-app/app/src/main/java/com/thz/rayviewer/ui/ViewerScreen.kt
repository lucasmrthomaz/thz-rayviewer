package com.thz.rayviewer.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.AndroidExternalSurface
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import com.thz.rayviewer.nativebridge.NativeEngine
import com.thz.rayviewer.nativebridge.TelemetrySnapshot
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
fun ViewerScreen() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var surfaceReady by remember { mutableStateOf(false) }
    var telemetry by remember { mutableStateOf(TelemetrySnapshot()) }
    var loadingModel by remember { mutableStateOf<String?>(null) }

    var renderMode by remember { mutableIntStateOf(3) }
    var scalePreset by remember { mutableIntStateOf(1) }
    var rcasSharpness by remember { mutableFloatStateOf(0.65f) }
    var exposure by remember { mutableFloatStateOf(0.0f) }

    val glbPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument()
    ) { uri ->
        if (uri != null) {
            context.contentResolver.openFileDescriptor(uri, "r")?.use { pfd ->
                val fd = pfd.detachFd()
                NativeEngine.nativeLoadGlbFromFd(fd)
            }
        }
    }

    LaunchedEffect(surfaceReady) {
        while (surfaceReady) {
            withFrameNanos {
                telemetry = NativeEngine.renderFrameTelemetry()
            }
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .pointerInput(Unit) {
                detectTransformGestures { _, pan, zoom, _ ->
                    if (zoom != 1.0f) {
                        NativeEngine.nativeOnTouchZoom(zoom)
                    } else {
                        NativeEngine.nativeOnTouchOrbit(pan.x, pan.y)
                    }
                }
            }
    ) {
        AndroidExternalSurface(
            modifier = Modifier.fillMaxSize()
        ) {
            onSurface { surface, width, height ->
                NativeEngine.nativeOnSurfaceCreated(surface, width, height)
                surfaceReady = true

                surface.onChanged { newWidth, newHeight ->
                    NativeEngine.nativeOnSurfaceChanged(newWidth, newHeight)
                }

                surface.onDestroyed {
                    surfaceReady = false
                    NativeEngine.nativeOnSurfaceDestroyed()
                }
            }
        }

        ControlsOverlay(
            telemetry = telemetry,
            renderMode = renderMode,
            scalePreset = scalePreset,
            rcasSharpness = rcasSharpness,
            exposure = exposure,
            loadingModel = loadingModel,
            onConfigChange = { mode, scale, sharp, exp ->
                renderMode = mode
                scalePreset = scale
                rcasSharpness = sharp
                exposure = exp
                NativeEngine.nativeSetRenderConfig(mode, scale, sharp, exp)
            },
            onOpenGlb = { glbPicker.launch(arrayOf("*/*")) },
            onLoadCornellBox = { NativeEngine.nativeLoadCornellBox() },
            onLoadShowcase = { NativeEngine.nativeLoadShowcase() },
            onSelectGalleryModel = { model ->
                if (loadingModel == null) {
                    loadingModel = model.displayName
                    scope.launch {
                        withContext(Dispatchers.IO) {
                            val bytes = context.assets.open("models/${model.fileName}").use { it.readBytes() }
                            NativeEngine.nativeLoadGlbFromBytes(bytes)
                        }
                        loadingModel = null
                    }
                }
            }
        )
    }
}
