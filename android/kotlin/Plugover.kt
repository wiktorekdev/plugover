package io.github.wiktorekdev.plugover

import android.app.Application
import android.app.UiModeManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration

/** The process, whether Android started it for the screens, the service or a USB device. */
class Plugover : Application() {
    lateinit var usb: Usb
        private set

    override fun onCreate() {
        super.onCreate()
        Native.app = this
        val tv = (getSystemService(Context.UI_MODE_SERVICE) as UiModeManager).currentModeType == Configuration.UI_MODE_TYPE_TELEVISION
        Native.tell("start", "dir" to filesDir.path, "name" to deviceName(this), "tv" to tv, "usb" to packageManager.hasSystemFeature(PackageManager.FEATURE_USB_HOST))
        usb = Usb(this)
        usb.watch()
    }
}

/** Shares again after the device was turned on or the app was updated, if it did before. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (Native.tell("begin", "boot" to (intent.action == Intent.ACTION_BOOT_COMPLETED)) == "serve") {
            SenderService.start(context)
        }
    }
}
