package id.alirin.torrent.core

import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * Preview gateway for UI development and unit tests — DEBUG SOURCE SET ONLY
 * (master prompt §10.1). It never ships in a release build and is fully removed
 * at M4 when the live UniFFI gateway goes in.
 */
class PreviewTorrentGateway : TorrentGateway {

    private val _state = MutableStateFlow(EngineState(offline = false))
    override val engineState: StateFlow<EngineState> = _state

    private val sessions = linkedMapOf<String, TorrentDetail>()

    init {
        sessions["bbb"] = TorrentDetail(
            info = TorrentInfo(
                id = "bbb",
                name = "Big.Buck.Bunny.2160p.HEVC.mkv",
                state = TorrentState.DOWNLOADING,
                progress = 0.384f,
                verifiedBytes = 1_590_000_000,
                totalBytes = 4_130_000_000,
                downBps = 13_000_000,
                upBps = 0,
                peers = 42,
                ratio = 0.0f,
                isStreamOnly = true,
                etaSec = 198,
            ),
            files = listOf(
                TorrentFile(0, "Big.Buck.Bunny.2160p.HEVC.mkv", 4_130_000_000, 0.384f, FilePriority.HIGH, isPlayable = true),
                TorrentFile(1, "subs/en.srt", 42_000, 1f, FilePriority.NORMAL),
                TorrentFile(2, "subs/id.srt", 41_000, 0.5f, FilePriority.LOW),
            ),
            trackers = listOf(
                TrackerInfo("udp://tracker.example.org:6969", TrackerStatus.WORKING, seeds = 18, leeches = 63),
                TrackerInfo("https://tracker.example.net/announce", TrackerStatus.ANNOUNCING, seeds = 0, leeches = 0),
            ),
            pieceMap = List(64) { i -> if (i < 24) PieceState.COMPLETE else if (i == 24) PieceState.DOWNLOADING else PieceState.MISSING },
        )
        sessions["ubuntu"] = TorrentDetail(
            info = TorrentInfo(
                id = "ubuntu",
                name = "Ubuntu.26.04.desktop.amd64.iso",
                state = TorrentState.SEEDING,
                progress = 1f,
                verifiedBytes = 6_330_000_000,
                totalBytes = 6_330_000_000,
                downBps = 0,
                upBps = 1_880_000,
                peers = 14,
                ratio = 0.62f,
            ),
            pieceMap = List(32) { PieceState.COMPLETE },
        )
        sessions["http1"] = TorrentDetail(
            info = TorrentInfo(
                id = "http1",
                name = "dataset-2026-12.tar.zst",
                state = TorrentState.DOWNLOADING,
                progress = 0.71f,
                verifiedBytes = 710_000_000,
                totalBytes = 1_000_000_000,
                downBps = 4_200_000,
                upBps = 0,
                peers = 0,
                ratio = 0f,
                isHttp = true,
                etaSec = 69,
            ),
        )
        sessions["paused1"] = TorrentDetail(
            info = TorrentInfo(
                id = "paused1",
                name = "documentary.1080p.x265.mp4",
                state = TorrentState.PAUSED,
                progress = 0.12f,
                verifiedBytes = 240_000_000,
                totalBytes = 2_000_000_000,
                downBps = 0,
                upBps = 0,
                peers = 0,
                ratio = 0f,
            ),
        )
        _state.value = EngineState(
            sessions = sessions.values.map { it.info },
            totalDownBps = 17_200_000,
            totalUpBps = 1_880_000,
            cacheUsedBytes = 1_500_000_000,
            offline = false,
            engineLabel = "torrent-core 0.1.0 / rqbit 0.8.12",
        )
    }

    private fun require(id: String): TorrentDetail =
        sessions[id] ?: throw InvalidInputException("unknown session")

    override suspend fun coreVersion(): String = "torrent-core 0.1.0 / rqbit 0.8.12"

    override suspend fun addMagnet(uri: String, options: AddOptions): String {
        delay(150)
        val id = "new-${sessions.size + 1}"
        sessions[id] = TorrentDetail(
            info = TorrentInfo(
                id = id,
                name = uri.substringAfterLast('=').ifBlank { "magnet download" },
                state = TorrentState.CHECKING,
                progress = 0f,
                verifiedBytes = 0,
                totalBytes = 2_500_000_000,
                downBps = 0,
                upBps = 0,
                peers = 3,
                ratio = 0f,
                isStreamOnly = options.mode == AddMode.STREAM_ONLY,
            ),
        )
        publish()
        return id
    }

    override suspend fun addTorrentFd(fd: Int, options: AddOptions): String = addMagnet("magnet:?xt=urn:btih:preview$fd", options)
    override suspend fun addHttpUrl(url: String, options: AddOptions): String = addMagnet(url, options)

    override suspend fun listSessions(): List<TorrentInfo> = sessions.values.map { it.info }

    override suspend fun sessionDetail(id: String): TorrentDetail = require(id)

    override suspend fun pause(id: String) = mutate(id) { it.copy(state = TorrentState.PAUSED, downBps = 0, upBps = 0) }
    override suspend fun resume(id: String) = mutate(id) { it.copy(state = TorrentState.DOWNLOADING, downBps = 8_000_000) }
    override suspend fun remove(id: String, deleteFiles: Boolean) {
        sessions.remove(id)
        publish()
    }

    override suspend fun recheck(id: String) = mutate(id) { it.copy(state = TorrentState.CHECKING) }

    override suspend fun setFilePriority(id: String, fileIndex: Int, priority: FilePriority) {
        val d = require(id)
        sessions[id] = d.copy(files = d.files.map { if (it.index == fileIndex) it.copy(priority = priority) else it })
    }

    override suspend fun openStream(id: String, fileIndex: Int): StreamSessionInfo {
        val d = require(id)
        val file = d.files.firstOrNull { it.index == fileIndex } ?: d.files.first()
        return StreamSessionInfo(
            sessionId = "stream-$id-$fileIndex",
            torrentId = id,
            fileIndex = fileIndex,
            streamUrl = "http://127.0.0.1:6881/stream/$id/$fileIndex",
            sizeBytes = file.sizeBytes,
            subtitles = listOf(SubtitleTrack("s0", "English", "en", "http://127.0.0.1:6881/subs/$id/en.srt")),
            positionMs = 0,
        )
    }

    override suspend fun closeStream(sessionId: String) {}
    override suspend fun keepStream(id: String) = mutate(id) { it.copy(isStreamOnly = false) }
    override suspend fun streamUrl(sessionId: String, external: Boolean): String =
        "http://127.0.0.1:6881/stream/${sessionId.removePrefix("stream-")}" + if (external) "?external=1&ttl=300" else ""

    override suspend fun upsertPlaybackProgress(id: String, fileIndex: Int, positionMs: Long) {}
    override suspend fun playbackProgress(id: String, fileIndex: Int): Long = 0

    override suspend fun addTracker(id: String, url: String) {
        val d = require(id)
        sessions[id] = d.copy(trackers = d.trackers + TrackerInfo(url, TrackerStatus.ANNOUNCING, 0, 0))
    }

    override suspend fun removeTracker(id: String, url: String) {
        val d = require(id)
        sessions[id] = d.copy(trackers = d.trackers.filterNot { it.url == url })
    }

    override suspend fun forceReannounce(id: String) = mutate(id) { it }

    override suspend fun rssFeeds(): List<RssFeed> = listOf(
        RssFeed(
            id = "rss1",
            url = "https://example.org/feed.xml",
            title = "Open movies",
            enabled = true,
            lastPolledAtMs = System.currentTimeMillis() - 600_000,
            error = null,
            matchedCount = 3,
            intervalMin = 15,
            includeRegex = "1080p|x265",
            excludeRegex = "camrip",
            minBytes = 700_000_000,
            maxBytes = 8_000_000_000,
            folder = "movies",
            mode = RssMode.NOTIFY_ONLY,
        )
    )

    override suspend fun saveRssFeed(feed: RssFeed) {}
    override suspend fun removeRssFeed(id: String) {}
    override suspend fun pollRss(id: String) {}

    override suspend fun setGlobalLimits(maxDownBps: Long?, maxUpBps: Long?) {}

    override suspend fun networkStatus(): NetworkStatus = NetworkStatus(
        online = true,
        wifi = true,
        metered = false,
        dhtNodes = 214,
        natStatus = "open (UPnP)",
        sqliteVersion = "3.54.1",
        engineLabel = "rqbit @088b5c98",
        freeBytes = 45_000_000_000,
        listenPort = 6881,
        proxy = null,
    )

    override suspend fun recentLogs(maskIps: Boolean): List<LogLine> = listOf(
        LogLine(System.currentTimeMillis() - 9_000, "INFO", "tracker announce ok (${if (maskIps) "10.0.x.x" else "10.0.0.4:6881"})"),
        LogLine(System.currentTimeMillis() - 4_000, "INFO", "piece 214 verified"),
        LogLine(System.currentTimeMillis() - 1_000, "WARN", "peer rate limited"),
    )

    override suspend fun storageBreakdown(): StorageBreakdown = StorageBreakdown(
        streamCacheBytes = 1_500_000_000,
        activeDlBytes = 2_900_000_000,
        completedBytes = 6_330_000_000,
        httpPartialBytes = 710_000_000,
        logsDbBytes = 18_000_000,
        cacheQuotaBytes = _state.value.cacheQuotaBytes,
    )

    override suspend fun clearCategory(category: StorageCategory) {}
    override suspend fun setCacheQuota(bytes: Long) {
        _state.value = _state.value.copy(cacheQuotaBytes = bytes)
    }

    override suspend fun loadSettings(): AppSettings = AppSettings()
    override suspend fun saveSettings(settings: AppSettings) {}

    private fun mutate(id: String, transform: (TorrentInfo) -> TorrentInfo) {
        val d = require(id)
        sessions[id] = d.copy(info = transform(d.info))
        publish()
    }

    private fun publish() {
        _state.value = _state.value.copy(
            sessions = sessions.values.map { it.info },
            totalDownBps = sessions.values.sumOf { it.info.downBps },
            totalUpBps = sessions.values.sumOf { it.info.upBps },
        )
    }
}
