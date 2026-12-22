package id.alirin.torrent.core

import java.util.Locale

/**
 * Pure formatting helpers shared by every screen. Strings are `tnum`-ready (fixed width)
 * so speed columns never jitter. Unit tests cover the exact output shapes.
 */
object Formatters {

    private const val KIB = 1024.0
    private const val MIB = 1024.0 * 1024.0
    private const val GIB = 1024.0 * 1024.0 * 1024.0

    /** `0 B`, `1023 B`, `1.50 KiB`, `3.85 GiB` */
    fun bytes(value: Long): String {
        val v = value.coerceAtLeast(0).toDouble()
        return when {
            v < 1024 -> "${v.toInt()} B"
            v < MIB -> String.format(Locale.US, "%.2f KiB", v / KIB)
            v < GIB -> String.format(Locale.US, "%.2f MiB", v / MIB)
            else -> String.format(Locale.US, "%.2f GiB", v / GIB)
        }
    }

    /** `940 KiB/s`, `12.4 MiB/s`, `0 B/s` */
    fun speed(bps: Long): String = if (bps <= 0) "0 B/s" else "${bytes(bps)}/s"

    /** `03:18`, `1:02:44`, `--:--` for unknown. */
    fun eta(seconds: Long?): String {
        if (seconds == null || seconds < 0) return "--:--"
        val h = seconds / 3600
        val m = (seconds % 3600) / 60
        val s = seconds % 60
        return if (h > 0) String.format(Locale.US, "%d:%02d:%02d", h, m, s)
        else String.format(Locale.US, "%02d:%02d", m, s)
    }

    /** `0.00`, `1.24` */
    fun ratio(value: Float): String = String.format(Locale.US, "%.2f", value.coerceAtLeast(0f))

    /** `38.4%` */
    fun percent(fraction: Float): String =
        String.format(Locale.US, "%.1f%%", (fraction.coerceIn(0f, 1f)) * 100f)

    /** Piece counts like `148/385 pieces`. */
    fun pieces(done: Int, total: Int): String =
        "${done.coerceIn(0, total)}/${total.coerceAtLeast(0)} pieces"
}

/**
 * Decodes the engine's 2-bit piece bitmap (2 pieces per byte, low bits first:
 * 0 = missing, 1 = priority, 2 = downloading, 3 = complete) into [PieceState]s.
 * Never throws on short or empty input.
 */
object PieceMapDecoder {
    fun decode(bitmap: ByteArray, pieceCount: Int): List<PieceState> {
        if (pieceCount <= 0) return emptyList()
        val out = ArrayList<PieceState>(pieceCount)
        for (i in 0 until pieceCount) {
            val byteIndex = i / 4
            val shift = (3 - (i % 4)) * 2
            val bits = if (bitmap.isNotEmpty() && byteIndex < bitmap.size) {
                (bitmap[byteIndex].toInt() shr shift) and 0b11
            } else {
                0
            }
            out.add(
                when (bits) {
                    1 -> PieceState.PRIORITY
                    2 -> PieceState.DOWNLOADING
                    3 -> PieceState.COMPLETE
                    else -> PieceState.MISSING
                }
            )
        }
        return out
    }
}
