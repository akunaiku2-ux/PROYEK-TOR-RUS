package id.alirin.torrent.platform

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri

/**
 * Launches VLC / MPV / MX Player / system chooser with a loopback TTL URL
 * (ADR-0101 parity on Windows; DTS/EAC3 fallback path on Android).
 * Pure helpers are unit-tested without Android classes.
 */
object ExternalPlayerLauncher {

    const val VLC_PACKAGE = "org.videolan.android"
    const val MPV_PACKAGE = "is.xyz.mpv"
    const val MX_PACKAGE = "com.mxtech.videoplayer.ad"

    /** A stream URL must point at the loopback streaming server before we hand it out. */
    fun isSafeLoopbackUrl(url: String): Boolean {
        // Pure JVM parsing so the loopback rule is unit-testable (§12).
        val parsed = runCatching { java.net.URI(url) }.getOrNull() ?: return false
        val scheme = parsed.scheme?.lowercase() ?: return false
        if (scheme != "http" && scheme != "https") return false
        val host = parsed.host?.lowercase() ?: return false
        return host == "127.0.0.1" || host == "localhost" || host == "::1"
    }

    /** Builds the TTL-limited external URL (external=true keeps the token short-lived). */
    fun externalUrl(base: String, ttlSec: Int = 300): String {
        val sep = if ('?' in base) '&' else '?'
        return "$base${sep}external=1&ttl=$ttlSec"
    }

    /** Pure fallback order: VLC → MPV → MX → system chooser (§12). */
    fun fallbackOrder(): List<String> = listOf(VLC_PACKAGE, MPV_PACKAGE, MX_PACKAGE, "chooser")

    /** Resolves the first installed candidate, falling back to the system chooser. */
    fun resolveFallback(installed: Set<String>): String =
        fallbackOrder().firstOrNull { it == "chooser" || it in installed } ?: "chooser"

    fun installedPlayers(context: Context): List<String> {
        fun installed(pkg: String): Boolean = runCatching {
            context.packageManager.getPackageInfo(pkg, 0)
            true
        }.getOrDefault(false)
        return listOf(VLC_PACKAGE, MPV_PACKAGE, MX_PACKAGE).filter(::installed)
    }

    fun launch(context: Context, url: String, playerPackage: String? = null): Boolean {
        if (!isSafeLoopbackUrl(url)) return false
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(Uri.parse(url), "video/*")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            if (playerPackage != null && playerPackage != "chooser") setPackage(playerPackage)
        }
        return runCatching {
            if (intent.resolveActivity(context.packageManager) != null) {
                context.startActivity(intent)
                true
            } else {
                false
            }
        }.getOrDefault(false)
    }

    fun chooser(context: Context, url: String): Boolean {
        if (!isSafeLoopbackUrl(url)) return false
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(Uri.parse(url), "video/*")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        val chooser = Intent.createChooser(intent, null)
        return runCatching {
            context.startActivity(chooser)
            true
        }.getOrDefault(false)
    }

    fun hasAnyPlayer(context: Context): Boolean =
        installedPlayers(context).isNotEmpty() ||
            context.packageManager.resolveActivity(
                Intent(Intent.ACTION_VIEW).setDataAndType(Uri.parse("http://127.0.0.1/"), "video/*"),
                PackageManager.MATCH_DEFAULT_ONLY,
            ) != null
}
