package id.alirin.torrent.ui.screens.permissions

import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material3.Card
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import id.alirin.torrent.R
import id.alirin.torrent.platform.OemBatteryGuides
import id.alirin.torrent.platform.PermissionsHelper

/** Permissions center (UI §7.10): status cards + OEM battery guides. */
@Composable
fun PermissionsScreen(onBack: () -> Unit) {
    val context = LocalContext.current
    var refresh by remember { mutableStateOf(0) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = onBack) {
                Icon(Icons.Filled.ArrowBack, contentDescription = stringResource(R.string.action_close))
            }
            Text(stringResource(R.string.perm_title), style = MaterialTheme.typography.titleLarge)
        }

        @Suppress("UNUSED_EXPRESSION")
        refresh

        PermissionCard(
            title = stringResource(R.string.perm_notifications),
            granted = PermissionsHelper.notificationsGranted(context),
            body = stringResource(R.string.onb_step3_body),
            onGrant = { PermissionsHelper.openNotificationSettings(context) },
        )
        PermissionCard(
            title = stringResource(R.string.perm_media),
            granted = PermissionsHelper.mediaStorageGranted(context),
            body = stringResource(R.string.perm_all_files_body),
            onGrant = { },
        )
        PermissionCard(
            title = stringResource(R.string.perm_all_files),
            granted = PermissionsHelper.allFilesGranted(context),
            body = stringResource(R.string.perm_all_files_body),
            onGrant = { PermissionsHelper.openAllFilesSettings(context) },
        )
        PermissionCard(
            title = stringResource(R.string.perm_battery),
            granted = PermissionsHelper.batteryUnrestricted(context),
            body = stringResource(R.string.perm_battery_body),
            onGrant = { PermissionsHelper.openBatterySettings(context) },
        )

        val guide = OemBatteryGuides.guideFor(Build.MANUFACTURER)
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(stringResource(R.string.perm_oem_guide), style = MaterialTheme.typography.titleMedium)
                guide.steps.forEach { step ->
                    Text("• $step", style = MaterialTheme.typography.bodySmall)
                }
                TextButton(onClick = { OemBatteryGuides.openAppSettings(context) }) {
                    Text(stringResource(R.string.perm_grant))
                }
            }
        }

        OutlinedButton(onClick = { refresh++ }, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.action_recheck))
        }
    }
}

@Composable
private fun PermissionCard(
    title: String,
    granted: Boolean,
    body: String,
    onGrant: () -> Unit,
) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                Text(
                    if (granted) stringResource(R.string.perm_granted) else stringResource(R.string.perm_not_granted),
                    style = MaterialTheme.typography.bodySmall,
                    color = if (granted) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
                )
                Text(body, style = MaterialTheme.typography.bodySmall)
            }
            if (!granted) {
                OutlinedButton(onClick = onGrant) {
                    Text(stringResource(R.string.perm_grant))
                }
            }
        }
    }
}
