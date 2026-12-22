package id.alirin.torrent.core

import org.junit.Assert.assertEquals
import org.junit.Test

class PieceMapDecoderTest {

    @Test
    fun empty_and_zero_counts() {
        assertEquals(emptyList<PieceState>(), PieceMapDecoder.decode(ByteArray(0), 0))
        assertEquals(emptyList<PieceState>(), PieceMapDecoder.decode(ByteArray(4), 0))
        assertEquals(emptyList<PieceState>(), PieceMapDecoder.decode(ByteArray(0), -3))
    }

    @Test
    fun single_piece() {
        val out = PieceMapDecoder.decode(byteArrayOf(0b11), 1)
        assertEquals(1, out.size)
        assertEquals(PieceState.COMPLETE, out[0])
    }

    @Test
    fun four_pieces_two_bytes_low_bits_first() {
        // byte0 = 0b10_11 → piece0 = 0b11 (COMPLETE), piece1 = 0b10 (DOWNLOADING)
        // byte1 = 0b01_00 → piece2 = 0b00 (MISSING), piece3 = 0b01 (PRIORITY)
        val out = PieceMapDecoder.decode(byteArrayOf(0b10_11.toByte(), 0b01_00.toByte()), 4)
        assertEquals(4, out.size)
        assertEquals(PieceState.COMPLETE, out[0])
        assertEquals(PieceState.DOWNLOADING, out[1])
        assertEquals(PieceState.MISSING, out[2])
        assertEquals(PieceState.PRIORITY, out[3])
    }

    @Test
    fun five_pieces_reads_past_end_as_missing() {
        val out = PieceMapDecoder.decode(byteArrayOf(0b11_11.toByte()), 5)
        assertEquals(5, out.size)
        assertEquals(PieceState.COMPLETE, out[0])
        assertEquals(PieceState.COMPLETE, out[1])
        assertEquals(PieceState.COMPLETE, out[2])
        assertEquals(PieceState.COMPLETE, out[3])
        assertEquals(PieceState.MISSING, out[4])
    }

    @Test
    fun thousand_twenty_four_pieces_no_overflow() {
        val bytes = ByteArray(512) { 0b11_11.toByte() }
        val out = PieceMapDecoder.decode(bytes, 1024)
        assertEquals(1024, out.size)
        assertEquals(true, out.all { it == PieceState.COMPLETE })
    }
}
