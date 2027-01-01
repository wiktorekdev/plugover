package io.github.wiktorekdev.plugover

import android.app.Application
import android.app.UiModeManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.os.UserManager

/** The process, whether Android started it for the screens, the service or a USB device. */
class Plugover : Application() {
    lateinit var usb: Usb
        private set

    override fun onCreate() {
        super.onCreate()
        Native.app = this
        if (start()) return
        val unlocked = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (start()) unregisterReceiver(this)
            }
        }
        registerReceiver(unlocked, IntentFilter(Intent.ACTION_USER_UNLOCKED))
    }

    /**
     * Has Rust begin, once. Android starts the process for a USB device while it is still starting
     * itself (see UsbActivity), and keeps the app's files locked until the user is in. False until then.
     */
    @Synchronized
    fun start(): Boolean {
        if (::usb.isInitialized) return true
        if (!(getSystemService(Context.USER_SERVICE) as UserManager).isUserUnlocked) return false
        Native.tell("start", "dir" to filesDir.path, "name" to deviceName(this), "tv" to television(this), "usb" to packageManager.hasSystemFeature(PackageManager.FEATURE_USB_HOST))
        usb = Usb(this)
        usb.watch()
        return true
    }
}

fun television(context: Context): Boolean =
    (context.getSystemService(Context.UI_MODE_SERVICE) as UiModeManager).currentModeType == Configuration.UI_MODE_TYPE_TELEVISION

/** Shares again after the device was turned on or the app was updated, if it did before. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        Native.app.start()
        if (Native.tell("begin", "boot" to (intent.action == Intent.ACTION_BOOT_COMPLETED)) == "serve") {
            SenderService.start(context)
        }
    }
}
