package id.alirin.torrent.platform

import android.content.Context
import android.net.Uri
import java.io.FileNotFoundException

/**
 * Single owner of file descriptors handed to the native engine (UI §6.8).
 * `detachFd()` transfers exclusive ownership to Rust (`File::from_raw_fd` closes it
 * exactly once) — never touch the descriptor again after handing it over.
 */
object SafFdOpener {

    class SafOpenException(val reason: String) : Exception(reason)

    /**
     * Opens [uri] read-only and detaches the FD for the engine.
     * @throws SafOpenException with a friendly reason for the UI to show.
     */
    fun detachFdForEngine(context: Context, uri: Uri): Int {
        return try {
            val pfd = context.contentResolver.openFileDescriptor(uri, "r")
                ?: throw SafOpenException("cannot open the selected file")
            pfd.detachFd()
        } catch (e: SecurityException) {
            throw SafOpenException("permission denied for the selected file")
        } catch (e: FileNotFoundException) {
            throw SafOpenException("the selected file no longer exists")
        }
    }
}
