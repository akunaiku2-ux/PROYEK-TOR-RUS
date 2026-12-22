package id.alirin.torrent.core

import org.junit.Assert.assertEquals
import org.junit.Test

class ErrorLocalizerTest {

    @Test
    fun every_known_exception_maps_to_its_code() {
        assertEquals(ErrorLocalizer.CODE_ENGINE_OFFLINE, ErrorLocalizer.codeOf(EngineOfflineException()))
        assertEquals(ErrorLocalizer.CODE_INVALID_INPUT, ErrorLocalizer.codeOf(InvalidInputException("bad")))
        assertEquals(ErrorLocalizer.CODE_NETWORK, ErrorLocalizer.codeOf(NetworkUnavailableException()))
        assertEquals(ErrorLocalizer.CODE_STORAGE, ErrorLocalizer.codeOf(StorageException("full")))
        assertEquals(ErrorLocalizer.CODE_INTERNAL, ErrorLocalizer.codeOf(RuntimeException("other")))
    }
}
