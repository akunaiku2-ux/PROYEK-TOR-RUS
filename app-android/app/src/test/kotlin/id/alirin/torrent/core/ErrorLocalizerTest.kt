package id.alirin.torrent.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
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

    @Test
    fun every_code_maps_to_valid_en_and_id_strings() {
        // §12.1: every TorrentCoreError variant maps to a valid ID & EN string.
        val keys = listOf(
            "add_error_invalid_magnet",   // CODE_INVALID_INPUT
            "offline_banner",             // CODE_NETWORK
            "add_insufficient_space",     // CODE_STORAGE
            "engine_offline_body",        // CODE_ENGINE_OFFLINE
            "error_generic",              // CODE_INTERNAL fallback
        )
        val res = findResDir()
        val en = parseStrings(java.io.File(res, "values/strings.xml"))
        val id = parseStrings(java.io.File(res, "values-in/strings.xml"))
        for (key in keys) {
            assertTrue("EN missing or empty: $key", !en[key].isNullOrBlank())
            assertTrue("ID missing or empty: $key", !id[key].isNullOrBlank())
        }
    }

    private fun findResDir(): java.io.File {
        var dir: java.io.File? = java.io.File("src/main/res")
        if (dir != null && !dir.isDirectory) dir = java.io.File("app/src/main/res")
        if (dir == null || !dir.isDirectory) {
            var cursor: java.io.File? = java.io.File(System.getProperty("user.dir") ?: ".")
            while (cursor != null) {
                val candidate = java.io.File(cursor, "src/main/res")
                if (candidate.isDirectory) { dir = candidate; break }
                cursor = cursor.parentFile
            }
        }
        assertTrue("res dir not found", dir != null && dir.isDirectory)
        return dir!!
    }

    private fun parseStrings(file: java.io.File): Map<String, String> {
        val text = file.readText()
        val regex = Regex("""<string name="([^"]+)">(.*?)</string>""", RegexOption.DOT_MATCHES_ALL)
        return regex.findAll(text).associate { it.groupValues[1] to it.groupValues[2] }
    }
}
