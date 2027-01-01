package io.github.wiktorekdev.plugover

import android.accessibilityservice.AccessibilityService
import android.content.Intent
import android.view.KeyEvent
import android.view.accessibility.AccessibilityEvent

/**
 * Sees the keys of keyboards that Android uses itself, which it shows to no other kind of app. Rust says
 * which of them a receiver gets (src/android/keys.rs); everything else goes on to Android. It asks for
 * nothing on the screen and can read nothing there (res/xml/keys.xml).
 */
class KeyService : AccessibilityService() {
    override fun onServiceConnected() = turned(this)

    override fun onUnbind(intent: Intent?): Boolean {
        turned(null)
        return false
    }

    override fun onKeyEvent(event: KeyEvent): Boolean =
        event.action != KeyEvent.ACTION_MULTIPLE && Native.key(event.deviceId, event.scanCode, event.action == KeyEvent.ACTION_DOWN)

    override fun onAccessibilityEvent(event: AccessibilityEvent?) = Unit

    override fun onInterrupt() = Unit

    private fun turned(now: KeyService?) {
        current = now
        // Before the user is in, there is nothing to tell; the first look does.
        if (Native.app.start()) Native.app.usb.refresh()
    }

    companion object {
        @Volatile
        var current: KeyService? = null
            private set
    }
}
