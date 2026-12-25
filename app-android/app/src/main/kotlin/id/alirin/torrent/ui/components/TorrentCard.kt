package id.alirin.torrent.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import id.alirin.torrent.R
import id.alirin.torrent.core.Formatters
import id.alirin.torrent.core.TorrentInfo
import id.alirin.torrent.core.TorrentState

/**
 * Torrent row card (UI §7.2): name + state badge, wavy progress, tnum stats line,
 * quick pause/play. The wavy bar is drawn in one Canvas pass.
 */
@Composable
fun TorrentCard(
    torrent: TorrentInfo,
    onTogglePause: () -> Unit,
    onMore: () -> Unit,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Card(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 6.dp),
        onClick = onClick,
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(
            containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
        ),
    ) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        torrent.name,
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                    )
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        StateBadge(torrent.state)
                        if (torrent.isStreamOnly) {
                            Badge(stringResource(R.string.badge_stream))
                        }
                        if (torrent.isHttp) {
                            Badge(stringResource(R.string.badge_http))
                        }
                    }
                }
                IconButton(onClick = onTogglePause) {
                    Icon(
                        imageVector = if (torrent.state == TorrentState.PAUSED) Icons.Filled.PlayArrow else Icons.Filled.Pause,
                        contentDescription = if (torrent.state == TorrentState.PAUSED) {
                            stringResource(R.string.action_resume)
                        } else {
                            stringResource(R.string.action_pause)
                        },
                    )
                }
                IconButton(onClick = onMore) {
                    Icon(
                        imageVector = Icons.Filled.MoreVert,
                        contentDescription = stringResource(R.string.action_more),
                    )
                }
            }

            WavyProgressBar(
                progress = torrent.progress,
                active = torrent.state == TorrentState.DOWNLOADING || torrent.state == TorrentState.STREAMING,
                modifier = Modifier.fillMaxWidth(),
            )

            Text(
                text = buildString {
                    append(Formatters.bytes(torrent.verifiedBytes))
                    append(" / ")
                    append(Formatters.bytes(torrent.totalBytes))
                    append("   ↓ ")
                    append(Formatters.speed(torrent.downBps))
                    append("   ↑ ")
                    append(Formatters.speed(torrent.upBps))
                },
                style = MaterialTheme.typography.bodySmall,
            )

            Row(horizontalArrangement = Arrangement.SpaceBetween, modifier = Modifier.fillMaxWidth()) {
                Text(
                    text = buildString {
                        append(stringResource(R.string.status_peers, torrent.peers))
                        append("  •  ")
                        append(stringResource(R.string.status_ratio, Formatters.ratio(torrent.ratio)))
                        torrent.etaSec?.let {
                            append("  •  ")
                            append(stringResource(R.string.eta_label, Formatters.eta(it)))
                        }
                    },
                    style = MaterialTheme.typography.bodySmall,
                )
                Text(
                    text = Formatters.percent(torrent.progress),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
}

/** Wavy progress indicator — one canvas pass, subtle wave while transferring. */
@Composable
fun WavyProgressBar(
    progress: Float,
    active: Boolean,
    modifier: Modifier = Modifier,
    height: Dp = 8.dp,
) {
    val track = MaterialTheme.colorScheme.surfaceVariant
    val fill = MaterialTheme.colorScheme.primary
    val wave = MaterialTheme.colorScheme.primary.copy(alpha = 0.35f)
    val p = progress.coerceIn(0f, 1f)
    Canvas(
        modifier = modifier
            .height(height)
            .semantics {
                contentDescription = "Progress ${Formatters.percent(p)}"
                stateDescription = Formatters.percent(p)
            }
    ) {
        val stroke = Stroke(width = size.height, cap = StrokeCap.Round)
        drawLine(
            color = track,
            start = Offset(size.height / 2f, size.height / 2f),
            end = Offset(size.width - size.height / 2f, size.height / 2f),
            strokeWidth = size.height,
            cap = StrokeCap.Round,
        )
        if (p > 0f) {
            val endX = size.height / 2f + (size.width - size.height) * p
            drawLine(
                color = fill,
                start = Offset(size.height / 2f, size.height / 2f),
                end = Offset(endX, size.height / 2f),
                strokeWidth = size.height,
                cap = StrokeCap.Round,
            )
        }
        if (active && p in 0.01f..0.99f) {
            val path = androidx.compose.ui.graphics.Path()
            val startX = size.height / 2f + (size.width - size.height) * p
            path.moveTo(startX, size.height / 2f)
            val waveWidth = 26f
            var x = startX
            var up = true
            while (x < size.width - size.height / 2f) {
                val y = size.height / 2f + (if (up) -1 else 1) * size.height * 0.22f
                path.lineTo(x + waveWidth / 2f, y)
                x += waveWidth
                up = !up
            }
            drawPath(path, color = wave, style = stroke)
        }
    }
}

@Composable
fun StateBadge(state: TorrentState) {
    val label = when (state) {
        TorrentState.QUEUED -> stringResource(R.string.state_queued)
        TorrentState.CHECKING -> stringResource(R.string.state_checking)
        TorrentState.DOWNLOADING -> stringResource(R.string.state_downloading)
        TorrentState.STREAMING -> stringResource(R.string.state_streaming)
        TorrentState.SEEDING -> stringResource(R.string.state_seeding)
        TorrentState.PAUSED -> stringResource(R.string.state_paused)
        TorrentState.ERROR -> stringResource(R.string.state_error)
    }
    val color = when (state) {
        TorrentState.DOWNLOADING, TorrentState.STREAMING -> MaterialTheme.colorScheme.primary
        TorrentState.SEEDING -> MaterialTheme.colorScheme.tertiary
        TorrentState.ERROR -> MaterialTheme.colorScheme.error
        else -> MaterialTheme.colorScheme.outline
    }
    Badge(label, color)
}

@Composable
fun Badge(text: String, color: Color = MaterialTheme.colorScheme.outline) {
    Surface(
        shape = MaterialTheme.shapes.small,
        color = color.copy(alpha = 0.14f),
    ) {
        Text(
            text = text,
            style = MaterialTheme.typography.labelSmall,
            color = color,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
        )
    }
}
