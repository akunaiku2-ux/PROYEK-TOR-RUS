package id.alirin.torrent.ui.screens.network

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import id.alirin.torrent.R
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.core.Formatters
import id.alirin.torrent.core.NetworkStatus
import id.alirin.torrent.ui.components.SettingsGroup
import id.alirin.torrent.ui.components.SettingsRow

/** Network diagnostics (UI §7.9): live limits, proxy, protocol toggles, redacted log. */
@Composable
fun NetworkDiagScreen() {
    val gateway = AppStateHolder.gateway
    var status by remember { mutableStateOf<NetworkStatus?>(null) }
    var maxDlMbps by remember { mutableFloatStateOf(0f) }
    var maxUlMbps by remember { mutableFloatStateOf(0f) }
    var proxy by remember { mutableStateOf("off") }
    var maskIps by remember { mutableStateOf(true) }
    var logs by remember { mutableStateOf(listOf<String>()) }
    val toggles = remember {
        mutableMapOf(
            "dht" to true, "pex" to true, "lsd" to true,
            "upnp" to true, "utp" to false, "webseeds" to true,
        )
    }

    LaunchedEffect(Unit) {
        status = runCatching { gateway.networkStatus() }.getOrNull()
        logs = runCatching { gateway.recentLogs(maskIps).map { "${it.level}: ${it.message}" } }.getOrDefault(emptyList())
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            stringResource(R.string.network_title),
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(horizontal = 20.dp),
        )

        SettingsGroup(stringResource(R.string.network_global_dl)) {
            SettingsRow(
                label = stringResource(R.string.network_global_dl),
                value = if (maxDlMbps <= 0f) "∞" else "${maxDlMbps.toInt()} MiB/s",
            )
            Slider(
                value = maxDlMbps,
                onValueChange = { maxDlMbps = it },
                valueRange = 0f..100f,
                modifier = Modifier.padding(horizontal = 20.dp),
            )
            SettingsRow(
                label = stringResource(R.string.network_global_ul),
                value = if (maxUlMbps <= 0f) "∞" else "${maxUlMbps.toInt()} MiB/s",
            )
            Slider(
                value = maxUlMbps,
                onValueChange = { maxUlMbps = it },
                valueRange = 0f..100f,
                modifier = Modifier.padding(horizontal = 20.dp),
            )
        }

        SettingsGroup(stringResource(R.string.network_proxy)) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                listOf(
                    "off" to R.string.network_proxy_off,
                    "socks5" to R.string.network_proxy_socks5,
                    "socks5h" to R.string.network_proxy_socks5h,
                    "http" to R.string.network_proxy_http,
                ).forEach { (value, label) ->
                    FilterChip(
                        selected = proxy == value,
                        onClick = { proxy = value },
                        label = { Text(stringResource(label)) },
                    )
                }
            }
            OutlinedButton(
                onClick = { },
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
            ) {
                Text(stringResource(R.string.network_test_proxy))
            }
        }

        SettingsGroup(stringResource(R.string.network_status_dht_nodes, status?.dhtNodes ?: 0)) {
            listOf(
                "dht" to R.string.network_dht,
                "pex" to R.string.network_pex,
                "lsd" to R.string.network_lsd,
                "upnp" to R.string.network_upnp,
                "utp" to R.string.network_utp,
                "webseeds" to R.string.network_webseeds,
            ).forEach { (key, label) ->
                SettingsRow(
                    label = stringResource(label),
                    trailing = {
                        Switch(
                            checked = toggles[key] == true,
                            onCheckedChange = { toggles[key] = it },
                        )
                    },
                )
            }
            status?.let { s ->
                SettingsRow(stringResource(R.string.network_status_nat, s.natStatus))
                SettingsRow(stringResource(R.string.network_status_sqlite, s.sqliteVersion))
                SettingsRow(stringResource(R.string.network_status_rqbit, s.engineLabel))
                SettingsRow(stringResource(R.string.network_status_free, Formatters.bytes(s.freeBytes)))
            }
        }

        SettingsGroup(stringResource(R.string.network_logs)) {
            SettingsRow(
                label = stringResource(R.string.network_mask_ips),
                trailing = {
                    Switch(checked = maskIps, onCheckedChange = { maskIps = it })
                },
            )
            logs.forEach { line ->
                Text(
                    line,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 2.dp),
                )
            }
            Row(
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedButton(onClick = { }) { Text(stringResource(R.string.network_copy_log)) }
                OutlinedButton(onClick = { }) { Text(stringResource(R.string.network_share_log)) }
            }
        }
    }
}
