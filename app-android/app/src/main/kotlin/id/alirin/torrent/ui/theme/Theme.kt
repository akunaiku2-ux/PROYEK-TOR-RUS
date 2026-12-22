package id.alirin.torrent.ui.theme

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import id.alirin.torrent.core.ThemeMode

private val LightColors = lightColorScheme(
    primary = TealPrimary,
    onPrimary = TealOnPrimary,
    primaryContainer = TealPrimaryContainer,
    onPrimaryContainer = TealOnPrimaryContainer,
    background = SurfaceLight,
    onBackground = OnSurfaceLight,
    surface = SurfaceLight,
    onSurface = OnSurfaceLight,
    surfaceVariant = SurfaceHighestLight,
    onSurfaceVariant = OnSurfaceVariantLight,
    surfaceContainer = SurfaceHighLight,
    surfaceContainerHigh = SurfaceHighestLight,
    error = ErrorLight,
)

private val DarkColors = darkColorScheme(
    primary = Color(0xFF4AD2C0),
    onPrimary = Color(0xFF00201C),
    primaryContainer = TealPrimary,
    onPrimaryContainer = Color(0xFF9CF1FF),
    background = SurfaceDark,
    onBackground = OnSurfaceDark,
    surface = SurfaceDark,
    onSurface = OnSurfaceDark,
    surfaceVariant = SurfaceHighestDark,
    onSurfaceVariant = OnSurfaceVariantDark,
    surfaceContainer = SurfaceHighDark,
    surfaceContainerHigh = SurfaceHighestDark,
    error = ErrorDark,
)

/** True-AMOLED variant: pure black background, no elevated grey surfaces. */
private fun amoledDark() = DarkColors.copy(
    background = Color.Black,
    surface = Color.Black,
    surfaceContainer = Color(0xFF0A0A0A),
    surfaceContainerHigh = Color(0xFF121212),
)

@Composable
fun AlirinTheme(
    themeMode: ThemeMode = ThemeMode.SYSTEM,
    pureAmoledBlack: Boolean = false,
    dynamicColor: Boolean = true,
    content: @Composable () -> Unit,
) {
    val dark = when (themeMode) {
        ThemeMode.SYSTEM -> isSystemInDarkTheme()
        ThemeMode.LIGHT -> false
        ThemeMode.DARK -> true
    }
    val context = LocalContext.current
    val colors = when {
        dynamicColor && Build.VERSION.SDK_INT >= 31 ->
            if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        dark && pureAmoledBlack -> amoledDark()
        dark -> DarkColors
        else -> LightColors
    }
    MaterialTheme(
        colorScheme = colors,
        typography = AlirinTypography,
        shapes = AlirinShapes,
        content = content,
    )
}
