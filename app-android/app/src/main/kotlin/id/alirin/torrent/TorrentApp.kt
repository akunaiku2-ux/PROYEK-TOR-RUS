package id.alirin.torrent

import android.app.Application
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.core.GatewayFactory
import id.alirin.torrent.work.RssSyncWorker
import id.alirin.torrent.work.ServiceController
import java.util.concurrent.TimeUnit

/**
 * DI init, notification channel, TLS verification (UI-HC-13: WebPKI roots in the release gateway)
 * and engine boot. The gateway comes from the variant source set:
 * preview in debug builds, [id.alirin.torrent.core.UniFFITorrentGateway] in release.
 */
class TorrentApp : Application() {

    override fun onCreate() {
        super.onCreate()
        val gateway = GatewayFactory.create(this)
        AppStateHolder.install(gateway)
        ServiceController.watch(AppStateHolder.appScope, this)
        scheduleRssSync()
    }

    private fun scheduleRssSync() {
        val constraints = Constraints.Builder()
            .setRequiredNetworkType(NetworkType.CONNECTED)
            .build()
        val request = PeriodicWorkRequestBuilder<RssSyncWorker>(15, TimeUnit.MINUTES)
            .setConstraints(constraints)
            .build()
        WorkManager.getInstance(this).enqueueUniquePeriodicWork(
            "alirin-rss-sync",
            ExistingPeriodicWorkPolicy.KEEP,
            request,
        )
    }
}
