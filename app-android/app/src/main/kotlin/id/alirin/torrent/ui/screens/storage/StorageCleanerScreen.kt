package id.alirin.torrent.ui.screens.storage

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import id.alirin.torrent.R
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.core.Formatters
import id.alirin.torrent.core.StorageBreakdown
import id.alirin.torrent.core.StorageCategory
import id.alirin.torrent.ui.components.DiskBudgetBar
import id.alirin.torrent.ui.components.SettingsGroup
import id.alirin.torrent.ui.components.SettingsRow

/** Storage cleaner (UI §7.8): segmented budget bar + LRU cache quota + per-category clear. */
@Composable
fun StorageCleanerScreen() {
    val gateway = AppStateHolder.gateway
    var breakdown by remember { mutableStateOf<StorageBreakdown?>(null) }
    var quotaGiB by remember { mutableFloatStateOf(4f) }
    var confirmCategory by remember { mutableStateOf<StorageCategory?>(null) }

    LaunchedEffect(Unit) {
        breakdown = runCatching { gateway.storageBreakdown() }.getOrNull()
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            stringResource(R.string.storage_title),
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(horizontal = 20.dp),
        )

        breakdown?.let { b ->
            DiskBudgetBar(breakdown = b, modifier = Modifier.padding(horizontal = 20.dp, vertical = 12.dp))
            Column(modifier = Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(stringResource(R.string.storage_stream_cache), style = MaterialTheme.typography.bodySmall)
                    Text(Formatters.bytes(b.streamCacheBytes), style = MaterialTheme.typography.bodySmall)
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(stringResource(R.string.storage_active), style = MaterialTheme.typography.bodySmall)
                    Text(Formatters.bytes(b.activeDlBytes), style = MaterialTheme.typography.bodySmall)
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(stringResource(R.string.storage_completed), style = MaterialTheme.typography.bodySmall)
                    Text(Formatters.bytes(b.completedBytes), style = MaterialTheme.typography.bodySmall)
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(stringResource(R.string.storage_http_partial), style = MaterialTheme.typography.bodySmall)
                    Text(Formatters.bytes(b.httpPartialBytes), style = MaterialTheme.typography.bodySmall)
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(stringResource(R.string.storage_logs), style = MaterialTheme.typography.bodySmall)
                    Text(Formatters.bytes(b.logsDbBytes), style = MaterialTheme.typography.bodySmall)
                }
            }

            SettingsGroup(stringResource(R.string.storage_quota)) {
                SettingsRow(
                    label = stringResource(R.string.storage_quota),
                    value = "${quotaGiB.toInt()} GiB",
                )
                Slider(
                    value = quotaGiB,
                    onValueChange = { quotaGiB = it },
                    valueRange = 0.5f..32f,
                    modifier = Modifier.padding(horizontal = 20.dp),
                )
                Text(
                    stringResource(
                        R.string.storage_usage,
                        Formatters.bytes(b.streamCacheBytes),
                        Formatters.bytes((quotaGiB * 1024 * 1024 * 1024).toLong()),
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
                )
                listOf(
                    StorageCategory.STREAM_CACHE to R.string.storage_stream_cache,
                    StorageCategory.ACTIVE_DOWNLOADS to R.string.storage_active,
                    StorageCategory.COMPLETED to R.string.storage_completed,
                    StorageCategory.HTTP_PARTIAL to R.string.storage_http_partial,
                    StorageCategory.LOGS to R.string.storage_logs,
                ).forEach { (category, label) ->
                    SettingsRow(
                        label = stringResource(label),
                        trailing = {
                            OutlinedButton(onClick = { confirmCategory = category }) {
                                Text(stringResource(R.string.storage_clear))
                            }
                        },
                    )
                }
            }
        }
    }

    confirmCategory?.let { category ->
        AlertDialog(
            onDismissRequest = { confirmCategory = null },
            title = { Text(stringResource(R.string.storage_clear_title, category.name)) },
            text = { Text(stringResource(R.string.storage_clear_body)) },
            confirmButton = {
                TextButton(onClick = {
                    runCatching {
                        kotlinx.coroutines.runBlocking { gateway.clearCategory(category) }
                    }
                    confirmCategory = null
                }) {
                    Text(stringResource(R.string.storage_clear))
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmCategory = null }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }
}
