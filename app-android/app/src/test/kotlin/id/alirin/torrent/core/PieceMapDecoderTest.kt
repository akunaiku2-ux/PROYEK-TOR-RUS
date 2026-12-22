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
    fun single_piece_msb_group() {
        // Canonical wire format (windows/src/state/format.rs piece_state_at):
        // 4 pieces per byte, MSB-first 2-bit groups; 0b11 = Complete.
        val out = PieceMapDecoder.decode(byteArrayOf(0b11_00_00_00.toByte()), 1)
        assertEquals(1, out.size)
        assertEquals(PieceState.COMPLETE, out[0])
    }

    @Test
    fun four_pieces_msb_first() {
        // Mirrors the Windows test: 0b00_01_10_11 => Missing, Priority, Downloading, Complete.
        val out = PieceMapDecoder.decode(byteArrayOf(0b00_01_10_11.toByte()), 4)
        assertEquals(4, out.size)
        assertEquals(PieceState.MISSING, out[0])
        assertEquals(PieceState.PRIORITY, out[1])
        assertEquals(PieceState.DOWNLOADING, out[2])
        assertEquals(PieceState.COMPLETE, out[3])
    }

    @Test
    fun five_pieces_reads_past_end_as_missing() {
        val out = PieceMapDecoder.decode(byteArrayOf(0xFF.toByte()), 5)
        assertEquals(5, out.size)
        assertEquals(PieceState.COMPLETE, out[0])
        assertEquals(PieceState.COMPLETE, out[1])
        assertEquals(PieceState.COMPLETE, out[2])
        assertEquals(PieceState.COMPLETE, out[3])
        assertEquals(PieceState.MISSING, out[4])
    }

    @Test
    fun thousand_twenty_four_pieces_no_overflow() {
        val bytes = ByteArray(256) { 0xFF.toByte() }
        val out = PieceMapDecoder.decode(bytes, 1024)
        assertEquals(1024, out.size)
        assertEquals(true, out.all { it == PieceState.COMPLETE })
    }
}
