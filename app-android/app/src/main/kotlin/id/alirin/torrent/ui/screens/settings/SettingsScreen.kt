package id.alirin.torrent.ui.screens.settings

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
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
import id.alirin.torrent.core.AddMode
import id.alirin.torrent.core.AppSettings
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.core.ExternalPlayer
import id.alirin.torrent.core.ThemeMode
import id.alirin.torrent.ui.components.SegmentedChoice
import id.alirin.torrent.ui.components.SettingsGroup
import id.alirin.torrent.ui.components.SettingsRow

/** Settings (UI §7.11): behavior, appearance, privacy & data, about. */
@Composable
fun SettingsScreen(
    onOpenNetwork: () -> Unit,
    onOpenPermissions: () -> Unit,
) {
    val gateway = AppStateHolder.gateway
    var settings by remember { mutableStateOf(AppSettings()) }

    LaunchedEffect(Unit) {
        settings = runCatching { gateway.loadSettings() }.getOrDefault(AppSettings())
    }

    fun update(transform: (AppSettings) -> AppSettings) {
        settings = transform(settings)
        kotlinx.coroutines.runBlocking {
            runCatching { gateway.saveSettings(settings) }
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(vertical = 12.dp),
    ) {
        SettingsGroup(stringResource(R.string.settings_behavior)) {
            SegmentedChoice(
                options = listOf(AddMode.STREAM_ONLY, AddMode.DOWNLOAD_KEEP),
                selected = settings.defaultMode,
                label = {
                    if (it == AddMode.STREAM_ONLY) {
                        stringResource(R.string.add_mode_stream)
                    } else {
                        stringResource(R.string.add_mode_download)
                    }
                },
                onSelect = { mode -> update { it.copy(defaultMode = mode) } },
            )
            SettingsRow(
                label = stringResource(R.string.settings_wifi_only),
                trailing = {
                    Switch(
                        checked = settings.wifiOnly,
                        onCheckedChange = { v -> update { it.copy(wifiOnly = v) } },
                    )
                },
            )
            SettingsRow(
                label = stringResource(R.string.settings_no_seed),
                trailing = {
                    Switch(
                        checked = settings.noSeedDefault,
                        onCheckedChange = { v -> update { it.copy(noSeedDefault = v) } },
                    )
                },
            )
            SettingsRow(
                label = stringResource(R.string.settings_sequential),
                trailing = {
                    Switch(
                        checked = settings.sequentialDefault,
                        onCheckedChange = { v -> update { it.copy(sequentialDefault = v) } },
                    )
                },
            )
            SettingsRow(
                label = stringResource(R.string.settings_max_concurrent),
                value = settings.maxConcurrentTorrents.toString(),
            )
            SettingsRow(
                label = stringResource(R.string.settings_keep_screen_on),
                trailing = {
                    Switch(
                        checked = settings.keepScreenOnInPlayer,
                        onCheckedChange = { v -> update { it.copy(keepScreenOnInPlayer = v) } },
                    )
                },
            )
            SegmentedChoice(
                options = listOf(ExternalPlayer.CHOOSER, ExternalPlayer.VLC, ExternalPlayer.MPV),
                selected = settings.defaultPlayer,
                label = {
                    when (it) {
                        ExternalPlayer.CHOOSER -> stringResource(R.string.settings_player_chooser)
                        ExternalPlayer.VLC -> stringResource(R.string.settings_player_vlc)
                        ExternalPlayer.MPV -> stringResource(R.string.settings_player_mpv)
                    }
                },
                onSelect = { p -> update { it.copy(defaultPlayer = p) } },
            )
        }

        SettingsGroup(stringResource(R.string.settings_appearance)) {
            SegmentedChoice(
                options = listOf(ThemeMode.SYSTEM, ThemeMode.LIGHT, ThemeMode.DARK),
                selected = settings.theme,
                label = {
                    when (it) {
                        ThemeMode.SYSTEM -> stringResource(R.string.settings_theme_system)
                        ThemeMode.LIGHT -> stringResource(R.string.settings_theme_light)
                        ThemeMode.DARK -> stringResource(R.string.settings_theme_dark)
                    }
                },
                onSelect = { t -> update { it.copy(theme = t) } },
            )
            SettingsRow(
                label = stringResource(R.string.settings_amoled),
                trailing = {
                    Switch(
                        checked = settings.pureAmoledBlack,
                        onCheckedChange = { v -> update { it.copy(pureAmoledBlack = v) } },
                    )
                },
            )
            SettingsRow(
                label = stringResource(R.string.settings_dynamic_color),
                trailing = {
                    Switch(
                        checked = settings.dynamicColor,
                        onCheckedChange = { v -> update { it.copy(dynamicColor = v) } },
                    )
                },
            )
            SettingsRow(
                label = stringResource(R.string.settings_language),
                value = stringResource(R.string.settings_theme_system),
            )
        }

        SettingsGroup(stringResource(R.string.settings_privacy)) {
            SettingsRow(
                label = stringResource(R.string.settings_mask_ips),
                trailing = {
                    Switch(
                        checked = settings.maskPeerIps,
                        onCheckedChange = { v -> update { it.copy(maskPeerIps = v) } },
                    )
                },
            )
            SettingsRow(
                label = stringResource(R.string.settings_export_config),
                trailing = {
                    TextButton(onClick = { }) { Text(stringResource(R.string.action_save)) }
                },
            )
            SettingsRow(
                label = stringResource(R.string.settings_import_config),
                trailing = {
                    TextButton(onClick = { }) { Text(stringResource(R.string.action_open)) }
                },
            )
            SettingsRow(
                label = stringResource(R.string.settings_clear_history),
                trailing = {
                    TextButton(onClick = { }) { Text(stringResource(R.string.action_delete)) }
                },
            )
        }

        SettingsGroup(stringResource(R.string.settings_about)) {
            SettingsRow(label = stringResource(R.string.app_name), value = "1.0.0")
            SettingsRow(label = stringResource(R.string.settings_about_abi))
            SettingsRow(label = stringResource(R.string.settings_about_16kb))
            SettingsRow(
                label = stringResource(R.string.settings_licenses),
                trailing = {
                    TextButton(onClick = { }) { Text(stringResource(R.string.action_open)) }
                },
            )
            SettingsRow(
                label = stringResource(R.string.network_title),
                trailing = {
                    TextButton(onClick = onOpenNetwork) { Text(stringResource(R.string.action_open)) }
                },
            )
            SettingsRow(
                label = stringResource(R.string.perm_title),
                trailing = {
                    TextButton(onClick = onOpenPermissions) { Text(stringResource(R.string.action_open)) }
                },
            )
        }

        Text(
            stringResource(R.string.tagline),
            style = MaterialTheme.typography.bodySmall,
            modifier = Modifier.padding(20.dp),
        )
    }
}
