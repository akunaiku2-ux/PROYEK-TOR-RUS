package id.alirin.torrent.platform

import android.content.Context
import android.os.Environment
import android.os.StatFs
import java.io.File

object StorageUtils {

    /** Free bytes on the volume backing [file] (defaults to external storage). */
    fun freeBytes(file: File = Environment.getExternalStorageDirectory()): Long =
        runCatching {
            val stat = StatFs(file.absolutePath)
            stat.availableBlocksLong * stat.blockSizeLong
        }.getOrDefault(0L)

    /** Default Alirin save folder: `Download/Alirin`, created on demand. */
    fun defaultSaveFolder(context: Context): File {
        val base = context.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: context.filesDir
        val folder = File(base, "Alirin")
        if (!folder.exists()) folder.mkdirs()
        return folder
    }

    fun folderSize(file: File): Long {
        if (!file.exists()) return 0
        if (file.isFile) return file.length()
        return file.walkBottomUp().filter { it.isFile }.sumOf { it.length() }
    }
}
