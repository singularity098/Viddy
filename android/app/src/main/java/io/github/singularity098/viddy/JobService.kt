package io.github.singularity098.viddy

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import io.github.singularity098.viddy.core.JobRow

/**
 * Keeps Android from ending the app while something is saved or exported
 * with another app in front, and shows how far it is.
 */
class JobService : Service() {
    companion object {
        private const val CHANNEL = "jobs"
        private const val ID = 2
        private var running: JobService? = null
        private var rows: List<JobRow> = emptyList()
        private var starting = false
        private var shownAt = 0L

        /** On the UI's thread. */
        fun update(ctx: Context, all: List<JobRow>) {
            rows = all.filter { it.running }
            val s = running
            when {
                rows.isEmpty() -> if (s != null) {
                    s.stopForeground(STOP_FOREGROUND_REMOVE)
                    s.stopSelf()
                    running = null
                }
                s != null -> {
                    val t = System.currentTimeMillis()
                    if (t - shownAt > 900) {
                        shownAt = t
                        s.getSystemService(NotificationManager::class.java).notify(ID, s.build())
                    }
                }
                !starting -> try {
                    starting = true
                    ctx.startForegroundService(Intent(ctx, JobService::class.java))
                } catch (e: RuntimeException) {
                    // Not allowed from the background: it goes on while the
                    // app is in front.
                    starting = false
                    Log.w("viddy", "cannot start the job service", e)
                }
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.channel_jobs), NotificationManager.IMPORTANCE_LOW)
        )
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        starting = false
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(ID, build(), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
            } else {
                startForeground(ID, build())
            }
            running = this
        } catch (e: RuntimeException) {
            Log.w("viddy", "cannot go to the foreground", e)
        }
        // Done before the service had started.
        if (rows.isEmpty()) update(this, emptyList())
        return START_NOT_STICKY
    }

    /** Android 15 lets these run six hours a day. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        running = null
        stopSelf()
    }

    override fun onDestroy() {
        if (running === this) running = null
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun build(): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, ViddyActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val j = rows.firstOrNull()
        val more = if (rows.size > 1) " (+${rows.size - 1})" else ""
        val b = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_viddy)
            .setContentTitle((j?.title ?: getString(R.string.app_name)) + more)
            .setContentText(j?.text.orEmpty())
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .setCategory(Notification.CATEGORY_PROGRESS)
        if (j != null) b.setProgress(1000, (j.fraction * 1000).toInt().coerceIn(0, 1000), j.fraction <= 0f)
        return b.build()
    }
}
