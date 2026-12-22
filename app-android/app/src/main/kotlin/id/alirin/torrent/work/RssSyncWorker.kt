package id.alirin.torrent.work

import android.content.Context
import androidx.work.CoroutineWorker
import androidx.work.WorkerParameters
import id.alirin.torrent.core.AppStateHolder

/** Periodic RSS polling (UI §7.7). Rules are validated in the RSS view model. */
class RssSyncWorker(
    context: Context,
    params: WorkerParameters,
) : CoroutineWorker(context, params) {

    override suspend fun doWork(): Result {
        return try {
            val feeds = AppStateHolder.gateway.rssFeeds().filter { it.enabled }
            feeds.forEach { feed ->
                runCatching { AppStateHolder.gateway.pollRss(feed.id) }
            }
            Result.success()
        } catch (e: Exception) {
            Result.retry()
        }
    }
}
