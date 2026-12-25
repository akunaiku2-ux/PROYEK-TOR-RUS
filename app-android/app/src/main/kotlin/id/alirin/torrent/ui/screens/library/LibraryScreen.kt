package id.alirin.torrent.ui.screens.library

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Card
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import id.alirin.torrent.R
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.core.Formatters
import id.alirin.torrent.core.TorrentFile
import id.alirin.torrent.core.TorrentState
import id.alirin.torrent.ui.components.EmptyState

private enum class LibraryFilter { ALL, VIDEO, AUDIO, OTHER }

/** Library (UI §7.6): Continue Watching row + completed media list with filters. */
@Composable
fun LibraryScreen(onPlay: (String, Int) -> Unit) {
    val gateway = AppStateHolder.gateway
    var completed by remember { mutableStateOf<List<Pair<String, TorrentFile>>>(emptyList()) }
    var filter by remember { mutableStateOf(LibraryFilter.ALL) }

    LaunchedEffect(Unit) {
        while (true) {
            val sessions = runCatching { gateway.listSessions() }.getOrDefault(emptyList())
            val done = sessions
                .filter { it.progress >= 1f || it.state == TorrentState.SEEDING }
                .flatMap { s ->
                    runCatching { gateway.sessionDetail(s.id) }.getOrNull()
                        ?.files.orEmpty()
                        .map { s.id to it }
                }
            completed = done
            kotlinx.coroutines.delay(2_000)
        }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        Text(
            stringResource(R.string.library_continue),
            style = MaterialTheme.typography.titleMedium,
            modifier = Modifier.padding(16.dp),
        )
        val continueWatching = completed.filter { it.second.isPlayable }.take(6)
        if (continueWatching.isEmpty()) {
            Text(
                stringResource(R.string.library_empty),
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(horizontal = 16.dp),
            )
        } else {
            LazyRow(
                contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                items(continueWatching, key = { "${it.first}-${it.second.index}" }, contentType = { "continue" }) { (id, file) ->
                    Card(onClick = { onPlay(id, file.index) }) {
                        Column(modifier = Modifier.padding(12.dp)) {
                            Text(file.path.substringAfterLast('/'), style = MaterialTheme.typography.bodyMedium, maxLines = 2)
                            Text(
                                stringResource(R.string.library_remaining_min, (file.sizeBytes / 1_000_000L / 60).toInt().coerceAtLeast(1)),
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }
                }
            }
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            listOf(
                LibraryFilter.ALL to R.string.library_filter_all,
                LibraryFilter.VIDEO to R.string.library_filter_video,
                LibraryFilter.AUDIO to R.string.library_filter_audio,
                LibraryFilter.OTHER to R.string.library_filter_other,
            ).forEach { (f, label) ->
                FilterChip(
                    selected = filter == f,
                    onClick = { filter = f },
                    label = { Text(stringResource(label)) },
                )
            }
        }

        val filtered = completed.filter { (_, file) ->
            when (filter) {
                LibraryFilter.ALL -> true
                LibraryFilter.VIDEO -> file.isPlayable && file.path.substringAfterLast('.').lowercase() in setOf("mkv", "mp4", "avi", "webm")
                LibraryFilter.AUDIO -> file.path.substringAfterLast('.').lowercase() in setOf("mp3", "flac", "m4a", "opus", "aac")
                LibraryFilter.OTHER -> !file.isPlayable
            }
        }

        if (filtered.isEmpty()) {
            EmptyState(
                title = stringResource(R.string.library_completed),
                body = stringResource(R.string.library_empty),
            )
        } else {
            LazyColumn {
                items(filtered, key = { "${it.first}-${it.second.index}" }, contentType = { "media" }) { (id, file) ->
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(file.path.substringAfterLast('/'), style = MaterialTheme.typography.bodyMedium, maxLines = 1)
                            Text(Formatters.bytes(file.sizeBytes), style = MaterialTheme.typography.bodySmall)
                        }
                        TextButton(onClick = { onPlay(id, file.index) }) {
                            Text(stringResource(R.string.action_play))
                        }
                        TextButton(onClick = { /* share via FileProvider */ }) {
                            Text(stringResource(R.string.library_share))
                        }
                    }
                }
            }
        }
    }
}
