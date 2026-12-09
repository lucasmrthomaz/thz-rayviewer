package com.thz.rayviewer.nativebridge

import android.content.res.AssetManager
import android.view.Surface

data class TelemetrySnapshot(
    val fps: Float = 0f,
    val frameTimeMs: Float = 0f,
    val internalWidth: Int = 610,
    val internalHeight: Int = 1356,
    val bvhNodes: Int = 0,
    val spp: Int = 1,
    val f16Enabled: Boolean = true
)

object NativeEngine {
    init {
        System.loadLibrary("thz_rayviewer")
    }

    external fun nativeInit(assetManager: AssetManager)
    external fun nativeOnSurfaceCreated(surface: Surface, width: Int, height: Int)
    external fun nativeOnSurfaceChanged(width: Int, height: Int)
    external fun nativeOnSurfaceDestroyed()
    external fun nativeRenderFrame(): FloatArray
    external fun nativeOnTouchOrbit(dx: Float, dy: Float)
    external fun nativeOnTouchZoom(scaleFactor: Float)
    external fun nativeOnTouchPan(dx: Float, dy: Float)
    external fun nativeSetRenderConfig(
        renderMode: Int,
        scalePreset: Int,
        rcasSharpness: Float,
        exposure: Float
    )
    external fun nativeLoadGlbFromFd(fd: Int): Boolean
    external fun nativeLoadGlbFromBytes(bytes: ByteArray): Boolean
    external fun nativeLoadCornellBox()
    external fun nativeLoadShowcase()

    fun renderFrameTelemetry(): TelemetrySnapshot {
        val raw = nativeRenderFrame()
        if (raw.size < 7) return TelemetrySnapshot()
        return TelemetrySnapshot(
            fps = raw[0],
            frameTimeMs = raw[1],
            internalWidth = raw[2].toInt(),
            internalHeight = raw[3].toInt(),
            bvhNodes = raw[4].toInt(),
            spp = raw[5].toInt(),
            f16Enabled = raw[6] > 0.5f
        )
    }
}
