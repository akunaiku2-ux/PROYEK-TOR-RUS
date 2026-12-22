package id.alirin.torrent.ui.screens.home

import id.alirin.torrent.core.TorrentInfo
import id.alirin.torrent.core.TorrentState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class HomeViewModelTest {

    private val dispatcher = StandardTestDispatcher()

    @Before
    fun setUp() {
        Dispatchers.setMain(dispatcher)
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun torrent(
        id: String,
        state: TorrentState,
        http: Boolean = false,
        name: String = id,
    ) = TorrentInfo(
        id = id, name = name, state = state, progress = 0.5f,
        verifiedBytes = 1, totalBytes = 2, downBps = 0, upBps = 0,
        peers = 1, ratio = 0f, isHttp = http,
    )

    private val sample = listOf(
        torrent("a", TorrentState.DOWNLOADING),
        torrent("b", TorrentState.STREAMING),
        torrent("c", TorrentState.SEEDING),
        torrent("d", TorrentState.PAUSED),
        torrent("e", TorrentState.DOWNLOADING, http = true, name = "file.tar"),
    )

    @Test
    fun filter_chips_select_exactly_the_right_states() {
        assertEquals(5, HomeViewModel.applyFilter(sample, HomeFilter.ALL, "").size)
        assertEquals(2, HomeViewModel.applyFilter(sample, HomeFilter.DOWNLOADING, "").size)
        assertEquals(1, HomeViewModel.applyFilter(sample, HomeFilter.STREAMING, "").size)
        assertEquals(1, HomeViewModel.applyFilter(sample, HomeFilter.SEEDING, "").size)
        assertEquals(1, HomeViewModel.applyFilter(sample, HomeFilter.PAUSED, "").size)
        assertEquals(1, HomeViewModel.applyFilter(sample, HomeFilter.HTTP, "").size)
    }

    @Test
    fun search_filters_by_name_case_insensitive() {
        val out = HomeViewModel.applyFilter(sample, HomeFilter.ALL, "FILE")
        assertEquals(1, out.size)
        assertEquals("e", out[0].id)
    }

    @Test
    fun clipboard_detects_only_exact_magnet_uris() {
        assertEquals(
            "magnet:?xt=urn:btih:abc",
            HomeViewModel.detectMagnet("  magnet:?xt=urn:btih:abc  "),
        )
        assertEquals(
            "magnet:?xt=urn:btmh:1220abcd",
            HomeViewModel.detectMagnet("magnet:?xt=urn:btmh:1220abcd"),
        )
        assertNull(HomeViewModel.detectMagnet("hello world"))
        assertNull(HomeViewModel.detectMagnet("magnet:?dn=only-name"))
        assertNull(HomeViewModel.detectMagnet(null))
        assertNull(HomeViewModel.detectMagnet("javascript:alert(1)"))
    }

    @Test
    fun is_magnet_uri_requires_xt_urn() {
        assertTrue(HomeViewModel.isMagnetUri("magnet:?xt=urn:btih:deadbeef"))
        assertFalse(HomeViewModel.isMagnetUri("magnet:?xt=http://evil"))
        assertFalse(HomeViewModel.isMagnetUri("https://example.com"))
        assertFalse(HomeViewModel.isMagnetUri("file:///etc/passwd"))
    }
}
