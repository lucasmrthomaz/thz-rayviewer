package com.thz.rayviewer

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import com.thz.rayviewer.nativebridge.NativeEngine
import com.thz.rayviewer.ui.ViewerScreen

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        NativeEngine.nativeInit(assets)

        setContent {
            MaterialTheme(colorScheme = darkColorScheme()) {
                ViewerScreen()
            }
        }
    }
}
