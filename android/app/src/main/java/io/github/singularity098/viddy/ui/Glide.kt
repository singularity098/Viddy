package io.github.singularity098.viddy.ui

import kotlin.math.abs
import kotlin.math.exp

/**
 * The position between the times it is told, so that its marker moves at every
 * frame. It runs on at the video's speed, and what it is off by goes little by
 * little; only a seek makes it jump. (The desktop's is `glide.rs`: the same.)
 */
internal class Glide(start: Double) {
    /** Seconds. */
    var at = start
        private set
    private var told = start

    /** Seconds played since then. */
    private var since = 0.0
    private var last: Long? = null

    val arrived get() = at == told

    /** Time that passed while it stood still doesn't count. */
    fun wake() {
        last = null
    }

    /** A frame at [nanos]; [speed] is 0 while nothing moves. */
    fun frame(nanos: Long, position: Double, speed: Double) {
        val dt = last?.let { (nanos - it) / 1e9 }?.coerceIn(0.0, 0.25) ?: 0.0
        last = nanos
        val far = 0.25 * maxOf(1.0, speed)
        if (position != told || speed == 0.0) {
            told = position
            since = 0.0
        } else {
            // (Not on and on, should the video be stuck.)
            since = minOf(since + dt * speed, far)
        }
        at += dt * speed
        val off = told + since - at
        at = if (abs(off) > far || (speed == 0.0 && abs(off) < 0.001)) {
            told + since
        } else {
            at + off * (1 - exp(-dt / if (speed == 0.0) 0.05 else 0.3))
        }
    }
}
