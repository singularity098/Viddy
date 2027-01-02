package io.github.singularity098.viddy

import android.Manifest
import android.app.PictureInPictureParams
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.hardware.display.DisplayManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.OpenableColumns
import android.provider.Settings
import android.util.Rational
import android.view.Display
import android.view.KeyEvent
import android.view.OrientationEventListener
import android.view.WindowManager
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.FileProvider
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import io.github.singularity098.viddy.core.Engine
import io.github.singularity098.viddy.core.PlayState
import io.github.singularity098.viddy.core.isAddress
import io.github.singularity098.viddy.ui.Find
import io.github.singularity098.viddy.ui.Host
import io.github.singularity098.viddy.ui.Pose
import io.github.singularity098.viddy.ui.Screen
import io.github.singularity098.viddy.ui.PaintedIcon
import io.github.singularity098.viddy.ui.ViddyIcons
import io.github.singularity098.viddy.ui.ViddyRoot
import io.github.singularity098.viddy.ui.ViddyTheme
import io.github.singularity098.viddy.ui.lookNamed
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * Viddy's one activity: the Compose UI over the engine (which lives in
 * [ViddyApplication], so it outlasts the activity), plus what needs an
 * activity: permissions, the system's pickers, files other apps hand over,
 * hiding the system's bars and turning the screen.
 */
class ViddyActivity : ComponentActivity(), Host {
    private companion object {
        const val PICKING = "picking"
    }

    private val store get() = (application as ViddyApplication).store

    /** What the picker showing is for ("video", "download"...). */
    private var picking: String? = null
    private var hadStorage = false

    /** Many screens change how fast they are as they go. */
    private val displays = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(id: Int) {}
        override fun onDisplayRemoved(id: Int) {}
        override fun onDisplayChanged(id: Int) {
            askForRate()
            tellRefreshRate()
        }
    }
    private var askStorage by mutableStateOf(false)

    override var storageChanged by mutableIntStateOf(0)
        private set
    override var exportFolder by mutableStateOf<String?>(null)
    override var cookies by mutableStateOf("")

    private val pickFolder = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        val which = picking
        picking = null
        if (uri == null) return@registerForActivityResult
        val path = Folders.pathFor(uri)
        if (path == null) {
            toast("Only folders on this device can be used")
            return@registerForActivityResult
        }
        when (which) {
            "video" -> store.send { addVideoDir(path) }
            "download" -> store.send { setDownloadDir(path) }
            "export" -> exportFolder = path
            "exports" -> store.send { setExportDir(path) }
            "shaders" -> store.send { setShaderFolder(path) }
            "presets" -> store.send { setPresetFolder(path) }
        }
    }

    private val pickFile = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        val which = picking
        picking = null
        if (uri == null) return@registerForActivityResult
        when (which) {
            "subtitle", "cookies" -> lifecycleScope.launch {
                // Copied: it may be in the cloud, and is read by path.
                val copy = withContext(Dispatchers.IO) { copyOf(uri, which) }
                when {
                    copy == null -> toast("That file can't be read")
                    which == "subtitle" -> store.send { addSubtitle(copy) }
                    else -> cookies = copy
                }
            }
        }
    }

    private val legacyStorage = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        if (hasStorage()) {
            hadStorage = true
            storageChanged++
        }
        askForNotifications()
    }

    private val notifications = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (event.keyCode == KeyEvent.KEYCODE_F && event.isCtrlPressed && event.action == KeyEvent.ACTION_DOWN) {
            Find.wanted = true
            return true
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        val dark = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(dark, dark)
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            // The picture may use the strip beside the camera.
            window.attributes = window.attributes.apply {
                layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            }
        }
        picking = savedInstanceState?.getString(PICKING)
        hadStorage = hasStorage()
        if (hadStorage) {
            askForNotifications()
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            askStorage = savedInstanceState == null
        } else {
            legacyStorage.launch(
                arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.WRITE_EXTERNAL_STORAGE)
            )
        }
        lifecycleScope.launch { store.closing.collect { leave() } }
        lifecycleScope.launch {
            store.now.map { isWatching() to it?.aspect }.distinctUntilChanged().collect { offerSmall() }
        }
        if (savedInstanceState == null) {
            store.send { begin() }
            take(intent)
        }
        setContent {
            ViddyRoot(store, this)
            if (askStorage) ViddyTheme(lookNamed(store.settings.value?.theme)) {
                AlertDialog(
                    onDismissRequest = {},
                    icon = { PaintedIcon(ViddyIcons.Folder) },
                    title = { Text("Your videos") },
                    text = {
                        Text(
                            "To list your folders and to save videos beside them, Viddy needs access to the " +
                                "files on this device. Android asks for it on a page of its settings: switch it on for Viddy there."
                        )
                    },
                    confirmButton = {
                        TextButton(onClick = {
                            askStorage = false
                            openAllFilesSettings()
                        }) { Text("Allow") }
                    },
                    dismissButton = {
                        TextButton(onClick = {
                            askStorage = false
                            askForNotifications()
                        }) { Text("Later") }
                    },
                )
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    override fun onStart() {
        super.onStart()
        if (posing.canDetectOrientation()) posing.enable()
        askForRate()
        tellRefreshRate()
        getSystemService(DisplayManager::class.java).registerDisplayListener(displays, null)
    }

    override fun onResume() {
        super.onResume()
        elsewhere = false
        // Back from the "All files access" settings page.
        val has = hasStorage()
        if (has && !hadStorage) {
            storageChanged++
            askForNotifications()
        }
        hadStorage = has
    }

    /** Android may end the activity while a picker shows: its answer comes to a new one. */
    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(PICKING, picking)
    }

    override fun onStop() {
        super.onStop()
        val video = store.now.value?.hasVideo == true
        if (video && store.settings.value?.background != true && !isChangingConfigurations) {
            store.send { setPaused(true) }
        }
        posing.disable()
        getSystemService(DisplayManager::class.java).unregisterDisplayListener(displays)
        // Android may end the app from here on without warning.
        store.send { save() }
        store.settings.value?.let { AppIcon.show(this, it.theme) }
    }

    // ------------------------------------------------ the small window

    override var small by mutableStateOf(false)
        private set

    /** Viddy itself shows something else (a picker, the share sheet): no leaving. */
    private var elsewhere = false
        set(value) {
            field = value
            offerSmall()
        }

    private val canBeSmall by lazy { packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE) }

    private fun isWatching() = store.now.value.let { it?.state == PlayState.PLAYING && it.hasVideo }

    private fun smallWindow(): PictureInPictureParams {
        // (As wide or as high as Android allows.)
        val shape = store.now.value?.aspect?.takeIf { it > 0 } ?: (16.0 / 9)
        val b = PictureInPictureParams.Builder()
            .setAspectRatio(Rational((shape.coerceIn(0.42, 2.38) * 1000).toInt(), 1000))
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) b.setAutoEnterEnabled(isWatching() && !elsewhere).setSeamlessResizeEnabled(true)
        return b.build()
    }

    /** From Android 12 on it goes there by itself, as the home gesture is made. */
    private fun offerSmall() {
        if (!canBeSmall) return
        try {
            setPictureInPictureParams(smallWindow())
        } catch (e: RuntimeException) {
            android.util.Log.w("viddy", "no small window", e)
        }
    }

    /** A video that plays goes on in a small window over the other apps. */
    private fun goSmall(): Boolean = try {
        // (False also where the user has switched it off for Viddy.)
        canBeSmall && isWatching() && enterPictureInPictureMode(smallWindow())
    } catch (e: RuntimeException) {
        false
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S && !elsewhere) goSmall()
    }

    override fun onPictureInPictureModeChanged(isInPictureInPictureMode: Boolean, newConfig: Configuration) {
        super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
        small = isInPictureInPictureMode
        // Put away, not opened up again: that is the end of watching.
        if (!small && !lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) store.send { setPaused(true) }
    }

    // ------------------------------------------- from other apps

    private fun take(intent: Intent?) {
        when (intent?.action) {
            Intent.ACTION_VIEW -> intent.data?.let { open(it, outside = true) }
            Intent.ACTION_SEND -> {
                @Suppress("DEPRECATION")
                val uri = intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
                val text = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
                val address = text.split(Regex("\\s+")).firstOrNull { it.startsWith("http") && isAddress(it) }
                when {
                    uri != null -> open(uri, outside = true)
                    address != null -> store.shared.value = address
                    else -> toast("There is no address in that")
                }
            }
        }
    }

    /** [outside]: another app handed it over (Viddy may close at its end). */
    private fun open(uri: Uri, outside: Boolean) {
        fun Engine.start(path: String) = if (outside) openOutside(path) else open(path)
        store.arrivals.value++
        when (uri.scheme) {
            "file" -> uri.path?.let { p -> store.send { start(p) } }
            "content" -> {
                val path = Folders.filePathFor(contentResolver, uri)?.takeIf { File(it).canRead() }
                if (path != null) {
                    store.send { start(path) }
                    return
                }
                // No path we may read: the open file itself, handed to the player.
                lifecycleScope.launch {
                    val name = nameOf(uri).substringBeforeLast('.')
                    val fd = withContext(Dispatchers.IO) {
                        runCatching { contentResolver.openFileDescriptor(uri, "r")?.detachFd() }.getOrNull()
                    }
                    if (fd == null) toast("That file can't be read") else store.send { openStream("fdclose://$fd", name, outside) }
                }
            }
            null -> {}
            else -> store.send { openStream(uri.toString(), uri.lastPathSegment ?: uri.toString(), outside) }
        }
    }

    private fun nameOf(uri: Uri): String = try {
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }
    } catch (e: Exception) {
        null
    } ?: uri.lastPathSegment ?: "Video"

    /** A copy of the file at [uri] under its own name, or null. */
    private fun copyOf(uri: Uri, kind: String): String? = try {
        val dir = File(cacheDir, kind).apply { mkdirs() }
        val file = File(dir, nameOf(uri).replace('/', '_'))
        contentResolver.openInputStream(uri)!!.use { from -> file.outputStream().use { from.copyTo(it) } }
        file.path
    } catch (e: Exception) {
        null
    }

    // ------------------------------------------------------------ Host

    override fun moveToBack() {
        if (!goSmall()) moveTaskToBack(true)
    }

    override fun pickFolder(which: String) {
        picking = which
        elsewhere = true
        try {
            val s = store.settings.value
            val start = when (which) {
                "exports" -> s?.exportDir
                "shaders" -> s?.shaderFolder
                "presets" -> s?.presetFolder
                else -> null
            } ?: s?.downloadDir
            pickFolder.launch(Folders.documentUriFor(start))
        } catch (e: Exception) {
            picking = null
            toast("This device has no folder picker")
        }
    }

    override fun pickFile(which: String) {
        picking = which
        elsewhere = true
        try {
            // (Subtitles and cookies have no types Android knows.)
            pickFile.launch(arrayOf("*/*"))
        } catch (e: Exception) {
            picking = null
            toast("This device has no file picker")
        }
    }

    override fun share(path: String) {
        elsewhere = true
        try {
            val file = File(path)
            val uri = FileProvider.getUriForFile(this, "$packageName.files", file)
            val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "video/*"
            val i = Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            startActivity(Intent.createChooser(i, null))
        } catch (e: Exception) {
            toast("That file can't be shared")
        }
    }

    /** The bars of the system away (or back). */
    override fun immersive(on: Boolean) {
        val c = WindowCompat.getInsetsController(window, window.decorView)
        c.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        if (on) c.hide(WindowInsetsCompat.Type.systemBars()) else c.show(WindowInsetsCompat.Type.systemBars())
    }

    override fun keepScreenOn(on: Boolean) {
        val f = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (on) window.addFlags(f) else window.clearFlags(f)
    }

    /** Frames a second the screen is to go in step with, 0 for none. */
    private var matched = 0.0

    override fun matchRate(fps: Double) {
        matched = fps
        askForRate()
    }

    override var pose by mutableStateOf(Pose.Unknown)
        private set

    /** How the phone is held; not known while Android's own turning is switched off. */
    private val posing by lazy {
        object : OrientationEventListener(this) {
            override fun onOrientationChanged(degrees: Int) {
                // (In between, and flat on a table, it stays what it was.)
                if (!turnsItself()) pose = Pose.Unknown else when (degrees) {
                    ORIENTATION_UNKNOWN -> {}
                    in 65..115, in 245..295 -> pose = Pose.Lying
                    in 0..25, in 335..359 -> pose = Pose.Upright
                }
            }
        }
    }

    /** "Auto-rotate" is on in the system's settings. */
    private fun turnsItself() = Settings.System.getInt(contentResolver, Settings.System.ACCELEROMETER_ROTATION, 0) == 1

    override fun screen(to: Screen) {
        requestedOrientation = when (to) {
            // Turned over, the picture turns with it, also while Android's
            // own turning is switched off.
            Screen.Wide -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            Screen.Tall -> ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
            Screen.Free -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        }
    }

    private fun leave() {
        // (Something being saved or exported is finished first.)
        if (store.now.value?.state != PlayState.CLOSED) store.send { stop() }
        finishAndRemoveTask()
    }

    // ----------------------------------------------------- permissions

    private fun hasStorage(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED
        }

    private fun openAllFilesSettings() {
        val i = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:$packageName"))
        try {
            startActivity(i)
        } catch (e: Exception) {
            startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
        }
    }

    private fun askForNotifications() {
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    /**
     * Asks for a refresh rate, at the resolution the screen has. While a
     * video is [matched]: the lowest that shows each of its frames equally
     * long. Else, and where there is none such, the highest: some phones hold
     * an app that doesn't ask at 60 Hz, and lists then scroll less smoothly
     * than in other apps.
     */
    private fun askForRate() {
        val screen = display() ?: return
        val now = screen.mode
        val modes = screen.supportedModes
            .filter { it.physicalWidth == now.physicalWidth && it.physicalHeight == now.physicalHeight }
        val best = matching(modes, matched) ?: modes.maxByOrNull { it.refreshRate } ?: return
        if (window.attributes.preferredDisplayModeId != best.modeId) {
            window.attributes = window.attributes.apply { preferredDisplayModeId = best.modeId }
        }
    }

    private fun matching(modes: List<Display.Mode>, fps: Double): Display.Mode? {
        if (fps <= 1) return null
        // How many refreshes a frame lasts, and how far that is from whole.
        fun times(m: Display.Mode) = (m.refreshRate / fps).roundToInt()
        fun off(m: Display.Mode) = abs(m.refreshRate / fps - times(m)) / times(m)
        // (23.976 on 24 Hz, and 29.97 on 60, are near enough.)
        return modes.filter { times(it) >= 1 && off(it) < 0.005 }
            .minWithOrNull(compareBy<Display.Mode> { times(it) }.thenBy { off(it) })
    }

    private fun tellRefreshRate() {
        val hz = display()?.refreshRate?.toDouble() ?: return
        store.send { setRefreshRate(hz) }
    }

    @Suppress("DEPRECATION")
    private fun display() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) display else windowManager.defaultDisplay

    private fun toast(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()
}
