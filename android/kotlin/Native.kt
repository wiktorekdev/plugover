package io.github.wiktorekdev.plugover

import android.content.Context
import android.content.Intent
import android.os.ParcelFileDescriptor
import android.provider.Settings
import android.util.Log
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/** The way to and from Rust, where everything is decided (src/android/). */
object Native {
    lateinit var app: Plugover

    /** Tells Rust what happened. */
    @JvmStatic
    external fun hear(event: String): String

    /** A key of a keyboard, by the kernel's number for it. True when a receiver gets it, so Android must not. */
    @JvmStatic
    external fun key(keyboard: Int, code: Int, down: Boolean): Boolean

    fun tell(event: String, vararg what: Pair<String, Any?>): String =
        hear(JSONObject().put("event", event).apply { what.forEach { (k, v) -> put(k, v ?: JSONObject.NULL) } }.toString())

    /** Does what Rust asks for, on whatever thread it asks. The answer starts with `+`, or with `-` when it is why not. */
    @JvmStatic
    @Suppress("unused")
    fun ask(request: String): String = try {
        "+" + answer(JSONObject(request))
    } catch (e: Exception) {
        Log.w("Plugover", request.take(200), e)
        "-" + (e.message ?: e.javaClass.simpleName)
    }

    private fun answer(r: JSONObject): String {
        when (val what = r.getString("ask")) {
            "serve" -> SenderService.start(app)
            "unserve" -> app.stopService(SenderService.intent(app))
            "say" -> SenderService.say(r.getString("title"), r.getString("text"))
            "hold" -> SenderService.hold(r.getBoolean("on"))
            "permit" -> app.usb.permit(r.getString("device"))
            "offer" -> app.usb.offer(r.getBoolean("on"))
            "look" -> MainActivity.look(r.getString("theme"))
            "notifications" -> onScreen { it.askNotifications() }
            "background" -> onScreen { it.askBackground() }
            "tile" -> onScreen(SharingTile::offer)
            "keys" -> onScreen { it.startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
            "storage" -> onScreen { it.startActivity(Intent(Settings.ACTION_INTERNAL_STORAGE_SETTINGS)) }
            "fetch" -> return fetch(r.getString("url"), if (r.isNull("file")) null else File(r.getString("file")))
            "install" -> Installer.install(app, File(r.getString("file")))
            else -> error("Android was asked for $what")
        }
        return ""
    }

    private fun onScreen(what: (MainActivity) -> Unit) {
        val activity = MainActivity.current ?: error("Open Plugover on this device first")
        activity.runOnUiThread { what(activity) }
    }

    /** An open file of the USB device, which is Rust's to close, or -1. */
    @JvmStatic
    @Suppress("unused")
    fun open(name: String): Int = try {
        app.usb.open(name)?.let { connection ->
            // A copy stays open without the connection.
            val copy = ParcelFileDescriptor.fromFd(connection.fileDescriptor)
            connection.close()
            copy.detachFd()
        } ?: -1
    } catch (e: Exception) {
        Log.w("Plugover", "opening $name", e)
        -1
    }

    private fun fetch(url: String, file: File?): String {
        val c = URL(url).openConnection() as HttpURLConnection
        try {
            c.connectTimeout = 20_000
            c.readTimeout = 30_000
            c.setRequestProperty("User-Agent", "Plugover")
            val code = c.responseCode
            check(code == 200) { "${c.url.host} answered $code" }
            return c.inputStream.use { from ->
                if (file == null) return@use from.bufferedReader().readText()
                file.outputStream().use { from.copyTo(it) }
                ""
            }
        } finally {
            c.disconnect()
        }
    }

    init {
        System.loadLibrary("plugover_android")
    }
}

/** What this device is called in Android's settings. */
fun deviceName(context: Context): String =
    android.provider.Settings.Global.getString(context.contentResolver, "device_name")?.takeIf { it.isNotBlank() } ?: android.os.Build.MODEL
