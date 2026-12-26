package id.alirin.torrent.ui.screens.player

import androidx.media3.common.MimeTypes
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** M2 scope: PlayerScreen subtitle wiring (MIME inference for side-loaded tracks). */
class PlayerSubtitleTest {

    @Test
    fun mimeTypeByExtension() {
        assertEquals(MimeTypes.APPLICATION_SUBRIP, subtitleMimeType("http://127.0.0.1/subs/en.srt"))
        assertEquals(MimeTypes.APPLICATION_SUBRIP, subtitleMimeType("subs/ID.SRT?token=1"))
        assertEquals(MimeTypes.TEXT_VTT, subtitleMimeType("http://127.0.0.1/subs/en.vtt"))
        assertEquals(MimeTypes.APPLICATION_TTML, subtitleMimeType("subs/en.ttml"))
        assertNull(subtitleMimeType("subs/en.ass"))
        assertNull(subtitleMimeType("subs/en"))
        assertNull(subtitleMimeType(""))
    }
}
