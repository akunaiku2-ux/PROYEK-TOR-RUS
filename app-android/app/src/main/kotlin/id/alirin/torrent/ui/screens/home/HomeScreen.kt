package id.alirin.torrent.ui.screens.home

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import id.alirin.torrent.R
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.core.Formatters
import id.alirin.torrent.ui.components.EmptyState
import id.alirin.torrent.ui.components.InfoBanner
import id.alirin.torrent.ui.components.LoadingState
import id.alirin.torrent.ui.components.OfflineBanner
import id.alirin.torrent.ui.components.TorrentCard

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(
    onAdd: () -> Unit,
    onOpenDetail: (String) -> Unit,
    onOpenSettings: () -> Unit,
) {
    val viewModel: HomeViewModel = viewModel(factory = object : androidx.lifecycle.ViewModelProvider.Factory {
        @Suppress("UNCHECKED_CAST")
        override fun <T : androidx.lifecycle.ViewModel> create(modelClass: Class<T>): T =
            HomeViewModel(AppStateHolder.gateway) as T
    })
    val state by viewModel.state.collectAsState()
    val engine by AppStateHolder.gateway.engineState.collectAsState()
    val clipboard = LocalClipboardManager.current
    val context = LocalContext.current

    LaunchedEffect(Unit) {
        val clipText = clipboard.getText()?.text
        viewModel.onClipboardChanged(clipText)
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.app_name)) },
                actions = {
                    IconButton(onClick = onOpenSettings) {
                        Icon(Icons.Filled.Refresh, contentDescription = stringResource(R.string.sort_label))
                    }
                    IconButton(onClick = onAdd) {
                        Icon(Icons.Filled.Add, contentDescription = stringResource(R.string.action_add))
                    }
                },
            )
        },
        floatingActionButton = {
            FloatingActionButton(onClick = onAdd) {
                Icon(Icons.Filled.Add, contentDescription = stringResource(R.string.action_add))
            }
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            if (!engine.offline && engine.totalDownBps == 0L && engine.sessions.isEmpty()) {
                // keep layout quiet until data arrives
            }
            if (engine.offline) {
                OfflineBanner(stringResource(R.string.offline_banner))
            }
            state.clipboardMagnet?.let {
                InfoBanner(stringResource(R.string.clipboard_magnet_detected))
            }

            androidx.compose.material3.OutlinedTextField(
                value = state.search,
                onValueChange = viewModel::setSearch,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                placeholder = { Text(stringResource(R.string.home_search_hint)) },
                singleLine = true,
            )

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                listOf(
                    HomeFilter.ALL to R.string.filter_all,
                    HomeFilter.DOWNLOADING to R.string.filter_downloading,
                    HomeFilter.STREAMING to R.string.filter_streaming,
                    HomeFilter.SEEDING to R.string.filter_seeding,
                    HomeFilter.PAUSED to R.string.filter_paused,
                    HomeFilter.HTTP to R.string.filter_http,
                ).forEach { (filter, label) ->
                    FilterChip(
                        selected = state.filter == filter,
                        onClick = { viewModel.setFilter(filter) },
                        label = { Text(stringResource(label)) },
                    )
                }
            }

            if (state.loading) {
                LoadingState()
            } else if (state.torrents.isEmpty()) {
                EmptyState(
                    title = stringResource(R.string.home_empty_title),
                    body = stringResource(R.string.home_empty_body),
                    primaryActionLabel = stringResource(R.string.home_paste_magnet),
                    onPrimaryAction = {
                        val text = clipboard.getText()?.text
                        if (HomeViewModel.isMagnetUri(text.orEmpty())) onAdd()
                    },
                    secondaryActionLabel = stringResource(R.string.home_open_torrent),
                    onSecondaryAction = onAdd,
                )
            } else {
                LazyColumn(modifier = Modifier.weight(1f)) {
                    items(state.torrents, key = { it.id }, contentType = { "torrent" }) { torrent ->
                        TorrentCard(
                            torrent = torrent,
                            onTogglePause = { viewModel.togglePause(torrent) },
                            onMore = { onOpenDetail(torrent.id) },
                            onClick = { onOpenDetail(torrent.id) },
                        )
                    }
                }
            }

            // Status strip (UI §7.2)
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "↓ ${Formatters.speed(engine.totalDownBps)}  •  ↑ ${Formatters.speed(engine.totalUpBps)}",
                    style = MaterialTheme.typography.bodySmall,
                )
                Text(
                    text = stringResource(
                        R.string.storage_usage,
                        Formatters.bytes(engine.cacheUsedBytes),
                        Formatters.bytes(engine.cacheQuotaBytes),
                    ),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
}
