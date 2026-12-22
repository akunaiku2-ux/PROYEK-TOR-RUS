package id.alirin.torrent.core

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * Debug twin of the release [UniFFITorrentGateway] (which lives in `src/release` and will call
 * the generated `uniffi.torrent_ffi` bindings at M4).
 *
 * Debug builds instantiate [PreviewTorrentGateway] via [GatewayFactory]; this offline twin only
 * exists so the class name resolves in the debug variant (and its unit tests) without the
 * CI-generated UniFFI sources. Behaviour matches the pre-M4 release facade: a truthful
 * "engine not connected" error, never fake data.
 */
class UniFFITorrentGateway : TorrentGateway {

    private val _state = MutableStateFlow(EngineState(offline = true))
    override val engineState: StateFlow<EngineState> = _state

    private fun offline(): Nothing = throw EngineOfflineException()

    override suspend fun coreVersion(): String = "unavailable (core-ready pending)"

    override suspend fun addMagnet(uri: String, options: AddOptions): String = offline()
    override suspend fun addTorrentFd(fd: Int, options: AddOptions): String = offline()
    override suspend fun addHttpUrl(url: String, options: AddOptions): String = offline()
    override suspend fun listSessions(): List<TorrentInfo> = emptyList()
    override suspend fun sessionDetail(id: String): TorrentDetail? = null
    override suspend fun pause(id: String) = offline()
    override suspend fun resume(id: String) = offline()
    override suspend fun remove(id: String, deleteFiles: Boolean) = offline()
    override suspend fun recheck(id: String) = offline()
    override suspend fun setFilePriority(id: String, fileIndex: Int, priority: FilePriority) = offline()
    override suspend fun openStream(id: String, fileIndex: Int): StreamSessionInfo = offline()
    override suspend fun closeStream(sessionId: String) = offline()
    override suspend fun keepStream(id: String) = offline()
    override suspend fun streamUrl(sessionId: String, external: Boolean): String = offline()
    override suspend fun upsertPlaybackProgress(id: String, fileIndex: Int, positionMs: Long) = offline()
    override suspend fun playbackProgress(id: String, fileIndex: Int): Long = 0L
    override suspend fun addTracker(id: String, url: String) = offline()
    override suspend fun removeTracker(id: String, url: String) = offline()
    override suspend fun forceReannounce(id: String) = offline()
    override suspend fun rssFeeds(): List<RssFeed> = emptyList()
    override suspend fun saveRssFeed(feed: RssFeed) = offline()
    override suspend fun removeRssFeed(id: String) = offline()
    override suspend fun pollRss(id: String) = offline()
    override suspend fun setGlobalLimits(maxDownBps: Long?, maxUpBps: Long?) = offline()
    override suspend fun networkStatus(): NetworkStatus =
        NetworkStatus(
            online = false,
            wifi = false,
            metered = false,
            dhtNodes = 0,
            natStatus = "unknown",
            sqliteVersion = "unknown",
            engineLabel = "pending core-ready-v1.0.0",
            freeBytes = 0,
            listenPort = 0,
            proxy = null,
        )
    override suspend fun recentLogs(maskIps: Boolean): List<LogLine> = emptyList()
    override suspend fun storageBreakdown(): StorageBreakdown =
        StorageBreakdown(0, 0, 0, 0, 0, _state.value.cacheQuotaBytes)
    override suspend fun clearCategory(category: StorageCategory) = offline()
    override suspend fun setCacheQuota(bytes: Long) {
        _state.value = _state.value.copy(cacheQuotaBytes = bytes)
    }
    override suspend fun loadSettings(): AppSettings = AppSettings()
    override suspend fun saveSettings(settings: AppSettings) = offline()
}
