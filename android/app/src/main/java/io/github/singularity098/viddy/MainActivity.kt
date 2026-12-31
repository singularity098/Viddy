package io.github.singularity098.viddy

import android.Manifest
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.OpenableColumns
import android.provider.Settings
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
import androidx.lifecycle.lifecycleScope
import io.github.singularity098.viddy.core.PlayState
import io.github.singularity098.viddy.core.isAddress
import io.github.singularity098.viddy.ui.Host
import io.github.singularity098.viddy.ui.PaintedIcon
import io.github.singularity098.viddy.ui.ViddyIcons
import io.github.singularity098.viddy.ui.ViddyRoot
import io.github.singularity098.viddy.ui.ViddyTheme
import io.github.singularity098.viddy.ui.lookNamed
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/**
 * Viddy's one activity: the Compose UI over the engine (which lives in
 * [ViddyApplication], so it outlasts the activity), plus what needs an
 * activity: permissions, the system's pickers, files other apps hand over,
 * fullscreen and turning the screen.
 */
class MainActivity : ComponentActivity(), Host {
    private companion object {
        const val PICKING = "picking"
    }

    private val store get() = (application as ViddyApplication).store

    /** What the picker showing is for ("video", "download"...). */
    private var picking: String? = null
    private var hadStorage = false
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
        }
    }

    private val pickFile = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        val which = picking
        picking = null
        if (uri == null) return@registerForActivityResult
        when (which) {
            "open" -> open(uri)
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
        if (savedInstanceState == null) take(intent)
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
        (display())?.let { d -> store.send { setRefreshRate(d.refreshRate.toDouble()) } }
    }

    override fun onResume() {
        super.onResume()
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
        // Android may end the app from here on without warning.
        store.send { save() }
    }

    override fun onDestroy() {
        turning.disable()
        super.onDestroy()
    }

    // ------------------------------------------- from other apps

    private fun take(intent: Intent?) {
        when (intent?.action) {
            Intent.ACTION_VIEW -> intent.data?.let(::open)
            Intent.ACTION_SEND -> {
                @Suppress("DEPRECATION")
                val uri = intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
                val text = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
                val address = text.split(Regex("\\s+")).firstOrNull { it.startsWith("http") && isAddress(it) }
                when {
                    uri != null -> open(uri)
                    address != null -> store.shared.value = address
                    else -> toast("There is no address in that")
                }
            }
        }
    }

    private fun open(uri: Uri) {
        store.arrivals.value++
        when (uri.scheme) {
            "file" -> uri.path?.let { p -> store.send { open(p) } }
            "content" -> {
                val path = Folders.filePathFor(contentResolver, uri)?.takeIf { File(it).canRead() }
                if (path != null) {
                    store.send { open(path) }
                    return
                }
                // No path we may read: the open file itself, handed to the player.
                lifecycleScope.launch {
                    val name = nameOf(uri).substringBeforeLast('.')
                    val fd = withContext(Dispatchers.IO) {
                        runCatching { contentResolver.openFileDescriptor(uri, "r")?.detachFd() }.getOrNull()
                    }
                    if (fd == null) toast("That file can't be read") else store.send { openStream("fdclose://$fd", name) }
                }
            }
            null -> {}
            else -> store.send { openStream(uri.toString(), uri.lastPathSegment ?: uri.toString()) }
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
        moveTaskToBack(true)
    }

    override fun pickFolder(which: String) {
        picking = which
        try {
            pickFolder.launch(Folders.documentUriFor(store.settings.value?.downloadDir))
        } catch (e: Exception) {
            picking = null
            toast("This device has no folder picker")
        }
    }

    override fun pickFile(which: String) {
        picking = which
        try {
            // (Subtitles and cookies have no types Android knows.)
            pickFile.launch(if (which == "open") arrayOf("video/*", "audio/*", "application/*") else arrayOf("*/*"))
        } catch (e: Exception) {
            picking = null
            toast("This device has no file picker")
        }
    }

    override fun share(path: String) {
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

    /** The bars of the system away (or back), the screen kept on while a video plays. */
    override fun immersive(on: Boolean) {
        val c = WindowCompat.getInsetsController(window, window.decorView)
        c.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        if (on) c.hide(WindowInsetsCompat.Type.systemBars()) else c.show(WindowInsetsCompat.Type.systemBars())
    }

    override fun keepScreenOn(on: Boolean) {
        val f = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (on) window.addFlags(f) else window.clearFlags(f)
    }

    private var turned = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED

    /** Until the phone is held the way a button turned the screen. */
    private val turning by lazy {
        object : OrientationEventListener(this) {
            override fun onOrientationChanged(degrees: Int) {
                if (degrees == ORIENTATION_UNKNOWN) return
                val upright = degrees < 30 || degrees > 330
                val lying = degrees in 60..120 || degrees in 240..300
                val landscape = turned == ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                if ((landscape && lying) || (!landscape && upright)) {
                    requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                    disable()
                }
            }
        }
    }

    override fun turn(landscape: Boolean) {
        turned = if (landscape) {
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        } else {
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
        }
        requestedOrientation = turned
        if (turning.canDetectOrientation()) turning.enable()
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

    @Suppress("DEPRECATION")
    private fun display() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) display else windowManager.defaultDisplay

    private fun toast(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()
}
