package id.alirin.torrent.core

import androidx.compose.runtime.Immutable
import kotlinx.coroutines.flow.StateFlow

/** How a torrent is stored: streaming cache that self-clears, or kept offline. */
enum class AddMode { STREAM_ONLY, DOWNLOAD_KEEP }

/** Torrent lifecycle as shown in the UI. */
enum class TorrentState { QUEUED, CHECKING, DOWNLOADING, STREAMING, SEEDING, PAUSED, ERROR }

/** Per-file selection priority (BEP-style). */
enum class FilePriority { HIGH, NORMAL, LOW, SKIP }

/** 2-bit piece status decoded from the engine's piece bitmap. */
enum class PieceState { MISSING, PRIORITY, DOWNLOADING, COMPLETE }

enum class RssMode { NOTIFY_ONLY, DOWNLOAD, STREAM_ONLY }

enum class ThemeMode { SYSTEM, LIGHT, DARK }

enum class ExternalPlayer { CHOOSER, VLC, MPV }

enum class StorageCategory { STREAM_CACHE, ACTIVE_DOWNLOADS, COMPLETED, HTTP_PARTIAL, LOGS }

@Immutable
data class AddOptions(
    val mode: AddMode = AddMode.STREAM_ONLY,
    val noSeed: Boolean = false,
    val sequential: Boolean = true,
    val selectedFiles: Set<Int> = emptySet(),
    val saveFolder: String? = null,
)

@Immutable
data class TorrentInfo(
    val id: String,
    val name: String,
    val state: TorrentState,
    val progress: Float,
    val verifiedBytes: Long,
    val totalBytes: Long,
    val downBps: Long,
    val upBps: Long,
    val peers: Int,
    val ratio: Float,
    val isPrivate: Boolean = false,
    val isStreamOnly: Boolean = false,
    val isHttp: Boolean = false,
    val etaSec: Long? = null,
    val error: String? = null,
)

@Immutable
data class TorrentFile(
    val index: Int,
    val path: String,
    val sizeBytes: Long,
    val progress: Float,
    val priority: FilePriority,
    val isPlayable: Boolean = false,
)

@Immutable
data class PeerInfo(
    val maskedAddress: String,
    val client: String,
    val progress: Float,
    val downBps: Long,
    val upBps: Long,
    val flags: String,
)

@Immutable
data class TrackerInfo(
    val url: String,
    val status: TrackerStatus,
    val seeds: Int,
    val leeches: Int,
    val error: String? = null,
    val nextAnnounceSec: Long? = null,
)

enum class TrackerStatus { ANNOUNCING, WORKING, ERROR, IDLE }

@Immutable
data class TorrentDetail(
    val info: TorrentInfo,
    val files: List<TorrentFile> = emptyList(),
    val peers: List<PeerInfo> = emptyList(),
    val trackers: List<TrackerInfo> = emptyList(),
    val pieceMap: List<PieceState> = emptyList(),
    val sequential: Boolean = true,
    val noSeed: Boolean = false,
    val shareRatioLimit: Float = 0f,
    val seedTimeLimitMin: Long = 0,
    val downCapBps: Long = 0,
    val upCapBps: Long = 0,
)

@Immutable
data class SubtitleTrack(
    val id: String,
    val label: String,
    val language: String,
    val uri: String,
)

@Immutable
data class StreamSessionInfo(
    val sessionId: String,
    val torrentId: String,
    val fileIndex: Int,
    val streamUrl: String,
    val sizeBytes: Long,
    val subtitles: List<SubtitleTrack> = emptyList(),
    val positionMs: Long = 0,
)

@Immutable
data class RssFeed(
    val id: String,
    val url: String,
    val title: String,
    val enabled: Boolean,
    val lastPolledAtMs: Long?,
    val error: String?,
    val matchedCount: Int,
    val intervalMin: Int,
    val includeRegex: String?,
    val excludeRegex: String?,
    val minBytes: Long?,
    val maxBytes: Long?,
    val folder: String?,
    val mode: RssMode,
)

@Immutable
data class NetworkStatus(
    val online: Boolean,
    val wifi: Boolean,
    val metered: Boolean,
    val dhtNodes: Int,
    val natStatus: String,
    val sqliteVersion: String,
    val engineLabel: String,
    val freeBytes: Long,
    val listenPort: Int,
    val proxy: String?,
)

@Immutable
data class LogLine(
    val timeMs: Long,
    val level: String,
    val message: String,
)

@Immutable
data class StorageBreakdown(
    val streamCacheBytes: Long,
    val activeDlBytes: Long,
    val completedBytes: Long,
    val httpPartialBytes: Long,
    val logsDbBytes: Long,
    val cacheQuotaBytes: Long,
) {
    val totalBytes: Long
        get() = streamCacheBytes + activeDlBytes + completedBytes + httpPartialBytes + logsDbBytes
}

@Immutable
data class AppSettings(
    val defaultMode: AddMode = AddMode.STREAM_ONLY,
    val wifiOnly: Boolean = true,
    val noSeedDefault: Boolean = false,
    val sequentialDefault: Boolean = true,
    val maxConcurrentTorrents: Int = 3,
    val keepScreenOnInPlayer: Boolean = true,
    val defaultPlayer: ExternalPlayer = ExternalPlayer.CHOOSER,
    val theme: ThemeMode = ThemeMode.SYSTEM,
    val pureAmoledBlack: Boolean = false,
    val dynamicColor: Boolean = true,
    val maskPeerIps: Boolean = true,
    val cacheQuotaBytes: Long = 4L * 1024 * 1024 * 1024,
)

/** Live aggregate pushed from the engine through [EngineStateStore]. */
@Immutable
data class EngineState(
    val sessions: List<TorrentInfo> = emptyList(),
    val totalDownBps: Long = 0,
    val totalUpBps: Long = 0,
    val cacheUsedBytes: Long = 0,
    val cacheQuotaBytes: Long = 4L * 1024 * 1024 * 1024,
    val offline: Boolean = true,
    val engineLabel: String = "",
)

/**
 * Clean seam between the Compose UI and the native engine (UniFFI on Android,
 * in-process torrent-core on Windows). Screens never touch UniFFI types directly.
 */
interface TorrentGateway {
    val engineState: StateFlow<EngineState>

    suspend fun coreVersion(): String

    // Sessions -------------------------------------------------------------
    suspend fun addMagnet(uri: String, options: AddOptions): String
    suspend fun addTorrentFd(fd: Int, options: AddOptions): String
    suspend fun addHttpUrl(url: String, options: AddOptions): String
    suspend fun listSessions(): List<TorrentInfo>
    suspend fun sessionDetail(id: String): TorrentDetail?
    suspend fun pause(id: String)
    suspend fun resume(id: String)
    suspend fun remove(id: String, deleteFiles: Boolean)
    suspend fun recheck(id: String)

    // Files ----------------------------------------------------------------
    suspend fun setFilePriority(id: String, fileIndex: Int, priority: FilePriority)

    // Streaming ------------------------------------------------------------
    suspend fun openStream(id: String, fileIndex: Int): StreamSessionInfo
    suspend fun closeStream(sessionId: String)
    suspend fun keepStream(id: String)
    suspend fun streamUrl(sessionId: String, external: Boolean): String
    suspend fun upsertPlaybackProgress(id: String, fileIndex: Int, positionMs: Long)
    suspend fun playbackProgress(id: String, fileIndex: Int): Long

    // Trackers -------------------------------------------------------------
    suspend fun addTracker(id: String, url: String)
    suspend fun removeTracker(id: String, url: String)
    suspend fun forceReannounce(id: String)

    // RSS ------------------------------------------------------------------
    suspend fun rssFeeds(): List<RssFeed>
    suspend fun saveRssFeed(feed: RssFeed)
    suspend fun removeRssFeed(id: String)
    suspend fun pollRss(id: String)

    // Network / diagnostics ------------------------------------------------
    suspend fun setGlobalLimits(maxDownBps: Long?, maxUpBps: Long?)
    suspend fun networkStatus(): NetworkStatus
    suspend fun recentLogs(maskIps: Boolean): List<LogLine>

    // Storage --------------------------------------------------------------
    suspend fun storageBreakdown(): StorageBreakdown
    suspend fun clearCategory(category: StorageCategory)
    suspend fun setCacheQuota(bytes: Long)

    // Settings -------------------------------------------------------------
    suspend fun loadSettings(): AppSettings
    suspend fun saveSettings(settings: AppSettings)
}
