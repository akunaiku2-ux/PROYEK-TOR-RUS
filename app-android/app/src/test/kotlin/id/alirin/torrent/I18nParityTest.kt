package id.alirin.torrent

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * EN/ID i18n parity (UI-HC: 100% keys, matching placeholders).
 * Reads the resource XML files directly from the module directory.
 */
class I18nParityTest {

    private fun stringsFile(vararg path: String): File {
        var dir: File? = File("src/main/res")
        if (dir != null && !dir.isDirectory) {
            dir = File("app/src/main/res")
        }
        if (dir == null || !dir.isDirectory) {
            // Walk up from the working directory as a final fallback.
            var cursor: File? = File(System.getProperty("user.dir") ?: ".")
            while (cursor != null) {
                val candidate = File(cursor, "src/main/res")
                if (candidate.isDirectory) {
                    dir = candidate
                    break
                }
                cursor = cursor.parentFile
            }
        }
        val file = File(dir, path.joinToString("/"))
        assertTrue("strings file not found: $file", file.isFile)
        return file
    }

    private fun parse(file: File): Map<String, String> {
        val text = file.readText()
        val regex = Regex("""<string name="([^"]+)">(.*?)</string>""", RegexOption.DOT_MATCHES_ALL)
        return regex.findAll(text).associate { it.groupValues[1] to it.groupValues[2] }
    }

    @Test
    fun en_and_id_have_identical_key_sets() {
        val en = parse(stringsFile("values", "strings.xml"))
        val id = parse(stringsFile("values-in", "strings.xml"))
        assertTrue("EN catalog must not be empty", en.isNotEmpty())
        assertEquals("keys missing in ID", emptySet<String>(), en.keys - id.keys)
        assertEquals("keys missing in EN", emptySet<String>(), id.keys - en.keys)
    }

    @Test
    fun placeholders_match_between_en_and_id() {
        val en = parse(stringsFile("values", "strings.xml"))
        val id = parse(stringsFile("values-in", "strings.xml"))
        val placeholder = Regex("""%\d+\$[sdf]""")
        for (key in en.keys) {
            val enPlaceholders = placeholder.findAll(en.getValue(key)).map { it.value }.sorted().toList()
            val idPlaceholders = placeholder.findAll(id.getValue(key)).map { it.value }.sorted().toList()
            assertEquals("placeholder mismatch for $key", enPlaceholders, idPlaceholders)
        }
    }

    @Test
    fun no_empty_translations() {
        val en = parse(stringsFile("values", "strings.xml"))
        val id = parse(stringsFile("values-in", "strings.xml"))
        (en + id).forEach { (key, value) ->
            assertTrue("empty translation: $key", value.isNotBlank())
        }
    }
}
