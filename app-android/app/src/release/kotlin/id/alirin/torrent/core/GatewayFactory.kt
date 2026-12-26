package id.alirin.torrent.core

import android.content.Context

/** Release builds always use the production gateway — the preview never ships. */
object GatewayFactory {
    fun create(context: Context): TorrentGateway = UniFFITorrentGateway(context)
}
