package id.alirin.torrent.core

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/**
 * Process-wide holder for the live [TorrentGateway] and coarse transfer controls used by
 * the foreground service notification actions. Initialized once in [id.alirin.torrent.TorrentApp].
 */
object AppStateHolder {

    val appScope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    lateinit var gateway: TorrentGateway
        private set

    fun install(gateway: TorrentGateway) {
        this.gateway = gateway
    }

    fun pauseAll() {
        appScope.launch {
            gateway.listSessions().forEach { session ->
                runCatching { gateway.pause(session.id) }
            }
        }
    }

    fun resumeAll() {
        appScope.launch {
            gateway.listSessions().forEach { session ->
                runCatching { gateway.resume(session.id) }
            }
        }
    }

    fun stopAll() {
        appScope.launch {
            gateway.listSessions().forEach { session ->
                runCatching { gateway.pause(session.id) }
            }
        }
    }
}
