package id.alirin.torrent.core

import android.content.Context
import id.alirin.torrent.R

/**
 * Stable numeric codes from `TorrentCoreError` (docs/contracts/events-and-errors.md)
 * mapped to friendly EN/ID strings. Codes never leak paths, tokens or IPs (HC-08).
 */
object ErrorLocalizer {

    const val CODE_INTERNAL = 9001
    const val CODE_NETWORK = 2001
    const val CODE_STORAGE = 3001
    const val CODE_INVALID_INPUT = 1001
    const val CODE_ENGINE_OFFLINE = 4001

    fun message(context: Context, code: Int, fallback: String? = null): String = when (code) {
        CODE_INVALID_INPUT -> context.getString(R.string.add_error_invalid_magnet)
        CODE_NETWORK -> context.getString(R.string.offline_banner)
        CODE_STORAGE -> context.getString(R.string.add_insufficient_space)
        CODE_ENGINE_OFFLINE -> context.getString(R.string.engine_offline_body)
        else -> fallback ?: context.getString(R.string.error_generic)
    }

    /** Maps a gateway exception to a stable code. */
    fun codeOf(error: Throwable): Int = when (error) {
        is EngineOfflineException -> CODE_ENGINE_OFFLINE
        is InvalidInputException -> CODE_INVALID_INPUT
        is NetworkUnavailableException -> CODE_NETWORK
        is StorageException -> CODE_STORAGE
        else -> CODE_INTERNAL
    }
}

class EngineOfflineException : Exception("engine offline")
class InvalidInputException(message: String) : Exception(message)
class NetworkUnavailableException : Exception("network unavailable")
class StorageException(message: String) : Exception(message)
