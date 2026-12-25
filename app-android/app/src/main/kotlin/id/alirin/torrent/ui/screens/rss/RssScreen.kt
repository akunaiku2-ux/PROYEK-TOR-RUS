package id.alirin.torrent.ui.screens.rss

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import id.alirin.torrent.R
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.ui.components.EmptyState

/** RSS auto-download (UI §7.7): feed list + add/edit sheet with rule validation. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RssScreen() {
    val viewModel: RssViewModel = viewModel(factory = object : androidx.lifecycle.ViewModelProvider.Factory {
        @Suppress("UNCHECKED_CAST")
        override fun <T : androidx.lifecycle.ViewModel> create(modelClass: Class<T>): T =
            RssViewModel(AppStateHolder.gateway) as T
    })
    val state by viewModel.state.collectAsState()

    Column(modifier = Modifier.fillMaxSize()) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(16.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(stringResource(R.string.rss_title), style = MaterialTheme.typography.titleLarge)
            Button(onClick = { viewModel.openForm() }) {
                Text(stringResource(R.string.rss_add_feed))
            }
        }

        if (state.feeds.isEmpty()) {
            EmptyState(
                title = stringResource(R.string.rss_title),
                body = stringResource(R.string.rss_empty),
                primaryActionLabel = stringResource(R.string.rss_add_feed),
                onPrimaryAction = { viewModel.openForm() },
            )
        } else {
            LazyColumn {
                items(state.feeds, key = { it.id }, contentType = { "feed" }) { feed ->
                    Card(modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp)) {
                        Row(
                            modifier = Modifier.padding(12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(feed.title, style = MaterialTheme.typography.titleMedium)
                                Text(
                                    stringResource(R.string.rss_matched, feed.matchedCount) +
                                        "  •  " +
                                        stringResource(R.string.rss_last_polled, feed.lastPolledAtMs?.toString() ?: "—"),
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            }
                            Switch(checked = feed.enabled, onCheckedChange = null)
                            TextButton(onClick = { viewModel.pollNow(feed.id) }) {
                                Text(stringResource(R.string.rss_poll_now))
                            }
                            TextButton(onClick = { viewModel.openForm(feed) }) {
                                Text(stringResource(R.string.rss_edit_feed))
                            }
                        }
                    }
                }
            }
        }
    }

    state.form?.let { form ->
        ModalBottomSheet(onDismissRequest = viewModel::closeForm) {
            Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    if (form.id.isBlank()) stringResource(R.string.rss_add_feed) else stringResource(R.string.rss_edit_feed),
                    style = MaterialTheme.typography.titleLarge,
                )
                OutlinedTextField(
                    value = form.url,
                    onValueChange = { viewModel.updateForm(form.copy(url = it)) },
                    label = { Text(stringResource(R.string.rss_url)) },
                    modifier = Modifier.fillMaxWidth(),
                    singleLine = true,
                )
                OutlinedTextField(
                    value = form.title,
                    onValueChange = { viewModel.updateForm(form.copy(title = it)) },
                    label = { Text(stringResource(R.string.rss_name)) },
                    modifier = Modifier.fillMaxWidth(),
                    singleLine = true,
                )
                OutlinedTextField(
                    value = form.intervalMin.toString(),
                    onValueChange = { viewModel.updateForm(form.copy(intervalMin = it.toIntOrNull() ?: 0)) },
                    label = { Text(stringResource(R.string.rss_interval)) },
                    modifier = Modifier.fillMaxWidth(),
                    singleLine = true,
                )
                OutlinedTextField(
                    value = form.includeRegex,
                    onValueChange = { viewModel.updateForm(form.copy(includeRegex = it)) },
                    label = { Text(stringResource(R.string.rss_regex_include)) },
                    modifier = Modifier.fillMaxWidth(),
                    singleLine = true,
                )
                OutlinedTextField(
                    value = form.excludeRegex,
                    onValueChange = { viewModel.updateForm(form.copy(excludeRegex = it)) },
                    label = { Text(stringResource(R.string.rss_regex_exclude)) },
                    modifier = Modifier.fillMaxWidth(),
                    singleLine = true,
                )
                state.error?.let { key ->
                    Text(
                        when (key) {
                            RssViewModel.ERROR_REGEX -> stringResource(R.string.rss_error_invalid_regex)
                            RssViewModel.ERROR_INTERVAL -> stringResource(R.string.rss_error_interval)
                            else -> stringResource(R.string.add_error_invalid_url)
                        },
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    OutlinedButton(onClick = viewModel::closeForm, modifier = Modifier.weight(1f)) {
                        Text(stringResource(R.string.action_cancel))
                    }
                    Button(onClick = viewModel::saveForm, modifier = Modifier.weight(1f)) {
                        Text(stringResource(R.string.action_save))
                    }
                }
            }
        }
    }
}
