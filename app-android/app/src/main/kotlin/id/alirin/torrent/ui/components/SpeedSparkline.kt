package id.alirin.torrent.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import id.alirin.torrent.ui.theme.PieceComplete
import id.alirin.torrent.ui.theme.PieceCompleteDark
import id.alirin.torrent.ui.theme.PieceDownloading
import id.alirin.torrent.ui.theme.PieceDownloadingDark

/**
 * Smooth 60-second download/upload sparkline. Values are sampled by the caller
 * (one point per tick) and rendered as two thin paths — no per-point composables.
 */
@Composable
fun SpeedSparkline(
    downHistory: List<Long>,
    upHistory: List<Long>,
    modifier: Modifier = Modifier,
    height: Dp = 64.dp,
) {
    val dark = androidx.compose.foundation.isSystemInDarkTheme()
    val downColor = if (dark) PieceDownloadingDark else PieceDownloading
    val upColor = if (dark) PieceCompleteDark else PieceComplete
    val max = (downHistory + upHistory).maxOrNull()?.coerceAtLeast(1L) ?: 1L

    Canvas(
        modifier = modifier
            .fillMaxWidth()
            .height(height)
            .semantics { contentDescription = "Speed history chart" }
    ) {
        fun drawSeries(values: List<Long>, color: androidx.compose.ui.graphics.Color) {
            if (values.size < 2) return
            val stepX = size.width / (values.size - 1).coerceAtLeast(1)
            val path = Path()
            values.forEachIndexed { i, v ->
                val x = i * stepX
                val y = size.height - (v.toFloat() / max) * size.height
                if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
            }
            drawPath(path, color = color, style = Stroke(width = 2.5f))
        }
        drawSeries(downHistory, downColor)
        drawSeries(upHistory, upColor)
        drawLine(
            color = MaterialTheme.colorScheme.outline.copy(alpha = 0.3f),
            start = Offset(0f, size.height),
            end = Offset(size.width, size.height),
        )
    }
}
