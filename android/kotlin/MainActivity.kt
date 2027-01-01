package io.github.wiktorekdev.plugover

import android.Manifest
import android.annotation.SuppressLint
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.view.View
import android.view.WindowInsetsController
import dev.rune.RuneActivity

/** Where Rune draws the screens (src/app/), and what has to ask the user things. */
class MainActivity : RuneActivity() {
    /** The webcam that waits for the camera permission. */
    private var webcam: String? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        Native.app.start()
        super.onCreate(savedInstanceState)
        webcam = savedInstanceState?.getString(WEBCAM)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(WEBCAM, webcam)
    }

    override fun onResume() {
        super.onResume()
        current = this
        edges()
        // Any of it may have been changed in Android's settings meanwhile.
        report()
        Native.app.usb.refresh()
    }

    override fun onStart() {
        super.onStart()
        Native.tell("visible", "on" to true)
    }

    override fun onStop() {
        Native.tell("visible", "on" to false)
        super.onStop()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        edges()
    }

    /** The clock and Android's buttons are drawn right over the app. It is dark at the top in both themes. */
    @Suppress("DEPRECATION")
    private fun edges() {
        val night = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        val light = chosen == "light" || chosen == "system" && !night
        if (Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false
        if (Build.VERSION.SDK_INT >= 30) {
            val dark = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            window.insetsController?.setSystemBarsAppearance(if (light) dark else 0, dark or WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS)
        } else {
            val dark = View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
            val others = window.decorView.systemUiVisibility and (dark or View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR).inv()
            window.decorView.systemUiVisibility = if (light) others or dark else others
        }
    }

    override fun onDestroy() {
        if (current === this) current = null
        super.onDestroy()
    }

    fun report() {
        Native.tell(
            "allowed",
            "notifications" to (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).areNotificationsEnabled(),
            "background" to (getSystemService(Context.POWER_SERVICE) as PowerManager).isIgnoringBatteryOptimizations(packageName),
            // A television has no battery to save, and answers the question with an empty screen.
            "can_ask_background" to (!television(this) && batteryQuestion().resolveActivity(packageManager) != null),
            "can_add_tile" to SharingTile.offered(this),
        )
    }

    @SuppressLint("BatteryLife")
    private fun batteryQuestion() = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.fromParts("package", packageName, null))

    fun askBackground() = startActivity(batteryQuestion())

    fun askNotifications() {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED && !refused(Manifest.permission.POST_NOTIFICATIONS)) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), NOTIFICATIONS)
        } else {
            startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName))
        }
    }

    fun askCamera(device: String) {
        webcam = device
        if (refused(Manifest.permission.CAMERA)) {
            startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))
        } else {
            requestPermissions(arrayOf(Manifest.permission.CAMERA), CAMERA)
        }
    }

    /** Android no longer shows its question after two refusals; then only its settings are left. */
    private fun refused(permission: String) =
        getPreferences(MODE_PRIVATE).getBoolean(permission, false) && !shouldShowRequestPermissionRationale(permission)

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        // Empty when the question was interrupted, which is no answer.
        permissions.forEach { getPreferences(MODE_PRIVATE).edit().putBoolean(it, true).apply() }
        report()
        val device = webcam
        if (requestCode == CAMERA && device != null && grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED) {
            webcam = null
            Native.ask("""{"ask":"permit","device":"$device"}""")
        }
    }

    companion object {
        private const val NOTIFICATIONS = 71
        private const val CAMERA = 72
        private const val WEBCAM = "webcam"

        @Volatile
        var current: MainActivity? = null
            private set

        @Volatile
        private var chosen = "system"

        fun look(theme: String) {
            chosen = theme
            current?.run { runOnUiThread(::edges) }
        }
    }
}
