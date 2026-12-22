package id.alirin.torrent.core

import org.junit.Assert.assertEquals
import org.junit.Test

class FormattersTest {

    @Test
    fun bytes_exact_shapes() {
        assertEquals("0 B", Formatters.bytes(0))
        assertEquals("1023 B", Formatters.bytes(1023))
        assertEquals("1.00 KiB", Formatters.bytes(1024))
        assertEquals("1.50 KiB", Formatters.bytes(1536))
        assertEquals("1.00 MiB", Formatters.bytes(1024L * 1024))
        assertEquals("3.85 GiB", Formatters.bytes((3.85 * 1024 * 1024 * 1024).toLong()))
    }

    @Test
    fun speed_shapes() {
        assertEquals("0 B/s", Formatters.speed(0))
        assertEquals("0 B/s", Formatters.speed(-5))
        assertEquals("1.00 KiB/s", Formatters.speed(1024))
    }

    @Test
    fun eta_shapes() {
        assertEquals("--:--", Formatters.eta(null))
        assertEquals("--:--", Formatters.eta(-1))
        assertEquals("03:18", Formatters.eta(198))
        assertEquals("1:02:44", Formatters.eta(3764))
    }

    @Test
    fun ratio_and_percent() {
        assertEquals("0.00", Formatters.ratio(0f))
        assertEquals("1.24", Formatters.ratio(1.24f))
        assertEquals("0.00", Formatters.ratio(-3f))
        assertEquals("38.4%", Formatters.percent(0.384f))
        assertEquals("100.0%", Formatters.percent(1.5f))
    }

    @Test
    fun pieces_display() {
        assertEquals("0/0 pieces", Formatters.pieces(0, 0))
        assertEquals("2/5 pieces", Formatters.pieces(2, 5))
        assertEquals("5/5 pieces", Formatters.pieces(9, 5))
    }
}
