package id.alirin.torrent.core

import android.content.Context

/**
 * Debug builds run the preview gateway so every screen is fully exercisable before
 * `core-ready-v1.0.0` (master prompt §10.1: preview lives in the debug source set only).
 */
object GatewayFactory {
    fun create(context: Context): TorrentGateway = PreviewTorrentGateway()
}
