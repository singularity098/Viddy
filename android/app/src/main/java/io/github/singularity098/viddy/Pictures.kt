package io.github.singularity098.viddy

import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.HandlerThread
import android.provider.MediaStore
import android.util.Log
import android.view.PixelCopy
import android.view.SurfaceView
import io.github.singularity098.viddy.core.PictureToSave
import java.io.File
import java.io.IOException
import java.io.OutputStream

/**
 * Saves what the video shows as a picture, in Pictures/Viddy. (Copied from the
 * screen's surface: mpv's package for Android can write no pictures itself.)
 */
object Pictures {
    private val worker by lazy { Handler(HandlerThread("pictures").apply { start() }.looper) }

    /** [say] is told what came of it, and whether it went wrong. */
    fun save(view: SurfaceView, what: PictureToSave, say: (String, Boolean) -> Unit) {
        val context = view.context.applicationContext
        fun failed(why: Any?) {
            Log.w("viddy", "no picture: $why")
            say("The picture could not be saved", true)
        }
        try {
            val all = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
            PixelCopy.request(view, all, { result ->
                try {
                    if (result != PixelCopy.SUCCESS) throw IOException("PixelCopy: $result")
                    // Without the bars beside the picture.
                    val e = what.edges
                    val (w, h) = (all.width - e.left - e.right) to (all.height - e.top - e.bottom)
                    val picture = if (w > 0 && h > 0) Bitmap.createBitmap(all, e.left, e.top, w, h) else all
                    picture.setHasAlpha(false)
                    val name = write(context, what.name) { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }
                    say("Saved in Pictures/Viddy: $name", false)
                } catch (t: Throwable) {
                    failed(t)
                }
            }, worker)
        } catch (t: Throwable) {
            failed(t)
        }
    }

    /** Gives back the file's name. */
    private fun write(context: Context, title: String, to: (OutputStream) -> Boolean): String {
        val name = title.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_").take(120) + ".png"
        fun checked(done: Boolean) {
            if (!done) throw IOException("it could not be written")
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            @Suppress("DEPRECATION")
            val dir = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_PICTURES), "Viddy")
            dir.mkdirs()
            val base = name.removeSuffix(".png")
            val file = generateSequence(1) { it + 1 }
                .map { File(dir, if (it == 1) name else "$base ($it).png") }
                .first { !it.exists() }
            file.outputStream().use { checked(to(it)) }
            MediaScannerConnection.scanFile(context, arrayOf(file.path), null, null)
            return file.name
        }
        // (Finds a free name by itself.)
        val resolver = context.contentResolver
        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, name)
            put(MediaStore.Images.Media.MIME_TYPE, "image/png")
            put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/Viddy")
            put(MediaStore.Images.Media.IS_PENDING, 1)
        }
        val uri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values) ?: throw IOException("no place for it")
        try {
            (resolver.openOutputStream(uri) ?: throw IOException("it can't be opened")).use { checked(to(it)) }
            resolver.update(uri, ContentValues().apply { put(MediaStore.Images.Media.IS_PENDING, 0) }, null, null)
        } catch (t: Throwable) {
            resolver.delete(uri, null, null)
            throw t
        }
        val saved = resolver.query(uri, arrayOf(MediaStore.Images.Media.DISPLAY_NAME), null, null, null)
        return saved?.use { if (it.moveToFirst()) it.getString(0) else null } ?: name
    }
}
