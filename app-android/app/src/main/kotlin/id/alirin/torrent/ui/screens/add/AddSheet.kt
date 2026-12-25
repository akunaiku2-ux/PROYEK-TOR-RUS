package id.alirin.torrent.ui.screens.add

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import id.alirin.torrent.R
import id.alirin.torrent.core.AddMode
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.core.FilePriority
import id.alirin.torrent.core.Formatters
import id.alirin.torrent.ui.components.SegmentedChoice

/** Add flow bottom sheet (UI §7.3): magnet / .torrent / HTTP, selective files, mode. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AddSheet(
    onDismiss: () -> Unit,
    onStreamNow: (String, Int) -> Unit,
) {
    val viewModel: AddViewModel = viewModel(factory = object : androidx.lifecycle.ViewModelProvider.Factory {
        @Suppress("UNCHECKED_CAST")
        override fun <T : androidx.lifecycle.ViewModel> create(modelClass: Class<T>): T =
            AddViewModel(AppStateHolder.gateway, { 45_000_000_000L }) as T
    })
    val state by viewModel.state.collectAsState()

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(modifier = Modifier.padding(horizontal = 16.dp)) {
            Text(
                stringResource(R.string.add_title),
                style = MaterialTheme.typography.titleLarge,
                modifier = Modifier.padding(bottom = 12.dp),
            )

            TabRow(selectedTabIndex = state.tab.ordinal) {
                listOf(
                    AddTab.MAGNET to R.string.tab_magnet,
                    AddTab.TORRENT_FILE to R.string.tab_torrent_file,
                    AddTab.HTTP_URL to R.string.tab_http_url,
                ).forEachIndexed { index, (tab, label) ->
                    Tab(
                        selected = state.tab == tab,
                        onClick = { viewModel.setTab(tab) },
                        text = { Text(stringResource(label)) },
                    )
                }
            }

            when (state.tab) {
                AddTab.MAGNET -> {
                    OutlinedTextField(
                        value = state.magnet,
                        onValueChange = viewModel::setMagnet,
                        modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
                        placeholder = { Text(stringResource(R.string.add_hint_magnet)) },
                        singleLine = true,
                    )
                }
                AddTab.HTTP_URL -> {
                    OutlinedTextField(
                        value = state.httpUrl,
                        onValueChange = viewModel::setHttpUrl,
                        modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
                        placeholder = { Text(stringResource(R.string.add_hint_http)) },
                        singleLine = true,
                    )
                }
                AddTab.TORRENT_FILE -> {
                    OutlinedButton(
                        onClick = { viewModel.fetchMetadata() },
                        modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
                    ) {
                        Text(stringResource(R.string.add_pick_file))
                    }
                }
            }

            state.error?.let { kind ->
                val message = when (kind) {
                    "magnet" -> stringResource(R.string.add_error_invalid_magnet)
                    "url" -> stringResource(R.string.add_error_invalid_url)
                    "space" -> stringResource(R.string.add_insufficient_space)
                    else -> stringResource(R.string.error_generic)
                }
                Text(message, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            }

            if (state.fetching) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(vertical = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CircularProgressIndicator(modifier = Modifier.height(28.dp))
                    Column {
                        Text(stringResource(R.string.add_fetching), style = MaterialTheme.typography.bodyMedium)
                        Text(stringResource(R.string.add_fetching_body), style = MaterialTheme.typography.bodySmall)
                    }
                }
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) }
            }

            if (state.files.isNotEmpty()) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OutlinedButton(onClick = viewModel::selectOnlyVideos) {
                        Text(stringResource(R.string.add_select_video_only))
                    }
                    OutlinedButton(onClick = viewModel::selectAll) {
                        Text(stringResource(R.string.add_select_all))
                    }
                    OutlinedButton(onClick = viewModel::selectNone) {
                        Text(stringResource(R.string.add_select_none))
                    }
                }

                LazyColumn(modifier = Modifier.height(240.dp)) {
                    items(state.files, key = { it.index }, contentType = { "file" }) { file ->
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Checkbox(
                                checked = file.selected,
                                onCheckedChange = { viewModel.select(file.index, it) },
                            )
                            Column(modifier = Modifier.weight(1f)) {
                                Text(file.path, style = MaterialTheme.typography.bodyMedium, maxLines = 1)
                                Text(
                                    Formatters.bytes(file.sizeBytes),
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            }
                            TextButton(onClick = { viewModel.cyclePriority(file.index) }) {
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

                Text(
                    text = stringResource(R.string.add_selected_size, Formatters.bytes(state.selectedBytes)) +
                        "  •  " +
                        stringResource(R.string.add_free_space, Formatters.bytes(state.freeBytes)),
                    style = MaterialTheme.typography.bodySmall,
                    color = if (state.insufficientSpace) {
                        MaterialTheme.colorScheme.error
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                    modifier = Modifier.padding(vertical = 8.dp),
                )
                if (state.insufficientSpace) {
                    Text(
                        stringResource(R.string.add_insufficient_space),
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }

                HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))

                SegmentedChoice(
                    options = listOf(AddMode.STREAM_ONLY, AddMode.DOWNLOAD_KEEP),
                    selected = state.mode,
                    label = {
                        if (it == AddMode.STREAM_ONLY) {
                            stringResource(R.string.add_mode_stream)
                        } else {
                            stringResource(R.string.add_mode_download)
                        }
                    },
                    onSelect = viewModel::setMode,
                )

                Row(
                    modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = state.noSeed, onCheckedChange = viewModel::setNoSeed)
                        Text(stringResource(R.string.add_no_seed), style = MaterialTheme.typography.bodySmall)
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = state.sequential, onCheckedChange = viewModel::setSequential)
                        Text(stringResource(R.string.add_sequential), style = MaterialTheme.typography.bodySmall)
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    OutlinedButton(onClick = onDismiss, modifier = Modifier.weight(1f)) {
                        Text(stringResource(R.string.action_cancel))
                    }
                    Button(
                        onClick = onDismiss,
                        modifier = Modifier.weight(1f),
                        enabled = !state.insufficientSpace,
                    ) {
                        Text(stringResource(R.string.add_start))
                    }
                    FilledTonalButton(
                        onClick = {
                            val firstPlayable = state.files.firstOrNull { it.selected && it.isVideo }?.index ?: 0
                            onStreamNow("pending", firstPlayable)
                        },
                        modifier = Modifier.weight(1f),
                        enabled = state.files.isNotEmpty() && !state.insufficientSpace,
                    ) {
                        Text(stringResource(R.string.add_stream_now))
                    }
                }
            } else if (!state.fetching && state.tab != AddTab.TORRENT_FILE) {
                Button(
                    onClick = viewModel::fetchMetadata,
                    modifier = Modifier.fillMaxWidth().padding(vertical = 16.dp),
                ) {
                    Text(stringResource(R.string.add_start))
                }
            }
        }
    }
}
