package id.alirin.torrent.core

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** Minimal in-memory gateway for view-model unit tests. */
class FakeGateway : TorrentGateway {

    val state = MutableStateFlow(EngineState(offline = false))
    val paused = mutableListOf<String>()
    val resumed = mutableListOf<String>()
    val savedSettings = mutableListOf<AppSettings>()

    override val engineState: StateFlow<EngineState> = state

    override suspend fun coreVersion(): String = "fake"

    override suspend fun addMagnet(uri: String, options: AddOptions): String = "id-${uri.length}"
    override suspend fun addTorrentFd(fd: Int, options: AddOptions): String = "id-fd"
    override suspend fun addHttpUrl(url: String, options: AddOptions): String = "id-http"
    override suspend fun listSessions(): List<TorrentInfo> = state.value.sessions
    override suspend fun sessionDetail(id: String): TorrentDetail? =
        state.value.sessions.firstOrNull { it.id == id }?.let { TorrentDetail(it) }

    override suspend fun pause(id: String) {
        paused += id
    }

    override suspend fun resume(id: String) {
        resumed += id
    }

    override suspend fun remove(id: String, deleteFiles: Boolean) {}
    override suspend fun recheck(id: String) {}
    override suspend fun setFilePriority(id: String, fileIndex: Int, priority: FilePriority) {}
    override suspend fun openStream(id: String, fileIndex: Int): StreamSessionInfo =
        StreamSessionInfo("s", id, fileIndex, "http://127.0.0.1/s", 0)

    override suspend fun closeStream(sessionId: String) {}
    override suspend fun keepStream(id: String) {}
    override suspend fun streamUrl(sessionId: String, external: Boolean): String = "http://127.0.0.1/s"
    override suspend fun upsertPlaybackProgress(id: String, fileIndex: Int, positionMs: Long) {}
    override suspend fun playbackProgress(id: String, fileIndex: Int): Long = 0
    override suspend fun addTracker(id: String, url: String) {}
    override suspend fun removeTracker(id: String, url: String) {}
    override suspend fun forceReannounce(id: String) {}
    override suspend fun rssFeeds(): List<RssFeed> = emptyList()
    override suspend fun saveRssFeed(feed: RssFeed) {}
    override suspend fun removeRssFeed(id: String) {}
    override suspend fun pollRss(id: String) {}
    override suspend fun setGlobalLimits(maxDownBps: Long?, maxUpBps: Long?) {}
    override suspend fun networkStatus(): NetworkStatus = NetworkStatus(
        online = true, wifi = true, metered = false, dhtNodes = 0,
        natStatus = "ok", sqliteVersion = "3.54.1", engineLabel = "fake",
        freeBytes = 0, listenPort = 0, proxy = null,
    )

    override suspend fun recentLogs(maskIps: Boolean): List<LogLine> = emptyList()
    override suspend fun storageBreakdown(): StorageBreakdown = StorageBreakdown(0, 0, 0, 0, 0, 0)
    override suspend fun clearCategory(category: StorageCategory) {}
    override suspend fun setCacheQuota(bytes: Long) {}
    override suspend fun loadSettings(): AppSettings = AppSettings()
    override suspend fun saveSettings(settings: AppSettings) {
        savedSettings += settings
    }
}
