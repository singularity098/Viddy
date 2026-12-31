package io.github.singularity098.viddy

import android.content.Context
import android.util.Log
import com.yausername.ffmpeg.FFmpeg
import com.yausername.youtubedl_android.YoutubeDL
import io.github.singularity098.viddy.core.Engine
import io.github.singularity098.viddy.core.Program
import java.io.File

/**
 * The programs in the package: yt-dlp with its Python and QuickJS, and
 * FFmpeg. youtubedl-android unpacks them (the first time, which takes
 * some seconds) and keeps yt-dlp up to date; the engine runs them itself,
 * told here where they are.
 */
object Helpers {
    /** Slow: not on the UI's thread. */
    fun prepare(context: Context, engine: Engine) {
        try {
            YoutubeDL.getInstance().init(context)
            FFmpeg.getInstance().init(context)
        } catch (e: Throwable) {
            Log.e("viddy", "yt-dlp or FFmpeg can't be unpacked", e)
            return
        }
        val base = File(context.noBackupFilesDir, "youtubedl-android")
        val python = File(base, "packages/python/usr")
        val ffmpeg = File(base, "packages/ffmpeg/usr")
        val bin = context.applicationInfo.nativeLibraryDir
        engine.setTools(
            ffmpeg = "$bin/libffmpeg.so",
            ffprobe = "$bin/libffprobe.so",
            ytdlp = Program("$bin/libpython.so", listOf(File(base, "yt-dlp/yt-dlp").path)),
            qjs = "$bin/libqjs.so",
            env = mapOf(
                "LD_LIBRARY_PATH" to "$python/lib:$ffmpeg/lib",
                "SSL_CERT_FILE" to "$python/etc/tls/cert.pem",
                "PYTHONHOME" to python.path,
                "PATH" to "${System.getenv("PATH")}:$bin",
                "HOME" to context.filesDir.path,
                "TMPDIR" to context.cacheDir.path,
                "XDG_CACHE_HOME" to context.cacheDir.path,
            ),
        )
    }

    /** Fetches the newest yt-dlp; its version, or null when it failed. Slow. */
    fun update(context: Context, engine: Engine): String? = try {
        YoutubeDL.getInstance().updateYoutubeDL(context, YoutubeDL.UpdateChannel.STABLE)
        engine.ytdlpVersion()
    } catch (e: Throwable) {
        Log.w("viddy", "yt-dlp can't be updated", e)
        null
    }
}
