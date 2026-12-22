package id.alirin.torrent.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import id.alirin.torrent.core.StorageBreakdown

/**
 * Clean segmented proportion bar (Orion-Store-inspired): one canvas, one rect per segment,
 * labels provided by the caller rows.
 */
@Composable
fun DiskBudgetBar(
    breakdown: StorageBreakdown,
    modifier: Modifier = Modifier,
    height: Dp = 18.dp,
) {
    val colors = listOf(
        MaterialTheme.colorScheme.primary,
        MaterialTheme.colorScheme.tertiary,
        MaterialTheme.colorScheme.secondary,
        MaterialTheme.colorScheme.primaryContainer,
        MaterialTheme.colorScheme.outlineVariant,
    )
    val values = listOf(
        breakdown.streamCacheBytes,
        breakdown.activeDlBytes,
        breakdown.completedBytes,
        breakdown.httpPartialBytes,
        breakdown.logsDbBytes,
    )
    val total = values.sum().coerceAtLeast(1L)
    Canvas(
        modifier = modifier
            .fillMaxWidth()
            .height(height)
            .semantics { contentDescription = "Storage usage breakdown" }
    ) {
        var x = 0f
        values.forEachIndexed { i, v ->
            val w = size.width * (v.toFloat() / total)
            drawRect(
                color = colors[i],
                topLeft = Offset(x, 0f),
                size = Size(w, size.height),
            )
            x += w
        }
    }
}

@Composable
fun DiskBudgetLegend(label: String, value: String, modifier: Modifier = Modifier) {
    androidx.compose.foundation.layout.Row(modifier = modifier.fillMaxWidth()) {
        Text(
            label,
            style = MaterialTheme.typography.bodySmall,
            modifier = Modifier.weight(1f),
        )
        Text(value, style = MaterialTheme.typography.bodySmall)
    }
}
