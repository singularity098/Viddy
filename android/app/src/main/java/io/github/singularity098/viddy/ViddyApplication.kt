package io.github.singularity098.viddy

import android.app.Application

/**
 * The process: the engine lives here, not in the activity, so the sound
 * (and downloads and exports) carry on while no activity is showing, and
 * an activity that comes back finds everything as it was.
 */
class ViddyApplication : Application() {
    lateinit var store: Store
        private set

    override fun onCreate() {
        super.onCreate()
        store = Store(this)
        MediaBridge.init(this, store)
    }
}
