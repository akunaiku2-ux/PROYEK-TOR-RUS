package id.alirin.torrent.ui.screens.detail

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import id.alirin.torrent.R
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.core.FilePriority
import id.alirin.torrent.core.Formatters
import id.alirin.torrent.core.TorrentDetail
import id.alirin.torrent.ui.components.PieceMapCanvas
import id.alirin.torrent.ui.components.PieceMapLegend
import id.alirin.torrent.ui.components.SpeedSparkline

/** Torrent detail (UI §7.5): header + Overview / Files / Peers / Trackers tabs. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TorrentDetailScreen(
    torrentId: String,
    onBack: () -> Unit,
    onPlay: (String, Int) -> Unit,
) {
    val gateway = AppStateHolder.gateway
    var detail by remember { mutableStateOf<TorrentDetail?>(null) }
    var tab by remember { mutableIntStateOf(0) }
    var showDelete by remember { mutableStateOf(false) }
    var downHistory by remember { mutableStateOf(listOf<Long>()) }
    var upHistory by remember { mutableStateOf(listOf<Long>()) }
    var shareRatio by remember { mutableFloatStateOf(2f) }
    val clipboard = LocalClipboardManager.current
    val engine by gateway.engineState.collectAsState()

    LaunchedEffect(torrentId) {
        while (true) {
            detail = runCatching { gateway.sessionDetail(torrentId) }.getOrNull()
            detail?.let {
                downHistory = (downHistory + it.info.downBps).takeLast(60)
                upHistory = (upHistory + it.info.upBps).takeLast(60)
            }
            kotlinx.coroutines.delay(1_000)
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(detail?.info?.name.orEmpty(), maxLines = 1) },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.Filled.ArrowBack, contentDescription = stringResource(R.string.action_close))
                    }
                },
                actions = {
                    IconButton(onClick = { runCatching { /* resume/pause */ } }) {
                        Icon(Icons.Filled.Refresh, contentDescription = stringResource(R.string.action_recheck))
                    }
                    IconButton(onClick = { showDelete = true }) {
                        Icon(Icons.Filled.Delete, contentDescription = stringResource(R.string.action_delete))
                    }
                },
            )
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            detail?.let { d ->
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = stringResource(R.string.detail_info_hash) + ": " + d.info.id.take(12) + "…",
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.weight(1f),
                    )
                    TextButton(onClick = {
                        clipboard.setText(AnnotatedString(d.info.id))
                    }) {
                        Text(stringResource(R.string.detail_copy_hash))
                    }
                }

                TabRow(selectedTabIndex = tab) {
                    listOf(
                        R.string.detail_overview,
                        R.string.detail_files,
                        R.string.detail_peers,
                        R.string.detail_trackers,
                    ).forEachIndexed { index, label ->
                        Tab(
                            selected = tab == index,
                            onClick = { tab = index },
                            text = { Text(stringResource(label)) },
                        )
                    }
                }

                when (tab) {
                    0 -> OverviewTab(d, downHistory, upHistory, shareRatio, { shareRatio = it }, onKeepStream = {
                        runCatching {
                            kotlinx.coroutines.runBlocking {
                                AppStateHolder.gateway.keepStream(torrentId)
                            }
                        }
                    })
                    1 -> FilesTab(d, onPlay = onPlay, onPriority = { index, priority ->
                        runCatching {
                            kotlinx.coroutines.runBlocking {
                                AppStateHolder.gateway.setFilePriority(torrentId, index, priority)
                            }
                        }
                    })
                    2 -> PeersTab(d)
                    else -> TrackersTab(
                        d,
                        onAdd = { url ->
                            kotlinx.coroutines.runBlocking {
                                runCatching { AppStateHolder.gateway.addTracker(torrentId, url) }
                            }
                        },
                        onRemove = { url ->
                            kotlinx.coroutines.runBlocking {
                                runCatching { AppStateHolder.gateway.removeTracker(torrentId, url) }
                            }
                        },
                        onReannounce = {
                            kotlinx.coroutines.runBlocking {
                                runCatching { AppStateHolder.gateway.forceReannounce(torrentId) }
                            }
                        },
                    )
                }
            }
        }
    }

    if (showDelete) {
        AlertDialog(
            onDismissRequest = { showDelete = false },
            title = { Text(stringResource(R.string.detail_delete_title)) },
            text = { Text(stringResource(R.string.storage_clear_body)) },
            confirmButton = {
                TextButton(onClick = {
                    showDelete = false
                    kotlinx.coroutines.runBlocking {
                        runCatching { AppStateHolder.gateway.remove(torrentId, deleteFiles = true) }
                    }
                    onBack()
                }) {
                    Text(stringResource(R.string.detail_remove_and_files))
                }
            },
            dismissButton = {
                TextButton(onClick = {
                    showDelete = false
                    kotlinx.coroutines.runBlocking {
                        runCatching { AppStateHolder.gateway.remove(torrentId, deleteFiles = false) }
                    }
                    onBack()
                }) {
                    Text(stringResource(R.string.detail_remove_only))
                }
            },
        )
    }
}

@Composable
private fun OverviewTab(
    d: TorrentDetail,
    downHistory: List<Long>,
    upHistory: List<Long>,
    shareRatio: Float,
    onShareRatio: (Float) -> Unit,
    onKeepStream: () -> Unit,
) {
    LazyColumn(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item {
            PieceMapCanvas(pieces = d.pieceMap, contentDesc = stringResource(R.string.detail_overview))
            PieceMapLegend(modifier = Modifier.padding(top = 6.dp))
        }
        item {
            SpeedSparkline(downHistory = downHistory, upHistory = upHistory)
        }
        item {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(stringResource(R.string.detail_sequential), style = MaterialTheme.typography.bodyMedium)
                Switch(checked = d.sequential, onCheckedChange = null)
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(stringResource(R.string.detail_no_seed), style = MaterialTheme.typography.bodyMedium)
                Switch(checked = d.noSeed, onCheckedChange = null)
            }
        }
        item {
            Text(
                stringResource(R.string.detail_share_ratio) + ": " + Formatters.ratio(shareRatio),
                style = MaterialTheme.typography.bodyMedium,
            )
            Slider(value = shareRatio, onValueChange = onShareRatio, valueRange = 0f..10f)
        }
        item {
            if (d.info.isStreamOnly) {
                OutlinedButton(onClick = onKeepStream, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.detail_keep_stream))
                }
            }
        }
    }
}

@Composable
private fun FilesTab(
    d: TorrentDetail,
    onPlay: (String, Int) -> Unit,
    onPriority: (Int, FilePriority) -> Unit,
) {
    LazyColumn {
        items(d.files, key = { it.index }, contentType = { "file" }) { file ->
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(file.path, style = MaterialTheme.typography.bodyMedium, maxLines = 1)
                    Text(
                        Formatters.bytes(file.sizeBytes) + "  •  " + Formatters.percent(file.progress),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                if (file.isPlayable) {
                    TextButton(onClick = { onPlay(d.info.id, file.index) }) {
                        Text(stringResource(R.string.file_play))
                    }
                }
                TextButton(onClick = { onPriority(file.index, AddNext(file.priority)) }) {
                    Text(
                        when (file.priority) {
                            FilePriority.HIGH -> stringResource(R.string.priority_high)
                            FilePriority.NORMAL -> stringResource(R.string.priority_normal)
                            FilePriority.LOW -> stringResource(R.string.priority_low)
                            FilePriority.SKIP -> stringResource(R.string.priority_skip)
                        }
                    )
                }
            }
        }
    }
}

private fun AddNext(priority: FilePriority): FilePriority = when (priority) {
    FilePriority.HIGH -> FilePriority.NORMAL
    FilePriority.NORMAL -> FilePriority.LOW
    FilePriority.LOW -> FilePriority.SKIP
    FilePriority.SKIP -> FilePriority.HIGH
}

@Composable
private fun PeersTab(d: TorrentDetail) {
    if (d.peers.isEmpty()) {
        Text(
            stringResource(R.string.empty_no_peers),
            modifier = Modifier.padding(24.dp),
            style = MaterialTheme.typography.bodyMedium,
        )
        return
    }
    LazyColumn {
        items(d.peers, key = { it.maskedAddress }, contentType = { "peer" }) { peer ->
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Column {
                    Text(peer.client, style = MaterialTheme.typography.bodyMedium)
                    Text(peer.maskedAddress, style = MaterialTheme.typography.bodySmall)
                }
                Column(horizontalAlignment = Alignment.End) {
                    Text(Formatters.percent(peer.progress), style = MaterialTheme.typography.bodySmall)
                    Text(
                        "↓ ${Formatters.speed(peer.downBps)} ↑ ${Formatters.speed(peer.upBps)}",
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }
    }
}

@Composable
private fun TrackersTab(
    d: TorrentDetail,
    onAdd: (String) -> Unit,
    onRemove: (String) -> Unit,
    onReannounce: () -> Unit,
) {
    var newTracker by remember { mutableStateOf("") }
    Column(modifier = Modifier.padding(16.dp)) {
        if (d.info.isPrivate) {
            Text(
                stringResource(R.string.tracker_private_notice),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.error,
            )
        } else {
            Row(verticalAlignment = Alignment.CenterVertically) {
                androidx.compose.material3.OutlinedTextField(
                    value = newTracker,
                    onValueChange = { newTracker = it },
                    modifier = Modifier.weight(1f),
                    placeholder = { Text("udp://…") },
                    singleLine = true,
                )
                TextButton(onClick = {
                    if (newTracker.isNotBlank()) {
                        onAdd(newTracker.trim())
                        newTracker = ""
                    }
                }) {
                    Text(stringResource(R.string.tracker_add))
                }
            }
        }
        OutlinedButton(onClick = onReannounce, modifier = Modifier.padding(vertical = 8.dp)) {
            Text(stringResource(R.string.tracker_reannounce))
        }
        if (d.trackers.isEmpty()) {
            Text(stringResource(R.string.empty_no_trackers), style = MaterialTheme.typography.bodyMedium)
        }
        LazyColumn {
            items(d.trackers, key = { it.url }, contentType = { "tracker" }) { tracker ->
                Row(
                    modifier = Modifier.fillMaxWidth().padding(vertical = 6.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(tracker.url, style = MaterialTheme.typography.bodySmall, maxLines = 1)
                        Text(
                            when (tracker.status) {
                                id.alirin.torrent.core.TrackerStatus.ANNOUNCING -> stringResource(R.string.tracker_announcing)
                                id.alirin.torrent.core.TrackerStatus.WORKING -> stringResource(R.string.tracker_working)
                                id.alirin.torrent.core.TrackerStatus.ERROR -> stringResource(R.string.tracker_error)
                                id.alirin.torrent.core.TrackerStatus.IDLE -> stringResource(R.string.state_paused)
                            } + "  •  ${tracker.seeds}/${tracker.leeches}",
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    if (!d.info.isPrivate) {
                        TextButton(onClick = { onRemove(tracker.url) }) {
                            Text(stringResource(R.string.tracker_remove))
                        }
                    }
                }
            }
        }
    }
}
