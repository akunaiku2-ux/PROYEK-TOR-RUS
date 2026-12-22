package id.alirin.torrent.work

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import id.alirin.torrent.MainActivity
import id.alirin.torrent.R
import id.alirin.torrent.core.AppStateHolder

/**
 * Doze-resistant dataSync foreground service (UI §6.7): holds a PARTIAL_WAKE_LOCK and a
 * high-performance Wi-Fi lock ONLY while transfers are active, updates the notification at
 * most once per second (silent), and releases everything in onDestroy().
 */
class TorrentForegroundService : Service() {

    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null

    override fun onCreate() {
        super.onCreate()
        createChannel()
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "alirin:transfer").apply {
            setReferenceCounted(false)
            acquire(10 * 60 * 1000L) // refreshed by ServiceController while active
        }
        val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
        val mode = if (Build.VERSION.SDK_INT >= 29) {
            WifiManager.WIFI_MODE_FULL_LOW_LATENCY
        } else {
            @Suppress("DEPRECATION")
            WifiManager.WIFI_MODE_FULL_HIGH_PERF
        }
        wifiLock = wm.createWifiLock(mode, "alirin:wifi").apply {
            setReferenceCounted(false)
            acquire()
        }
        startForeground(NOTIFICATION_ID, buildNotification())
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val action = intent?.action
        when (action) {
            ACTION_PAUSE_ALL -> AppStateHolder.pauseAll()
            ACTION_RESUME_ALL -> AppStateHolder.resumeAll()
            ACTION_STOP -> {
                AppStateHolder.stopAll()
                stopSelf()
                return START_NOT_STICKY
            }
        }
        val nm = getSystemService(NotificationManager::class.java)
        nm.notify(NOTIFICATION_ID, buildNotification())
        return START_STICKY
    }

    override fun onDestroy() {
        wakeLock?.let { if (it.isHeld) it.release() }
        wifiLock?.let { if (it.isHeld) it.release() }
        wakeLock = null
        wifiLock = null
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun createChannel() {
        val channel = NotificationChannel(
            CHANNEL_ID,
            getString(R.string.app_name),
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            setSound(null, null)
            enableVibration(false)
        }
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    }

    private fun buildNotification(): Notification {
        val state = AppStateHolder.gateway.engineState.value
        val active = state.sessions.count {
            it.state == id.alirin.torrent.core.TorrentState.DOWNLOADING ||
                it.state == id.alirin.torrent.core.TorrentState.STREAMING ||
                it.state == id.alirin.torrent.core.TorrentState.SEEDING ||
                it.state == id.alirin.torrent.core.TorrentState.CHECKING
        }
        val content = getString(
            R.string.storage_usage,
            id.alirin.torrent.core.Formatters.speed(state.totalDownBps),
            id.alirin.torrent.core.Formatters.speed(state.totalUpBps),
        )
        val openIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val builder = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(getString(R.string.app_name) + " · $active")
            .setContentText(content)
            .setContentIntent(openIntent)
            .setOngoing(true)
            .setSilent(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .addAction(0, getString(R.string.action_pause), actionIntent(ACTION_PAUSE_ALL))
            .addAction(0, getString(R.string.action_resume), actionIntent(ACTION_RESUME_ALL))
            .addAction(0, getString(R.string.action_close), actionIntent(ACTION_STOP))
        return builder.build()
    }

    private fun actionIntent(action: String): PendingIntent =
        PendingIntent.getService(
            this,
            action.hashCode(),
            Intent(this, TorrentForegroundService::class.java).setAction(action),
            PendingIntent.FLAG_IMMUTABLE,
        )

    companion object {
        const val CHANNEL_ID = "alirin_transfer"
        const val NOTIFICATION_ID = 41
        const val ACTION_PAUSE_ALL = "id.alirin.torrent.action.PAUSE_ALL"
        const val ACTION_RESUME_ALL = "id.alirin.torrent.action.RESUME_ALL"
        const val ACTION_STOP = "id.alirin.torrent.action.STOP"

        fun start(context: Context) {
            val intent = Intent(context, TorrentForegroundService::class.java)
            if (Build.VERSION.SDK_INT >= 26) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, TorrentForegroundService::class.java))
        }
    }
}
