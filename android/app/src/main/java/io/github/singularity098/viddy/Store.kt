package io.github.singularity098.viddy

import android.content.Context
import android.media.MediaScannerConnection
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.view.Surface
import android.widget.Toast
import io.github.singularity098.viddy.core.AddressState
import io.github.singularity098.viddy.core.Engine
import io.github.singularity098.viddy.core.EnhanceState
import io.github.singularity098.viddy.core.JobRow
import io.github.singularity098.viddy.core.Listener
import io.github.singularity098.viddy.core.LookState
import io.github.singularity098.viddy.core.NowState
import io.github.singularity098.viddy.core.SettingsState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/**
 * The app's state, as the Rust engine last told it, for Compose to show;
 * and the one way to the engine. One per process (see [ViddyApplication]).
 *
 * Calls into the engine run in order on a thread of their own ([send]).
 * The engine's updates arrive on its threads and land in StateFlows.
 */
class Store(private val context: Context) : Listener {
    private val engineThread = Executors.newSingleThreadExecutor { r -> Thread(r, "engine-calls") }
    private val dispatcher = engineThread.asCoroutineDispatcher()
    private val main = Handler(Looper.getMainLooper())

    @Volatile
    var engine: Engine? = null
        private set

    private val _now = MutableStateFlow<NowState?>(null)
    val now: StateFlow<NowState?> = _now
    private val _enhance = MutableStateFlow<EnhanceState?>(null)
    val enhance: StateFlow<EnhanceState?> = _enhance
    private val _look = MutableStateFlow<LookState?>(null)
    val look: StateFlow<LookState?> = _look
    private val _jobs = MutableStateFlow<List<JobRow>>(emptyList())
    val jobs: StateFlow<List<JobRow>> = _jobs
    private val _address = MutableStateFlow<AddressState?>(null)
    val address: StateFlow<AddressState?> = _address
    private val _settings = MutableStateFlow<SettingsState?>(null)
    val settings: StateFlow<SettingsState?> = _settings

    /** How large the export would come out, in words. */
    private val _estimate = MutableStateFlow("")
    val estimate: StateFlow<String> = _estimate

    /** yt-dlp and FFmpeg are unpacked. */
    private val _helpers = MutableStateFlow(false)
    val helpers: StateFlow<Boolean> = _helpers

    /** Why nothing works, if the engine did not start. */
    private val _broken = MutableStateFlow<String?>(null)
    val broken: StateFlow<String?> = _broken

    /** An address another app shared, for the dialog to take up. */
    val shared = MutableStateFlow<String?>(null)

    /** The network share just signed in to, for the browser to show. */
    val shareOpened = MutableStateFlow<String?>(null)

    /** Counts the videos other apps handed over: the player comes to the front. */
    val arrivals = MutableStateFlow(0)

    /** The last one opened (`NowState.opened`) that turned the screen by itself, if it was wide. */
    var laidOut = 0u

    /** The video ended, and Viddy is to close then. */
    val closing = MutableSharedFlow<Unit>(extraBufferCapacity = 1)

    // Last, once every field is set: the engine calls back from its start.
    init {
        engineThread.execute {
            try {
                Native.init()
                val e = Engine(
                    context.filesDir.absolutePath,
                    Environment.getExternalStorageDirectory().absolutePath,
                    KeystoreVault(),
                    this,
                )
                synchronized(surfaceLock) {
                    engine = e
                    if (held != 0L) {
                        e.setSurface(held)
                        e.setSurfaceSize(width, height)
                    }
                }
                thread(name = "helpers") {
                    Helpers.prepare(context, e)
                    _helpers.value = true
                }
            } catch (e: Throwable) {
                Log.e("viddy", "the engine did not start", e)
                _broken.value = e.message ?: e.toString()
            }
        }
    }

    /** Runs [f] on the engine, in order with every other call. */
    fun send(f: Engine.() -> Unit) {
        engineThread.execute {
            val e = engine ?: return@execute
            try {
                e.f()
            } catch (t: Throwable) {
                Log.e("viddy", "engine call failed", t)
            }
        }
    }

    /** Asks the engine something, off the UI thread. */
    suspend fun <T> ask(f: Engine.() -> T): T? = withContext(dispatcher) {
        try {
            engine?.f()
        } catch (t: Throwable) {
            Log.e("viddy", "engine call failed", t)
            null
        }
    }

    /**
     * Signs in to a network share, and gives back what went wrong. (Straight
     * to the engine: a server may take its time, and other calls go on.)
     */
    suspend fun openShare(address: String, user: String, password: String, add: Boolean): String? =
        withContext(Dispatchers.IO) {
            val e = engine ?: return@withContext "Viddy has not started yet"
            try {
                val r = e.openShare(address, user, password, add)
                if (r.error.isEmpty()) shareOpened.value = r.path
                r.error.ifEmpty { null }
            } catch (t: Throwable) {
                Log.e("viddy", "signing in failed", t)
                t.message ?: t.toString()
            }
        }

    /** Saves the settings, and stops for good. */
    fun shutdown() {
        // Straight away, not behind other calls: the process is ending.
        try {
            engine?.shutdown()
        } catch (t: Throwable) {
            Log.e("viddy", "shutdown failed", t)
        }
    }

    // ---------------------------------------------------- the surface

    private val surfaceLock = Any()
    private var held = 0L
    private var width = 0
    private var height = 0

    /** On the UI's thread; the surface may go as soon as this returns. */
    fun surface(surface: Surface?) {
        synchronized(surfaceLock) {
            val before = held
            held = if (surface != null) Native.hold(surface) else 0L
            engine?.setSurface(held)
            if (before != 0L) Native.release(before)
        }
    }

    fun surfaceSize(w: Int, h: Int) {
        synchronized(surfaceLock) {
            width = w
            height = h
            engine?.setSurfaceSize(w, h)
        }
        // Frames on their way are still of the old size: drawn again until
        // none is left (paused, nothing else would).
        main.removeCallbacksAndMessages(redraws)
        val soon = SystemClock.uptimeMillis()
        listOf(40L, 120L, 250L, 500L, 1000L, 2000L).forEachIndexed { i, ms ->
            main.postAtTime({ send { redraw(i.toUInt()) } }, redraws, soon + ms)
        }
    }

    private val redraws = Any()

    // ------------------------------------------------- from the engine

    override fun now(state: NowState) {
        _now.value = state
        MediaBridge.update(context, state)
    }

    override fun enhance(state: EnhanceState) {
        _enhance.value = state
    }

    override fun look(state: LookState) {
        _look.value = state
    }

    override fun jobs(rows: List<JobRow>) {
        val before = _jobs.value.filter { it.running }.map { it.id }.toSet()
        _jobs.value = rows
        // What has been written shows in the gallery and other apps.
        rows.filter { it.id in before && !it.running && !it.failed }.forEach { row ->
            send {
                jobFile(row.id)?.let { MediaScannerConnection.scanFile(context, arrayOf(it), null, null) }
            }
        }
        main.post { JobService.update(context, rows) }
    }

    override fun address(state: AddressState) {
        _address.value = state
    }

    override fun estimate(text: String) {
        _estimate.value = text
    }

    override fun settings(state: SettingsState) {
        _settings.value = state
    }

    override fun toast(text: String, error: Boolean) {
        main.post { Toast.makeText(context, text, if (error) Toast.LENGTH_LONG else Toast.LENGTH_SHORT).show() }
    }

    override fun close() {
        closing.tryEmit(Unit)
    }
}
