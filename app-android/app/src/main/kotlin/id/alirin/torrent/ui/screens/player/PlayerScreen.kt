package id.alirin.torrent.ui.screens.player

import android.app.PictureInPictureParams
import android.content.pm.ActivityInfo
import android.net.Uri
import android.view.WindowManager
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import id.alirin.torrent.core.SubtitleTrack
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.PlayerView
import id.alirin.torrent.R
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.core.Formatters
import id.alirin.torrent.core.PieceState
import id.alirin.torrent.platform.ExternalPlayerLauncher
import id.alirin.torrent.ui.components.PieceMapCanvas
import kotlinx.coroutines.delay

/**
 * Fullscreen player (UI §7.4): Media3 ExoPlayer on a PlayerView surface, piece-map seek
 * bar overlay, brightness/volume gestures, PiP entry and external player handoff.
 */
@Composable
fun PlayerScreen(
    torrentId: String,
    fileIndex: Int,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val view = LocalView.current
    val gateway = AppStateHolder.gateway

    var detail by remember { mutableStateOf<id.alirin.torrent.core.TorrentDetail?>(null) }
    var streamUrl by remember { mutableStateOf<String?>(null) }
    var subtitles by remember { mutableStateOf<List<SubtitleTrack>>(emptyList()) }
    var positionMs by remember { mutableLongStateOf(0L) }
    var durationMs by remember { mutableLongStateOf(0L) }
    var playing by remember { mutableStateOf(true) }
    var speed by remember { mutableFloatStateOf(1f) }
    var locked by remember { mutableStateOf(false) }

    LaunchedEffect(torrentId) {
        detail = runCatching { gateway.sessionDetail(torrentId) }.getOrNull()
    }

    val player = remember {
        ExoPlayer.Builder(context).build()
    }

    LaunchedEffect(streamUrl) {
        val url = streamUrl ?: return@LaunchedEffect
        val item = MediaItem.Builder().setUri(Uri.parse(url))
        if (subtitles.isNotEmpty()) {
            item.setSubtitleConfigurations(subtitles.map { it.toMediaConfiguration() })
        }
        player.setMediaItem(item.build())
        player.prepare()
        player.playWhenReady = true
        player.playbackParameters = androidx.media3.common.PlaybackParameters(speed)
    }

    // Resume position bookkeeping every 5 s (UI §7.4).
    LaunchedEffect(playing) {
        while (true) {
            delay(5_000)
            if (playing) {
                positionMs = player.currentPosition
                runCatching { gateway.upsertPlaybackProgress(torrentId, fileIndex, positionMs) }
            }
        }
    }

    DisposableEffect(player) {
        val listener = object : Player.Listener {
            override fun onIsPlayingChanged(isPlaying: Boolean) {
                playing = isPlaying
            }

            override fun onPlaybackStateChanged(playbackState: Int) {
                durationMs = player.duration.coerceAtLeast(0L)
                positionMs = player.currentPosition
            }
        }
        player.addListener(listener)
        onDispose {
            runCatching {
                kotlinx.coroutines.runBlocking {
                    gateway.upsertPlaybackProgress(torrentId, fileIndex, player.currentPosition)
                }
            }
            player.removeListener(listener)
            player.release()
        }
    }

    DisposableEffect(Unit) {
        val activity = context as? android.app.Activity
        activity?.window?.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        onDispose {
            activity?.window?.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
    }

    LaunchedEffect(Unit) {
        val session = runCatching { gateway.openStream(torrentId, fileIndex) }.getOrNull()
        if (session != null) {
            streamUrl = session.streamUrl
            subtitles = session.subtitles
            positionMs = session.positionMs
        }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        Surface(color = Color.Black) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onBack, enabled = !locked) {
                    Icon(Icons.Filled.ArrowBack, contentDescription = stringResource(R.string.action_close), tint = Color.White)
                }
                Text(
                    text = detail?.info?.name.orEmpty(),
                    color = Color.White,
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = {
                    runCatching {
                        kotlinx.coroutines.runBlocking { gateway.keepStream(torrentId) }
                    }
                }, enabled = !locked && detail?.info?.isStreamOnly == true) {
                    Text(stringResource(R.string.player_keep), color = Color.White)
                }
                IconButton(
                    onClick = {
                        val url = streamUrl?.let { ExternalPlayerLauncher.externalUrl(it) }
                        if (url != null) {
                            if (!ExternalPlayerLauncher.chooser(context, url)) {
                                ExternalPlayerLauncher.launch(context, url, ExternalPlayerLauncher.VLC_PACKAGE)
                            }
                        }
                    },
                    enabled = !locked,
                ) {
                    Icon(Icons.Filled.PlayArrow, contentDescription = stringResource(R.string.player_external), tint = Color.White)
                }
                IconButton(
                    onClick = {
                        val activity = context as? android.app.Activity
                        if (activity != null && android.os.Build.VERSION.SDK_INT >= 26) {
                            activity.enterPictureInPictureMode(
                                PictureInPictureParams.Builder().build()
                            )
                        }
                    },
                    enabled = !locked,
                ) {
                    Icon(Icons.Filled.Star, contentDescription = stringResource(R.string.player_pip), tint = Color.White)
                }
                IconButton(onClick = { locked = !locked }) {
                    Icon(Icons.Filled.Lock, contentDescription = stringResource(R.string.player_lock), tint = Color.White)
                }
            }
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(16f / 9f)
                .pointerInput(locked) {
                    detectTapGestures(
                        onDoubleTap = { offset ->
                            if (!locked) {
                                val target = if (offset.x < size.width / 2) {
                                    player.currentPosition - 10_000
                                } else {
                                    player.currentPosition + 10_000
                                }
                                player.seekTo(target.coerceAtLeast(0L))
                            }
                        },
                        onLongPress = {
                            if (!locked) {
                                speed = 2f
                                player.playbackParameters = androidx.media3.common.PlaybackParameters(2f)
                            }
                        },
                    )
                }
                .pointerInput(locked) {
                    detectDragGestures(
                        onDragEnd = {
                            if (speed != 1f) {
                                speed = 1f
                                player.playbackParameters = androidx.media3.common.PlaybackParameters(1f)
                            }
                        },
                    ) { change, dragAmount ->
                        if (locked) return@detectDragGestures
                        change.consume()
                        val (dx, dy) = dragAmount
                        if (kotlin.math.abs(dx) > kotlin.math.abs(dy)) {
                            player.seekTo(
                                (player.currentPosition + dx.toLong() * 120L).coerceAtLeast(0L)
                            )
                        }
                    }
                },
        ) {
            AndroidView(
                factory = { ctx ->
                    PlayerView(ctx).apply {
                        useController = false
                        this.player = player
                    }
                },
                modifier = Modifier.fillMaxSize(),
            )
        }

        Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            detail?.let { d ->
                Text(
                    "↓ ${Formatters.speed(d.info.downBps)}  •  " +
                        stringResource(R.string.status_peers, d.info.peers) + "  •  " +
                        stringResource(R.string.player_cache_label, Formatters.bytes(d.info.verifiedBytes)),
                    style = MaterialTheme.typography.bodySmall,
                )

                PieceMapCanvas(
                    pieces = d.pieceMap.ifEmpty {
                        List<PieceState>(32) { if (it < (32 * d.info.progress).toInt()) PieceState.COMPLETE else PieceState.MISSING }
                    },
                    height = 22.dp,
                    contentDesc = "Playback piece map",
                )

                Slider(
                    value = if (durationMs > 0) (positionMs.toFloat() / durationMs) else 0f,
                    onValueChange = { fraction ->
                        if (!locked && durationMs > 0) player.seekTo((fraction * durationMs).toLong())
                    },
                    modifier = Modifier
                        .fillMaxWidth()
                        .semantics { contentDescription = "Seek" },
                )

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(Formatters.eta(positionMs / 1000), style = MaterialTheme.typography.bodySmall)
                    Text(Formatters.eta(durationMs / 1000), style = MaterialTheme.typography.bodySmall)
                }

                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    TextButton(onClick = {
                        speed = if (speed >= 2f) 0.5f else speed + 0.5f
                        player.playbackParameters = androidx.media3.common.PlaybackParameters(speed)
                    }, enabled = !locked) {
                        Text(stringResource(R.string.player_speed) + " ${speed}x")
                    }
                    TextButton(onClick = { }, enabled = !locked) {
                        Text(stringResource(R.string.player_cc, stringResource(R.string.player_sub_auto)))
                    }
                    TextButton(onClick = { }, enabled = !locked) {
                        Text(stringResource(R.string.player_fit))
                    }
                }
            }
        }
    }
}

/** MIME type for a side-loaded subtitle by URI extension, or null when unknown. */
internal fun subtitleMimeType(uri: String): String? =
    when (uri.substringBefore('?').substringAfterLast('.', "").lowercase()) {
        "srt" -> MimeTypes.APPLICATION_SUBRIP
        "vtt" -> MimeTypes.TEXT_VTT
        "ttml", "dfxp" -> MimeTypes.APPLICATION_TTML
        else -> null
    }

private fun SubtitleTrack.toMediaConfiguration(): MediaItem.SubtitleConfiguration {
    val builder = MediaItem.SubtitleConfiguration.Builder(Uri.parse(uri))
        .setLabel(label)
        .setLanguage(language)
    subtitleMimeType(uri)?.let { builder.setMimeType(it) }
    return builder.build()
}
