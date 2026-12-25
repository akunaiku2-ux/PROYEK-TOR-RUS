package id.alirin.torrent.ui.screens.home

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import id.alirin.torrent.core.TorrentGateway
import id.alirin.torrent.core.TorrentInfo
import id.alirin.torrent.core.TorrentState
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

enum class HomeFilter { ALL, DOWNLOADING, STREAMING, SEEDING, PAUSED, HTTP }

@Immutable
data class HomeUiState(
    val filter: HomeFilter = HomeFilter.ALL,
    val search: String = "",
    val torrents: List<TorrentInfo> = emptyList(),
    val clipboardMagnet: String? = null,
    val loading: Boolean = true,
)

/**
 * Home list state: filter chips, search, clipboard magnet detection.
 * Pure filter logic lives in [applyFilter] for unit tests.
 */
class HomeViewModel(
    private val gateway: TorrentGateway,
) : ViewModel() {

    private val _state = MutableStateFlow(HomeUiState())
    val state: StateFlow<HomeUiState> = _state.asStateFlow()

    init {
        viewModelScope.launch {
            gateway.engineState.collect { engine ->
                _state.value = _state.value.copy(
                    torrents = applyFilter(engine.sessions, _state.value.filter, _state.value.search),
                    loading = false,
                )
            }
        }
    }

    fun setFilter(filter: HomeFilter) {
        _state.value = _state.value.copy(
            filter = filter,
            torrents = applyFilter(_state.value.torrents, filter, _state.value.search),
        )
    }

    fun setSearch(query: String) {
        _state.value = _state.value.copy(
            search = query,
            torrents = applyFilter(_state.value.torrents, _state.value.filter, query),
        )
    }

    /** Sets the clipboard magnet pill when the clipboard holds a magnet link. */
    fun onClipboardChanged(text: String?) {
        val magnet = detectMagnet(text)
        _state.value = _state.value.copy(clipboardMagnet = magnet)
    }

    fun dismissClipboard() {
        _state.value = _state.value.copy(clipboardMagnet = null)
    }

    fun togglePause(torrent: TorrentInfo) {
        viewModelScope.launch {
            runCatching {
                if (torrent.state == TorrentState.PAUSED) gateway.resume(torrent.id)
                else gateway.pause(torrent.id)
            }
        }
    }

    companion object {
        /** Filters must match the Home chips exactly (unit-tested). */
        fun applyFilter(torrents: List<TorrentInfo>, filter: HomeFilter, search: String): List<TorrentInfo> {
            val byChip = when (filter) {
                HomeFilter.ALL -> torrents
                HomeFilter.DOWNLOADING -> torrents.filter { it.state == TorrentState.DOWNLOADING }
                HomeFilter.STREAMING -> torrents.filter { it.state == TorrentState.STREAMING }
                HomeFilter.SEEDING -> torrents.filter { it.state == TorrentState.SEEDING }
                HomeFilter.PAUSED -> torrents.filter { it.state == TorrentState.PAUSED }
                HomeFilter.HTTP -> torrents.filter { it.isHttp }
            }
            val query = search.trim()
            return if (query.isEmpty()) byChip
            else byChip.filter { it.name.contains(query, ignoreCase = true) }
        }

        /** Clipboard smart banner: only exact magnet URIs trigger the pill. */
        fun detectMagnet(text: String?): String? {
            val trimmed = text?.trim() ?: return null
            return if (isMagnetUri(trimmed)) trimmed else null
        }

        fun isMagnetUri(text: String): Boolean {
            if (!text.startsWith("magnet:?")) return false
            val lower = text.lowercase()
            return lower.contains("xt=urn:btih:") || lower.contains("xt=urn:btmh:")
        }
    }
}
