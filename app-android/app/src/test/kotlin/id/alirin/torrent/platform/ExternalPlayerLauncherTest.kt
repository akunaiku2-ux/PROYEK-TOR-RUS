package id.alirin.torrent.platform

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ExternalPlayerLauncherTest {

    @Test
    fun accepts_only_loopback_stream_urls() {
        assertTrue(ExternalPlayerLauncher.isSafeLoopbackUrl("http://127.0.0.1:6881/stream/1"))
        assertTrue(ExternalPlayerLauncher.isSafeLoopbackUrl("http://localhost:6881/stream/1?x=1"))
        assertTrue(ExternalPlayerLauncher.isSafeLoopbackUrl("https://127.0.0.1/s"))
        assertFalse(ExternalPlayerLauncher.isSafeLoopbackUrl("http://10.0.0.5/stream"))
        assertFalse(ExternalPlayerLauncher.isSafeLoopbackUrl("http://evil.example.com/stream"))
        assertFalse(ExternalPlayerLauncher.isSafeLoopbackUrl("file:///etc/passwd"))
        assertFalse(ExternalPlayerLauncher.isSafeLoopbackUrl("javascript:alert(1)"))
        assertFalse(ExternalPlayerLauncher.isSafeLoopbackUrl("not-a-url"))
    }

    @Test
    fun external_url_adds_ttl_token_with_correct_separator() {
        assertEquals(
            "http://127.0.0.1:6881/s?external=1&ttl=300",
            ExternalPlayerLauncher.externalUrl("http://127.0.0.1:6881/s"),
        )
        assertEquals(
            "http://127.0.0.1:6881/s?token=abc&external=1&ttl=300",
            ExternalPlayerLauncher.externalUrl("http://127.0.0.1:6881/s?token=abc"),
        )
    }

    @Test
    fun fallback_order_prefers_vlc_then_mpv_then_chooser() {
        assertEquals(
            listOf(
                ExternalPlayerLauncher.VLC_PACKAGE,
                ExternalPlayerLauncher.MPV_PACKAGE,
                ExternalPlayerLauncher.MX_PACKAGE,
                "chooser",
            ),
            ExternalPlayerLauncher.fallbackOrder(),
        )
        assertEquals(
            ExternalPlayerLauncher.VLC_PACKAGE,
            ExternalPlayerLauncher.resolveFallback(setOf(ExternalPlayerLauncher.VLC_PACKAGE, ExternalPlayerLauncher.MPV_PACKAGE)),
        )
        assertEquals(
            ExternalPlayerLauncher.MPV_PACKAGE,
            ExternalPlayerLauncher.resolveFallback(setOf(ExternalPlayerLauncher.MPV_PACKAGE)),
        )
        assertEquals("chooser", ExternalPlayerLauncher.resolveFallback(emptySet()))
    }
}
