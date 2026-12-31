package io.github.singularity098.viddy

import android.view.Surface

/**
 * What goes to the Rust library past UniFFI, which can't pass Java objects:
 * the JavaVM (FFmpeg decodes on the phone's hardware through Java) and the
 * surface the video is drawn on. See crates/viddy-android/src/java.rs.
 */
object Native {
    init {
        // The same library UniFFI loads through JNA; loading it here as
        // well lets the JVM find the functions below.
        System.loadLibrary("viddy_android")
    }

    external fun init()

    /** A hold on the surface for [io.github.singularity098.viddy.core.Engine.setSurface]. */
    external fun hold(surface: Surface): Long

    external fun release(held: Long)
}
