package io.github.wiktorekdev.plugover

import android.Manifest
import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.hardware.input.InputManager
import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbDeviceConnection
import android.hardware.usb.UsbManager
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.HandlerThread
import android.os.storage.StorageManager
import android.view.InputDevice
import org.json.JSONArray
import org.json.JSONObject

/** Tells Rust what is plugged in, and asks the user for it. */
class Usb(private val app: Plugover) {
    private val manager = app.getSystemService(Context.USB_SERVICE) as UsbManager
    private val inputs = app.getSystemService(Context.INPUT_SERVICE) as InputManager
    private val storage = app.getSystemService(Context.STORAGE_SERVICE) as StorageManager
    /** Asking about devices waits for other processes. */
    private val aside = Handler(HandlerThread("usb").apply { start() }.looper)
    private val looking = Runnable(::look)

    fun watch() {
        val changed = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) = refresh()
        }
        val usb = IntentFilter(UsbManager.ACTION_USB_DEVICE_ATTACHED).apply {
            addAction(UsbManager.ACTION_USB_DEVICE_DETACHED)
            addAction(PERMIT)
        }
        val drives = IntentFilter(Intent.ACTION_MEDIA_MOUNTED).apply {
            addAction(Intent.ACTION_MEDIA_UNMOUNTED)
            addAction(Intent.ACTION_MEDIA_EJECT)
            addAction(Intent.ACTION_MEDIA_REMOVED)
            addAction(Intent.ACTION_MEDIA_BAD_REMOVAL)
            addDataScheme("file")
        }
        for (filter in listOf(usb, drives)) {
            if (Build.VERSION.SDK_INT >= 33) app.registerReceiver(changed, filter, Context.RECEIVER_NOT_EXPORTED)
            else app.registerReceiver(changed, filter)
        }
        // A pad is there as an input device a little after it is there as a USB device.
        inputs.registerInputDeviceListener(object : InputManager.InputDeviceListener {
            override fun onInputDeviceAdded(id: Int) = refresh()
            override fun onInputDeviceChanged(id: Int) = Unit
            override fun onInputDeviceRemoved(id: Int) = refresh()
        }, aside)
        refresh()
    }

    /** Changes come in bursts; one look answers for all of one. */
    fun refresh() {
        aside.removeCallbacks(looking)
        aside.postDelayed(looking, 60)
    }

    private fun look() {
        val devices = JSONArray()
        for (d in manager.deviceList.values) devices.put(describe(d))
        val mounted = storage.storageVolumes.filter { it.isRemovable && it.state in listOf(Environment.MEDIA_MOUNTED, Environment.MEDIA_MOUNTED_READ_ONLY) }
        Native.tell("devices", "devices" to devices, "keyboards" to keyboards(), "keys" to (KeyService.current != null), "mounted" to JSONArray(mounted.map { JSONObject().put("id", it.uuid ?: "").put("label", it.getDescription(app)) }))
    }

    /** Keyboards Android uses itself. One that is in the list of USB devices too is better lent as that. */
    private fun keyboards() = JSONArray(inputs.inputDeviceIds.toList().mapNotNull(inputs::getInputDevice).filter { k ->
        !k.isVirtual && (Build.VERSION.SDK_INT < 29 || k.isExternal) && k.keyboardType == InputDevice.KEYBOARD_TYPE_ALPHABETIC &&
            manager.deviceList.values.none { it.vendorId == k.vendorId && it.productId == k.productId }
    }.map { JSONObject().put("id", it.id).put("name", it.name).put("vid", it.vendorId).put("pid", it.productId).put("descriptor", it.descriptor) })

    private fun describe(d: UsbDevice): JSONObject {
        val allowed = manager.hasPermission(d)
        val interfaces = JSONArray()
        for (i in (0 until d.interfaceCount).map(d::getInterface).distinctBy { it.id }) {
            interfaces.put(JSONArray(listOf(i.interfaceClass, i.interfaceSubclass, i.interfaceProtocol)))
        }
        return JSONObject()
            .put("name", d.deviceName)
            .put("allowed", allowed)
            .put("vid", d.vendorId)
            .put("pid", d.productId)
            .put("class", d.deviceClass)
            .put("subclass", d.deviceSubclass)
            .put("protocol", d.deviceProtocol)
            .put("version", d.version)
            .put("configurations", d.configurationCount)
            .put("manufacturer", d.manufacturerName ?: JSONObject.NULL)
            .put("product", d.productName ?: JSONObject.NULL)
            // Android keeps this one from apps until the user allows the device.
            .put("serial", (if (allowed) d.serialNumber else null) ?: JSONObject.NULL)
            .put("input", input(d) ?: JSONObject.NULL)
            .put("interfaces", interfaces)
    }

    private fun input(d: UsbDevice): String? {
        val sources = inputs.inputDeviceIds.toList().mapNotNull(inputs::getInputDevice).filter { it.vendorId == d.vendorId && it.productId == d.productId }
        fun any(source: Int) = sources.any { it.supportsSource(source) }
        return when {
            any(InputDevice.SOURCE_GAMEPAD) -> "gamepad"
            any(InputDevice.SOURCE_JOYSTICK) -> "joystick"
            sources.any { it.keyboardType == InputDevice.KEYBOARD_TYPE_ALPHABETIC } -> "keyboard"
            any(InputDevice.SOURCE_MOUSE) -> "mouse"
            else -> null
        }
    }

    fun find(name: String): UsbDevice? = manager.deviceList[name]

    fun open(name: String): UsbDeviceConnection? = find(name)?.takeIf(manager::hasPermission)?.let(manager::openDevice)

    /** Has Android ask whether the app may use the device. */
    fun permit(name: String) {
        val device = find(name) ?: error("It was unplugged")
        if (manager.hasPermission(device)) return refresh()
        // Android gives nobody a webcam who may not use cameras.
        val webcam = (0 until device.interfaceCount).any { device.getInterface(it).interfaceClass == UsbConstants.USB_CLASS_VIDEO }
        if (webcam && app.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            val activity = MainActivity.current ?: error("Open Plugover on this device first")
            return activity.runOnUiThread { activity.askCamera(name) }
        }
        ask(device)
    }

    private fun ask(device: UsbDevice) {
        // Android adds the answer to it, so it has to be mutable.
        val flags = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
        manager.requestPermission(device, PendingIntent.getBroadcast(app, 0, Intent(PERMIT).setPackage(app.packageName), flags))
    }

    /** Whether Android offers the app when something is plugged in. */
    fun offer(on: Boolean) {
        val state = if (on) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED
        app.packageManager.setComponentEnabledSetting(ComponentName(app, UsbActivity::class.java), state, PackageManager.DONT_KILL_APP)
    }

    companion object {
        private const val PERMIT = "io.github.wiktorekdev.plugover.PERMIT"
    }
}

/**
 * What Android opens for a device that was plugged in, once the user chose Plugover for it. That lets the
 * app use the device; there is nothing to show, so whatever is on the screen stays there.
 *
 * While Android starts, it looks for who uses the devices left plugged in before it unlocks the user's
 * apps, and only once. That is why the manifest marks this one as directBootAware: without it those
 * devices would have to be allowed again after every restart.
 */
class UsbActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Else BootReceiver goes on from here.
        if (Native.app.start()) {
            Native.app.usb.refresh()
            if (Native.tell("begin", "boot" to false) == "serve") SenderService.start(this)
        }
        finish()
    }
}
