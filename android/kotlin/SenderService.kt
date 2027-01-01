package io.github.wiktorekdev.plugover

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager

/** Keeps the process alive while it shares; the work is in Rust. */
class SenderService : Service() {
    private lateinit var multicast: WifiManager.MulticastLock
    private val awake = mutableListOf<Pair<() -> Unit, () -> Unit>>()
    private var held = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        Native.app.start()
        val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
        // Without it Android drops the questions of receivers looking for senders.
        multicast = wifi.createMulticastLock("plugover").apply { setReferenceCounted(false); acquire() }
        val cpu = (getSystemService(Context.POWER_SERVICE) as PowerManager).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "plugover:devices")
        awake += { cpu.acquire() } to { cpu.release() }
        // Wi-Fi that naps between packets makes a wheel feel late.
        @Suppress("DEPRECATION")
        val modes = listOf(WifiManager.WIFI_MODE_FULL_HIGH_PERF) + if (Build.VERSION.SDK_INT >= 29) listOf(WifiManager.WIFI_MODE_FULL_LOW_LATENCY) else emptyList()
        for (mode in modes) {
            val lock = wifi.createWifiLock(mode, "plugover:devices")
            awake += { lock.acquire() } to { lock.release() }
        }
        current = this
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            Native.tell("stop")
            return START_NOT_STICKY
        }
        val note = notification(this, said.first, said.second)
        if (Build.VERSION.SDK_INT >= 29) startForeground(NOTE, note, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE) else startForeground(NOTE, note)
        Native.tell("service", "running" to true)
        return START_STICKY
    }

    override fun onDestroy() {
        current = null
        Native.tell("service", "running" to false)
        keep(false)
        multicast.release()
        super.onDestroy()
    }

    @Synchronized
    private fun keep(on: Boolean) {
        if (on == held) return
        held = on
        awake.forEach { (acquire, release) -> if (on) acquire() else release() }
    }

    companion object {
        private const val NOTE = 1
        private const val CHANNEL = "sharing"
        private const val STOP = "io.github.wiktorekdev.plugover.STOP"

        @Volatile
        private var current: SenderService? = null

        @Volatile
        private var said = "Sharing is on" to ""

        fun intent(context: Context) = Intent(context, SenderService::class.java)

        fun start(context: Context) {
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(intent(context)) else context.startService(intent(context))
        }

        fun hold(on: Boolean) {
            current?.keep(on)
        }

        fun say(title: String, text: String) {
            said = title to text
            SharingTile.changed()
            val service = current ?: return
            manager(service).notify(NOTE, notification(service, title, text))
        }

        private fun manager(context: Context) = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

        private fun notification(context: Context, title: String, text: String): Notification {
            manager(context).createNotificationChannel(NotificationChannel(CHANNEL, "Sharing", NotificationManager.IMPORTANCE_LOW).apply {
                description = "Shown while other computers can use the devices plugged in here"
                setShowBadge(false)
            })
            val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
            val stop = PendingIntent.getService(context, 1, intent(context).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
            // Several devices in use take a line each.
            val lines = title.lines()
            return Notification.Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(if (lines.size > 1) "${lines.size} devices are used" else title)
                .setContentText(if (lines.size > 1) lines.joinToString(", ") else text)
                .setStyle(if (lines.size > 1) Notification.BigTextStyle().bigText(title) else null)
                .setColor(0xff7c3aed.toInt())
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setShowWhen(false)
                .setContentIntent(open)
                .addAction(Notification.Action.Builder(null, "Stop sharing", stop).build())
                .apply { if (Build.VERSION.SDK_INT >= 31) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE) }
                .build()
        }
    }
}
