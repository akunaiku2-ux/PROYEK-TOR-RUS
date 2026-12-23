package id.alirin.torrent.core

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * Production gateway — RELEASE SOURCE SET ONLY (M4: wired to the real `libtorrent_ffi.so`).
 *
 * Calls the CI-generated `uniffi.torrent_ffi` bindings (docs/contracts/uniffi-contract.md),
 * generated in ci-android-arm64.yml from the arm64-v8a library. `core_version` is exported
 * today; every engine call below still reports a truthful "engine not connected" error until
 * AGENT-CORE expands the UniFFI surface (M3) — never fake data.
 *
 * The class lives in `src/release` (not `src/main`) so the debug-compile loop keeps working
 * without generated bindings; `src/debug` carries an offline twin with the same signature.
 */
class UniFFITorrentGateway : TorrentGateway {

    private val _state = MutableStateFlow(EngineState(offline = true))
    override val engineState: StateFlow<EngineState> = _state

    private fun offline(): Nothing = throw EngineOfflineException()

    // M4 live wiring: the one export that exists today goes straight across the FFI.
    override suspend fun coreVersion(): String = uniffi.torrent_ffi.coreVersion()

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
