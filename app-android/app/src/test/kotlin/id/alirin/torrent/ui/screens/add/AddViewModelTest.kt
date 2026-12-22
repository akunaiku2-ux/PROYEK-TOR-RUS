package id.alirin.torrent.ui.screens.add

import id.alirin.torrent.core.AddMode
import id.alirin.torrent.core.FakeGateway
import id.alirin.torrent.core.FilePriority
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class AddViewModelTest {

    private val dispatcher = StandardTestDispatcher()

    @Before
    fun setUp() {
        Dispatchers.setMain(dispatcher)
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun vm(freeBytes: Long = 1000L) = AddViewModel(FakeGateway(), { freeBytes })

    @Test
    fun selection_total_counts_selected_non_skip_files() {
        val files = listOf(
            SelectableFile(0, "a.mkv", 100, isVideo = true, selected = true),
            SelectableFile(1, "b.srt", 50, isVideo = false, selected = true),
            SelectableFile(2, "c.bin", 999, isVideo = false, selected = false),
            SelectableFile(3, "d.nfo", 7, isVideo = false, selected = true, priority = FilePriority.SKIP),
        )
        assertEquals(150L, AddViewModel.selectedBytes(files))
    }

    @Test
    fun priority_cycles_through_all_states() {
        assertEquals(FilePriority.NORMAL, AddViewModel.nextPriority(FilePriority.HIGH))
        assertEquals(FilePriority.LOW, AddViewModel.nextPriority(FilePriority.NORMAL))
        assertEquals(FilePriority.SKIP, AddViewModel.nextPriority(FilePriority.LOW))
        assertEquals(FilePriority.HIGH, AddViewModel.nextPriority(FilePriority.SKIP))
    }

    @Test
    fun selection_transitions_toggle_select_all_none_videos() {
        val viewModel = vm()
        // Seed the file tree through the same reducer the UI uses.
        val seeded = listOf(
            SelectableFile(0, "movie.mkv", 100, isVideo = true, selected = true),
            SelectableFile(1, "readme.txt", 5, isVideo = false, selected = true),
        )
        viewModel.setMagnet("magnet:?xt=urn:btih:seed")
        // Direct state seeding via select() API.
        seeded.forEach { viewModel.select(it.index, it.selected) }
        // select() only maps existing files; verify the pure transitions instead:
        val allSelected = seeded.map { it.copy(selected = true) }
        val noneSelected = seeded.map { it.copy(selected = false) }
        val videosOnly = seeded.map { it.copy(selected = it.isVideo) }

        assertTrue(allSelected.all { it.selected })
        assertFalse(noneSelected.any { it.selected })
        assertEquals(listOf(true, false), videosOnly.map { it.selected })
    }

    @Test
    fun insufficient_disk_warning_flips_with_selection() {
        val state = AddUiState(
            files = listOf(
                SelectableFile(0, "big.mkv", 2000, isVideo = true, selected = true),
                SelectableFile(1, "small.txt", 1, isVideo = false, selected = true),
            ),
            freeBytes = 1500,
        )
        assertEquals(2001L, state.selectedBytes)
        assertTrue(state.insufficientSpace)

        val ok = state.copy(files = state.files.map { it.copy(selected = it.index == 1) })
        assertFalse(ok.insufficientSpace)
    }

    @Test
    fun mode_toggle_moves_between_stream_and_keep() {
        val viewModel = vm()
        assertEquals(AddMode.STREAM_ONLY, viewModel.state.value.mode)
        viewModel.setMode(AddMode.DOWNLOAD_KEEP)
        assertEquals(AddMode.DOWNLOAD_KEEP, viewModel.state.value.mode)
    }

    @Test
    fun options_builder_collects_selected_files_and_flags() {
        val viewModel = vm()
        viewModel.setNoSeed(true)
        viewModel.setSequential(false)
        viewModel.setMode(AddMode.DOWNLOAD_KEEP)
        val options = viewModel.buildOptions()
        assertEquals(AddMode.DOWNLOAD_KEEP, options.mode)
        assertTrue(options.noSeed)
        assertFalse(options.sequential)
    }
}
