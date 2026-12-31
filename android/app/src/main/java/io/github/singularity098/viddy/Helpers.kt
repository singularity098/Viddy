package io.github.singularity098.viddy

import android.annotation.SuppressLint
import android.content.Context
import android.system.ErrnoException
import android.system.Os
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
        try {
            renew(context, File(base, "yt-dlp/yt-dlp"))
        } catch (e: Exception) {
            Log.w("viddy", "the newer yt-dlp can't be unpacked", e)
        }
        val python = File(base, "packages/python/usr")
        val ffmpeg = File(base, "packages/ffmpeg/usr")
        val bin = context.applicationInfo.nativeLibraryDir
        val filters = File(context.noBackupFilesDir, "filters")
        try {
            link(File(bin, "libviddy_avfilter.so"), File(filters, "libavfilter.so.10"))
        } catch (e: Exception) {
            Log.w("viddy", "exports have no motion filter", e)
        }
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
            filters = filters.path,
        )
    }

    /**
     * The package can only hold libraries named lib*.so, but FFmpeg looks for
     * this one with its version. (Where the package is unpacked changes with
     * each update.)
     */
    private fun link(library: File, name: File) {
        val now = try { Os.readlink(name.path) } catch (_: ErrnoException) { null }
        if (now == library.path) return
        name.parentFile?.mkdirs()
        if (now != null) Os.remove(name.path)
        Os.symlink(library.path, name.path)
    }

    /**
     * After an update of Viddy, the yt-dlp that came with it, if that is
     * newer than the one unpacked before or fetched since.
     */
    @SuppressLint("DiscouragedApi")
    private fun renew(context: Context, ytdlp: File) {
        // (By name: a debug build made without a connection has none.)
        val id = context.resources.getIdentifier("ytdlp_version", "raw", context.packageName)
        if (id == 0) return
        val ours = context.resources.openRawResource(id).bufferedReader().use { it.readText().trim() }
        val mark = File(ytdlp.parentFile, "unpacked")
        val unpacked = if (mark.exists()) mark.readText() else ""
        val fetched = YoutubeDL.getInstance().version(context).orEmpty()
        // (Dates, as 2026.12.12.)
        if (ours <= maxOf(unpacked, fetched)) return
        val new = File(ytdlp.parentFile, "new")
        context.resources.openRawResource(com.yausername.youtubedl_android.R.raw.ytdlp).use { from ->
            new.outputStream().use { from.copyTo(it) }
        }
        check(new.renameTo(ytdlp))
        mark.writeText(ours)
        Log.i("viddy", "yt-dlp is now $ours")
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
