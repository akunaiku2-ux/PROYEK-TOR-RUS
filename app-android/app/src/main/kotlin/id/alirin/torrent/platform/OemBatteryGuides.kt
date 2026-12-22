package id.alirin.torrent.platform

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings

/** OEM-specific battery restriction guides (HyperOS / ColorOS / Funtouch / One UI). */
object OemBatteryGuides {

    data class Guide(val id: String, val steps: List<String>)

    fun guideFor(manufacturer: String): Guide = when (manufacturer.lowercase()) {
        "xiaomi", "redmi", "poco" -> Guide(
            "xiaomi",
            listOf(
                "Settings → Apps → Manage apps → Alirin → Battery saver → No restrictions",
                "Settings → Battery → Battery saver → turn off for Alirin",
                "Enable Autostart so the service survives reboots",
            )
        )
        "oppo", "realme" -> Guide(
            "oppo",
            listOf(
                "Settings → Battery → More settings → allow Alirin to run in background",
                "Settings → Apps → Alirin → Battery → Allow auto-launch",
            )
        )
        "vivo" -> Guide(
            "vivo",
            listOf(
                "Settings → Battery → Background power consumption → Alirin → High background power",
                "Settings → Apps → Alirin → Allow auto-start",
            )
        )
        "samsung" -> Guide(
            "samsung",
            listOf(
                "Settings → Battery → Background usage limits → add Alirin to Never sleeping apps",
                "Device care → Battery → uncheck Put unused apps to sleep",
            )
        )
        else -> Guide(
            "generic",
            listOf(
                "Disable battery optimization for Alirin",
                "Allow background activity for Alirin",
            )
        )
    }

    /** Opens the app-specific settings page so the user can apply the guide. */
    fun openAppSettings(context: Context) {
        val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
            data = Uri.parse("package:${context.packageName}")
        }
        runCatching { context.startActivity(intent) }
    }
}
