package id.alirin.torrent.ui.screens.onboarding

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import id.alirin.torrent.R
import id.alirin.torrent.core.AddMode
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.ui.components.SegmentedChoice
import id.alirin.torrent.ui.components.SettingsGroup
import id.alirin.torrent.ui.components.SettingsRow
import kotlinx.coroutines.launch
import androidx.compose.runtime.rememberCoroutineScope

/** 3-step first-run flow (UI §7.1): value → default mode → permissions, 100% honest. */
@Composable
fun OnboardingScreen(
    onDone: () -> Unit,
    onOpenPermissions: () -> Unit,
) {
    var step by remember { mutableIntStateOf(0) }
    var mode by remember { mutableIntStateOf(0) }
    var quotaGiB by remember { mutableIntStateOf(4) }
    val scope = rememberCoroutineScope()

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        when (step) {
            0 -> {
                Text(
                    stringResource(R.string.onb_step1_title),
                    style = MaterialTheme.typography.headlineSmall,
                )
                Text(
                    stringResource(R.string.onb_step1_body),
                    style = MaterialTheme.typography.bodyLarge,
                )
            }
            1 -> {
                Text(
                    stringResource(R.string.onb_step2_title),
                    style = MaterialTheme.typography.headlineSmall,
                )
                Text(
                    stringResource(R.string.onb_step2_body),
                    style = MaterialTheme.typography.bodyMedium,
                )
                SettingsGroup(stringResource(R.string.settings_default_mode)) {
                    SegmentedChoice(
                        options = listOf(0, 1),
                        selected = mode,
                        label = { if (it == 0) stringResource(R.string.onb_mode_stream) else stringResource(R.string.onb_mode_download) },
                        onSelect = { mode = it },
                    )
                    SettingsRow(
                        label = stringResource(R.string.onb_cache_quota),
                        value = "$quotaGiB GiB",
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        listOf(2, 4, 8, 16).forEach { gib ->
                            OutlinedButton(onClick = { quotaGiB = gib }) { Text("$gib GiB") }
                        }
                    }
                    SettingsRow(
                        label = stringResource(R.string.onb_save_folder),
                        value = "Download/Alirin",
                    )
                }
            }
            else -> {
                Text(
                    stringResource(R.string.onb_step3_title),
                    style = MaterialTheme.typography.headlineSmall,
                )
                Text(
                    stringResource(R.string.onb_step3_body),
                    style = MaterialTheme.typography.bodyMedium,
                )
                SettingsGroup(stringResource(R.string.perm_title)) {
                    SettingsRow(stringResource(R.string.perm_notifications))
                    SettingsRow(stringResource(R.string.perm_all_files))
                    SettingsRow(stringResource(R.string.perm_battery))
                }
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (step > 0) {
                TextButton(onClick = { step-- }) {
                    Text(stringResource(R.string.onb_back))
                }
            } else {
                TextButton(onClick = onDone) {
                    Text(stringResource(R.string.onb_skip))
                }
            }
            if (step < 2) {
                Button(onClick = {
                    if (step == 1) {
                        scope.launch {
                            runCatching {
                                AppStateHolder.gateway.saveSettings(
                                    AppStateHolder.gateway.loadSettings().copy(
                                        defaultMode = if (mode == 0) AddMode.STREAM_ONLY else AddMode.DOWNLOAD_KEEP,
                                        cacheQuotaBytes = quotaGiB.toLong() * 1024 * 1024 * 1024,
                                    )
                                )
                            }
                        }
                    }
                    step++
                }) {
                    Text(stringResource(R.string.onb_next))
                }
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = onOpenPermissions) {
                        Text(stringResource(R.string.onb_grant_now))
                    }
                    Button(onClick = {
                        scope.launch {
                            runCatching {
                                AppStateHolder.gateway.saveSettings(
                                    AppStateHolder.gateway.loadSettings().copy(
                                        defaultMode = if (mode == 0) AddMode.STREAM_ONLY else AddMode.DOWNLOAD_KEEP,
                                        cacheQuotaBytes = quotaGiB.toLong() * 1024 * 1024 * 1024,
                                    )
                                )
                            }
                        }
                        onDone()
                    }) {
                        Text(stringResource(R.string.onb_done))
                    }
                }
            }
        }
    }
}
