package id.alirin.torrent.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import id.alirin.torrent.core.PieceState
import id.alirin.torrent.ui.theme.PieceComplete
import id.alirin.torrent.ui.theme.PieceCompleteDark
import id.alirin.torrent.ui.theme.PieceDownloading
import id.alirin.torrent.ui.theme.PieceDownloadingDark
import id.alirin.torrent.ui.theme.PieceMissingDark
import id.alirin.torrent.ui.theme.PieceMissingLight
import id.alirin.torrent.ui.theme.PiecePriority
import id.alirin.torrent.ui.theme.PiecePriorityDark

/**
 * Ultra-light 2-bit piece map: draws directly on the canvas (one drawRect per cell),
 * never as composables (UI §12.3).
 */
@Composable
fun PieceMapCanvas(
    pieces: List<PieceState>,
    modifier: Modifier = Modifier,
    height: Dp = 48.dp,
    columns: Int = 32,
    contentDesc: String = "Piece map",
) {
    val dark = isSystemInDarkTheme()
    val missing = if (dark) PieceMissingDark else PieceMissingLight
    val priority = if (dark) PiecePriorityDark else PiecePriority
    val downloading = if (dark) PieceDownloadingDark else PieceDownloading
    val complete = if (dark) PieceCompleteDark else PieceComplete
    val outline = MaterialTheme.colorScheme.outline.copy(alpha = 0.25f)

    val done = pieces.count { it == PieceState.COMPLETE }
    val stateText = "$done of ${pieces.size} pieces complete"

    Canvas(
        modifier = modifier
            .fillMaxWidth()
            .height(height)
            .semantics {
                contentDescription = contentDesc
                stateDescription = stateText
            }
    ) {
        if (pieces.isEmpty()) return@Canvas
        val cols = columns.coerceAtLeast(1)
        val rows = (pieces.size + cols - 1) / cols
        val cellW = size.width / cols
        val cellH = size.height / rows
        val gap = 1f
        for ((i, piece) in pieces.withIndex()) {
            val x = (i % cols) * cellW
            val y = (i / cols) * cellH
            drawRect(
                color = when (piece) {
                    PieceState.MISSING -> missing
                    PieceState.PRIORITY -> priority
                    PieceState.DOWNLOADING -> downloading
                    PieceState.COMPLETE -> complete
                },
                topLeft = Offset(x, y),
                size = Size((cellW - gap).coerceAtLeast(1f), (cellH - gap).coerceAtLeast(1f)),
            )
        }
        drawRect(
            color = outline,
            topLeft = Offset.Zero,
            size = size,
            style = Stroke(width = 1f),
        )
    }
}

/** Legend row under every piece map. */
@Composable
fun PieceMapLegend(modifier: Modifier = Modifier) {
    val dark = isSystemInDarkTheme()
    val items = listOf(
        Triple("Missing", if (dark) PieceMissingDark else PieceMissingLight, PieceState.MISSING),
        Triple("Priority", if (dark) PiecePriorityDark else PiecePriority, PieceState.PRIORITY),
        Triple("Downloading", if (dark) PieceDownloadingDark else PieceDownloading, PieceState.DOWNLOADING),
        Triple("Complete", if (dark) PieceCompleteDark else PieceComplete, PieceState.COMPLETE),
    )
    Row(modifier = modifier) {
        for ((label, color, _) in items) {
            Row(
                modifier = Modifier.padding(horizontal = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Canvas(modifier = Modifier.size(10.dp)) {
                    drawRect(color = color)
                }
                Text(
                    text = label,
                    style = MaterialTheme.typography.labelSmall,
                    modifier = Modifier.padding(start = 4.dp),
                )
            }
        }
    }
}
