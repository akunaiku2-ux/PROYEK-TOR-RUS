package id.alirin.torrent.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.material3.MaterialTheme

/** §5.10 sparkline of throughput history. Same structure as Windows `SpeedGraph`. */
@Composable
fun SpeedSparkline(
    downHistory: List<Long>,
    upHistory: List<Long>,
    modifier: Modifier = Modifier,
    height: Dp = 72.dp
) {
    val downColor = MaterialTheme.colorScheme.primary
    val upColor = MaterialTheme.colorScheme.tertiary
    val outlineColor = MaterialTheme.colorScheme.outline.copy(alpha = 0.3f)
    val max = (
        downHistory.maxOrNull() ?: 0L
        ).coerceAtLeast(upHistory.maxOrNull() ?: 0L).coerceAtLeast(1L)
    Canvas(
        modifier = modifier
            .height(height)
            .semantics { contentDescription = "Speed history chart" }
    ) {
        fun drawSeries(values: List<Long>, color: Color) {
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
            color = outlineColor,
            start = Offset(0f, size.height),
            end = Offset(size.width, size.height),
            cap = StrokeCap.Round,
        )
    }
}
