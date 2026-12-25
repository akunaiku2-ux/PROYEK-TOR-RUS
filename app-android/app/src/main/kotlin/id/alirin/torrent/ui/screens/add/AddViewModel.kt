package id.alirin.torrent.ui.screens.add

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import id.alirin.torrent.core.AddMode
import id.alirin.torrent.core.AddOptions
import id.alirin.torrent.core.FilePriority
import id.alirin.torrent.core.InvalidInputException
import id.alirin.torrent.core.StorageException
import id.alirin.torrent.core.TorrentGateway
import id.alirin.torrent.ui.screens.home.HomeViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

enum class AddTab { MAGNET, TORRENT_FILE, HTTP_URL }

@Immutable
data class SelectableFile(
    val index: Int,
    val path: String,
    val sizeBytes: Long,
    val isVideo: Boolean,
    val selected: Boolean,
    val priority: FilePriority = FilePriority.NORMAL,
)

@Immutable
data class AddUiState(
    val tab: AddTab = AddTab.MAGNET,
    val magnet: String = "",
    val httpUrl: String = "",
    val fetching: Boolean = false,
    val error: String? = null,
    val files: List<SelectableFile> = emptyList(),
    val mode: AddMode = AddMode.STREAM_ONLY,
    val noSeed: Boolean = false,
    val sequential: Boolean = true,
    val freeBytes: Long = 0,
) {
    val selectedBytes: Long
        get() = files.filter { it.selected && it.priority != FilePriority.SKIP }.sumOf { it.sizeBytes }

    val insufficientSpace: Boolean
        get() = files.isNotEmpty() && selectedBytes > freeBytes
}

/**
 * Add flow state machine: input validation, selective file totals and disk warning.
 * Selection math is pure and unit-tested ([select], [selectOnlyVideos], [selectedBytes]).
 */
class AddViewModel(
    private val gateway: TorrentGateway,
    private val freeBytesProvider: () -> Long = { 0L },
) : ViewModel() {

    private val _state = MutableStateFlow(AddUiState())
    val state: StateFlow<AddUiState> = _state.asStateFlow()

    fun setTab(tab: AddTab) {
        _state.value = _state.value.copy(tab = tab, error = null)
    }

    fun setMagnet(text: String) {
        _state.value = _state.value.copy(magnet = text, error = null)
    }

    fun setHttpUrl(text: String) {
        _state.value = _state.value.copy(httpUrl = text, error = null)
    }

    fun setMode(mode: AddMode) {
        _state.value = _state.value.copy(mode = mode)
    }

    fun setNoSeed(value: Boolean) {
        _state.value = _state.value.copy(noSeed = value)
    }

    fun setSequential(value: Boolean) {
        _state.value = _state.value.copy(sequential = value)
    }

    fun select(index: Int, selected: Boolean) {
        _state.value = _state.value.copy(
            files = _state.value.files.map {
                if (it.index == index) it.copy(selected = selected) else it
            }
        )
    }

    fun cyclePriority(index: Int) {
        _state.value = _state.value.copy(
            files = _state.value.files.map {
                if (it.index == index) it.copy(priority = nextPriority(it.priority)) else it
            }
        )
    }

    fun selectOnlyVideos() {
        _state.value = _state.value.copy(
            files = _state.value.files.map { it.copy(selected = it.isVideo) }
        )
    }

    fun selectAll() {
        _state.value = _state.value.copy(files = _state.value.files.map { it.copy(selected = true) })
    }

    fun selectNone() {
        _state.value = _state.value.copy(files = _state.value.files.map { it.copy(selected = false) })
    }

    /** Loads metadata (magnet fetch) and previews the file tree. */
    fun fetchMetadata() {
        val current = _state.value
        val input = when (current.tab) {
            AddTab.MAGNET -> current.magnet.trim()
            AddTab.HTTP_URL -> current.httpUrl.trim()
            AddTab.TORRENT_FILE -> return
        }
        val valid = when (current.tab) {
            AddTab.MAGNET -> HomeViewModel.isMagnetUri(input)
            AddTab.HTTP_URL -> input.startsWith("http://") || input.startsWith("https://")
            AddTab.TORRENT_FILE -> true
        }
        if (!valid) {
            _state.value = current.copy(
                error = if (current.tab == AddTab.MAGNET) "magnet" else "url",
            )
            return
        }
        _state.value = current.copy(fetching = true, error = null, freeBytes = freeBytesProvider())
        viewModelScope.launch {
            runCatching {
                // The engine resolves the metadata; the preview file tree comes from the detail.
                val options = buildOptions()
                val id = when (current.tab) {
                    AddTab.MAGNET -> gateway.addMagnet(input, options)
                    AddTab.HTTP_URL -> gateway.addHttpUrl(input, options)
                    AddTab.TORRENT_FILE -> return@launch
                }
                gateway.sessionDetail(id)?.let { detail ->
                    _state.value = _state.value.copy(
                        fetching = false,
                        files = detail.files.map {
                            SelectableFile(
                                index = it.index,
                                path = it.path,
                                sizeBytes = it.sizeBytes,
                                isVideo = it.isPlayable,
                                selected = true,
                                priority = it.priority,
                            )
                        },
                    )
                }
                _state.value = _state.value.copy(fetching = false)
            }.onFailure { e ->
                _state.value = _state.value.copy(
                    fetching = false,
                    error = when (e) {
                        is InvalidInputException -> "magnet"
                        is StorageException -> "space"
                        else -> "generic"
                    },
                )
            }
        }
    }

    fun buildOptions(): AddOptions = AddOptions(
        mode = _state.value.mode,
        noSeed = _state.value.noSeed,
        sequential = _state.value.sequential,
        selectedFiles = _state.value.files.filter { it.selected }.map { it.index }.toSet(),
    )

    companion object {
        fun nextPriority(priority: FilePriority): FilePriority = when (priority) {
            FilePriority.HIGH -> FilePriority.NORMAL
            FilePriority.NORMAL -> FilePriority.LOW
            FilePriority.LOW -> FilePriority.SKIP
            FilePriority.SKIP -> FilePriority.HIGH
        }

        /** Selection total used by the disk-budget line. */
        fun selectedBytes(files: List<SelectableFile>): Long =
            files.filter { it.selected && it.priority != FilePriority.SKIP }.sumOf { it.sizeBytes }
    }
}
