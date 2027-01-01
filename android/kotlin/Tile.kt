package io.github.wiktorekdev.plugover

import android.annotation.SuppressLint
import android.content.ComponentName
import android.content.Context
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import org.json.JSONObject

/** The tile in the panel that is pulled down from the top: turns sharing on and off. */
class SharingTile : TileService() {
    override fun onStartListening() {
        super.onStartListening()
        shown = this
        refresh()
    }

    override fun onStopListening() {
        shown = null
        super.onStopListening()
    }

    override fun onTileAdded() = added(this, true)

    override fun onTileRemoved() = added(this, false)

    override fun onClick() {
        super.onClick()
        // Nobody else should lend what is plugged in here.
        if (isLocked) unlockAndRun(::flip) else flip()
    }

    private fun flip() {
        if (!Native.app.start()) return
        Native.tell("flip")
        refresh()
    }

    private fun refresh() {
        val tile = qsTile ?: return
        val now = if (Native.app.start()) Native.tell("tile") else ""
        if (now.isEmpty()) {
            tile.state = Tile.STATE_UNAVAILABLE
        } else {
            val said = JSONObject(now)
            tile.state = if (said.getBoolean("on")) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
            if (Build.VERSION.SDK_INT >= 29) tile.subtitle = said.getString("says")
        }
        tile.updateTile()
    }

    companion object {
        private const val ADDED = "tile"

        @SuppressLint("StaticFieldLeak")
        @Volatile
        private var shown: SharingTile? = null

        /** What it says may have changed while the panel is open. */
        fun changed() {
            Handler(Looper.getMainLooper()).post { shown?.refresh() }
        }

        private fun memory(context: Context) = context.getSharedPreferences("android", Context.MODE_PRIVATE)

        private fun added(context: Context, on: Boolean) = memory(context).edit().putBoolean(ADDED, on).apply()

        /** Android can be asked to add it, and it is not there yet. */
        fun offered(context: Context) = Build.VERSION.SDK_INT >= 33 && !television(context) && !memory(context).getBoolean(ADDED, false)

        fun offer(activity: MainActivity) {
            if (Build.VERSION.SDK_INT < 33) return
            val bar = activity.getSystemService(android.app.StatusBarManager::class.java)
            bar.requestAddTileService(ComponentName(activity, SharingTile::class.java), "Plugover", Icon.createWithResource(activity, R.drawable.ic_notification), activity.mainExecutor) {
                // Android answers the same to someone who has it already.
                if (it == android.app.StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED || it == android.app.StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED) added(activity, true)
                activity.report()
            }
        }
    }
}
