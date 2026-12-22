package id.alirin.torrent.work

import android.content.Context
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.core.TorrentState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * Starts the foreground service when >= 1 torrent is actively transferring and stops it
 * cleanly once everything is paused/finished (UI §6.7).
 */
object ServiceController {

    private var running = false

    fun watch(scope: CoroutineScope, context: Context) {
        val appContext = context.applicationContext
        scope.launch {
            AppStateHolder.gateway.engineState.collect { state ->
                val active = state.sessions.any {
                    it.state == TorrentState.DOWNLOADING ||
                        it.state == TorrentState.STREAMING ||
                        it.state == TorrentState.SEEDING ||
                        it.state == TorrentState.CHECKING
                }
                if (active && !running) {
                    running = true
                    TorrentForegroundService.start(appContext)
                } else if (!active && running) {
                    running = false
                    TorrentForegroundService.stop(appContext)
                }
            }
        }
    }
}
