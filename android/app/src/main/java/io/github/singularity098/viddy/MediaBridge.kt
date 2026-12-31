package io.github.singularity098.viddy

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import io.github.singularity098.viddy.core.NowState
import io.github.singularity098.viddy.core.PlayState
import kotlin.math.abs

/**
 * What Android knows of what plays: a media session (lock screen, the
 * notification's controls, headset and Bluetooth buttons, Android Auto...),
 * audio focus (a call or another player pauses Viddy), and headphones
 * being unplugged (pauses too). The foreground [PlaybackService] runs
 * while something plays, so Android lets it go on in the background.
 *
 * Everything here runs on the main thread; the engine's updates are
 * posted to it.
 */
object MediaBridge {
    private val main = Handler(Looper.getMainLooper())

    var session: MediaSession? = null
        private set
    var title = ""
        private set
    var info = ""
        private set
    private var duration = -1L
    var state = PlayState.CLOSED
        private set
    /** Where it was when Android was last told, and when that was. */
    private var toldPosition = 0L
    private var toldAt = 0L
    private var speed = 1f

    private lateinit var audio: AudioManager
    private lateinit var focusRequest: AudioFocusRequest
    private var pausedForFocus = false
    private var noisyRegistered = false
    private lateinit var store: Store

    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
                store.send { setPaused(true) }
            }
        }
    }

    fun init(ctx: Context, store: Store) {
        if (session != null) return
        this.store = store
        audio = ctx.getSystemService(AudioManager::class.java)
        val s = MediaSession(ctx, "Viddy")
        s.setCallback(object : MediaSession.Callback() {
            override fun onPlay() = store.send { setPaused(false) }
            override fun onPause() = store.send { setPaused(true) }
            override fun onStop() = store.send { stop() }
            override fun onSkipToNext() = store.send { next() }
            override fun onSkipToPrevious() = store.send { previous() }
            override fun onSeekTo(pos: Long) = store.send { seek(pos.coerceAtLeast(0) / 1000.0) }
        })
        s.setSessionActivity(
            PendingIntent.getActivity(
                ctx, 0, Intent(ctx, ViddyActivity::class.java),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        )
        session = s
        setState(PlaybackState.STATE_STOPPED, 0)
        val attrs = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
            .build()
        focusRequest = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(attrs)
            .setOnAudioFocusChangeListener(::focusChanged, main)
            .build()
    }

    /** What plays changed (called from the engine's thread). */
    fun update(ctx: Context, now: NowState) {
        main.post {
            if (session == null) return@post
            val length = if (now.seekable) (now.duration * 1000).toLong() else -1L
            if (now.title != title || now.info != info || length != duration) {
                title = now.title
                info = now.info
                duration = length
                publishMetadata()
                PlaybackService.refresh()
            }
            val at = (now.position * 1000).toLong()
            val expected = if (state == PlayState.PLAYING) {
                toldPosition + ((SystemClock.elapsedRealtime() - toldAt) * speed).toLong()
            } else {
                toldPosition
            }
            // Android counts on by itself: told again only when it is off.
            if (now.state != state || now.speed.toFloat() != speed || abs(at - expected) > 1500) {
                speed = now.speed.toFloat()
                setPlayback(ctx, now.state, at)
            }
        }
    }

    private fun publishMetadata() {
        val b = MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE, title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, info)
        if (duration >= 0) b.putLong(MediaMetadata.METADATA_KEY_DURATION, duration)
        session?.setMetadata(b.build())
    }

    private fun setPlayback(ctx: Context, newState: PlayState, positionMs: Long) {
        val s = session ?: return
        val was = state
        state = newState
        when (newState) {
            PlayState.PLAYING -> {
                setState(PlaybackState.STATE_PLAYING, positionMs)
                if (!s.isActive) s.isActive = true
                if (was != PlayState.PLAYING) {
                    pausedForFocus = false
                    audio.requestAudioFocus(focusRequest)
                    if (!noisyRegistered) {
                        ctx.registerReceiver(noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
                        noisyRegistered = true
                    }
                }
                PlaybackService.start(ctx)
            }
            PlayState.PAUSED -> {
                setState(PlaybackState.STATE_PAUSED, positionMs)
                unregisterNoisy(ctx)
                PlaybackService.refresh()
            }
            PlayState.CLOSED -> {
                setState(PlaybackState.STATE_STOPPED, 0)
                unregisterNoisy(ctx)
                // Stopped while a call had it paused: it isn't to start again after.
                pausedForFocus = false
                audio.abandonAudioFocusRequest(focusRequest)
                PlaybackService.stop(ctx)
            }
        }
    }

    fun release(ctx: Context) {
        main.post {
            PlaybackService.stop(ctx)
            unregisterNoisy(ctx)
            if (::audio.isInitialized) audio.abandonAudioFocusRequest(focusRequest)
            session?.let {
                it.isActive = false
                it.release()
            }
            session = null
        }
    }

    private fun setState(s: Int, positionMs: Long) {
        toldPosition = positionMs
        toldAt = SystemClock.elapsedRealtime()
        val actions = PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
            PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_STOP or
            PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or
            PlaybackState.ACTION_SEEK_TO
        session?.setPlaybackState(
            PlaybackState.Builder()
                .setActions(actions)
                .setState(
                    s, positionMs,
                    if (s == PlaybackState.STATE_PLAYING) speed else 0f,
                    SystemClock.elapsedRealtime(),
                )
                .build()
        )
    }

    private fun unregisterNoisy(ctx: Context) {
        if (noisyRegistered) {
            try {
                ctx.unregisterReceiver(noisy)
            } catch (ignored: IllegalArgumentException) {
                // Not registered after all.
            }
            noisyRegistered = false
        }
    }

    private fun focusChanged(change: Int) {
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS -> {
                pausedForFocus = false
                store.send { setPaused(true) }
            }
            // A call, a navigation prompt: pause, and carry on after.
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT,
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> if (state == PlayState.PLAYING) {
                pausedForFocus = true
                store.send { setPaused(true) }
            }
            AudioManager.AUDIOFOCUS_GAIN -> if (pausedForFocus) {
                pausedForFocus = false
                store.send { setPaused(false) }
            }
        }
    }
}
