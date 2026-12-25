package id.alirin.torrent.ui.screens.rss

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import id.alirin.torrent.core.RssFeed
import id.alirin.torrent.core.RssMode
import id.alirin.torrent.core.TorrentGateway
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

@Immutable
data class RssFeedForm(
    val id: String = "",
    val url: String = "",
    val title: String = "",
    val intervalMin: Int = 15,
    val includeRegex: String = "",
    val excludeRegex: String = "",
    val minBytes: String = "",
    val maxBytes: String = "",
    val folder: String = "",
    val mode: RssMode = RssMode.NOTIFY_ONLY,
    val enabled: Boolean = true,
)

@Immutable
data class RssUiState(
    val feeds: List<RssFeed> = emptyList(),
    val form: RssFeedForm? = null,
    val error: String? = null,
)

/** RSS feed editing with rule validation (regex + interval) — validation is unit-tested. */
class RssViewModel(
    private val gateway: TorrentGateway,
) : ViewModel() {

    private val _state = MutableStateFlow(RssUiState())
    val state: StateFlow<RssUiState> = _state.asStateFlow()

    init {
        refresh()
    }

    fun refresh() {
        viewModelScope.launch {
            _state.value = _state.value.copy(feeds = runCatching { gateway.rssFeeds() }.getOrDefault(emptyList()))
        }
    }

    fun openForm(feed: RssFeed? = null) {
        _state.value = _state.value.copy(
            form = if (feed == null) RssFeedForm() else RssFeedForm(
                id = feed.id,
                url = feed.url,
                title = feed.title,
                intervalMin = feed.intervalMin,
                includeRegex = feed.includeRegex.orEmpty(),
                excludeRegex = feed.excludeRegex.orEmpty(),
                minBytes = feed.minBytes?.toString().orEmpty(),
                maxBytes = feed.maxBytes?.toString().orEmpty(),
                folder = feed.folder.orEmpty(),
                mode = feed.mode,
                enabled = feed.enabled,
            ),
            error = null,
        )
    }

    fun updateForm(form: RssFeedForm) {
        _state.value = _state.value.copy(form = form, error = null)
    }

    fun closeForm() {
        _state.value = _state.value.copy(form = null, error = null)
    }

    fun saveForm() {
        val form = _state.value.form ?: return
        val error = validate(form)
        if (error != null) {
            _state.value = _state.value.copy(error = error)
            return
        }
        viewModelScope.launch {
            runCatching {
                gateway.saveRssFeed(
                    RssFeed(
                        id = form.id.ifBlank { "rss-${System.currentTimeMillis()}" },
                        url = form.url.trim(),
                        title = form.title.trim().ifBlank { form.url.trim() },
                        enabled = form.enabled,
                        lastPolledAtMs = null,
                        error = null,
                        matchedCount = 0,
                        intervalMin = form.intervalMin,
                        includeRegex = form.includeRegex.ifBlank { null },
                        excludeRegex = form.excludeRegex.ifBlank { null },
                        minBytes = form.minBytes.toLongOrNull(),
                        maxBytes = form.maxBytes.toLongOrNull(),
                        folder = form.folder.ifBlank { null },
                        mode = form.mode,
                    )
                )
            }
            _state.value = _state.value.copy(form = null, error = null)
            refresh()
        }
    }

    fun pollNow(id: String) {
        viewModelScope.launch {
            runCatching { gateway.pollRss(id) }
            refresh()
        }
    }

    companion object {
        const val ERROR_REGEX = "regex"
        const val ERROR_INTERVAL = "interval"
        const val ERROR_URL = "url"

        /** Returns an error key, or null when the form is valid. */
        fun validate(form: RssFeedForm): String? {
            if (form.url.isBlank() || !(form.url.startsWith("http://") || form.url.startsWith("https://"))) {
                return ERROR_URL
            }
            if (form.intervalMin < 5) return ERROR_INTERVAL
            listOf(form.includeRegex, form.excludeRegex).filter { it.isNotBlank() }.forEach { pattern ->
                val ok = runCatching { Regex(pattern) }.isSuccess
                if (!ok) return ERROR_REGEX
            }
            return null
        }
    }
}
